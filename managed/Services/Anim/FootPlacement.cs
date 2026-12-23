using System;
using System.Numerics;
using CX.Framework;

namespace CX.Services.Anim;

/// <summary>
/// Foot placement on uneven floors, backed by Rust (<c>cx_core::legs_core</c> / <c>cx_host::services::anim_bridge</c>).
/// </summary>
internal static unsafe class FootPlacement
{
    internal const float MinLift = 1e-4f;
    internal const float StairWeight = 0.5f;

    internal struct Feet
    {
        public float OffR, OffL;
        public Quaternion TiltR, TiltL;
    }

    internal static float SwingTarget(float under, float land, float u) => RustHost.AnimFpSwingTarget(under, land, u);

    internal struct FootCast
    {
        public Vector2 At;
        public float RefZ, FloorZ, ToeZ, HeelZ, Age;
        public bool Valid;
        public int Slopes, Count;
    }

    internal static float Weight(ref float grade, ref float moving, Vector3 moved, float dt, float scale)
        => RustHost.AnimFpWeight(ref grade, ref moving, moved, dt, scale);

    internal static Quaternion FootTilt(Vector3 fwd, Vector3 right, float f, float s)
        => RustHost.AnimFpTilt(fwd, right, f, s);
}
