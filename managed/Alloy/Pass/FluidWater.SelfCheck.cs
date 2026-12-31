using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy;

internal static partial class FluidWater
{
    /// <summary>Off-device self-check for GPU fluid water CPU state: UBO layout, vertex stride,
    /// knobs, quality tiers, FFT wind dirty tracking, clipmap snapping, substep capping,
    /// wake movers, scene resets, and Rust water mesh subdivision.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "FluidWater.SelfCheck");
        bool wasEnabled = Water.Enabled.V;
        bool wasFluid = Water.Fluid.V, wasMaterials = Water.FluidMaterials.V;
        string wasQuality = Water.FluidQuality.V;
        string wasArea = Water.Area.V;
        bool wasSplashes = Water.Splashes.V;
        float wasCaustics = Water.Caustics.V;
        float wasFoam = Water.Foam.V;
        float wasClarity = Water.Clarity.V;
        bool wasImpOn = WorldImpulses.Enabled.V;
        try
        {
            FluidBlock.Pin(check);
            int vertBytes = Unsafe.SizeOf<CxFluidWaterVert>();
            check.Expect(vertBytes == 36, $"CxFluidWaterVert is 36 B (got {vertBytes} B)");
            int wetStepBytes = Unsafe.SizeOf<CxFluidWetStep>();
            check.Expect(wetStepBytes == 32, $"CxFluidWetStep is 32 B (got {wetStepBytes} B)");
            int flowBytes = Unsafe.SizeOf<CxFluidFlowParams>();
            check.Expect(flowBytes == 32, $"CxFluidFlowParams is 32 B (got {flowBytes} B)");
            CheckKnobsAndQuality(check);
            CheckSnappingFftAndSubsteps(check);
            CheckMoversAndSceneReset(check);
            CheckSubdivision(check);
            CheckSubmersionWetnessAndDrips(check);
            CheckUnderwaterCameraAndSplitLens(check);
            CheckMtrRiverFlow(check);
            CheckGroundWetness(check);
            CheckWaterlineGeometryAndAntiGlueing(check);
            CheckWaterfalls(check);
            CheckNavierStokes(check);
            CheckBuoyancy(check);
            CheckWaterZones(check);
            CheckLargeQuadRefWaterZ(check);
            CheckWaterGrid(check);
        }
        finally
        {
            Water.Enabled.SetTransient(wasEnabled);
            Water.Fluid.SetTransient(wasFluid);
            Water.FluidMaterials.SetTransient(wasMaterials);
            Water.FluidQuality.SetTransient(wasQuality);
            Water.Area.SetTransient(wasArea);
            Water.Splashes.SetTransient(wasSplashes);
            Water.Caustics.SetTransient(wasCaustics);
            Water.Foam.SetTransient(wasFoam);
            Water.Clarity.SetTransient(wasClarity);
            WorldImpulses.Enabled.SetTransient(wasImpOn);
            WorldImpulses.Reset();
            Reset();
        }
        log.Info(check.Ok ? "FluidWater.SelfCheck: passed" : "FluidWater.SelfCheck: FAILED");
    }

    private static void CheckKnobsAndQuality(Checker check)
    {
        check.Expect(!Water.Fluid.Default, "water.fluid defaults off");
        check.Expect(Water.Splashes.Default, "water.splashes defaults on");
        check.Expect(FftTiles == 4 && FlagObsReady == 8,
            $"FftTiles is 4 and FlagObsReady is 8 (got tiles={FftTiles}, flag={FlagObsReady})");
        check.Expect(Water.Caustics.Default == 1f && Water.Caustics.Min == 0f && Water.Caustics.Max == 2f,
            "water.caustics defaults to 1 over 0..2");
        check.Expect(Water.Foam.Default == 1f && Water.Foam.Min == 0f && Water.Foam.Max == 2f,
            "water.foam defaults to 1 over 0..2");
        check.Expect(Water.Clarity.Default == 1f && Water.Clarity.Min == 0.2f && Water.Clarity.Max == 3f,
            "water.clarity defaults to 1 over 0.2..3");
        check.Expect(Water.FluidQuality.ChoiceCount == 3
                  && Water.FluidQuality.RungValue(0) == "Low"
                  && Water.FluidQuality.RungValue(1) == "Medium"
                  && Water.FluidQuality.RungValue(2) == "High"
                  && Water.FluidQuality.RungValue(3) == "High",
            "water.fluid_quality ladders Low/Medium/High/High on effects quality");

        check.Expect(Water.FluidMaterials.Default, "water.fluid_materials defaults on: the module may choose its fluid water");
        Water.Enabled.SetTransient(true);
        Water.Fluid.SetTransient(false);
        CheckMaterialChoice(check);
        Water.FluidMaterials.SetTransient(false);
        check.Expect(!Active && !SplashesActive, "Active and SplashesActive are false while water.fluid is off");
        check.Expect(Water.Splashes.ShowIf != null && !Water.Splashes.ShowIf()
                  && Water.WetLens.ShowIf != null && !Water.WetLens.ShowIf()
                  && Water.FluidQuality.ShowIf != null && !Water.FluidQuality.ShowIf()
                  && Water.Caustics.ShowIf != null && !Water.Caustics.ShowIf()
                  && Water.Foam.ShowIf != null && !Water.Foam.ShowIf()
                  && Water.Clarity.ShowIf != null && !Water.Clarity.ShowIf(),
            "fluid-dependent water controls stay hidden while water.fluid and water.fluid_materials are off");
        Water.FluidMaterials.SetTransient(true);
        check.Expect(Water.Splashes.ShowIf() && Water.FluidQuality.ShowIf!() && Water.FluidMaterials.ShowIf!(),
            "fluid-dependent water controls show while the module may choose its fluid water");
        Water.Fluid.SetTransient(true);
        Water.Splashes.SetTransient(true);
        check.Expect(Active && SplashesActive, "Active and SplashesActive turn on live");
        check.Expect(Water.Splashes.ShowIf!() && Water.WetLens.ShowIf!() && Water.FluidQuality.ShowIf!()
                  && Water.Caustics.ShowIf!() && Water.Foam.ShowIf!() && Water.Clarity.ShowIf!(),
            "fluid-dependent water controls become visible when water.fluid is on");
        Water.Splashes.SetTransient(false);
        check.Expect(Active && !SplashesActive, "water.splashes toggles live independently");
        Water.Enabled.SetTransient(false);
        check.Expect(!Active && !SplashesActive, "master water.enabled off stands fluid down");
        Water.Enabled.SetTransient(true);
        Water.Splashes.SetTransient(true);

        Reset();
        Water.FluidQuality.SetTransient("Low");
        QualitySpec(out int lg, out float ls, out int lsub, out int lcap);
        check.Expect(QualityTier == 0 && lg == 128 && ls == 64f && lsub == 1 && lcap == 2048
                  && MathF.Abs(MaxEdgeMeters - 0.75f) < 1e-4f,
            $"Low quality spec is 128/64/1/2048/edge 0.75m (got {lg}/{ls}/{lsub}/{lcap}/edge {MaxEdgeMeters:F2}m)");

        Water.FluidQuality.SetTransient("Medium");
        QualitySpec(out int mg, out float ms, out int msub, out int mcap);
        check.Expect(QualityTier == 1 && mg == 256 && ms == 64f && msub == 2 && mcap == 4096
                  && MathF.Abs(MaxEdgeMeters - 0.50f) < 1e-4f,
            $"Medium quality spec is 256/64/2/4096/edge 0.50m (got {mg}/{ms}/{msub}/{mcap}/edge {MaxEdgeMeters:F2}m)");

        Water.FluidQuality.SetTransient("High");
        QualitySpec(out int hg, out float hs, out int hsub, out int hcap);
        check.Expect(QualityTier == 2 && hg == 512 && hs == 128f && hsub == 2 && hcap == 8192
                  && MathF.Abs(MaxEdgeMeters - 0.38f) < 1e-4f,
            $"High quality spec is 512/128/2/8192/edge 0.38m (got {hg}/{hs}/{hsub}/{hcap}/edge {MaxEdgeMeters:F2}m)");
        check.Expect(Describe().Contains("FFT 256x256", StringComparison.Ordinal),
            $"Describe reports dual-cascade FFT dimensions (got {Describe()})");
    }

    private static void CheckSnappingFftAndSubsteps(Checker check)
    {
        Water.Enabled.SetTransient(true);
        Water.Fluid.SetTransient(true);
        Water.FluidQuality.SetTransient("Medium"); // 256 over 64m => cellSize = 0.25m, snapCells = 8, snapWorld = 2.0m
        Water.Splashes.SetTransient(true);
        Reset();

        var scene = new DbId(0xF101u);
        Vector3 basePos = new(16.5f, 16.5f, 0f);
        Frame(scene, 1, basePos, new Vector2(1f, 0f), 0.25f, 0.05f);
        check.Expect(GridSize == 256 && ParticleCap == 4096 && PendingSubsteps == 2,
            $"Medium caps dt=0.05s at 2 substeps (got {PendingSubsteps}, grid={GridSize}, cap={ParticleCap})");

        bool initDirty = TakeFftInitDirty();
        check.Expect(initDirty && !TakeFftInitDirty(), "initial frame marks FFT spectrum init dirty and TakeFftInitDirty clears it");
        SetFftReady(true);
        SetReferenceWaterZ(1.75f);

        bool obsDirty = TakeObstacleCapture(out float ox, out float oy, out float oSpan, out float zBot, out float zTop);
        check.Expect(obsDirty
                  && !TakeObstacleCapture(out _, out _, out _, out _, out _)
                  && MathF.Abs(oSpan - 64f) < 1e-4f
                  && MathF.Abs(zBot - (1.75f - ObsZBelowM)) < 1e-4f
                  && MathF.Abs(zTop - (1.75f + ObsZAboveM)) < 1e-4f,
            $"initial reset triggers obstacle capture over 64m span and [-6,+10]m Z window (got span={oSpan}, z={zBot}..{zTop})");
        SetObstacleReady(true);

        PackBlock(out FluidBlock b0, 0, consumeReset: false);
        PackBlock(out FluidBlock b1, 1, consumeReset: true);
        check.Expect(FftReady && ObsReady
                  && MathF.Abs(ox - b0.Origin.X) < 1e-4f && MathF.Abs(oy - b0.Origin.Y) < 1e-4f
                  && (b0.Counts.Z & FlagReset) != 0
                  && (b0.Counts.Z & FlagSplashes) != 0
                  && (b0.Counts.Z & FlagFftReady) != 0
                  && (b0.Counts.Z & FlagObsReady) != 0
                  && b0.Shift.X == 0f && b0.Shift.Y == 0f
                  && (b1.Counts.Z & FlagReset) == 0
                  && (b1.Counts.Z & FlagFftReady) != 0
                  && (b1.Counts.Z & FlagObsReady) != 0
                  && b1.Shift.X == 0f && b1.Shift.Y == 0f,
            "initial substep 0 sets FlagReset, FlagFftReady, and FlagObsReady while substep 1 clears FlagReset");
        check.Expect(MathF.Abs(b0.Ocean.X - 48f) < 1e-4f
                  && MathF.Abs(b0.Ocean.Y - 9f) < 1e-4f
                  && MathF.Abs(b0.Ocean.Z - 1.15f) < 1e-4f
                  && MathF.Abs(b0.Ocean.W - 1.75f) < 1e-4f
                  && MathF.Abs(b0.Wind.W - 1f) < 1e-4f,
            $"FluidBlock packs uFlOcean cascade scales, reference water Z, and wave scale (got {b0.Ocean})");

        // Zero dt after reset schedules zero substeps and keeps FFT/obstacle clean under unchanged wind.
        Frame(scene, 2, basePos, new Vector2(1f, 0f), 0f, 0f);
        check.Expect(PendingSubsteps == 0 && !TakeFftInitDirty()
                  && !TakeObstacleCapture(out _, out _, out _, out _, out _),
            $"dt=0 after reset schedules 0 substeps and leaves FFT and obstacle capture clean (got {PendingSubsteps})");

        // Small movement within the 2 m snap cell produces zero shift and leaves FFT/obstacle clean.
        Frame(scene, 3, basePos + new Vector3(0.4f, 0.3f, 0f), new Vector2(1f, 0f), 0f, FixedDt);
        PackBlock(out FluidBlock bSmall, 0, consumeReset: true);
        check.Expect(PendingSubsteps == 1 && bSmall.Shift.X == 0f && bSmall.Shift.Y == 0f
                  && (bSmall.Counts.Z & FlagReset) == 0 && !TakeFftInitDirty()
                  && !TakeObstacleCapture(out _, out _, out _, out _, out _),
            "sub-snap movement produces zero shift and does not re-dirty FFT or obstacle capture");

        // Moving +2.0 m in X crosses exactly one snap cell (+8 integer texels on Medium) and dirties obstacle capture.
        Frame(scene, 4, basePos + new Vector3(2.0f, 0.3f, 0f), new Vector2(1f, 0f), 0f, 0.05f);
        PackBlock(out FluidBlock bSnap0, 0, consumeReset: false);
        PackBlock(out FluidBlock bSnap1, 1, consumeReset: true);
        check.Expect(bSnap0.Shift.X == 8f && bSnap0.Shift.Y == 0f
                  && (bSnap0.Counts.Z & FlagReset) == 0
                  && bSnap1.Shift.X == 0f && bSnap1.Shift.Y == 0f
                  && !TakeFftInitDirty()
                  && TakeObstacleCapture(out _, out _, out _, out _, out _)
                  && !TakeObstacleCapture(out _, out _, out _, out _, out _),
            $"2m move shifts exactly +8 texels on substep 0 ({bSnap0.Shift.X},{bSnap0.Shift.Y}), 0 on substep 1, and triggers obstacle capture");

        // Changing wind direction/speed triggers FFT spectrum re-initialization and packs live wind into uFlWind.
        Frame(scene, 5, basePos + new Vector3(2.0f, 0.3f, 0f), new Vector2(0f, 2f), 0f, FixedDt);
        PackBlock(out FluidBlock bWind, 0, consumeReset: true);
        check.Expect(TakeFftInitDirty() && !TakeFftInitDirty()
                  && MathF.Abs(bWind.Wind.Y - 1f) < 1e-4f && MathF.Abs(bWind.Wind.Z - 2f) < 1e-4f,
            $"significant wind change marks FFT init dirty once and packs dir/speed (got {bWind.Wind})");

        // Water level shift > 0.25m triggers obstacle re-capture.
        SetReferenceWaterZ(2.5f);
        check.Expect(TakeObstacleCapture(out _, out _, out _, out float zBot2, out float zTop2)
                  && MathF.Abs(zBot2 - (2.5f - ObsZBelowM)) < 1e-4f
                  && MathF.Abs(zTop2 - (2.5f + ObsZAboveM)) < 1e-4f,
            "reference water Z shift past 0.25m marks obstacle capture dirty with updated Z range");

        // Explicit MarkFftInitDirty schedules one re-synthesis.
        MarkFftInitDirty();
        check.Expect(TakeFftInitDirty() && !TakeFftInitDirty(),
            "MarkFftInitDirty schedules one FFT spectrum rebuild");

        // Teleporting past half the world span (> 32 m on Medium) triggers FlagReset, zeroes Shift, and dirties obstacle capture.
        Frame(scene, 7, basePos + new Vector3(40f, 0f, 0f), new Vector2(0f, 2f), 0f, FixedDt);
        PackBlock(out FluidBlock bJump, 0, consumeReset: true);
        check.Expect((bJump.Counts.Z & FlagReset) != 0 && bJump.Shift.X == 0f && bJump.Shift.Y == 0f
                  && TakeObstacleCapture(out _, out _, out _, out _, out _),
            "teleport past half span sets FlagReset, zeroes Shift, and triggers obstacle capture");

        // Water out of view: a frame whose block nobody consumes keeps uFlOrigin where the GPU clipmaps sit, and the
        // shift it owed is added to the next stepping frame's instead of being dropped.
        Frame(scene, 8, basePos + new Vector3(42f, 0f, 0f), new Vector2(0f, 2f), 0f, FixedDt);
        PackHeldBlock(out FluidBlock bHeld);
        Frame(scene, 9, basePos + new Vector3(44f, 0f, 0f), new Vector2(0f, 2f), 0f, FixedDt);
        PackBlock(out FluidBlock bOwed, 0, consumeReset: true);
        check.Expect(bHeld.Origin.X == bJump.Origin.X && bHeld.Origin.Y == bJump.Origin.Y
                  && bHeld.Shift.X == 0f && bHeld.Shift.Y == 0f
                  && bOwed.Shift.X == 16f && bOwed.Shift.Y == 0f && (bOwed.Counts.Z & FlagReset) == 0
                  && MathF.Abs(bOwed.Origin.X - bJump.Origin.X - 4f) < 1e-4f
                  && TakeObstacleCapture(out _, out _, out _, out _, out _),
            $"a held block keeps the clipmaps' origin and the next stepping block carries both frames' shift (got {bOwed.Shift.X})");

        // Decoupled 128 m obstacle bounds: area-wide lock for <= 112 m water keeps fountains covered at any player/camera distance.
        ReadOnlySpan<FluidWaterBox> fountainBoxes =
        [
            new FluidWaterBox { MinX = 20f, MaxX = 32f, MinY = 20f, MaxY = 32f, WaterZ = 1.5f },
        ];
        SetWaterBoxes(fountainBoxes);
        UpdateObstacleBounds(new Vector3(26f, 26f, 1.5f), new Vector3(26f, 20f, 8f));
        bool lockedCap = TakeObstacleCapture(out float lox, out float loy, out float lspan, out _, out _);
        PackBlock(out FluidBlock bLocked, 0, consumeReset: true);
        check.Expect(lockedCap && MathF.Abs(lspan - ObsWorldSpanM) < 1e-4f
                  && MathF.Abs(bLocked.ObsBounds.X - lox) < 1e-4f && MathF.Abs(bLocked.ObsBounds.Z - ObsWorldSpanM) < 1e-4f
                  && 26f >= lox && 26f <= lox + lspan,
            $"area water <= 112m locks 128m obstacle map around fountain center (ox={lox}, span={lspan})");
        // Walking 50m away and zooming camera elsewhere keeps the fountain locked inside ObsBounds without re-capturing.
        UpdateObstacleBounds(new Vector3(76f, 76f, 1.5f), new Vector3(85f, 85f, 12f));
        check.Expect(!TakeObstacleCapture(out _, out _, out _, out _, out _),
            "walking 50m away from an area-locked fountain keeps obstacle map locked with zero re-captures");

        // Giant sea (> 112m water extent) tracks camera-weighted anchor and only re-captures past 18m drift.
        ReadOnlySpan<FluidWaterBox> seaBoxes =
        [
            new FluidWaterBox { MinX = 0f, MaxX = 240f, MinY = 0f, MaxY = 240f, WaterZ = 0f },
        ];
        SetWaterBoxes(seaBoxes);
        UpdateObstacleBounds(new Vector3(100f, 100f, 0f), new Vector3(100f, 100f, 10f));
        check.Expect(TakeObstacleCapture(out float sox0, out _, out float sspan, out _, out _)
                  && MathF.Abs(sspan - ObsWorldSpanM) < 1e-4f,
            "giant sea (>112m) captures 128m camera-weighted obstacle map");
        UpdateObstacleBounds(new Vector3(106f, 100f, 0f), new Vector3(106f, 100f, 10f));
        check.Expect(!TakeObstacleCapture(out _, out _, out _, out _, out _),
            "6m drift inside 10m deadzone does not re-capture obstacle map");
        UpdateObstacleBounds(new Vector3(115f, 100f, 0f), new Vector3(115f, 100f, 10f));
        check.Expect(TakeObstacleCapture(out float sox1, out _, out _, out _, out _) && sox1 > sox0 + 10f,
            "15m drift past 10m deadzone re-centers 128m obstacle map");
    }

    private static void CheckMoversAndSceneReset(Checker check)
    {
        Water.Enabled.SetTransient(true);
        Water.Fluid.SetTransient(true);
        Water.FluidQuality.SetTransient("High");
        WorldImpulses.Enabled.SetTransient(true);
        WorldImpulses.Reset();
        Reset();

        var sceneA = new DbId(0xF201u);
        var sceneB = new DbId(0xF202u);

        // A walker seen for the first time has no velocity yet, so it is no mover until its wake end moves.
        WorldImpulses.WalkerWake(new Vector3(15f, 10f, 0f), new Vector3(15.2f, 10f, 0f));
        Frame(sceneA, 10, new Vector3(10f, 10f, 0f), Vector2.Zero, 0f, FixedDt);
        _ = TakeFftInitDirty();
        PackBlock(out _, 0, consumeReset: true);

        // Moving player + another walker whose wake end moved 0.2 m in 0.05 s (4 m/s) populate 2 movers.
        WorldImpulses.WalkerWake(new Vector3(15.2f, 10f, 0f), new Vector3(15.4f, 10f, 0f));
        Frame(sceneA, 11, new Vector3(10.5f, 10f, 0f), Vector2.UnitY, 0.5f, 0.05f);
        PackBlock(out FluidBlock bMove, 0, consumeReset: true);
        check.Expect(PendingSubsteps == 2 && bMove.Counts.X == 2 && bMove.MoverVel[0].X > 0.5f && bMove.Time.W == 0.5f
                  && MathF.Abs(bMove.MoverVel[1].X - 4f) < 0.05f && MathF.Abs(bMove.MoverPos[1].X - 15.4f) < 1e-3f,
            $"High caps at 2 substeps and packs player + walker movers (substeps={PendingSubsteps}, movers={bMove.Counts.X}, walkerVx={bMove.MoverVel[1].X:F2})");

        // The walker stops: its wake capsule lives on, and stirs the water no longer.
        Frame(sceneA, 12, new Vector3(11f, 10f, 0f), Vector2.UnitY, 0.5f, 0.05f);
        PackBlock(out FluidBlock bStop, 0, consumeReset: true);
        check.Expect(bStop.Counts.X == 1,
            $"a walker that stopped is no mover while its wake capsule fades (movers={bStop.Counts.X})");

        // Scene change resets sim state, marks FFT init + obstacle capture dirty, and forces a reset substep even with dt=0.
        Frame(sceneB, 13, new Vector3(11f, 10f, 0f), Vector2.Zero, 0f, 0f);
        PackBlock(out FluidBlock bScene, 0, consumeReset: true);
        check.Expect(PendingSubsteps == 1 && (bScene.Counts.Z & FlagReset) != 0
                  && bScene.Shift.X == 0f && bScene.Shift.Y == 0f && bScene.Time.Y == 0f
                  && TakeFftInitDirty()
                  && TakeObstacleCapture(out _, out _, out _, out _, out _),
            "scene change resets simulation time, sets FlagReset, marks FFT and obstacle capture dirty, and schedules 1 init substep");
    }

    private static void CheckSubdivision(Checker check)
    {
        // 10m x 10m horizontal water tile (2 input triangles, 8-float mirror vertex layout).
        float[] quadVerts =
        [
            0f,  0f, 1.25f,  0f, 0f, 1f,  0f, 0f,
            10f, 0f, 1.25f,  0f, 0f, 1f,  1f, 0f,
            10f, 10f, 1.25f, 0f, 0f, 1f,  1f, 1f,
            0f,  10f, 1.25f, 0f, 0f, 1f,  0f, 1f,
        ];
        ushort[] quadIdx = [0, 1, 2, 0, 2, 3];
        var outVerts = new CxFluidWaterVert[16384];

        const float maxEdge = 0.50f;
        uint exactCount = RustHost.FluidWaterSubdivCount(quadVerts, 8, 4, quadIdx, 1f, maxEdge);
        int written = RustHost.FluidWaterSubdivide(quadVerts, 8, 4, quadIdx, 1f, maxEdge, 7f, outVerts);
        check.Expect(exactCount == (uint)written,
            $"exact dry-run subdiv count matches emitted vertices ({exactCount} == {written})");
        uint steppedMm = RustHost.FluidWaterSubdivNextEdgeMm(380u, 1_500_000u, 1_048_576u);
        check.Expect(steppedMm > 380u && RustHost.FluidWaterSubdivNextEdgeMm(500u, 400_000u, 1_048_576u) == 500u,
            $"uniform edge stepper strictly coarsens when over budget (380mm -> {steppedMm}mm) and holds when within budget");
        bool edgesOk = written > 6 && written % 3 == 0;
        float worstEdge = 0f;
        for (int v = 0; v < written && edgesOk; v += 3)
        {
            CxFluidWaterVert a = outVerts[v];
            CxFluidWaterVert b = outVerts[v + 1];
            CxFluidWaterVert c = outVerts[v + 2];
            float e0 = EdgeLen(a, b);
            float e1 = EdgeLen(b, c);
            float e2 = EdgeLen(c, a);
            float m = MathF.Max(e0, MathF.Max(e1, e2));
            if (m > worstEdge) worstEdge = m;
            if (m > maxEdge + 1e-4f || MathF.Abs(a.Pz - 1.25f) > 1e-5f || a.DrawSlot != 7f)
                edgesOk = false;
        }
        check.Expect(edgesOk,
            $"10m x 10m horizontal quad subdivides below {maxEdge:F2}m max edge (verts={written}, worstEdge={worstEdge:F3}m)");

        // Vertical waterfall triangle passes through untouched (1 tri = 3 verts).
        float[] waterfallVerts =
        [
            0f,  0f, 0f,   0f, -1f, 0f,  0f, 0f,
            10f, 0f, 0f,   0f, -1f, 0f,  1f, 0f,
            0f,  0f, 10f,  0f, -1f, 0f,  0f, 1f,
        ];
        ushort[] wfIdx = [0, 1, 2];
        int wfWritten = RustHost.FluidWaterSubdivide(waterfallVerts, 8, 3, wfIdx, 1f, maxEdge, 4f, outVerts);
        check.Expect(wfWritten == 3 && outVerts[0].DrawSlot == 4f,
            $"vertical waterfall triangle stays unsubdivided (verts={wfWritten})");

        // Tight non-multiple-of-3 output buffer truncates cleanly to a multiple of 3.
        var tinyOut = new CxFluidWaterVert[11];
        int tinyWritten = RustHost.FluidWaterSubdivide(quadVerts, 8, 4, quadIdx, 1f, maxEdge, 1f, tinyOut);
        check.Expect(tinyWritten == 9, $"tiny subdivision buffer truncates to whole triangles (verts={tinyWritten})");
    }

    private static void CheckSubmersionWetnessAndDrips(Checker check)
    {
        // Verify ext2.y packing preserves CxOrm/CxFootprints low 4 bits and round-trips through IEEE-754 float.
        bool packOk = true;
        for (uint low = 0; low < 16u; low++)
        {
            if (RustHost.FluidWaterPackWetExt2Y(low, 0u, 3.25f) != low) packOk = false;
            uint packed = RustHost.FluidWaterPackWetExt2Y(low, 60_000u, 2.15f);
            uint back = (uint)(float)packed;
            float decZ = (((int)((back >> 10) & 16383u) - 8192) * 0.05f);
            if (packed >= (1u << 24) || back != packed || (back & 0xFu) != low
                || ((back >> 4) & 63u) != 63u || MathF.Abs(decZ - 2.15f) > 0.051f)
                packOk = false;
        }
        check.Expect(packOk, "FluidWaterPackWetExt2Y preserves bits 0..3 and round-trips 6-bit wetness + 14-bit wetTopZ in float32");

        Water.Enabled.SetTransient(true);
        Water.Fluid.SetTransient(true);
        Water.Splashes.SetTransient(true);
        Water.FluidQuality.SetTransient("Medium");
        Reset();

        DbId sc = SceneDb.Scenes.Alloc();
        DbId wader = SceneDb.Objects.Alloc();
        DbId bridgeWalker = SceneDb.Objects.Alloc();
        if (sc.IsNull || wader.IsNull || bridgeWalker.IsNull)
        {
            if (!bridgeWalker.IsNull) SceneDb.Objects.Free(bridgeWalker);
            if (!wader.IsNull) SceneDb.Objects.Free(wader);
            if (!sc.IsNull) SceneDb.Scenes.Free(sc);
            check.Expect(false, "allocated temporary SceneDb scene/objects for wetness self-check");
            return;
        }

        int sci = sc.Index, wi = wader.Index, bi = bridgeWalker.Index;
        DbList? prevList = SceneDb.SceneObjects[sci];
        try
        {
            SceneDb.SceneIsWorld[sci] = true;
            var list = new DbList();
            list.Add(wader);
            list.Add(bridgeWalker);
            SceneDb.SceneObjects[sci] = list;

            SceneDb.ObjKindOf[wi] = ObjKind.Model;
            SceneDb.ObjScene[wi] = sc;
            SceneDb.ObjVisible[wi] = true;
            SceneDb.ObjFlags[wi] = ObjFlag.Creature;
            SceneDb.ObjAttachTo[wi] = default;
            SceneDb.ObjRunRoot[wi] = wader;
            SceneDb.HitObjClass[wi] = 4;
            SceneDb.ObjSphere[wi] = new Vector4(5f, 5f, 2.5f, 1.1f);
            SceneDb.ObjWorld[wi] = Matrix4x4.CreateTranslation(5f, 5f, 1.70f); // ankle-deep in water at Z=2.0

            SceneDb.ObjKindOf[bi] = ObjKind.Model;
            SceneDb.ObjScene[bi] = sc;
            SceneDb.ObjVisible[bi] = true;
            SceneDb.ObjFlags[bi] = ObjFlag.Creature;
            SceneDb.ObjAttachTo[bi] = default;
            SceneDb.ObjRunRoot[bi] = bridgeWalker;
            SceneDb.HitObjClass[bi] = 4;
            SceneDb.ObjSphere[bi] = new Vector4(5f, 5f, 3.3f, 1.1f);
            SceneDb.ObjWorld[bi] = Matrix4x4.CreateTranslation(5f, 5f, 2.50f); // dry bridge 0.5 m above water

            ReadOnlySpan<FluidWaterBox> boxes = [new FluidWaterBox { MinX = 0f, MaxX = 10f, MinY = 0f, MaxY = 10f, WaterZ = 2.0f }];
            SetWaterBoxes(boxes);

            // Frame 1 (0.5 s): ankle-deep creature rapidly soaks; bridge walker stays completely dry.
            Frame(sc, 100, new Vector3(5f, 5f, 1.70f), Vector2.Zero, 0f, 0.5f);
            bool hasWader = TryGetWetState(wi, out float wet1, out float top1, out float drip1, out bool inW1);
            float packedBridge = PackExt2Y(5f, bi);
            float packedWader = PackExt2Y(5f, wi);
            uint packedBits = (uint)(int)packedWader;
            check.Expect(!IsObjectWet(bi) && packedBridge == 5f,
                $"creature on dry bridge above water stays dry (packedBridge={packedBridge})");
            check.Expect(hasWader && inW1 && MathF.Abs(wet1 - 1f) < 1e-4f && drip1 == 0f
                      && MathF.Abs(top1 - 2.15f) < 0.02f
                      && (packedBits & 0xFu) == 5u && ((packedBits >> 4) & 63u) == 63u,
                $"ankle-deep wading soaks in 0.5s with waterline at waterZ+0.15m (wet={wet1:F2}, topZ={top1:F2}, inW={inW1}, drip={drip1:F2})");

            // Frame 2: wade waist-deep (1.0 m below waterZ) -> relative wet line rises to 1.15 m.
            SceneDb.ObjWorld[wi] = Matrix4x4.CreateTranslation(5f, 5f, 1.00f);
            Frame(sc, 101, new Vector3(5f, 5f, 1.00f), Vector2.Zero, 0f, 0.1f);
            TryGetWetState(wi, out _, out float topDeep, out _, out bool inWDeep);
            check.Expect(inWDeep && MathF.Abs(topDeep - 2.15f) < 0.02f,
                $"waist-deep wading raises relative wet height to 1.15m (topZ={topDeep:F2})");

            // Frame 3: climb onto dry bank at Z=3.0 -> stops being inWater, starts dripping, packs negative-radius mover.
            // With no mesh to drip from it drips round its middle, and from no higher than its box, whose top is at 4.0.
            SceneDb.ObjWorld[wi] = Matrix4x4.CreateTranslation(15f, 5f, 3.00f);
            SceneDb.HitObjBMin[wi] = new Vector3(14.7f, 4.7f, 3.0f);
            SceneDb.HitObjBMax[wi] = new Vector3(15.3f, 5.3f, 4.0f);
            Frame(sc, 102, new Vector3(15f, 5f, 3.00f), Vector2.Zero, 0f, 0.05f);
            TryGetWetState(wi, out float wetExit, out float topExit, out float dripExit, out bool inWExit);
            PackBlock(out FluidBlock fbDrip, 0, consumeReset: true);
            bool foundDripMover = false;
            for (int m = 0; m < fbDrip.Counts.X && m < MaxMovers; m++)
            {
                if (fbDrip.MoverPos[m].W < -0.01f && fbDrip.MoverVel[m].Y > 0.9f && fbDrip.MoverVel[m].Z > 0.9f)
                {
                    foundDripMover = MathF.Abs(fbDrip.MoverPos[m].X - 15f) < 1e-3f
                                  && MathF.Abs(fbDrip.MoverVel[m].X - 4.0f) < 1e-3f
                                  && MathF.Abs(fbDrip.MoverVel[m].W - 3.14f) < 1e-3f;
                    break;
                }
            }
            check.Expect(!inWExit && HasActiveDrips && wetExit > 0.98f && dripExit > 0.95f
                      && MathF.Abs(topExit - 4.15f) < 0.02f && foundDripMover,
                $"emerging onto dry land activates dripping mover with world wetTopZ=baseZ+1.15m (wet={wetExit:F3}, topZ={topExit:F2}, drip={dripExit:F3}, mover={foundDripMover})");

            // With a mesh, one vertex 0.3 m to its side and 0.9 m up: a drop leaves that vertex, not the air round the middle.
            Vector4 dripAt = default, dripSpan = default;
            if (SceneDb.Parts.AllocRange(1, out int hand))
            {
                SceneDb.PartObj[hand] = wader;
                SceneDb.PartKindOf[hand] = PartKind.Mesh;
                SceneDb.PartMeshDef[hand] = new MeshDef { Positions = new[] { new Vector3(0.3f, 0f, 0f) }, BMax = new Vector3(0.3f, 0f, 0f) };
                SceneDb.PartEnabled[hand] = true;
                SceneDb.PartMerged[hand] = false;
                SceneDb.PartLodTree[hand] = 0;
                SceneDb.PartWorld[hand] = Matrix4x4.CreateTranslation(15f, 5f, 3.9f);
                (SceneDb.ObjPartFirst[wi], SceneDb.ObjPartCount[wi]) = (hand, 1);
                Frame(sc, 103, new Vector3(15f, 5f, 3.00f), Vector2.Zero, 0f, 0.01f);
                PackBlock(out FluidBlock fbBody, 0, consumeReset: true);
                for (int m = 0; m < fbBody.Counts.X && m < MaxMovers; m++)
                    if (fbBody.MoverPos[m].W < -0.01f) (dripAt, dripSpan) = (fbBody.MoverPos[m], fbBody.MoverVel[m]);
                (SceneDb.ObjPartFirst[wi], SceneDb.ObjPartCount[wi]) = (0, 0);
                SceneDb.PartMeshDef[hand] = null;
                SceneDb.PartKindOf[hand] = PartKind.Dummy;
                SceneDb.PartObj[hand] = default;
                SceneDb.Parts.FreeRange(hand);
            }
            check.Expect(MathF.Abs(dripAt.X - 15.3f) < 1e-3f && MathF.Abs(dripAt.Y - 5f) < 1e-3f && dripAt.W > -0.05f
                      && MathF.Abs(dripSpan.X - 3.9f) < 1e-3f && MathF.Abs(dripSpan.W - 3.9f) < 1e-3f,
                $"a wet body drips from its mesh (at {dripAt}, span {dripSpan})");

            // Dry for 30 s: wetness ~0.50, drip rate ~0.25 (quadratic taper).
            for (int s = 0; s < 30; s++)
                Frame(sc, 104 + s, new Vector3(15f, 5f, 3.00f), Vector2.Zero, 0f, 1.0f);
            TryGetWetState(wi, out float wetMid, out _, out float dripMid, out _);
            check.Expect(MathF.Abs(wetMid - 0.50f) < 0.03f && MathF.Abs(dripMid - 0.25f) < 0.04f && HasActiveDrips,
                $"after 30s drying wetness is ~0.50 and drip rate tapers quadratically to ~0.25 (wet={wetMid:F3}, drip={dripMid:F3})");

            // Dry for another 30 s: completely dry and evicted cleanly.
            for (int s = 0; s < 30; s++)
                Frame(sc, 134 + s, new Vector3(15f, 5f, 3.00f), Vector2.Zero, 0f, 1.0f);
            check.Expect(!HasAnyWet && !HasActiveDrips && !IsObjectWet(wi) && PackExt2Y(5f, wi) == 5f,
                $"after 60s total drying object returns cleanly to dry (wetCount={WetObjectCount}, drips={HasActiveDrips})");
        }
        finally
        {
            Reset();
            SceneDb.SceneObjects[sci] = prevList;
            SceneDb.SceneIsWorld[sci] = false;
            SceneDb.ObjVisible[wi] = false;
            SceneDb.ObjVisible[bi] = false;
            (SceneDb.HitObjBMin[wi], SceneDb.HitObjBMax[wi]) = (new Vector3(1f), new Vector3(-1f));
            SceneDb.ObjFlags[wi] = ObjFlag.None;
            SceneDb.ObjFlags[bi] = ObjFlag.None;
            SceneDb.ObjKindOf[wi] = ObjKind.Free;
            SceneDb.ObjKindOf[bi] = ObjKind.Free;
            SceneDb.ObjScene[wi] = default;
            SceneDb.ObjScene[bi] = default;
            SceneDb.ObjRunRoot[wi] = default;
            SceneDb.ObjRunRoot[bi] = default;
            SceneDb.HitObjClass[wi] = 0;
            SceneDb.HitObjClass[bi] = 0;
            SceneDb.Objects.Free(bridgeWalker);
            SceneDb.Objects.Free(wader);
            SceneDb.Scenes.Free(sc);
        }
    }

    private static void CheckUnderwaterCameraAndSplitLens(Checker check)
    {
        // Direct Rust FFI contracts: submersion fraction, 4.5 s wet-lens timer, and activation gate.
        uint subHigh = RustHost.FluidWaterCameraSubmergeFracMilli(5_000, 2_000, 200, 650);
        uint subHalf = RustHost.FluidWaterCameraSubmergeFracMilli(2_000, 2_000, 200, 650);
        uint subDeep = RustHost.FluidWaterCameraSubmergeFracMilli(0, 2_000, 200, 650);
        check.Expect(subHigh == 0u && subHalf == 500u && subDeep == 1_000u,
            $"camera_submerge_frac_milli maps high/waterline/deep to 0/500/1000 (got {subHigh}/{subHalf}/{subDeep})");

        uint soaked = RustHost.FluidWaterStepCameraLensWet(0u, 500u, 300u);
        uint soakedCap = RustHost.FluidWaterStepCameraLensWet(soaked, 1_000u, 1_000u);
        uint dryMid = RustHost.FluidWaterStepCameraLensWet(soaked, 0u, 2_000u);
        uint dryEnd = RustHost.FluidWaterStepCameraLensWet(dryMid, 0u, 2_500u);
        check.Expect(soaked == 4_500u && soakedCap == 4_500u && dryMid == 2_500u && dryEnd == 0u,
            $"step_camera_lens_wet saturates at 4500ms and decays linearly to 0 (got {soaked}/{soakedCap}/{dryMid}/{dryEnd})");

        bool dryLandOff = !RustHost.FluidWaterCameraUnderwaterActive(false, 0, 2_000, 200, 650, 0u);
        bool dryLandWetOn = RustHost.FluidWaterCameraUnderwaterActive(false, 9_000, 2_000, 200, 650, 100u);
        bool highOverOff = !RustHost.FluidWaterCameraUnderwaterActive(true, 5_000, 2_000, 200, 650, 0u);
        bool nearCrestOn = RustHost.FluidWaterCameraUnderwaterActive(true, 3_000, 2_000, 200, 650, 0u);
        check.Expect(dryLandOff && dryLandWetOn && highOverOff && nearCrestOn,
            "camera_underwater_active respects dry-land, wet-lens runoff, and wave-crest margin");

        bool wasEnabled = Water.Enabled.V;
        bool wasFluid = Water.Fluid.V;
        bool wasWetLens = Water.WetLens.V;
        try
        {
            check.Expect(Water.WetLens.Default, "water.wet_lens defaults on");
            Water.Enabled.SetTransient(true);
            Water.Fluid.SetTransient(true);
            Water.WetLens.SetTransient(true);
            Reset();

            const float waterZ = 2.0f;
            const float near = 0.25f;
            const float fovY = 1.0f;
            ReadOnlySpan<FluidWaterBox> boxes =
            [
                new FluidWaterBox { MinX = 0f, MaxX = 10f, MinY = 0f, MaxY = 10f, WaterZ = waterZ },
            ];
            SetWaterBoxes(boxes);

            // Over dry land: inactive and not near water.
            UpdateCamera(new Vector3(25f, 5f, 1.0f), near, fovY, 0.05f);
            check.Expect(!CameraOverWater && !CameraUnderwaterActive && !CameraNearWater
                      && CameraSubmergeFrac == 0f && CameraLensWet == 0f,
                $"dry-land camera stays inactive (over={CameraOverWater}, active={CameraUnderwaterActive}, near={CameraNearWater})");

            // 5 m above water: over water, not underwater or near water.
            UpdateCamera(new Vector3(5f, 5f, waterZ + 5.0f), near, fovY, 0.05f);
            check.Expect(CameraOverWater && !CameraUnderwaterActive && !CameraNearWater
                      && MathF.Abs(CameraWaterZ - waterZ) < 1e-4f
                      && CameraSubmergeFrac == 0f && CameraLensWet == 0f,
                $"camera 5m above water reports overWater without activating underwater pass (over={CameraOverWater}, active={CameraUnderwaterActive})");

            // 25 cm above water: still over water, but dry air stays completely unmuffled (0).
            UpdateCamera(new Vector3(5f, 5f, waterZ + 0.25f), near, fovY, 0.05f);
            check.Expect(CameraOverWater && CameraAudioMuffle == 0f,
                $"camera 25cm above water keeps audio muffle at 0 (muffle={CameraAudioMuffle:F3})");

            // Exact water surface: split-lens active with ~0.5 submersion, ~0.5 audio muffle, and soaking lens.
            UpdateCamera(new Vector3(5f, 5f, waterZ), near, fovY, 0.1f);
            check.Expect(CameraOverWater && CameraUnderwaterActive && CameraNearWater
                      && MathF.Abs(CameraSubmergeFrac - 0.5f) < 1e-3f
                      && MathF.Abs(CameraAudioMuffle - 0.5f) < 1e-3f && CameraLensWet > 0f,
                $"camera at exact water surface activates split-lens (sub={CameraSubmergeFrac:F3}, muffle={CameraAudioMuffle:F3}, wet={CameraLensWet:F3})");

            // Shallow submersion (16 cm below surface): already hits full audio muffle=1 even in shallow streams.
            UpdateCamera(new Vector3(5f, 5f, waterZ - 0.16f), near, fovY, 0.1f);
            check.Expect(CameraUnderwaterActive && MathF.Abs(CameraAudioMuffle - 1f) < 1e-4f,
                $"shallow 16cm underwater camera reaches full audio muffle=1 (muffle={CameraAudioMuffle:F3})");

            // Submerged 1.5 m below surface: fully submerged, full audio muffle, and fully soaked lens.
            UpdateCamera(new Vector3(5f, 5f, waterZ - 1.5f), near, fovY, 0.5f);
            check.Expect(CameraUnderwaterActive && CameraNearWater
                      && MathF.Abs(CameraSubmergeFrac - 1f) < 1e-4f
                      && MathF.Abs(CameraAudioMuffle - 1f) < 1e-4f
                      && MathF.Abs(CameraLensWet - 1f) < 1e-4f,
                $"submerged camera saturates submerge=1, muffle=1, lensWet=1 (sub={CameraSubmergeFrac:F3}, muffle={CameraAudioMuffle:F3}, wet={CameraLensWet:F3})");

            // Emerge 4 m above water: wet-lens runoff keeps pass active for 2 s, then dries cleanly to 0 by 5 s.
            Vector3 emerged = new(5f, 5f, waterZ + 4.0f);
            UpdateCamera(emerged, near, fovY, 1.0f);
            UpdateCamera(emerged, near, fovY, 1.0f);
            check.Expect(CameraUnderwaterActive && !CameraNearWater && CameraSubmergeFrac == 0f
                      && CameraAudioMuffle == 0f && CameraLensWet > 0f,
                $"emerging camera drops audio muffle to 0 immediately while lens runoff stays active (active={CameraUnderwaterActive}, muffle={CameraAudioMuffle:F3}, wet={CameraLensWet:F3})");

            UpdateCamera(emerged, near, fovY, 1.0f);
            UpdateCamera(emerged, near, fovY, 1.0f);
            UpdateCamera(emerged, near, fovY, 1.0f);
            check.Expect(!CameraUnderwaterActive && CameraLensWet == 0f,
                $"camera lens dries cleanly to 0 and deactivates after 5s dry time (active={CameraUnderwaterActive}, wet={CameraLensWet:F3})");

            // With water.wet_lens off, underwater & split-lens still activate, but lens wetness stays 0 and
            // surfacing immediately turns off the underwater pass with zero droplet runoff.
            Water.WetLens.SetTransient(false);
            UpdateCamera(new Vector3(5f, 5f, waterZ - 1.5f), near, fovY, 0.5f);
            check.Expect(CameraUnderwaterActive && CameraNearWater && CameraLensWet == 0f,
                $"water.wet_lens=0 keeps underwater optics active while suppressing lens wetness (active={CameraUnderwaterActive}, wet={CameraLensWet:F3})");
            UpdateCamera(emerged, near, fovY, 0.05f);
            check.Expect(!CameraUnderwaterActive && CameraLensWet == 0f,
                $"water.wet_lens=0 deactivates immediately upon surfacing (active={CameraUnderwaterActive}, wet={CameraLensWet:F3})");
        }
        finally
        {
            Water.Enabled.SetTransient(wasEnabled);
            Water.Fluid.SetTransient(wasFluid);
            Water.WetLens.SetTransient(wasWetLens);
            Reset();
        }
    }

    /// <summary><c>cx_fluid_enable 1</c> simulates that one material with <c>water.fluid</c> off, and changes nothing about
    /// how it looks; the simulation runs only while such water is in the world, plus the hold.</summary>
    private static void CheckMaterialChoice(Checker check)
    {
        int keepHold = _s.AskHold;
        MtrDef asks = MtrDef.Parse("texture0 ttd01_water01\nparameter int cx_fluid_enable 1\n"u8, "ttd01_water01");
        MtrDef shapes = MtrDef.Parse("parameter int cx_fluid_mode 1\n"u8, "calm_pond");
        MtrDef refused = MtrDef.Parse("parameter int cx_fluid_enable 0\n"u8, "refused");
        MtrDef optOut = MtrDef.Parse("parameter int cx_fluid_enable 1\nparameter int cx_fluid_mode -1\n"u8, "opt_out");
        try
        {
            Water.FluidMaterials.SetTransient(true);
            check.Expect(Simulates(asks) && !Simulates(shapes) && !Simulates(refused) && !Simulates(optOut) && !Simulates(null),
                "with water.fluid off only a cx_fluid_enable 1 material is simulated, and cx_fluid_mode -1 still opts out");
            ResolveFlow(asks, out Vector4 flow, out Vector4 tune, out _);
            ResolveFlow(null, out Vector4 flow0, out Vector4 tune0, out _);
            check.Expect(flow == flow0 && tune == tune0 && ResolveMatter(asks) == WaterMatter,
                $"cx_fluid_enable alone leaves the water as it looks with no .mtr (flow={flow}, tune={tune})");

            _s.AskHold = 0;
            NoteAsked(false);
            check.Expect(!Active, "no asking water in the world leaves the simulation off");
            NoteAsked(true);
            check.Expect(Active, "one asking water surface runs the simulation");
            for (int i = 1; i < AskHoldFrames; i++) NoteAsked(false);
            check.Expect(Active, "the simulation outlives a rebuild of the draw order");
            NoteAsked(false);
            check.Expect(!Active, "...and ends once the hold is spent");

            NoteAsked(true);
            Water.FluidMaterials.SetTransient(false);
            check.Expect(!Active && !Simulates(asks), "water.fluid_materials off keeps stock water whatever the module asks");
            Water.Fluid.SetTransient(true);
            check.Expect(Active && Simulates(null) && Simulates(asks), "water.fluid on simulates every water");
            Water.Fluid.SetTransient(false);
        }
        finally
        {
            _s.AskHold = keepHold;
        }
    }

    private static void CheckMtrRiverFlow(Checker check)
    {
        // Null/non-fluid MTR defaults to stationary auto mode (zero flow, mode=0, hasFlowMap=0).
        ResolveFlow(null, out Vector4 f0, out Vector4 t0, out string fm0);
        check.Expect(f0 == Vector4.Zero && t0 == new Vector4(1f, 1f, 0f, 0f) && fm0.Length == 0,
            $"null MTR resolves to neutral stationary auto flow (flow={f0}, tune={t0})");

        // 2-float velocity vector in channel space stays in auto mode (0, openness-gated on GPU) with default turbulence 0.65.
        ReadOnlySpan<byte> riverMtr =
            "bitmap ttd01_water01\nparameter float cx_fluid_flow 0.0 -1.4\nparameter float cx_fluid_foam 1.25\n"u8;
        MtrDef mRiver = MtrDef.Parse(riverMtr, "ttd01_water01");
        ResolveFlow(mRiver, out Vector4 fR, out Vector4 tR, out string fmR);
        check.Expect(mRiver.HasFluidParams
                  && MathF.Abs(fR.X) < 1e-4f && MathF.Abs(fR.Y - (-1f)) < 1e-4f
                  && MathF.Abs(fR.Z - 1.4f) < 1e-4f && fR.W == 0f
                  && MathF.Abs(tR.X - 0.65f) < 1e-4f && MathF.Abs(tR.Y - 1.25f) < 1e-4f
                  && tR.Z == 0f && tR.W == 0f && fmR.Length == 0,
            $"2-float channel MTR normalizes dir, keeps auto openness-gated mode (0), and applies foam (flow={fR}, tune={tR})");

        // 3-float world-space explicit river (mode=2) + optional texture12 flowmap + explicit turbulence.
        ReadOnlySpan<byte> flowMapMtr =
            "texture12 my_river_flow\nparameter float cx_fluid_flow 3.0 4.0 2.5\nparameter int cx_fluid_flow_space 2\nparameter int cx_fluid_mode 2\nparameter float cx_fluid_turbulence 1.3\n"u8;
        MtrDef mWorld = MtrDef.Parse(flowMapMtr, "world_river");
        ResolveFlow(mWorld, out Vector4 fW, out Vector4 tW, out string fmW);
        check.Expect(mWorld.HasFluidParams && fmW == "my_river_flow"
                  && MathF.Abs(fW.X - 0.6f) < 1e-4f && MathF.Abs(fW.Y - 0.8f) < 1e-4f
                  && MathF.Abs(fW.Z - 2.5f) < 1e-4f && fW.W == 2f
                  && MathF.Abs(tW.X - 1.3f) < 1e-4f && tW.Z == 2f && tW.W == 1f,
            $"3-float world-space river MTR + texture12 packs normalized flow, forced river mode (2), and flowmap flag (flow={fW}, tune={tW}, map={fmW})");

        // Explicit calm pond override (mode=1), ocean override (mode=3), UV space (3), and solver iteration bounds.
        MtrDef mCalm = MtrDef.Parse("parameter int cx_fluid_mode 1\n"u8, "calm_pond");
        ResolveFlow(mCalm, out _, out Vector4 tCalm, out _);
        MtrDef mOcean = MtrDef.Parse("parameter int cx_fluid_mode 3\n"u8, "open_ocean");
        ResolveFlow(mOcean, out _, out Vector4 tOcean, out _);
        MtrDef mUv = MtrDef.Parse("parameter float cx_fluid_flow 0.0 -1.0 1.2\nparameter int cx_fluid_flow_space 3\n"u8, "uv_ribbon");
        ResolveFlow(mUv, out Vector4 fUv, out _, out _);
        int flowIters = RustHost.FluidWaterFlowSolverIters(FlowFieldSize);
        check.Expect(tCalm.Z == 1f && tOcean.Z == 3f && fUv.W == 3f && flowIters == 96 && (flowIters & 1) == 0,
            $"explicit calm (1), ocean (3), UV space (3), and even solver iters (96) hold (calm={tCalm.Z}, ocean={tOcean.Z}, uvSpace={fUv.W}, iters={flowIters})");

        // Per-material viscosity / thickness / clarity: absent = plain water, authored values clamp in Rust.
        Vector4 matWater = ResolveMatter(mRiver);
        MtrDef mBlood = MtrDef.Parse(
            "parameter int cx_fluid_mode 1\nparameter float cx_fluid_viscosity 0.85\nparameter float cx_fluid_thickness 4.0\nparameter float cx_fluid_clarity 0.0\n"u8,
            "blood_pool");
        Vector4 matBlood = ResolveMatter(mBlood);
        MtrDef mMurk = MtrDef.Parse("parameter float cx_fluid_clarity 0.4\n"u8, "murky_pond");
        Vector4 matMurk = ResolveMatter(mMurk);
        MtrDef mLava = MtrDef.Parse("parameter float cx_fluid_texture 3.0\n"u8, "lava_flow");
        Vector4 matLava = ResolveMatter(mLava);
        MtrDef mTint = MtrDef.Parse("parameter float cx_fluid_thickness 1.0\nparameter float cx_fluid_texture 0\n"u8, "tint_pool");
        Vector4 matTint = ResolveMatter(mTint);
        check.Expect(ResolveMatter(null) == WaterMatter && matWater == WaterMatter
                  && mBlood.HasFluidParams && MathF.Abs(matBlood.X - 0.85f) < 1e-5f && matBlood.Y == 1f
                  && MathF.Abs(matBlood.Z - 0.05f) < 1e-5f && matBlood.W == -1f
                  && mMurk.HasFluidParams && matMurk.X == 0f && matMurk.Y == 0f && MathF.Abs(matMurk.Z - 0.4f) < 1e-5f,
            $"cx_fluid_viscosity/thickness/clarity default to water and clamp per material (water={matWater}, blood={matBlood}, murk={matMurk})");
        check.Expect(WaterMatter.W == -1f && mLava.HasFluidParams && matLava.Y == 0f && matLava.W == 1f
                  && matTint.Y == 1f && matTint.W == 0f,
            $"cx_fluid_texture follows the thickness unless authored, then clamps to 0..1 (water={WaterMatter.W}, lava={matLava.W}, tint={matTint.W})");
        string matFs = ShaderSource.Get("cx_flwater_fs.glsl"), matVs = ShaderSource.Get("cx_flwater_vs.glsl");
        check.Expect(matFs.Contains("uniform vec4 uFlMatter;") && matVs.Contains("uniform vec4 uFlMatter;"),
            "both fluid water stages declare the per-material uFlMatter uniform");
        check.Expect(matFs.Contains("uFlMatter.w < 0.0 ? matThick") && matFs.Contains("textureGrad(uTex"),
            "the fluid water fragment stage draws the material's own diffuse texture by the uFlMatter.w weight");
        check.Expect(matFs.Contains("vec3 bodyLit = waterBase.rgb * subsurfaceLight * troughContrast;")
                  && matFs.Contains("vec3 liquidSigma = vec3(CX_FL_STOCK_SIGMA * stockAlpha / (1.0 - stockAlpha));"),
            "no water is graded: every surface keeps its diffuse's average colour and stock's even absorption");

        // Focus river selection packs nearest flowing box velocity into FluidBlock.River.
        Water.Enabled.SetTransient(true);
        Water.Fluid.SetTransient(true);
        ReadOnlySpan<FluidWaterBox> riverBoxes =
        [
            new FluidWaterBox
            {
                MinX = 10f, MaxX = 20f, MinY = 10f, MaxY = 20f, WaterZ = 0.5f,
                FlowVx = 0f, FlowVy = -1.6f, FlowTurb = 0.8f, FlowFoam = 1.2f,
            },
        ];
        SetWaterBoxes(riverBoxes);
        UpdateRiverFocus(new Vector3(15f, 15f, 0.5f));
        PackBlock(out FluidBlock bRiv, 0, consumeReset: false);
        check.Expect(MathF.Abs(bRiv.River.X) < 1e-4f && MathF.Abs(bRiv.River.Y - (-1.6f)) < 1e-4f
                  && MathF.Abs(bRiv.River.Z - 0.8f) < 1e-4f && MathF.Abs(bRiv.River.W - 1.2f) < 1e-4f,
            $"UpdateRiverFocus packs focus river velocity into uFlRiver (got {bRiv.River})");

        // Focus viscous body: the nearest viscous box picks the body, whose viscous boxes union into uFlViscBox.
        ReadOnlySpan<FluidWaterBox> goreBoxes =
        [
            new FluidWaterBox { MinX = 10f, MaxX = 14f, MinY = 10f, MaxY = 14f, WaterZ = 0.1f, Viscosity = 0.8f, BodyId = 1 },
            new FluidWaterBox { MinX = 14f, MaxX = 19f, MinY = 11f, MaxY = 16f, WaterZ = 0.1f, Viscosity = 0.8f, BodyId = 1 },
            new FluidWaterBox { MinX = 30f, MaxX = 40f, MinY = 10f, MaxY = 20f, WaterZ = 0.1f, BodyId = 2 },
        ];
        SetWaterBoxes(goreBoxes);
        UpdateRiverFocus(new Vector3(12f, 12f, 0.1f));
        PackBlock(out FluidBlock bGore, 0, consumeReset: false);
        check.Expect(bGore.ViscBox == new Vector4(10f, 10f, 19f, 16f) && MathF.Abs(bGore.Visc.X - 0.8f) < 1e-5f,
            $"UpdateRiverFocus packs the focus viscous body into uFlViscBox / uFlVisc (got {bGore.ViscBox}, {bGore.Visc})");
        UpdateRiverFocus(new Vector3(200f, 200f, 0.1f));
        PackBlock(out FluidBlock bFarGore, 0, consumeReset: false);
        check.Expect(bFarGore.ViscBox == Vector4.Zero && bFarGore.Visc == Vector4.Zero,
            $"no viscous body in reach leaves uFlVisc at water (got {bFarGore.Visc})");
        SetWaterBoxes(riverBoxes);

        UpdateRiverFocus(new Vector3(80f, 80f, 0.5f));
        PackBlock(out FluidBlock bDry, 0, consumeReset: false);
        check.Expect(bDry.River == Vector4.Zero,
            $"UpdateRiverFocus clears uFlRiver when focus is far from flowing boxes (got {bDry.River})");
    }

    private static void CheckGroundWetness(Checker check)
    {
        string wetCs = ShaderSource.Get(ShdWetCs + ".glsl");
        string partCs = ShaderSource.Get(ShdPartCs + ".glsl");
        string litHead = ShaderSource.Get("cx_ownlit_head.glsl");
        string litSplice = ShaderSource.Get("cx_wx_litsplice.glsl");
        check.Expect(wetCs.Contains("CX_FLUID_GROUND_DRY_S = 60.0")
                  && wetCs.Contains("layout(rg16f, binding = 0) uniform writeonly image2D uFlGroundWetOut;"),
            "cx_flwet_cs declares RG16F ground-wetness output and 60 s drying constant");
        check.Expect(partCs.Contains("layout(rg16f, binding = 0) uniform image2D uFlGroundWetOut;")
                  && partCs.Contains("CxPartStampWet("),
            "cx_flpart_cs stamps landing splashes, puddles, foam wash, and body drips into uFlGroundWetOut");
        check.Expect(litHead.Contains($"layout(binding = {TextureSlots.FluidGroundWet}) uniform sampler2D uFlGroundWet;")
                  && litHead.Contains("uFlOrigin"),
            $"cx_ownlit_head declares uFlGroundWet on unit {TextureSlots.FluidGroundWet} and includes CxFluid");
        check.Expect(litSplice.Contains("texture(uFlGroundWet,")
                  && litSplice.Contains("d.emi.w >= -0.5 && (slots & CX_SLOT_NOWET) == 0"),
            "cx_wx_litsplice shades wave-washed ground wetness on non-creature surfaces while honouring CX_SLOT_NOWET");
    }

    private static void CheckWaterlineGeometryAndAntiGlueing(Checker check)
    {
        // 1. Verify Rust 3D waterline slicer rejects overhead ship bowsprits/yardarms/bridges
        //    while capturing strictly vertical hull walls and bridge piers accurately.
        const int grid = 64;
        var mask = new byte[grid * grid];
        ReadOnlySpan<CxFluidWaterSliceBand> band =
        [
            new CxFluidWaterSliceBand { MinX = 0f, MaxX = 16f, MinY = 0f, MaxY = 16f, WaterZ = 0f },
        ];
        Matrix4x4 ident = Matrix4x4.Identity;

        // Overhanging bowsprit (Z = +2.2..+4.5 m) and bridge deck (Z = +2.6..+3.1 m): must stamp 0 texels.
        float[] overheadVerts =
        [
            2f, 8f, 2.2f,  9f, 8f, 4.5f,  9f, 8.5f, 4.5f,  2f, 8.5f, 2.2f,
            4f, 1f, 2.6f, 12f, 1f, 2.6f, 12f, 3f, 3.1f,    4f, 3f, 3.1f,
        ];
        ushort[] overheadIdx = [0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7];
        int overStamped = RustHost.FluidWaterSliceMesh(overheadVerts, 3, 8, overheadIdx, in ident, band, 0f, 0f, 16f, grid, mask);
        check.Expect(overStamped == 0,
            $"overhanging bowsprit and bridge deck stamp 0 waterline wall texels (got {overStamped})");

        // Strictly vertical hull wall along x=6.0 from y=4..12, Z=-1.5..+2.0 m: must stamp ix=24 with code 80 (2.0 m).
        float[] hullVerts =
        [
            6f,  4f, -1.5f,
            6f, 12f, -1.5f,
            6f, 12f,  2.0f,
            6f,  4f,  2.0f,
        ];
        ushort[] hullIdx = [0, 1, 2, 0, 2, 3];
        int hullStamped = RustHost.FluidWaterSliceMesh(hullVerts, 3, 4, hullIdx, in ident, band, 0f, 0f, 16f, grid, mask);
        byte atHull = SliceCell(mask, 24, 32, grid);
        byte openCell = SliceCell(mask, 40, 32, grid);
        check.Expect(hullStamped >= 32 && atHull == 80 && openCell == 0,
            $"vertical ship hull slices at exact waterline x=6 (stamped={hullStamped}, atHull={atHull}, open={openCell})");

        // 2. Pin shader contracts for 3D waterline capture, wave diffraction openness, and wall anti-glueing.
        check.Expect(RustHost.FluidWaterOpennessDiffSweeps(FlowFieldSize) == 48,
            $"FluidWaterOpennessDiffSweeps(128) returns 48 full Red-Black SOR sweeps (got {RustHost.FluidWaterOpennessDiffSweeps(FlowFieldSize)})");
        string obsFs = ShaderSource.Get(ShdObsFs + ".glsl");
        string obsCs = ShaderSource.Get(ShdObsCs + ".glsl");
        string obsDiffCs = ShaderSource.Get(ShdObsDiffCs + ".glsl");
        string obsApplyCs = ShaderSource.Get(ShdObsApplyCs + ".glsl");
        string waterVs = ShaderSource.Get(ShdWaterVs + ".glsl");
        string waterFs = ShaderSource.Get(ShdWaterFs + ".glsl");
        string ripCs = ShaderSource.Get(ShdRipCs + ".glsl");
        check.Expect(obsFs.Contains("CX_FL_OBS_SLAB_ABOVE") && obsFs.Contains("CxDiffuse("),
            "cx_flobs_f discards overhead geometry above local waterZ and alpha-tests Cutout draws");
        check.Expect(obsCs.Contains("uFlWallSlice") && !obsCs.Contains("localDepthOpen") && obsCs.Contains("meanAxisOpen"),
            "cx_flobs_cs merges uFlWallSlice, uses smooth 16-ray angular openness, and drops per-texel localDepthOpen");
        check.Expect(obsDiffCs.Contains("CxDiffEdgeOpen") && obsDiffCs.Contains("CX_FL_DIFF_OMEGA"),
            "cx_flobs_diff_cs solves wet-only Red-Black SOR wave diffraction with symmetric 0.25m wall-barrier checks");
        check.Expect(obsApplyCs.Contains("CxApplyLosWet") && obsApplyCs.Contains("uFlObsIO"),
            "cx_flobs_up_cs upsamples diffused openness with line-of-sight wall checks into uFlObsIO");
        check.Expect(!waterVs.Contains("return 0.15;") && waterVs.Contains("ring1"),
            "cx_flwater_vs inherits adjacent wet basin openness on dry-side wall vertices instead of pinning at 0.15");
        check.Expect(waterFs.Contains("obsZBot") && waterFs.Contains("obsZTop")
                  && waterFs.Contains("mix(1.0, oCnt > 0.5 ? (oSum / oCnt) : 0.0, mask)"),
            "cx_flwater_fs guards obstacle lookup to the captured Z slab and fades dry fallback smoothly through mask");
        check.Expect(waterVs.Contains("obsZBot") && waterVs.Contains("obsZTop")
                  && waterVs.Contains("return 1.0 - mask;"),
            "cx_flwater_vs guards obstacle lookup to the captured Z slab and fades dry fallback smoothly through mask");
        check.Expect(waterFs.Contains("rawDepth * rayZScale"),
            "cx_flwater_fs computes contact shoreBand from unrefracted 3D vertical depth");
        check.Expect(ripCs.Contains("dryH"),
            "cx_flrip_cs mirrors adjacent wet ripple height on immediate dry borders for Neumann zero-slope boundaries");
    }

    private static void CheckWaterfalls(Checker check)
    {
        // 1. MTR cx_fluid_mode 4 (waterfall) and -1 (opt-out) resolution.
        MtrDef mFall = MtrDef.Parse("parameter int cx_fluid_mode 4\nparameter float cx_fluid_foam 1.4\n"u8, "cliff_fall");
        ResolveFlow(mFall, out _, out Vector4 fallTune, out _);
        check.Expect(mFall.HasFluidParams && mFall.FluidMode == FlowModeWaterfall
                  && MathF.Abs(fallTune.Z - 4f) < 1e-4f && MathF.Abs(fallTune.Y - 1.4f) < 1e-4f,
            $"cx_fluid_mode 4 resolves to waterfall mode with foam 1.4 (got mode={fallTune.Z}, foam={fallTune.Y})");

        // 2. Rust waterfall detection: bridges upper & lower pools, attaches curled top lip, rejects lava/opaque rock.
        ReadOnlySpan<CxFluidWaterBoxInput> boxes =
        [
            new CxFluidWaterBoxInput { MinX = 0f, MaxX = 10f, MinY = 5f, MaxY = 15f, WaterZ = 4f, TexId = 11 },
            new CxFluidWaterBoxInput { MinX = 0f, MaxX = 10f, MinY = -10f, MaxY = 4.2f, WaterZ = 0f, TexId = 22 },
        ];
        ReadOnlySpan<CxFluidWaterfallCandInput> cands =
        [
            new CxFluidWaterfallCandInput
            {
                Slot = 200, Flags = WfCandAnimUv | WfCandSoftAlpha | WfCandIsTile,
                MinX = 2f, MaxX = 8f, MinY = 4.3f, MaxY = 4.9f, MinZ = -0.1f, MaxZ = 4.0f,
                AvgNx = 0f, AvgNy = -1f, AvgNz = 0.05f, NonHorizFrac = 0.95f,
                SpanP0X = 2f, SpanP0Y = 4.6f, SpanP1X = 8f, SpanP1Y = 4.6f,
            },
            new CxFluidWaterfallCandInput
            {
                Slot = 201, Flags = WfCandSoftAlpha | WfCandNameHint | WfCandIsTile,
                MinX = 2f, MaxX = 8f, MinY = 4.5f, MaxY = 5.2f, MinZ = 3.7f, MaxZ = 4.1f,
                AvgNx = 0f, AvgNy = -0.3f, AvgNz = 0.92f, NonHorizFrac = 0.20f,
                SpanP0X = 2f, SpanP0Y = 4.8f, SpanP1X = 8f, SpanP1Y = 4.8f,
            },
            // Static Blended grassrim overhang bridging the cliff (no anim/name hint): must NEVER be captured.
            new CxFluidWaterfallCandInput
            {
                Slot = 203, Flags = WfCandSoftAlpha | WfCandIsTile,
                MinX = 1.5f, MaxX = 8.5f, MinY = 4.2f, MaxY = 5.2f, MinZ = 0f, MaxZ = 4.0f,
                AvgNx = 0f, AvgNy = -0.9f, AvgNz = 0.3f, NonHorizFrac = 0.85f,
                SpanP0X = 1.5f, SpanP0Y = 4.6f, SpanP1X = 8.5f, SpanP1Y = 4.6f,
            },
            new CxFluidWaterfallCandInput
            {
                Slot = 202, Flags = WfCandAnimUv | WfCandRejectEmissive,
                MinX = 2f, MaxX = 4f, MinY = 4.3f, MaxY = 4.9f, MinZ = 0f, MaxZ = 4f,
                AvgNx = 0f, AvgNy = -1f, AvgNz = 0f, NonHorizFrac = 0.95f,
                SpanP0X = 2f, SpanP0Y = 4.6f, SpanP1X = 4f, SpanP1Y = 4.6f,
            },
        ];
        Span<CxFluidWaterfallCandMatch> matches = stackalloc CxFluidWaterfallCandMatch[4];
        Span<CxFluidWaterfallLine> lines = stackalloc CxFluidWaterfallLine[MaxWaterfalls];
        bool ok = RustHost.FluidWaterDetectWaterfalls(boxes, cands, matches, lines, out int mc, out int lc);
        check.Expect(ok && lc == 1 && mc == 2 && matches[0].Slot == 200 && matches[1].Slot == 201
                  && matches[0].PoolTex == 22 && (matches[1].Flags & WfMatchIsLip) != 0,
            $"Rust detects curtain+lip waterfall cluster, inherits pool tex 22, and rejects emissive lava (ok={ok}, mc={mc}, lc={lc})");

        // 2b. Mixed AlloyClass.Water tile (stitched flat pool + curved lip + vertical curtain, e.g. tno01_b82_01):
        //     emits a plunge line snapped to exact pool planes while keeping WfMatchMixedWaterMesh set.
        ReadOnlySpan<CxFluidWaterfallCandInput> mixedCands =
        [
            new CxFluidWaterfallCandInput
            {
                Slot = 210, Flags = WfCandHasWaterClass | WfCandMixedWaterMesh | WfCandIsTile,
                MinX = 2f, MaxX = 8f, MinY = 4.3f, MaxY = 4.9f, MinZ = -0.35f, MaxZ = 4.0f,
                AvgNx = 0f, AvgNy = -0.95f, AvgNz = 0.25f, NonHorizFrac = 1.0f,
                SpanP0X = 2f, SpanP0Y = 4.6f, SpanP1X = 8f, SpanP1Y = 4.6f,
            },
        ];
        Span<CxFluidWaterfallCandMatch> mixedMatches = stackalloc CxFluidWaterfallCandMatch[2];
        Span<CxFluidWaterfallLine> mixedLines = stackalloc CxFluidWaterfallLine[MaxWaterfalls];
        bool okMixed = RustHost.FluidWaterDetectWaterfalls(boxes, mixedCands, mixedMatches, mixedLines, out int mmc, out int mlc);
        check.Expect(okMixed && mlc == 1 && mmc == 1
                  && (mixedMatches[0].Flags & WfMatchMixedWaterMesh) != 0
                  && (mixedMatches[0].Flags & WfMatchCapturedNonWater) == 0
                  && MathF.Abs(mixedLines[0].Meta.X - 4f) < 0.02f
                  && MathF.Abs(mixedLines[0].Meta.Y - 0f) < 0.02f,
            $"mixed AlloyClass.Water tile extracts plunge line snapped to pool planes (ok={okMixed}, topZ={mixedLines[0].Meta.X:F2}, botZ={mixedLines[0].Meta.Y:F2})");

        // 2c. A water-class pane standing upright with no pool beside it and no name hint (the bumpy-shiny portal
        //     "Doors" of dag_prtlgrn: a frustum sloped 63 degrees, 3.28 m across, 2.25 m tall) is no waterfall.
        ReadOnlySpan<CxFluidWaterfallCandInput> paneCands =
        [
            new CxFluidWaterfallCandInput
            {
                Slot = 220, Flags = WfCandHasWaterClass,
                MinX = 48.36f, MaxX = 51.64f, MinY = 48.36f, MaxY = 51.64f, MinZ = 0f, MaxZ = 2.25f,
                AvgNx = 0f, AvgNy = 0f, AvgNz = 0.447f, NonHorizFrac = 1.0f,
                SpanP0X = 48.36f, SpanP0Y = 50f, SpanP1X = 51.64f, SpanP1Y = 50f,
            },
        ];
        Span<CxFluidWaterfallCandMatch> paneMatches = stackalloc CxFluidWaterfallCandMatch[2];
        Span<CxFluidWaterfallLine> paneLines = stackalloc CxFluidWaterfallLine[MaxWaterfalls];
        bool okPane = RustHost.FluidWaterDetectWaterfalls(boxes, paneCands, paneMatches, paneLines, out int pmc, out int plc);
        check.Expect(okPane && pmc == 0 && plc == 0,
            $"an upright water-class pane with no pool in reach and no name hint is not captured as a waterfall (mc={pmc}, lc={plc})");

        // 3. Waterfall vertical subdivision subdivides vertical quads while default water subdivider skips them.
        float[] vertQuad =
        [
            0f, 0f, 0f,  0f, -1f, 0f,  0f, 0f,
            4f, 0f, 0f,  0f, -1f, 0f,  1f, 0f,
            4f, 0f, 4f,  0f, -1f, 0f,  1f, 1f,
            0f, 0f, 4f,  0f, -1f, 0f,  0f, 1f,
        ];
        ushort[] quadIdx = [0, 1, 2, 0, 2, 3];
        uint wfVertCount = RustHost.FluidWaterSubdivWaterfallCount(vertQuad, 8, 4, quadIdx, 1f, 0.75f);
        var wfVerts = new CxFluidWaterVert[Math.Max((int)wfVertCount, 6)];
        int wfWritten = RustHost.FluidWaterSubdivideWaterfall(vertQuad, 8, 4, quadIdx, 1f, 0.75f, 200f, wfVerts);
        check.Expect(wfVertCount > 6u && wfWritten == (int)wfVertCount,
            $"FluidWaterSubdivideWaterfall subdivides 4x4m vertical curtain (verts={wfWritten})");

        // 4. UBO packing + captured slot mask + camera mist spray integration.
        Reset();
        Water.Enabled.SetTransient(true);
        Water.Fluid.SetTransient(true);
        Water.WetLens.SetTransient(true);
        int clk0 = WaterfallClock;
        ReadOnlySpan<int> capSlots = [200, 201];
        bool changed = SetWaterfalls(lines[..lc], capSlots);
        check.Expect(changed && WaterfallCount == 1 && HasCapturedWaterfalls
                  && IsCapturedWaterfallSlot(200) && IsCapturedWaterfallSlot(201) && !IsCapturedWaterfallSlot(202)
                  && WaterfallClock == clk0 + 1,
            "SetWaterfalls publishes plunge lines, marks captured slots, and bumps WaterfallClock");
        PackBlock(out FluidBlock fb, 0, consumeReset: false);
        check.Expect(fb.FallCtrl.X == 1 && MathF.Abs(fb.FallMeta[0].X - 4f) < 0.05f && fb.FallMeta[0].W < -0.9f,
            $"FluidBlock packs uFlFallCtrl/Seg/Meta (count={fb.FallCtrl.X}, topZ={fb.FallMeta[0].X:F2}, outY={fb.FallMeta[0].W:F2})");

        float sprayNear = RustHost.FluidWaterSampleWaterfallSpray(5f, 3.6f, 0.5f, lines[..lc], 0f, 0f, 0f);
        float sprayFar = RustHost.FluidWaterSampleWaterfallSpray(5f, -20f, 0.5f, lines[..lc], 0f, 0f, 0f);
        check.Expect(sprayNear > 0.5f && sprayFar == 0f,
            $"waterfall spray peaks near plunge and vanishes far away (near={sprayNear:F2}, far={sprayFar:F2})");

        UpdateCamera(new Vector3(5f, 3.6f, 1.0f), 0.25f, 1.0f, dt: 0.5f);
        check.Expect(CameraLensWet > 0.05f && CameraUnderwaterActive,
            $"camera passing through waterfall plunge mist activates wet-lens droplets (lensWet={CameraLensWet:F2})");

        ClearWaterfalls();
        check.Expect(WaterfallCount == 0 && !HasCapturedWaterfalls && !IsCapturedWaterfallSlot(200),
            "ClearWaterfalls releases captured slots and clears active waterfall lines");

        // 4b. Fluid-owned water slots: water batches cut on this set, so the clock moves only when the set does.
        int own0 = WaterOwnClock;
        ReadOnlySpan<int> ownSlots = [200, 70];
        ReadOnlySpan<int> ownSame = [70, 200];
        bool ownChanged = SetFluidOwnedSlots(ownSlots);
        check.Expect(ownChanged && FluidOwnedCount == 2 && WaterOwnClock == own0 + 1
                  && IsFluidOwnedSlot(200) && IsFluidOwnedSlot(70) && !IsFluidOwnedSlot(201) && !IsFluidOwnedSlot(-1),
            "SetFluidOwnedSlots marks exactly the published water slots and bumps WaterOwnClock");
        bool ownRepeat = SetFluidOwnedSlots(ownSame);
        check.Expect(!ownRepeat && WaterOwnClock == own0 + 1,
            "republishing the same owned set leaves WaterOwnClock alone so batch caches stay valid");
        ClearFluidOwned();
        check.Expect(FluidOwnedCount == 0 && !IsFluidOwnedSlot(200) && WaterOwnClock == own0 + 2,
            "ClearFluidOwned hands every water slot back to stock water and bumps WaterOwnClock");

        // 5. Pin shader contracts for full waterfall sim coupling.
        string blk = ShaderSource.Get("cx_fluidblk.glsl");
        string flowIt = ShaderSource.Get(ShdFlowIterCs + ".glsl");
        string ripCs = ShaderSource.Get(ShdRipCs + ".glsl");
        string wetCs = ShaderSource.Get(ShdWetCs + ".glsl");
        string partCs = ShaderSource.Get(ShdPartCs + ".glsl");
        string partFs = ShaderSource.Get(ShdPartFs + ".glsl");
        string waterFs = ShaderSource.Get(ShdWaterFs + ".glsl");
        check.Expect(blk.Contains("uFlFallCtrl") && blk.Contains("uFlFallSeg") && blk.Contains("uFlFallMeta"),
            "cx_fluidblk declares waterfall plunge-line UBO arrays");
        check.Expect(flowIt.Contains("uFlFallCtrl") && flowIt.Contains("abs(nbWaterZ - selfWaterZ)"),
            "cx_flflow_it_cs isolates elevation cliffs and applies waterfall sink/source potential forcing");
        check.Expect(ripCs.Contains("uFlFallCtrl") && ripCs.Contains("abs(nbObs.r - selfWaterZ)"),
            "cx_flrip_cs isolates elevation tiers and injects continuous plunge boil & advected foam");
        check.Expect(wetCs.Contains("uFlFallCtrl"), "cx_flwet_cs soaks rocks inside waterfall spray zones");
        check.Expect(partCs.Contains("uFlFallCtrl") && partFs.Contains("vKind < 4.5"),
            "cx_flpart_cs/fs emit and shade waterfall droplets, spray, and kind-5 buoyant mist");
        check.Expect(waterFs.Contains("CxFlWaterfallRibbons") && waterFs.Contains("CxFlWaterfallFoamLace")
                  && waterFs.Contains("isWaterfall") && waterFs.Contains("fallW"),
            "cx_flwater_fs shades unified shear-free start/middle/end waterfalls on both standalone and mixed water tiles");
    }

    private static void CheckNavierStokes(Checker check)
    {
        check.Expect(RustHost.FluidWaterNsSorSweeps(0) == 6
                  && RustHost.FluidWaterNsSorSweeps(1) == 8
                  && RustHost.FluidWaterNsSorSweeps(2) == 10
                  && RustHost.FluidWaterNsSorSweeps(99) == 8,
            "FluidWaterNsSorSweeps returns 6/8/10 (fallback 8) across quality tiers");
        check.Expect(RustHost.FluidWaterNsClipmapShift(4, 128) == 8
                  && RustHost.FluidWaterNsClipmapShift(-4, 128) == -8
                  && RustHost.FluidWaterNsClipmapShift(8, 256) == 8
                  && RustHost.FluidWaterNsClipmapShift(-8, 256) == -8
                  && RustHost.FluidWaterNsClipmapShift(8, 512) == 4
                  && RustHost.FluidWaterNsClipmapShift(-8, 512) == -4
                  && RustHost.FluidWaterNsClipmapShift(16, 1024) == 0,
            "FluidWaterNsClipmapShift preserves exact integer shifts across Low/Med/High and rejects invalid grids");

        Reset();
        Water.Enabled.SetTransient(true);
        Water.Fluid.SetTransient(true);
        Frame(new DbId(0xE101u), 1, new Vector3(10.5f, 11.25f, 0f), Vector2.Zero, 0f, FixedDt);
        check.Expect(!NsReady, "NS ready starts false on fresh area");

        SetNsReady(true);
        check.Expect(NsReady, "SetNsReady(true) updates FluidWater.NsReady");
        PackBlock(out FluidBlock fb0, 0, consumeReset: false);
        PackBlock(out FluidBlock fb1, 1, consumeReset: true);
        PackHeldBlock(out FluidBlock held);
        check.Expect(fb0.FallCtrl.W == 1
                  && BitConverter.Int32BitsToSingle(fb0.FallCtrl.Y) == 10.5f
                  && BitConverter.Int32BitsToSingle(fb0.FallCtrl.Z) == 11.25f
                  && held.FallCtrl.W == 1
                  && BitConverter.Int32BitsToSingle(held.FallCtrl.Y) == 10.5f
                  && BitConverter.Int32BitsToSingle(held.FallCtrl.Z) == 11.25f,
            "FallCtrl.YZW packs continuous smooth focus XY bits on both PackBlock and PackHeldBlock");
        check.Expect((fb0.Counts.Z & FlagNsReady) != 0 && (fb0.Counts.Z & FlagReset) != 0,
            "substep 0 carries both FlagNsReady and FlagReset");
        check.Expect((fb1.Counts.Z & FlagNsReady) != 0 && (fb1.Counts.Z & FlagReset) == 0,
            "substep 1 preserves FlagNsReady while isolating FlagReset to substep 0");
        check.Expect((held.Counts.Z & FlagNsReady) != 0,
            "PackHeldBlock preserves FlagNsReady");

        SetNsReady(false);
        PackHeldBlock(out FluidBlock heldOff);
        check.Expect(!NsReady && (heldOff.Counts.Z & FlagNsReady) == 0,
            "SetNsReady(false) clears FlagNsReady");

        SetNsReady(true);
        Reset();
        check.Expect(!NsReady, "Reset() clears NsReady");
    }

    private static void CheckBuoyancy(Checker check)
    {
        // 1. Struct-size pins and placeables.2da CxBuoyancy parsing (stock absence, LowGore, quotes, rounding, clamping, **** skip, duplicate override).
        check.Expect(Unsafe.SizeOf<CxFluidBuoyancyTableEntry>() == 24,
            $"CxFluidBuoyancyTableEntry is 24 B (got {Unsafe.SizeOf<CxFluidBuoyancyTableEntry>()} B)");
        check.Expect(Unsafe.SizeOf<CxFluidWaterZoneRow>() == 84,
            $"CxFluidWaterZoneRow is 84 B (got {Unsafe.SizeOf<CxFluidWaterZoneRow>()} B)");
        check.Expect(Unsafe.SizeOf<CxFluidWaterBodyBox>() == 24,
            $"CxFluidWaterBodyBox is 24 B (got {Unsafe.SizeOf<CxFluidWaterBodyBox>()} B)");
        Reset();
        byte[] stock2da = Encoding.UTF8.GetBytes("2DA V2.0\n\n    Label        ModelName\n0   Barrel       plc_barrel\n");
        check.Expect(LoadBuoyancyTableForTest(stock2da) == 0,
            "stock placeables.2da without CxBuoyancy loads zero overrides");
        byte[] buoy2da = Encoding.UTF8.GetBytes(
            "2DA V2.0\r\nDEFAULT: ****\r\n" +
            "   Label                  ModelName      LowGore          CxBuoyancy\r\n" +
            "0  \"D: Rowboat [TR]\"      PLC_Boat01     PLC_Boat01_LG    1.5\r\n" +
            "1  \"D: Fixed Boulder\"     plc_boulder01  PLC_BOULDER01    0\r\n" +
            "2  \"D: Clamped Flotsam\"   plc_clamp01    ****             5.0\r\n" +
            "3  \"D: Boat Blank\"        plc_boat01     ****             ****\r\n" +
            "4  \"D: Invalid Value\"     plc_bad01      ****             abc\r\n");
        check.Expect(LoadBuoyancyTableForTest(buoy2da) == 4,
            "placeables.2da loads valid ModelName + distinct LowGore CxBuoyancy entries while skipping **** and malformed cells");
        check.Expect(_s.BuoyByModel.TryGetValue("plc_boat01_lg", out uint lgMilli) && lgMilli == 1500u,
            "placeables.2da LowGore model inherits CxBuoyancy strength");

        // 2. Rust FFI precedence matrix (force -> inst -> model -> zone -> creature -> 0) & depth ramp + ground floor contract.
        check.Expect(Water.ForceBuoyancy.SessionOnly && !Water.ForceBuoyancy.Persisted && !Water.ForceBuoyancy.V
                  && Water.ForceBuoyancyLevel.SessionOnly && !Water.ForceBuoyancyLevel.Persisted
                  && Water.ForceBuoyancyLevel.V == 1f,
            "water.force_buoyancy and water.force_buoyancy_level are session-only and default to off / 1.0");
        check.Expect(RustHost.FluidWaterBuoyancyResolveStrengthMilli(true, false, false, 0u, false, 0u, false, 0u, false, 0u) == 1000u
                  && RustHost.FluidWaterBuoyancyResolveStrengthMilli(false, true, false, 0u, false, 0u, false, 0u, false, 0u) == 0u
                  && RustHost.FluidWaterBuoyancyResolveStrengthMilli(false, true, false, 0u, false, 0u, false, 0u, true, 750u) == 750u
                  && RustHost.FluidWaterBuoyancyResolveStrengthMilli(false, true, false, 0u, false, 0u, true, 1200u, true, 750u) == 1200u
                  && RustHost.FluidWaterBuoyancyResolveStrengthMilli(false, true, false, 0u, false, 0u, true, 1200u, true, 0u) == 0u
                  && RustHost.FluidWaterBuoyancyResolveStrengthMilli(false, true, false, 0u, false, 0u, true, 0u, true, 900u) == 0u
                  && RustHost.FluidWaterBuoyancyResolveStrengthMilli(false, true, false, 0u, true, 1800u, true, 0u, true, 0u) == 1800u
                  && RustHost.FluidWaterBuoyancyResolveStrengthMilli(false, true, false, 0u, false, 0u, true, 0u, false, 0u) == 0u
                  && RustHost.FluidWaterBuoyancyResolveStrengthMilli(false, true, false, 0u, false, 0u, false, 0u, true, 0u) == 0u
                  && RustHost.FluidWaterBuoyancyResolveStrengthMilli(false, false, false, 0u, true, 1500u, true, 1200u, true, 800u) == 0u
                  && RustHost.FluidWaterBuoyancyResolveStrengthMilli(false, true, true, 1250u, true, 0u, true, 0u, true, 0u) == 1250u
                  && RustHost.FluidWaterBuoyancyResolveStrengthMilli(true, false, true, 0u, true, 1500u, false, 0u, false, 0u) == 0u
                  && RustHost.FluidWaterBuoyancyResolveStrengthMilli(false, true, true, 9999u, false, 0u, false, 0u, false, 0u) == 2000u
                  && RustHost.FluidWaterBuoyancyResolveStrengthMilli(false, false, true, 1250u, true, 1500u, true, 1200u, true, 800u) == 0u,
            "FluidWaterBuoyancyResolveStrengthMilli enforces force/inst/model/zone rules and leaves an unnamed placeable still");
        check.Expect(RustHost.FluidWaterCreatureBuoyancyRampMilli(1350, 1800u) == 0u
                  && RustHost.FluidWaterCreatureBuoyancyRampMilli(1530, 1800u) == 500u
                  && RustHost.FluidWaterCreatureBuoyancyRampMilli(1710, 1800u) == 1000u
                  && RustHost.FluidWaterCreatureBuoyancyRampMilli(825, 1100u) == 0u
                  && RustHost.FluidWaterCreatureBuoyancyRampMilli(1045, 1100u) == 1000u
                  && RustHost.FluidWaterClampCreatureBobMm(-350, 0u) == 0
                  && RustHost.FluidWaterClampCreatureBobMm(-250, 400u) == -250
                  && RustHost.FluidWaterClampCreatureBobMm(-600, 400u) == -400,
            "creature 75%..95% baseline depth ramp and ground-floor clamp verified across heights");

        // 3. End-to-end creature & placeable simulation (including prone height stability, bridge/sunken exclusion, tilt, per-instance CxBuoyancy).
        Reset();
        check.Expect(LoadBuoyancyTableForTest(buoy2da) == 4, "reloaded placeables.2da CxBuoyancy table after Reset");
        Water.Enabled.SetTransient(true);
        Water.Fluid.SetTransient(true);

        DbId sc = SceneDb.Scenes.Alloc();
        DbId swimmer = SceneDb.Objects.Alloc();
        DbId boulder = SceneDb.Objects.Alloc();
        DbId boat = SceneDb.Objects.Alloc();
        DbId bridge = SceneDb.Objects.Alloc();
        DbId sunken = SceneDb.Objects.Alloc();
        if (sc.IsNull || swimmer.IsNull || boulder.IsNull || boat.IsNull || bridge.IsNull || sunken.IsNull)
        {
            if (!sunken.IsNull) SceneDb.Objects.Free(sunken);
            if (!bridge.IsNull) SceneDb.Objects.Free(bridge);
            if (!boat.IsNull) SceneDb.Objects.Free(boat);
            if (!boulder.IsNull) SceneDb.Objects.Free(boulder);
            if (!swimmer.IsNull) SceneDb.Objects.Free(swimmer);
            if (!sc.IsNull) SceneDb.Scenes.Free(sc);
            check.Expect(false, "allocated temporary SceneDb objects for buoyancy self-check");
            return;
        }

        int sci = sc.Index, swi = swimmer.Index, bli = boulder.Index, bti = boat.Index, bri = bridge.Index, ski = sunken.Index;
        DbList? prevList = SceneDb.SceneObjects[sci];
        try
        {
            SceneDb.SceneIsWorld[sci] = true;
            var list = new DbList();
            list.Add(swimmer); list.Add(boulder); list.Add(boat); list.Add(bridge); list.Add(sunken);
            SceneDb.SceneObjects[sci] = list;

            void SetupObj(int oi, DbId id, ObjFlag fl, Vector3 pos, Vector3 bmin, Vector3 bmax, ModelDef? mdl = null)
            {
                SceneDb.ObjKindOf[oi] = ObjKind.Model;
                SceneDb.ObjScene[oi] = sc;
                SceneDb.ObjVisible[oi] = true;
                SceneDb.ObjFlags[oi] = fl;
                SceneDb.ObjAttachTo[oi] = default;
                SceneDb.ObjRunRoot[oi] = id;
                SceneDb.ObjScale[oi] = 1f;
                SceneDb.ObjModel[oi] = mdl;
                SceneDb.ObjWorld[oi] = Matrix4x4.CreateTranslation(pos);
                SceneDb.HitObjBMin[oi] = bmin;
                SceneDb.HitObjBMax[oi] = bmax;
                SceneDb.HitObjClass[oi] = (fl & ObjFlag.Creature) != 0 ? (byte)4 : (byte)0;
                SceneDb.ObjSphere[oi] = new Vector4((bmin + bmax) * 0.5f, 1.0f);
            }

            // Water surface at Z = 2.0
            ReadOnlySpan<FluidWaterBox> boxes = [new FluidWaterBox { MinX = 0f, MaxX = 20f, MinY = 0f, MaxY = 20f, WaterZ = 2.0f }];
            SetWaterBoxes(boxes);

            // Human 1.8m tall (baseZ=1.0 -> sub=1.0m < 75%*1.8=1.35m -> no bob yet).
            SetupObj(swi, swimmer, ObjFlag.Creature, new Vector3(5f, 5f, 1.0f), new Vector3(4.6f, 4.6f, 1.0f), new Vector3(5.4f, 5.4f, 2.8f));
            SetupObj(bli, boulder, ObjFlag.Placeable | ObjFlag.Static, new Vector3(8f, 5f, 2.0f), new Vector3(7.4f, 4.4f, 1.4f), new Vector3(8.6f, 5.6f, 2.6f), new ModelDef { Name = "plc_boulder01" });
            SetupObj(bti, boat, ObjFlag.Placeable, new Vector3(12f, 5f, 2.0f), new Vector3(10.5f, 4.0f, 1.6f), new Vector3(13.5f, 6.0f, 2.7f), new ModelDef { Name = "plc_boat01" });
            SetupObj(bri, bridge, ObjFlag.Placeable | ObjFlag.Static, new Vector3(5f, 12f, 3.0f), new Vector3(3.0f, 10.0f, 2.5f), new Vector3(7.0f, 14.0f, 3.5f));
            SetupObj(ski, sunken, ObjFlag.Placeable | ObjFlag.Static, new Vector3(12f, 12f, 0.5f), new Vector3(11.5f, 11.5f, 0.5f), new Vector3(12.5f, 12.5f, 1.2f));

            // Step shallow: swimmer shouldn't probe/bob at 55% depth; boulder (pinned 0) shouldn't; boat (1.5) should.
            Frame(sc, 500, new Vector3(5f, 5f, 1.0f), Vector2.Zero, 0f, 0.016f);
            check.Expect(!IsObjectBobbing(swi) && !TryGetBuoyancyState(swi, out _, out _, out _, out _, out _, out _)
                      && !IsObjectBobbing(bli)
                      && TryGetBuoyancyState(bti, out _, out _, out _, out _, out bool boatProbe, out _) && boatProbe
                      && !TryGetBuoyancyState(bri, out _, out _, out _, out _, out _, out _)
                      && !TryGetBuoyancyState(ski, out _, out _, out _, out _, out _, out _),
                "Creatures mode gates shallow swimmer, pinned boulder, elevated bridge, and sunken chest while probing opted-in boat");

            // Push swimmer deep (baseZ=0.1 -> sub=1.9m > 95%*1.8=1.71m), feed wave crest + slope.
            SceneDb.ObjWorld[swi] = Matrix4x4.CreateTranslation(5f, 5f, 0.1f);
            SceneDb.HitObjBMin[swi] = new Vector3(4.6f, 4.6f, 0.1f);
            SceneDb.HitObjBMax[swi] = new Vector3(5.4f, 5.4f, 1.9f);
            Frame(sc, 501, new Vector3(5f, 5f, 0.1f), Vector2.Zero, 0f, 0.016f);
            // Shrink live bounding box (simulates prone swim animation): RefHeight must stay >= 1.8m!
            SceneDb.HitObjBMax[swi] = new Vector3(5.4f, 5.4f, 0.7f);
            ReadOnlySpan<DbId> ids = [swimmer, boat];
            ReadOnlySpan<Vector4> crest = [new Vector4(0.32f, 0.25f, -0.20f, 1f), new Vector4(0.28f, 0.20f, -0.15f, 1f)];
            ApplyBuoyancySamples(ids, crest);
            for (int f = 0; f < 60; f++)
                Frame(sc, 502 + f, new Vector3(5f, 5f, 0.1f), Vector2.Zero, 0f, 0.016f);

            bool swOk = TryGetBuoyancyState(swi, out float swBob, out float swTx, out float swTy, out float swH, out _, out bool swAct);
            bool btOk = TryGetBuoyancyState(bti, out float btBob, out float btTx, out float btTy, out _, out _, out bool btAct);
            Matrix4x4 swM = Matrix4x4.CreateTranslation(5f, 5f, 0.1f);
            ApplyBuoyancyModel(swi, ref swM);
            Matrix4x4 btM = Matrix4x4.CreateTranslation(12f, 5f, 2.0f);
            ApplyBuoyancyModel(bti, ref btM);
            check.Expect(swOk && swAct && swBob > 0.20f && swTx == 0f && swTy == 0f && swH >= 1.79f
                      && MathF.Abs(swM.M43 - (0.1f + swBob)) < 1e-4f,
                $"swimmer bobs vertically, retains standing RefHeight={swH:F2}m through prone anim (bob={swBob:F3}m)");
            check.Expect(btOk && btAct && btBob > 0.20f && (MathF.Abs(btTx) > 0.02f || MathF.Abs(btTy) > 0.02f)
                      && MathF.Abs(btM.M43 - (2.0f + btBob)) < 0.05f,
                $"opted-in boat bobs and tilts rigidly around waterline pivot (bob={btBob:F3}m, tilt=({btTx:F3},{btTy:F3}))");

            // Wave trough with groundClearance = 0 NEVER pushes swimmer below baseZ.
            ReadOnlySpan<Vector4> trough = [new Vector4(-0.45f, 0f, 0f, 1f)];
            ReadOnlySpan<DbId> swOnly = [swimmer];
            ApplyBuoyancySamples(swOnly, trough);
            bool neverBelow = true;
            for (int f = 0; f < 60; f++)
            {
                Frame(sc, 600 + f, new Vector3(5f, 5f, 0.1f), Vector2.Zero, 0f, 0.016f);
                TryGetBuoyancyState(swi, out float tb, out _, out _, out _, out _, out _);
                if (tb < 0f) neverBelow = false;
            }
            check.Expect(neverBelow, "wave trough with zero ground clearance never pushes swimmer below ground");

            // Per-instance CxBuoyancy via MaterialParams overrides placeables.2da (both pinning to 0 and enabling), then clears on reset.
            Seam.MaterialParams.Set(boat, "CxBuoyancy", "0", "cx", null);
            Frame(sc, 680, new Vector3(5f, 5f, 0.1f), Vector2.Zero, 0f, 0.016f);
            TryGetBuoyancyState(bti, out _, out _, out _, out _, out bool boatPinProbe, out _);
            Seam.MaterialParams.Set(boulder, "CxBuoyancy", "1.2", "cx", null);
            Frame(sc, 681, new Vector3(5f, 5f, 0.1f), Vector2.Zero, 0f, 0.016f);
            TryGetBuoyancyState(bli, out _, out _, out _, out _, out bool boulderInstProbe, out _);
            Seam.MaterialParams.Set(boat, "", "", "", null);
            Seam.MaterialParams.Set(boulder, "", "", "", null);
            Frame(sc, 682, new Vector3(5f, 5f, 0.1f), Vector2.Zero, 0f, 0.016f);
            TryGetBuoyancyState(bti, out _, out _, out _, out _, out bool boatRestoredProbe, out _);
            check.Expect(!boatPinProbe && boulderInstProbe && boatRestoredProbe,
                $"per-instance CxBuoyancy pins boat ({boatPinProbe}), enables boulder ({boulderInstProbe}), and clears on reset ({boatRestoredProbe})");

            // A placeable no server data names never bobs unless the session-only force override is turned on.
            DbId crate = SceneDb.Objects.Alloc();
            if (!crate.IsNull)
            {
                bool wasForce = Water.ForceBuoyancy.V;
                float wasForceLevel = Water.ForceBuoyancyLevel.V;
                int cri = crate.Index;
                try
                {
                    SetupObj(cri, crate, ObjFlag.Placeable | ObjFlag.Static, new Vector3(16f, 5f, 2.0f), new Vector3(15.5f, 4.5f, 1.6f), new Vector3(16.5f, 5.5f, 2.4f), new ModelDef { Name = "plc_crate01" });
                    list.Add(crate);
                    Frame(sc, 700, new Vector3(5f, 5f, 0.1f), Vector2.Zero, 0f, 0.016f);
                    check.Expect(!TryGetBuoyancyState(cri, out _, out _, out _, out _, out _, out _)
                              && !TryGetBuoyancyState(bli, out _, out _, out _, out _, out _, out _),
                        "an un-annotated placeable touching water is never tracked, nor is a placeables.2da CxBuoyancy 0 pin");

                    // Session-only force override: level 1.25 drives both un-annotated crate and 0-pinned boulder.
                    Water.ForceBuoyancy.SetTransient(true);
                    Water.ForceBuoyancyLevel.SetTransient(1.25f);
                    Frame(sc, 701, new Vector3(5f, 5f, 0.1f), Vector2.Zero, 0f, 0.016f);
                    bool crForce = TryGetBuoyancyState(cri, out _, out _, out _, out _, out bool crForceProbe, out _);
                    bool blForce = TryGetBuoyancyState(bli, out _, out _, out _, out _, out bool blForceProbe, out _);
                    ReadOnlySpan<DbId> fIds = [crate, boulder];
                    ReadOnlySpan<Vector4> fWave = [new Vector4(0.30f, 0.12f, -0.08f, 1f), new Vector4(0.30f, 0.12f, -0.08f, 1f)];
                    ApplyBuoyancySamples(fIds, fWave);
                    for (int f = 0; f < 30; f++)
                        Frame(sc, 702 + f, new Vector3(5f, 5f, 0.1f), Vector2.Zero, 0f, 0.016f);
                    TryGetBuoyancyState(cri, out float crBob, out _, out _, out _, out _, out bool crAct);
                    TryGetBuoyancyState(bli, out float blBob, out _, out _, out _, out _, out bool blAct);
                    check.Expect(crForce && crForceProbe && blForce && blForceProbe && crAct && blAct && crBob > 0.15f && blBob > 0.15f,
                        $"force_buoyancy=1 level=1.25 drives both un-annotated crate (bob={crBob:F3}) and 0-pinned boulder (bob={blBob:F3})");

                    // Forced level 0 stops probing both.
                    Water.ForceBuoyancyLevel.SetTransient(0f);
                    Frame(sc, 735, new Vector3(5f, 5f, 0.1f), Vector2.Zero, 0f, 0.016f);
                    TryGetBuoyancyState(cri, out _, out _, out _, out _, out bool crZeroProbe, out _);
                    TryGetBuoyancyState(bli, out _, out _, out _, out _, out bool blZeroProbe, out _);
                    check.Expect(!crZeroProbe && !blZeroProbe,
                        "force_buoyancy=1 level=0 stops probing forced placeables");

                    // Disabling force restores normal server/2DA rules once settled.
                    Water.ForceBuoyancy.SetTransient(false);
                    for (int f = 0; f < 180; f++)
                        Frame(sc, 736 + f, new Vector3(5f, 5f, 0.1f), Vector2.Zero, 0f, 0.016f);
                    check.Expect(!TryGetBuoyancyState(cri, out _, out _, out _, out _, out _, out _)
                              && !TryGetBuoyancyState(bli, out _, out _, out _, out _, out _, out _),
                        "disabling force_buoyancy returns un-annotated crate and 0-pinned boulder to untracked/still");
                }
                finally
                {
                    Water.ForceBuoyancy.SetTransient(wasForce);
                    Water.ForceBuoyancyLevel.SetTransient(wasForceLevel);
                    SceneDb.ObjVisible[cri] = false;
                    SceneDb.ObjFlags[cri] = ObjFlag.None;
                    SceneDb.ObjKindOf[cri] = ObjKind.Free;
                    SceneDb.Objects.Free(crate);
                }
            }

            // Static placeable coverage: large 12m hull (radius > 3.0m), border static placeable vs border tile,
            // offset-pivot static placeable, and stacked water boxes (upper Z=5 pin 0, lower Z=0 pin 1.0).
            DbId bigShip = SceneDb.Objects.Alloc();
            DbId borderShip = SceneDb.Objects.Alloc();
            DbId borderTile = SceneDb.Objects.Alloc();
            DbId offsetBoat = SceneDb.Objects.Alloc();
            DbId stackedBoat = SceneDb.Objects.Alloc();
            int[] staticIdx = [];
            try
            {
                if (!bigShip.IsNull && !borderShip.IsNull && !borderTile.IsNull && !offsetBoat.IsNull && !stackedBoat.IsNull)
                {
                    int bsi = bigShip.Index, bdi = borderShip.Index, bti2 = borderTile.Index, ofi = offsetBoat.Index, sti = stackedBoat.Index;
                    staticIdx = [bsi, bdi, bti2, ofi, sti];
                    var staticList = new DbList();
                    staticList.Add(bigShip); staticList.Add(borderShip); staticList.Add(borderTile);
                    staticList.Add(offsetBoat); staticList.Add(stackedBoat);
                    SceneDb.SceneObjects[sci] = staticList;

                    ReadOnlySpan<FluidWaterBox> stackedBoxes =
                    [
                        new FluidWaterBox { MinX = 0f, MaxX = 20f, MinY = 0f, MaxY = 20f, WaterZ = 2.0f },
                        new FluidWaterBox { MinX = 30f, MaxX = 50f, MinY = 0f, MaxY = 20f, WaterZ = 5.0f, HasZoneBuoyancy = true, ZoneBuoyancyMilli = 0u },
                        new FluidWaterBox { MinX = 30f, MaxX = 50f, MinY = 0f, MaxY = 20f, WaterZ = 0.0f, HasZoneBuoyancy = true, ZoneBuoyancyMilli = 1000u },
                    ];
                    SetWaterBoxes(stackedBoxes);

                    SetupObj(bsi, bigShip, ObjFlag.Placeable | ObjFlag.Static,
                        new Vector3(10f, 10f, 2.0f), new Vector3(4f, 8f, 1.5f), new Vector3(16f, 12f, 3.0f),
                        new ModelDef { Name = "plc_boat01" });
                    SetupObj(bdi, borderShip, ObjFlag.Placeable | ObjFlag.Static | ObjFlag.Border,
                        new Vector3(10f, 15f, 2.0f), new Vector3(8f, 14f, 1.5f), new Vector3(12f, 16f, 2.8f),
                        new ModelDef { Name = "plc_boat01" });
                    SetupObj(bti2, borderTile, ObjFlag.Tile | ObjFlag.Static | ObjFlag.Border,
                        new Vector3(10f, 15f, 2.0f), new Vector3(5f, 10f, 1.5f), new Vector3(15f, 20f, 2.5f),
                        new ModelDef { Name = "plc_boat01" });
                    // Pivot sits at X=-4 (outside WaterBox [0..20]) while hit bounds center sits at X=4 (inside).
                    SetupObj(ofi, offsetBoat, ObjFlag.Placeable | ObjFlag.Static,
                        new Vector3(-4f, 5f, 2.0f), new Vector3(2f, 4f, 1.5f), new Vector3(6f, 6f, 2.7f),
                        new ModelDef { Name = "plc_boat01" });
                    // Unnamed static placeable resting at lower Z=0.0 under an upper Z=5.0 water box pinned to 0.
                    SetupObj(sti, stackedBoat, ObjFlag.Placeable | ObjFlag.Static,
                        new Vector3(40f, 10f, 0.0f), new Vector3(38.5f, 9f, -0.5f), new Vector3(41.5f, 11f, 0.8f),
                        new ModelDef { Name = "plc_crate01" });

                    Frame(sc, 710, new Vector3(10f, 10f, 2.0f), Vector2.Zero, 0f, 0.016f);
                    Span<DbId> probeIds = stackalloc DbId[8];
                    Span<Vector4> probeReqs = stackalloc Vector4[8];
                    int np = PackBuoyancyProbes(probeIds, probeReqs);
                    float bigShipR = 0f, offsetX = 0f;
                    bool foundBig = false, foundOffset = false;
                    for (int pi = 0; pi < np; pi++)
                    {
                        if (probeIds[pi] == bigShip) { foundBig = true; bigShipR = probeReqs[pi].Z; }
                        if (probeIds[pi] == offsetBoat) { foundOffset = true; offsetX = probeReqs[pi].X; }
                    }
                    bool bdTracked = TryGetBuoyancyState(bdi, out _, out _, out _, out _, out bool bdProbe, out _);
                    bool btTracked = TryGetBuoyancyState(bti2, out _, out _, out _, out _, out _, out _);
                    bool stTracked = TryGetBuoyancyState(sti, out _, out _, out _, out _, out bool stProbe, out _);
                    check.Expect(foundBig && MathF.Abs(bigShipR - 6.0f) < 1e-3f,
                        $"large 12m static ship packs true half-extent radius 6.0m > 3.0m (found={foundBig}, r={bigShipR:F2})");
                    check.Expect(bdTracked && bdProbe && !btTracked,
                        $"border static placeable is tracked and probes while border tile is rejected (ship={bdProbe}, tile={btTracked})");
                    check.Expect(foundOffset && MathF.Abs(offsetX - 4.0f) < 1e-3f,
                        $"offset-pivot static placeable probes at AABB center inside water box (found={foundOffset}, x={offsetX:F2})");
                    check.Expect(stTracked && stProbe,
                        $"static placeable at lower Z=0.0 matches lower stacked water box (tracked={stTracked}, probe={stProbe})");

                    ReadOnlySpan<DbId> bsOnly = [bigShip];
                    ReadOnlySpan<Vector4> bsWave = [new Vector4(0.30f, 0.22f, -0.18f, 0.9f)];
                    ApplyBuoyancySamples(bsOnly, bsWave);
                    for (int f = 0; f < 60; f++)
                        Frame(sc, 711 + f, new Vector3(10f, 10f, 2.0f), Vector2.Zero, 0f, 0.016f);
                    bool bsOk = TryGetBuoyancyState(bsi, out float bsBob, out float bsTx, out float bsTy, out _, out _, out bool bsAct);
                    check.Expect(bsOk && bsAct && bsBob > 0.20f && (MathF.Abs(bsTx) > 0.02f || MathF.Abs(bsTy) > 0.02f),
                        $"large static ship bobs and tilts rigidly (bob={bsBob:F3}m, tilt=({bsTx:F3},{bsTy:F3}))");
                }
                else
                {
                    check.Expect(false, "allocated temporary SceneDb objects for static placeable buoyancy self-check");
                }
            }
            finally
            {
                SceneDb.SceneObjects[sci] = list;
                for (int i = 0; i < staticIdx.Length; i++)
                {
                    int oi = staticIdx[i];
                    SceneDb.ObjVisible[oi] = false;
                    SceneDb.ObjFlags[oi] = ObjFlag.None;
                    SceneDb.ObjKindOf[oi] = ObjKind.Free;
                    SceneDb.ObjScene[oi] = default;
                    SceneDb.ObjRunRoot[oi] = default;
                    SceneDb.HitObjClass[oi] = 0;
                }
                if (!stackedBoat.IsNull) SceneDb.Objects.Free(stackedBoat);
                if (!offsetBoat.IsNull) SceneDb.Objects.Free(offsetBoat);
                if (!borderTile.IsNull) SceneDb.Objects.Free(borderTile);
                if (!borderShip.IsNull) SceneDb.Objects.Free(borderShip);
                if (!bigShip.IsNull) SceneDb.Objects.Free(bigShip);
            }

            Reset();
            check.Expect(!HasAnyBob && BuoyancyCount == 0 && !IsObjectBobbing(swi) && _s.BuoyByModel.Count == 0 && !_s.BuoyTableOverrideForTest,
                "Reset() clears all buoyancy state and table override");
        }
        finally
        {
            Seam.MaterialParams.Forget(sunken);
            Seam.MaterialParams.Forget(bridge);
            Seam.MaterialParams.Forget(boat);
            Seam.MaterialParams.Forget(boulder);
            Seam.MaterialParams.Forget(swimmer);
            Reset();
            SceneDb.SceneObjects[sci] = prevList;
            SceneDb.SceneIsWorld[sci] = false;
            int[] cleanIdx = [swi, bli, bti, bri, ski];
            for (int i = 0; i < cleanIdx.Length; i++)
            {
                int oi = cleanIdx[i];
                SceneDb.ObjVisible[oi] = false;
                SceneDb.ObjFlags[oi] = ObjFlag.None;
                SceneDb.ObjKindOf[oi] = ObjKind.Free;
                SceneDb.ObjScene[oi] = default;
                SceneDb.ObjRunRoot[oi] = default;
                SceneDb.ObjPartFirst[oi] = 0;
                SceneDb.ObjPartCount[oi] = 0;
                SceneDb.HitObjClass[oi] = 0;
            }
            SceneDb.Objects.Free(sunken);
            SceneDb.Objects.Free(bridge);
            SceneDb.Objects.Free(boat);
            SceneDb.Objects.Free(boulder);
            SceneDb.Objects.Free(swimmer);
            SceneDb.Scenes.Free(sc);
        }

        // 4. Pin cx_flbob_cs shader contract.
        string bobCs = ShaderSource.Get(ShdBobCs + ".glsl");
        check.Expect(bobCs.Contains("CxFluidBobIn") && bobCs.Contains("CxFluidBobOut")
                  && bobCs.Contains("uFlOceanC0") && bobCs.Contains("uFlOceanC1")
                  && bobCs.Contains("uFlSim") && bobCs.Contains("uFlObstacle"),
            "cx_flbob_cs declares expected SSBOs and water/obstacle samplers");
    }

    private static void CheckWaterZones(Checker check)
    {
        bool wasEnabled = Water.Enabled.V;
        bool wasFluid = Water.Fluid.V;
        string wasArea = Water.Area.V;
        try
        {
            Reset();
            Water.Enabled.SetTransient(true);
            Water.Fluid.SetTransient(true);
            Water.Area.SetTransient("");

            byte[] water2da = Encoding.UTF8.GetBytes(
                "2DA V2.0\r\nDEFAULT: ****\r\n" +
                "   Area         X      Y      Z      Radius  Mode    FlowDeg  Speed  Turbulence  Foam  Buoyancy\r\n" +
                "0  ar_template  5.0    5.0    0.0    0       river   90       2.0    0.5         1.3   0.8\r\n" +
                "1  ar_template  25.0   5.0    0.0    4.0     calm    ****     ****   ****        ****  0\r\n" +
                "2  ar_template  5.0    5.0    5.0    ****    ocean   ****     ****   ****        ****  1.2\r\n" +
                "3  ar_template  50.0   5.0    0.0    0       optout  ****     ****   ****        ****  ****\r\n");

            check.Expect(LoadWaterTableForTest(water2da) == 4,
                "cx_water.2da loads all 4 zone rows");

            // Instanced area nw_1 sees no rows until water.area aliases it to ar_template.
            SetAreaForTest("nw_1");
            int verBefore = WaterTableVersion;
            FluidWaterBox[] boxes =
            [
                new FluidWaterBox { MinX = 0f,  MaxX = 10f, MinY = 0f, MaxY = 10f, WaterZ = 0f, FlowVx = 1f, FlowVy = 0f, FlowMode = 2 },
                new FluidWaterBox { MinX = 10f, MaxX = 20f, MinY = 0f, MaxY = 10f, WaterZ = 0f, FlowVx = 1f, FlowVy = 0f, FlowMode = 2 },
                new FluidWaterBox { MinX = 20f, MaxX = 30f, MinY = 0f, MaxY = 10f, WaterZ = 0f, FlowVx = 1.5f, FlowVy = 0.2f, FlowMode = 2 },
                new FluidWaterBox { MinX = 0f,  MaxX = 10f, MinY = 0f, MaxY = 10f, WaterZ = 5f, FlowVx = 0f, FlowVy = 0f, FlowMode = 0 },
                new FluidWaterBox { MinX = 45f, MaxX = 55f, MinY = 0f, MaxY = 10f, WaterZ = 0f, FlowVx = 0f, FlowVy = 0f, FlowMode = 0 },
            ];
            int[] claimed = new int[boxes.Length];
            CxFluidWaterZoneRow[] emptyRows = ResolveWaterBodies(boxes, claimed);
            check.Expect(emptyRows.Length == 0 && claimed[0] == -1 && EffectiveAreaResRef == "nw_1",
                "instanced area nw_1 has no rows before water.area alias");

            Water.Area.SetTransient("AR_TEMPLATE");
            SyncWaterTable();
            check.Expect(WaterTableVersion > verBefore && EffectiveAreaResRef == "ar_template",
                "water.area alias bumps WaterTableVersion and redirects effective area to ar_template");

            CxFluidWaterZoneRow[] activeRows = ResolveWaterBodies(boxes, claimed);
            check.Expect(activeRows.Length == 4
                      && claimed[0] == 0 && claimed[1] == 0 && claimed[2] == 1 && claimed[3] == 2 && claimed[4] == 3,
                "cx_water.2da claims connected body (0,1), splits box 2 via Radius=4, isolates stacked Z=5 (3), and opt-outs box 4");
            check.Expect(MathF.Abs(boxes[0].FlowVx) < 1e-3f && MathF.Abs(boxes[0].FlowVy - 2.0f) < 1e-3f
                      && boxes[0].HasZoneBuoyancy && boxes[0].ZoneBuoyancyMilli == 800u
                      && boxes[2].FlowMode == 1 && boxes[2].FlowVx == 0f && boxes[2].FlowVy == 0f
                      && boxes[2].HasZoneBuoyancy && boxes[2].ZoneBuoyancyMilli == 0u
                      && boxes[3].FlowMode == 3 && boxes[3].ZoneBuoyancyMilli == 1200u
                      && boxes[4].OptOut,
                "ResolveWaterBodies applies FlowDeg/Speed, zeros river flow on calm override, sets Buoyancy pins, and marks OptOut");

            // ApplyWaterRowToRun contracts: river row, calm override clearing MTR flow, opt-out flag.
            Vector4 rfRiver = new(1f, 0f, 0.5f, 0f), rtRiver = new(1f, 1f, 0f, 0f);
            Vector4 rm0 = WaterMatter;
            ApplyWaterRowToRun(in activeRows[0], ref rfRiver, ref rtRiver, ref rm0, out bool oo0);
            Vector4 rfCalm = new(1f, 0f, 1.5f, 0f), rtCalm = new(1f, 1f, 2f, 0f);
            Vector4 rm1 = WaterMatter;
            ApplyWaterRowToRun(in activeRows[1], ref rfCalm, ref rtCalm, ref rm1, out bool oo1);
            Vector4 rfOpt = Vector4.Zero, rtOpt = Vector4.Zero;
            Vector4 rm3 = WaterMatter;
            ApplyWaterRowToRun(in activeRows[3], ref rfOpt, ref rtOpt, ref rm3, out bool oo3);
            check.Expect(!oo0 && MathF.Abs(rfRiver.Y - 1f) < 1e-3f && MathF.Abs(rfRiver.Z - 2f) < 1e-3f && rfRiver.W == 2f && rtRiver.Z == 2f
                      && !oo1 && rfCalm == Vector4.Zero && rtCalm.Z == 1f
                      && oo3,
                "ApplyWaterRowToRun applies world-space flow, clears flow on calm override, and flags opt-out");

            // DescribeBodies reports all 3 connected bodies with area name and row indices.
            string desc = DescribeBodies();
            check.Expect(desc.Contains("area=ar_template") && desc.Contains("bodies=3")
                      && desc.Contains("row=0") && desc.Contains("row=2") && desc.Contains("mode=optout"),
                $"DescribeBodies summarizes area and bodies cleanly: {desc}");
        }
        finally
        {
            Water.Area.SetTransient(wasArea);
            Water.Enabled.SetTransient(wasEnabled);
            Water.Fluid.SetTransient(wasFluid);
            Reset();
        }
    }

    private static void CheckLargeQuadRefWaterZ(Checker check)
    {
        Water.Enabled.SetTransient(true);
        Water.Fluid.SetTransient(true);
        Reset();

        // Single 320m x 320m sea quad (center at (160,160)), elevated courtyard fountain at Z=12m,
        // and a closer opt-out pool at Z=20m that must be ignored.
        ReadOnlySpan<FluidWaterBox> boxes =
        [
            new FluidWaterBox { MinX = 0f, MaxX = 320f, MinY = 0f, MaxY = 320f, WaterZ = 0f },
            new FluidWaterBox { MinX = 20f, MaxX = 26f, MinY = 20f, MaxY = 26f, WaterZ = 12f },
            new FluidWaterBox { MinX = 48f, MaxX = 52f, MinY = 48f, MaxY = 52f, WaterZ = 20f, OptOut = true },
        ];
        SetWaterBoxes(boxes);

        // Player on promenade at (50, 50, 10): clamped dist to sea = 10m, fountain = 34m, sea center = 155m.
        UpdateReferenceWaterZ(new Vector3(50f, 50f, 10f), force: true);
        bool seaCap = TakeObstacleCapture(out _, out _, out _, out float seaZBot, out float seaZTop);
        check.Expect(MathF.Abs(ReferenceWaterZ - 0f) < 1e-4f
                  && seaCap
                  && MathF.Abs(seaZBot - (0f - ObsZBelowM)) < 1e-4f
                  && MathF.Abs(seaZTop - (0f + ObsZAboveM)) < 1e-4f,
            $"clamped AABB RefWaterZ picks 320m sea (0m) over closer-center fountain (12m) and opt-out (20m) (got {ReferenceWaterZ:F2}, z={seaZBot:F2}..{seaZTop:F2})");

        // Player walks right next to the upper fountain: switches to 12m and dirties obstacle capture.
        UpdateReferenceWaterZ(new Vector3(23f, 23f, 12.2f));
        bool fntCap = TakeObstacleCapture(out _, out _, out _, out float fntZBot, out float fntZTop);
        check.Expect(MathF.Abs(ReferenceWaterZ - 12f) < 1e-4f
                  && fntCap
                  && MathF.Abs(fntZBot - (12f - ObsZBelowM)) < 1e-4f
                  && MathF.Abs(fntZTop - (12f + ObsZAboveM)) < 1e-4f,
            $"live UpdateReferenceWaterZ switches to upper fountain (12m) and dirties capture (got {ReferenceWaterZ:F2}, z={fntZBot:F2}..{fntZTop:F2})");

        // Hysteresis: at (38.5, 23, 12), dist to sea = 12.0m and dist to fountain = 12.5m (< 1.5m margin).
        UpdateReferenceWaterZ(new Vector3(38.5f, 23f, 12f));
        check.Expect(MathF.Abs(ReferenceWaterZ - 12f) < 1e-4f
                  && !TakeObstacleCapture(out _, out _, out _, out _, out _),
            $"RefWaterZ hysteresis holds 12m tier within 1.5m switch margin without re-capturing (got {ReferenceWaterZ:F2})");

        // Moving clearly back to the sea promenade (sea=10m, fountain=34m) switches cleanly back to 0m.
        UpdateReferenceWaterZ(new Vector3(50f, 50f, 10f));
        check.Expect(MathF.Abs(ReferenceWaterZ - 0f) < 1e-4f
                  && TakeObstacleCapture(out _, out _, out _, out _, out _),
            $"UpdateReferenceWaterZ switches back to sea (0m) past hysteresis margin (got {ReferenceWaterZ:F2})");
    }

    /// <summary>The box grid answers what a walk over every box would, and the per-frame steps are handed only what
    /// stands in water. Oracle: boxes 10 m wide at hand-picked spots.</summary>
    private static void CheckWaterGrid(Checker check)
    {
        Water.Enabled.SetTransient(true);
        Water.Fluid.SetTransient(true);
        Reset();
        ReadOnlySpan<FluidWaterBox> boxes =
        [
            new FluidWaterBox { MinX = 0f, MaxX = 10f, MinY = 0f, MaxY = 10f, WaterZ = 1f },
            new FluidWaterBox { MinX = 200f, MaxX = 210f, MinY = 0f, MaxY = 10f, WaterZ = 2f },
            new FluidWaterBox { MinX = 200f, MaxX = 210f, MinY = 0f, MaxY = 10f, WaterZ = 7f },
        ];
        SetWaterBoxes(boxes);
        FluidWaterState s = _s;
        float ZAt(float x, float y) => SampleBuoyancyWaterBox(s, x, y, false, 0f, 0f, out float z, out _, out _, out _, out _) ? z : -1f;
        check.Expect(ZAt(5f, 5f) == 1f && ZAt(205f, 5f) == 7f && ZAt(100f, 5f) == -1f && ZAt(-50f, 5f) == -1f && ZAt(5f, 900f) == -1f,
            "a point finds its own water, the higher of two stacked surfaces, and none on dry ground or outside the grid");
        check.Expect(ZAt(10.1f, 5f) == 1f && ZAt(10.2f, 5f) == -1f && ZAt(210.1f, 10.1f) == 7f && ZAt(-0.1f, -0.1f) == 1f,
            "...with the 15 cm of padding a box always had, at the grid's own edges too");

        DbId sc = SceneDb.Scenes.Alloc();
        Span<DbId> ids = [SceneDb.Objects.Alloc(), SceneDb.Objects.Alloc(), SceneDb.Objects.Alloc()];
        DbList? prevList = SceneDb.SceneObjects[sc.Index];
        try
        {
            SceneDb.SceneIsWorld[sc.Index] = true;
            var list = new DbList();
            // over water by pivot, by box centre alone, and on dry ground between the two pools
            ReadOnlySpan<Vector2> pivot = [new(5f, 5f), new(190f, 5f), new(100f, 5f)];
            ReadOnlySpan<Vector2> centre = [new(5f, 5f), new(204f, 5f), new(100f, 5f)];
            for (int i = 0; i < ids.Length; i++)
            {
                int o = ids[i].Index;
                SceneDb.ObjKindOf[o] = ObjKind.Model;
                SceneDb.ObjVisible[o] = true;
                SceneDb.ObjAttachTo[o] = default;
                SceneDb.ObjWorld[o] = Matrix4x4.CreateTranslation(pivot[i].X, pivot[i].Y, 0f);
                SceneDb.HitObjBMin[o] = new Vector3(centre[i] - Vector2.One, 0f);
                SceneDb.HitObjBMax[o] = new Vector3(centre[i] + Vector2.One, 2f);
                list.Add(ids[i]);
            }
            SceneDb.SceneObjects[sc.Index] = list;
            GatherWaterCandidates(s, sc);
            check.Expect(s.Grid.CandCount == 2 && s.Grid.Cand[0] == ids[0] && s.Grid.Cand[1] == ids[1],
                $"only what stands over water, by pivot or by box centre, is stepped (got {s.Grid.CandCount} of 3)");
            SetWaterBoxes(default);
            GatherWaterCandidates(s, sc);
            check.Expect(s.Grid.CandCount == 0, "a dry area steps nothing");
        }
        finally
        {
            SceneDb.SceneObjects[sc.Index] = prevList;
            SceneDb.SceneIsWorld[sc.Index] = false;
            foreach (DbId id in ids)
            {
                SceneDb.ObjVisible[id.Index] = false;
                SceneDb.ObjKindOf[id.Index] = ObjKind.Free;
                SceneDb.Objects.Free(id);
            }
            SceneDb.Scenes.Free(sc);
            Reset();
        }
    }

    private static byte SliceCell(byte[] mask, int x, int y, int width) => mask.AsSpan(y * width, width)[x];

    private static float EdgeLen(CxFluidWaterVert a, CxFluidWaterVert b)
    {
        float dx = b.Px - a.Px;
        float dy = b.Py - a.Py;
        float dz = b.Pz - a.Pz;
        return MathF.Sqrt(dx * dx + dy * dy + dz * dz);
    }
}
