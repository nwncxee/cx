using System;
using System.Numerics;

namespace CX.Alloy.Physics;

/// <summary>The air the automatic dangly motions move in (docs/spec/dangly-motions.md, section 5a): a mean
/// wind in metres per second, gust fronts the mean wind carries across the area, and turbulence on the
/// scale of a bush. Pure and allocation-free; sampled once per joint per frame.</summary>
public static class DanglyAir
{
    /// <summary>Metres per second per unit of the engine's base wind: an area set to weak wind blows 1 unit
    /// (<c>CNWArea::SetWind</c>), a light breeze; strong blows 2, a fresh one.</summary>
    public const float SpeedPerUnit = 3.5f;

    /// <summary>Metres per second per unit of the engine's point-source wind: a moving creature pushes
    /// <c>creaturewindintensity</c> (2.5) units at its centre, tapering to nothing a metre out.</summary>
    public const float PointSpeed = 6f;

    /// <summary>How far a gust swings the mean speed either way, and how strong the turbulence is against
    /// the gusting speed.</summary>
    internal const float GustDepth = 0.6f, TurbDepth = 0.35f;

    /// <summary>Gust fronts: three wavenumbers (rad/m) along the wind with a cross-wind skew each, weighted
    /// to sum to 1 -- fronts 30, 13 and 6 m apart, so a field of bushes takes a gust as a travelling wave.</summary>
    private static readonly Vector4[] Fronts =
    {
        new(0.21f, 0.13f, 0f, 0.55f), new(0.47f, -0.29f, 1.3f, 0.3f), new(1.1f, 0.7f, 4.1f, 0.15f),
    };

    /// <summary>Turbulence: three eddies from 0.4 to 2.2 Hz, each a plane wave of its own direction (xyz,
    /// rad/m) and rate (w, rad/s), weighted to sum to 1, so neighbouring cards do not move as one.</summary>
    private static readonly Vector4[] Eddies =
    {
        new(0.7f, 0.9f, 0.5f, 2.7f), new(-1.5f, 1.9f, 0.8f, 6.3f), new(3.3f, -2.0f, 3.6f, 14.1f),
    };
    private static readonly float[] EddyWeight = { 0.5f, 0.3f, 0.2f };

    /// <summary>The air's velocity at <paramref name="at"/> (world, metres per second) at time
    /// <paramref name="t"/> seconds: <paramref name="mean"/> carried through the gust envelope, plus
    /// turbulence scaled by <paramref name="field"/> (0 = the steady mean, 1 = the full field).</summary>
    public static Vector3 At(Vector3 at, float t, Vector3 mean, float field)
    {
        var flat = new Vector2(mean.X, mean.Y);
        float s = flat.Length();
        if (!(s > 1e-4f)) return Vector3.Zero;
        Vector2 d = flat / s;
        var p = new Vector2(-d.Y, d.X);
        float along = at.X * d.X + at.Y * d.Y, across = at.X * p.X + at.Y * p.Y;
        float speed = s * (1f + field * GustDepth * Gust(along - s * t, across));
        float turb = field * TurbDepth * speed;
        var dir = new Vector3(d.X, d.Y, 0f);
        var side = new Vector3(p.X, p.Y, 0f);
        return dir * (speed + turb * Eddy(at, t, 0f)) + side * (turb * Eddy(at, t, 2.1f))
             + Vector3.UnitZ * (0.3f * turb * Eddy(at, t, 4.7f));
    }

    /// <summary>Part-local precomputed wind terms so joints evaluate linear phase offsets without libm <c>Sin</c> calls.</summary>
    internal readonly struct PartWind
    {
        public readonly Vector3 BaseDir, BaseSide, BaseZ;
        public readonly Vector3 EddyPhases;
        public readonly float Turb, Speed;
        public readonly bool Active, HasTurb;

        public PartWind(Vector3 dir, Vector3 side, float speed, float turb, Vector3 eddyPhases, bool active, bool hasTurb)
        {
            BaseDir = dir; BaseSide = side; BaseZ = Vector3.UnitZ;
            Speed = speed; Turb = turb; EddyPhases = eddyPhases; Active = active; HasTurb = hasTurb;
        }
    }

    private static readonly Vector3 EddyVec0 = new(Eddies[0].X, Eddies[0].Y, Eddies[0].Z);
    private static readonly Vector3 EddyVec1 = new(Eddies[1].X, Eddies[1].Y, Eddies[1].Z);
    private static readonly Vector3 EddyVec2 = new(Eddies[2].X, Eddies[2].Y, Eddies[2].Z);
    private static readonly float[] Cos21 = { MathF.Cos(2.1f), MathF.Cos(4.2f), MathF.Cos(6.3f) };
    private static readonly float[] Sin21 = { MathF.Sin(2.1f), MathF.Sin(4.2f), MathF.Sin(6.3f) };
    private static readonly float[] Cos47 = { MathF.Cos(4.7f), MathF.Cos(9.4f), MathF.Cos(14.1f) };
    private static readonly float[] Sin47 = { MathF.Sin(4.7f), MathF.Sin(9.4f), MathF.Sin(14.1f) };

    /// <summary>Sample the gust envelope and base eddy phases once per part at <paramref name="origin"/>,
    /// returning precomputed terms for per-joint linear phase offsets via <see cref="AtPart"/>.</summary>
    internal static PartWind SamplePart(Vector3 origin, float t, Vector3 mean, float field)
    {
        var flat = new Vector2(mean.X, mean.Y);
        float s = flat.Length();
        if (!(s > 1e-4f)) return default;
        Vector2 d = flat / s;
        var p = new Vector2(-d.Y, d.X);
        var dir = new Vector3(d.X, d.Y, 0f);
        var side = new Vector3(p.X, p.Y, 0f);
        if (field <= 0f) return new PartWind(dir, side, s, 0f, default, active: true, hasTurb: false);
        float along = origin.X * d.X + origin.Y * d.Y, across = origin.X * p.X + origin.Y * p.Y;
        float speed = s * (1f + field * GustDepth * Gust(along - s * t, across));
        float turb = field * TurbDepth * speed;
        var phases = new Vector3(
            Eddies[0].W * t + Vector3.Dot(EddyVec0, origin),
            Eddies[1].W * t + Vector3.Dot(EddyVec1, origin),
            Eddies[2].W * t + Vector3.Dot(EddyVec2, origin));
        return new PartWind(dir, side, speed, turb, phases, active: true, hasTurb: turb != 0f);
    }

    /// <summary>Evaluate the pre-sampled part wind at joint offset <paramref name="delta"/> from the part origin
    /// using cheap linear phase offsets instead of 12 <c>MathF.Sin</c> calls per joint.</summary>
    internal static Vector3 AtPart(in PartWind w, Vector3 delta)
    {
        if (!w.Active) return Vector3.Zero;
        if (!w.HasTurb) return w.BaseDir * w.Speed;
        FastSinCos(w.EddyPhases.X + Vector3.Dot(EddyVec0, delta), out float s0, out float c0);
        FastSinCos(w.EddyPhases.Y + Vector3.Dot(EddyVec1, delta), out float s1, out float c1);
        FastSinCos(w.EddyPhases.Z + Vector3.Dot(EddyVec2, delta), out float s2, out float c2);
        float e0 = EddyWeight[0] * s0 + EddyWeight[1] * s1 + EddyWeight[2] * s2;
        float e1 = EddyWeight[0] * (s0 * Cos21[0] + c0 * Sin21[0])
                 + EddyWeight[1] * (s1 * Cos21[1] + c1 * Sin21[1])
                 + EddyWeight[2] * (s2 * Cos21[2] + c2 * Sin21[2]);
        float e2 = EddyWeight[0] * (s0 * Cos47[0] + c0 * Sin47[0])
                 + EddyWeight[1] * (s1 * Cos47[1] + c1 * Sin47[1])
                 + EddyWeight[2] * (s2 * Cos47[2] + c2 * Sin47[2]);
        return w.BaseDir * (w.Speed + w.Turb * e0) + w.BaseSide * (w.Turb * e1)
             + w.BaseZ * (0.3f * w.Turb * e2);
    }

    private static void FastSinCos(float x, out float sin, out float cos)
    {
        const float InvTau = 1f / MathF.Tau;
        const float B = 4f / MathF.PI;
        const float C = -4f / (MathF.PI * MathF.PI);
        float w = x - MathF.Round(x * InvTau) * MathF.Tau;
        float ys = B * w + C * w * MathF.Abs(w);
        sin = 0.225f * (ys * MathF.Abs(ys) - ys) + ys;
        float wc = w + MathF.PI * 0.5f;
        if (wc > MathF.PI) wc -= MathF.Tau;
        float yc = B * wc + C * wc * MathF.Abs(wc);
        cos = 0.225f * (yc * MathF.Abs(yc) - yc) + yc;
    }

    /// <summary>The gust envelope at a point <paramref name="carried"/> metres down the wind from where the
    /// pattern started (so <c>along - speed * t</c>): in [-1, 1], and frozen in the moving air.</summary>
    internal static float Gust(float carried, float across)
    {
        float g = 0f;
        foreach (Vector4 f in Fronts) g += f.W * MathF.Sin(f.X * carried + f.Y * across + f.Z);
        return g;
    }

    /// <summary>One axis of the turbulence, in [-1, 1]; <paramref name="phase"/> decorrelates the axes.</summary>
    private static float Eddy(Vector3 at, float t, float phase)
    {
        float e = 0f;
        for (int i = 0; i < Eddies.Length; i++)
        {
            Vector4 k = Eddies[i];
            e += EddyWeight[i] * MathF.Sin(k.W * t + k.X * at.X + k.Y * at.Y + k.Z * at.Z + phase * (i + 1));
        }
        return e;
    }
}
