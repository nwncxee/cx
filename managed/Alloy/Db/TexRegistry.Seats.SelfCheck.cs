using System;
using System.Collections.Generic;
using System.Diagnostics;
using CX.Framework;

namespace CX.Alloy.Db;

internal static unsafe partial class TexRegistry
{
    /// <summary>What textures on their way have out: a job somewhere between its offer and its upload, the words of a result not
    /// filed yet, a decoded picture, and a sheet or a ripple, which its slot may have taken over since.</summary>
    internal readonly record struct Loose(int Jobs, int Notes, int Pictures, int Motions);

    internal static Loose LooseNow() => new(cxrs_work_rented(), _notes.All.Count - _notes.Free.Count, TexDecode.Out, TexMotion.Alive);

    /// <summary>Holds <paramref name="play"/> to leaving nothing out that was not before it.</summary>
    internal static T LeavesNothing<T>(Checker check, Func<T> play)
    {
        Loose before = LooseNow();
        T made = play();
        check.Expect(LooseNow() == before, $"{LooseNow()} is out after it, {before} before");
        return made;
    }

    /// <summary>Lets go of all that is queued, as the loss of a device does; whatever is out of its seat then stays out.</summary>
    private static void DropQueued()
    {
        cxrs_work_device_lost();
        SweepDropped();
    }

    /// <summary>Found test: a decode worker that waits is woken by an offer, and by a drain that makes room in a lane that
    /// was full. Oracle: files that answer from memory, four worker threads or more, each wait of the check's bounded.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void WorkersWakeSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TexRegistry.WorkersWake.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the session's own workers are at work"); return; }
        Loose before = LooseNow();
        long started = Stopwatch.GetTimestamp();
        using (var on = new OracleHost(static _ => { }))
        {
            Renderer.TexPreview.V = false;
            var held = new List<TexId>();
            TexId Ask(string name, long mib)
            {
                on.Files[name] = new OracleFile { Bytes = mib << 20 };
                TexId id = Acquire(name);
                held.Add(id);
                return id;
            }
            int Done() => Queued(WorkList.Out).Length;
            // a worker looks for a job before it waits: only one that waits by now needs the waking
            void AllWait() => BlockingWait.Sleep(30, "the workers of a self-check to find nothing to do");
            _stand.ByHand = false;
            StartWorker();
            cxrs_tex_workers_by_hand(0);

            int woken = 0;
            for (; woken < 5; woken++)
            {
                AllWait();
                Ask($"cx_wake_{woken}", 1);
                if (!Soon(() => Done() == woken + 1)) break;
            }
            check.Expect(woken == 5, $"an offer wakes no waiting worker: after {woken} textures one was not read within {WakeLimitMs} ms");

            if (woken == 5)
            {
                Ask("cx_wake_big", 40);
                bool full = Soon(() => Done() == 6);
                AllWait();
                Ask("cx_wake_late", 1);
                AllWait();
                bool stopped = Done() == 6 && Queued(WorkList.In).Length == 1;
                Drain();
                check.Expect(full && stopped, $"precondition: with {Flow().Out >> 20} MiB decoded the workers leave the lane alone");
                check.Expect(Soon(() => { if (Done() > 0) Drain(); return Queued(WorkList.In).Length == 0 && InFlight == 0; }),
                             $"a drain that makes room wakes no waiting worker: {InFlight} textures still on their way after {WakeLimitMs} ms");
                Tick();
                check.Expect(held.TrueForAll(Resident), "a texture the workers read is not here after the drain and the tick");
            }
            // no job may be in a worker's hands when the files go
            Soon(() => Flow().Pending == Queued(WorkList.In).Length + Queued(WorkList.Out).Length);
            _stand.ByHand = true;
            cxrs_tex_workers_by_hand(1);
            DropQueued();
        }
        check.Expect(LooseNow() == before, $"{LooseNow()} is out after the check, {before} before");
        log.Info(check.Ok ? $"TexRegistry.WorkersWake.SelfCheck: passed ({Workers} workers, {Stopwatch.GetElapsedTime(started).TotalMilliseconds:F0} ms)"
                          : "TexRegistry.WorkersWake.SelfCheck: FAILED");
    }

    /// <summary>Found test: the loss of a device lets go at once of every job that waits, read or not, and of the one in a worker's
    /// hands as it comes back. Oracle: the count of what is out.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void LossSweepsSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TexRegistry.LossSweeps.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the registry holds the session's own textures"); return; }
        using (var on = new OracleHost(static _ => { }))
        {
            Loose before = LooseNow();
            byte[] file = new DecodeScript().Ms(894720068, 16, 16, 5, 5);
            _stand.Decode = j => { Decode(j, file); return null; };
            for (int k = 0; k < 4; k++) { on.Files[$"cx_swept_{k}"] = new OracleFile(); Acquire($"cx_swept_{k}", priority: false); }
            on.Work(2);
            on.Take(1);
            check.Expect(LooseNow() == before with { Jobs = before.Jobs + 4, Pictures = before.Pictures + 3 }, $"precondition: {LooseNow()} is out with four jobs, three of them read, {before} before");
            ContextLost();
            check.Expect(LooseNow() == before with { Jobs = before.Jobs + 1, Pictures = before.Pictures + 1 }, $"{LooseNow()} is out after a loss with one job in a worker's hands, {before} before");
            on.Back();
            check.Expect(LooseNow() == before, $"{LooseNow()} is out when that one is back, {before} before");
            DropQueued();
        }
        log.Info(check.Ok ? "TexRegistry.LossSweeps.SelfCheck: passed" : "TexRegistry.LossSweeps.SelfCheck: FAILED");
    }

    /// <summary>Found test: a flipbook there was no memory for is no broken file: asked for a second later, it loads. Oracle: a
    /// sheet whose cell no machine has the memory for, then one it has.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void ScarceSheetSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TexRegistry.ScarceSheet.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the registry holds the session's own textures"); return; }
        using (var on = new OracleHost(static _ => { }))
        {
            Loose before = LooseNow();
            int side = int.MaxValue;
            _stand.Decode = j =>
            {
                Decode(j, new DecodeScript().Ms(894720068, 16, 16, 5, 5));
                (j.W, j.H, j.Channels, j.FullW) = (side, side, 4, 1);
                KeepSheet(j);
                (j.W, j.H, j.FullW) = (16, 16, 0);
                return null;
            };
            on.Files["cx_scarce"] = new OracleFile();
            TexId id = Acquire("cx_scarce");
            on.Work(); Drain(); Tick();
            check.Expect(StateOf(id) == TexState.Failed, $"precondition: with no memory for its sheet the texture is {StateOf(id)}, not failed");
            side = 1;
            on.Clock.Step(RetryMs);
            Release(Acquire("cx_scarce"));
            on.Work(); Drain(); Tick();
            check.Expect(Resident(id), $"a texture whose sheet found no memory is {StateOf(id)} when it is asked for a second later");
            Release(id); EvictIdle(); DropQueued();
            check.Expect(LooseNow() == before, $"{LooseNow()} is out after it, {before} before");
        }
        log.Info(check.Ok ? "TexRegistry.ScarceSheet.SelfCheck: passed" : "TexRegistry.ScarceSheet.SelfCheck: FAILED");
    }

    /// <summary>The wait after a first refused upload, in milliseconds. Oracle: what players were promised.</summary>
    private const long RetryMs = 1000;

    /// <summary>Found test: a texture the memory cannot hold is read ever less often, the loading screen's way too, and soon
    /// again after an area's edge. Oracle: the doubled waits written out, up to a minute.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void RefusedWaitsSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TexRegistry.RefusedWaits.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the registry holds the session's own textures"); return; }
        using (var on = new OracleHost(static _ => { }))
        {
            Loose before = LooseNow();
            Func<Job, (uint Name, ulong Handle, string? Why)>? upload = _sync.StandIn;
            StandInRead? files = ResourceStandIn;
            try
            {
                // The registry loads both again by itself, so each is counted by its name.
                int reads = 0;
                string of = "cx_refused";
                var tga = new byte[18 + 64];
                (tga[2], tga[12], tga[14], tga[16], tga[17]) = (2, 4, 4, 32, 8);
                ResourceStandIn = (string name, ushort type, out string? why) => { why = null; if (type != TgaResType) return null; if (name == of) reads++; return tga; };
                _sync.StandIn = static _ => (0, 0, "the device has no memory for it");
                byte[] file = new DecodeScript().Ms(894720068, 16, 16, 5, 5);
                _stand.Decode = j => { if (j.Resref == of) reads++; Decode(j, file); return null; };
                on.Files["cx_refused"] = new OracleFile();
                on.Files["cx_refused_now"] = new OracleFile();
                TexId id = Acquire("cx_refused"), now = Acquire("cx_refused_now");
                void Read() { on.Gpu.RefuseUpload = 9; on.Work(); Drain(); Tick(); }
                Read();
                check.Expect(StateOf(id) == TexState.Failed && StateOf(now) == TexState.Failed, $"precondition: {StateOf(id)} and {StateOf(now)}, not both refused");
                string Waits(Action ask, int most)
                {
                    var waits = new System.Text.StringBuilder();
                    long asked = on.Clock.NowMs;
                    reads = 0;
                    for (int k = 0; k < 400 && most > 0; k++)
                    {
                        on.Clock.Step(1000);
                        ask();
                        if (reads == 0) continue;
                        waits.Append(waits.Length == 0 ? "" : " ").Append((on.Clock.NowMs - asked) / 1000);
                        (asked, reads) = (on.Clock.NowMs, 0);
                        most--;
                    }
                    return waits.ToString();
                }
                string had = Waits(() => { Release(Acquire("cx_refused")); Read(); }, 8);
                check.Expect(had == "1 2 4 8 16 32 60 60", $"a texture that finds no memory is read after {had} s");
                on.Clock.Step(5000);
                RefusedAnew();
                had = Waits(() => { Release(Acquire("cx_refused")); Read(); }, 3);
                // Its last refusal is more than a second past, so it is read at once; from there on as after a first one.
                check.Expect(had == "1 1 2", $"past an area's edge it is read after {had} s");
                of = "cx_refused_now";
                RefusedAnew();
                on.Clock.Step(1000);
                EnsureResidentSync(now);
                had = Waits(() => EnsureResidentSync(now), 7);
                check.Expect(had == "1 2 4 8 16 32 60", $"asked for at once each second it is read after {had} s");
                Release(id); Release(now); EvictIdle(); DropQueued();
            }
            finally { _sync.StandIn = upload; ResourceStandIn = files; }
            check.Expect(LooseNow() == before, $"{LooseNow()} is out after it, {before} before");
        }
        log.Info(check.Ok ? "TexRegistry.RefusedWaits.SelfCheck: passed" : "TexRegistry.RefusedWaits.SelfCheck: FAILED");
    }

    /// <summary>How long a woken worker may take, and so how long a check whose worker sleeps on goes on for.</summary>
    private const int WakeLimitMs = 5000;

    private static bool Soon(Func<bool> done)
    {
        long from = Stopwatch.GetTimestamp();
        while (!done())
        {
            if (Stopwatch.GetElapsedTime(from).TotalMilliseconds > WakeLimitMs) return false;
            BlockingWait.Sleep(1, "a decode worker, in a self-check");
        }
        return true;
    }

    /// <summary>Found test: a texture's arrival marks the live parts that wait for it, and not one whose object went
    /// meanwhile. Oracle: two parts of a table of the check's own.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void DeadPartSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TexRegistry.DeadPart.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the registry holds the session's own textures"); return; }
        using (var on = new OracleHost(static _ => { }))
        {
            on.Files["cx_dead"] = new OracleFile();
            TexId id = Acquire("cx_dead");
            DbId live = SceneDb.Parts.Alloc(), dead = SceneDb.Parts.Alloc();
            AddDependent(id, live.Index);
            AddDependent(id, dead.Index);
            SceneDb.Parts.Free(dead);
            SceneDb.Parts.TakeDirty();
            long marks = _h->Marks;
            Land(id, 77, 64);
            check.Expect((SceneDb.Parts.DirtyAt(live.Index) & Dirty.Texture) != 0, "a part that waits is not marked when its texture comes");
            check.Expect((SceneDb.Parts.DirtyAt(dead.Index) & Dirty.Texture) == 0 && _h->Marks == marks + 1,
                         $"a part that went is marked when its texture comes ({_h->Marks - marks} marks)");
            DropQueued();
        }
        log.Info(check.Ok ? "TexRegistry.DeadPart.SelfCheck: passed" : "TexRegistry.DeadPart.SelfCheck: FAILED");
    }
}
