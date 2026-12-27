using System;
using System.Diagnostics;
using System.Threading;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The stage's worker pool: N persistent threads plus the main thread, each running one static chunk
/// of <see cref="AlloyRenderer.StageRange"/>. A woken worker SPINS on the job generation for up to
/// <see cref="SpinUs"/> before it blocks again, because wake latency can cost as much as the work. Invariants:
/// nothing writes the texture index, the handle hash or the ownership tables while a stage runs; and the game thread does not leave
/// <see cref="Run"/> while a worker is inside a job. A worker that was suspended (the PC slept, or the system gave its core away) goes on
/// at any instruction, and no word it may still write can be told from a good one. So what it does is waited for, and what nobody began
/// the game thread does itself. The last resort is a worker that hangs, for which the game must not: after <see cref="GiveUpMs"/> the
/// frame goes on without it, the pool rests until it is out (<see cref="Quiet"/>), nothing it may read is freed or moved until then, and
/// after that everything is staged anew (<see cref="LateOut"/>).</summary>
internal static class StagePool
{
    /// <summary>Chunks including the main thread's; the knob's ceiling is one less.</summary>
    internal const int MaxChunks = 8;
    /// <summary>How long a worker spins for the job after a pre-wake: the routing walk it hides is ~1ms.</summary>
    private const long SpinUs = 4000;
    /// <summary>...and after finishing a job. The next one is a frame away, so the worker blocks almost at
    /// once: spinning here burned a core per worker for the rest of every frame (six workers read as
    /// three busy cores on the client with the GPU at 30%), and the driver thread wants those cores.</summary>
    private const long SpinAfterJobUs = 100;
    /// <summary>A wait this long for a worker is told in the log.</summary>
    private const int SlowMs = 500;
    /// <summary>...and one this long is over: whatever a worker does by then, it is not a share of a pass.</summary>
    private const int GiveUpMs = 5_000;
    /// <summary>The most that one look at the workers counts for in such a wait. One that took longer is the PC asleep, or the game thread
    /// itself held, and a worker had no more of that time than it.</summary>
    private const int LookMs = 20;
    /// <summary>Rounds of the join until the game thread does what no worker has begun: one that spins has come long before.</summary>
    private const int Patience = 64;
    private static readonly Thread?[] _threads = new Thread?[MaxChunks];
    private static readonly SemaphoreSlim[] _go = new SemaphoreSlim[MaxChunks];
    /// <summary>1 while the worker spins on the generation, 0 once it is committed to blocking. A release only
    /// goes to a worker at 0: releasing a spinner leaves a stale count, so it wakes straight back into a full
    /// <see cref="SpinUs"/> window with no job. Dekker pair with the publish -- the worker stores 0 then
    /// re-reads the generation, Run stores the generation then reads this, both with full fences.</summary>
    private static readonly int[] _spinning = new int[MaxChunks];
    private static int _pending, _chunks, _gen;
    /// <summary>The generation whose chunk a worker may take, 0 once somebody has: the worker as it enters the job, or the game thread
    /// when nobody came. So a worker that never comes holds nothing up, and one that comes late finds nothing to do.</summary>
    private static readonly int[] _offered = new int[MaxChunks];
    /// <summary>What a chunk threw. The game thread stages alone from then on, until the pool is <see cref="Back"/>.</summary>
    private static Exception? _fault;
    /// <summary>How long the pool rests after a fault, and how often a session it comes back by itself. What throws again and again
    /// costs a pass staged twice each time.</summary>
    private const int RestMs = 10_000, MostReturns = 3;
    private static long _restsUntil;
    private static int _returns;
    /// <summary>Waits past <see cref="SlowMs"/> this session. The first is told, the second, the fourth and so on.</summary>
    private static int _slow;
    /// <summary>A worker was left inside a job, and nobody has staged anew what it wrote since.</summary>
    private static bool _left;
    private static Action<int, int> _job = AlloyRenderer.StageRange;
    /// <summary>The generation a worker starts from, captured by its CREATOR before Start: a thread that reads
    /// it itself can come up after Run has already published the next job and mistake it for seen.</summary>
    private static readonly int[] _seenAtStart = new int[MaxChunks];

    /// <summary>The player asks for the pool again: as in a new session. While a worker is left inside a job there is none to be had, and
    /// it comes back as soon as that one is out.</summary>
    internal static void Rearm()
    {
        _returns = 0;
        _restsUntil = 0;
        if (Quiet) _fault = null;
    }

    /// <summary>GAME THREAD, before a pass: the chunks it is cut into with that many workers, which is one while the pool rests.</summary>
    internal static int Chunks(int workers, ExtenderLog? log)
        => _fault != null && !Back(Stopwatch.GetTimestamp(), log) ? 1 : Math.Min(workers, MaxChunks - 1) + 1;

    /// <summary>A worker that was left inside a job is out of it, and <see cref="LateOut"/> has not said so yet: what was kept of the passes
    /// before may hold what it wrote.</summary>
    internal static bool IsOut => _left && Quiet;

    /// <summary>GAME THREAD, before a pass: true once, when a worker that was left inside a job is out of it. Whatever it wrote in between
    /// went over words of later frames, so the caller stages everything anew.</summary>
    internal static bool LateOut()
    {
        if (!IsOut) return false;
        _left = false;
        return true;
    }

    /// <summary>The pool has rested long enough, and not too often, and no worker is inside a job: it works again.</summary>
    private static bool Back(long now, ExtenderLog? log)
    {
        if (!Quiet || _returns == MostReturns || now < _restsUntil) return false;
        _fault = null;
        _returns++;
        log?.Info($"StagePool: the workers are back ({_returns} of {MostReturns} times this session)");
        return true;
    }

    /// <summary>No worker is inside a job: true whenever the game thread is not in <see cref="Run"/>, but for a worker that hangs. That one
    /// may read a model or a pose whenever it goes on, so while this is false neither is freed or moved.</summary>
    internal static bool Quiet => Volatile.Read(ref _pending) == 0;

    /// <summary>Wake the workers ahead of the job so the routing walk hides their wake latency. Cheap when
    /// they are already spinning: the semaphore is capped at one and never over-released.</summary>
    internal static void Prewake(int chunks)
    {
        if (_fault != null) return;
        chunks = RustHost.P19TailsStagePoolClampChunks(chunks, Environment.ProcessorCount);
        for (int w = 1; w < chunks; w++)
        {
            Ensure(w);
            if (Volatile.Read(ref _spinning[w]) == 0 && _go[w].CurrentCount == 0) _go[w].Release();
        }
    }

    /// <summary>Run the job over <paramref name="chunks"/> chunks, chunk 0 on the caller. Every worker is out when it
    /// returns, but one that hangs. False then and when a chunk threw: the caller must redo the work serially, and the pool rests.</summary>
    internal static bool Run(int chunks, ExtenderLog? log, int testGapMs = 0, int slowMs = SlowMs, int giveUpMs = GiveUpMs)
    {
        if (_fault != null || !Quiet) return false;
        // never more chunks than cores or MaxChunks: on a one-core box spinners starve each other, and >MaxChunks would OOB
        chunks = RustHost.P19TailsStagePoolClampChunks(chunks, Environment.ProcessorCount);
        if (chunks == 1) { try { _job(0, 1); } catch (Exception e) { _fault = e; } return _fault == null || Rests(log); }
        Prewake(chunks);
        if (testGapMs > 0) BlockingWait.Sleep(testGapMs, "self-check only: outlive the workers' spin window");
        _chunks = chunks;
        // Both BEFORE the publish: a spinning worker can see the new generation, run a tiny chunk and reach its decrement in less
        // time than a store takes to land.
        int gen = _gen + 1;
        Volatile.Write(ref _pending, chunks - 1);
        for (int w = 1; w < chunks; w++) Volatile.Write(ref _offered[w], gen);
        Interlocked.Increment(ref _gen);   // the job is published; spinning workers see it now
        // ...and a worker whose spin window ran out before this (a slow box, a long routing walk) is blocked
        // on its semaphore with nobody left to release it -- CI lost chunk 1 that way. Release past the
        // publish too; a still-spinning worker just takes one more window.
        for (int w = 1; w < chunks; w++) if (Volatile.Read(ref _spinning[w]) == 0 && _go[w].CurrentCount == 0) _go[w].Release();
        try { _job(0, chunks); }
        catch (Exception e) { _fault = e; }
        // no Sleep(1) in the join: SpinOnce() sleeps a millisecond after 20 iterations, which is the budget
        long last = Stopwatch.GetTimestamp(), waited = 0;
        bool told = false;
        for (int spins = 0; Volatile.Read(ref _pending) > 0; spins++)
        {
            // yield past the first few spins: on an oversubscribed box the straggler needs this core
            if (spins < Patience) Thread.SpinWait(32); else Thread.Yield();
            if (spins == Patience) for (int w = 1; w < chunks; w++) if (Take(w, gen)) Do(w);
            waited += Look(ref last, Stopwatch.GetTimestamp());
            if (!told && waited > Ticks(slowMs))
            {
                told = true;
                _slow++;
                if (int.IsPow2(_slow)) log?.Info($"StagePool: a worker is not done after {slowMs} ms, and the frame waits for it (time {_slow} this session)");
            }
            if (waited > Ticks(giveUpMs))
            {
                _left = true;
                _fault = new TimeoutException($"a worker is not done after {giveUpMs} ms");
                break;
            }
        }
        return _fault == null || Rests(log);
    }

    private static long Ticks(int ms) => ms * Stopwatch.Frequency / 1000;

    /// <summary>What the time since the last look counts for.</summary>
    private static long Look(ref long last, long now)
    {
        long took = Math.Min(now - last, Ticks(LookMs));
        last = now;
        return took;
    }

    /// <summary>A chunk threw, or a worker is left in one: says so, and that is no pass.</summary>
    private static bool Rests(ExtenderLog? log)
    {
        _restsUntil = Stopwatch.GetTimestamp() + Ticks(RestMs);
        string until = _returns == MostReturns ? "for the rest of the session (set /alloy threads for the workers again)" : $"for {RestMs / 1000} s";
        if (_left) until += ", and until that worker is out";
        log?.Info($"StagePool: a share of the stage {(_left ? "hangs" : "threw")}; the pass is staged again, and the game thread stages alone {until} -- {_fault}");
        return false;
    }

    /// <summary>Chunk <paramref name="w"/>, by whoever took it.</summary>
    private static void Do(int w)
    {
        try { _job(w, _chunks); }
        catch (Exception e) { _fault = e; }   // an unhandled exception on a NativeAOT worker kills the process
        Interlocked.Decrement(ref _pending);
    }

    /// <summary>True for the one that takes chunk <paramref name="w"/> of that generation.</summary>
    private static bool Take(int w, int gen) => Interlocked.CompareExchange(ref _offered[w], 0, gen) == gen;

    private static void Ensure(int w)
    {
        if (_threads[w] != null) return;
        _go[w] = new SemaphoreSlim(0, 1);
        _seenAtStart[w] = Volatile.Read(ref _gen);
        var t = new Thread(Loop) { IsBackground = true, Name = $"cx-stage-{w}" };
        _threads[w] = t;
        t.Start(w);
    }

    private static void Loop(object? arg)
    {
        int w = (int)arg!;
        Affinity.ClearThis();   // created by the (possibly pinned) main thread; the workers must not share its core
        int seen = _seenAtStart[w];
        while (true)
        {
            _go[w].Wait();
            Interlocked.Exchange(ref _spinning[w], 1);
            long spinUntil = RustHost.P19TailsStagePoolDeadlineTicks(Stopwatch.GetTimestamp(), Stopwatch.Frequency, SpinUs);
            int idle = 0;
            while (true)
            {
                int g = Volatile.Read(ref _gen);
                if (g != seen)
                {
                    seen = g;
                    if (Take(w, g)) Do(w);
                    spinUntil = RustHost.P19TailsStagePoolDeadlineTicks(Stopwatch.GetTimestamp(), Stopwatch.Frequency, SpinAfterJobUs);
                }
                else if (Stopwatch.GetTimestamp() > spinUntil)
                {
                    Interlocked.Exchange(ref _spinning[w], 0);   // full fence, then the re-read: a job published meanwhile is ours
                    if (Volatile.Read(ref _gen) == seen) break;
                    Interlocked.Exchange(ref _spinning[w], 1);
                }
                else if ((++idle & 15) == 0) Thread.Yield();
                else Thread.SpinWait(64);
            }
        }
    }

    /// <summary>Four chunks sum disjoint ranges of 1..1000 into one array; the total is the serial sum.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        string? lost = ALostWorker() ?? AHeldWorker() ?? AHungWorker() ?? AFault();
        long[] part = new long[MaxChunks];
        bool early = false;
        var saved = _job;
        _job = (w, chunks) =>
        {
            RustHost.P19TailsStagePoolChunkRange(1000, w, chunks, out int from, out int to);
            long s = 0; for (int k = from; k < to; k++) s += k + 1;
            part[w] = s;
            if (w != 0 && Quiet) Volatile.Write(ref early, true);
        };
        // three runs: the second finds the workers spinning; the third publishes 20ms after the pre-wake,
        // past the spin window, so every worker has blocked again and must be released past the publish
        bool ok = Run(4, log) && Run(4, log) && Run(4, log, testGapMs: 20);
        _job = saved;
        long total = 0; foreach (long v in part) total += v;
        ok &= total == 500500 && !early && Quiet && lost == null;   // the frame edge frees models only while no worker is out
        log.Info(ok ? "StagePool.SelfCheck: passed (4 chunks, three runs)" : $"StagePool.SelfCheck: FAILED -- sum {total}, quiet {Quiet}, quiet inside a job {early}, fault {_fault}{lost}");
        return ok;
    }

    /// <summary>A worker that never comes for its chunk: the caller does it, no model's memory goes before that is done, and all of it
    /// does after, when the chunk is no longer to be had. Null when so.</summary>
    private static string? ALostWorker()
    {
        if (_threads[1] != null || Environment.ProcessorCount < 2) return null;   // the pool is at work already
        KeptBlock.SettleForCheck();
        long before = RustHost.MdlBlocksLive, during = 0;
        KeptSelfCheck.Drop();
        GC.Collect();
        GC.WaitForPendingFinalizers();
        (_threads[1], _go[1]) = (Thread.CurrentThread, new SemaphoreSlim(0, 1));
        bool quiet = false;
        string did = "";
        var saved = _job;
        _job = (w, _) =>
        {
            did += w;
            quiet |= Quiet;
            ModelCache.FrameEdge();
            KeptBlock.SettleHere();
            during = RustHost.MdlBlocksLive - before;
        };
        bool whole = Run(2, null);
        _threads[1] = null;
        bool toBeHad = Take(1, _gen), after = Quiet;
        ModelCache.FrameEdge();
        KeptBlock.SettleHere();
        long left = RustHost.MdlBlocksLive - before;
        _job = saved;
        return whole && did == "01" && !quiet && during == 1 && !toBeHad && after && left == 0 ? null
             : $"; with a worker that never comes: whole {whole}, chunks done '{did}', quiet before {quiet} and after {after}, blocks {during} and {left}, its chunk to be had {toBeHad}, fault {_fault}";
    }

    /// <summary>After a chunk threw the pool rests, and comes back when its time is over; after so many times it does not, until it is
    /// asked for. Null when so.</summary>
    private static string? AFault()
    {
        if (Environment.ProcessorCount < 2) return null;
        var saved = _job;
        string did = "";
        bool throws = true;
        _job = (w, _) => { if (w == 1 && Volatile.Read(ref throws)) throw new InvalidOperationException("the self-check's own"); };
        for (int k = 0; k <= MostReturns; k++)
        {
            Volatile.Write(ref throws, true);
            did += Run(2, null) ? "ran " : "threw ";
            did += $"{Chunks(3, null)} {(Run(2, null) ? "ran" : "rests")} ";
            did += $"{(Back(_restsUntil - 1, null) ? "early" : "not yet")} {(Back(_restsUntil, null) ? "back" : "gone")}, ";
            Volatile.Write(ref throws, false);
            if (_fault == null) did += $"{Chunks(3, null)} {(Run(2, null) ? "ran" : "threw")}; ";
        }
        Rearm();
        did += $"asked for: {Chunks(3, null)} {(Run(2, null) ? "ran" : "threw")}, back {_returns}";
        _job = saved;
        const string Once = "threw 1 rests not yet back, 4 ran; ", Want = Once + Once + Once + "threw 1 rests not yet gone, asked for: 4 ran, back 0";
        return did == Want ? null : $"; after a fault: {did}";
    }

    /// <summary>A worker that is held inside its chunk for far longer than any wait is meant to be, as when the PC sleeps: the caller is
    /// still there when it goes on, whether the caller's own chunk throws or not. Null when so.</summary>
    private static string? AHeldWorker()
    {
        if (Environment.ProcessorCount < 2) return null;
        var saved = _job;
        string? wrong = null;
        foreach (bool throws in (bool[])[false, true])
        {
            using var inside = new ManualResetEventSlim();
            bool gone = false, seen = false, done = false;
            _job = (w, _) =>
            {
                if (w == 0)
                {
                    inside.Wait(10_000);   // so that nobody but the worker does its chunk
                    if (throws) throw new InvalidOperationException("the self-check's own");
                    return;
                }
                inside.Set();
                BlockingWait.Sleep(40, "self-check only: a worker the system holds");
                seen = Volatile.Read(ref gone);
                Volatile.Write(ref done, true);
            };
            int slow = _slow;
            bool whole = Run(2, null, slowMs: 1);
            bool waited = Volatile.Read(ref done) && Quiet;
            Volatile.Write(ref gone, true);
            if (whole == throws || !waited || seen || _slow != slow + 1 || (_fault != null) != throws)
                wrong ??= $"; with a worker held for 40 ms{(throws ? " and a chunk that throws" : "")}: whole {whole}, waited for {waited}, it went on beside the frame {seen}, long waits {_slow - slow}, fault {_fault}";
            Rearm();
        }
        (_slow, _job) = (0, saved);
        return wrong;
    }

    /// <summary>For a check: a worker was left inside a job and is out of it now.</summary>
    internal static void LeftForCheck() => _left = true;

    /// <summary>A worker that hangs inside its chunk: the caller goes on without it after a while, does not come to the pool, whoever asks for
    /// it, and gives no pose slot away, until the worker is out. Then it is told so, once, and the pool works again. An hour in which the
    /// PC slept is none that was waited. Null when so.</summary>
    private static string? AHungWorker()
    {
        if (Environment.ProcessorCount < 2) return null;
        var saved = _job;
        using ManualResetEventSlim inside = new(), free = new();
        int at = 0;
        _job = (w, _) =>
        {
            if (w == 0) { inside.Wait(10_000); return; }
            inside.Set();
            free.Wait(10_000);
            Volatile.Write(ref at, 1);
        };
        string did = Run(2, null, slowMs: 1, giveUpMs: 30) ? "whole" : "left";
        did += $" {(Quiet ? "quiet" : "busy")} {Chunks(3, null)} {(LateOut() ? "out" : "in")}";
        Rearm();
        int gen = _gen, slot = AlloyRenderer.DbAllocBone();
        AlloyRenderer.DbFreeBone(slot);
        did += $", asked for: {Chunks(3, null)} {(Run(2, null) ? "ran" : "rests")} {_gen - gen} pose {(slot < 0 ? "none" : "given")} {Volatile.Read(ref at)}";
        free.Set();
        for (int k = 0; k < 2_000 && !Quiet; k++) BlockingWait.Sleep(1, "self-check only: a worker that hung comes out");
        did += $", {(LateOut() ? "out" : "in")} {(LateOut() ? "twice" : "once")} {Volatile.Read(ref at)}";
        _job = static (_, _) => { };
        slot = AlloyRenderer.DbAllocBone();
        AlloyRenderer.DbFreeBone(slot);
        did += $", {Chunks(3, null)} {(Run(2, null) ? "ran" : "rests")} pose {(slot < 0 ? "none" : "given")}";
        long last = 0, hour = Look(ref last, 3_600 * Stopwatch.Frequency), look = Look(ref last, last + 1);
        Rearm();
        (_slow, _job) = (0, saved);
        const string Want = "left busy 1 in, asked for: 1 rests 0 pose none 0, out once 1, 4 ran pose given";
        return did == Want && hour == Ticks(LookMs) && look == 1 ? null : $"; with a worker that hangs: {did}, an hour asleep counts {hour} and a look {look}";
    }
}
