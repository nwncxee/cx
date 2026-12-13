using System;
using System.Numerics;
using CX.Framework;

namespace CX.Alloy.Physics;

/// <summary>The body a worn strand keeps out of: one capsule per rigid part of its wearer, in world space,
/// refilled every frame from the parts' own boxes, backed by <c>cx_core::alloy_sims_core</c>.</summary>
public sealed class DanglyBody
{
    public const int MaxCapsules = 32;

    /// <summary>How far a joint stays off a capsule's surface: the thickness of the strand around it.</summary>
    internal const float Clearance = 0.03f;

    /// <summary>A part thinner than this (world units) is a finger, an eye or a buckle, nothing a strand rests
    /// on; longer than <see cref="MaxLength"/>, a weapon or an effect, not a limb.</summary>
    internal const float MinRadius = 0.04f, MaxLength = 1.5f;

    internal readonly Vector3[] A = new Vector3[MaxCapsules], B = new Vector3[MaxCapsules];
    internal readonly float[] R = new float[MaxCapsules];
    public int Count;
    /// <summary>Parts offered past <see cref="MaxCapsules"/> since the last <see cref="Clear"/>.</summary>
    public int Dropped;

    public void Clear() { Count = 0; Dropped = 0; }

    /// <summary>Add the capsule inscribed along the longest axis of a part's own-space box
    /// <paramref name="lo"/>..<paramref name="hi"/>, its radius the box's thinnest half-width. False for a
    /// part too thin or too long to be a limb, or once the body is full.</summary>
    public bool AddBox(Vector3 lo, Vector3 hi, in Matrix4x4 world)
    {
        RustP17DanglyBodyBoxResult res = RustHost.P17AsDanglyBodyAddBox(lo, hi, in world, Count);
        if (res.Accepted == 0)
        {
            Dropped += res.Dropped;
            return false;
        }
        A[Count] = res.A;
        B[Count] = res.B;
        R[Count] = res.Radius;
        Count++;
        return true;
    }

    /// <summary>Every moving joint back out of each capsule it entered, the move added to <paramref name="shove"/>.
    /// A capsule the joint's own rest place <paramref name="target"/> is already inside -- the scalp a strand
    /// grows from -- does not hold it.</summary>
    internal void Push(Span<Vector3> x, ReadOnlySpan<Vector3> target, ReadOnlySpan<int> parent, int nj,
                       Span<Vector3> shove)
        => RustHost.P17AsDanglyBodyPush(A, B, R, Count, x, target, parent, nj, shove);

    /// <summary>The point of segment <paramref name="a"/>..<paramref name="b"/> nearest <paramref name="p"/>.</summary>
    internal static Vector3 Closest(Vector3 a, Vector3 b, Vector3 p)
        => RustHost.P17AsDanglyBodyClosest(a, b, p);
}
