using System;
using System.Collections.Generic;
using System.Diagnostics;
using CX.Framework;

namespace CX.Alloy.Db;

internal static unsafe partial class TexRegistry
{
    /// <summary>Jobs and notes out of their seats: each is a job somewhere between its offer and its upload, or the words of
    /// a result not filed yet.</summary>
    private static (int Jobs, int Notes) SeatsTaken() => (cxrs_work_rented(), _notes.All.Count - _notes.Free.Count);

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
        (int Jobs, int Notes) before = SeatsTaken();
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
        check.Expect(SeatsTaken() == before, $"{SeatsTaken()} seats of jobs and notes taken after the check, {before} before");
        log.Info(check.Ok ? $"TexRegistry.WorkersWake.SelfCheck: passed ({Workers} workers, {Stopwatch.GetElapsedTime(started).TotalMilliseconds:F0} ms)"
                          : "TexRegistry.WorkersWake.SelfCheck: FAILED");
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
