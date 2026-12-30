using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.IO.Enumeration;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>P/Invoke bindings for the Verus-verified CXLP v15 header/table framing and union offset in <c>cxrs</c>.</summary>
internal static unsafe class BakeCacheNative
{
    internal const byte ErrOk = 0, ErrVersion = 1, ErrTruncation = 2;
    internal const int HeaderBytes = 32, EntryBytes = 24;

    [StructLayout(LayoutKind.Sequential)]
    internal struct NativeHeader
    {
        public byte Err, Pad0, Pad1, Pad2;
        public int Page, X0, Y0, Uw, Uh, EntryCount, PayloadOff, UnionBytes;
    }

    [DllImport("cxrs")] internal static extern IntPtr cxrs_bake_parse_cxlp(byte* raw, nuint rawLen, byte validateUnion, out NativeHeader hdr);
    [DllImport("cxrs")] internal static extern BakeCache.Entry* cxrs_bake_entries_ptr(IntPtr v);
    [DllImport("cxrs")] internal static extern void cxrs_bake_entries_free(IntPtr v);
    [DllImport("cxrs")] internal static extern long cxrs_bake_encode_cxlp(int page, int x0, int y0, int uw, int uh, BakeCache.Entry* entries, nuint entryCount, byte* dst, nuint dstCap);
    [DllImport("cxrs")] internal static extern long cxrs_bake_union_offset(int plane, int x, int y, int uw, int uh);
}

/// <summary>The bake cache: one blob per page bake under <c>charts/</c> in CX's cache folder -- the bake's union readback
/// deflated behind a table of the rects it holds (A and B as their compressed blocks, C raw) -- with an
/// in-memory index over the newest blobs' tables, so adoption uploads straight out of the union, no allocation.</summary>
internal sealed unsafe class BakeCache
{
    internal const string Ext = ".lmp";
    /// <summary>The area plan beside the page blobs, named by the area key.</summary>
    internal const string AreaExt = ".lma";

    /// <summary>One rect inside a blob's union: its key and place (relative to the union's origin).</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Entry { internal ulong Key; internal int X, Y, W, H; }
    /// <summary>Where a blob's union sits on its page: the layer and the origin the readback was taken at.</summary>
    internal struct Union { internal string File; internal int Page, X0, Y0, W, H; }
    /// <summary>One probe request queued in batch by <see cref="ProbeBatch"/>.</summary>
    internal readonly record struct ProbeReq(int Rect, ulong Key, int W, int H);

    /// <summary>Ref-counted handle to a pooled native inflated union buffer. <see cref="_blobLru"/> and each queued
    /// <see cref="_out"/> answer hold one reference; when the last reference drops, the native backing buffer returns
    /// to <see cref="_unionPool"/> (and is returned directly to the OS via <see cref="NativeBuffer{T}.Free"/> on
    /// eviction/idle) instead of allocating 48 MiB managed LOH arrays that trigger Gen2 GC pauses while walking.</summary>
    internal sealed class UnionBuf
    {
        private readonly BakeCache _owner;
        private int _refs;
        private NativeBuffer<byte> _buf;
        internal readonly int Length;

        internal UnionBuf(BakeCache owner, NativeBuffer<byte> buf, int length)
        {
            _owner = owner;
            _buf = buf;
            Length = length;
            _refs = 1;
        }

        internal int Capacity => _buf.Length;
        internal nint Address => (nint)_buf.Pointer;
        internal ReadOnlySpan<byte> Span => Length == 0 ? ReadOnlySpan<byte>.Empty : _buf.Span[..Length];
        internal void AddRef() => Interlocked.Increment(ref _refs);

        internal void Release()
        {
            if (Interlocked.Decrement(ref _refs) != 0) return;
            NativeBuffer<byte> buf = _buf;
            _buf = default;
            _owner.ReturnRawBuffer(buf);
        }
    }

    private sealed class BlobCacheEntry
    {
        public int File;
        public Union Union;
        public UnionBuf Buf = null!;
    }
    /// <summary>Bounds on the cache thread's in-memory inflated-blob LRU and native backing buffer pool: walking
    /// refinement waves probe many fine-tier page blobs across consecutive frames, so native pooling eliminates
    /// managed LOH churn while <see cref="IdleReleaseMs"/> frees the native slabs directly back to the OS once probes
    /// stay quiet (and <see cref="Drain"/> / <see cref="ReleaseIdle"/> release them immediately).</summary>
    private const int BlobCacheMaxEntries = 4;
    private const int UnionPoolMax = BlobCacheMaxEntries + 2;
    private const long BlobCacheMaxBytes = 192L << 20;
    private const int IdleReleaseMs = 10_000;
    /// <summary>A probe (Rect &gt;= 0), its answer (Union = the pooled union or null, X/Y/Uw/Uh place the rect in it),
    /// a write (Data = the union readback, Table = its rects), or an area-plan read/write (Area).</summary>
    private struct Job
    {
        internal int Rect; internal ulong Key; internal int W, H;
        internal byte[]? Data; internal UnionBuf? Union; internal int X, Y, Uw, Uh; internal Entry[]? Table; internal bool Write; internal int Buf;
        internal string? File; internal int Page, X0, Y0;
        internal bool Area; internal LightmapAreaPlan? Plan; internal bool Retarget;
    }
    private readonly Queue<Job> _in = new();
    private readonly Queue<Job> _out = new();
    /// <summary>Area-plan answers, their own queue so a plan never queues behind a page of probes.</summary>
    private readonly Queue<(ulong Key, LightmapAreaPlan? Plan)> _outArea = new();
    private readonly object _gate = new();
    private readonly object _poolGate = new();
    private readonly List<NativeBuffer<byte>> _unionPool = new(UnionPoolMax);
    private Thread? _thread;
    private ExtenderLog? _log;
    /// <summary>The folder the blobs live in, null = CX's own cache folder; the index answers for it once built.</summary>
    private string? _dir;
    private bool _indexed;
    private string Dir => _dir ?? MeshChart.LedgerDir();
    /// <summary>Key -&gt; where it sits in which blob. Cache thread only.</summary>
    private readonly Dictionary<ulong, (int file, Entry e)> _index = new();
    private readonly List<string> _files = new();
    /// <summary>Probes of one drain, grouped by blob so each is read and inflated once.</summary>
    private readonly Dictionary<int, List<Job>> _byFile = new();
    private readonly Stack<List<Job>> _jobListPool = new();
    /// <summary>Bounded LRU of recently inflated unions plus reusable I/O scratch buffers. Cache thread only.</summary>
    private readonly List<BlobCacheEntry> _blobLru = new(BlobCacheMaxEntries);
    private long _blobLruBytes;
    private byte[]? _readScratch;
    private MemoryStream? _writeScratch;
    private volatile bool _clearCacheRequested;
    /// <summary>Refused blobs (version, truncation, gone) this session; the period line prints it.</summary>
    internal int Stale;
    /// <summary>Writes queued and not yet on disk: while it is above zero the render thread's readback
    /// buffer is still being read from and must not be re-used.</summary>
    internal int Outstanding;
    /// <summary>Bytes the cache thread allocated this period (unions, deflate streams).</summary>
    internal long Allocated;
    /// <summary>Page blobs read and inflated this session: one per blob a probe drain touched.</summary>
    internal int Inflates;
    /// <summary>Per readback buffer: writes still reading from it. The render thread re-uses a buffer at 0.</summary>
    internal readonly int[] Busy = new int[4];

    internal void Attach(ExtenderLog log)
    {
        _log = log;
        if (_thread != null) return;
        _thread = new Thread(Work) { IsBackground = true, Name = "cx-lmcache", Priority = ThreadPriority.BelowNormal };
        _thread.Start();
    }

    /// <summary>Point the cache at <paramref name="dir"/> (null = CX's own folder) from the next job on, with an
    /// index of that folder alone: the goldens bake into a folder of their own and never read the player's.</summary>
    internal void Retarget(string? dir)
    {
        lock (_gate)
        {
            if (_thread == null) { ReleaseRetainedCache(); _index.Clear(); _files.Clear(); _dir = dir; _indexed = false; return; }
            _in.Enqueue(new Job { Rect = -1, Retarget = true, File = dir });
            Monitor.Pulse(_gate);
        }
    }

    /// <summary>Queue a batch of rect probes under a single lock and wake the cache thread once so every rect of a
    /// pack pass groups into a single blob drain.</summary>
    internal void ProbeBatch(ReadOnlySpan<ProbeReq> reqs)
    {
        if (reqs.Length == 0) return;
        lock (_gate)
        {
            for (int i = 0; i < reqs.Length; i++)
            {
                ProbeReq r = reqs[i];
                _in.Enqueue(new Job { Rect = r.Rect, Key = r.Key, W = r.W, H = r.H });
            }
            Monitor.Pulse(_gate);
        }
    }

    /// <summary>Drop the cache thread's retained inflated blobs and scratch buffers when memory settles.</summary>
    internal void ReleaseIdle()
    {
        lock (_gate)
        {
            _clearCacheRequested = true;
            Monitor.Pulse(_gate);
        }
    }

    /// <summary>Queue a page bake's union readback (A blocks, B blocks, C texels over <paramref name="uw"/> x
    /// <paramref name="uh"/>) for the disk as one blob, with the rects it holds and where the union sits
    /// on its page. Returns the blob's file name, minted here so the area plan can name it before the
    /// write lands.</summary>
    internal string Save(byte[] union, int buf, int page, int x0, int y0, int uw, int uh, Entry[] table)
    {
        string file = $"{DateTime.UtcNow.Ticks:x16}{Ext}";
        Interlocked.Increment(ref Outstanding); Interlocked.Increment(ref Busy[buf]);
        lock (_gate) { _in.Enqueue(new Job { Rect = -1, Data = union, Buf = buf, Page = page, X0 = x0, Y0 = y0, Uw = uw, Uh = uh, Table = table, Write = true, File = file }); Monitor.Pulse(_gate); }
        return file;
    }

    /// <summary>Read the area plan for <paramref name="key"/> and inflate every union its page plan
    /// names, so the area edge can install them whole. The answer -- a plan or a counted refusal -- comes back
    /// through <see cref="TryTakeArea"/>.</summary>
    internal void PrefetchArea(ulong key)
    {
        lock (_gate) { _in.Enqueue(new Job { Rect = -1, Area = true, Key = key }); Monitor.Pulse(_gate); }
    }

    /// <summary>Write an area plan, and touch the page blobs it names so a plan that is read every
    /// session does not outlive them under the prune.</summary>
    internal void SaveArea(LightmapAreaPlan plan)
    {
        lock (_gate) { _in.Enqueue(new Job { Rect = -1, Area = true, Write = true, Plan = plan }); Monitor.Pulse(_gate); }
    }

    /// <summary>An area-plan answer. Plan null = a miss or a refusal, already logged and counted.</summary>
    internal bool TryTakeArea(out ulong key, out LightmapAreaPlan? plan)
    {
        lock (_gate)
        {
            if (_outArea.Count == 0) { key = 0; plan = null; return false; }
            (key, plan) = _outArea.Dequeue();
            return true;
        }
    }

    internal bool TryTake(out int rect, out ulong key, out UnionBuf? union, out int x, out int y, out int uw, out int uh)
    {
        lock (_gate)
        {
            if (_out.Count == 0) { rect = -1; key = 0; union = null; x = y = uw = uh = 0; return false; }
            Job j = _out.Dequeue();
            rect = j.Rect; key = j.Key; union = j.Union; x = j.X; y = j.Y; uw = j.Uw; uh = j.Uh;
            return true;
        }
    }

    /// <summary>The world edge: answers in flight name rects that no longer exist. Writes and area
    /// jobs are kept -- the area prefetch is posted at <c>LoadArea</c>'s return, which is BEFORE the edge that
    /// drains, and its answer is guarded by the area key on the way in.</summary>
    internal void Drain()
    {
        lock (_gate)
        {
            var keep = new Queue<Job>();
            while (_in.Count > 0) { Job j = _in.Dequeue(); if (j.Write || j.Area || j.Retarget) keep.Enqueue(j); }
            while (keep.Count > 0) _in.Enqueue(keep.Dequeue());
            while (_out.Count > 0) _out.Dequeue().Union?.Release();
            _clearCacheRequested = true;
            Monitor.Pulse(_gate);
        }
    }

    /// <summary>Blobs whose tables the index reads, the newest: the session's first probe waits for every one of them, and the folder
    /// may hold four times as many. An older blob still answers for its whole area, through the plan that names it.</summary>
    private int _indexMax = 3072;

    private readonly record struct IndexFile(string FullPath, bool IsOld);

    /// <summary>Once, before the first probe: the tables of the newest blobs into the index (oldest first, so a later bake of a key
    /// wins; a blob is named by the clock), then the dead weight out -- blobs of another format version and the per-rect files of the
    /// old scheme (<c>.lmr</c>), which the prune does not know. The hundreds of thousands of <c>.bin</c> mesh charts beside them are
    /// passed over by name, without a <c>stat()</c>. It takes no read permit: a table is a few KiB, and thousands of them in a row
    /// would keep the textures of the area from theirs.</summary>
    private void BuildIndex()
    {
        _indexed = true;
        try
        {
            string dir = Dir;
            if (!Directory.Exists(dir)) return;
            var blobs = new List<string>();
            var oldFiles = new List<string>();
            int names = 0;
            var enumerator = new FileSystemEnumerable<IndexFile>(
                dir,
                static (ref FileSystemEntry entry) => new IndexFile(entry.ToFullPath(), entry.FileName.EndsWith(".lmr", StringComparison.OrdinalIgnoreCase)),
                new EnumerationOptions { IgnoreInaccessible = true, ReturnSpecialDirectories = false })
            {
                ShouldIncludePredicate = (ref FileSystemEntry e) =>
                {
                    if (++names % 4096 == 0 && !LightmapBake.Hold) NwSyncReader.WaitBackgroundIo(acquirePermit: false);
                    return !e.IsDirectory && (e.FileName.EndsWith(Ext, StringComparison.OrdinalIgnoreCase)
                                           || e.FileName.EndsWith(".lmr", StringComparison.OrdinalIgnoreCase));
                },
            };
            foreach (IndexFile f in enumerator) (f.IsOld ? oldFiles : blobs).Add(f.FullPath);

            blobs.Sort(StringComparer.Ordinal);
            byte[]? tableScratch = null;
            int stale = 0, past = Math.Max(0, blobs.Count - _indexMax); long staleBytes = 0;
            for (int i = past; i < blobs.Count; i++)
            {
                if (!LightmapBake.Hold) NwSyncReader.WaitBackgroundIo(acquirePermit: false);
                if (ReadTable(blobs[i], ref tableScratch) is { } table) Index(blobs[i], table);
                else { staleBytes += Sweep(blobs[i]); stale++; }
            }
            if (staleBytes > 0 && _dir == null) MeshChart.LedgerWrote(dir, 0, -staleBytes);
            long oldBytes = 0;
            for (int i = 0; i < oldFiles.Count; i++) oldBytes += Sweep(oldFiles[i]);
            _log?.Info($"LightmapBake: bake cache indexed -- {_index.Count} rects in {_files.Count} page blobs"
                       + (past > 0 ? $", {past} older ones left to their area plans" : "")
                       + (stale > 0 ? $", {stale} blobs of older formats swept ({staleBytes >> 20} MiB)" : "")
                       + (oldFiles.Count > 0 ? $", {oldFiles.Count} per-rect files of the old scheme swept ({oldBytes >> 20} MiB)" : ""));
        }
        catch (Exception e) { _log?.Info($"LightmapBake: the bake cache index faulted -- {e.Message}"); }
    }

    /// <summary>Delete a file of no more use; returns the bytes that are gone with it.</summary>
    private static long Sweep(string file)
    {
        try
        {
            long bytes = new FileInfo(file).Length;
            File.Delete(file);
            return bytes;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return 0; }
    }

    private void Index(string file, Entry[] table)
    {
        int id = _files.Count; _files.Add(file);
        for (int i = 0; i < table.Length; i++) _index[table[i].Key] = (id, table[i]);
    }

    /// <summary>The blob's table alone (the header, no inflate), reusing <paramref name="scratch"/> across files;
    /// null = not a blob of this version.</summary>
    private static Entry[]? ReadTable(string file, ref byte[]? scratch)
    {
        try
        {
            using var fs = new FileStream(file, FileMode.Open, FileAccess.Read, FileShare.Read, 4096, FileOptions.SequentialScan);
            if (!CacheFile.Framed(fs)) return null;
            if (scratch == null || scratch.Length < BakeCacheNative.HeaderBytes)
                scratch = GC.AllocateUninitializedArray<byte>(Math.Max(4096, BakeCacheNative.HeaderBytes));
            int got = 0;
            while (got < BakeCacheNative.HeaderBytes)
            {
                int k = fs.Read(scratch, got, BakeCacheNative.HeaderBytes - got);
                if (k <= 0) return null;
                got += k;
            }
            int n = BitConverter.ToInt32(scratch, 28);
            if (n <= 0 || n > 1 << 20) return null;
            int need = BakeCacheNative.HeaderBytes + n * BakeCacheNative.EntryBytes;
            if (scratch.Length < need)
            {
                byte[] grown = GC.AllocateUninitializedArray<byte>(need + (need >> 2));
                Buffer.BlockCopy(scratch, 0, grown, 0, BakeCacheNative.HeaderBytes);
                scratch = grown;
            }
            while (got < need)
            {
                int k = fs.Read(scratch, got, need - got);
                if (k <= 0) return null;
                got += k;
            }
            IntPtr vec;
            BakeCacheNative.NativeHeader nh;
            fixed (byte* p = scratch)
                vec = BakeCacheNative.cxrs_bake_parse_cxlp(p, (nuint)need, 0, out nh);
            if (vec == IntPtr.Zero || nh.Err != BakeCacheNative.ErrOk) return null;
            try
            {
                var table = new Entry[nh.EntryCount];
                Entry* src = BakeCacheNative.cxrs_bake_entries_ptr(vec);
                for (int i = 0; i < nh.EntryCount; i++) table[i] = src[i];
                return table;
            }
            finally { BakeCacheNative.cxrs_bake_entries_free(vec); }
        }
        catch (Exception) { return null; }
    }

    private bool HasRetainedCache()
    {
        if (_blobLru.Count > 0 || _readScratch != null || _writeScratch != null) return true;
        lock (_poolGate) return _unionPool.Count > 0;
    }

    private void ReleaseRetainedCache()
    {
        for (int i = 0; i < _blobLru.Count; i++) _blobLru[i].Buf.Release();
        _blobLru.Clear();
        _blobLruBytes = 0;
        lock (_poolGate)
        {
            for (int i = 0; i < _unionPool.Count; i++) _unionPool[i].Free();
            _unionPool.Clear();
        }
        _readScratch = null;
        _writeScratch = null;
    }

    private bool TryPopPool(int minBytes, out NativeBuffer<byte> buf)
    {
        lock (_poolGate)
        {
            int best = -1;
            for (int i = 0; i < _unionPool.Count; i++)
            {
                int len = _unionPool[i].Length;
                if (len < minBytes) continue;
                if (best < 0 || len < _unionPool[best].Length) best = i;
            }
            if (best < 0) { buf = default; return false; }
            buf = _unionPool[best];
            _unionPool.RemoveAt(best);
            return true;
        }
    }

    private NativeBuffer<byte> RentUnionBuffer(int needBytes)
    {
        if (needBytes <= 0) return default;
        if (TryPopPool(needBytes, out NativeBuffer<byte> pooled)) return pooled;
        while (_blobLru.Count > 0 && (_blobLru.Count >= BlobCacheMaxEntries || _blobLruBytes + needBytes > BlobCacheMaxBytes))
        {
            BlobCacheEntry victim = _blobLru[0];
            _blobLruBytes -= victim.Buf.Capacity;
            _blobLru.RemoveAt(0);
            victim.Buf.Release();
            if (TryPopPool(needBytes, out NativeBuffer<byte> recycled)) return recycled;
        }
        NativeBuffer<byte> fresh = default;
        if (!fresh.Take(needBytes))
            throw new OutOfMemoryException($"BakeCache: native union buffer ({needBytes} bytes) refused");
        return fresh;
    }

    private void ReturnRawBuffer(NativeBuffer<byte> buf)
    {
        if (buf.Length == 0) { buf.Free(); return; }
        NativeBuffer<byte> toFree = default;
        lock (_poolGate)
        {
            if (_unionPool.Count < UnionPoolMax) { _unionPool.Add(buf); return; }
            int smallest = 0;
            for (int i = 1; i < _unionPool.Count; i++)
                if (_unionPool[i].Length < _unionPool[smallest].Length) smallest = i;
            if (buf.Length > _unionPool[smallest].Length)
            {
                toFree = _unionPool[smallest];
                _unionPool[smallest] = buf;
            }
            else toFree = buf;
        }
        toFree.Free();
    }

    private bool TryGetCachedBlob(int file, out UnionBuf buf, out Union u)
    {
        for (int i = 0; i < _blobLru.Count; i++)
        {
            BlobCacheEntry e = _blobLru[i];
            if (e.File != file) continue;
            if (i != _blobLru.Count - 1)
            {
                _blobLru.RemoveAt(i);
                _blobLru.Add(e);
            }
            e.Buf.AddRef();
            buf = e.Buf;
            u = e.Union;
            return true;
        }
        buf = null!;
        u = default;
        return false;
    }

    private void CacheBlob(int file, in Union u, UnionBuf buf)
    {
        int cap = buf.Capacity;
        if (cap > BlobCacheMaxBytes) return;
        for (int i = 0; i < _blobLru.Count; i++)
        {
            if (_blobLru[i].File != file) continue;
            BlobCacheEntry old = _blobLru[i];
            _blobLruBytes -= old.Buf.Capacity;
            _blobLru.RemoveAt(i);
            old.Buf.Release();
            break;
        }
        while (_blobLru.Count > 0 && (_blobLru.Count >= BlobCacheMaxEntries || _blobLruBytes + cap > BlobCacheMaxBytes))
        {
            BlobCacheEntry victim = _blobLru[0];
            _blobLruBytes -= victim.Buf.Capacity;
            _blobLru.RemoveAt(0);
            victim.Buf.Release();
        }
        buf.AddRef();
        _blobLru.Add(new BlobCacheEntry { File = file, Union = u, Buf = buf });
        _blobLruBytes += cap;
    }

    private void EvictCachedFile(int file)
    {
        for (int i = 0; i < _blobLru.Count; i++)
        {
            if (_blobLru[i].File != file) continue;
            BlobCacheEntry old = _blobLru[i];
            _blobLruBytes -= old.Buf.Capacity;
            _blobLru.RemoveAt(i);
            old.Buf.Release();
            return;
        }
    }

    private void Work()
    {
        var batch = new List<Job>();
        while (true)
        {
            batch.Clear();
            lock (_gate)
            {
                while (_in.Count == 0)
                {
                    if (_clearCacheRequested)
                    {
                        _clearCacheRequested = false;
                        ReleaseRetainedCache();
                    }
                    if (!HasRetainedCache()) { Monitor.Wait(_gate); continue; }
                    if (!Monitor.Wait(_gate, IdleReleaseMs) && _in.Count == 0) ReleaseRetainedCache();
                }
                if (_clearCacheRequested)
                {
                    _clearCacheRequested = false;
                    ReleaseRetainedCache();
                }
                while (_in.Count > 0) batch.Add(_in.Dequeue());
            }
            long a0 = AllocMark.TelemetryBytes();
            try { Serve(batch); }
            catch (Exception e) { _log?.Info($"LightmapBake: the bake cache faulted -- {e.Message}"); }
            finally { Interlocked.Add(ref Allocated, AllocMark.TelemetryBytes() - a0); }
        }
    }

    /// <summary>One drain of the queue: area prefetches run without waiting for the per-rect index, writes land,
    /// and probes lazily build the index on first miss and group by blob.</summary>
    private void Serve(List<Job> batch)
    {
        _byFile.Clear();
        for (int k = 0; k < batch.Count; k++)
        {
            Job j = batch[k];
            if (j.Retarget) { AnswerGrouped(); ReleaseRetainedCache(); _index.Clear(); _files.Clear(); _dir = j.File; _indexed = false; continue; }
            if (j.Area) { if (j.Write) WriteArea(j.Plan!); else ReadArea(j.Key); continue; }
            if (j.Write) { try { WriteBlob(j); } catch (Exception e) { _log?.Info($"LightmapBake: a blob write faulted -- {e.Message}"); } finally { Interlocked.Decrement(ref Outstanding); Interlocked.Decrement(ref Busy[j.Buf]); } continue; }
            if (!_indexed) BuildIndex();
            if (_index.TryGetValue(j.Key, out var hit) && hit.e.W == j.W && hit.e.H == j.H)
            {
                // the place is taken NOW: a write later in this batch can re-point the key at another blob
                j.X = hit.e.X; j.Y = hit.e.Y;
                if (!_byFile.TryGetValue(hit.file, out var list))
                    _byFile[hit.file] = list = _jobListPool.Count > 0 ? _jobListPool.Pop() : new List<Job>();
                list.Add(j);
            }
            else Answer(j);
        }
        AnswerGrouped();
    }

    /// <summary>The probes grouped so far, each blob read and inflated at most once (reusing recent unions from
    /// <see cref="_blobLru"/> and backing buffers from <see cref="_unionPool"/>) and every rect of it answered
    /// under a single lock.</summary>
    private void AnswerGrouped()
    {
        foreach (var (file, jobs) in _byFile)
        {
            UnionBuf? union = null;
            Union u;
            try
            {
                if (!TryGetCachedBlob(file, out union, out u))
                {
                    union = ReadBlobFilePooled(_files[file], out u);
                    if (union == null) Forget(file);
                    else { Interlocked.Increment(ref Inflates); CacheBlob(file, in u, union); }
                }
                lock (_gate)
                {
                    for (int k = 0; k < jobs.Count; k++)
                    {
                        Job j = jobs[k];
                        if (union != null) { union.AddRef(); j.Union = union; j.Uw = u.W; j.Uh = u.H; }
                        _out.Enqueue(j);
                    }
                }
            }
            finally
            {
                union?.Release();
                jobs.Clear();
                _jobListPool.Push(jobs);
            }
        }
        _byFile.Clear();
    }

    private void Answer(Job j) { lock (_gate) _out.Enqueue(j); }

    /// <summary>A blob that would not load (pruned, cut, or another version): its keys miss from now on.</summary>
    private void Forget(int file)
    {
        EvictCachedFile(file);
        Interlocked.Increment(ref Stale);
        var dead = new List<ulong>();
        foreach (var kv in _index) if (kv.Value.file == file) dead.Add(kv.Key);
        for (int i = 0; i < dead.Count; i++) _index.Remove(dead[i]);
        try { if (System.IO.File.Exists(_files[file])) System.IO.File.Delete(_files[file]); } catch (Exception) { }
    }

    /// <summary>Header + table + deflated union; pure. The header names the page and the origin the readback
    /// was taken at, which is what lets an area plan upload a union whole.</summary>
    internal static void SerializeTo(Stream s, int page, int x0, int y0, int uw, int uh, Entry[] table, byte[] union)
    {
        var head = new byte[BakeCacheNative.HeaderBytes + table.Length * BakeCacheNative.EntryBytes];
        long written;
        fixed (Entry* ep = table)
        fixed (byte* dst = head)
            written = BakeCacheNative.cxrs_bake_encode_cxlp(page, x0, y0, uw, uh, ep, (nuint)table.Length, dst, (nuint)head.Length);
        if (written != head.Length) throw new InvalidOperationException("BakeCache: header encode failed");
        s.Write(head, 0, head.Length);
        using var z = new DeflateStream(s, CompressionLevel.Fastest, leaveOpen: true);
        z.Write(union, 0, uw * uh * LightmapBake.TexelBytes);
    }

    /// <summary>The inverse of the union half; the table is <see cref="ReadTable"/>'s. Null names the refusal
    /// (version, truncation) -- never throws.</summary>
    internal static byte[]? Deserialize(Stream s, out Union u, out Entry[]? table, out string? why)
    {
        why = null; u = default; table = null;
        try
        {
            byte[] raw;
            int rawOff = 0, rawLen;
            if (s is MemoryStream ms && ms.TryGetBuffer(out ArraySegment<byte> seg))
            {
                raw = seg.Array!;
                rawOff = seg.Offset + (int)ms.Position;
                rawLen = seg.Count - (int)ms.Position;
            }
            else
            {
                using var copy = new MemoryStream();
                s.CopyTo(copy);
                raw = copy.ToArray();
                rawLen = raw.Length;
            }
            return Deserialize(raw, rawOff, rawLen, out u, out table, out why, needTable: true);
        }
        catch (Exception) { why = "truncation"; return null; }
    }

    /// <summary>Zero-copy deserialize directly from a verified slice of <paramref name="raw"/> into a pooled native
    /// buffer so cache-thread probes allocate zero bytes on the managed LOH.</summary>
    private bool DeserializeNative(byte[] raw, int rawOff, int rawLen, out Union u, out string? why,
                                   out NativeBuffer<byte> buf, out int unionLen)
    {
        why = null; u = default; buf = default; unionLen = 0;
        NativeBuffer<byte> rented = default;
        try
        {
            IntPtr vec;
            BakeCacheNative.NativeHeader nh;
            fixed (byte* p = raw.AsSpan(rawOff, rawLen))
                vec = BakeCacheNative.cxrs_bake_parse_cxlp(p, (nuint)rawLen, 1, out nh);
            if (vec == IntPtr.Zero || nh.Err != BakeCacheNative.ErrOk)
            {
                why = nh.Err == BakeCacheNative.ErrVersion ? "version" : "truncation";
                return false;
            }
            try
            {
                u.Page = nh.Page; u.X0 = nh.X0; u.Y0 = nh.Y0; u.W = nh.Uw; u.H = nh.Uh;
            }
            finally { BakeCacheNative.cxrs_bake_entries_free(vec); }
            int bytes = nh.UnionBytes;
            if (bytes > 0) rented = RentUnionBuffer(bytes);
            using var payload = new MemoryStream(raw, rawOff + nh.PayloadOff, rawLen - nh.PayloadOff, writable: false);
            using var z = new DeflateStream(payload, CompressionMode.Decompress, leaveOpen: true);
            Span<byte> dst = bytes > 0 ? rented.Span[..bytes] : Span<byte>.Empty;
            int got = 0;
            while (got < bytes) { int k = z.Read(dst.Slice(got, bytes - got)); if (k <= 0) break; got += k; }
            if (got != bytes)
            {
                if (rented.Length > 0) ReturnRawBuffer(rented);
                why = "truncation";
                return false;
            }
            buf = rented;
            unionLen = bytes;
            return true;
        }
        catch (Exception)
        {
            if (rented.Length > 0) ReturnRawBuffer(rented);
            why = "truncation";
            return false;
        }
    }

    private static byte[]? Deserialize(byte[] raw, int rawOff, int rawLen, out Union u, out Entry[]? table, out string? why, bool needTable)
    {
        why = null; u = default; table = null;
        try
        {
            IntPtr vec;
            BakeCacheNative.NativeHeader nh;
            fixed (byte* p = raw.AsSpan(rawOff, rawLen))
                vec = BakeCacheNative.cxrs_bake_parse_cxlp(p, (nuint)rawLen, 1, out nh);
            if (vec == IntPtr.Zero || nh.Err != BakeCacheNative.ErrOk)
            {
                why = nh.Err == BakeCacheNative.ErrVersion ? "version" : "truncation";
                return null;
            }
            try
            {
                u.Page = nh.Page; u.X0 = nh.X0; u.Y0 = nh.Y0; u.W = nh.Uw; u.H = nh.Uh;
                if (needTable)
                {
                    table = new Entry[nh.EntryCount];
                    Entry* src = BakeCacheNative.cxrs_bake_entries_ptr(vec);
                    for (int i = 0; i < nh.EntryCount; i++) table[i] = src[i];
                }
            }
            finally { BakeCacheNative.cxrs_bake_entries_free(vec); }
            int bytes = nh.UnionBytes;
            byte[] union = bytes == 0 ? Array.Empty<byte>() : GC.AllocateUninitializedArray<byte>(bytes);
            using var payload = new MemoryStream(raw, rawOff + nh.PayloadOff, rawLen - nh.PayloadOff, writable: false);
            using var z = new DeflateStream(payload, CompressionMode.Decompress, leaveOpen: true);
            int got = 0;
            while (got < bytes) { int k = z.Read(union, got, bytes - got); if (k <= 0) break; got += k; }
            if (got != bytes) { why = "truncation"; return null; }
            return union;
        }
        catch (Exception) { why = "truncation"; return null; }
    }

    /// <summary>Cache-thread pooled read of a single page blob into native memory, yielding disk I/O to foreground reads outside Hold.</summary>
    private UnionBuf? ReadBlobFilePooled(string file, out Union u)
    {
        u = default;
        try
        {
            bool ok;
            int off, len;
            bool gated = !LightmapBake.Hold;
            if (gated) NwSyncReader.WaitBackgroundIo(acquirePermit: true);
            try { ok = CacheFile.ReadInto(file, ref _readScratch, out off, out len); }
            finally { if (gated) NwSyncReader.ReleaseBackgroundIo(); }
            if (!ok) return null;
            if (!DeserializeNative(_readScratch!, off, len, out u, out string? why, out NativeBuffer<byte> buf, out int unionLen))
            {
                _log?.Info($"LightmapBake: blob {Path.GetFileName(file)} refused ({why}) -- its page re-bakes");
                return null;
            }
            return new UnionBuf(this, buf, unionLen);
        }
        catch (Exception e)
        {
            _log?.Info($"LightmapBake: blob {Path.GetFileName(file)} unreadable ({e.Message}) -- its page re-bakes");
            return null;
        }
    }

    /// <summary>The union and table of the page blob at <paramref name="file"/>, or null (said on
    /// <paramref name="log"/>) when it is absent, refused or unreadable. Never throws: a throw would strand every probe
    /// of the batch in Probing.</summary>
    internal static byte[]? ReadBlobFile(string file, out Union u, out Entry[]? table, ExtenderLog? log)
    {
        byte[]? scratch = null;
        return ReadBlobFile(file, ref scratch, out u, out table, log, needTable: true);
    }

    /// <inheritdoc cref="ReadBlobFile(string, out Union, out Entry[]?, ExtenderLog?)"/>
    private static byte[]? ReadBlobFile(string file, ref byte[]? readScratch, out Union u, out Entry[]? table, ExtenderLog? log, bool needTable)
    {
        u = default; table = null;
        try
        {
            if (!CacheFile.ReadInto(file, ref readScratch, out int off, out int len)) return null;
            byte[]? union = Deserialize(readScratch!, off, len, out u, out table, out string? why, needTable);
            if (union == null) log?.Info($"LightmapBake: blob {Path.GetFileName(file)} refused ({why}) -- its page re-bakes");
            return union;
        }
        catch (Exception e) { log?.Info($"LightmapBake: blob {Path.GetFileName(file)} unreadable ({e.Message}) -- its page re-bakes"); return null; }
    }

    /// <summary>Write one page blob to <paramref name="file"/>; false when it did not land.</summary>
    internal static bool WriteBlobFile(string file, int page, int x0, int y0, int uw, int uh, Entry[] table, byte[] union) =>
        WriteSerialized(file, s => SerializeTo(s, page, x0, y0, uw, uh, table, union));

    /// <summary>What <paramref name="fill"/> writes, put at <paramref name="file"/> through <see cref="CacheFile"/>.</summary>
    private static bool WriteSerialized(string file, Action<Stream> fill)
    {
        var ms = new MemoryStream();
        fill(ms);
        return CacheFile.Write(file, ms.GetBuffer().AsSpan(0, (int)ms.Length));
    }

    /// <summary>Cache-thread write reusing <see cref="_writeScratch"/> so page-blob writes avoid LOH stream growth. The read permit,
    /// which a texture may be waiting for, covers the write alone: deflating a page takes longer than that.</summary>
    private bool WriteSerializedCached(string file, Action<Stream> fill)
    {
        _writeScratch ??= new MemoryStream(1 << 20);
        _writeScratch.SetLength(0);
        fill(_writeScratch);
        ReadOnlySpan<byte> bytes = _writeScratch.GetBuffer().AsSpan(0, (int)_writeScratch.Length);
        bool gated = !LightmapBake.Hold;
        if (gated) NwSyncReader.WaitBackgroundIo(acquirePermit: true);
        try { return _dir == null ? MeshChart.LedgerPut(file, bytes, bake: true) : CacheFile.Write(file, bytes); }
        finally { if (gated) NwSyncReader.ReleaseBackgroundIo(); }
    }

    /// <summary>One blob per page bake, named by the wall clock, the order the index reads them in; its rects
    /// join the index at once so a repack inside the session hits them.</summary>
    private void WriteBlob(Job j)
    {
        string file = Path.Combine(Dir, j.File!);
        if (WriteSerializedCached(file, s => SerializeTo(s, j.Page, j.X0, j.Y0, j.Uw, j.Uh, j.Table!, j.Data!)) && _indexed) Index(file, j.Table!);
    }

    /// <summary>Cache thread: the area plan and every union its page plan names, inflated and held for
    /// the area edge. A plan whose version, key or settings moved, or one of whose page blobs is gone or has
    /// moved on its page, is refused by name and deleted -- the area then bakes from its rects. Never throws:
    /// a stranded prefetch would leave the edge waiting for an answer that never comes.</summary>
    private void ReadArea(ulong key)
    {
        string dir = Dir;
        string file = Path.Combine(dir, $"{key:x16}{AreaExt}");
        LightmapAreaPlan? plan = null;
        string? why = null;
        try
        {
            if (!File.Exists(file)) why = "first visit";
            else if (CacheFile.Read(file) is not { } bytes) why = "damaged or from an older release";
            else
            {
                plan = LightmapAreaPlan.Deserialize(new MemoryStream(bytes, writable: false), out why);
                if (plan != null && plan.Key != key) { plan = null; why = "key"; }
                if (plan != null) plan = Inflate(dir, plan, ref why);
            }
        }
        catch (Exception e) { plan = null; why = e.Message; }
        if (plan == null && why != "first visit")
        {
            try { if (File.Exists(file)) File.Delete(file); } catch (Exception) { }
            Interlocked.Increment(ref Stale);
            _log?.Info($"LightmapBake: the area bake cache for {key:x16} is refused ({why}) -- the area packs and probes its rects as on a first visit");
        }
        else if (plan == null) _log?.Info($"LightmapBake: no area bake cache for {key:x16} -- first visit");
        Union[]? used = plan?.Unions;
        lock (_gate) _outArea.Enqueue((key, plan));
        if (used == null) return;
        // a visit too short to write the plan again is a use of it all the same
        MeshChart.LedgerTouch(file);
        for (int i = 0; i < used.Length; i++) MeshChart.LedgerTouch(Path.Combine(dir, used[i].File));
    }

    /// <summary>Every union of a plan, read and inflated in parallel; null (with <paramref name="why"/> set) the
    /// moment one blob is gone, refused, or no longer describes the page place the plan recorded.</summary>
    private LightmapAreaPlan? Inflate(string dir, LightmapAreaPlan plan, ref string? why)
    {
        int n = plan.Unions.Length;
        long total = 0;
        for (int i = 0; i < n; i++) total += (long)plan.Unions[i].W * plan.Unions[i].H * LightmapBake.TexelBytes;
        if (total > LightmapAreaPlan.MaxUnionBytes) { why = $"{total >> 20} MiB of unions, past the {LightmapAreaPlan.MaxUnionBytes >> 20} MiB the install may hold"; return null; }
        plan.UnionBytes = new byte[n][];
        plan.UnionTables = new Entry[n][];
        string? fail = null;
        int next = -1;
        void LoadOne()
        {
            byte[]? readScratch = null;
            while (Volatile.Read(ref fail) == null)
            {
                int i = Interlocked.Increment(ref next);
                if (i >= n) return;
                Union want = plan.Unions[i];
                byte[]? bytes = ReadBlobFile(Path.Combine(dir, want.File), ref readScratch, out Union got, out Entry[]? table, _log, needTable: true);
                if (bytes == null || table == null) { Interlocked.CompareExchange(ref fail, $"page blob {want.File} is gone or refused", null); return; }
                if (got.Page != want.Page || got.X0 != want.X0 || got.Y0 != want.Y0 || got.W != want.W || got.H != want.H)
                {
                    Interlocked.CompareExchange(ref fail, $"page blob {want.File} sits at page {got.Page} ({got.X0},{got.Y0}) {got.W}x{got.H}, the plan says page {want.Page} ({want.X0},{want.Y0}) {want.W}x{want.H}", null);
                    return;
                }
                plan.UnionBytes[i] = bytes; plan.UnionTables[i] = table;
            }
        }
        int helpers = Math.Min(n - 1, Math.Clamp(Environment.ProcessorCount - 2, 0, 3));
        if (helpers > 0)
        {
            var threads = new Thread[helpers];
            for (int t = 0; t < helpers; t++)
            {
                threads[t] = new Thread(LoadOne) { IsBackground = true, Name = $"cx-lminflate-{t}" };
                threads[t].Start();
            }
            LoadOne();
            for (int t = 0; t < helpers; t++) threads[t].Join();
        }
        else LoadOne();
        if (fail != null) { why = fail; return null; }
        return plan;
    }

    /// <summary>Cache thread: the plan of a complete visit, plus a touch on every page blob it names so
    /// the prune ages them together rather than leaving a plan pointing at files it outlived.</summary>
    private void WriteArea(LightmapAreaPlan plan)
    {
        try
        {
            string dir = Dir;
            if (!WriteSerializedCached(Path.Combine(dir, $"{plan.Key:x16}{AreaExt}"), plan.SerializeTo))
            {
                _log?.Info($"LightmapBake: the area bake cache for {plan.Key:x16} could not be written");
                return;
            }
            DateTime now = DateTime.UtcNow;
            for (int i = 0; i < plan.Unions.Length; i++)
            {
                string f = Path.Combine(dir, plan.Unions[i].File);
                try { if (File.Exists(f)) File.SetLastWriteTimeUtc(f, now); } catch (Exception) { }
            }
        }
        catch (Exception e) { _log?.Info($"LightmapBake: the area bake cache for {plan.Key:x16} could not be written -- {e.Message}"); }
    }

    /// <summary>Headless: the round trip of a two-rect union and the refusals.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "BakeCache.SelfCheck");
        const int uw = 32, uh = 16;
        var union = new byte[uw * uh * LightmapBake.TexelBytes];
        for (int i = 0; i < union.Length; i++) union[i] = (byte)(i * 7);
        var table = new[] { new Entry { Key = 0x1234, X = 8, Y = 4, W = 16, H = 8 }, new Entry { Key = 0x5678, X = 0, Y = 12, W = 32, H = 4 } };
        var ms = new MemoryStream();
        SerializeTo(ms, 3, 512, 256, uw, uh, table, union);
        byte[] blob = ms.ToArray();
        byte[]? back = Deserialize(new MemoryStream(blob), out Union bu, out Entry[]? bt, out string? why);
        check.Expect(back != null && why == null && bu.W == uw && bu.H == uh && back.AsSpan().SequenceEqual(union), "the union round-trips byte-identical");
        check.Expect(bu.Page == 3 && bu.X0 == 512 && bu.Y0 == 256, "the union's page and origin round-trip (v9: what lets an area plan upload it whole)");
        check.Expect(bt != null && bt.Length == 2 && bt[1].Key == 0x5678 && bt[1].Y == 12 && bt[0].W == 16, "the table round-trips");
        check.Expect(Deserialize(new MemoryStream(blob, 0, blob.Length / 2), out _, out _, out why) == null && why == "truncation", "a cut blob is refused as truncation");
        blob[4] ^= 1;
        check.Expect(Deserialize(new MemoryStream(blob), out _, out _, out why) == null && why == "version", "another version is refused as version");
        // the address of the block (A, B: 16 bytes a 4x4 block) or half-res texel (C: 4 bytes per 2x2) at (8, 4) of a 32x16
        // union, worked by hand: block row 1 of 8 blocks + block 2 = block 10 (160 B); C row 2 of 16 + 4 = texel 36 (144 B)
        check.Expect(LightmapBake.UnionOffset(0, 8, 4, uw, uh) == 160 && LightmapBake.UnionOffset(1, 8, 4, uw, uh) == 512 + 160
                     && LightmapBake.UnionOffset(2, 8, 4, uw, uh) == 1024 + 144, "a rect's first block or texel is addressed by plane, row and column of the union");
        var odd = new MemoryStream();
        SerializeTo(odd, 0, 0, 0, 30, 16, table, union);
        check.Expect(Deserialize(new MemoryStream(odd.ToArray()), out _, out _, out why) == null && why == "truncation", "a union that is not whole blocks is refused");
        var shifted = new MemoryStream();
        SerializeTo(shifted, 0, 514, 256, uw, uh, table, union);
        check.Expect(Deserialize(new MemoryStream(shifted.ToArray()), out _, out _, out why) == null && why == "truncation", "a union whose origin is off the block grid is refused");
        string lruDir = Path.Combine(Path.GetTempPath(), $"cx-bakecache-lru-{Environment.ProcessId}");
        try
        {
            Directory.CreateDirectory(lruDir);
            string blobPath = Path.Combine(lruDir, $"0001{Ext}");
            check.Expect(WriteBlobFile(blobPath, 3, 512, 256, uw, uh, table, union), "a page blob writes to disk for LRU check");
            var cache = new BakeCache();
            try
            {
                cache.Retarget(lruDir);
                cache.ProbeBatch([new ProbeReq(10, 0x1234, 16, 8)]);
                cache.DrainBatchForCheck();
                bool got1 = cache.TryTake(out int r1, out ulong k1, out UnionBuf? u1, out int x1, out int y1, out int uw1, out int uh1);
                nint d1 = u1?.Address ?? 0;
                check.Expect(got1 && r1 == 10 && k1 == 0x1234 && x1 == 8 && y1 == 4 && uw1 == uw && uh1 == uh
                             && u1 != null && d1 != 0 && u1.Span.SequenceEqual(union) && cache.Inflates == 1,
                    "first probe inflates the page blob once into native memory and returns the rect's placement");
                u1?.Release();

                cache.ProbeBatch([new ProbeReq(11, 0x5678, 32, 4)]);
                cache.DrainBatchForCheck();
                bool got2 = cache.TryTake(out int r2, out ulong k2, out UnionBuf? u2, out int x2, out int y2, out int uw2, out int uh2);
                check.Expect(got2 && r2 == 11 && k2 == 0x5678 && x2 == 0 && y2 == 12 && uw2 == uw && uh2 == uh
                             && u2 != null && d1 == u2.Address && cache.Inflates == 1,
                    "a subsequent probe into the same blob hits the bounded LRU with zero re-inflate");
                u2?.Release();

                // Fill past BlobCacheMaxEntries: the 5th distinct blob evicts the 1st and immediately reuses its native buffer
                for (int b = 2; b <= BlobCacheMaxEntries + 1; b++)
                {
                    ulong bKey = 0x10000UL + (ulong)b;
                    var bTable = new[] { new Entry { Key = bKey, X = 0, Y = 0, W = 16, H = 8 } };
                    string p = Path.Combine(lruDir, $"{b:D4}{Ext}");
                    check.Expect(WriteBlobFile(p, 0, 0, 0, uw, uh, bTable, union), $"extra blob {b} writes for pool reuse check");
                }
                cache.Retarget(lruDir);
                nint firstAddr = 0;
                nint fifthAddr = 0;
                for (int b = 1; b <= BlobCacheMaxEntries + 1; b++)
                {
                    ulong bKey = b == 1 ? 0x1234UL : 0x10000UL + (ulong)b;
                    cache.ProbeBatch([new ProbeReq(20 + b, bKey, 16, 8)]);
                    cache.DrainBatchForCheck();
                    bool okB = cache.TryTake(out _, out _, out UnionBuf? ub, out _, out _, out _, out _);
                    if (b == 1) firstAddr = ub?.Address ?? 0;
                    if (b == BlobCacheMaxEntries + 1) fifthAddr = ub?.Address ?? 0;
                    check.Expect(okB && ub != null && ub.Span.SequenceEqual(union), $"pooled probe {b} returned valid union bytes");
                    ub?.Release();
                }
                check.Expect(firstAddr != 0 && firstAddr == fifthAddr,
                    "evicting the oldest LRU union recycles its native buffer into the next inflate");

                // Given more page blobs than the index reads
                // When a rect of the oldest and one of the newest are asked for
                // Then the newest has it, and the oldest was not read
                bool Has(ulong key)
                {
                    cache.ProbeBatch([new ProbeReq(40, key, 16, 8)]);
                    cache.DrainBatchForCheck();
                    bool has = cache.TryTake(out _, out _, out UnionBuf? u, out _, out _, out _, out _) && u != null;
                    u?.Release();
                    return has;
                }
                int indexMax = cache._indexMax;
                cache._indexMax = 2;
                cache.Retarget(lruDir);
                check.Expect(Has(0x10000UL + BlobCacheMaxEntries + 1) && !Has(0x1234), "the index reads the newest page blobs, and no more than it may");
                cache._indexMax = indexMax;

                // Large (>85 KiB LOH threshold) union inflates off the managed heap with minimal managed allocation
                const int lw = 256, lh = 128;   // 256*128*3 = 98304 B (past LOH threshold)
                var bigUnion = new byte[lw * lh * LightmapBake.TexelBytes];
                for (int i = 0; i < bigUnion.Length; i++) bigUnion[i] = (byte)(i * 13);
                var bigTable = new[] { new Entry { Key = 0x99999UL, X = 0, Y = 0, W = 32, H = 32 } };
                string bigPath = Path.Combine(lruDir, $"9999{Ext}");
                check.Expect(WriteBlobFile(bigPath, 0, 0, 0, lw, lh, bigTable, bigUnion), "large blob writes for native LOH-free check");
                cache.Retarget(lruDir);
                cache.ProbeBatch([new ProbeReq(30, 0x1234, 16, 8)]);
                cache.DrainBatchForCheck();
                if (cache.TryTake(out _, out _, out UnionBuf? warm, out _, out _, out _, out _)) warm?.Release();
                AllocMark allocMark = AllocMark.Start();
                cache.ProbeBatch([new ProbeReq(31, 0x99999UL, 32, 32)]);
                cache.DrainBatchForCheck();
                long allocDelta = allocMark.Delta();
                bool gotBig = cache.TryTake(out int rBig, out _, out UnionBuf? uBig, out _, out _, out _, out _);
                check.Expect(gotBig && rBig == 31 && uBig != null && uBig.Span.SequenceEqual(bigUnion) && allocDelta < bigUnion.Length,
                    $"large union ({bigUnion.Length} B) inflates into native memory off the managed LOH (managed alloc {allocDelta} B)");
                uBig?.Release();

                cache.Drain();
                cache.DrainBatchForCheck();
                check.Expect(!cache.HasRetainedCache(),
                    "Drain releases both the LRU and every pooled native buffer immediately");
            }
            finally
            {
                cache.Drain();
                cache.DrainBatchForCheck();
            }
        }
        finally
        {
            try { Directory.Delete(lruDir, recursive: true); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        }
        log.Info(check.Ok ? "BakeCache.SelfCheck: passed" : "BakeCache.SelfCheck: FAILED -- see above");
        return check.Ok;
    }

    /// <summary>Synchronous single-batch drain for <see cref="SelfCheck"/> without starting the background thread.</summary>
    private void DrainBatchForCheck()
    {
        var batch = new List<Job>();
        lock (_gate)
        {
            if (_clearCacheRequested)
            {
                _clearCacheRequested = false;
                ReleaseRetainedCache();
            }
            while (_in.Count > 0) batch.Add(_in.Dequeue());
        }
        if (batch.Count > 0) Serve(batch);
    }
}

internal static partial class LightmapBake
{
    private static readonly BakeCache _cache = new();

    /// <summary>Byte offset of block-aligned (x, y) in a union readback: plane 0 = A and 1 = B, 16-byte blocks
    /// row-major; 2 = C, 4-byte half-res texels (2048x2048 page) row-major after both.</summary>
    internal static long UnionOffset(int plane, int x, int y, int uw, int uh)
        => BakeCacheNative.cxrs_bake_union_offset(plane, x, y, uw, uh);
}
