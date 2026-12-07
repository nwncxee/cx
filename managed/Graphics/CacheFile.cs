using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.IO;
using System.Threading;
using CX.Alloy.Mdl;
using Microsoft.Win32.SafeHandles;

namespace CX.Graphics;

/// <summary>One file of CX's on-disk caches (SPIR-V modules, the pipeline cache, mesh charts, lightmap bakes), read
/// whole and written whole behind a header holding the payload's length and hash. A file whose payload no longer
/// matches is damaged: deleted, read as a miss, and named once in cx.log. Writes go through a temporary name, so a
/// cut-short write never sits under the real one.</summary>
internal static class CacheFile
{
    /// <summary>The disk seam and the damaged files not yet reported.</summary>
    internal sealed class CacheFileState
    {
        internal Func<string, Stream>? Sink;
        internal readonly List<string> Damaged = new();
        internal long LastDamage;
        internal int WriteSeq;
    }

    private static CacheFileState _st = new();

    /// <summary>"CXCF" little-endian: the first four bytes of every cache file this release writes.</summary>
    private const uint Magic = 0x46435843;   // not-an-offset: the file's first four bytes
    /// <summary>Bumped with the header's layout.</summary>
    private const uint Format = 1;
    /// <summary>Magic, format, payload length, payload hash.</summary>
    private const int HeaderBytes = 24;

    /// <summary>Magic and format: the part of the header that says which release wrote the file.</summary>
    private const int IdBytes = 8;

    /// <summary>What a file on disk is to this release.</summary>
    private enum Verdict { Whole, Older, Damaged }

    /// <summary>Opens a file for writing in place of the disk; null is the disk.</summary>
    internal static Func<string, Stream>? Sink { set => _st.Sink = value; }

    /// <summary>The payload at <paramref name="path"/>, or null when there is none, it was written by an older release
    /// (deleted, silently), or it is damaged (deleted, and counted for <see cref="Report"/>). Never throws.</summary>
    internal static byte[]? Read(string path)
    {
        Verdict v;
        byte[]? payload = null;
        try
        {
            using var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read, 1 << 16, FileOptions.SequentialScan);
            long len = fs.Length;
            if (len > int.MaxValue) v = Verdict.Damaged;
            else if (len < HeaderBytes)
            {
                Span<byte> head = stackalloc byte[HeaderBytes];
                int got = ReadExact(fs, head[..(int)len]);
                v = Check(head[..got]);
            }
            else
            {
                Span<byte> head = stackalloc byte[HeaderBytes];
                int gotHead = ReadExact(fs, head);
                v = CheckHeader(head[..gotHead], len);
                if (v == Verdict.Whole)
                {
                    int payloadLen = (int)(len - HeaderBytes);
                    byte[] buf = payloadLen == 0 ? Array.Empty<byte>() : GC.AllocateUninitializedArray<byte>(payloadLen);
                    int got = ReadExact(fs, buf);
                    if (got == payloadLen && BinaryPrimitives.ReadUInt64LittleEndian(head[16..]) == MdlParser.ContentHash(buf))
                        payload = buf;
                    else
                        v = Verdict.Damaged;
                }
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return null; }
        if (v == Verdict.Whole) return payload;
        HandleBadFile(path, v);
        return null;
    }

    /// <summary>Read and verify the payload at <paramref name="path"/> into a caller-owned reusable
    /// <paramref name="scratch"/> buffer so repeated large-blob reads avoid LOH churn. On true, the verified payload
    /// sits at <c>scratch[offset..(offset + length)]</c>. Never throws.</summary>
    internal static bool ReadInto(string path, ref byte[]? scratch, out int offset, out int length)
    {
        offset = 0; length = 0;
        Verdict v;
        int got = 0;
        try
        {
            using var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read, 1 << 16, FileOptions.SequentialScan);
            long len = fs.Length;
            if (len > int.MaxValue) v = Verdict.Damaged;
            else if (len == 0) v = Verdict.Damaged;
            else
            {
                int need = (int)len;
                if (scratch == null || scratch.Length < need)
                {
                    int cap = need >= (1 << 16) ? (int)Math.Min(int.MaxValue, (long)need + (need >> 3)) : need;
                    scratch = GC.AllocateUninitializedArray<byte>(cap);
                }
                got = ReadExact(fs, scratch.AsSpan(0, need));
                v = Check(scratch.AsSpan(0, got));
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return false; }
        if (v == Verdict.Whole)
        {
            offset = HeaderBytes;
            length = got - HeaderBytes;
            return true;
        }
        HandleBadFile(path, v);
        return false;
    }

    private static int ReadExact(FileStream fs, Span<byte> dst)
    {
        int got = 0;
        while (got < dst.Length)
        {
            int k = fs.Read(dst[got..]);
            if (k <= 0) break;
            got += k;
        }
        return got;
    }

    private static Verdict CheckHeader(ReadOnlySpan<byte> head, long fileLen)
    {
        ReadOnlySpan<byte> id = head[..Math.Min(head.Length, IdBytes)];
        if (id.IndexOfAnyExcept((byte)0) < 0) return Verdict.Damaged;
        if (id.Length < IdBytes) return id.Length >= 4 && BinaryPrimitives.ReadUInt32LittleEndian(id) == Magic ? Verdict.Damaged : Verdict.Older;
        if (!Ours(id)) return Verdict.Older;
        if (head.Length < HeaderBytes || fileLen < HeaderBytes
            || BinaryPrimitives.ReadUInt64LittleEndian(head[8..]) != (ulong)(fileLen - HeaderBytes))
            return Verdict.Damaged;
        return Verdict.Whole;
    }

    private static void HandleBadFile(string path, Verdict v)
    {
        try { File.Delete(path); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
        if (v == Verdict.Damaged)
        {
            var st = _st;
            lock (st.Damaged) { st.Damaged.Add(Path.GetFileName(path)); st.LastDamage = System.Diagnostics.Stopwatch.GetTimestamp(); }
        }
    }

    /// <summary>A file of this format whose length and hash still match its payload is whole. Zeros where the header
    /// should be (a placeholder a sync tool never filled), a file cut inside its magic and format, or this format's header
    /// over the wrong payload is damaged; anything else was written by another release.</summary>
    private static Verdict Check(ReadOnlySpan<byte> file)
    {
        Verdict hv = CheckHeader(file[..Math.Min(file.Length, HeaderBytes)], file.Length);
        if (hv != Verdict.Whole) return hv;
        return BinaryPrimitives.ReadUInt64LittleEndian(file[16..]) == MdlParser.ContentHash(file[HeaderBytes..]) ? Verdict.Whole : Verdict.Damaged;
    }

    /// <summary>Whether <paramref name="head"/> opens with this format's magic and format number.</summary>
    private static bool Ours(ReadOnlySpan<byte> head) =>
        BinaryPrimitives.ReadUInt32LittleEndian(head) == Magic && BinaryPrimitives.ReadUInt32LittleEndian(head[4..]) == Format;

    /// <summary>Whether <paramref name="s"/> opens with this format's header; on true it stands at the payload. For a
    /// reader that wants the start of a payload without the whole file (the bake index).</summary>
    internal static bool Framed(Stream s)
    {
        Span<byte> head = stackalloc byte[HeaderBytes];
        return s.Read(head) == HeaderBytes && Ours(head);
    }

    /// <summary>Put <paramref name="payload"/> at <paramref name="path"/> through a temporary beside it; false when it
    /// did not land, and then nothing of it is left behind.</summary>
    internal static bool Write(string path, ReadOnlySpan<byte> payload)
    {
        int seq = Interlocked.Increment(ref _st.WriteSeq);
        string tmp = $"{path}.{Environment.ProcessId}.{seq}.tmp";
        Span<byte> head = stackalloc byte[HeaderBytes];
        BinaryPrimitives.WriteUInt32LittleEndian(head, Magic);
        BinaryPrimitives.WriteUInt32LittleEndian(head[4..], Format);
        BinaryPrimitives.WriteUInt64LittleEndian(head[8..], (ulong)payload.Length);
        BinaryPrimitives.WriteUInt64LittleEndian(head[16..], MdlParser.ContentHash(payload));
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            using (Stream s = _st.Sink?.Invoke(tmp) ?? new FileStream(tmp, FileMode.CreateNew, FileAccess.Write, FileShare.None))
            {
                s.Write(head);
                s.Write(payload);
            }
            File.Move(tmp, path, overwrite: true);
            return true;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or NotSupportedException)
        {
            try { File.Delete(tmp); } catch (Exception d) when (d is IOException or UnauthorizedAccessException) { }
            return false;
        }
    }

    /// <summary>The cx.log line naming the damaged files thrown away since the last report, or null when there were none.</summary>
    internal static string? Report() => ReportSettled(long.MaxValue);

    /// <summary>How long the tally waits for more damage before it reports: an area's reads land over many frames,
    /// and one line names them all.</summary>
    private static readonly long Quiet = System.Diagnostics.Stopwatch.Frequency * 2;

    /// <summary>The line naming the damaged files thrown away since the last report, once none has turned up for
    /// <see cref="Quiet"/>; null before then or when there were none. Called every frame, so it allocates nothing while
    /// there is nothing to say.</summary>
    internal static string? ReportSettled(long now)
    {
        var st = _st;
        lock (st.Damaged)
        {
            if (st.Damaged.Count == 0 || now - st.LastDamage < Quiet) return null;
            string line = $"CacheFile: {st.Damaged.Count} damaged cache file(s) thrown away and rebuilt: {string.Join(", ", st.Damaged)}";
            st.Damaged.Clear();
            return line;
        }
    }

    /// <summary>Forget the seam and the tally.</summary>
    internal static void Reset() => _st = new();
}

/// <summary>Content-addressed (160-bit SHA-1), two-slot append-only pack cache for contiguous random-access reads of
/// small immutable blobs (such as foreground NWSync <c>.mdl</c>/<c>.mtr</c> payloads). Lives alongside
/// <see cref="CacheFile"/> so every record carries magic, key, length, and <see cref="MdlParser.ContentHash"/>
/// verification; any read error or corruption drops the entry and returns a miss.</summary>
internal sealed class CachePack : IDisposable
{
    /// <summary>160-bit SHA-1 key split into three unsigned integers (zero string allocations on lookup).</summary>
    internal readonly record struct PackKey(ulong A, ulong B, uint C);

    private readonly record struct Entry(byte Slot, long Offset, int Length, ulong Hash);

    /// <summary>"CXSP" little-endian pack file magic.</summary>
    private const uint FileMagic = 0x50535843;   // not-an-offset: pack file magic
    /// <summary>"CXSR" little-endian record magic.</summary>
    private const uint RecMagic = 0x52535843;   // not-an-offset: pack record magic
    private const uint Format = 1;
    private const int FileHeaderBytes = 16;
    internal const int RecHeaderBytes = 40;
    /// <summary>Default per-slot ceiling (256 MiB x 2 slots = 512 MiB total).</summary>
    internal const long DefaultSlotMaxBytes = 256L << 20;
    /// <summary>Maximum payload size accepted into the pack.</summary>
    internal const int MaxRecordBytes = 32 << 20;
    private const long MaxQueuedBytes = 16L << 20;
    private const int PauseWaitMs = 250;

    private readonly string[] _paths;
    private readonly long _slotMaxBytes;
    private readonly Func<bool>? _shouldPause;
    private readonly Action? _beforeIo;
    private readonly Action? _afterIo;

    private readonly object _indexLock = new();
    private readonly Dictionary<PackKey, Entry> _index = new();
    private readonly SafeFileHandle?[] _handles = new SafeFileHandle?[2];
    private volatile bool _ready;
    private volatile bool _disposed;

    private readonly object _writeGate = new();
    private readonly Queue<(PackKey Key, byte[] Data)> _writes = new();
    private readonly HashSet<PackKey> _queuedKeys = new();
    private long _queuedBytes;
    private bool _writing;
    private byte _activeSlot;
    private long _writePos = FileHeaderBytes;
    private readonly Thread _worker;

    private CachePack(string basePath, long slotMaxBytes, Func<bool>? shouldPause, Action? beforeIo, Action? afterIo)
    {
        _paths = [basePath + ".0", basePath + ".1"];
        _slotMaxBytes = Math.Max(slotMaxBytes, FileHeaderBytes + RecHeaderBytes + 64);
        _shouldPause = shouldPause;
        _beforeIo = beforeIo;
        _afterIo = afterIo;
        _worker = new Thread(RunWorker)
        {
            IsBackground = true,
            Name = "cx-pack-io",
            Priority = ThreadPriority.BelowNormal,
        };
        _worker.Start();
    }

    /// <summary>Open or create a two-slot pack at <paramref name="basePath"/> (<c>.0</c> / <c>.1</c>) and index it
    /// asynchronously on a background thread so boot never stalls.</summary>
    internal static CachePack Open(string basePath, long slotMaxBytes = DefaultSlotMaxBytes,
                                   Func<bool>? shouldPause = null, Action? beforeIo = null, Action? afterIo = null)
        => new(basePath, slotMaxBytes, shouldPause, beforeIo, afterIo);

    /// <summary>True once startup indexing finished and reads may hit the pack.</summary>
    internal bool Ready => _ready;

    /// <summary>Lock-free contiguous read of <paramref name="key"/> into caller-owned <paramref name="scratch"/>.
    /// On true, verified payload bytes sit at <c>scratch[offset..(offset + length)]</c>.</summary>
    internal bool TryRead(PackKey key, ref byte[]? scratch, out int offset, out int length)
    {
        offset = 0; length = 0;
        if (!_ready || _disposed) return false;
        Entry e;
        SafeFileHandle? h;
        lock (_indexLock)
        {
            if (!_index.TryGetValue(key, out e)) return false;
            h = _handles[e.Slot];
        }
        if (h == null || h.IsClosed || h.IsInvalid) return false;
        if (e.Length <= 0 || e.Length > MaxRecordBytes) return false;
        int total = RecHeaderBytes + e.Length;
        if (scratch == null || scratch.Length < RecHeaderBytes || scratch.Length - RecHeaderBytes < e.Length)
            scratch = GC.AllocateUninitializedArray<byte>(total + (total >> 3));
        try
        {
            int got = ReadExact(h, scratch.AsSpan(0, total), e.Offset);
            if (got != total) { DropCorrupt(key, e); return false; }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ObjectDisposedException)
        {
            return false;
        }
        ReadOnlySpan<byte> hdr = scratch.AsSpan(0, RecHeaderBytes);
        if (BinaryPrimitives.ReadUInt32LittleEndian(hdr) != RecMagic
            || BinaryPrimitives.ReadInt32LittleEndian(hdr[4..]) != e.Length
            || BinaryPrimitives.ReadUInt64LittleEndian(hdr[8..]) != key.A
            || BinaryPrimitives.ReadUInt64LittleEndian(hdr[16..]) != key.B
            || BinaryPrimitives.ReadUInt32LittleEndian(hdr[24..]) != key.C)
        {
            DropCorrupt(key, e);
            return false;
        }
        ulong storedHash = BinaryPrimitives.ReadUInt64LittleEndian(hdr[32..]);
        ReadOnlySpan<byte> payload = scratch.AsSpan(RecHeaderBytes, e.Length);
        if (storedHash != e.Hash || MdlParser.ContentHash(payload) != storedHash)
        {
            DropCorrupt(key, e);
            return false;
        }
        offset = RecHeaderBytes;
        length = e.Length;
        return true;
    }

    /// <summary>Queue an already-copied payload buffer for asynchronous append. Never blocks; drops silently if
    /// already indexed, already queued, too large, or past the in-flight queue budget.</summary>
    internal bool EnqueueOwned(PackKey key, byte[] ownedPayload)
    {
        if (_disposed || ownedPayload.Length == 0 || ownedPayload.Length > MaxRecordBytes) return false;
        lock (_indexLock) if (_index.ContainsKey(key)) return false;
        lock (_writeGate)
        {
            if (_disposed || ownedPayload.Length > MaxQueuedBytes - _queuedBytes || !_queuedKeys.Add(key))
                return false;
            _writes.Enqueue((key, ownedPayload));
            _queuedBytes += ownedPayload.Length;
            Monitor.PulseAll(_writeGate);
            return true;
        }
    }

    /// <summary>Wait for startup indexing and all queued writes to land on disk. Self-check only.</summary>
    internal bool FlushForCheck(int timeoutMs)
    {
        long deadline = Environment.TickCount64 + timeoutMs;
        lock (_writeGate)
        {
            while (!_disposed && (!_ready || _writes.Count > 0 || _writing))
            {
                int left = (int)(deadline - Environment.TickCount64);
                if (left <= 0) return false;
                Monitor.Wait(_writeGate, Math.Min(left, 25));
            }
            return _ready && _writes.Count == 0 && !_writing;
        }
    }

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;
        _ready = false;
        lock (_writeGate) Monitor.PulseAll(_writeGate);
        if (Thread.CurrentThread != _worker) _worker.Join(3000);
        lock (_indexLock)
        {
            for (int i = 0; i < 2; i++) { _handles[i]?.Dispose(); _handles[i] = null; }
            _index.Clear();
        }
    }

    private void DropCorrupt(PackKey key, Entry expected)
    {
        lock (_indexLock)
            if (_index.TryGetValue(key, out Entry cur) && cur == expected) _index.Remove(key);
    }

    private void RunWorker()
    {
        if (!InitSlots())
        {
            lock (_writeGate) { _ready = false; _writes.Clear(); _queuedKeys.Clear(); _queuedBytes = 0; Monitor.PulseAll(_writeGate); }
            return;
        }
        while (true)
        {
            PackKey key;
            byte[] data;
            lock (_writeGate)
            {
                while (!_disposed && (_writes.Count == 0 || (_shouldPause?.Invoke() ?? false)))
                {
                    if (_writes.Count > 0 && (_shouldPause?.Invoke() ?? false)) Monitor.Wait(_writeGate, PauseWaitMs);
                    else Monitor.Wait(_writeGate);
                }
                if (_disposed) return;
                (key, data) = _writes.Dequeue();
                _queuedKeys.Remove(key);
                _queuedBytes -= data.Length;
                _writing = true;
            }
            try { AppendRecord(key, data); }
            catch (Exception) { }
            finally
            {
                lock (_writeGate) { _writing = false; Monitor.PulseAll(_writeGate); }
            }
        }
    }

    private bool InitSlots()
    {
        try
        {
            string? dir = Path.GetDirectoryName(_paths[0]);
            if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);

            SafeFileHandle h0 = File.OpenHandle(_paths[0], FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.ReadWrite, FileOptions.None);
            SafeFileHandle h1 = File.OpenHandle(_paths[1], FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.ReadWrite, FileOptions.None);
            lock (_indexLock) { _handles[0] = h0; _handles[1] = h1; }

            ulong gen0 = ReadSlotGen(h0), gen1 = ReadSlotGen(h1);
            if (gen0 == 0 && gen1 == 0) { gen0 = 1; ResetSlot(h0, gen0); ResetSlot(h1, 0); }
            byte active = gen1 > gen0 ? (byte)1 : (byte)0;
            byte older = (byte)(active ^ 1);
            ulong activeGen = active == 1 ? gen1 : gen0;

            SafeFileHandle hActive = active == 0 ? h0 : h1;
            SafeFileHandle hOlder = older == 0 ? h0 : h1;

            var activeEntries = new List<(PackKey Key, Entry Entry)>();
            long activeEnd = ScanSlot(hActive, active, activeGen, activeEntries);

            long rotateAt = _slotMaxBytes - (_slotMaxBytes >> 3);
            if (activeEnd >= rotateAt)
            {
                // Rotate on startup: keep the full active slot read-only as older, and reset the older slot with gen+1.
                ResetSlot(hOlder, activeGen + 1);
                lock (_indexLock)
                    for (int i = 0; i < activeEntries.Count; i++) _index[activeEntries[i].Key] = activeEntries[i].Entry;
                _activeSlot = older;
                _writePos = FileHeaderBytes;
            }
            else
            {
                var olderEntries = new List<(PackKey Key, Entry Entry)>();
                ulong olderGen = older == 1 ? gen1 : gen0;
                _ = ScanSlot(hOlder, older, olderGen, olderEntries);
                lock (_indexLock)
                {
                    for (int i = 0; i < olderEntries.Count; i++) _index[olderEntries[i].Key] = olderEntries[i].Entry;
                    for (int i = 0; i < activeEntries.Count; i++) _index[activeEntries[i].Key] = activeEntries[i].Entry;
                }
                _activeSlot = active;
                _writePos = activeEnd;
            }
            lock (_writeGate) { _ready = true; Monitor.PulseAll(_writeGate); }
            return true;
        }
        catch (Exception)
        {
            return false;
        }
    }

    private static ulong ReadSlotGen(SafeFileHandle h)
    {
        if (RandomAccess.GetLength(h) < FileHeaderBytes) return 0;
        Span<byte> fhdr = stackalloc byte[FileHeaderBytes];
        if (ReadExact(h, fhdr, 0) != FileHeaderBytes
            || BinaryPrimitives.ReadUInt32LittleEndian(fhdr) != FileMagic
            || BinaryPrimitives.ReadUInt32LittleEndian(fhdr[4..]) != Format)
            return 0;
        return BinaryPrimitives.ReadUInt64LittleEndian(fhdr[8..]);
    }

    private long ScanSlot(SafeFileHandle h, byte slot, ulong gen, List<(PackKey Key, Entry Entry)> entries)
    {
        long fileLen = RandomAccess.GetLength(h);
        if (fileLen < FileHeaderBytes) { ResetSlot(h, gen); return FileHeaderBytes; }
        Span<byte> fhdr = stackalloc byte[FileHeaderBytes];
        if (ReadExact(h, fhdr, 0) != FileHeaderBytes
            || BinaryPrimitives.ReadUInt32LittleEndian(fhdr) != FileMagic
            || BinaryPrimitives.ReadUInt32LittleEndian(fhdr[4..]) != Format)
        {
            ResetSlot(h, gen);
            return FileHeaderBytes;
        }
        Span<byte> rhdr = stackalloc byte[RecHeaderBytes];
        long pos = FileHeaderBytes;
        while (pos <= fileLen - RecHeaderBytes)
        {
            if (ReadExact(h, rhdr, pos) != RecHeaderBytes) break;
            if (BinaryPrimitives.ReadUInt32LittleEndian(rhdr) != RecMagic) break;
            int payloadLen = BinaryPrimitives.ReadInt32LittleEndian(rhdr[4..]);
            if (payloadLen <= 0 || payloadLen > MaxRecordBytes) break;
            long avail = fileLen - pos;
            if (avail < RecHeaderBytes || payloadLen > avail - RecHeaderBytes) break;
            var key = new PackKey(
                BinaryPrimitives.ReadUInt64LittleEndian(rhdr[8..]),
                BinaryPrimitives.ReadUInt64LittleEndian(rhdr[16..]),
                BinaryPrimitives.ReadUInt32LittleEndian(rhdr[24..]));
            ulong hash = BinaryPrimitives.ReadUInt64LittleEndian(rhdr[32..]);
            entries.Add((key, new Entry(slot, pos, payloadLen, hash)));
            pos += RecHeaderBytes;
            pos += payloadLen;
        }
        if (pos < fileLen) RandomAccess.SetLength(h, pos);
        return pos;
    }

    private static void ResetSlot(SafeFileHandle h, ulong gen)
    {
        Span<byte> fhdr = stackalloc byte[FileHeaderBytes];
        BinaryPrimitives.WriteUInt32LittleEndian(fhdr, FileMagic);
        BinaryPrimitives.WriteUInt32LittleEndian(fhdr[4..], Format);
        BinaryPrimitives.WriteUInt64LittleEndian(fhdr[8..], gen);
        RandomAccess.SetLength(h, 0);
        RandomAccess.Write(h, fhdr, 0);
    }

    private void AppendRecord(PackKey key, byte[] payload)
    {
        lock (_indexLock) if (_index.ContainsKey(key)) return;
        SafeFileHandle? h;
        lock (_indexLock) h = _handles[_activeSlot];
        if (h == null || h.IsClosed || h.IsInvalid) return;
        long need = RecHeaderBytes;
        if (payload.Length > _slotMaxBytes - _writePos - need) return;

        ulong hash = MdlParser.ContentHash(payload);
        Span<byte> rhdr = stackalloc byte[RecHeaderBytes];
        BinaryPrimitives.WriteUInt32LittleEndian(rhdr, RecMagic);
        BinaryPrimitives.WriteInt32LittleEndian(rhdr[4..], payload.Length);
        BinaryPrimitives.WriteUInt64LittleEndian(rhdr[8..], key.A);
        BinaryPrimitives.WriteUInt64LittleEndian(rhdr[16..], key.B);
        BinaryPrimitives.WriteUInt32LittleEndian(rhdr[24..], key.C);
        BinaryPrimitives.WriteUInt32LittleEndian(rhdr[28..], 0u);
        BinaryPrimitives.WriteUInt64LittleEndian(rhdr[32..], hash);

        long recOff = _writePos;
        _beforeIo?.Invoke();
        try
        {
            RandomAccess.Write(h, rhdr, recOff);
            RandomAccess.Write(h, payload, recOff + RecHeaderBytes);
        }
        finally { _afterIo?.Invoke(); }

        _writePos = recOff + RecHeaderBytes + payload.Length;
        lock (_indexLock) _index[key] = new Entry(_activeSlot, recOff, payload.Length, hash);
    }

    /// <summary>Flip one byte in a pack file on disk to test hash verification and corruption fallback. Self-check only.</summary>
    internal static void FlipByteForCheck(string path, long offset)
    {
        using SafeFileHandle h = File.OpenHandle(path, FileMode.Open, FileAccess.ReadWrite, FileShare.ReadWrite);
        Span<byte> b = stackalloc byte[1];
        if (RandomAccess.Read(h, b, offset) != 1) return;
        b[0] ^= 0xFF;
        RandomAccess.Write(h, b, offset);
    }

    private static int ReadExact(SafeFileHandle h, Span<byte> dst, long offset)
    {
        int got = 0;
        while (got < dst.Length)
        {
            int k = RandomAccess.Read(h, dst[got..], offset + got);
            if (k <= 0) break;
            got += k;
        }
        return got;
    }
}
