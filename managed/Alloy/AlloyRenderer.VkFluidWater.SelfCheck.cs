using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Off-device regression check for fluid water area-edge resets and dry-scene box clearing:
    /// transitioning from a high-water area into a water-free area must never carry stale water boxes into
    /// underwater camera detection or ground-wetness UBO bindings.</summary>
    internal static void SelfCheckFluidWaterReset(ExtenderLog log)
    {
        var check = new Checker(log, "AlloyRenderer.SelfCheckFluidWaterReset");
        VkFluidWaterState keepFluid = _vkFluid;
        int waterCls = (int)AlloyClass.Water;
        int keepStart = _clsStart[waterCls];
        int keepEnd = _clsEnd[waterCls];
        bool wasEnabled = Water.Enabled.V;
        bool wasFluid = Water.Fluid.V;
        bool wasWetLens = Water.WetLens.V;
        try
        {
            Water.Enabled.SetTransient(true);
            Water.Fluid.SetTransient(true);
            Water.WetLens.SetTransient(false);

            var box = new FluidWaterBox { MinX = 40f, MaxX = 52f, MinY = 16f, MaxY = 28f, WaterZ = 25f };
            var eye = new Vector3(46f, 22f, 20f);
            var sceneA = new DbId(0xF901u);
            var sceneB = new DbId(0xF902u);

            // 1. Wet area populates both _vkFluid.Area and FluidWater; camera below WaterZ goes underwater.
            _vkFluid = new VkFluidWaterState { WaterBoxScratch = [box] };
            ref VkFluidArea a0 = ref _vkFluid.Area.Current;
            a0.PartsCleared = true;
            a0.GroundWetReady = true;
            a0.FftInitialized = true;
            a0.ObsCaptured = true;
            a0.FlowSolved = true;
            a0.FlowSolvedBias = new Vector2(1f, 0f);
            a0.SubdivReady = true;
            a0.SubdivSig = 0x1234ul;
            a0.SubdivRunCount = 1;
            a0.SubdivVertCount = 6;
            a0.CurrentUboOffset = 256;
            a0.UboBlockBytes = 656;
            a0.UboFrame = 1;
            a0.WaterBoxCount = 1;
            a0.DripTailFrames = 10;
            _clsStart[waterCls] = 0;
            _clsEnd[waterCls] = 1;
            FluidWater.Reset();
            FluidWater.Frame(sceneA, 1, eye, Vector2.Zero, 0f, FluidWater.FixedDt);
            FluidWater.SetWaterBoxes(_vkFluid.WaterBoxScratch.AsSpan(0, 1));
            FluidWater.UpdateCamera(eye, 0.1f, 1.0f, FluidWater.FixedDt);
            check.Expect(FluidWater.CameraUnderwaterActive && FluidWater.WaterBoxCount == 1,
                "wet area activates underwater camera inside cached water tile box");

            // 2. Area-edge PassRegistry.Global.Revoke resets _vkFluid.Area and FluidWater completely.
            PassRegistry.Global.Revoke();
            ref VkFluidArea a1 = ref _vkFluid.Area.Current;
            check.Expect(!a1.SubdivReady && a1.WaterBoxCount == 0 && a1.SubdivRunCount == 0
                      && !a1.ObsCaptured && !a1.FlowSolved && !a1.FftInitialized
                      && !a1.GroundWetReady && a1.UboBlockBytes == 0 && a1.UboFrame == 0
                      && a1.DripTailFrames == 0 && FluidWater.WaterBoxCount == 0 && !FluidWater.CameraUnderwaterActive,
                "PassRegistry.Global.Revoke resets all per-area fluid CPU/GPU state and UBO markers");

            // 3. Even advancing AreaClock alone (without calling VkFluidWaterReset) wipes _vkFluid.Area.
            _vkFluid.Area.Current.SubdivReady = true;
            _vkFluid.Area.Current.WaterBoxCount = 1;
            _vkFluid.Area.Current.GroundWetReady = true;
            _vkFluid.Area.Current.UboBlockBytes = 656;
            AreaClock.Advance();
            ref VkFluidArea a2 = ref _vkFluid.Area.Current;
            check.Expect(!a2.SubdivReady && a2.WaterBoxCount == 0 && !a2.GroundWetReady && a2.UboBlockBytes == 0,
                "AreaClock.Advance alone zeroes VkFluidArea structurally without a manual reset call");

            // 4. Entering a water-free area does not re-inject boxes or trigger underwater optics.
            _clsStart[waterCls] = 0;
            _clsEnd[waterCls] = 0;
            FluidWater.Frame(sceneB, 2, eye, Vector2.Zero, 0f, FluidWater.FixedDt);
            bool needSyncDry = VkFluidSyncCachedWaterBoxes(_vkFluid);
            FluidWater.UpdateCamera(eye, 0.1f, 1.0f, FluidWater.FixedDt);
            check.Expect(!needSyncDry && FluidWater.WaterBoxCount == 0 && !FluidWater.CameraUnderwaterActive,
                "water-free area after revoke stays dry with zero water boxes");

            // 5. Defense-in-depth: dry scene clears stale _vkFluid/FluidWater boxes even without a prior revoke.
            _vkFluid.Area.Current.SubdivReady = true;
            _vkFluid.WaterBoxScratch = [box];
            _vkFluid.Area.Current.WaterBoxCount = 1;
            FluidWater.SetWaterBoxes(_vkFluid.WaterBoxScratch.AsSpan(0, 1));
            bool needSyncStale = VkFluidSyncCachedWaterBoxes(_vkFluid);
            FluidWater.UpdateCamera(eye, 0.1f, 1.0f, FluidWater.FixedDt);
            check.Expect(!needSyncStale && !_vkFluid.Area.Current.SubdivReady && _vkFluid.Area.Current.WaterBoxCount == 0
                      && FluidWater.WaterBoxCount == 0 && !FluidWater.CameraUnderwaterActive,
                "scene with zero water slots clears stale cached water boxes instead of re-injecting them");

            // 6. Wet scene with cached subdiv still re-syncs boxes when FluidWater.WaterBoxCount == 0,
            //    and requests subdiv sync when SubdivReady is false.
            _clsStart[waterCls] = 0;
            _clsEnd[waterCls] = 1;
            _vkFluid.Area.Current.SubdivReady = true;
            _vkFluid.WaterBoxScratch = [box];
            _vkFluid.Area.Current.WaterBoxCount = 1;
            bool needSyncCached = VkFluidSyncCachedWaterBoxes(_vkFluid);
            check.Expect(!needSyncCached && FluidWater.WaterBoxCount == 1,
                "wet scene with ready subdiv re-syncs cached boxes without rebuilding");
            _vkFluid.Area.Current.SubdivReady = false;
            bool needSyncFresh = VkFluidSyncCachedWaterBoxes(_vkFluid);
            check.Expect(needSyncFresh, "wet scene with SubdivReady=false requests subdiv sync");
        }
        finally
        {
            _vkFluid = keepFluid;
            _clsStart[waterCls] = keepStart;
            _clsEnd[waterCls] = keepEnd;
            Water.Enabled.SetTransient(wasEnabled);
            Water.Fluid.SetTransient(wasFluid);
            Water.WetLens.SetTransient(wasWetLens);
            FluidWater.Reset();
        }
        log.Info(check.Ok ? "AlloyRenderer.SelfCheckFluidWaterReset: passed" : "AlloyRenderer.SelfCheckFluidWaterReset: FAILED");
    }
}
