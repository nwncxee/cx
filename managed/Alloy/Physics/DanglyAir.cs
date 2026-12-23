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

    /// <summary>The air's velocity at <paramref name="at"/> (world, metres per second) at time
    /// <paramref name="t"/> seconds: <paramref name="mean"/> carried through the gust envelope, plus
    /// turbulence scaled by <paramref name="field"/> (0 = the steady mean, 1 = the full field).</summary>
    public static Vector3 At(Vector3 at, float t, Vector3 mean, float field)
        => RustHost.P17AsDanglyAirAt(at, t, mean, field);
}
