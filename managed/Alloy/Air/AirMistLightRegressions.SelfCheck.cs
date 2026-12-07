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
        TallSlabShadowAligned(check);
        NightScatterRatioBounded(check);
        ClusteredLampsOrderIndependent(check);
        ChasmBackgroundContinuity(check);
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
        check.Expect(cs.Contains("CX_AIR_SUN_RATIO", StringComparison.Ordinal)
                  && cs.Contains("CX_AIR_SH_LIFT", StringComparison.Ordinal)
                  && cs.Contains("CX_AIR_SH_STEP", StringComparison.Ordinal)
                  && cs.Contains("shSub", StringComparison.Ordinal)
                  && cs.Contains("CxAirSunShadow(sj)", StringComparison.Ordinal)
                  && cs.Contains("CxAirSunShadow(shP)", StringComparison.Ordinal)
                  && cs.Contains("CxAirLamps(p, shP, viewD)", StringComparison.Ordinal)
                  && cs.Contains("CxAirLampVis(slot, shAt, viewD)", StringComparison.Ordinal)
                  && !cs.Contains("mix(sun0, sun1", StringComparison.Ordinal),
            "cx_airdust_cs evaluates floor-projected sub-stepped sun shadows and per-step floor-projected local lamp visibility");
    }

    // Given a multi-elevation waterfront quay where uAirSlab spans >= 9 m vertically (harbor bed to upper masonry)
    // When a top-down camera sweeps across a wall shadow shifting away from the wall with altitude
    // Then ground mist stays aligned with the ground shadow without a detached bright plateau or coarse step.
    private static void TallSlabShadowAligned(Checker check)
    {
        List<Tile> quay = Ground(40f, TileSize, (x, y) => x >= 22f && y >= 22f ? 7.8f : 0f, (x, _) => x < 0f ? Stone : MistFixture.Water);
        Enter(WetMeadow, quay, 0f, true);
        Go(Gather, Vector2.Zero);
        int gen = int.MinValue;
        GroundMist.Pack(ref gen, Sent);
        var f = new AirDustMarch.Field(Sent, lumps: 0f);
        check.Expect(f.Slab.Y - f.Slab.X >= 9f, $"tall slab spans {f.Slab.Y - f.Slab.X:F2} m (want >= 9 m)");

        Func<Vector3, float> wall = p => p.Y < -p.Z * 1.4f ? 0f : 1f;
        float prev = -1f, maxStep = 0f, first = 0f, insideShadow = 0f, last = 0f;
        bool mono = true;
        for (int iy = -10; iy <= 6; iy++)
        {
            float yg = iy * 0.15f;
            float lum = Luma(f.March(new Vector3(14f, yg + 4.2f, 9f), new Vector3(14f, yg, 0f), Sun, ReadOnlySpan<AirDustMarch.Point>.Empty, shadow: wall).Added);
            if (iy == -10) first = lum;
            if (iy == -5) insideShadow = lum;
            if (prev >= 0f)
            {
                if (lum + 1e-6f < prev) mono = false;
                maxStep = MathF.Max(maxStep, lum - prev);
            }
            if (iy == 6) last = lum;
            prev = lum;
        }
        check.Expect(mono && last > first && insideShadow <= first * 1.05f && maxStep <= 0.55f * (last - first),
            $"tall slab top-down mist shadow stays floor-aligned and smooth (mono={mono}, inside={insideShadow:F5}, first={first:F5}, maxStep={maxStep:F5}, span={last - first:F5})");
    }

    // Given dark night ambient under strong moonlight where diffuse/ambient luminance exceeds 50x
    // When comparing shadowed and lit ground mist over water
    // Then soft-knee direct-scatter clamping keeps lit mist subtle relative to shadowed mist without milky plateaus.
    private static void NightScatterRatioBounded(Checker check)
    {
        AirDustMarch.Field f = Quayside(Quay());
        var nightContrast = new AirDustMarch.Shine(new Vector3(0.002f, 0.002f, 0.003f), new Vector3(0.18f, 0.19f, 0.22f),
                                                   Vector3.Normalize(new Vector3(0.3f, -0.2f, 0.9f)));
        Func<Vector3, float> split = p => p.Y < 0f ? 0f : 1f;
        float dark = Luma(f.March(new Vector3(14f, -3f, 3f), new Vector3(14f, -1f, 0f), nightContrast, ReadOnlySpan<AirDustMarch.Point>.Empty, shadow: split).Added);
        float lit = Luma(f.March(new Vector3(14f, 1f, 3f), new Vector3(14f, 3f, 0f), nightContrast, ReadOnlySpan<AirDustMarch.Point>.Empty, shadow: split).Added);
        check.Expect(dark > 0f && lit > 1.2f * dark && lit <= 3.5f * dark,
            $"high-contrast night mist ratio stays bounded (dark={dark:F5}, lit={lit:F5}, ratio={lit / MathF.Max(dark, 1e-6f):F2})");
    }

    // Given a dense interior with >32 lights whose global uLights[] ordering alternates between full and partial walks
    // When cx_airdust_cs marches local lamp scatter
    // Then it walks the froxel cluster list (not a fixed uLights[0..31] prefix) and shadows multiple cube lights
    // without popping when flickering lamps cross in luminance.
    private static void ClusteredLampsOrderIndependent(Checker check)
    {
        AirDustMarch.Field f = Quayside(Quay());
        var at = new Vector3(10f, 0.5f, 0.3f);
        var nearby = new AirDustMarch.Point(new Vector3(10f, 0.5f, 1.5f), 8f, new Vector3(1f, 0.8f, 0.5f));
        var far = new AirDustMarch.Point(new Vector3(-100f, -100f, 0f), 4f, new Vector3(1f, 1f, 1f));
        var first = new AirDustMarch.Point[48];
        var last = new AirDustMarch.Point[48];
        Array.Fill(first, far);
        Array.Fill(last, far);
        first[0] = nearby;
        last[47] = nearby;
        Vector3 lFirst = f.LampsAt(first, at, AirDustMarch.ShippedPair);
        Vector3 lLast = f.LampsAt(last, at, AirDustMarch.ShippedPair);
        check.Expect(Luma(lFirst) > 0.01f && Vector3.Distance(lFirst, lLast) < 1e-5f,
            $"mist lamp scatter is independent of light index past 32 (idx0={Luma(lFirst):F4}, idx47={Luma(lLast):F4})");

        string cs = AirDustMarch.Stage;
        check.Expect(cs.Contains("#define CX_CLUSTER_FRAG", StringComparison.Ordinal)
                  && cs.Contains("CxCluster(", StringComparison.Ordinal)
                  && cs.Contains("CxListWalk(", StringComparison.Ordinal)
                  && cs.Contains("CxListIdx(", StringComparison.Ordinal)
                  && cs.Contains("CxAirLamps(p, shP, viewD)", StringComparison.Ordinal)
                  && !cs.Contains("sLampAt", StringComparison.Ordinal)
                  && !cs.Contains("CX_AIR_LAMPS", StringComparison.Ordinal)
                  && !cs.Contains("probe[", StringComparison.Ordinal)
                  && !cs.Contains("steepDown", StringComparison.Ordinal),
            "cx_airdust_cs walks froxel clusters per active step without uLights[0..31], probe stretching, or steepDown drop holes");
    }

    // Given a mist-covered walkway/rim overlooking a deep chasm with a far mist ledge behind it
    // When rays cross the foreground mist lip onto the deep chasm (dir.z < -0.4) or across the chasm onto far mist
    // Then foreground mist keeps both its opacity (no CX_AIR_DROP hole) and its foreground lamp lighting (no probe stretch).
    private static void ChasmBackgroundContinuity(Checker check)
    {
        List<Tile> chasm = Ground(40f, 1f, (_, _) => -6f, (x, _) => x < -20f ? Stone : Nonwalk);
        Deck(chasm, -14f, -18f, 2f, 18f, 0f, MistFixture.Water);
        Deck(chasm, 24f, -18f, 34f, 18f, 0f, MistFixture.Water);
        Enter(WetMeadow, chasm, 0f, true);
        Go(Gather, Vector2.Zero);
        int gen = int.MinValue;
        GroundMist.Pack(ref gen, Sent);
        var f = new AirDustMarch.Field(Sent, lumps: 0f);

        // 1. Steep downward ray (dir.z < -0.4) over the walkway rim into the nearby chasm pit (-6 m).
        var eyeSteep = new Vector3(-2.5f, 0.5f, 2.4f);
        var surfRim = new Vector3(1.5f, 0.5f, 0.05f);
        Vector3 dirSteep = Vector3.Normalize(surfRim - eyeSteep);
        var surfPit = eyeSteep + dirSteep * ((eyeSteep.Z - (-6f)) / -dirSteep.Z);
        float keepRim = f.March(eyeSteep, surfRim, Moon, ReadOnlySpan<AirDustMarch.Point>.Empty).Keep;
        float keepPit = f.March(eyeSteep, surfPit, Moon, ReadOnlySpan<AirDustMarch.Point>.Empty).Keep;
        check.Expect(dirSteep.Z < -0.4f && keepRim < 0.95f && keepPit <= keepRim + 0.02f,
            $"steep downward chasm ray keeps foreground rim mist without drop hole (dirZ={dirSteep.Z:F2}, rim={keepRim:P1}, pit={keepPit:P1})");

        // 2. Low ray through lamp-lit foreground mist crossing a 22 m empty chasm to a dark far mist ledge.
        var eyeLow = new Vector3(-12f, 0.5f, 0.6f);
        var nearLamp = new AirDustMarch.Point(new Vector3(-4f, 0.5f, 1.0f), 6f, new Vector3(1f, 0.85f, 0.6f));
        ReadOnlySpan<AirDustMarch.Point> lamps = [nearLamp];
        var darkAmb = new AirDustMarch.Shine(new Vector3(0.005f, 0.005f, 0.01f), Vector3.Zero);
        (_, Vector3 addNear) = f.March(eyeLow, new Vector3(1f, 0.5f, 0.6f), darkAmb, lamps);
        (_, Vector3 addAcross) = f.March(eyeLow, new Vector3(32f, 0.5f, 0.6f), darkAmb, lamps);
        check.Expect(Luma(addNear) > 0.02f && Luma(addAcross) >= 0.80f * Luma(addNear),
            $"foreground lamp-lit mist stays lit when ray reaches far mist across chasm (near={Luma(addNear):F4}, across={Luma(addAcross):F4})");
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
