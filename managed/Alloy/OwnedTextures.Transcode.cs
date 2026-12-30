using System;
using System.Collections.Concurrent;
using System.Diagnostics;
using System.Threading;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The BCn transcode and its census: decoded cells are encoded on the <c>cx-bcn</c> thread and uploaded
/// per frame under a Rust-verified anti-starvation drip budget.</summary>
internal static unsafe partial class OwnedTextures
{
    private sealed class TransJob
    {
        public ulong Key; public int Etid; public uint Src; public long Bytes; public int Ctx;
        public int Levels; public readonly int[] Lw = new int[MaxLevels], Lh = new int[MaxLevels];
        public readonly long[] Off = new long[MaxLevels];
        public byte[] Pixels = Array.Empty<byte>();
        public byte[] Blocks = Array.Empty<byte>();
        public bool Bc3; public long Compressed;
        public bool Chained;
        public bool FailedEncode;
    }

    internal const float CoverageAlpha = 0.2f;
    private const int BcnFailCap = 3;
    /// <summary>A texture of at most this many texels is never block compressed: without mips, and with them.</summary>
    private const int WholeTexels = 512 * 512, WholeMipTexels = 64 * 128;
    private const int CensusSettle = 300;

    private static readonly ConcurrentQueue<TransJob> _encodeQ = new(), _encodedQ = new();
    private static long _transMainTicks, _transEncodeTicks;
    private static Thread? _encoder;
    private static readonly SemaphoreSlim _encodeWake = new(0, int.MaxValue);

    /// <summary>The funnel's RGBA, straight to the encoder. Takes ownership of <paramref name="pixels"/>.</summary>
    private static void EnqueueTranscode(ulong key, int etid, uint src, long bytes, byte[] pixels, int w, int h, bool mips)
    {
        if (!RustHost.P19TexTransEnqueue(key, w, h, pixels.Length, out int ctx))
        {
            TexScan.PixelPool.Return(pixels);
            return;
        }
        var job = new TransJob { Key = key, Etid = etid, Src = src, Bytes = bytes, Ctx = ctx, Pixels = pixels };
        fixed (int* lw = job.Lw, lh = job.Lh) fixed (long* off = job.Off)
            job.Levels = TexScan.Chain(w, h, mips, MaxLevels, lw, lh, off, out _);
        if (_encoder == null)
        {
            _encoder = new Thread(EncodeLoop) { IsBackground = true, Name = "cx-bcn", Priority = ThreadPriority.BelowNormal };
            _encoder.Start();
        }
        _encodeQ.Enqueue(job);
        _encodeWake.Release();
    }

    /// <summary>One frame's uploads of finished jobs on the main thread. Stale jobs do not consume live GPU
    /// upload budget, while a Rust-verified per-frame stale cap bounds work.</summary>
    private static void DripTranscodes()
    {
        RustOwnedTransSnap snap = RustHost.P19TexTransSnap();
        if (!FramePump.Available || snap.InFlight == 0 || snap.Budget <= 0) return;
        long t0 = FrameZones.Now;
        int spent = 0, stale = 0;
        while (spent < snap.Budget && _encodedQ.TryDequeue(out TransJob? job))
        {
            long ts = FrameZones.Now;
            bool wasLive = UploadJob(job);
            if (wasLive) FrameZones.Add(FrameZones.Zone.BcnUp, ts);
            RustTranscodeDripStepOut step = RustHost.P19TexTransDripStep(spent, snap.Budget, stale, wasLive);
            spent = step.NewSpent;
            stale = step.NewStale;
            if (step.ShouldContinue == 0) break;
        }
        FrameZones.Add(FrameZones.Zone.Bcn, t0);
        _transMainTicks += FrameZones.Now - t0;
    }

    private static void EncodeLoop()
    {
        Affinity.ClearThis();
        while (true)
        {
            _encodeWake.Wait();
            while (_encodeQ.TryDequeue(out TransJob? job))
            {
                long t0 = FrameZones.Now;
                long blk = 0;
                bool valid = job.Levels > 0 && job.Levels <= MaxLevels;
                for (int i = 0; valid && i < job.Levels; i++)
                {
                    long lvl = RustHost.P19TexDdsLevelSize(job.Lw[i], job.Lh[i], 4);
                    if (lvl <= 0 || blk > int.MaxValue - lvl) { valid = false; break; }
                    blk += lvl;
                }
                if (!valid || blk <= 0 || blk > int.MaxValue)
                {
                    job.FailedEncode = true;
                    _encodedQ.Enqueue(job);
                    continue;
                }
                job.Blocks = TexScan.PixelPool.Rent((int)blk);
                fixed (byte* px = job.Pixels)
                fixed (int* lw = job.Lw, lh = job.Lh) fixed (long* offs = job.Off)
                {
                    job.Chained = job.Levels > 1 && MipChain.Chained(job.Pixels.AsSpan(), job.Lw[0], job.Lh[0]);
                    if (!job.Chained) TexScan.BuildMips(px, job.Levels, lw, lh, offs);
                    bool bc3 = false;
                    long l0Bytes = (long)job.Lw[0] * job.Lh[0] * 4;
                    long end = Math.Min(l0Bytes, job.Pixels.Length);
                    for (long i = 3; i < end; i += 4)
                        if (px[i] != 255) { bc3 = true; break; }
                    long off = 0;
                    for (int i = 0; i < job.Levels; i++)
                    {
                        long srcBytes = (long)job.Lw[i] * job.Lh[i] * 4;
                        long dstBytes = RustHost.P19TexDdsLevelSize(job.Lw[i], job.Lh[i], bc3 ? 4 : 3);
                        if (srcBytes <= 0 || dstBytes <= 0 || job.Off[i] < 0 || job.Off[i] + srcBytes > job.Pixels.Length || off + dstBytes > job.Blocks.Length)
                        {
                            job.FailedEncode = true;
                            break;
                        }
                        BcnEncode.EncodeLevel(job.Pixels.AsSpan((int)job.Off[i], (int)srcBytes), job.Lw[i], job.Lh[i], bc3,
                                              job.Blocks.AsSpan((int)off, (int)dstBytes));
                        job.Off[i] = off;
                        off += dstBytes;
                    }
                    job.Bc3 = bc3; job.Compressed = off;
                }
                Interlocked.Add(ref _transEncodeTicks, FrameZones.Now - t0);
                _encodedQ.Enqueue(job);
            }
        }
    }

    /// <summary>Upload one finished job and always release its buffers. Returns true when a live upload ran.</summary>
    private static bool UploadJob(TransJob job)
    {
        try { return Upload(job); }
        finally { Release(job); }
    }

    private static void Release(TransJob job)
    {
        RustHost.P19TexTransRelease(job.Key, job.Ctx, job.Pixels.Length);
        TexScan.PixelPool.Return(job.Pixels);
        if (job.Blocks.Length > 0) TexScan.PixelPool.Return(job.Blocks);
    }

    private static void DropTranscodes()
    {
        while (_encodeQ.TryDequeue(out TransJob? job)) { RustHost.P19TexTransNoteStale(); Release(job); }
        while (_encodedQ.TryDequeue(out TransJob? job)) { RustHost.P19TexTransNoteStale(); Release(job); }
    }

    private static bool Upload(TransJob job)
    {
        if (job.FailedEncode) { RustHost.P19TexTransNoteStale(); return false; }
        if (!RustHost.P19TexTransCheckLive(job.Key, job.Ctx, job.Src)) return false;
        uint dst = VkTextures.NewName();
        if (dst == 0) return true;
        bool scanned = RustHost.P19TexTryStat((int)job.Src, out RustOwnedTexStatPod st);
        MirrorTranscode(job.Src, dst, job.Bc3, job.Levels, job.Lw, job.Lh, job.Off, job.Blocks);
        if (!VkTextures.Has(dst))
        {
            if (RustHost.P19TexTransNoteFail(out int fails))
                _log?.Info($"OwnedTextures: BCn transcode DISABLED -- {fails} device refusals; uploads stay raw until the next device");
            return true;
        }
        Replace(job.Key, job.Etid, dst, job.Compressed, preserveIdle: true);
        RustHost.P19TexSetStat(dst, scanned, st.Holes, st.Graded);
        FrameZones.Count(FrameZones.Ev.Transcode);
        RustHost.P19TexTransNoteDone(job.Bytes, job.Compressed, job.Chained);
        return true;
    }

    internal static string TranscodeNote()
    {
        RustOwnedTransSnap s = RustHost.P19TexTransSnap();
        return $"transcode: {s.Done} done, {s.InFlight} in flight, {s.Stale} stale, {s.Failed} failed, {s.Dropped} dropped past the queue, {s.Budget} upload(s)/frame, session {_transMainTicks * 1000.0 / Stopwatch.Frequency:F0} ms main + {Interlocked.Read(ref _transEncodeTicks) * 1000.0 / Stopwatch.Frequency:F0} ms encoder";
    }

    // ---- Rust-backed census property adapters (preserve SelfCheck.cs surface cleanly) ----

    private static int _censusRaw
    {
        get => RustHost.P19TexCensusGet().Raw;
        set { var s = RustHost.P19TexCensusGet(); s.Raw = value; RustHost.P19TexCensusSet(in s); }
    }
    private static int _censusBcn
    {
        get => RustHost.P19TexCensusGet().Bcn;
        set { var s = RustHost.P19TexCensusGet(); s.Bcn = value; RustHost.P19TexCensusSet(in s); }
    }
    private static int _censusTrans
    {
        get => RustHost.P19TexCensusGet().Trans;
        set { var s = RustHost.P19TexCensusGet(); s.Trans = value; RustHost.P19TexCensusSet(in s); }
    }
    private static long _censusRawBytes
    {
        get => RustHost.P19TexCensusGet().RawBytes;
        set { var s = RustHost.P19TexCensusGet(); s.RawBytes = value; RustHost.P19TexCensusSet(in s); }
    }
    private static long _censusBcnBytes
    {
        get => RustHost.P19TexCensusGet().BcnBytes;
        set { var s = RustHost.P19TexCensusGet(); s.BcnBytes = value; RustHost.P19TexCensusSet(in s); }
    }
    private static long _censusSaved
    {
        get => RustHost.P19TexCensusGet().SavedBytes;
        set { var s = RustHost.P19TexCensusGet(); s.SavedBytes = value; RustHost.P19TexCensusSet(in s); }
    }
    private static int _censusGrid
    {
        get => RustHost.P19TexCensusGet().Grid;
        set { var s = RustHost.P19TexCensusGet(); s.Grid = value; RustHost.P19TexCensusSet(in s); }
    }
    private static int _censusGridCells
    {
        get => RustHost.P19TexCensusGet().GridCells;
        set { var s = RustHost.P19TexCensusGet(); s.GridCells = value; RustHost.P19TexCensusSet(in s); }
    }
    private static long _censusGridBytes
    {
        get => RustHost.P19TexCensusGet().GridBytes;
        set { var s = RustHost.P19TexCensusGet(); s.GridBytes = value; RustHost.P19TexCensusSet(in s); }
    }
    private static int _censusLastUpload
    {
        get => RustHost.P19TexCensusGet().LastUpload;
        set { var s = RustHost.P19TexCensusGet(); s.LastUpload = value; RustHost.P19TexCensusSet(in s); }
    }
    private static bool _censusReported
    {
        get => RustHost.P19TexCensusGet().Reported != 0;
        set { var s = RustHost.P19TexCensusGet(); s.Reported = value ? (byte)1 : (byte)0; RustHost.P19TexCensusSet(in s); }
    }

    private static void Census(IntPtr tex, long bytes, long transSaved, int gridN, int cell)
        => CensusTally(new CAurTextureBasic(tex).CompressedSize > 0, bytes, transSaved, gridN, cell);

    private static void CensusTally(bool bcn, long bytes, long transSaved, int gridN = 1, int cell = 0)
        => RustHost.P19TexCensusTally(bcn, bytes, transSaved, gridN, cell);

    private static void CensusSettleCheck()
    {
        if (!RustHost.P19TexCensusSettleCheck(out RustOwnedCensusSnap c)) return;
        int total = c.Raw + c.Bcn;
        long totalBytes = c.RawBytes + c.BcnBytes;
        _log?.Info($"OwnedTextures: [census] area settled -- {c.Raw}/{total} textures "
                 + $"({100 * c.Raw / total}%) came down the UNCOMPRESSED path (basic+0x70==0), "
                 + $"{c.RawBytes / OneMiB}MiB of {totalBytes / OneMiB}MiB resident "
                 + $"({(totalBytes == 0 ? 0 : 100 * c.RawBytes / totalBytes)}% of VRAM)"
                 + (c.Trans == 0 ? " -- #265: this share is the BCn-transcode prize"
                    : $"; #265 transcoded {c.Trans} of them to BCn, saving {c.SavedBytes / OneMiB}MiB"));
        _log?.Info($"OwnedTextures: [census] #266 grids -- {c.Grid} textures are numX*numY>1, "
                 + $"de-atlased into {c.GridCells} GL textures ({c.GridBytes / OneMiB}MiB)"
                 + (c.Grid == 0 ? "; the array-texture path buys nothing here" : ""));
    }

    private static void HighWater()
    {
        if (!RustHost.P19TexHighWaterCheck()) return;
        RustOwnedStatsSnap s = RustHost.P19TexGetStatsSnap();
        _log?.Info($"OwnedTextures: [vram] high-water {s.PeakBytes / OneMiB}MiB across {s.PeakCount} " +
                   $"owned textures (uploads {s.Uploads}, re-uploads {s.Reuploads}, borrowed {s.BorrowedCount}" +
                   (_pltOnGpu == null ? ", GPU-PLT NOT FORCED OFF (symbol unresolved)"
                                      : s.PltForced == 0 ? "" : $", GPU-PLT re-cleared {s.PltForced}x")
                   + ")");
    }
}
