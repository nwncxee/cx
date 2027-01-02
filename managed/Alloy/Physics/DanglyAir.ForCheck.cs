using System.Numerics;
using CX.Framework;

namespace CX.Alloy.Physics;

/// <summary>The air the automatic dangly motions move in (docs/spec/dangly-motions.md, section 5a), backed by
/// <c>cx_core::alloy_sims_core</c>. Pure and allocation-free; sampled once per joint per frame.</summary>
public static class DanglyAir
{
    /// <summary>The air's velocity at <paramref name="at"/> (world, metres per second) at time
    /// <paramref name="t"/> seconds: <paramref name="mean"/> carried through the gust envelope, plus
    /// turbulence scaled by <paramref name="field"/> (0 = the steady mean, 1 = the full field).</summary>
    public static Vector3 At(Vector3 at, float t, Vector3 mean, float field)
        => RustHost.P17AsDanglyAirAt(at, t, mean, field);
}
