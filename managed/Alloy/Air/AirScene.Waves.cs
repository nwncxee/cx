using System;
using System.Numerics;
using CX.Framework;

namespace CX.Alloy;

internal static partial class AirScene
{
    /// <summary>Maximum concurrent GPU shockwaves and continuous wake capsules uploaded per frame.</summary>
    internal const int MaxWaves = WorldImpulses.MaxSlots, MaxWakes = WorldImpulses.MaxSlots;

    /// <summary>Number of live GPU shockwaves seen by Air (0 when the air is off or Still).</summary>
    internal static int ActiveWaveCount
        => _s.Laid && On(_s) && !Air.Still ? WorldImpulses.ActiveWaveCount : 0;

    /// <summary>Number of live continuous wake capsules seen by Air (0 when the air is off or Still).</summary>
    internal static int ActiveWakeCount
        => _s.Laid && On(_s) && !Air.Still ? WorldImpulses.ActiveWakeCount : 0;

    /// <summary>Air-local response to a traveling projectile slipstream (swirls nearby air grains when Air is live).</summary>
    internal static void OnProjectileWake(Vector3 was, Vector3 now)
    {
        AirSceneState s = _s;
        if (!s.Laid || !On(s) || Air.Still) return;
        if (!RustHost.P19TailsAirVec3Finite(was) || !RustHost.P19TailsAirVec3Finite(now)) return;
        Stir(s, was, now);
    }

    /// <summary>Record a smooth GPU wake capsule for a traveling projectile's slipstream and stir local air grains.</summary>
    internal static void ProjectileWake(Vector3 was, Vector3 now, Vector3 tintSrgb)
    {
        WorldImpulses.ProjectileWake(was, now, tintSrgb);
        OnProjectileWake(was, now);
    }

    /// <summary>Pack active GPU shockwave parameters for Air self-checks. Hot: allocates nothing.</summary>
    internal static int PackWaves(Span<Vector4> pos, Span<Vector4> param, Span<Vector4> tint,
                                  Span<Vector4> reachA, Span<Vector4> reachB)
        => _s.Laid && On(_s) && !Air.Still
            ? WorldImpulses.PackWaves(pos, param, tint, reachA, reachB)
            : 0;

    /// <summary>Pack active continuous wake capsules for Air self-checks. Hot: allocates nothing.</summary>
    internal static int PackWakes(Span<Vector4> start, Span<Vector4> end, Span<Vector4> tint)
        => _s.Laid && On(_s) && !Air.Still
            ? WorldImpulses.PackWakes(start, end, tint)
            : 0;
}
