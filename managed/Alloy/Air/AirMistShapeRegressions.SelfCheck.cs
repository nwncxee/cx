using System;
using System.Collections.Generic;
using System.Numerics;
using CX.Framework;
using static CX.Alloy.AirDustMarch;
using static CX.Alloy.AirFixture;
using static CX.Alloy.MistFixture;

namespace CX.Alloy;

/// <summary>Where the air ends at a drop in the floor, through the stage's march over the field the air uploads.
/// Oracle: what the live client showed, the mist cut off in a straight line half a column short of a ledge.</summary>
internal static class AirMistShapeRegressions
{
    /// <summary>The ledge's edge, the ground 3 m below it, and the step the mist is read along toward the edge, metres.</summary>
    private const float Ledge = 4f, Below = -3f, Toward = 0.05f;

    /// <summary>The narrowest and widest the mist may take to thin from 90% to 10% toward the ledge, and the least the
    /// place it is half gone may wander along the ledge, metres.</summary>
    private const float Narrowest = 1f, Widest = 2f, Ragged = 0.1f;

    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AirMistShapeRegressions.SelfCheck");
        using var switches = AirFixture.Switches.Force();
        LedgeFades(check);
        log.Info(check.Ok ? "AirMistShapeRegressions.SelfCheck: passed" : "AirMistShapeRegressions.SelfCheck: FAILED");
        return check.Ok;
    }

    // Given night mist over a quay's water that ends in a ledge 3 m over the ground at x = 4
    // When the eye looks along the ledge
    // Then the mist thins out over 1 to 2 m before the ledge, and where it is half gone wanders along the ledge: no
    // straight cut half a column short of it.
    private static void LedgeFades(Checker check)
    {
        List<Tile> tiles = Ground(40f, 1f, (_, _) => Below, (_, _) => Stone);
        Deck(tiles, -40f, -40f, Ledge, 40f, 0f, MistFixture.Water);
        Enter(WetMeadow, tiles, 0f, true);
        Go(Gather, Vector2.Zero);
        Field f = AirMistShapeApprovedExamples.Packed(0f);
        float narrow = float.MaxValue, wide = 0f, first = float.MaxValue, last = float.MinValue;
        for (float y = -15f; y <= 15f; y += 1.3f)
        {
            float full = AirMistShapeApprovedExamples.Column(f, 0f, y, 0f, true), at90 = float.NaN, at10 = float.NaN, half = float.NaN;
            for (float x = 0f; x <= Ledge + 0.5f && float.IsNaN(at10); x += Toward)
            {
                float d = AirMistShapeApprovedExamples.Column(f, x, y, 0f, true);
                if (float.IsNaN(at90) && d <= 0.9f * full) at90 = x;
                if (float.IsNaN(half) && d <= 0.5f * full) half = x;
                if (d <= 0.1f * full) at10 = x;
            }
            if (!(full > 0f) || float.IsNaN(at10)) { narrow = 0f; continue; }
            (narrow, wide) = (MathF.Min(narrow, at10 - at90), MathF.Max(wide, at10 - at90));
            (first, last) = (MathF.Min(first, half), MathF.Max(last, half));
        }
        check.Expect(narrow >= Narrowest && wide <= Widest && last - first > Ragged,
            $"L1 toward the ledge the mist thins from 90% to 10% over {narrow:F2} to {wide:F2} m, half gone from x {first:F2} to {last:F2} (want {Narrowest} to {Widest} m, spread past {Ragged} m)");
    }
}
