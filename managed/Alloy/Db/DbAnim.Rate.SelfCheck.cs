using System;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>The rate band's own property: the ladder and its hysteresis. A band chosen wrongly reads in a
/// session as something else entirely -- a creature at arm's length animating at a quarter rate, or a cloak
/// going rigid in the middle of the screen -- and neither leaves a log line.</summary>
public static unsafe partial class DbAnim
{
    /// <summary>Oracle: the ladder in <see cref="ChooseRateBand"/>'s remarks, transcribed by hand -- band 0
    /// inside <c>near</c>, 1 between it and <c>far</c>, 2 beyond, one band per call, and an edge crossed only
    /// once the distance clears it by the 15% hysteresis this layer declares.</summary>
    private static void RateBandChoice(Checker check)
    {
        const float near = 30f, far = 60f, veryFar = 90f, h = 0.15f;
        check.Expect(ChooseRateBand(1f, near, far, 0) == 0, "inside the detail distance an object is band 0: full rate");
        check.Expect(ChooseRateBand(45f, near, far, 0) == 1, "past the detail distance, band 0 rises one");
        check.Expect(ChooseRateBand(45f, near, far, 1) == 1, "...and holds there");
        check.Expect(ChooseRateBand(200f, near, far, 1) == 2, "past twice it, band 1 rises");
        check.Expect(ChooseRateBand(200f, near, far, 0) == 1, "...one band at a time, never two");
        check.Expect(ChooseRateBand(45f, near, far, 2) == 1, "back inside the middle band, band 2 falls one");
        check.Expect(ChooseRateBand(1f, near, far, 1) == 0, "back inside the detail distance, band 1 falls");
        check.Expect(ChooseRateBand(near * 1.02f, near, far, 0) == 0,
                     "a distance just past the near edge does not change band: that is the pop");
        check.Expect(ChooseRateBand(near * (1f + h) * 1.01f, near, far, 0) == 1, "...and one past the widened edge does");
        check.Expect(ChooseRateBand(near * 0.98f, near, far, 1) == 1, "coming back, band 1 holds just inside the edge");
        check.Expect(ChooseRateBand(near / (1f + h) * 0.99f, near, far, 1) == 0, "...and falls past it");
        check.Expect(ChooseRateBand(200f, 0f, 0f, 2) == 0,
                     "a zero detail distance is the knob off: every object reads band 0 whatever it held");
        check.Expect(ChooseRateBand(-1f, near, far, 2) == 0, "a negative distance (no sphere measured) reads band 0");
        check.Expect(ChooseRateBand(200f, near, near, 0) == 0, "a far edge that is not past the near one stands the ladder down");

        // Adaptive crowd tightening and 4-band (1/8) ladder.
        check.Expect(ChooseCrowdScale(0) == 1f && ChooseCrowdScale(CrowdSoftStart) == 1f,
                     "small scenes keep full animation detail distance");
        float midScale = ChooseCrowdScale((CrowdSoftStart + CrowdFullAt) / 2);
        check.Expect(MathF.Abs(midScale - (1f + CrowdMinScale) * 0.5f) < 1e-4f,
                     "crowd distance scaling interpolates linearly across the crowd ramp");
        check.Expect(MathF.Abs(ChooseCrowdScale(CrowdFullAt) - CrowdMinScale) < 1e-4f
                     && MathF.Abs(ChooseCrowdScale(100) - CrowdMinScale) < 1e-4f,
                     "dense crowds clamp cleanly at the minimum crowd distance scale");

        check.Expect(ChooseRateBand4(1f, near, far, veryFar, 0) == 0, "band 4: inside near is 1/1");
        check.Expect(ChooseRateBand4(45f, near, far, veryFar, 0) == 1, "band 4: past near rises to 1/2");
        check.Expect(ChooseRateBand4(75f, near, far, veryFar, 1) == 2, "band 4: past far rises to 1/4");
        check.Expect(ChooseRateBand4(120f, near, far, veryFar, 2) == 3, "band 4: past veryFar rises to 1/8");
        check.Expect(ChooseRateBand4(120f, near, far, veryFar, 0) == 1
                     && ChooseRateBand4(1f, near, far, veryFar, 3) == 2,
                     "band 4: transitions step by at most one band per call");
        check.Expect(ChooseRateBand4(veryFar * 1.02f, near, far, veryFar, 2) == 2
                     && ChooseRateBand4(veryFar * (1f + h) * 1.01f, near, far, veryFar, 2) == 3,
                     "band 4: rising into 1/8 respects 15% hysteresis");
        check.Expect(ChooseRateBand4(veryFar * 0.98f, near, far, veryFar, 3) == 3
                     && ChooseRateBand4(veryFar / (1f + h) * 0.99f, near, far, veryFar, 3) == 2,
                     "band 4: falling out of 1/8 respects 15% hysteresis");
        check.Expect(ChooseRateBand4(200f, near, far, far, 3) == 0
                     && ChooseRateBand4(200f, 0f, 0f, 0f, 3) == 0,
                     "band 4: invalid edges stand down to band 0");

        RateRankBudget(check);
    }

    /// <summary>Verifies closest-N rank cutoffs, squared-distance hysteresis, distance+rank combination,
    /// non-creature/PC exemptions, and <c>alloy.animdist 0</c> stand-down.</summary>
    private static void RateRankBudget(Checker check)
    {
        const float near = 30f, far = 60f, veryFar = 90f;

        // Under or at the 1/1 budget: no rank throttling.
        ComputeRankCutoffs(Span<float>.Empty, out float r1, out float r2, out float r4);
        check.Expect(float.IsPositiveInfinity(r1) && float.IsPositiveInfinity(r2) && float.IsPositiveInfinity(r4),
                     "rank cutoffs: empty crowd leaves all cutoffs infinite");

        Span<float> exact12 = stackalloc float[RankBand1Max];
        for (int i = 0; i < exact12.Length; i++) exact12[i] = (i + 1) * (i + 1);
        ComputeRankCutoffs(exact12, out r1, out r2, out r4);
        check.Expect(float.IsPositiveInfinity(r1) && float.IsPositiveInfinity(r2) && float.IsPositiveInfinity(r4),
                     "rank cutoffs: exact 1/1 budget leaves all cutoffs infinite");

        // Medium crowd (20): only 1/1 -> 1/2 cutoff activates.
        Span<float> med20 = stackalloc float[20];
        for (int i = 0; i < med20.Length; i++)
        {
            int p = (i * 7 + 3) % 20;
            float d = 1f + p * 0.5f;
            med20[i] = d * d;
        }
        ComputeRankCutoffs(med20, out r1, out r2, out r4);
        float exp12 = 1f + (RankBand1Max - 1) * 0.5f;
        check.Expect(MathF.Abs(r1 - exp12 * exp12) < 1e-4f
                     && float.IsPositiveInfinity(r2) && float.IsPositiveInfinity(r4),
                     "rank cutoffs: 20-creature crowd activates only the 1/1 -> 1/2 threshold");

        // Dense 65-creature crowd all within 10 m (distance alone would leave every creature at 1/1).
        Span<float> dense65 = stackalloc float[65];
        for (int i = 0; i < dense65.Length; i++)
        {
            int p = (i * 29 + 5) % 65;
            float d = 0.5f + p * 0.14f; // 0.50 m .. 9.46 m
            dense65[i] = d * d;
        }
        ComputeRankCutoffs(dense65, out r1, out r2, out r4);
        float d12 = 0.5f + (RankBand1Max - 1) * 0.14f;
        float d28 = 0.5f + (RankBand2Max - 1) * 0.14f;
        float d48 = 0.5f + (RankBand4Max - 1) * 0.14f;
        check.Expect(MathF.Abs(r1 - d12 * d12) < 1e-3f
                     && MathF.Abs(r2 - d28 * d28) < 1e-3f
                     && MathF.Abs(r4 - d48 * d48) < 1e-3f
                     && r4 < 100f,
                     "rank cutoffs: dense 65-creature crowd within 10 m latches 12th, 28th, and 48th thresholds");

        // Hysteresis and single-step ladder on ChooseRankBand.
        check.Expect(ChooseRankBand(r1 * 0.5f, r1, r2, r4, 0) == 0, "rank band: inside rank 12 stays 1/1");
        check.Expect(ChooseRankBand(r1 * 1.05f, r1, r2, r4, 0) == 0,
                     "rank band: just past rank 12 holds at 1/1 inside hysteresis");
        check.Expect(ChooseRankBand(r1 * 1.35f, r1, r2, r4, 0) == 1,
                     "rank band: clearing squared hysteresis rises 1/1 -> 1/2");
        check.Expect(ChooseRankBand(r1 * 0.95f, r1, r2, r4, 1) == 1
                     && ChooseRankBand(r1 / 1.35f, r1, r2, r4, 1) == 0,
                     "rank band: falling 1/2 -> 1/1 respects squared hysteresis");
        check.Expect(ChooseRankBand(r2 * 1.35f, r1, r2, r4, 1) == 2
                     && ChooseRankBand(r4 * 1.35f, r1, r2, r4, 2) == 3,
                     "rank band: rises cleanly into 1/4 and 1/8");
        check.Expect(ChooseRankBand(r4 * 2f, r1, r2, r4, 0) == 1
                     && ChooseRankBand(0f, r1, r2, r4, 3) == 2,
                     "rank band: transitions step by at most one band per pass");
        check.Expect(ChooseRankBand(r1 * 1.5f, r1, r1, r4, 0) == 1,
                     "rank band: tied cutoffs still throttle instead of standing down");

        // Combined distance + rank ladder, exemptions, and animdist == 0 bypass.
        check.Expect(ChooseEffectiveRateBand(5f, near, far, veryFar, r4 * 2f, r1, r2, r4,
                                             isCreature: true, isPlayer: false, cur: 2) == 3,
                     "effective band: dense near crowd creature takes stricter rank band (1/8) despite dist < near");
        check.Expect(ChooseEffectiveRateBand(75f, near, far, veryFar, 1f,
                                             float.PositiveInfinity, float.PositiveInfinity, float.PositiveInfinity,
                                             isCreature: true, isPlayer: false, cur: 1) == 2,
                     "effective band: far creature in small crowd still takes distance band");
        check.Expect(ChooseEffectiveRateBand(5f, near, far, veryFar, r4 * 2f, r1, r2, r4,
                                             isCreature: false, isPlayer: false, cur: 0) == 0,
                     "effective band: non-creature world objects ignore creature rank cutoffs");
        check.Expect(ChooseEffectiveRateBand(120f, near, far, veryFar, r4 * 2f, r1, r2, r4,
                                             isCreature: true, isPlayer: true, cur: 3) == 0,
                     "effective band: PC is always exempt (band 0) regardless of crowd or distance");
        check.Expect(ChooseEffectiveRateBand(5f, 0f, 0f, 0f, r4 * 2f, r1, r2, r4,
                                             isCreature: true, isPlayer: false, cur: 3) == 0,
                     "effective band: alloy.animdist 0 disables both distance and rank throttling");
    }
}
