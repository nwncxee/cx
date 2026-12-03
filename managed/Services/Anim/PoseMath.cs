using System;
using System.Numerics;
using CX.Engine;
using CX.Framework;

namespace CX.Services.Anim;

/// <summary>The pose layer's shared maths and part access: springs, the two-bone solve, and the engine's
/// w-first part rotations. Math delegates to Rust (`cx_core::pose_math`); part access goes through <see cref="PoseRig"/>.</summary>
internal static unsafe class PoseMath
{
    internal static void Smooth(ref float x, ref float v, float target, float dt, float time)
        => RustHost.AnimSmoothCd(ref x, ref v, target, dt, time);

    internal static void Smooth(ref Vector2 x, ref Vector2 v, Vector2 target, float dt, float time)
    {
        RustHost.AnimSmoothCd(ref x.X, ref v.X, target.X, dt, time);
        RustHost.AnimSmoothCd(ref x.Y, ref v.Y, target.Y, dt, time);
    }

    internal static void Wobble(ref float x, ref float v, float omega, float zeta, float dt)
        => RustHost.AnimWobble(ref x, ref v, omega, zeta, dt);

    internal static void Wobble(ref Vector2 x, ref Vector2 v, float omega, float zeta, float dt)
    {
        RustHost.AnimWobble(ref x.X, ref v.X, omega, zeta, dt);
        RustHost.AnimWobble(ref x.Y, ref v.Y, omega, zeta, dt);
    }

    internal static bool TwoBone(Vector3 h, Vector3 k, Vector3 a, Vector3 t, Vector3 fwd, out Quaternion r1, out Quaternion r2)
        => RustHost.AnimTwoBone(h, k, a, t, fwd, out r1, out r2);

    internal static float Soften(float c, float animated, float reach) => RustHost.AnimSoften(c, animated, reach);

    internal static Quaternion Arc(Vector3 u, Vector3 v) => RustHost.AnimArc(u, v);

    internal static Quaternion Tip(Vector3 right, Vector3 fwd, float r, float f) => RustHost.AnimTip(right, fwd, r, f);

    internal static void World(IntPtr part, out Vector3 pos, out Quaternion rot) => PoseRig.World(part, out pos, out rot);

    internal static Vector3 Log(Quaternion q) => RustHost.AnimLog(q);

    internal static Quaternion Exp(Vector3 r) => RustHost.AnimExp(r);

    internal static Quaternion Local(IntPtr part) => PoseRig.Local(part);

    internal static void SetLocal(IntPtr part, Quaternion q) => PoseRig.SetLocal(part, Quaternion.Normalize(q));
}
