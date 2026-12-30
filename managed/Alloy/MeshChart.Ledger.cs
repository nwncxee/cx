using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.IO.Enumeration;
using System.Threading;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The chart LEDGER: one file per mesh content under <c>charts/</c> in CX's cache folder -- versioned
/// header, content key, per-vertex source index + chart UV in atlas texel units, the split index run, atlas size.
/// Serialization, header/UV/bounds validation, budget arithmetic, and oldest-first prune planning run in
/// Verus-verified Rust (<c>cx_core::alloy::async_jobs::jobs_lod</c>).</summary>
internal static partial class MeshChart
{
    /// <summary>Bumped with the header, UV units, <see cref="AtlasTexelsPerUnit"/>, or LOD simplifier changes: an
    /// older file misses. v9 bounds what a level may be off by in pixels and by how close other surfaces are
    /// (<c>cx_core::alloy::assets::levels</c>); v2..v8 files still load their cached xatlas charts without
    /// re-running xatlas and upgrade in place, but for a mesh close to another surface, whose key now holds its room.</summary>
    internal const int LedgerVersion = 9;
    private const string LedgerExt = ".bin";
    /// <summary>Minimum age before the use of a file moves its write time up. The cleanup deletes in that order, and once a day
    /// is enough for it.</summary>
    private static readonly TimeSpan TouchInterval = TimeSpan.FromHours(24);
    /// <summary>Files the cleanup lists, or deletes, between two looks at what is loading.</summary>
    private const int PruneStep = 64;
    private const int PrunePollMs = 250;

    /// <summary>A file of the cache folder, held as numbers because there may be half a million. <see cref="Ext"/> is null for one
    /// that CX did not name, which the cleanup neither counts nor deletes.</summary>
    private readonly record struct DiskFile(ulong Key, string? Ext, long Length, long LastWriteTicks)
    {
        public string Name => $"{Key:x16}{Ext}";

        public static DiskFile Of(ref FileSystemEntry e)
        {
            ReadOnlySpan<char> name = e.FileName;
            string? ext = e.IsDirectory || name.Length != 20 ? null : name[16..] switch
            {
                LedgerExt => LedgerExt,
                BakeCache.Ext => BakeCache.Ext,
                BakeCache.AreaExt => BakeCache.AreaExt,
                _ => null,
            };
            return ext != null && ulong.TryParse(name[..16], NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture, out ulong key)
                ? new DiskFile(key, ext, Math.Max(0L, e.Length), e.LastWriteTimeUtc.UtcTicks) : default;
        }
    }

    /// <summary>The cleanup of the cache folder (<c>cx-chart-prune</c>). Going through the folder takes seconds, so the thread takes
    /// no read permit, which every texture would wait for: it works in small steps and waits, between them, for what is loading.</summary>
    private sealed class LedgerPruneState
    {
        public readonly object Gate = new();
        public Thread? Worker;
        /// <summary>The folder, and the bytes written to it since the thread last took them to the tally.</summary>
        public string Dir = "";
        public long Charts, Bakes;
        /// <summary>A write failed, which the thread has yet to look into, and when it was last told of one.</summary>
        public bool Failed;
        public long? FailedAt;
        public bool Busy;
        /// <summary>The tally last saved, for a session that cannot keep the file.</summary>
        public byte[]? Tally;
        /// <summary>How long writes gather before they are saved, how long nothing may have loaded before a count goes on, and how long
        /// after a failed write the thread is told of no other: on a full disk they all fail.</summary>
        public int GatherMs = 10_000, QuietMs = 10_000, FailedMs = 600_000;
        /// <summary>When this count began, and the time it spent waiting for what was loading.</summary>
        public DateTime Since;
        public long AsideMs;
        /// <summary>The size of the folder's disk and what it has left. A self-check has a disk of its own here.</summary>
        public Func<string, (long Size, long Free)> Disk = static dir =>
        {
            var disk = new DriveInfo(dir);
            return (disk.TotalSize, disk.AvailableFreeSpace);
        };
        /// <summary>Self-check only: called between two steps, on the thread.</summary>
        public Action? OnStep;

        /// <summary>Is there anything for the thread to look at?</summary>
        public bool Told => Charts != 0 || Bakes != 0 || Failed;

        public (string Dir, long Charts, long Bakes) Take()
        {
            lock (Gate)
            {
                var taken = (Dir, Charts, Bakes);
                Charts = Bakes = 0;
                Failed = false;
                return taken;
            }
        }
    }

    private static readonly LedgerPruneState _prune = new();

    internal static string LedgerDir() => Path.Combine(UserFolders.Cache, "charts");
    private static string LedgerFile(ulong key) => Path.Combine(LedgerDir(), $"{key:x16}{LedgerExt}");

    /// <summary>Serialize a charted job (including cached LOD1/LOD2 runs) in a single Rust pass with no
    /// intermediate <c>MemoryStream</c>/<c>BinaryWriter</c> overhead.</summary>
    internal static byte[] Serialize(Job j)
    {
        if (!RustHost.P19AsyncChartExpectedBytes(LedgerVersion, j.OutVerts, j.Out0N, j.Out1N, j.Out2N, out ulong expected)
            || expected > int.MaxValue)
            return Array.Empty<byte>();
        byte[] dst = GC.AllocateUninitializedArray<byte>((int)expected);
        int written = RustHost.P19AsyncChartSerialize(
            j.Content, j.VertCount, j.IdxCount, j.OutVerts, j.Out0N, j.Out1N, j.Out2N, j.W, j.H,
            j.Xref, j.ChartUv, j.Out0, j.Out1, j.Out2, dst);
        return written == dst.Length ? dst : Array.Empty<byte>();
    }

    /// <summary>The inverse, into a job whose input half is already filled. Returns the refusal as text
    /// (<c>version</c>, <c>key</c>, <c>truncation</c>) or null on success; never throws. Accepts v2..v8 charts:
    /// v2..v8 load the cached xatlas chart with <paramref name="hasLods"/> = false so LOD1/LOD2 regenerate in place;
    /// v9 loads chart + cached LOD1/LOD2 with <paramref name="hasLods"/> = true.</summary>
    internal static string? Deserialize(byte[] blob, Job j) => Deserialize(blob, j, out _);

    internal static string? Deserialize(byte[] blob, Job j, out bool hasLods)
    {
        hasLods = false;
        if (blob == null) return "truncation";
        try
        {
            RustChartLedgerHeaderOut hdr = RustHost.P19AsyncChartValidateHeader(blob, j.Content, j.VertCount, j.IdxCount);
            if (hdr.Status != RustHost.P19ChartDeserOk)
                return StatusText(hdr.Status);
            int nv = hdr.OutVerts, ni = hdr.Out0N, n1 = hdr.Out1N, n2 = hdr.Out2N;
            bool keepLods = hdr.HasLods != 0;
            Grow(ref j.Xref, nv); Grow(ref j.ChartUv, nv * 2); Grow(ref j.Out0, ni);
            if (keepLods && n1 > 0) Grow(ref j.Out1, n1);
            if (keepLods && n2 > 0) Grow(ref j.Out2, n2);
            byte bodyStatus = RustHost.P19AsyncChartUnpackBody(
                blob, in hdr, j.Xref, j.ChartUv, j.Out0,
                keepLods ? j.Out1 : Span<ushort>.Empty,
                keepLods ? j.Out2 : Span<ushort>.Empty);
            if (bodyStatus != RustHost.P19ChartDeserOk)
                return StatusText(bodyStatus);
            j.OutVerts = nv;
            j.Out0N = ni;
            j.Out1N = keepLods ? n1 : 0;
            j.Out2N = keepLods ? n2 : 0;
            j.W = hdr.W;
            j.H = hdr.H;
            hasLods = keepLods;
            return null;
        }
        catch (Exception) { return "truncation"; }
    }

    private static string StatusText(byte status) => status switch
    {
        RustHost.P19ChartDeserVersion => "version",
        RustHost.P19ChartDeserKey => "key",
        _ => "truncation",
    };

    /// <summary>Probe the ledger for this job's content. A refused file is deleted: it is junk under this
    /// version, and the mesh is rebuilt and rewritten behind it.</summary>
    private static bool LedgerLoad(Job j, out bool hasLods)
    {
        hasLods = false;
        string f = LedgerFile(j.Content);
        try
        {
            if (CacheFile.Read(f) is not { } blob) return false;
            string? why = Deserialize(blob, j, out hasLods);
            if (why == null) { LedgerTouch(f); return true; }
            j.Stale = true;   // counted in Pump: the tallies are the render thread's
            File.Delete(f);
            LedgerWrote(LedgerDir(), -(blob.Length + RustHost.CacheHeaderBytes), 0);
            return false;
        }
        catch (Exception e) { _log?.Info($"MeshChart: the chart cache could not be read -- {e.Message}"); return false; }
    }

    private static void LedgerSave(Job j)
    {
        try
        {
            byte[] blob = Serialize(j);
            if (blob.Length > 0) LedgerPut(LedgerFile(j.Content), blob, bake: false);
        }
        catch (Exception e) { _log?.Info($"MeshChart: the chart cache could not be written -- {e.Message}"); }
    }

    /// <summary>A file in use is the last to be deleted: its write time follows, at most once in <see cref="TouchInterval"/>.</summary>
    internal static void LedgerTouch(string file)
    {
        try
        {
            DateTime now = DateTime.UtcNow;
            if (now - File.GetLastWriteTimeUtc(file) > TouchInterval) File.SetLastWriteTimeUtc(file, now);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
    }

    /// <summary>Write one file of the cache folder and count it, for the difference where it replaces one.</summary>
    internal static bool LedgerPut(string file, ReadOnlySpan<byte> payload, bool bake) => LedgerPut(_prune, file, payload, bake);

    private static bool LedgerPut(LedgerPruneState p, string file, ReadOnlySpan<byte> payload, bool bake)
    {
        var old = new FileInfo(file);
        long more = payload.Length + RustHost.CacheHeaderBytes - (old.Exists ? old.Length : 0);
        string dir = Path.GetDirectoryName(file)!;
        if (!CacheFile.Write(file, payload)) { LedgerFailed(p, dir); return false; }
        LedgerWrote(p, dir, bake ? 0 : more, bake ? more : 0);
        return true;
    }

    /// <summary>Bytes of charts and of bakes written to the cache folder (below zero: deleted). Never blocks: the cleanup's thread
    /// takes them from here.</summary>
    internal static void LedgerWrote(string dir, long charts, long bakes) => LedgerWrote(_prune, dir, charts, bakes);

    private static void LedgerWrote(LedgerPruneState p, string dir, long charts, long bakes)
    {
        lock (p.Gate)
        {
            p.Charts += charts;
            p.Bakes += bakes;
            WakePrune(p, dir);
        }
    }

    /// <summary>A write to the cache folder that failed. On a full disk every one does, so nothing is counted there and nothing else
    /// would ever wake the cleanup. It goes by the tally and the disk as always: a write that failed for another reason deletes
    /// nothing.</summary>
    private static void LedgerFailed(LedgerPruneState p, string dir)
    {
        lock (p.Gate)
        {
            long now = Environment.TickCount64;
            if (now - p.FailedAt < p.FailedMs) return;
            p.FailedAt = now;
            p.Failed = true;
            WakePrune(p, dir);
        }
    }

    /// <summary>Under the gate: have the thread look at <paramref name="dir"/>.</summary>
    private static void WakePrune(LedgerPruneState p, string dir)
    {
        p.Dir = dir;
        if (p.Worker == null)
        {
            p.Worker = new Thread(() => PruneWorker(p)) { IsBackground = true, Name = "cx-chart-prune", Priority = ThreadPriority.BelowNormal };
            p.Worker.Start();
        }
        Monitor.PulseAll(p.Gate);
    }

    private static void PruneWorker(LedgerPruneState p)
    {
        while (true)
        {
            lock (p.Gate)
            {
                p.Busy = false;
                Monitor.PulseAll(p.Gate);
                while (!p.Told) Monitor.Wait(p.Gate);
                p.Busy = true;
            }
            BlockingWait.Sleep(p.GatherMs, "the cleanup's own thread: the writes of an area are saved as one");
            try { KeepTally(p); }
            catch (Exception e) { _log?.Info($"MeshChart: the chart cache's cleanup faulted -- {e.Message}"); }
        }
    }

    /// <summary>Put what was written on the tally beside the folder. The folder itself is gone through only when the tally says a share
    /// is past its budget, or when there is none to rely on (<c>chart_tally_add</c>).</summary>
    private static void KeepTally(LedgerPruneState p)
    {
        (string dir, long charts, long bakes) = p.Take();
        if (!Directory.Exists(dir)) return;
        string file = dir + ".tally";
        long limit = (long)Lightmap.Disk.V << 20;
        p.Tally = RustHost.P19AsyncChartTallyAdd(CacheFile.Read(file) ?? p.Tally, charts, bakes, limit, FreeBytes(p, dir), UnixNow())
                  ?? CountAndPrune(p, dir, limit);
        CacheFile.Write(file, p.Tally);
    }

    /// <summary>List the folder, delete from a share past its budget the files unused for longest, and return the tally of the rest.</summary>
    private static byte[] CountAndPrune(LedgerPruneState p, string dir, long limit)
    {
        WaitQuiet(p);
        p.Take();   // the list finds these
        p.AsideMs = 0;
        p.Since = DateTime.UtcNow;
        long start = Environment.TickCount64;
        List<DiskFile> charts = new(), bakes = new();
        long chartBytes = 0, bakeBytes = 0;
        int seen = 0, gone = 0;
        foreach (DiskFile f in new FileSystemEnumerable<DiskFile>(dir, DiskFile.Of, new EnumerationOptions { IgnoreInaccessible = true, ReturnSpecialDirectories = false }))
        {
            if (++seen % PruneStep == 0) StepAside(p);
            if (f.Ext == null) continue;
            if (f.Ext == LedgerExt) { charts.Add(f); chartBytes += f.Length; }
            else { bakes.Add(f); bakeBytes += f.Length; }
        }
        long found = chartBytes + bakeBytes, free = FreeBytes(p, dir);
        (long mayCharts, long mayBakes) = RustHost.P19AsyncChartShares(limit, found, free);
        chartBytes = PruneShare(p, dir, charts, chartBytes, mayCharts, ref gone);
        bakeBytes = PruneShare(p, dir, bakes, bakeBytes, mayBakes, ref gone);
        _log?.Info($"MeshChart: chart cache counted -- {chartBytes >> 20} of {mayCharts >> 20} MiB of charts and {bakeBytes >> 20} of {mayBakes >> 20} MiB of bakes, "
                 + (gone == 0 ? "nothing deleted" : $"{gone} files unused for longest deleted ({(found - chartBytes - bakeBytes) >> 20} MiB)")
                 + $"; {seen} files in {(Environment.TickCount64 - start) / 1000f:0.0} s, {p.AsideMs / 1000f:0.0} s of it waiting for what was loading"
                 + (mayCharts + mayBakes < limit ? $"; its disk has {free >> 20} MiB left, so it may hold less than lightmap.disk" : ""));
        return RustHost.P19AsyncChartTallyCounted(chartBytes, bakeBytes, UnixNow());
    }

    /// <summary>Delete what the plan names of one share; returns the bytes that are left.</summary>
    private static long PruneShare(LedgerPruneState p, string dir, List<DiskFile> files, long held, long budget, ref int gone)
    {
        if (held <= budget) return held;
        files.Sort(static (a, b) => a.LastWriteTicks.CompareTo(b.LastWriteTicks));
        ulong[] sizes = new ulong[files.Count];
        for (int i = 0; i < sizes.Length; i++) sizes[i] = (ulong)files[i].Length;
        if (!RustHost.P19AsyncChartPrunePlan(sizes, (ulong)budget, out int delete, out _)) return held;
        for (int i = 0; i < delete; i++)
        {
            if (i % PruneStep == 0) StepAside(p);
            string file = Path.Combine(dir, files[i].Name);
            try
            {
                if (File.GetLastWriteTimeUtc(file) >= p.Since) continue;   // used since: an area may have loaded in between
                File.Delete(file);
                held -= files[i].Length;
                gone++;
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
        }
        return held;
    }

    private static bool Loading => LightmapBake.Hold || LoadProgress.Textures > 0;

    /// <summary>Between two steps: let what has begun to load go first, and the engine's own reads.</summary>
    private static void StepAside(LedgerPruneState p)
    {
        p.OnStep?.Invoke();
        if (Loading) WaitQuiet(p);
        NwSyncReader.WaitBackgroundIo(acquirePermit: false);
    }

    /// <summary>Wait, for as long as it takes, until nothing has loaded for <see cref="LedgerPruneState.QuietMs"/>. The end of a loading
    /// picture is no such moment: most of the area's textures are still on their way then.</summary>
    private static void WaitQuiet(LedgerPruneState p)
    {
        long start = Environment.TickCount64, since = start, filed = LoadProgress.TexturesFiled;
        do
        {
            BlockingWait.Sleep(Math.Min(PrunePollMs, p.QuietMs), "the cleanup's own thread: nothing waits for it");
            long now = LoadProgress.TexturesFiled;
            if (Loading || now != filed) { filed = now; since = Environment.TickCount64; }
        }
        while (Environment.TickCount64 - since < p.QuietMs);
        p.AsideMs += Environment.TickCount64 - start;
    }

    private static long UnixNow() => DateTimeOffset.UtcNow.ToUnixTimeSeconds();

    /// <summary>What the folder's disk has left, or all there is when it does not say. 0 is a full disk, except from some FUSE and
    /// network mounts, which know neither that nor their size and report 0 for both.</summary>
    private static long FreeBytes(LedgerPruneState p, string dir)
    {
        try { return p.Disk(dir) is { Size: > 0, Free: var free } ? free : long.MaxValue; }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or ArgumentException) { return long.MaxValue; }
    }

    /// <summary>Self-check only: wait until the cleanup has nothing left to do.</summary>
    private static bool WaitPruneIdleForCheck(LedgerPruneState p, int timeoutMs)
    {
        long deadline = Environment.TickCount64 + timeoutMs;
        lock (p.Gate)
        {
            while (p.Busy || p.Told)
            {
                int left = (int)(deadline - Environment.TickCount64);
                if (left <= 0) return false;
                Monitor.Wait(p.Gate, Math.Min(left, 50));
            }
            return true;
        }
    }
}
