using System.Numerics;
using CX.Framework;

namespace CX.Alloy.Physics;

/// <summary>The air the automatic dangly motions move in (docs/spec/dangly-motions.md, section 5a), backed by
/// <c>cx_core::alloy_sims_core</c>. Pure and allocation-free; sampled once per joint per frame.</summary>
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

    /// <summary>The air's velocity at <paramref name="at"/> (world, metres per second) at time
    /// <paramref name="t"/> seconds: <paramref name="mean"/> carried through the gust envelope, plus
    /// turbulence scaled by <paramref name="field"/> (0 = the steady mean, 1 = the full field).</summary>
    public static Vector3 At(Vector3 at, float t, Vector3 mean, float field)
        => RustHost.P17AsDanglyAirAt(at, t, mean, field);

    /// <summary>Part-local precomputed wind terms backed by <c>RustP17DanglyPartWind</c>.</summary>
    internal readonly struct PartWind
    {
        internal readonly RustP17DanglyPartWind Inner;
        public Vector3 BaseDir => Inner.BaseDir;
        public Vector3 BaseSide => Inner.BaseSide;
        public Vector3 BaseZ => Inner.BaseZ;
        public Vector3 EddyPhases => Inner.EddyPhases;
        public float Turb => Inner.Turb;
        public float Speed => Inner.Speed;
        public bool Active => Inner.Active != 0;
        public bool HasTurb => Inner.HasTurb != 0;

        internal PartWind(RustP17DanglyPartWind inner) => Inner = inner;
    }

    /// <summary>Sample the gust envelope and base eddy phases once per part at <paramref name="origin"/>,
    /// returning precomputed terms for per-joint linear phase offsets via <see cref="AtPart"/>.</summary>
    internal static PartWind SamplePart(Vector3 origin, float t, Vector3 mean, float field)
        => new(RustHost.P17AsDanglyAirSamplePart(origin, t, mean, field));

    /// <summary>Evaluate the pre-sampled part wind at joint offset <paramref name="delta"/> from the part origin.</summary>
    internal static Vector3 AtPart(in PartWind w, Vector3 delta)
        => RustHost.P17AsDanglyAirAtPart(in w.Inner, delta);

    /// <summary>The gust envelope at a point <paramref name="carried"/> metres down the wind from where the
    /// pattern started (so <c>along - speed * t</c>): in [-1, 1], and frozen in the moving air.</summary>
    internal static float Gust(float carried, float across)
        => RustHost.P17AsDanglyAirGust(carried, across);
}
