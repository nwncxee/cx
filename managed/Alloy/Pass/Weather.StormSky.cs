using System;
using System.Diagnostics;
using System.Numerics;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The thunderstorm under the CX sky engine. The storm owns every strike; while the engine draws, each one
/// goes where the engine has cloud (a bolt from the deck's real base, a sheet inside it, heat lightning on the horizon
/// when there is no cloud at all), lights the engine's clouds from inside (fed each frame, <c>cxrs_sky_strike_feed</c>),
/// and takes the look's lightning: its rate, bolt share, thunder share and colours. The engine's own storm and the
/// area's weather decide the chance (<c>lightning::engine_chance</c>); a <c>sky.flash</c> line, <c>/sky flash</c> and
/// photo mode's Strike buttons are requests for a real strike, and photo mode's Hold freezes one at its brightest. The
/// old storm sky (the anvil deck, its darkening and fog tint) stands down while the engine draws; with the engine off
/// nothing here changes the storm.</summary>
internal static unsafe partial class Weather
{
    /// <summary>A strike's distance in the bolt pass's world, metres, for one <paramref name="km"/> out in the sky: the
    /// storm's old 42 to 170 m across 2 to 14 km, so the bolt is drawn at the angle the cloud base stands at.</summary>
    internal static float SkyStrikeWorldDist(float km) => 42f + Math.Clamp((km - 2f) / 12f, 0f, 1f) * 128f;

    /// <summary>The sky's half of the storm's frame: the area's weather to the engine, a request, Hold, the chance and
    /// the look back into <paramref name="s"/>. Runs from <see cref="TickStorm"/>, so a self-check's own state keeps
    /// the engine out.</summary>
    private static void TickStormSky(StormState s, long nowTicks)
    {
        bool wet = CurrentKind != Kind.None && Density > 0f;
        RustSkyStormIn inp = new()
        {
            Now = nowTicks / (double)Stopwatch.Frequency,
            Density = wet ? Density : 0f,
            Chance = wet ? EffectiveStormChance : 0,
            Kind = (byte)(wet ? CurrentKind : Kind.None),
            Take = StormBaseActive ? (byte)1 : (byte)0,
        };
        RustSkyStormOut o;
        RustHost.cxrs_sky_storm_tick(&inp, &o);
        s.Sky = o;
    }

    /// <summary>Feeds the engine this frame's strike: its light (0 when none), where it is and its colour.</summary>
    private static void FeedStormSky(StormState s, long nowTicks)
    {
        if (s.Sky.On == 0)
            return;
        bool lit = s.StrikeActive && StormBaseActive;
        RustSkyStrikeFeed f = new()
        {
            Power = lit ? s.SkyFlashIntensity * s.StrikePower : 0f,
            Azimuth = s.SkyAzimuth,
            DistKm = s.SkyDistKm,
            HeightKm = s.SkyHeightKm,
            Kind = s.SkyKind,
            SpreadKm = s.SkySpreadKm,
            Col = s.FlashColor,
            Seed = (s.StrikeSeed & 0xFFFF) / 65536f,
        };
        RustHost.cxrs_sky_strike_feed(&f, nowTicks / (double)Stopwatch.Frequency);
    }

    /// <summary>Places a strike under the engine: picks the bearing's cloud and sets the bolt pass's distance and cloud
    /// height from it. False for heat lightning (no cloud anywhere): no bolt, no crawler, no thunder.</summary>
    private static bool PlaceSkyStrike(StormState s, Vector3 eye, ref float yaw, bool bolt, long nowTicks,
                                       out float dist, out float cloudHeight)
    {
        float compass = 90f - yaw * (180f / MathF.PI);
        RustSkyPlacement p;
        RustHost.cxrs_sky_strike_place(nowTicks / (double)Stopwatch.Frequency, eye.X * 0.001f, eye.Y * 0.001f,
                                       compass, s.StrikeSeed, bolt ? (byte)1 : (byte)0, &p);
        s.SkyAzimuth = p.Azimuth;
        s.SkyDistKm = MathF.Max(p.DistKm, 0.5f);
        s.SkyHaze = Math.Clamp(p.Haze, 0f, 1f);
        yaw = (90f - p.Azimuth) * (MathF.PI / 180f);
        if (p.Found == 0)
        {
            s.SkyKind = 2;
            s.SkyHeightKm = 0f;
            s.SkySpreadKm = 0f;
            dist = 170f;
            cloudHeight = 46f;
            return false;
        }
        s.SkyKind = bolt ? (byte)1 : (byte)0;
        // a bolt's light where its channel enters the base; a sheet's a third of the way up the deck, wandering
        s.SkyHeightKm = bolt ? p.BaseKm + 0.3f : p.BaseKm + (p.TopKm - p.BaseKm) * 0.35f;
        s.SkySpreadKm = bolt ? 0f : 1.5f + NextFloat(s) * 2.5f;
        dist = SkyStrikeWorldDist(s.SkyDistKm);
        // the bolt (or a sheet's crawler) leaves the deck at its base, at the angle the base stands at from the eye
        cloudHeight = dist * p.BaseKm / s.SkyDistKm;
        return true;
    }

    /// <summary>After the storm's lighting: the strike's power and haze, the look's colours when no server or area
    /// colour is in force, and the fog left to the engine's own horizon.</summary>
    private static void SkyAfterLighting(StormState s)
    {
        if (s.Sky.On == 0)
            return;
        s.FogTint = Vector3.One;
        float k = s.StrikePower;
        s.BoltIntensity *= k * (s.SkyKind == 2 ? 0f : 0.35f + 0.65f * s.SkyHaze);
        s.FlashIntensity *= k;
        s.FlashAmbient *= k;
        s.FlashDiffuse *= k;
        s.FlashFog *= k;
        if (s.Sky.Palette == 0 || CurrentStormTint.Valid)
            return;
        Vector3 col = Vector3.Lerp(s.Sky.Peak, s.Sky.Tail, Math.Clamp(s.AfterglowShare, 0f, 1f));
        Vector3 ratio = col / Vector3.Max(s.FlashColor, new Vector3(1e-4f));
        s.FlashColor = col;
        s.FlashTailColor = s.Sky.Tail;
        s.FlashAmbient *= ratio;
        s.FlashDiffuse *= ratio;
        s.FlashFog *= ratio;
    }
    /// <summary>The storm under the engine, off the device: a strike asked for falls where it was asked, as heat
    /// lightning with no bolt and no thunder when the sky has no cloud (the self-check's sky is the engine's default,
    /// cover 0); Hold pins the strike at its peak and the storm schedules nothing more; the fog is left to the engine;
    /// the engine's off state leaves the old storm as it was. Oracle: the request's own fields and the placement's
    /// contract (<c>lightning::place</c>, whose own tests hold the cloud cases).</summary>
    private static void StormSkySelfCheck(Checker check)
    {
        check.Expect(SkyStrikeWorldDist(2f) == 42f && SkyStrikeWorldDist(14f) == 170f && SkyStrikeWorldDist(40f) == 170f,
            "sky strike distances map onto the old storm's 42..170 m");
        Vector3 eye = new(10f, 10f, 6f);
        long t0 = Stopwatch.Frequency * 20;
        var st = new StormState { Rng = 0x2468ACEu, Strength = 1f };
        st.Sky = new RustSkyStormOut
        {
            On = 1, Request = 3, ReqThunder = 1, Chance = 100, ReqPower = 1.5f, ReqAzimuth = 90f,
            Amount = 1f, Bolts = 1f, Thunder = 1f,
        };
        TriggerStrike(st, eye, Vector3.UnitY, eye, Vector2.Zero, t0, forceBolt: false, want: 2, azimuthDeg: 90f, power: 1.5f);
        check.Expect(st.StrikeActive && st.StrikeIsSheet && st.SkyKind == 2 && st.SegCount == 0 && st.ThunderCount == 0,
            $"a strike asked for in a cloudless sky is silent heat lightning (kind {st.SkyKind}, {st.SegCount} segs, {st.ThunderCount} thunder)");
        check.Expect(MathF.Abs(st.SkyAzimuth - 90f) < 0.01f && st.StrikePower == 1.5f && st.StrikeOrigin.X > eye.X,
            $"it falls at the bearing asked (azimuth {st.SkyAzimuth:F1}, east of the eye) with the power asked");

        st.Sky.Request = 0;
        st.Sky.Hold = 1;
        int total = st.StrikesTotal;
        for (int i = 0; i < 40; i++)
            StepStorm(st, 0.25f, eye, Vector3.UnitY, eye, Vector2.Zero, t0 + i * Stopwatch.Frequency / 4);
        check.Expect(st.StrikeActive && st.StrikeAge == st.Strokes[0].Start + 0.012f && st.StrikesTotal == total,
            $"Hold keeps the strike at its peak for 10 s and the storm strikes nothing more ({st.StrikesTotal - total} new)");
        check.Expect(st.FogTint == Vector3.One && st.BoltIntensity == 0f && st.FlashIntensity > 0f,
            "under the engine the fog is the engine's, heat lightning draws no bolt, and the flash still lights");
        st.Sky.Hold = 0;
        for (int i = 0; i < 8; i++)
            StepStorm(st, 0.25f, eye, Vector3.UnitY, eye, Vector2.Zero, t0 + (50 + i) * Stopwatch.Frequency / 4);
        check.Expect(!st.StrikeActive || st.StrikesTotal > total, "released, the held strike fades");

        var off = new StormState { Rng = 0x2468ACEu, Strength = 1f };
        TriggerStrike(off, eye, Vector3.UnitY, eye, Vector2.Zero, t0, forceBolt: true);
        check.Expect(off.Sky.On == 0 && off.SkyKind == 0 && off.StrikeDistance >= 42f && off.StrikeDistance <= 170f
                  && !off.StrikeIsSheet && off.ThunderCount == 1,
            "with the engine off a strike is the old storm's: a bolt 42..170 m out, with its thunder");
    }
}
