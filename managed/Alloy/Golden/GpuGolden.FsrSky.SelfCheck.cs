using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// Regression checks beside the FSR sky golden: E16, which held before FSR's sky coverage, open sky through FSR 3.1
/// keeping the shade SMAA gives it, and the same over a coverage history of NaN; E17, E19 and E20, which held when written; E21, which failed before the coverage history was held to this frame's neighbourhood. Oracle:
/// the same scene supersampled 4x4 through the resolve and averaged, pinned to the sky's colour encoded by hand, and in the fog
/// the same scene through FSR against a clear sky as bright as the fogged one.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>One 8-bit level: what open sky may differ from the reference by.</summary>
    private const float SkyOpenTol = 1f;

    /// <summary>The fixture's sky, 0.20 0.22 0.17, at gamma 2.2 in 8-bit levels: what raw open sky must come out as.</summary>
    /// <summary>A slow turn: the scene slides this many display pixels a frame.</summary>
    private const float SkyTurn = 0.37f;

    /// <summary>A figure's walk: the mast's edge crosses this many display pixels of still sky a frame.</summary>
    private const float SkyWalk = 2f;

    /// <summary>How far either side of a turning rope a dark trail is looked for, in display pixels.</summary>
    private const float SkyTrail = 4f;

    /// <summary>A pixel of open sky, row 90 and column 175 of the display.</summary>
    private const int SkyOpenAt = 90 * SkyDw + 175;

    private static readonly System.Numerics.Vector3 SkyOpenLevels = new(122.7f, 128.1f, 113.9f);

    private static void FsrSkyRegressionSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        SkyRun? r = SkyRunScene(vk, check, log, fog: false, dome: true);
        check.Expect(r != null, "FSR sky: the golden's run was refused (logged above)");
        if (r == null) return;
        (_, float worst, _, _) = SkyAgainstTruth(r, SkyInOpen);
        System.Numerics.Vector3 open = r.Truth[SkyOpenAt];
        check.Expect(SkyMax(open - SkyOpenLevels) <= SkyOpenTol,
            $"FSR sky: the reference's open sky is {open} levels, not the sky's own {SkyOpenLevels}");
        // Given FSR 3.1 at render scale 0.9
        // When a stretch of sky has nothing in front of it
        // Then that sky is the shade SMAA draws it
        check.Expect(worst <= SkyOpenTol, $"E16: open sky differs from the reference by up to {worst:F1} levels (at most {SkyOpenTol})");

        // a coverage image no frame has written yet can hold anything, NaN included; a fresh start must not read it
        SkyRun? g = SkyRunScene(vk, check, log, fog: false, dome: true, seed: Half.NaN);
        check.Expect(g != null, "FSR sky: the run over a garbage history was refused (logged above)");
        if (g == null) return;
        (_, float gWorst, _, _) = SkyAgainstTruth(g, SkyInOpen);
        check.Expect(gWorst <= SkyOpenTol,
            $"FSR sky: over a coverage history of NaN, open sky differs from the reference by up to {gWorst:F1} levels (at most {SkyOpenTol})");

        const float moved = (SkyFrames - 1) * SkyTurn;
        Func<int, int, bool> trail = (x, y) => y >= 25 && y <= 155 && SkyRopeDist(x + 0.5f + moved, y + 0.5f) <= SkyTrail;
        SkyRun? t = SkyRunScene(vk, check, log, fog: false, dome: true, pan: SkyTurn);
        SkyRun? bare = SkyRunScene(vk, check, log, fog: false, dome: false, pan: SkyTurn);
        check.Expect(t != null && bare != null, "FSR sky: a turning run was refused (logged above)");
        if (t == null || bare == null) return;
        float tDarker = SkyWorstDarker(t, trail), bareDarker = SkyWorstDarker(bare, trail);
        log.Info($"GpuGolden: FSR sky turning under a dome, at most {tDarker:F1} levels darker than the reference, with no dome {bareDarker:F1}");
        // Given FSR 3.1 at render scale 0.9
        // When the camera turns slowly past ship rigging against the sky dome
        // Then the rigging leaves no darker trail than FSR leaves where no dome is drawn
        check.Expect(tDarker <= bareDarker + SkyOpenTol,
            $"E19: turning under a dome, a pixel draws up to {tDarker:F1} levels darker than the reference, with no dome {bareDarker:F1} (at most {SkyOpenTol} more)");

        Func<int, int, bool> uncovered = (x, y) => x >= 230 && x <= 300 && y >= 10 && y <= 150;
        SkyRun? w = SkyRunScene(vk, check, log, fog: false, dome: true, pan: -SkyWalk);
        SkyRun? wBare = SkyRunScene(vk, check, log, fog: false, dome: false, pan: -SkyWalk);
        check.Expect(w != null && wBare != null, "FSR sky: a walking run was refused (logged above)");
        if (w == null || wBare == null) return;
        (_, float wWorst, _, _) = SkyAgainstTruth(w, uncovered);
        (_, float wBareWorst, _, _) = SkyAgainstTruth(wBare, uncovered);
        log.Info($"GpuGolden: FSR sky behind a walking figure differs from the reference by up to {wWorst:F1} levels, with no dome {wBareWorst:F1}");
        // Given FSR 3.1 at render scale 0.9 and a sky dome
        // When a creature walks across the sky, uncovering it as it goes
        // Then the sky it leaves is the sky's own shade, as close as FSR comes where no dome is drawn
        check.Expect(wWorst <= wBareWorst + SkyOpenTol,
            $"E21: behind a walking figure the sky differs from the reference by up to {wWorst:F1} levels, with no dome {wBareWorst:F1} (at most {SkyOpenTol} more)");

        SkyRun? fs = SkyRunScene(vk, check, log, fog: true, dome: false, truth: false);
        SkyRun? ps = SkyRunScene(vk, check, log, fog: false, dome: false, truth: false, sky: SkyFogged);
        SkyRun? ft = SkyRunScene(vk, check, log, fog: true, dome: false, pan: SkyTurn);
        SkyRun? pt = SkyRunScene(vk, check, log, fog: false, dome: false, pan: SkyTurn, sky: SkyFogged);
        check.Expect(fs != null && ps != null && ft != null && pt != null, "FSR sky: a fogged run or its clear-sky partner was refused (logged above)");
        if (fs == null || ps == null || ft == null || pt == null) return;
        float fogStep = SkyWorstStep(fs, SkyInRope), plainStep = SkyWorstStep(ps, SkyInRope);
        float fogDarker = SkyWorstDarker(ft, trail), plainDarker = SkyWorstDarker(pt, trail);
        log.Info($"GpuGolden: FSR sky in the fog against a clear sky that bright, rope steps {fogStep:F1} against {plainStep:F1}, "
               + $"turning at most {fogDarker:F1} darker against {plainDarker:F1}");
        // Given FSR 3.1 at render scale 0.9, the volumetric fog on and an area with no sky dome
        // When a thin far object stands against the fogged distance
        // Then it keeps its shade from frame to frame, as still as FSR holds it against a clear sky that bright
        check.Expect(fogStep <= plainStep + SkyOpenTol,
            $"E17: in the fog a still rope changes by up to {fogStep:F1} levels between frames, against a clear sky that bright {plainStep:F1} (at most {SkyOpenTol} more)");

        // Given FSR 3.1 at render scale 0.9, the volumetric fog on and an area with no sky dome
        // When the camera turns slowly past a thin far object against the fogged distance
        // Then it leaves no darker trail than FSR leaves against a clear sky that bright
        check.Expect(fogDarker <= plainDarker + SkyOpenTol,
            $"E20: turning in the fog, a pixel draws up to {fogDarker:F1} levels darker than the reference, against a clear sky that bright {plainDarker:F1} (at most {SkyOpenTol} more)");
    }
}
