using System;
using System.Numerics;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>What walking does to lying weather snow: prints with steep walls and loose snow beside them, in a trough that
/// every pass treads wider and deeper, filling only as fresh snow falls. The pressing and the clock are Rust's
/// (<c>cx_core::alloy::pass::env::snow_tread</c>).</summary>
internal static unsafe partial class Weather
{
    /// <summary>The clock prints in lying snow are stamped in and read by, <c>uSnowPom.w</c>; see
    /// <see cref="FootSideState.SnowFill"/>.</summary>
    private static float SnowFillNow => (float)_side.SnowFill;

    /// <summary>Once a frame: the prints in lying snow fill with the snow falling now, and go when the cover has melted.</summary>
    private static void TickSnowFill(float dt)
    {
        FootSideState fs = _side;
        fs.SnowFill = RustHost.P18EnvTrackSnowFill(fs.SnowFill, fs.Snow.Last, _snow, CurrentKind == Kind.Snow ? Density : 0f, dt, TrackFill.V);
    }

    private static RustP18SnowFoot SnowFoot(Vector2 at, Vector2 heading, Vector2 focus, float reach, float footZ)
        => new() { At = at, Heading = heading, Focus = focus, Reach = reach, FootZ = footZ };

    /// <summary>The loose snow standing at <paramref name="p"/>, 0..1, nearest texel.</summary>
    private static float RimAt(TrackTexel[] t, Vector2 p)
    {
        const float tpm = TrackSize / TrackPeriodM;
        int gx = (int)MathF.Floor(p.X * tpm), gy = (int)MathF.Floor(p.Y * tpm);
        return MathF.Floor(MathF.Max(TexelAt(t, gx, gy, FloorDiv(gx), FloorDiv(gy)).Depth, 0f) * 0.5f) / 63f;
    }

    /// <summary>One walk of creature <paramref name="id"/> along +x past (20, 20): six steps, 0.7 m apart.</summary>
    private static void WalkPast(uint id, float t0, float shift, in PrintShape shape)
    {
        for (int i = 0; i < 6; i++) FootDown(new Vector3(18f + shift + 0.7f * i, 20f, 0f), Vector2.UnitX, id, t0 + 0.5f * i, true, in shape);
    }

    private static int FootDustOfKind(float kind)
    {
        Span<AirPartRec> buf = stackalloc AirPartRec[64];
        int n = PackFootDustParticles(buf), k = 0;
        for (int i = 0; i < n; i++) if (buf[i].VelKind.W == kind) k++;
        return k;
    }

    /// <summary>Steps along one line merge into a path that is lower and wider each time, loose snow stands beside a print in
    /// snow and none beside one in mud, prints stay while no snow falls and fill while it does, sand keeps its own time, and
    /// only lying snow throws clods.</summary>
    private static void SnowTreadSelfCheck(Checker check) => WithStepScene(() =>
    {
        (Kind kind, float density) = (CurrentKind, Density);
        string dust = Particles.FootDust.V;
        float dustStrength = Particles.FootDustStrength.V;
        try
        {
            Particles.FootDust.Set(Particles.FootDust3D);
            Particles.FootDustStrength.Set(Particles.FootDustStrength.Default);
            (CurrentKind, Density) = (Kind.None, 0f);
            PrintShape mud = HumanSole, large = HumanSole.Scaled(2.5f);

            // on the line between the two feet, where no sole lands
            var mid = new Vector2(20f, 20f);
            FreshGround(snow: true, wet: false);
            WalkPast(7, 1f, 0f, in HumanSole);
            float once = TrackAt(_track!, mid, 5f, 0.01f);
            WalkPast(7, 10f, 0.2f, in HumanSole);
            float twice = TrackAt(_track!, mid, 14f, 0.01f), worn = twice;
            for (int i = 0; i < 20; i++) WalkPast(7, 20f + 10f * i, 0.13f * i % 0.7f, in HumanSole);
            worn = TrackAt(_track!, mid, 250f, 0.01f);
            check.Expect(once > 0.01f && twice > once + 0.02f && worn > twice && worn < 0.9f,
                $"a path walked again is lower, and never as deep as a print ({once:F3}, {twice:F3}, worn {worn:F3})");
            FreshGround(snow: true, wet: false);
            FootDown(new Vector3(20f, 20f, 0f), Vector2.UnitX, 7, 1f, true, in HumanSole);
            float smallBeside = TrackAt(_track!, new Vector2(20f + FootAhead, 20f - FootSide - 0.3f), 1f, 0.01f);
            FreshGround(snow: true, wet: false);
            FootDown(new Vector3(20f, 20f, 0f), Vector2.UnitX, 7, 1f, true, in large);
            float largeBeside = TrackAt(_track!, new Vector2(20f + FootAhead, 20f - FootSide - 0.3f), 1f, 0.01f);
            check.Expect(smallBeside == 0f && largeBeside > 0.1f, $"a large creature treads a wider trough ({smallBeside:F3}, {largeBeside:F3} 0.3 m beside its foot)");

            // the same foot in snow and in mud
            FreshGround(snow: true, wet: false);
            FootDown(new Vector3(20f, 20f, 0f), Vector2.UnitX, 7, 1f, true, in HumanSole);
            FootDown(new Vector3(26f, 20f, 0f), Vector2.UnitX, 8, 1f, false, in mud, surface: 13);
            int high = 0, bare = 0, inMud = 0;
            for (float a = 0f; a < MathF.Tau; a += 0.05f)
            {
                // just outside the toe lobe's own outline
                var rel = new Vector2(FootAhead + ToeAt + (ToeLen + 0.01f) * MathF.Cos(a), (ToeWide + 0.01f) * MathF.Sin(a) - FootSide);
                if (MathF.Cos(a) < 0f) continue;
                float rim = RimAt(_track!, new Vector2(20f, 20f) + rel);
                if (rim > 0.4f) high++;
                if (rim < 0.1f) bare++;
                if (RimAt(_track!, new Vector2(26f, 20f) + rel) > 0f) inMud++;
            }
            check.Expect(high > 10 && bare > 3 && inMud == 0,
                $"loose snow stands in broken lumps round a print in snow, and none round one in mud ({high} high, {bare} bare, {inMud} in mud)");

            // an hour under a clear sky, then snow at half and at full strength
            var toe = new Vector2(20f + FootAhead + ToeAt, 20f - FootSide);
            void Pass(float seconds) { for (float t = 0f; t < seconds; t += 0.25f) TickSnowFill(0.25f); }
            Pass(3600f);
            Vector2 clock = TrackUniformAt(true, 4000f);
            check.Expect(TrackAt(_track!, toe, 4000f, 1f / TrackFill.V) > 0.99f && clock.Y > 0f && clock == TrackUniformAt(true, 4100f)
              && TrackBoundsUniformAt(true, 4000f).X < toe.X && TrackBoundsUniformAt(true, 4000f).Z > toe.X,
                "a print in snow stays while no snow falls, and costs the stage no new clock each frame");
            (CurrentKind, Density) = (Kind.Snow, 0.5f);
            Pass(TrackFill.V * 0.5f);
            float thin = TrackAt(_track!, toe, 4200f, 1f / TrackFill.V);
            Density = 1f;
            Pass(TrackFill.V * 0.25f);
            float thick = TrackAt(_track!, toe, 4300f, 1f / TrackFill.V);
            Pass(TrackFill.V);
            check.Expect(MathF.Abs(thin - 0.75f) < 0.02f && MathF.Abs(thick - 0.5f) < 0.02f && TrackAt(_track!, toe, 4400f, 1f / TrackFill.V) == 0f
              && TrackUniformAt(true, 4400f) == default,
                $"falling snow fills a print, the heavier the faster, and a full one is no longer read ({thin:F2}, {thick:F2})");
            (CurrentKind, Density) = (Kind.None, 0f);
            FootDown(new Vector3(20f, 20f, 0f), Vector2.UnitX, 9, 4500f, true, in HumanSole);
            bool pressed = TrackAt(_track!, toe, 4500f, 0.01f) > 0.99f;
            _snow = 0f;
            Pass(0.25f);
            check.Expect(pressed && TrackAt(_track!, toe, 4501f, 0.01f) == 0f && TrackUniformAt(true, 4501f) == default,
                "prints go with the snow they were pressed in, so the next snow lies whole");

            // sand under the same falling snow's clock keeps its own time
            FreshGround(snow: false, wet: false);
            FootDown(new Vector3(20f, 20f, 0f), Vector2.UnitX, 7, 10f, false, in HumanSole, surface: 20);
            (CurrentKind, Density) = (Kind.Snow, 1f);
            Pass(TrackFill.V * 2f);
            float rate = 1f / TrackFill.V;
            check.Expect(TrackAt(_track!, toe, 10f, rate) > 0.99f && MathF.Abs(TrackAt(_track!, toe, 10f + 0.5f * TrackFill.V, rate) - 0.5f) < 0.02f
              && TrackAt(_track!, toe, 10f + TrackFill.V, rate) == 0f, "a print in sand fades over the refill time, whatever falls");

            // clods
            int Thrown(float snow, bool open, int surface, bool dustOn)
            {
                FreshGround(snow: snow > 0f, wet: false);
                Particles.FootDust.Set(dustOn ? Particles.FootDust3D : Particles.FootDustOff);
                ResetFootDust();
                FootDown(new Vector3(20f, 20f, 0f), Vector2.UnitX, 7, 1f, open, in HumanSole, surface);
                return FootDustOfKind(FootDustClodKind);
            }
            check.Expect(Thrown(1f, true, 4, true) is > 0 and <= 4, "a step in lying snow throws a few clods");
            check.Expect(Thrown(0f, true, 4, true) == 0 && Thrown(1f, false, 4, true) == 0 && Thrown(0f, true, 20, true) == 0
              && Thrown(1f, true, 4, false) == 0, "bare stone, a roofed floor, sand, and footstep dust turned off throw none");
        }
        finally
        {
            (CurrentKind, Density) = (kind, density);
            Particles.FootDust.Set(dust);
            Particles.FootDustStrength.Set(dustStrength);
            ResetFootDust();
        }
    });
}
