using System;
using System.Numerics;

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

    /// <summary>How fast the mist thins away from the water, metres, and the farthest onto land it creeps, metres.</summary>
    private const float Creep = 2f, CreepReach = 6f;

    /// <summary>How long the mist takes to gather once night falls, and to thin once day breaks, seconds.</summary>
    private const float DuskTau = 60f;

    /// <summary>How near night or day the night's share comes before it is taken as there.</summary>
    private const float Dawned = 1e-3f;

    /// <summary>The diagonal step of the distance to the water, columns.</summary>
    private static readonly float Diagonal = MathF.Sqrt(2f);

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
        int bx0 = Math.Max(fx0 - 1, 0), bx1 = Math.Min(fx1 + 1, n - 1);
        int by0 = Math.Max(fy0 - 1, 0), by1 = Math.Min(fy1 + 1, n - 1);
        float[] d = s.Spare;
        ReadOnlySpan<bool> wet = GroundMist.WetSpan();
        int bw = bx1 - bx0 + 1;
        for (int y = by0; y <= by1; y++)
            Array.Fill(d, float.PositiveInfinity, y * n + bx0, bw);
        for (int y = fy0; y <= fy1; y++)
        {
            int row = y * n;
            for (int x = fx0; x <= fx1; x++)
                if (wet[row + x]) d[row + x] = 0f;
        }
        for (int y = fy0; y <= fy1; y++)
            for (int x = fx0; x <= fx1; x++) Reach(s, d, x, y, -1);
        for (int y = fy1; y >= fy0; y--)
            for (int x = fx1; x >= fx0; x--) Reach(s, d, x, y, 1);
        bool swamp = s.Look.Place == AirPlace.Swamp;
        float hold = 1f + MistHoldShare * (s.Hold - 1f);
        float lay = MathF.Min(BaseMist * (swamp ? 1.15f : 1f) * hold, MaxMistDepth);
        float dry = swamp ? MathF.Min(BaseMist * 0.48f * hold, MaxMistDepth) : 0f;
        int mx0 = n, mx1 = -1, my0 = n, my1 = -1;
        for (int y = fy0; y <= fy1; y++)
        {
            int row = y * n;
            for (int x = fx0; x <= fx1; x++)
            {
                int c = row + x;
                if (float.IsNaN(s.Floor[c])) { s.MistRest[c] = 0f; continue; }
                float near = d[c] <= CreepReach ? lay * MathF.Exp(-d[c] / Creep) : 0f;
                float v = MathF.Max(dry, near);
                s.MistRest[c] = v;
                if (v > 0f) ExpandBox(ref mx0, ref mx1, ref my0, ref my1, x, y);
            }
        }
        (s.Mx0, s.Mx1, s.My0, s.My1) = (mx0, mx1, my0, my1);
        ClearBox(s.Spare, bx0, bx1, by0, by1);
    }

    /// <summary>One chamfer step of the distance to the water at column (<paramref name="x"/>, <paramref name="y"/>),
    /// from the neighbours already passed on side <paramref name="side"/>; the distance runs over floors only.</summary>
    private static void Reach(AirSceneState s, float[] d, int x, int y, int side)
    {
        const int n = GroundMist.Side;
        int c = y * n + x;
        if (float.IsNaN(s.Floor[c])) return;
        float best = d[c];
        best = MathF.Min(best, Near(d, x + side, y) + 1f);
        best = MathF.Min(best, Near(d, x, y + side) + 1f);
        best = MathF.Min(best, Near(d, x + side, y + side) + Diagonal);
        best = MathF.Min(best, Near(d, x - side, y + side) + Diagonal);
        d[c] = best;
    }

    /// <summary>The distance held at column (<paramref name="x"/>, <paramref name="y"/>), infinity off the grid.</summary>
    private static float Near(float[] d, int x, int y)
        => (uint)x < GroundMist.Side && (uint)y < GroundMist.Side ? d[y * GroundMist.Side + x] : float.PositiveInfinity;

    /// <summary>Ease the night's share of the mist toward night or day by <paramref name="dt"/>; swamps stay misty all day.</summary>
    private static void Dusk(AirSceneState s, float dt)
    {
        if (!s.Wets) return;
        float was = s.Dusk, to = s.Night || s.Look.Place == AirPlace.Swamp ? 1f : 0f;
        s.Dusk = MathF.Abs(to - was) < Dawned ? to : was + (to - was) * (1f - MathF.Exp(-dt / DuskTau));
        if (s.Dusk != was) { s.Gen++; s.ColumnGen++; }
    }

    /// <summary>Carry the mist <paramref name="dt"/> seconds along the air's drift, each column taking what lay upwind of
    /// it; a column with no floor holds none. Hot: allocates nothing.</summary>
    private static void Carry(AirSceneState s, float dt)
    {
        Vector2 by = s.Drift * dt;
        if (!s.Wets || by == Vector2.Zero || s.Fx0 > s.Fx1 || s.Mx0 > s.Mx1) return;
        const int n = GroundMist.Side;
        float[] from = s.Mist, to = s.Spare, floor = s.Floor;
        int dx0 = (int)MathF.Floor(-by.X), dy0 = (int)MathF.Floor(-by.Y);
        float fx = -by.X - dx0, fy = -by.Y - dy0;
        int cx0 = Math.Max(s.Fx0, s.Mx0 - dx0 - 1), cx1 = Math.Min(s.Fx1, s.Mx1 - dx0);
        int cy0 = Math.Max(s.Fy0, s.My0 - dy0 - 1), cy1 = Math.Min(s.Fy1, s.My1 - dy0);
        int nx0 = n, nx1 = -1, ny0 = n, ny1 = -1;
        for (int y = cy0; y <= cy1; y++)
        {
            int row = y * n;
            int y0 = y + dy0;
            bool y0In = (uint)y0 < n, y1In = (uint)(y0 + 1) < n;
            int r0 = y0 * n, r1 = (y0 + 1) * n;
            for (int x = cx0; x <= cx1; x++)
            {
                int c = row + x;
                if (float.IsNaN(floor[c])) { to[c] = 0f; continue; }
                int x0 = x + dx0;
                bool x0In = (uint)x0 < n, x1In = (uint)(x0 + 1) < n;
                float a00 = y0In && x0In ? from[r0 + x0] : 0f;
                float a10 = y0In && x1In ? from[r0 + x0 + 1] : 0f;
                float a01 = y1In && x0In ? from[r1 + x0] : 0f;
                float a11 = y1In && x1In ? from[r1 + x0 + 1] : 0f;
                float low = a00 + fx * (a10 - a00);
                float high = a01 + fx * (a11 - a01);
                float v = low + fy * (high - low);
                to[c] = v;
                if (v > 0f) ExpandBox(ref nx0, ref nx1, ref ny0, ref ny1, x, y);
            }
        }
        (s.Mist, s.Spare) = (to, from);
        ClearBox(s.Spare, s.Mx0, s.Mx1, s.My0, s.My1);
        (s.Mx0, s.Mx1, s.My0, s.My1) = (nx0, nx1, ny0, ny1);
        s.MistAtRest = false;
    }

    /// <summary>The mist shown on column <paramref name="c"/> at world (<paramref name="x"/>, <paramref name="y"/>), metres of
    /// full density: the night's share of what lies, less what passers cleared, and its share of what an emitter laid there,
    /// no more than an emitter's own disc holds however deep a hollow pools it.</summary>
    private static float MistShown(AirSceneState s, int c, float x, float y)
        => !Air.Mist.V ? 0f : MathF.Min(s.Dusk * s.Mist[c] * (1f - s.Gap[c]) + PlacedShare * MathF.Min(GroundMist.Laid(x, y), GroundMist.SourceDepth), MaxMistDepth);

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
