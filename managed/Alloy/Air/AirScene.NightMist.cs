using System;
using System.Numerics;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The night mist an outdoor area with water gathers: thick over the water and creeping a few metres onto the
/// land, gathering at dusk and thinning at dawn, carried and torn by the wind and parted by walkers like the dust.</summary>
internal static partial class AirScene
{
    /// <summary>Mist a water column holds at rest by night, metres of full density.</summary>
    private const float BaseMist = 0.3f;

    /// <summary>Share of the area fog hold applied to night/swamp mist depth (gentler than crypt dust since BaseMist
    /// is 3x thicker) and the upper cap on combined night + emitter mist depth per column, metres.</summary>
    private const float MistHoldShare = 0.20f;
    internal const float MaxMistDepth = 0.42f;

    /// <summary>How tall the mist stands over its floor, metres: past a standing character's waist.</summary>
    internal const float MistTop = 1.2f;

    /// <summary>The share of an emitter's held mist shown: its full depth a little thinner to the eye than the night's own
    /// lay, since it pools in hollows an eye looks down into.</summary>
    private const float PlacedShare = 0.25f;

    /// <summary>Lay the mist each column holds at rest by night: <see cref="BaseMist"/> over the water at the area's hold,
    /// thinning over <see cref="Creep"/> to nothing past <see cref="CreepReach"/> onto the land.</summary>
    private static void LayMist(AirSceneState s)
    {
        LayMistRest(s);
        if (s.Mx0 <= s.Mx1)
        {
            int w = s.Mx1 - s.Mx0 + 1;
            for (int y = s.My0; y <= s.My1; y++)
            {
                int off = y * GroundMist.Side + s.Mx0;
                Array.Copy(s.MistRest, off, s.Mist, off, w);
            }
        }
        s.MistAtRest = true;
    }

    /// <summary>The mist each column holds at rest by night, as <see cref="LayMist"/> lays it, leaving what it holds now.</summary>
    private static void LayMistRest(AirSceneState s)
    {
        const int n = GroundMist.Side;
        ClearBox(s.MistRest, s.Mx0, s.Mx1, s.My0, s.My1);
        int fx0 = s.Fx0, fx1 = s.Fx1, fy0 = s.Fy0, fy1 = s.Fy1;
        if (fx0 > fx1)
        {
            (s.Mx0, s.Mx1, s.My0, s.My1) = (n, -1, n, -1);
            return;
        }
        RustTailsAirGridBoxOut box = RustHost.P19TailsAirLayMistRest(
            s.Floor, GroundMist.WetSpan(), s.Spare, s.MistRest,
            fx0, fx1, fy0, fy1, s.Look.Place == AirPlace.Swamp, s.Hold);
        (s.Mx0, s.Mx1, s.My0, s.My1) = (box.X0, box.X1, box.Y0, box.Y1);
    }

    /// <summary>Ease the night's share of the mist toward night or day by <paramref name="dt"/>; swamps stay misty all day.</summary>
    private static void Dusk(AirSceneState s, float dt)
    {
        if (!s.Wets) return;
        float was = s.Dusk;
        s.Dusk = RustHost.P19TailsAirStepDusk(was, s.Night || s.Look.Place == AirPlace.Swamp, dt);
        if (s.Dusk != was) { s.Gen++; s.ColumnGen++; }
    }

    /// <summary>Carry the mist <paramref name="dt"/> seconds along the air's drift, each column taking what lay upwind of
    /// it; a column with no floor holds none. Hot: allocates nothing.</summary>
    private static void Carry(AirSceneState s, float dt)
    {
        Vector2 by = s.Drift * dt;
        if (!s.Wets || by == Vector2.Zero || s.Fx0 > s.Fx1 || s.Mx0 > s.Mx1) return;
        RustTailsAirGridBoxOut box = RustHost.P19TailsAirCarryMist(
            s.Floor, s.Mist, s.Spare, s.Fx0, s.Fx1, s.Fy0, s.Fy1, s.Mx0, s.Mx1, s.My0, s.My1, by);
        (s.Mist, s.Spare) = (s.Spare, s.Mist);
        ClearBox(s.Spare, s.Mx0, s.Mx1, s.My0, s.My1);
        (s.Mx0, s.Mx1, s.My0, s.My1) = (box.X0, box.X1, box.Y0, box.Y1);
        s.MistAtRest = false;
    }

    /// <summary>The mist shown on column <paramref name="c"/> at world (<paramref name="x"/>, <paramref name="y"/>), metres of
    /// full density: the night's share of what lies, less what passers cleared, and its share of what an emitter laid there,
    /// no more than an emitter's own disc holds however deep a hollow pools it.</summary>
    private static float MistShown(AirSceneState s, int c, float x, float y)
        => !Air.Mist.V ? 0f
            : RustHost.P19TailsAirMistShown(true, s.Dusk, s.Mist[c], s.Gap[c], GroundMist.Laid(x, y), GroundMist.SourceDepth);

    /// <summary>The mist shown on the column holding world (<paramref name="x"/>, <paramref name="y"/>), metres of full
    /// density; 0 off the air's floor or with the air off.</summary>
    internal static float MistAt(float x, float y)
    {
        AirSceneState s = _s;
        int c = Column(s, x, y);
        return c < 0 || !On(s) ? 0f : MistShown(s, c, MathF.Floor(x) + 0.5f, MathF.Floor(y) + 0.5f);
    }

    /// <summary>Does any mist show: night mist gathered over the area's water, or mist an emitter laid?</summary>
    private static bool Misty(AirSceneState s) => Air.Mist.V && (s.Wets && s.Dusk > 0f || GroundMist.Placed);

    /// <summary>Day turns to night or back: the night mist gathers or thins over the next minutes, and a meadow's
    /// pollen stops at nightfall and floats again by day.</summary>
    internal static void Night(bool night)
    {
        AirSceneState s = _s;
        if (s.Night == night) return;
        s.Night = night;
        s.Gen++;
        s.ColumnGen++;
        if (!s.Laid) return;
        if ((s.Look.Layers(night) & AirLayer.Pollen) == 0) s.Pollen.Seeded = false;
        else if (!s.Pollen.Seeded && GroundMist.Corner(out _, out _, out Vector2 feet)) SeedPollen(s, feet);
        RefreshAmbientNight(s);
    }
}
