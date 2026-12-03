using System;
using System.Collections.Generic;
using System.Numerics;
using CX.Framework;
using static CX.Alloy.AirFixture;
using static CX.Alloy.MistFixture;

namespace CX.Alloy;

/// <summary>The night mist's light against the world it lies in: a moonlit floor, a wall's shadow, and the area's fog.
/// Oracle, by hand: a floor's lambert light, a shadow that leaves the ambient alone and a fog that hides all past its
/// end.</summary>
internal static class AirMistLightRegressions
{
    /// <summary>A moonlit night by the water: a dim ambient, a pale blue moon high in the south-east.</summary>
    private static readonly AirDustMarch.Shine Moon = new(new Vector3(0.02f, 0.02f, 0.03f), new Vector3(0.05f, 0.06f, 0.1f),
                                                          Vector3.Normalize(new Vector3(0.3f, -0.2f, 0.9f)));

    /// <summary>A bright sky and a low sun in the west, for the shadow a wall casts across the mist.</summary>
    private static readonly AirDustMarch.Shine Sun = new(new Vector3(0.25f, 0.27f, 0.32f), new Vector3(0.9f, 0.8f, 0.65f),
                                                         Vector3.Normalize(new Vector3(-0.6f, 0.1f, 0.5f)));

    /// <summary>A quay's paving stone, linear albedo.</summary>
    private const float Paving = 0.4f;

    /// <summary>The most the mist may lift a moonlit floor seen through it.</summary>
    private const float MoonLift = 1.25f;

    /// <summary>The fog's colour, linear, its start and its end from the eye, metres.</summary>
    private static readonly Vector3 FogColour = new(0.3f, 0.32f, 0.36f);
    private const float FogStart = 5f, FogEnd = 20f;

    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AirMistLightRegressions.SelfCheck");
        using var switches = AirFixture.Switches.Force();
        MoonlitSubtle(check);
        ShadowCoversMist(check);
        ShadowEdgeContinuous(check);
        FogHidesFarMist(check);
        log.Info(check.Ok ? "AirMistLightRegressions.SelfCheck: passed" : "AirMistLightRegressions.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>The quay's night mist gathered and packed, as the stage reads it.</summary>
    private static AirDustMarch.Field Quayside(List<Tile> tiles)
    {
        Enter(WetMeadow, tiles, 0f, true);
        Go(Gather, Vector2.Zero);
        int gen = int.MinValue;
        GroundMist.Pack(ref gen, Sent);
        return new AirDustMarch.Field(Sent);
    }

    private static float Luma(Vector3 c) => 0.2126f * c.X + 0.7152f * c.Y + 0.0722f * c.Z;

    // Given the night mist over the water by a quay under a pale moon
    // When a standing player looks across 12 m of it at the paving on the far side
    // Then the mist lifts the moonlit floor only a little: the floor seen through it is at most a quarter brighter.
    private static void MoonlitSubtle(Checker check)
    {
        AirDustMarch.Field f = Quayside(Quay());
        Vector3 floor = Paving * (Moon.Ambient + Moon.Diffuse * Moon.Dir.Z);
        (float keep, Vector3 added) = f.March(new Vector3(2f, 0.5f, 1.7f), new Vector3(14f, 0.5f, 0f), Moon, ReadOnlySpan<AirDustMarch.Point>.Empty);
        float lift = Luma(floor * keep + added) / Luma(floor);
        check.Expect(keep < 0.9f && lift <= MoonLift,
            $"the mist keeps {keep:P0} of the moonlit floor and shows it {lift:F2} times as bright (want some mist, {MoonLift:F2} at most)");
    }

    // Given the mist over the water by day, where a wall's shadow falls across half of it
    // When the player looks into the shadowed half
    // Then the mist there is lit by the sky alone, not the sun, and the mist in the sun is plainly brighter.
    private static void ShadowCoversMist(Checker check)
    {
        AirDustMarch.Field f = Quayside(Quay());
        Func<Vector3, float> wall = p => p.Y < 0f ? 0f : 1f;
        Vector3 eye = new(2f, -3f, 1.7f), shade = new(14f, -3f, 0f), sun = new(14f, 3f, 0f);
        (float keep, Vector3 dark) = f.March(eye, shade, Sun, ReadOnlySpan<AirDustMarch.Point>.Empty, shadow: wall);
        (_, Vector3 lit) = f.March(eye with { Y = 3f }, sun, Sun, ReadOnlySpan<AirDustMarch.Point>.Empty, shadow: wall);
        Vector3 sky = (1f - keep) * Sun.Ambient;
        check.Expect(keep < 0.9f && Luma(dark) <= 1.02f * Luma(sky) && Luma(lit) >= 1.2f * Luma(dark),
            $"in the wall's shadow the mist adds {Luma(dark):F4} where the sky alone lays {Luma(sky):F4}, in the sun {Luma(lit):F4} (want the sky's at most, the sun's a fifth more)");
    }

    // Given mist over flat ground crossed by a slanted shadow boundary
    // When rays sweep across the shadow edge
    // Then brightness rises monotonically without a detached silhouette step, and cx_airdust_cs evaluates sun and lamp
    // shadows per march step rather than interpolating endpoints.
    private static void ShadowEdgeContinuous(Checker check)
    {
        Enter(WetMeadow, Quay(), 0f, true);
        Go(Gather, Vector2.Zero);
        int gen = int.MinValue;
        GroundMist.Pack(ref gen, Sent);
        var f = new AirDustMarch.Field(Sent, lumps: 0f);
        Func<Vector3, float> wall = p => p.Y < -p.Z * 0.4f ? 0f : 1f;
        float prev = -1f, maxStep = 0f, first = 0f, last = 0f;
        bool mono = true;
        for (int iy = -4; iy <= 6; iy++)
        {
            float yg = iy * 0.15f;
            float lum = Luma(f.March(new Vector3(14f, yg - 3f, 3f), new Vector3(14f, yg, 0f), Sun, ReadOnlySpan<AirDustMarch.Point>.Empty, shadow: wall).Added);
            if (prev < 0f) first = lum;
            else
            {
                if (lum + 1e-6f < prev) mono = false;
                maxStep = MathF.Max(maxStep, lum - prev);
            }
            last = lum;
            prev = lum;
        }
        check.Expect(mono && last > first && maxStep <= 0.55f * (last - first),
            $"slanted wall shadow edge in mist rises monotonically without a sharp step (mono={mono}, maxStep={maxStep:F5}, span={last - first:F5})");

        string cs = AirDustMarch.Stage;
        check.Expect(cs.Contains("CxSunShadow(p,", StringComparison.Ordinal)
                  && cs.Contains("CxAirLampVis(", StringComparison.Ordinal)
                  && !cs.Contains("mix(sun0, sun1", StringComparison.Ordinal),
            "cx_airdust_cs evaluates sun and local lamp shadows per march step rather than interpolating endpoints");
    }

    // Given the mist over a lake that lies wholly past the area's fog end
    // When the player looks from far up the quay across the lake at its far shore, fogged out to the fog's own colour
    // Then the far mist is fogged out with it: the shore and the mist over it show the fog's colour.
    private static void FogHidesFarMist(Checker check)
    {
        AirDustMarch.Field f = Quayside(Quay());
        Vector3 eye = new(-30f, 0.5f, 1.7f), shore = new(30f, 0.5f, 0f);
        Func<Vector3, Vector3, Vector3> fog = (lin, at) =>
            Vector3.Lerp(lin, FogColour, Math.Clamp((Vector3.Distance(at, eye) - FogStart) / (FogEnd - FogStart), 0f, 1f));
        (float keep, Vector3 added) = f.March(eye, shore, Sun, ReadOnlySpan<AirDustMarch.Point>.Empty, fog: fog);
        Vector3 seen = FogColour * keep + added, miss = Vector3.Abs(seen - FogColour) / FogColour;
        check.Expect(keep < 0.9f && MathF.Max(miss.X, MathF.Max(miss.Y, miss.Z)) <= 0.02f,
            $"the fogged-out shore through the mist shows {seen.X:F3},{seen.Y:F3},{seen.Z:F3} where the fog is {FogColour.X:F3},{FogColour.Y:F3},{FogColour.Z:F3} (want within 2%)");
    }
}
