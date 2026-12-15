using System;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Runtime;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Threading;

namespace CX.Framework;

/// <summary>Hands back what a load leaves behind once it goes quiet and bounds managed/native heap growth during
/// active play. Uses a two-tier in-play defense (non-blocking background Gen2 GC first, blocking compaction only at
/// the hard ceiling) plus glibc <c>malloc_trim</c> on Linux; Windows only compacts and runs background Gen2.</summary>
internal static class MemorySettle
{
    private const long MiB = 1L << 20;
    /// <summary>Managed bytes allocated since the last compaction that make one worth its pause.</summary>
    private const long BurstBytes = 256 * MiB;
    /// <summary>A period allocating less than this is not loading anything.</summary>
    private const long QuietBytes = 32 * MiB;
    /// <summary>New free bytes in malloc that make a quiet-period trim worth its pause.</summary>
    private const long SlackBytes = 128 * MiB;
    private const int PeriodSeconds = 10;
    /// <summary>Managed growth since the last collection that collects mid-load, the bound on a load's garbage: a load
    /// stalls frames, so this is watched off the frame.</summary>
    private const long LoadGrowthBytes = 768 * MiB;
    /// <summary>Tier 1 in-play managed growth past <c>softFloor</c> that triggers a non-blocking background Gen2 GC.</summary>
    private const long SoftGrowthBytes = 256 * MiB;
    /// <summary>Tier 2 in-play hard ceiling past <c>hardFloor</c> that falls back to a blocking compaction.
    /// Matches <see cref="LoadGrowthBytes"/> so rapid post-load asset streaming gives Tier 1 non-blocking background
    /// Gen2 GC runway to finish before resorting to a stop-the-world compaction.</summary>
    private const long InPlayCeilingBytes = 768 * MiB;
    /// <summary>Minimum managed growth past <c>softFloor</c> before host memory pressure triggers a Tier 1 GC, and
    /// minimum managed growth paired with an RSS drop to classify swap-out pressure.</summary>
    private const long PressureGrowthBytes = 64 * MiB;
    /// <summary>Tighter Tier 2 hard ceiling used while host memory pressure is active.</summary>
    private const long PressureCeilingBytes = 640 * MiB;
    /// <summary>Linux <c>/proc/meminfo</c> <c>MemAvailable</c> below this counts as host memory pressure.</summary>
    private const long LowAvailableBytes = 1536 * MiB;
    /// <summary>Linux <c>/proc/pressure/memory</c> <c>some</c> stall delta (µs) per sample window that signals pressure.</summary>
    private const long PsiStallUs = 10_000;
    /// <summary>Process RSS drop from peak (while managed footprint grows and total held does not shrink) signalling swap-out.</summary>
    private const long RssShrinkBytes = 128 * MiB;
    /// <summary>New glibc free slack that triggers an off-frame trim during active play without pressure.</summary>
    private const long WatchSlackBytes = 256 * MiB;
    /// <summary>New glibc free slack that triggers an off-frame trim while host memory pressure is active.</summary>
    private const long PressureSlackBytes = 64 * MiB;
    private const int WatchMs = 250;
    /// <summary>Short poll interval while waiting for <see cref="Frame"/> to acknowledge <see cref="SettleState.RelaxLatency"/>
    /// so Tier 1 background Gen2 GC starts within one frame (~16-20 ms) instead of idling a full <see cref="WatchMs"/>.</summary>
    private const int SoftHandshakeMs = 20;
    private const int PressureSampleSeconds = 1;
    /// <summary>Max time to hold <see cref="SettleState.RelaxLatency"/> waiting for a background Gen2 GC to finish.</summary>
    private const int SoftTimeoutSeconds = 10;
    /// <summary>Minimum seconds between pressure-triggered Tier 1 background Gen2 collections.</summary>
    private const int SoftCooldownSeconds = 15;
    /// <summary>Minimum seconds between watcher-initiated glibc <c>malloc_trim</c> calls.</summary>
    private const int TrimCooldownSeconds = 15;

    /// <summary>What a period's end asks for.</summary>
    internal readonly record struct Verdict(bool Compact, bool Trim);

    /// <summary>What the watcher should do during active gameplay (<c>!CanCompact</c>).</summary>
    internal enum InPlayAction : byte
    {
        /// <summary>Managed heap growth is within bounds.</summary>
        None,
        /// <summary>Tier 1: relax latency to Interactive and run a non-blocking background Gen2 GC.</summary>
        SoftBgGc,
        /// <summary>Tier 2: managed growth exceeded the hard ceiling; run a blocking Gen2 + LOH compaction.</summary>
        HardCompact,
    }

    /// <summary>Host and process memory signals sampled for <see cref="HasMemoryPressure"/>.</summary>
    internal readonly record struct PressureSample(
        long MemAvailableBytes,
        long PsiSomeDeltaUs,
        long MemoryLoadBytes,
        long HighMemoryLoadThresholdBytes,
        long RssBytes,
        long RssPeakBytes,
        long ManagedFootprintBytes,
        long ManagedAtRssPeakBytes,
        long TotalHeldBytes,
        long TotalHeldAtRssPeakBytes);

    /// <summary>The books between periods: allocation totals at the last compaction and period end, malloc's free
    /// bytes at the last trim, and the thread-safe handshake flags between <see cref="Frame"/> and <see cref="Watch"/>.</summary>
    internal sealed class SettleState
    {
        public long Next, SettledAt, PeriodAt, TrimmedSlack;
        public Thread? Watcher;
        public volatile bool CanCompact = true, CompactPending, TrimPending, DropCachesPending;
        /// <summary>Set by <see cref="Watch"/> to ask <see cref="Frame"/> for temporary <see cref="GCLatencyMode.Interactive"/>.</summary>
        public volatile bool RelaxLatency;
        /// <summary>Set by <see cref="Frame"/> once <see cref="GCSettings.LatencyMode"/> is <see cref="GCLatencyMode.Interactive"/>.</summary>
        public volatile bool LatencyRelaxed = true;
        public bool ModeInit;
        public GCLatencyMode Mode = GCLatencyMode.Interactive;
    }

    private static readonly SettleState _state = new();

    [StructLayout(LayoutKind.Sequential)]
    private struct MallInfo2 { public nuint Arena, Ordblks, Smblks, Hblks, Hblkhd, Usmblks, Fsmblks, Uordblks, Fordblks, Keepcost; }
    [DllImport("libc.so.6", EntryPoint = "mallinfo2")] private static extern MallInfo2 MallInfo();
    [DllImport("libc.so.6", EntryPoint = "malloc_trim")] private static extern int MallocTrim(nuint pad);

    [StructLayout(LayoutKind.Sequential)]
    private struct MemoryStatus
    {
        public uint Size, Load;
        public ulong TotalPhysical, AvailablePhysical, TotalCommit, AvailableCommit;
        public ulong TotalVirtual, AvailableVirtual, Extended;
    }

    [DllImport("kernel32.dll", ExactSpelling = true)]
    private static extern int GlobalMemoryStatusEx(ref MemoryStatus status);

    /// <summary>malloc's own figures: bytes in use, bytes it holds, and free bytes among them; zeros off glibc.</summary>
    internal static void Malloc(out long used, out long held, out long free)
    {
        used = held = free = 0;
        if (!OperatingSystem.IsLinux()) return;
        MallInfo2 m = MallInfo();
        used = (long)(m.Uordblks + m.Hblkhd);
        held = (long)(m.Arena + m.Hblkhd);
        free = (long)m.Fordblks;
    }

    /// <summary>One period's end: <paramref name="allocated"/> is the managed total so far, <paramref name="slack"/> the
    /// free bytes malloc holds. Nothing runs while the period is still allocating, so a load is not interrupted.</summary>
    internal static Verdict Step(SettleState s, long allocated, long slack)
    {
        long period = allocated - s.PeriodAt;
        s.PeriodAt = allocated;
        s.TrimmedSlack = Math.Min(s.TrimmedSlack, slack);
        if (period >= QuietBytes) return default;
        bool compact = allocated - s.SettledAt >= BurstBytes;
        bool trim = compact || slack - s.TrimmedSlack >= SlackBytes;
        if (compact) s.SettledAt = allocated;
        if (trim) s.TrimmedSlack = slack;
        return new Verdict(compact, trim);
    }

    /// <summary>Pure: desired GC latency mode for <see cref="Frame"/> — Interactive when compaction is allowed or
    /// the watcher requested a background Gen2 window, SustainedLowLatency during steady active play.</summary>
    internal static GCLatencyMode LatencyTarget(bool canCompact, bool relaxLatency)
        => (canCompact || relaxLatency) ? GCLatencyMode.Interactive : GCLatencyMode.SustainedLowLatency;

    /// <summary>The per-present check, from the main thread: a timestamp compare until a period ends.
    /// <paramref name="dropCaches"/> lets go of what a load kept for itself, just before the compaction;
    /// when <paramref name="canCompact"/> is false (active gameplay), latency is held at
    /// <see cref="GCLatencyMode.SustainedLowLatency"/> except during a watcher-requested background Gen2 window.</summary>
    internal static void Frame(long now, ExtenderLog? log, Action dropCaches, bool canCompact = true)
    {
        SettleState s = _state;
        s.CanCompact = canCompact;
        if (s.Watcher == null) { s.Watcher = new Thread(() => Watch(log)) { IsBackground = true, Name = "cx-memwatch" }; s.Watcher.Start(); }
        // Frame is the sole writer of GCSettings.LatencyMode; Watch coordinates via RelaxLatency / LatencyRelaxed.
        GCLatencyMode want = LatencyTarget(canCompact, s.RelaxLatency);
        if (!s.ModeInit || s.Mode != want)
        {
            s.ModeInit = true;
            try
            {
                if (GCSettings.LatencyMode != want) GCSettings.LatencyMode = want;
                s.Mode = GCSettings.LatencyMode;
            }
            catch (Exception) { s.Mode = want; }
        }
        s.LatencyRelaxed = s.Mode == GCLatencyMode.Interactive;
        if (s.DropCachesPending)
        {
            s.DropCachesPending = false;
            dropCaches();
        }
        bool pending = canCompact && s.CompactPending;
        if (now < s.Next)
        {
            if (!pending) return;
            s.CompactPending = false;
            long t0p = Stopwatch.GetTimestamp(), beforep = Environment.WorkingSet;
            dropCaches();
            Compact();
            s.TrimPending = true;
            log?.Info($"MemorySettle: compacted (deferred), rss {beforep / MiB} -> {Environment.WorkingSet / MiB} MiB in {(Stopwatch.GetTimestamp() - t0p) * 1000 / Stopwatch.Frequency} ms");
            return;
        }
        s.Next = now + PeriodSeconds * Stopwatch.Frequency;
        Malloc(out _, out _, out long slack);
        Verdict v = Step(s, GC.GetTotalAllocatedBytes(), slack);
        if (!v.Compact && !v.Trim && !pending) return;
        bool doCompact = canCompact && (pending || v.Compact);
        if (v.Compact && !canCompact) s.CompactPending = true;
        if (v.Trim || doCompact) s.TrimPending = true;
        if (!doCompact) return;
        s.CompactPending = false;
        long t0 = Stopwatch.GetTimestamp(), before = Environment.WorkingSet;
        dropCaches();
        Compact();
        log?.Info($"MemorySettle: compacted, rss {before / MiB} -> {Environment.WorkingSet / MiB} MiB in {(Stopwatch.GetTimestamp() - t0) * 1000 / Stopwatch.Frequency} ms");
    }

    private static void Compact()
    {
        GCSettings.LargeObjectHeapCompactionMode = GCLargeObjectHeapCompactionMode.CompactOnce;
        GC.Collect(GC.MaxGeneration, GCCollectionMode.Aggressive, blocking: true, compacting: true);
    }

    /// <summary>Pure: the managed heap has grown far enough past <paramref name="floor"/> to collect mid-load.</summary>
    internal static bool LoadDue(long floor, long now) => now - floor >= LoadGrowthBytes;

    /// <summary>Pure: updated Tier 2 hard-ceiling baseline after a Tier 1 soft background Gen2 attempt.
    /// When the background Gen2 GC actually completed (<paramref name="softFinished"/>), <paramref name="after"/>
    /// reflects the true surviving live working set (e.g. newly loaded area models/meshes), so advancing
    /// <paramref name="hardFloor"/> prevents a spurious blocking compaction freeze 250 ms later; when it timed out,
    /// <paramref name="hardFloor"/> stays pinned so Tier 2 compaction remains the backstop.</summary>
    internal static long NextHardFloor(long hardFloor, long after, bool softFinished)
        => softFinished ? after : Math.Min(hardFloor, after);

    /// <summary>Pure: classifies in-play managed growth and host memory pressure into no action, a Tier 1
    /// non-blocking background Gen2 GC, or a Tier 2 hard-ceiling compaction.</summary>
    internal static InPlayAction InPlayVerdict(
        long softFloor, long hardFloor, long now,
        bool pressure, bool softInFlight, bool softOnCooldown)
    {
        long hardLimit = pressure ? PressureCeilingBytes : InPlayCeilingBytes;
        if (now - hardFloor >= hardLimit) return InPlayAction.HardCompact;
        if (softInFlight) return InPlayAction.None;
        long softGrowth = now - softFloor;
        if (softGrowth >= SoftGrowthBytes) return InPlayAction.SoftBgGc;
        if (pressure && !softOnCooldown && softGrowth >= PressureGrowthBytes) return InPlayAction.SoftBgGc;
        return InPlayAction.None;
    }

    /// <summary>Pure: evaluates whether host or process telemetry indicates active memory pressure or swap-out.</summary>
    internal static bool HasMemoryPressure(in PressureSample p, out string reason)
    {
        if (p.MemAvailableBytes >= 0 && p.MemAvailableBytes < LowAvailableBytes)
        {
            reason = $"avail {p.MemAvailableBytes / MiB} MiB";
            return true;
        }
        if (p.PsiSomeDeltaUs >= PsiStallUs)
        {
            reason = $"psi mem {p.PsiSomeDeltaUs / 1000} ms";
            return true;
        }
        if (p.HighMemoryLoadThresholdBytes > 0 && p.MemoryLoadBytes >= p.HighMemoryLoadThresholdBytes)
        {
            reason = $"memload {p.MemoryLoadBytes / MiB}/{p.HighMemoryLoadThresholdBytes / MiB} MiB";
            return true;
        }
        if (p.RssBytes > 0 && p.RssPeakBytes > 0
            && p.RssPeakBytes - p.RssBytes >= RssShrinkBytes
            && p.ManagedFootprintBytes - p.ManagedAtRssPeakBytes >= PressureGrowthBytes
            && p.TotalHeldBytes >= p.TotalHeldAtRssPeakBytes)
        {
            reason = $"rss -{(p.RssPeakBytes - p.RssBytes) / MiB} MiB";
            return true;
        }
        reason = "";
        return false;
    }

    /// <summary>Pure: glibc malloc free slack has grown enough past <paramref name="trimmedSlack"/> to trim off-frame.</summary>
    internal static bool WatchTrimDue(long trimmedSlack, long slack, bool pressure, bool onCooldown)
    {
        if (onCooldown) return false;
        long threshold = pressure ? PressureSlackBytes : WatchSlackBytes;
        return slack - trimmedSlack >= threshold;
    }

    /// <summary>Pure: parses <c>MemAvailable</c> in bytes from <c>/proc/meminfo</c> text, or -1 if absent.</summary>
    internal static long ParseMemAvailableBytes(ReadOnlySpan<char> text)
    {
        const string Prefix = "MemAvailable:";
        while (!text.IsEmpty)
        {
            int nl = text.IndexOf('\n');
            ReadOnlySpan<char> line = nl < 0 ? text : text[..nl];
            text = nl < 0 ? ReadOnlySpan<char>.Empty : text[(nl + 1)..];
            if (!line.StartsWith(Prefix, StringComparison.Ordinal)) continue;
            ReadOnlySpan<char> rest = line[Prefix.Length..].Trim();
            int sp = rest.IndexOf(' ');
            if (sp >= 0) rest = rest[..sp];
            return long.TryParse(rest, NumberStyles.Integer, CultureInfo.InvariantCulture, out long kib) && kib >= 0
                ? kib * 1024L
                : -1L;
        }
        return -1L;
    }

    /// <summary>Pure: parses cumulative <c>some ... total=</c> microseconds from <c>/proc/pressure/memory</c>, or -1 if absent.</summary>
    internal static long ParsePsiSomeTotalUs(ReadOnlySpan<char> text)
    {
        const string Some = "some ";
        const string Total = "total=";
        while (!text.IsEmpty)
        {
            int nl = text.IndexOf('\n');
            ReadOnlySpan<char> line = nl < 0 ? text : text[..nl];
            text = nl < 0 ? ReadOnlySpan<char>.Empty : text[(nl + 1)..];
            if (!line.StartsWith(Some, StringComparison.Ordinal)) continue;
            int k = line.IndexOf(Total, StringComparison.Ordinal);
            if (k < 0) return -1L;
            ReadOnlySpan<char> rest = line[(k + Total.Length)..].Trim();
            int sp = rest.IndexOf(' ');
            if (sp >= 0) rest = rest[..sp];
            return long.TryParse(rest, NumberStyles.Integer, CultureInfo.InvariantCulture, out long us) && us >= 0
                ? us
                : -1L;
        }
        return -1L;
    }

    private static long ReadMemAvailableBytes()
    {
        if (OperatingSystem.IsWindows())
        {
            MemoryStatus status = new() { Size = (uint)Unsafe.SizeOf<MemoryStatus>() };
            if (GlobalMemoryStatusEx(ref status) == 0) return -1L;
            return (long)Math.Min(Math.Min(status.AvailablePhysical, status.AvailableCommit), (ulong)long.MaxValue);
        }
        if (!OperatingSystem.IsLinux()) return -1L;
        try
        {
            foreach (string line in File.ReadLines("/proc/meminfo"))
            {
                if (!line.StartsWith("MemAvailable:", StringComparison.Ordinal)) continue;
                return ParseMemAvailableBytes(line);
            }
        }
        catch { }
        return -1L;
    }

    private static long ReadPsiSomeTotalUs()
    {
        if (!OperatingSystem.IsLinux()) return -1L;
        try { return ParsePsiSomeTotalUs(File.ReadAllText("/proc/pressure/memory")); }
        catch { return -1L; }
    }

    private static void RunMallocTrim(
        ExtenderLog? log, string why,
        ref long trimmedSlack, ref long lastTrimTick, long tickNow, out long postRss)
    {
        postRss = -1;
        if (!OperatingSystem.IsLinux()) return;
        long t0 = Stopwatch.GetTimestamp(), before = Environment.WorkingSet;
        MallocTrim(0);
        postRss = Environment.WorkingSet;
        Malloc(out _, out _, out long slackAfter);
        trimmedSlack = slackAfter;
        lastTrimTick = tickNow;
        log?.Info($"MemorySettle: trimmed ({why}), rss {before / MiB} -> {postRss / MiB} MiB in {(Stopwatch.GetTimestamp() - t0) * 1000 / Stopwatch.Frequency} ms");
    }

    private static void ResetRssPeak(
        long rss, ref long rssPeak, ref long managedAtRssPeak, ref long totalHeldAtRssPeak)
    {
        long managed = Math.Max(GC.GetTotalMemory(false), GC.GetGCMemoryInfo().TotalCommittedBytes);
        Malloc(out _, out long mallocHeld, out _);
        rssPeak = rss;
        managedAtRssPeak = managed;
        totalHeldAtRssPeak = managed + mallocHeld;
    }

    /// <summary>Off-thread watcher: handles glibc trims, mid-load compaction, and the two-tier in-play defense
    /// (Tier 1 non-blocking background Gen2 GC with temporary Interactive latency; Tier 2 blocking compaction at the
    /// hard ceiling) so gameplay never accumulates multi-gigabyte managed bloat into an OS swap storm.</summary>
    private static void Watch(ExtenderLog? log)
    {
        Affinity.ClearThis();
        SettleState s = _state;
        long freq = Stopwatch.Frequency;
        long hardFloor = GC.GetTotalMemory(false);
        long softFloor = hardFloor;
        long rssPeak = 0, managedAtRssPeak = 0, totalHeldAtRssPeak = 0;
        ResetRssPeak(Environment.WorkingSet, ref rssPeak, ref managedAtRssPeak, ref totalHeldAtRssPeak);
        Malloc(out _, out _, out long watchTrimmedSlack);

        bool wasCan = true;
        long lastSampleTick = 0, lastTrimTick = 0, prevPsiUs = -1;
        bool hasPressure = false;
        string pressureReason = "";

        bool softActive = false, softRequested = false;
        long softStartTick = 0, softBeforeBytes = 0, softBgIdx = 0, softFullIdx = 0, lastSoftDoneTick = 0;
        string softReason = "";

        for (;;)
        {
            int sleepMs = softActive && !softRequested ? SoftHandshakeMs : WatchMs;
            BlockingWait.Sleep(sleepMs, "between looks at the managed heap's growth");
            long tickNow = Stopwatch.GetTimestamp();
            if (s.TrimPending)
            {
                s.TrimPending = false;
                RunMallocTrim(log, "queued", ref watchTrimmedSlack, ref lastTrimTick, tickNow, out long postRss);
                if (postRss > 0) ResetRssPeak(postRss, ref rssPeak, ref managedAtRssPeak, ref totalHeldAtRssPeak);
            }

            long now = GC.GetTotalMemory(false);
            bool can = s.CanCompact;
            if (can)
            {
                if (softActive)
                {
                    softActive = false;
                    softRequested = false;
                    s.RelaxLatency = false;
                }
                wasCan = true;
                hasPressure = false;
                prevPsiUs = -1;
                if (!LoadDue(hardFloor, now))
                {
                    hardFloor = Math.Min(hardFloor, now);
                    softFloor = Math.Min(softFloor, now);
                    continue;
                }
                long t0 = Stopwatch.GetTimestamp();
                Compact();
                long after = GC.GetTotalMemory(false);
                hardFloor = softFloor = after;
                s.DropCachesPending = true;
                ResetRssPeak(Environment.WorkingSet, ref rssPeak, ref managedAtRssPeak, ref totalHeldAtRssPeak);
                log?.Info($"MemorySettle: mid-load collection, managed {now / MiB} -> {after / MiB} MiB in {(Stopwatch.GetTimestamp() - t0) * 1000 / freq} ms");
                continue;
            }

            if (wasCan)
            {
                wasCan = false;
                hasPressure = false;
                prevPsiUs = -1;
                lastSampleTick = 0;
                ResetRssPeak(Environment.WorkingSet, ref rssPeak, ref managedAtRssPeak, ref totalHeldAtRssPeak);
            }

            if (lastSampleTick == 0 || tickNow - lastSampleTick >= PressureSampleSeconds * freq)
            {
                lastSampleTick = tickNow;
                GCMemoryInfo gcInfo = GC.GetGCMemoryInfo();
                long managedFootprint = Math.Max(now, gcInfo.TotalCommittedBytes);
                long rss = Environment.WorkingSet;
                Malloc(out _, out long mallocHeld, out long mallocFree);
                long totalHeld = managedFootprint + mallocHeld;
                if (rss >= rssPeak || totalHeld < totalHeldAtRssPeak)
                {
                    rssPeak = rss;
                    managedAtRssPeak = managedFootprint;
                    totalHeldAtRssPeak = totalHeld;
                }

                long memAvail = ReadMemAvailableBytes();
                long curPsiUs = ReadPsiSomeTotalUs();
                long psiDeltaUs = 0;
                if (curPsiUs >= 0)
                {
                    if (prevPsiUs >= 0) psiDeltaUs = Math.Max(0, curPsiUs - prevPsiUs);
                    prevPsiUs = curPsiUs;
                }

                var sample = new PressureSample(
                    memAvail, psiDeltaUs, gcInfo.MemoryLoadBytes, gcInfo.HighMemoryLoadThresholdBytes,
                    rss, rssPeak, managedFootprint, managedAtRssPeak, totalHeld, totalHeldAtRssPeak);
                hasPressure = HasMemoryPressure(in sample, out pressureReason);

                watchTrimmedSlack = Math.Min(watchTrimmedSlack, mallocFree);
                bool trimOnCooldown = lastTrimTick != 0 && tickNow - lastTrimTick < TrimCooldownSeconds * freq;
                if (OperatingSystem.IsLinux() && WatchTrimDue(watchTrimmedSlack, mallocFree, hasPressure, trimOnCooldown))
                {
                    RunMallocTrim(log, hasPressure ? $"pressure: {pressureReason}" : "slack",
                        ref watchTrimmedSlack, ref lastTrimTick, tickNow, out long postRss);
                    if (postRss > 0) ResetRssPeak(postRss, ref rssPeak, ref managedAtRssPeak, ref totalHeldAtRssPeak);
                }
            }

            if (softActive)
            {
                // GCMemoryInfo.Index for Background/FullBlocking advances when the collection completes (unlike
                // GC.CollectionCount(2), which increments at collection start).
                long curBgIdx = GC.GetGCMemoryInfo(GCKind.Background).Index;
                long curFullIdx = GC.GetGCMemoryInfo(GCKind.FullBlocking).Index;
                bool finished = curBgIdx != softBgIdx || curFullIdx != softFullIdx;
                if (!finished && !softRequested && s.LatencyRelaxed)
                {
                    GC.Collect(GC.MaxGeneration, GCCollectionMode.Forced, blocking: false, compacting: false);
                    softRequested = true;
                    curBgIdx = GC.GetGCMemoryInfo(GCKind.Background).Index;
                    curFullIdx = GC.GetGCMemoryInfo(GCKind.FullBlocking).Index;
                    finished = curBgIdx != softBgIdx || curFullIdx != softFullIdx;
                }

                bool timedOut = tickNow - softStartTick >= SoftTimeoutSeconds * freq;
                if (finished || timedOut)
                {
                    s.RelaxLatency = false;
                    softActive = false;
                    softRequested = false;
                    lastSoftDoneTick = tickNow;
                    long after = GC.GetTotalMemory(false);
                    softFloor = after;
                    hardFloor = NextHardFloor(hardFloor, after, finished);
                    if (finished) s.DropCachesPending = true;
                    ResetRssPeak(Environment.WorkingSet, ref rssPeak, ref managedAtRssPeak, ref totalHeldAtRssPeak);
                    long elapsedMs = (tickNow - softStartTick) * 1000 / freq;
                    log?.Info($"MemorySettle: soft bg-gc ({softReason}{(timedOut && !finished ? ", timeout" : "")}), managed {softBeforeBytes / MiB} -> {after / MiB} MiB in {elapsedMs} ms");
                    now = after;
                }
            }

            bool softOnCooldown = lastSoftDoneTick != 0 && tickNow - lastSoftDoneTick < SoftCooldownSeconds * freq;
            InPlayAction action = InPlayVerdict(softFloor, hardFloor, now, hasPressure, softActive, softOnCooldown);
            if (action == InPlayAction.HardCompact)
            {
                s.RelaxLatency = false;
                softActive = false;
                softRequested = false;
                long t0 = Stopwatch.GetTimestamp();
                Compact();
                long after = GC.GetTotalMemory(false);
                hardFloor = softFloor = after;
                s.DropCachesPending = true;
                long doneTick = Stopwatch.GetTimestamp();
                lastSoftDoneTick = doneTick;
                if (OperatingSystem.IsLinux())
                    RunMallocTrim(log, "ceiling", ref watchTrimmedSlack, ref lastTrimTick, doneTick, out _);
                ResetRssPeak(Environment.WorkingSet, ref rssPeak, ref managedAtRssPeak, ref totalHeldAtRssPeak);
                log?.Info($"MemorySettle: ceiling collection{(hasPressure ? $" ({pressureReason})" : "")}, managed {now / MiB} -> {after / MiB} MiB in {(doneTick - t0) * 1000 / freq} ms");
            }
            else if (action == InPlayAction.SoftBgGc)
            {
                softActive = true;
                softRequested = false;
                softStartTick = tickNow;
                softBeforeBytes = now;
                softBgIdx = GC.GetGCMemoryInfo(GCKind.Background).Index;
                softFullIdx = GC.GetGCMemoryInfo(GCKind.FullBlocking).Index;
                softReason = now - softFloor >= SoftGrowthBytes
                    ? $"growth +{(now - softFloor) / MiB} MiB"
                    : $"pressure: {pressureReason}, +{(now - softFloor) / MiB} MiB";
                s.RelaxLatency = true;
            }
            else if (!softActive)
            {
                hardFloor = Math.Min(hardFloor, now);
                softFloor = Math.Min(softFloor, now);
            }
            else
            {
                hardFloor = Math.Min(hardFloor, now);
            }
        }
    }

    /// <summary>Off-device: period settle, mid-load growth, two-tier in-play verdicts, pressure detection, trim
    /// thresholds, latency target, and Linux <c>/proc</c> parsers. Oracle: hand-written MiB/µs totals.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "MemorySettle.SelfCheck");
        var s = new SettleState();
        Verdict At(long allocated, long slack) => Step(s, allocated * MiB, slack * MiB);
        check.Expect(At(2000, 0) == default, "a period still loading was interrupted");
        check.Expect(At(2003, 0) == new Verdict(true, true), "a load that went quiet was not settled");
        check.Expect(At(2006, 0) == default, "an idle period settled again");
        check.Expect(At(2009, 300) == new Verdict(false, true), "native memory freed with no managed load was not trimmed");
        check.Expect(At(2012, 300) == default, "free bytes mallinfo still counts after a trim trimmed again");
        check.Expect(At(2015, 100) == default, "malloc reusing its free bytes asked for a trim");
        check.Expect(At(2018, 240) == new Verdict(false, true), "free bytes returning after reuse were not trimmed");
        check.Expect(!LoadDue(1000 * MiB, 1767 * MiB), "767 MiB of growth collected mid-load");
        check.Expect(LoadDue(1000 * MiB, 1768 * MiB), "768 MiB of growth did not collect mid-load");
        check.Expect(!LoadDue(1000 * MiB, 900 * MiB), "a shrinking heap collected mid-load");

        // LatencyTarget: Frame stays SustainedLowLatency during play unless Watch asked for a soft-GC window.
        check.Expect(LatencyTarget(canCompact: true, relaxLatency: false) == GCLatencyMode.Interactive, "menu/hold should use Interactive");
        check.Expect(LatencyTarget(canCompact: false, relaxLatency: false) == GCLatencyMode.SustainedLowLatency, "active play should use SustainedLowLatency");
        check.Expect(LatencyTarget(canCompact: false, relaxLatency: true) == GCLatencyMode.Interactive, "active play with RelaxLatency should use Interactive");
        check.Expect(LatencyTarget(canCompact: true, relaxLatency: true) == GCLatencyMode.Interactive, "menu/hold with RelaxLatency should use Interactive");

        // InPlayVerdict: Tier 1 soft background GC, pressure early trigger, and Tier 2 hard ceiling fallback.
        long f = 2000 * MiB;
        check.Expect(InPlayVerdict(f, f, f + 255 * MiB, pressure: false, softInFlight: false, softOnCooldown: false) == InPlayAction.None,
            "255 MiB growth without pressure triggered soft GC early");
        check.Expect(InPlayVerdict(f, f, f + 256 * MiB, pressure: false, softInFlight: false, softOnCooldown: false) == InPlayAction.SoftBgGc,
            "256 MiB growth did not trigger Tier 1 soft background GC");
        check.Expect(InPlayVerdict(f, f, f + 300 * MiB, pressure: false, softInFlight: true, softOnCooldown: false) == InPlayAction.None,
            "in-flight soft GC triggered a duplicate soft GC");
        check.Expect(InPlayVerdict(f + 300 * MiB, f, f + 767 * MiB, pressure: false, softInFlight: false, softOnCooldown: false) == InPlayAction.SoftBgGc,
            "767 MiB growth past hardFloor should prefer soft bg-gc before hard ceiling");
        check.Expect(InPlayVerdict(f + 768 * MiB, f, f + 768 * MiB, pressure: false, softInFlight: true, softOnCooldown: true) == InPlayAction.HardCompact,
            "768 MiB growth past hardFloor did not trigger Tier 2 hard compact (even with soft GC in flight)");
        check.Expect(InPlayVerdict(f, f, f - 100 * MiB, pressure: true, softInFlight: false, softOnCooldown: false) == InPlayAction.None,
            "a shrinking heap triggered an in-play GC");

        // Under host memory pressure: soft trigger lowers to 64 MiB (with cooldown) and hard ceiling tightens to 640 MiB.
        check.Expect(InPlayVerdict(f, f, f + 63 * MiB, pressure: true, softInFlight: false, softOnCooldown: false) == InPlayAction.None,
            "63 MiB growth under pressure triggered soft GC below minimum growth");
        check.Expect(InPlayVerdict(f, f, f + 64 * MiB, pressure: true, softInFlight: false, softOnCooldown: false) == InPlayAction.SoftBgGc,
            "64 MiB growth under pressure did not trigger Tier 1 soft background GC");
        check.Expect(InPlayVerdict(f, f, f + 64 * MiB, pressure: true, softInFlight: false, softOnCooldown: true) == InPlayAction.None,
            "pressure soft GC ignored cooldown");
        check.Expect(InPlayVerdict(f, f, f + 256 * MiB, pressure: true, softInFlight: false, softOnCooldown: true) == InPlayAction.SoftBgGc,
            "256 MiB soft growth did not override pressure cooldown");
        check.Expect(InPlayVerdict(f + 600 * MiB, f, f + 639 * MiB, pressure: true, softInFlight: false, softOnCooldown: false) == InPlayAction.None,
            "639 MiB growth under pressure triggered hard compact early");
        check.Expect(InPlayVerdict(f + 640 * MiB, f, f + 640 * MiB, pressure: true, softInFlight: false, softOnCooldown: false) == InPlayAction.HardCompact,
            "640 MiB growth under pressure did not trigger Tier 2 hard compact");

        // HasMemoryPressure: MemAvailable, PSI stall, .NET high memory load, and RSS-shrink swap-out signature.
        var healthy = new PressureSample(
            MemAvailableBytes: 4096 * MiB, PsiSomeDeltaUs: 0,
            MemoryLoadBytes: 8000 * MiB, HighMemoryLoadThresholdBytes: 14000 * MiB,
            RssBytes: 3000 * MiB, RssPeakBytes: 3000 * MiB,
            ManagedFootprintBytes: 2000 * MiB, ManagedAtRssPeakBytes: 2000 * MiB,
            TotalHeldBytes: 3500 * MiB, TotalHeldAtRssPeakBytes: 3500 * MiB);
        check.Expect(!HasMemoryPressure(in healthy, out _), "healthy host was flagged as under memory pressure");
        check.Expect(!HasMemoryPressure(healthy with { MemAvailableBytes = -1 }, out _), "missing /proc/meminfo (Windows) flagged pressure");
        check.Expect(!HasMemoryPressure(healthy with { MemAvailableBytes = 1536 * MiB }, out _), "1536 MiB MemAvailable flagged pressure");
        check.Expect(HasMemoryPressure(healthy with { MemAvailableBytes = 1535 * MiB }, out _), "1535 MiB MemAvailable missed low-RAM pressure");
        check.Expect(!HasMemoryPressure(healthy with { PsiSomeDeltaUs = 9_999 }, out _), "sub-threshold PSI delta flagged pressure");
        check.Expect(HasMemoryPressure(healthy with { PsiSomeDeltaUs = 10_000 }, out _), "10 ms PSI memory stall missed pressure");
        check.Expect(HasMemoryPressure(healthy with { MemoryLoadBytes = 14000 * MiB }, out _), "GC HighMemoryLoadThreshold missed pressure");
        check.Expect(!HasMemoryPressure(healthy with { HighMemoryLoadThresholdBytes = 0, MemoryLoadBytes = 14000 * MiB }, out _),
            "zero HighMemoryLoadThreshold flagged pressure");
        var swapOut = healthy with
        {
            RssBytes = 2872 * MiB, RssPeakBytes = 3000 * MiB,
            ManagedFootprintBytes = 2064 * MiB, ManagedAtRssPeakBytes = 2000 * MiB,
            TotalHeldBytes = 3564 * MiB, TotalHeldAtRssPeakBytes = 3500 * MiB,
        };
        check.Expect(HasMemoryPressure(in swapOut, out _), "RSS shrink with growing managed footprint missed swap-out pressure");
        check.Expect(!HasMemoryPressure(swapOut with { TotalHeldBytes = 3400 * MiB }, out _),
            "legitimate native release (totalHeld dropped) falsely flagged swap-out pressure");
        check.Expect(!HasMemoryPressure(swapOut with { ManagedFootprintBytes = 2032 * MiB }, out _),
            "RSS shrink without enough managed growth falsely flagged swap-out pressure");

        // WatchTrimDue: off-frame glibc trim thresholds and cooldown.
        check.Expect(!WatchTrimDue(100 * MiB, 355 * MiB, pressure: false, onCooldown: false), "255 MiB slack trimmed without pressure");
        check.Expect(WatchTrimDue(100 * MiB, 356 * MiB, pressure: false, onCooldown: false), "256 MiB slack did not trim without pressure");
        check.Expect(!WatchTrimDue(100 * MiB, 500 * MiB, pressure: false, onCooldown: true), "trim ignored cooldown");
        check.Expect(!WatchTrimDue(100 * MiB, 163 * MiB, pressure: true, onCooldown: false), "63 MiB slack trimmed under pressure");
        check.Expect(WatchTrimDue(100 * MiB, 164 * MiB, pressure: true, onCooldown: false), "64 MiB slack did not trim under pressure");

        // Linux /proc parsers (pure, cross-platform).
        const string meminfo = "MemTotal:       32768000 kB\nMemFree:          512000 kB\nMemAvailable:    1500000 kB\n";
        check.Expect(ParseMemAvailableBytes(meminfo) == 1500000L * 1024L, "ParseMemAvailableBytes misread /proc/meminfo");
        check.Expect(ParseMemAvailableBytes("MemTotal: 1000 kB\n") == -1L, "ParseMemAvailableBytes did not return -1 when absent");
        const string psi = "some avg10=1.23 avg60=0.45 avg300=0.12 total=987654\nfull avg10=0.00 avg60=0.00 avg300=0.00 total=100\n";
        check.Expect(ParsePsiSomeTotalUs(psi) == 987654L, "ParsePsiSomeTotalUs misread /proc/pressure/memory");
        check.Expect(ParsePsiSomeTotalUs("full avg10=0.00 total=100\n") == -1L, "ParsePsiSomeTotalUs did not return -1 without some line");

        // NextHardFloor: a completed background Gen2 GC establishes the new live-set baseline; a timeout keeps hardFloor pinned.
        check.Expect(NextHardFloor(1000 * MiB, 1455 * MiB, softFinished: true) == 1455 * MiB,
            "completed soft bg-gc did not advance hardFloor to surviving live set");
        check.Expect(NextHardFloor(1000 * MiB, 1455 * MiB, softFinished: false) == 1000 * MiB,
            "timed-out soft bg-gc must not advance hardFloor past old baseline");
        check.Expect(NextHardFloor(1455 * MiB, 1200 * MiB, softFinished: false) == 1200 * MiB,
            "timed-out soft bg-gc with shrinking heap should lower hardFloor");

        log.Info(check.Ok ? "MemorySettle.SelfCheck: passed" : "MemorySettle.SelfCheck: FAILED");
    }
}
