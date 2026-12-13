using System;
using System.Numerics;
using CX.Framework;

namespace CX.Alloy.Physics;

/// <summary>One part's vanilla state: the stepped positions and velocities per vertex, the step before (for
/// the interpolated draw), the previous world pose and the step accumulator.</summary>
public sealed class VanillaDanglyState
{
    public readonly Vector3[] Cur, Prev, Vel;
    public Vector3 PrevPos;
    public Quaternion PrevRot;
    public float Acc;
    public bool Seeded;

    public VanillaDanglyState(int verts) { Cur = new Vector3[verts]; Prev = new Vector3[verts]; Vel = new Vector3[verts]; }
}

/// <summary>The stock dangly solve, backed by <c>cx_core::alloy_sims_core::vanilla_dangly_run</c>, stepped at a
/// fixed rate and drawn interpolated so it looks the same at any frame rate.</summary>
public static class VanillaDangly
{
    /// <summary>The fixed step: what a 60 fps machine runs.</summary>
    public const float StepDt = 1f / 60f;

    /// <summary>Steps one frame may run before the rest of the accumulated time is dropped.</summary>
    public const int MaxSteps = 4;

    internal const float ConstraintMax = 255f;

    /// <summary>The stock solve's gains on its two terms: half the constraint times tightness as the spring,
    /// one and a half times period as the damping.</summary>
    internal const float StiffnessGain = 0.5f, DampingGain = 1.5f;

    /// <summary>What the stock solve multiplies the area's wind vector by before it drifts a vertex.</summary>
    internal const float WindScale = 20f;

    /// <summary>Advance <paramref name="s"/> by <paramref name="dt"/> and write the drawn positions (node space)
    /// into <paramref name="dst"/>. Returns the largest vertex move against the previous draw, or
    /// <see cref="float.PositiveInfinity"/> when the part teleported.</summary>
    public static float Run(ReadOnlySpan<Vector3> rest, ReadOnlySpan<float> constraints, float displacement,
                            float tightness, float period, VanillaDanglyState s, Vector3 worldPos, Quaternion worldRot,
                            Vector3 wind, float dt, Span<Vector3> dst)
    {
        var hdr = new RustP17VanillaStateHeader
        {
            PrevPos = s.PrevPos,
            PrevRot = s.PrevRot,
            Acc = s.Acc,
            Seeded = s.Seeded ? (byte)1 : (byte)0,
        };
        float moved = RustHost.P17AsVanillaDanglyRun(
            rest, constraints, displacement, tightness, period,
            ref hdr, s.Cur, s.Prev, s.Vel, worldPos, worldRot, wind, dt, dst);
        s.PrevPos = hdr.PrevPos;
        s.PrevRot = hdr.PrevRot;
        s.Acc = hdr.Acc;
        s.Seeded = hdr.Seeded != 0;
        return moved;
    }

    /// <summary>How far, per axis, the stock solve lets a vertex of constraint <paramref name="c"/> stray from
    /// its rest position.</summary>
    internal static float Cap(float displacement, float c) => displacement * (1f - c / ConstraintMax);
}
