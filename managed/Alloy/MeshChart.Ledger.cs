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
/// Nothing Alloy-internal, so a toolset could ship these in a module. Worker threads only write and touch files;
/// directory byte tallies and oldest-first pruning run off-thread on a single coalesced background worker so a cold
/// cache directory never stalls charting during area loads.</summary>
internal static partial class MeshChart
{
    /// <summary>"CXCH" little-endian.</summary>
    private const uint LedgerMagic = 0x48435843;   // not-an-offset: the file's first four bytes
    /// <summary>Bumped with the header, UV units, <see cref="AtlasTexelsPerUnit"/>, or LOD simplifier changes: an
    /// older file misses. v7 adds meshoptimizer vertex-cache/overdraw ordering and foliage/92k-tri LODs; v2..v6
    /// files still load their cached xatlas charts without re-running xatlas and upgrade in place.</summary>
    internal const int LedgerVersion = 7;
    private const int HeaderBytesV2 = 4 + 4 + 8 + 4 + 4 + 4 + 4 + 2 + 2;
    private const int HeaderBytes = HeaderBytesV2 + 4 + 4;
    /// <summary>Share of <see cref="Lightmap.Disk"/> reserved for <c>.bin</c> mesh charts; the rest holds page bakes.</summary>
    private const long ChartBudgetPercent = 25;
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
    private static long ChartBudgetBytes() => Math.Max(((long)Lightmap.Disk.V << 20) * ChartBudgetPercent / 100, 16L << 20);

    /// <summary>Serialize a charted job (including cached LOD1/LOD2 runs). Pure, so the self-check proves the round trip with no disk.</summary>
    internal static byte[] Serialize(Job j)
    {
        var ms = new MemoryStream(HeaderBytes + j.OutVerts * 10 + (j.Out0N + j.Out1N + j.Out2N) * 2);
        var w = new BinaryWriter(ms);
        w.Write(LedgerMagic); w.Write(LedgerVersion); w.Write(j.Content);
        w.Write(j.VertCount); w.Write(j.IdxCount); w.Write(j.OutVerts); w.Write(j.Out0N); w.Write(j.Out1N); w.Write(j.Out2N);
        w.Write(j.W); w.Write(j.H);
        for (int i = 0; i < j.OutVerts; i++) { w.Write(j.Xref[i]); w.Write(j.ChartUv[i * 2]); w.Write(j.ChartUv[i * 2 + 1]); }
        for (int i = 0; i < j.Out0N; i++) w.Write(j.Out0[i]);
        for (int i = 0; i < j.Out1N; i++) w.Write(j.Out1[i]);
        for (int i = 0; i < j.Out2N; i++) w.Write(j.Out2[i]);
        w.Flush();
        return ms.ToArray();
    }

    /// <summary>The inverse, into a job whose input half is already filled. Returns the refusal as text
    /// (<c>version</c>, <c>key</c>, <c>truncation</c>) or null on success; never throws. Accepts v2..v6 charts:
    /// v2..v5 load the cached xatlas chart with <paramref name="hasLods"/> = false so LOD1/LOD2 regenerate in place;
    /// v6 loads chart + cached LOD1/LOD2 with <paramref name="hasLods"/> = true.</summary>
    internal static string? Deserialize(byte[] blob, Job j) => Deserialize(blob, j, out _);

    internal static string? Deserialize(byte[] blob, Job j, out bool hasLods)
    {
        hasLods = false;
        try
        {
            var r = new BinaryReader(new MemoryStream(blob, writable: false));
            if (blob.Length < 8 || r.ReadUInt32() != LedgerMagic) return "version";
            int ver = r.ReadInt32();
            if (ver < 2 || ver > LedgerVersion) return "version";
            int hdrBytes = ver == 2 ? HeaderBytesV2 : HeaderBytes;
            if (blob.Length < hdrBytes) return "truncation";
            if (r.ReadUInt64() != j.Content) return "key";
            int inV = r.ReadInt32(), inI = r.ReadInt32(), nv = r.ReadInt32(), ni = r.ReadInt32();
            int n1 = ver == 2 ? 0 : r.ReadInt32();
            int n2 = ver == 2 ? 0 : r.ReadInt32();
            ushort w = r.ReadUInt16(), h = r.ReadUInt16();
            if (inV != j.VertCount || inI != j.IdxCount) return "key";
            if (nv <= 0 || nv > 65535 || ni != j.IdxCount || n1 < 0 || n1 > ni || n1 % 3 != 0 || n2 < 0 || n2 > ni || n2 % 3 != 0 || w == 0 || h == 0)
                return "truncation";
            if (blob.Length != hdrBytes + nv * 10 + (ni + n1 + n2) * 2) return "truncation";
            bool keepLods = ver >= LedgerVersion;
            Grow(ref j.Xref, nv); Grow(ref j.ChartUv, nv * 2); Grow(ref j.Out0, ni);
            if (keepLods && n1 > 0) Grow(ref j.Out1, n1);
            if (keepLods && n2 > 0) Grow(ref j.Out2, n2);
            for (int i = 0; i < nv; i++)
            {
                ushort x = r.ReadUInt16();
                if (x >= j.VertCount) return "truncation";
                j.Xref[i] = x; j.ChartUv[i * 2] = r.ReadSingle(); j.ChartUv[i * 2 + 1] = r.ReadSingle();
            }
            for (int i = 0; i < ni; i++)
            {
                ushort x = r.ReadUInt16();
                if (x >= nv) return "truncation";
                j.Out0[i] = x;
            }
            if (keepLods)
            {
                for (int i = 0; i < n1; i++)
                {
                    ushort x = r.ReadUInt16();
                    if (x >= nv) return "truncation";
                    j.Out1[i] = x;
                }
                for (int i = 0; i < n2; i++)
                {
                    ushort x = r.ReadUInt16();
                    if (x >= nv) return "truncation";
                    j.Out2[i] = x;
                }
                j.Out1N = n1; j.Out2N = n2;
            }
            else
            {
                for (int i = 0; i < n1 + n2; i++)
                    if (r.ReadUInt16() >= nv) return "truncation";
                j.Out1N = 0; j.Out2N = 0;
            }
            j.OutVerts = nv; j.Out0N = ni; j.W = w; j.H = h;
            hasLods = keepLods;
            return null;
        }
        catch (Exception) { return "truncation"; }
    }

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
            if (!CacheFile.Write(LedgerFile(j.Content), blob)) return;
            QueueLedgerPrune(dir, blob.Length);
        }
        catch (Exception e) { _log?.Info($"MeshChart: the chart cache could not be written -- {e.Message}"); }
    }

    /// <summary>Account for a newly written chart file and wake the background prune thread when the byte tally is
    /// cold or past budget. Never blocks on directory enumeration.</summary>
    internal static void QueueLedgerPrune(string dir, long writtenBytes, long? budgetOverride = null)
    {
        long budget = budgetOverride ?? ChartBudgetBytes();
        lock (_prune.Gate)
        {
            if (_prune.Scanning) _prune.AddedDuringScan += writtenBytes;
            else if (_prune.DiskBytes >= 0) _prune.DiskBytes += writtenBytes;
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
        => PruneBakeBudget(dir, Math.Max(totalBudget * (100 - ChartBudgetPercent) / 100, 48L << 20));

    /// <summary>Single-pass oldest-first prune of <c>.lmp</c> and <c>.lma</c> files under <paramref name="budget"/>,
    /// filtering by filename before <c>stat()</c> so tens of thousands of <c>.bin</c> charts are skipped cheaply.</summary>
    internal static long PruneBakeBudget(string dir, long budget)
        => PruneMatching(dir, budget, static (ref FileSystemEntry e) =>
            !e.IsDirectory && (e.FileName.EndsWith(BakeCache.Ext, StringComparison.OrdinalIgnoreCase)
                            || e.FileName.EndsWith(BakeCache.AreaExt, StringComparison.OrdinalIgnoreCase)));

    private static long PruneMatching(string dir, long budget, FileSystemEnumerable<DiskFile>.FindPredicate predicate)
    {
        if (!Directory.Exists(dir)) return 0;
        var files = new List<DiskFile>();
        long sum = 0;
        var enumerator = new FileSystemEnumerable<DiskFile>(
            dir,
            static (ref FileSystemEntry entry) => new DiskFile(entry.ToFullPath(), entry.Length, entry.LastWriteTimeUtc.UtcTicks),
            new EnumerationOptions { IgnoreInaccessible = true, ReturnSpecialDirectories = false })
        {
            ShouldIncludePredicate = predicate,
        };
        foreach (DiskFile f in enumerator)
        {
            files.Add(f);
            sum += f.Length;
        }
        if (sum <= budget) return sum;
        files.Sort(static (a, b) => a.LastWriteTicks.CompareTo(b.LastWriteTicks));
        for (int i = 0; i < files.Count && sum > budget; i++)
        {
            try
            {
                File.Delete(files[i].FullPath);
                sum -= files[i].Length;
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
        }
        return sum;
    }
}
