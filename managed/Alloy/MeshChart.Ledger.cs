using System;
using System.Collections.Generic;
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
    /// <summary>Share of <see cref="Lightmap.Disk"/> reserved for <c>.bin</c> mesh charts; the rest holds page bakes.</summary>
    private const ulong ChartBudgetPercent = 25;
    /// <summary>Minimum age before a chart cache hit refreshes its write time, avoiding per-hit metadata writes.</summary>
    private static readonly TimeSpan TouchInterval = TimeSpan.FromHours(24);
    /// <summary>Poll cadence while <see cref="LightmapBake.Hold"/> is active so chart pruning never competes with area-load I/O.</summary>
    private const int PruneHoldWaitMs = 250;

    private readonly record struct DiskFile(string FullPath, long Length, long LastWriteTicks);

    /// <summary>Coalesced background state for tallying and pruning <c>.bin</c> chart files without blocking <c>cx-chart</c> workers.</summary>
    private sealed class LedgerPruneState
    {
        public readonly object Gate = new();
        public long DiskBytes = -1;
        public long AddedDuringScan;
        public string? PendingDir;
        public long PendingBudget;
        public bool Pending;
        public bool Scanning;
        public Thread? Worker;
    }

    private static readonly LedgerPruneState _prune = new();

    internal static string LedgerDir() => Path.Combine(UserFolders.Cache, "charts");
    private static string LedgerFile(ulong key) => Path.Combine(LedgerDir(), $"{key:x16}.bin");
    private static long ChartBudgetBytes()
        => RustHost.P19AsyncChartBudgetBytes((long)Lightmap.Disk.V << 20, ChartBudgetPercent, 16UL << 20);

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
            if (why == null)
            {
                DateTime now = DateTime.UtcNow;
                if (now - File.GetLastWriteTimeUtc(f) > TouchInterval) File.SetLastWriteTimeUtc(f, now);
                return true;
            }
            j.Stale = true;   // counted in Pump: the tallies are the render thread's
            File.Delete(f);
            lock (_prune.Gate) _prune.DiskBytes = -1;
            return false;
        }
        catch (Exception e) { _log?.Info($"MeshChart: the chart cache could not be read -- {e.Message}"); return false; }
    }

    private static void LedgerSave(Job j)
    {
        try
        {
            string dir = LedgerDir();
            byte[] blob = Serialize(j);
            if (blob.Length == 0 || !CacheFile.Write(LedgerFile(j.Content), blob)) return;
            QueueLedgerPrune(dir, blob.Length);
        }
        catch (Exception e) { _log?.Info($"MeshChart: the chart cache could not be written -- {e.Message}"); }
    }

    /// <summary>Account for a newly written chart file and wake the background prune thread when the byte tally is
    /// cold or past budget. Never blocks on directory enumeration.</summary>
    internal static void QueueLedgerPrune(string dir, long writtenBytes, long? budgetOverride = null)
    {
        long budget = budgetOverride ?? ChartBudgetBytes();
        long safeWritten = Math.Max(0L, writtenBytes);
        lock (_prune.Gate)
        {
            if (_prune.Scanning) _prune.AddedDuringScan += safeWritten;
            else if (_prune.DiskBytes >= 0) _prune.DiskBytes += safeWritten;
            if (_prune.DiskBytes >= 0 && _prune.DiskBytes <= budget) return;
            _prune.PendingDir = dir;
            _prune.PendingBudget = budget;
            _prune.Pending = true;
            if (_prune.Worker == null)
            {
                _prune.Worker = new Thread(PruneWorker)
                {
                    IsBackground = true,
                    Name = "cx-chart-prune",
                    Priority = ThreadPriority.BelowNormal,
                };
                _prune.Worker.Start();
            }
            Monitor.PulseAll(_prune.Gate);
        }
    }

    private static void PruneWorker()
    {
        while (true)
        {
            string dir;
            long budget;
            lock (_prune.Gate)
            {
                while (!_prune.Pending || LightmapBake.Hold)
                {
                    if (_prune.Pending && LightmapBake.Hold) Monitor.Wait(_prune.Gate, PruneHoldWaitMs);
                    else Monitor.Wait(_prune.Gate);
                }
                dir = _prune.PendingDir!;
                budget = _prune.PendingBudget;
                _prune.Pending = false;
                _prune.Scanning = true;
                _prune.AddedDuringScan = 0;
            }
            long left = -1;
            NwSyncReader.WaitBackgroundIo(acquirePermit: true);
            try { left = PruneCharts(dir, budget); }
            catch (Exception e) { _log?.Info($"MeshChart: background chart prune faulted -- {e.Message}"); }
            finally { NwSyncReader.ReleaseBackgroundIo(); }
            lock (_prune.Gate)
            {
                _prune.Scanning = false;
                if (left >= 0) _prune.DiskBytes = left + _prune.AddedDuringScan;
                _prune.AddedDuringScan = 0;
                Monitor.PulseAll(_prune.Gate);
            }
        }
    }

    /// <summary>Wait for any scheduled background chart prune to finish, then reset the cached tally. Self-check only.</summary>
    internal static bool WaitPruneIdleForCheck(int timeoutMs)
    {
        long deadline = Environment.TickCount64 + timeoutMs;
        lock (_prune.Gate)
        {
            while (_prune.Pending || _prune.Scanning)
            {
                int left = (int)(deadline - Environment.TickCount64);
                if (left <= 0) return false;
                Monitor.Wait(_prune.Gate, Math.Min(left, 50));
            }
            _prune.DiskBytes = -1;
            return true;
        }
    }

    /// <summary>Delete oldest-first until the directory fits <paramref name="budget"/>; returns what is left.</summary>
    internal static long Prune(string dir, long budget)
        => PruneMatching(dir, budget, static (ref FileSystemEntry e) => !e.IsDirectory);

    /// <summary>Prune <c>.bin</c> mesh charts oldest-first under <paramref name="budget"/> in a single directory pass.</summary>
    internal static long PruneCharts(string dir, long budget)
        => PruneMatching(dir, budget, static (ref FileSystemEntry e) =>
            !e.IsDirectory && e.FileName.EndsWith(".bin", StringComparison.OrdinalIgnoreCase));

    /// <summary>Prune bake artifacts (<c>.lmp</c>, <c>.lma</c>) under their dedicated share of <see cref="Lightmap.Disk"/>
    /// so charting new meshes never evicts an area's live page blobs.</summary>
    internal static long PruneBakes(string dir, long totalBudget)
        => PruneBakeBudget(dir, RustHost.P19AsyncChartBudgetBytes(totalBudget, 100UL - ChartBudgetPercent, 48UL << 20));

    /// <summary>Single-pass oldest-first prune of <c>.lmp</c> and <c>.lma</c> files under <paramref name="budget"/>,
    /// filtering by filename before <c>stat()</c> so tens of thousands of <c>.bin</c> charts are skipped cheaply.</summary>
    internal static long PruneBakeBudget(string dir, long budget)
        => PruneMatching(dir, budget, static (ref FileSystemEntry e) =>
            !e.IsDirectory && (e.FileName.EndsWith(BakeCache.Ext, StringComparison.OrdinalIgnoreCase)
                            || e.FileName.EndsWith(BakeCache.AreaExt, StringComparison.OrdinalIgnoreCase)));

    private static long PruneMatching(string dir, long budget, FileSystemEnumerable<DiskFile>.FindPredicate predicate)
    {
        if (!Directory.Exists(dir)) return 0;
        ulong safeBudget = budget > 0 ? (ulong)budget : 0UL;
        var files = new List<DiskFile>();
        var enumerator = new FileSystemEnumerable<DiskFile>(
            dir,
            static (ref FileSystemEntry entry) => new DiskFile(entry.ToFullPath(), Math.Max(0L, entry.Length), entry.LastWriteTimeUtc.UtcTicks),
            new EnumerationOptions { IgnoreInaccessible = true, ReturnSpecialDirectories = false })
        {
            ShouldIncludePredicate = predicate,
        };
        foreach (DiskFile f in enumerator) files.Add(f);
        if (files.Count == 0) return 0;
        files.Sort(static (a, b) => a.LastWriteTicks.CompareTo(b.LastWriteTicks));
        ulong[] sizes = new ulong[files.Count];
        long sum = 0;
        for (int i = 0; i < files.Count; i++)
        {
            sizes[i] = (ulong)files[i].Length;
            sum += files[i].Length;
        }
        if (!RustHost.P19AsyncChartPrunePlan(sizes, safeBudget, out int deleteTarget, out _))
            return sum;
        if (deleteTarget <= 0) return sum;
        for (int i = 0; i < files.Count && (ulong)sum > safeBudget; i++)
        {
            try
            {
                File.Delete(files[i].FullPath);
                sum = Math.Max(0L, sum - files[i].Length);
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
        }
        return sum;
    }
}
