using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using CX.Alloy.Db;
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
        bool wasFluid = Water.Fluid.V;
        string wasQuality = Water.FluidQuality.V;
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
            CheckKnobsAndQuality(check);
            CheckSnappingFftAndSubsteps(check);
            CheckMoversAndSceneReset(check);
            CheckSubdivision(check);
        }
        finally
        {
            Water.Enabled.SetTransient(wasEnabled);
            Water.Fluid.SetTransient(wasFluid);
            Water.FluidQuality.SetTransient(wasQuality);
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

        Water.Enabled.SetTransient(true);
        Water.Fluid.SetTransient(false);
        check.Expect(!Active && !SplashesActive, "Active and SplashesActive are false while water.fluid is off");
        Water.Fluid.SetTransient(true);
        Water.Splashes.SetTransient(true);
        check.Expect(Active && SplashesActive, "Active and SplashesActive turn on live");
        Water.Splashes.SetTransient(false);
        check.Expect(Active && !SplashesActive, "water.splashes toggles live independently");
        Water.Enabled.SetTransient(false);
        check.Expect(!Active && !SplashesActive, "master water.enabled off stands fluid down");
        Water.Enabled.SetTransient(true);
        Water.Splashes.SetTransient(true);

        Reset();
        Water.FluidQuality.SetTransient("Low");
        QualitySpec(out int lg, out float ls, out int lsub, out int lcap);
        check.Expect(QualityTier == 0 && lg == 128 && ls == 32f && lsub == 1 && lcap == 2048
                  && MathF.Abs(MaxEdgeMeters - 0.75f) < 1e-4f,
            $"Low quality spec is 128/32/1/2048/edge 0.75m (got {lg}/{ls}/{lsub}/{lcap}/edge {MaxEdgeMeters:F2}m)");

        Water.FluidQuality.SetTransient("Medium");
        QualitySpec(out int mg, out float ms, out int msub, out int mcap);
        check.Expect(QualityTier == 1 && mg == 256 && ms == 32f && msub == 2 && mcap == 4096
                  && MathF.Abs(MaxEdgeMeters - 0.50f) < 1e-4f,
            $"Medium quality spec is 256/32/2/4096/edge 0.50m (got {mg}/{ms}/{msub}/{mcap}/edge {MaxEdgeMeters:F2}m)");

        Water.FluidQuality.SetTransient("High");
        QualitySpec(out int hg, out float hs, out int hsub, out int hcap);
        check.Expect(QualityTier == 2 && hg == 256 && hs == 64f && hsub == 2 && hcap == 8192
                  && MathF.Abs(MaxEdgeMeters - 0.38f) < 1e-4f,
            $"High quality spec is 256/64/2/8192/edge 0.38m (got {hg}/{hs}/{hsub}/{hcap}/edge {MaxEdgeMeters:F2}m)");
        check.Expect(Describe().Contains("FFT 256x256", StringComparison.Ordinal),
            $"Describe reports dual-cascade FFT dimensions (got {Describe()})");
    }

    private static void CheckSnappingFftAndSubsteps(Checker check)
    {
        Water.Enabled.SetTransient(true);
        Water.Fluid.SetTransient(true);
        Water.FluidQuality.SetTransient("Medium"); // 256 over 32m => cellSize = 0.125m, snapCells = 16, snapWorld = 2.0m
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
                  && MathF.Abs(oSpan - 32f) < 1e-4f
                  && MathF.Abs(zBot - (1.75f - ObsZBelowM)) < 1e-4f
                  && MathF.Abs(zTop - (1.75f + ObsZAboveM)) < 1e-4f,
            $"initial reset triggers obstacle capture over 32m span and [-6,+10]m Z window (got span={oSpan}, z={zBot}..{zTop})");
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

        // Moving +2.0 m in X crosses exactly one snap cell (+16 integer texels on Medium) and dirties obstacle capture.
        Frame(scene, 4, basePos + new Vector3(2.0f, 0.3f, 0f), new Vector2(1f, 0f), 0f, 0.05f);
        PackBlock(out FluidBlock bSnap0, 0, consumeReset: false);
        PackBlock(out FluidBlock bSnap1, 1, consumeReset: true);
        check.Expect(bSnap0.Shift.X == 16f && bSnap0.Shift.Y == 0f
                  && (bSnap0.Counts.Z & FlagReset) == 0
                  && bSnap1.Shift.X == 0f && bSnap1.Shift.Y == 0f
                  && !TakeFftInitDirty()
                  && TakeObstacleCapture(out _, out _, out _, out _, out _)
                  && !TakeObstacleCapture(out _, out _, out _, out _, out _),
            $"2m move shifts exactly +16 texels on substep 0 ({bSnap0.Shift.X},{bSnap0.Shift.Y}), 0 on substep 1, and triggers obstacle capture");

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

        // Teleporting past half the world span (> 16 m on Medium) triggers FlagReset, zeroes Shift, and dirties obstacle capture.
        Frame(scene, 7, basePos + new Vector3(24f, 0f, 0f), new Vector2(0f, 2f), 0f, FixedDt);
        PackBlock(out FluidBlock bJump, 0, consumeReset: true);
        check.Expect((bJump.Counts.Z & FlagReset) != 0 && bJump.Shift.X == 0f && bJump.Shift.Y == 0f
                  && TakeObstacleCapture(out _, out _, out _, out _, out _),
            "teleport past half span sets FlagReset, zeroes Shift, and triggers obstacle capture");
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

        Frame(sceneA, 10, new Vector3(10f, 10f, 0f), Vector2.Zero, 0f, FixedDt);
        _ = TakeFftInitDirty();
        PackBlock(out _, 0, consumeReset: true);

        // Moving player + an external walker wake should populate 2 movers.
        WorldImpulses.WalkerWake(new Vector3(15f, 10f, 0f), new Vector3(16f, 10f, 0f));
        Frame(sceneA, 11, new Vector3(10.5f, 10f, 0f), Vector2.UnitY, 0.5f, 0.05f);
        PackBlock(out FluidBlock bMove, 0, consumeReset: true);
        check.Expect(PendingSubsteps == 2 && bMove.Counts.X == 2 && bMove.MoverVel[0].X > 0.5f && bMove.Time.W == 0.5f,
            $"High caps at 2 substeps and packs player + wake movers (substeps={PendingSubsteps}, movers={bMove.Counts.X})");

        // Scene change resets sim state, marks FFT init + obstacle capture dirty, and forces a reset substep even with dt=0.
        Frame(sceneB, 12, new Vector3(10.5f, 10f, 0f), Vector2.Zero, 0f, 0f);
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
        int written = RustHost.FluidWaterSubdivide(quadVerts, 8, 4, quadIdx, 1f, maxEdge, 7f, outVerts);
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

    private static float EdgeLen(CxFluidWaterVert a, CxFluidWaterVert b)
    {
        float dx = b.Px - a.Px;
        float dy = b.Py - a.Py;
        float dz = b.Pz - a.Pz;
        return MathF.Sqrt(dx * dx + dy * dy + dz * dz);
    }
}
