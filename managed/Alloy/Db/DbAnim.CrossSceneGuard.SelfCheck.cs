using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>Per-scene frame-serial guard and dispatched-behaviour re-entry (<c>Gob::Animate</c> @0x59d8c0 vs
/// <c>CAurObject::AnimateExternal</c> @0x53a560). Oracle: the fixture's wave track moves <c>mid</c> 2 m/s along
/// +X, so a single 0.25 s step is 0.5 m and any double-step shows up directly in <c>mid.X</c>.</summary>
public static unsafe partial class DbAnim
{
    private sealed class CrossSceneCheckState
    {
        public DbId Target;
        public DbId PeerA;
        public DbId PeerB;
        public DbId EventExtTarget;
        public int ControlCalls;
        public int EventExtCalls;
        public bool EventTriggered;
    }

    private static readonly CrossSceneCheckState _xscene = new();

    [UnmanagedCallersOnly]
    private static void CrossSceneAttachControl(IntPtr self, float dt)
    {
        _xscene.ControlCalls++;
        AnimateObject(_xscene.Target, dt);
    }

    [UnmanagedCallersOnly]
    private static void CycleControlA(IntPtr self, float dt)
    {
        _xscene.ControlCalls++;
        AnimateObject(_xscene.PeerB, dt);
    }

    [UnmanagedCallersOnly]
    private static void CycleControlB(IntPtr self, float dt)
    {
        _xscene.ControlCalls++;
        AnimateObject(_xscene.PeerA, dt);
    }

    [UnmanagedCallersOnly]
    private static void OnEventForceExternal(nint self, byte* evName, nint userData)
    {
        if (_xscene.EventTriggered) return;
        _xscene.EventTriggered = true;
        _xscene.EventExtCalls++;
        AnimateObject(_xscene.EventExtTarget, 0.25f);
    }

    // Given a world object already stepped in the world scene, and seven GUI panel objects whose dispatched
    // behaviours call Gob::Animate(worldObj, dt) when the panel scene animates
    // When the panel scene animates (including with a 1e6 init dt)
    // Then the world object does not advance again, while genuine AnimateExternal calls outside dispatch still step
    private static void CrossSceneGuard(Checker check, ExtenderLog log)
    {
        ModelDef m = Chain();
        DbId world = SceneDb.Scenes.Alloc();
        DbId panel = SceneDb.Scenes.Alloc();
        SceneDb.SceneIsWorld[world.Index] = true;
        SceneDb.SceneAnimOn[world.Index] = true;
        SceneDb.SceneIsWorld[panel.Index] = false;
        SceneDb.SceneAnimOn[panel.Index] = true;

        Span<nint> attachVtbl = stackalloc nint[16];
        attachVtbl.Fill((nint)(delegate* unmanaged<IntPtr, float, void>)&CrossSceneAttachControl);
        Span<nint> cycAVtbl = stackalloc nint[16];
        cycAVtbl.Fill((nint)(delegate* unmanaged<IntPtr, float, void>)&CycleControlA);
        Span<nint> cycBVtbl = stackalloc nint[16];
        cycBVtbl.Fill((nint)(delegate* unmanaged<IntPtr, float, void>)&CycleControlB);

        Span<nint> attachBeh = stackalloc nint[2];
        Span<nint> cycABeh = stackalloc nint[2];
        Span<nint> cycBBeh = stackalloc nint[2];

        const int PanelCount = 7;
        DbId[] panels = new DbId[PanelCount];
        DbId w = default, w2 = default, wOff = default, wBeh = default, wEvt = default, wSide = default, cycA = default, cycB = default;
        nint evtShell = 0, evtCb = 0;
        bool freshTables = false;
        bool savedView = _view.On;

        fixed (nint* pAttachVtbl = attachVtbl, pCycAVtbl = cycAVtbl, pCycBVtbl = cycBVtbl,
                     pAttachBeh = attachBeh, pCycABeh = cycABeh, pCycBBeh = cycBBeh)
        {
            attachBeh[0] = (nint)pAttachVtbl;
            cycABeh[0] = (nint)pCycAVtbl;
            cycBBeh[0] = (nint)pCycBVtbl;
            try
            {
                _view.On = false;

                // 1. Direct cross-scene dependency respects the target's own scene pass.
                w = Subject(m, world, out int wFirst);
                ScanTree(w.Index);
                PlayAnimation(w, "wave", 1f, RunFlags.NoFadeIn, 0f);
                Animate(world, 0.25f);
                check.Expect(NearV(SceneDb.PartPos[wFirst + 1], new Vector3(0.5f, 0f, 0f)),
                             "world animate advances a world object by 0.25 s (0.5 m)");

                Animate(panel, 0.25f);
                int skippedBefore = _skipped;
                StepObject(w, 0.25f, 1);
                check.Expect(_skipped == skippedBefore + 1 && NearV(SceneDb.PartPos[wFirst + 1], new Vector3(0.5f, 0f, 0f)),
                             "a panel animate does not invalidate a world object's per-scene frame serial");

                Animate(world, 0.25f);
                check.Expect(NearV(SceneDb.PartPos[wFirst + 1], new Vector3(1.0f, 0f, 0f)),
                             "the next world animate advances the world object once more (1.0 m)");

                // 2. Seven dispatched panel behaviours calling Gob::Animate(w, dt) must not double-step w.
                for (int k = 0; k < PanelCount; k++)
                {
                    panels[k] = Subject(m, panel, out _);
                    SetBehavior(panels[k], (nint)pAttachBeh);
                }
                _xscene.Target = w;
                _xscene.ControlCalls = 0;
                skippedBefore = _skipped;
                Animate(panel, 0.25f);
                check.Expect(_xscene.ControlCalls == PanelCount,
                             "all seven dispatched panel behaviours ran during the panel animate");
                check.Expect(_skipped == skippedBefore + PanelCount
                             && NearV(SceneDb.PartPos[wFirst + 1], new Vector3(1.0f, 0f, 0f)),
                             "dispatched CrossSceneAttach-style controls skip a world target already stepped this pass");

                // Large panel-init dt (1e6 s) must also be skipped when the world target already stepped.
                Animate(panel, 1000000f);
                check.Expect(NearV(SceneDb.PartPos[wFirst + 1], new Vector3(1.0f, 0f, 0f)),
                             "a 1e6 panel init dt through dispatched behaviours does not advance an already-stepped world target");

                // Reverse order: if the panel runs before the world object has stepped in its current pass,
                // only the first of the seven dispatched controls steps it; the other six skip.
                w2 = Subject(m, world, out int w2First);
                ScanTree(w2.Index);
                PlayAnimation(w2, "wave", 1f, RunFlags.NoFadeIn, 0f);
                _xscene.Target = w2;
                _xscene.ControlCalls = 0;
                skippedBefore = _skipped;
                Animate(panel, 0.25f);
                check.Expect(_xscene.ControlCalls == PanelCount
                             && _skipped == skippedBefore + (PanelCount - 1)
                             && NearV(SceneDb.PartPos[w2First + 1], new Vector3(0.5f, 0f, 0f)),
                             "before the world pass stamps a target, seven panel controls step it once and skip six");

                Animate(world, 0.25f);
                check.Expect(NearV(SceneDb.PartPos[w2First + 1], new Vector3(1.0f, 0f, 0f)),
                             "the subsequent world animate advances that target once more (1.0 m)");

                // 3. Dispatched behaviours respect the view gate instead of bypassing _view.On, and a world
                // target held by its world pass stays skipped during a subsequent panel walk.
                ViewLatch(Vector3.Zero, Vector3.UnitY, 45f, 1.8f, 0.1f, 200f, default, hasSun: false, 0f);
                wOff = Walker(m, world, BehindCamera, out int wOffFirst);
                wBeh = Subject(m, world, out _);
                SetBehavior(wBeh, (nint)pAttachBeh);
                _animAt[wOff.Index] = 0;
                _xscene.Target = wOff;
                StepObject(wBeh, 0.25f, 0);
                check.Expect(NearV(SceneDb.PartPos[wOffFirst + 1], new Vector3(1.0f, 0f, 0f)),
                             "a dispatched behaviour calling Gob::Animate does not bypass an active view gate on an off-view target");
                Animate(panel, 0.25f);
                check.Expect(NearV(SceneDb.PartPos[wOffFirst + 1], new Vector3(1.0f, 0f, 0f)),
                             "...and a subsequent panel walk skips the held target via its world scene serial");
                SetBehavior(wBeh, 0);
                _view.On = false;

                // 4. Genuine CAurObject::AnimateExternal outside dispatch still forces one step.
                Animate(world, 0.25f);
                // w was at 1.0 m before the world pass above; wait -- w2 stepped in world too, so check w delta.
                float wBeforeExt = SceneDb.PartPos[wFirst + 1].X;
                AnimateObject(w, 0.25f);
                check.Expect(MathF.Abs(SceneDb.PartPos[wFirst + 1].X - (wBeforeExt + 0.5f)) < 1e-4f
                             && _serial.BehaviorDepth == 0,
                             "genuine AnimateObject outside behaviour dispatch still forces one external step");

                // 5. Event callback inside a dispatched dependency step can still issue a genuine external step,
                // while sibling dispatched controls remain guarded afterward.
                wSide = Subject(m, world, out int wSideFirst);
                ScanTree(wSide.Index);
                PlayAnimation(wSide, "wave", 1f, RunFlags.NoFadeIn, 0f);
                Animate(world, 0.25f); // stamps wSide at 0.5 m for world's current pass

                wEvt = Subject(m, world, out int wEvtFirst);
                ScanTree(wEvt.Index);
                PlayAnimation(wEvt, "wave", 1f, RunFlags.NoFadeIn, 0f);
                evtShell = EventShell(check, log, wEvt, out freshTables);
                byte* any = stackalloc byte[2];
                any[0] = (byte)'*'; any[1] = 0;
                evtCb = Listen(evtShell, (nint)(delegate* unmanaged<nint, byte*, nint, void>)&OnEventForceExternal, any);

                _xscene.Target = wEvt;
                _xscene.EventExtTarget = wSide;
                _xscene.EventTriggered = false;
                _xscene.EventExtCalls = 0;
                Animate(panel, 0.5f);
                check.Expect(_xscene.EventExtCalls == 1
                             && NearV(SceneDb.PartPos[wSideFirst + 1], new Vector3(1.0f, 0f, 0f)),
                             "an event fired during a dispatched dependency step can still issue a genuine AnimateExternal");
                check.Expect(NearV(SceneDb.PartPos[wEvtFirst + 1], new Vector3(1.0f, 0f, 0f))
                             && _serial.BehaviorDepth == 0,
                             "...and sibling panel controls still skip the dependency once it has stepped");

                // 6. Cyclic dispatched behaviours on un-scened objects terminate at MaxDepth without overflow.
                cycA = Subject(m, default, out _);
                cycB = Subject(m, default, out _);
                SetBehavior(cycA, (nint)pCycABeh);
                SetBehavior(cycB, (nint)pCycBBeh);
                _xscene.PeerA = cycA;
                _xscene.PeerB = cycB;
                _xscene.ControlCalls = 0;
                StepObject(cycA, 0.016f, 0);
                check.Expect(_xscene.ControlCalls == MaxDepth && _serial.BehaviorDepth == 0,
                             "cyclic dispatched behaviours bound recursion at MaxDepth and restore dispatch depth");
            }
            finally
            {
                _view.On = savedView;
                _serial.BehaviorDepth = 0;
                _xscene.Target = default;
                _xscene.PeerA = default;
                _xscene.PeerB = default;
                _xscene.EventExtTarget = default;
                _xscene.ControlCalls = 0;
                _xscene.EventExtCalls = 0;
                _xscene.EventTriggered = false;
                if (evtShell != 0)
                {
                    if (evtCb != 0) Seam.CallbackList.Remove(evtShell, evtCb);
                    DropEventShell(wEvt.Index, evtShell, freshTables);
                }
                for (int k = 0; k < PanelCount; k++)
                {
                    if (!panels[k].IsNull) { SetBehavior(panels[k], 0); Drop(panels[k]); }
                }
                if (!cycA.IsNull) { SetBehavior(cycA, 0); Drop(cycA); }
                if (!cycB.IsNull) { SetBehavior(cycB, 0); Drop(cycB); }
                if (!w.IsNull) Drop(w);
                if (!w2.IsNull) Drop(w2);
                if (!wOff.IsNull) Drop(wOff);
                if (!wBeh.IsNull) { SetBehavior(wBeh, 0); Drop(wBeh); }
                if (!wEvt.IsNull) Drop(wEvt);
                if (!wSide.IsNull) Drop(wSide);
                SceneDestroyed(world);
                SceneDestroyed(panel);
                check.Expect(AnimSerialState.SceneFrame[world.Index] == 0 && AnimSerialState.SceneFrame[panel.Index] == 0,
                             "SceneDestroyed clears the scene's animation pass serial before the slot is recycled");
                SceneDb.Scenes.Free(world);
                SceneDb.Scenes.Free(panel);
            }
        }
    }
}
