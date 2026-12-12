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

            // 1. Wet area populates both _vkFluid cache and FluidWater; camera below WaterZ goes underwater.
            _vkFluid = new VkFluidWaterState
            {
                PartsCleared = true,
                GroundWetStale = false,
                FftInitialized = true,
                ObsCaptured = true,
                FlowSolved = true,
                FlowSolvedBias = new Vector2(1f, 0f),
                SubdivReady = true,
                SubdivSig = 0x1234ul,
                SubdivRunCount = 1,
                SubdivVertCount = 6,
                CurrentUboOffset = 256,
                UboBlockBytes = 656,
                UboFrame = 1,
                WaterBoxScratch = [box],
                WaterBoxCount = 1,
                DripTailFrames = 10,
            };
            _clsStart[waterCls] = 0;
            _clsEnd[waterCls] = 1;
            FluidWater.Reset();
            FluidWater.Frame(sceneA, 1, eye, Vector2.Zero, 0f, FluidWater.FixedDt);
            FluidWater.SetWaterBoxes(_vkFluid.WaterBoxScratch.AsSpan(0, 1));
            FluidWater.UpdateCamera(eye, 0.1f, 1.0f, FluidWater.FixedDt);
            check.Expect(FluidWater.CameraUnderwaterActive && FluidWater.WaterBoxCount == 1,
                "wet area activates underwater camera inside cached water tile box");

            // 2. Area-edge PassRegistry.Global.Revoke resets _vkFluid and FluidWater completely.
            PassRegistry.Global.Revoke();
            check.Expect(!_vkFluid.SubdivReady && _vkFluid.WaterBoxCount == 0 && _vkFluid.SubdivRunCount == 0
                      && !_vkFluid.ObsCaptured && !_vkFluid.FlowSolved && !_vkFluid.FftInitialized
                      && _vkFluid.GroundWetStale && _vkFluid.UboBlockBytes == 0 && _vkFluid.UboFrame == -1
                      && _vkFluid.DripTailFrames == 0 && FluidWater.WaterBoxCount == 0 && !FluidWater.CameraUnderwaterActive,
                "PassRegistry.Global.Revoke resets all per-area fluid CPU/GPU state and UBO markers");

            // 3. Entering a water-free area does not re-inject boxes or trigger underwater optics.
            _clsStart[waterCls] = 0;
            _clsEnd[waterCls] = 0;
            FluidWater.Frame(sceneB, 2, eye, Vector2.Zero, 0f, FluidWater.FixedDt);
            bool needSyncDry = VkFluidSyncCachedWaterBoxes(_vkFluid);
            FluidWater.UpdateCamera(eye, 0.1f, 1.0f, FluidWater.FixedDt);
            check.Expect(!needSyncDry && FluidWater.WaterBoxCount == 0 && !FluidWater.CameraUnderwaterActive,
                "water-free area after revoke stays dry with zero water boxes");

            // 4. Defense-in-depth: dry scene clears stale _vkFluid/FluidWater boxes even without a prior revoke.
            _vkFluid.SubdivReady = true;
            _vkFluid.WaterBoxScratch = [box];
            _vkFluid.WaterBoxCount = 1;
            FluidWater.SetWaterBoxes(_vkFluid.WaterBoxScratch.AsSpan(0, 1));
            bool needSyncStale = VkFluidSyncCachedWaterBoxes(_vkFluid);
            FluidWater.UpdateCamera(eye, 0.1f, 1.0f, FluidWater.FixedDt);
            check.Expect(!needSyncStale && !_vkFluid.SubdivReady && _vkFluid.WaterBoxCount == 0
                      && FluidWater.WaterBoxCount == 0 && !FluidWater.CameraUnderwaterActive,
                "scene with zero water slots clears stale cached water boxes instead of re-injecting them");

            // 5. Wet scene with cached subdiv still re-syncs boxes when FluidWater.WaterBoxCount == 0,
            //    and requests subdiv sync when SubdivReady is false.
            _clsStart[waterCls] = 0;
            _clsEnd[waterCls] = 1;
            _vkFluid.SubdivReady = true;
            _vkFluid.WaterBoxScratch = [box];
            _vkFluid.WaterBoxCount = 1;
            bool needSyncCached = VkFluidSyncCachedWaterBoxes(_vkFluid);
            check.Expect(!needSyncCached && FluidWater.WaterBoxCount == 1,
                "wet scene with ready subdiv re-syncs cached boxes without rebuilding");
            _vkFluid.SubdivReady = false;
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
