using System;
using System.Numerics;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The air over the ground mist: a velocity per column that walkers and blasts stir, that coasts, curls and
/// dies away, and carries the mist and the height it was thrown up to along with it.</summary>
internal static partial class GroundMist
{
    /// <summary>The longest air step, in seconds, and the most of a column one step carries across one edge.</summary>
    private const float AirStep = 0.05f, MaxCourant = 0.2f;

    /// <summary>The air's drag: seconds a slow eddy takes to die, and the extra drag per metre a second of speed,
    /// so a blast's gust dies in a second while a walker's eddies linger for a few.</summary>
    private const float AirTau = 3f, AirQuad = 0.4f;

    /// <summary>The fastest the air moves, in metres a second, and the speed under which it is still.</summary>
    private const float MaxAir = 10f, AirRest = 0.005f;

    /// <summary>Air slower than this, in metres a second, swirls the mist without hauling it, so a walker's eddies stir
    /// what they pushed aside in place while a blast's gust rolls its ring outward.</summary>
    private const float Grip = 1.2f;

    /// <summary>A blast's gust at its rim, in metres a second, and how far out it blows, in blast radii.</summary>
    private const float BlastSpeed = 8f, BlastWind = 2f;

    /// <summary>How uneven a blast is around its point: a fraction of its gust and of the mist it throws.</summary>
    private const float Ragged = 0.6f;

    /// <summary>How tall a blast throws the mist it lands, as a share of its depth, the seconds that height takes to
    /// fall back, and the most of it a column holds.</summary>
    private const float LiftGain = 1.2f, LiftTau = 3f, LiftCap = 2f;

    /// <summary>A walker's bow wave, in metres a second at its feet, its two trailing eddies' speed and core radius,
    /// and how fast a step stirs the air toward them.</summary>
    private const float BowSpeed = 2.6f, Swirl = 2.4f, SwirlCore = 1.2f, Stir = 0.6f;

    /// <summary>How far, in metres, a walker's bow wave reaches the air around its feet.</summary>
    internal const float BowReach = 3.5f;

    /// <summary>Where a walker's trailing eddies sit: metres behind its feet, and either side of its path.</summary>
    private const float SwirlBack = 0.9f, SwirlSide = 1.2f;

    /// <summary>A walker who has stepped <paramref name="take"/> of a stride toward <paramref name="ahead"/> from
    /// <paramref name="feet"/> stirs the air it reached: a bow wave out ahead and beside, a pair of eddies behind.</summary>
    private static void StirWalk(GroundMistState s, Vector3 feet, Vector2 ahead, float take)
    {
        float len = ahead.Length();
        if (len <= 0f) return;
        Vector2 f = ahead / len, p = new(-f.Y, f.X), at = new(feet.X, feet.Y);
        Vector2 left = at - f * SwirlBack + p * SwirlSide, right = at - f * SwirlBack - p * SwirlSide;
        float blend = MathF.Min(take * Stir, 1f);
        for (int i = 0; i < s.Reached; i++)
        {
            int c = s.Queue[i];
            var d = new Vector2(s.Ox + c % Side + 0.5f, s.Oy + c / Side + 0.5f) - at;
            float r = d.Length();
            if (r > BowReach) continue;
            Vector2 t = Vector2.Zero;
            float along = Vector2.Dot(d, f);
            if (along > -0.5f && r > 0f) t += d / r * (BowSpeed * (1f - r / BowReach));
            if (along < 0f) t += Eddy(d + at - left, 1f) + Eddy(d + at - right, -1f);
            Vector2 v = new(s.Vx[c], s.Vy[c]);
            if (t.LengthSquared() <= v.LengthSquared()) continue;
            v += (t - v) * blend;
            s.Vx[c] = v.X;
            s.Vy[c] = v.Y;
            Wake(s, c);
        }
    }

    /// <summary>The air an eddy turning <paramref name="sign"/> moves at <paramref name="rel"/> from its core.</summary>
    private static Vector2 Eddy(Vector2 rel, float sign) => RustHost.P17AsMistEddy(rel, sign);

    /// <summary>A blast of <paramref name="radius"/> at <paramref name="at"/> gusts the air it reached outward, unevenly
    /// by <paramref name="lobes"/>, and throws the mist it landed up.</summary>
    private static void Gust(GroundMistState s, Vector3 at, float radius, in Lobes lobes)
    {
        float rim = radius + BlastRim, reach = radius * BlastWind;
        for (int i = 0; i < s.Reached; i++)
        {
            int c = s.Queue[i];
            float dx = s.Ox + c % Side + 0.5f - at.X, dy = s.Oy + c / Side + 0.5f - at.Y, r = MathF.Sqrt(dx * dx + dy * dy);
            if (!float.IsFinite(r) || r <= 0f || r > reach) continue;
            float n = lobes.Of(MathF.Atan2(dy, dx));
            float falloff = r <= rim ? r / rim : reach > rim ? (reach - r) / (reach - rim) : 0f;
            float gust = BlastSpeed * (1f + Ragged * n) * falloff;
            s.Vx[c] = Math.Clamp(s.Vx[c] + dx / r * gust, -MaxAir, MaxAir);
            s.Vy[c] = Math.Clamp(s.Vy[c] + dy / r * gust, -MaxAir, MaxAir);
            if (r > radius && r <= rim)
            {
                s.Lift[c] = MathF.Min(s.Lift[c] + s.Depth[c] * LiftGain * (1f + Ragged * n), s.Depth[c] * LiftCap);
                s.Lifted |= s.Lift[c] > 0f;
            }
            Wake(s, c);
        }
    }

    /// <summary>Column <paramref name="c"/> moves: the air's rect grows to hold it.</summary>
    private static void Wake(GroundMistState s, int c)
    {
        int x = c % Side, y = c / Side;
        if (!s.Air) { s.Ax0 = s.Ax1 = x; s.Ay0 = s.Ay1 = y; s.Air = true; return; }
        s.Ax0 = Math.Min(s.Ax0, x); s.Ax1 = Math.Max(s.Ax1, x);
        s.Ay0 = Math.Min(s.Ay0, y); s.Ay1 = Math.Max(s.Ay1, y);
    }

    /// <summary><paramref name="dt"/> seconds of the air, in steps short enough to carry no column further than
    /// <see cref="MaxCourant"/> of an edge: it coasts and turns, drags to a stop, and carries the mist. True if any moved.</summary>
    private static bool Air(GroundMistState s, float dt)
    {
        if (!s.Air) return LiftFalls(s, dt);
        int n = RustHost.P17AsMistAirSubsteps(dt, s.AirTop);
        float h = dt / n;
        for (int k = 0; k < n && s.Air; k++)
        {
            Carry(s, h);
            Coast(s, h);
        }
        LiftFalls(s, dt);
        return true;
    }

    /// <summary>The thrown-up height falls back over <see cref="LiftTau"/>; true while any stands.</summary>
    private static bool LiftFalls(GroundMistState s, float dt)
    {
        if (!s.Lifted) return false;
        s.Lifted = RustHost.P17AsMistLiftFalls(s.Depth, s.Lift, dt);
        return true;
    }

    /// <summary>One step of the air carrying the mist and its lift across each linked edge, backed by Rust.</summary>
    private static void Carry(GroundMistState s, float h)
    {
        var airBox = new RustP17MistBox { X0 = s.Ax0, X1 = s.Ax1, Y0 = s.Ay0, Y1 = s.Ay1 };
        RustP17MistBox b = RustHost.P17AsMistAirCarry(
            s.Floor, s.Link, s.Vx, s.Vy, s.Depth, s.Lift, s.Spare, s.Target, airBox, h);
        ExpandBox(ref s.Mx0, ref s.Mx1, ref s.My0, ref s.My1, b.X0, b.X1, b.Y0, b.Y1);
        s.UniformDepth = false;
    }

    /// <summary>One step of the air carrying itself, dragging, and shrinking its active rect, backed by Rust.</summary>
    private static void Coast(GroundMistState s, float h)
    {
        var airBox = new RustP17MistBox { X0 = s.Ax0, X1 = s.Ax1, Y0 = s.Ay0, Y1 = s.Ay1 };
        RustP17MistCoastOut res = RustHost.P17AsMistAirCoast(
            s.Floor, s.Gx, s.Gy, s.Vx, s.Vy, s.Nx, s.Ny, airBox, h);
        s.Air = res.Any != 0;
        s.AirTop = res.AirTop;
        if (s.Air) { s.Ax0 = res.AirBox.X0; s.Ax1 = res.AirBox.X1; s.Ay0 = res.AirBox.Y0; s.Ay1 = res.AirBox.Y1; }
    }

    /// <summary>A blast's unevenness around its point: three lobes whose phases its position seeds.</summary>
    private readonly struct Lobes
    {
        private readonly float _a, _b, _c;

        public Lobes(Vector3 at)
            => RustHost.P17AsMistLobesPhases(at, out _a, out _b, out _c);

        /// <summary>The unevenness toward <paramref name="angle"/>, from -1 to 1.</summary>
        public float Of(float angle) => RustHost.P17AsMistLobesOf(_a, _b, _c, angle);
    }
}
