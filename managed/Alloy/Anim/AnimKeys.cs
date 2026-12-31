using System;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// The two pieces of the engine's key sampler, which the pose step has in Rust and the turn of a head takes from here:
/// <c>NewController::GetKeyIndexAndAlpha</c> @0x4980e0 and <c>slerp</c> @0x5b6500, backed by
/// <c>cx_core::alloy_sims_core</c>. Allocation-free.
/// </summary>
internal static unsafe class AnimKeys
{
    /// <summary><c>NewController::GetKeyIndexAndAlpha</c>: <paramref name="idx"/> is 0 at or before the first
    /// key, <paramref name="n"/> past the last, else the first index whose key time reaches
    /// <paramref name="t"/>; <paramref name="alpha"/> is the position inside <c>[times[idx-1], times[idx]]</c>.</summary>
    internal static void Key(float* times, int n, float t, out int idx, out float alpha)
        => RustHost.P17AsAnimKey(times, n, t, out idx, out alpha);

    /// <summary>
    /// <c>slerp(Quaternion a, Quaternion const&amp; b, float w)</c> @0x5b6500, transcribed in Rust.
    /// Shortest arc by negating <paramref name="a"/>, preserving both exact escapes and no renormalisation.
    /// </summary>
    internal static Quat Slerp(Quat a, Quat b, float w)
    {
        RustP17QuatWxyz r = RustHost.P17AsAnimSlerp(
            new RustP17QuatWxyz { W = a.W, X = a.X, Y = a.Y, Z = a.Z },
            new RustP17QuatWxyz { W = b.W, X = b.X, Y = b.Y, Z = b.Z },
            w);
        return new Quat { W = r.W, X = r.X, Y = r.Y, Z = r.Z };
    }
}
