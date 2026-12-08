using System;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// E25, E27 and E30 as regression checks: a still view already held under FSR 3.1 and a passing glow left no smear when they
/// were written, and E27, the golden's positive control, holds once the golden exists, so none could go red first. With them,
/// the same two under TAA and with the game's post-effects off. Oracle: the same view under SMAA, which draws no jitter.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>How many more pixels of a kind may flicker between two frames than flicker under SMAA.</summary>
    private const int StillTol = 0;

    /// <summary>Two 8-bit levels of mean difference along the fireball's trail, past what SMAA leaves there.</summary>
    private const float StillTrailTol = 2f;

    /// <summary>The fireball's step, in display pixels a frame, once the history settled.</summary>
    private const float StillFireStep = 3f;

    private static void StillFrameSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        StillRun? smaa = StillDraw(vk, check, log, Post.AaSmaa, 1f);
        StillRun? fsr = StillDraw(vk, check, log, Post.AaFsr, 0.9f);
        StillRun? raw = StillDraw(vk, check, log, Post.AaFsr, 0.9f, rawSparks: true);
        if (smaa == null || fsr == null || raw == null) return;
        log.Info($"GpuGolden: still frame, pixels flickering between two frames under SMAA: {StillSteps(smaa)}");
        log.Info($"GpuGolden: still frame, under FSR: {StillSteps(fsr)}");
        log.Info($"GpuGolden: still frame, under FSR with the sparks laid over unresolved: {StillSteps(raw)}");
        string fsrBad = StillVerdict(fsr, smaa, StillTol), rawBad = StillVerdict(raw, smaa, StillTol);
        // Given a still view holding a wall, grass, a fireball's glow, a shower of sparks, the sky, an outlined creature and a refracting glass panel, under FSR 3.1 at render scale 0.9, with the camera still
        // When the self-checks draw it through every jitter phase
        // Then each frame draws the same pixels as the frame before it, as it does with SMAA
        check.Expect(fsrBad.Length == 0, $"E25: under FSR 3.1 every kind holds still as it does with SMAA ({(fsrBad.Length == 0 ? "it does" : fsrBad)})");
        // Given the same still view under FSR, with one kind of content joining the frame without its jitter undone
        // When the self-checks run
        // Then they fail, and the failure names that kind of content
        check.Expect(rawBad.StartsWith(StillNames[(int)StillKind.Sparks], StringComparison.Ordinal) && !rawBad.Contains(';'),
                     $"E27: sparks laid over with their jitter fail the check, and the failure names them alone ({(rawBad.Length == 0 ? "it passed" : rawBad)})");

        StillRun? fsrMoving = StillDraw(vk, check, log, Post.AaFsr, 0.9f, fireStep: StillFireStep);
        StillRun? fsrBare = StillDraw(vk, check, log, Post.AaFsr, 0.9f, fireStep: float.NaN);
        StillRun? smaaMoving = StillDraw(vk, check, log, Post.AaSmaa, 1f, fireStep: StillFireStep);
        StillRun? smaaBare = StillDraw(vk, check, log, Post.AaSmaa, 1f, fireStep: float.NaN);
        if (fsrMoving == null || fsrBare == null || smaaMoving == null || smaaBare == null) return;
        float fsrTrail = StillTrail(fsrMoving, fsrBare), smaaTrail = StillTrail(smaaMoving, smaaBare);
        log.Info(FormattableString.Invariant($"GpuGolden: still frame, the fireball's trail differs from the bare wall by {fsrTrail:F2} levels under FSR, {smaaTrail:F2} under SMAA"));
        // Given a fireball crossing a still wall under FSR 3.1, with the camera still
        // When it passes
        // Then the wall behind it shows no smear, as it does with SMAA
        check.Expect(fsrTrail <= smaaTrail + StillTrailTol,
                     FormattableString.Invariant($"E30: the wall behind a passing fireball shows {fsrTrail:F2} levels of smear under FSR 3.1, against {smaaTrail:F2} under SMAA (at most {StillTrailTol} more)"));

        StillRun? taaMoving = StillDraw(vk, check, log, Post.AaFsr, StillTaaScale, fireStep: StillFireStep);
        StillRun? taaBare = StillDraw(vk, check, log, Post.AaFsr, StillTaaScale, fireStep: float.NaN);
        if (taaMoving == null || taaBare == null) return;
        float taaTrail = StillTrail(taaMoving, taaBare);
        check.Expect(taaTrail <= smaaTrail + StillTrailTol,
                     FormattableString.Invariant($"the wall behind a passing fireball shows {taaTrail:F2} levels of smear under TAA, against {smaaTrail:F2} under SMAA (at most {StillTrailTol} more)"));

        bool keepStack = Post.Stack.V;
        Post.Stack.V = false;
        StillRun? bare;
        try { bare = StillDraw(vk, check, log, Post.AaFsr, StillTaaScale); }
        finally { Post.Stack.V = keepStack; }
        if (bare == null) return;
        log.Info($"GpuGolden: still frame, at TAA's settings with the game's post-effects off: {StillSteps(bare)}");
        string bareBad = StillVerdict(bare, smaa, StillTol);
        check.Expect(bareBad.Length == 0, $"with the game's post-effects off at TAA's settings, every kind holds still as it does with SMAA ({(bareBad.Length == 0 ? "it does" : bareBad)})");

        // Thunderstorm sky cloud stage (cx_stormsky_f, mode 0): steady brooding clouds unprojected through the jittered
        // projection must hold still under FSR 3.1 and TAA with no flicker beyond SMAA, and must not disturb foreground classes.
        StillRun? stormSmaa = StillDraw(vk, check, log, Post.AaSmaa, 1f, stormSky: true);
        StillRun? stormFsr = StillDraw(vk, check, log, Post.AaFsr, 0.9f, stormSky: true);
        StillRun? stormTaa = StillDraw(vk, check, log, Post.AaFsr, StillTaaScale, stormSky: true);
        if (stormSmaa == null || stormFsr == null || stormTaa == null) return;
        string stormFsrBad = StillVerdict(stormFsr, stormSmaa, StillTol);
        string stormTaaBad = StillVerdict(stormTaa, stormSmaa, StillTol);
        check.Expect(stormFsrBad.Length == 0,
                     $"storm sky clouds hold still under FSR 3.1 as they do with SMAA ({(stormFsrBad.Length == 0 ? "they do" : stormFsrBad)})");
        check.Expect(stormTaaBad.Length == 0,
                     $"storm sky clouds hold still under TAA as they do with SMAA ({(stormTaaBad.Length == 0 ? "they do" : stormTaaBad)})");
    }

    /// <summary>The mean difference between two runs' last frames along the fireball's trail: the wall it crossed, behind it.</summary>
    private static float StillTrail(StillRun moved, StillRun bare)
    {
        float sum = 0f;
        int count = 0;
        for (int y = 88; y < 112; y++)
            for (int x = 48; x < 104; x++)
            {
                int at = y * StillDw + x;
                sum += SkyMax(moved.Last[at] - bare.Last[at]);
                count++;
            }
        return sum / count;
    }
}
