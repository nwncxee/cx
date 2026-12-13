using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// The engine's own quaternion/Euler arithmetic, backed by <c>cx_core::alloy_sims_core</c>;
/// <c>Quaternion</c> is (w, x, y, z), like <see cref="CX.Engine.Quat"/>. Hot: no allocation, nothing virtual.
/// </summary>
internal static partial class BehaviorMath
{
    /// <summary>The engine's own degree/radian constants (<c>DegToRad</c> @0x5b3100 and the literal
    /// <c>57.295776</c> its Euler extractors multiply by) -- not <c>180/pi</c> to the last bit.</summary>
    internal const float Deg2Rad = 0.017453292f;
    /// <inheritdoc cref="Deg2Rad"/>
    internal const float Rad2Deg = 57.295776f;

    internal static readonly Quat Identity = new() { W = 1f, X = 0f, Y = 0f, Z = 0f };

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static RustP17QuatWxyz Pack(in Quat q) => new() { W = q.W, X = q.X, Y = q.Y, Z = q.Z };

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static Quat Unpack(RustP17QuatWxyz q) => new() { W = q.W, X = q.X, Y = q.Y, Z = q.Z };

    /// <summary><c>operator*(Quaternion const&amp;, Quaternion const&amp;)</c> @0x5b5c30 -- the Hamilton
    /// product, in the engine's own term grouping.</summary>
    internal static Quat Mul(in Quat a, in Quat b) => Unpack(RustHost.P17AsBehQuatMul(Pack(a), Pack(b)));

    /// <summary><c>operator*(Quaternion const&amp;, Vector const&amp;)</c> @0x5b5e40 -- rotate
    /// <paramref name="v"/> by <paramref name="q"/>, preserving the engine's three early-outs.</summary>
    internal static Vector3 Rotate(in Quat q, in Vector3 v) => RustHost.P17AsBehQuatRotate(Pack(q), v);

    /// <summary><c>YawPitchRoll(yaw, pitch, roll)</c> @0x5b6690 -- degrees, composed
    /// <c>qZ(yaw) * qX(pitch) * qY(roll)</c>, skipping exact zero terms.</summary>
    internal static Quat YawPitchRoll(float yaw, float pitch, float roll)
        => Unpack(RustHost.P17AsBehYawPitchRoll(yaw, pitch, roll));

    /// <summary><c>dot(Quaternion const&amp;, Quaternion const&amp;)</c> @0x5b6280.</summary>
    internal static float Dot(in Quat a, in Quat b) => RustHost.P17AsBehQuatDot(Pack(a), Pack(b));

    /// <summary><c>slerp(Quaternion, Quaternion const&amp;, float)</c> @0x5b6500 -- forwards to <see cref="AnimKeys.Slerp"/>.</summary>
    internal static Quat Slerp(in Quat a, in Quat b, float t) => AnimKeys.Slerp(a, b, t);

    /// <summary><c>normalize(Quaternion)</c> @0x5b6440 -- unit length is left alone; degenerate/NaN becomes identity.</summary>
    internal static Quat Normalize(in Quat q) => Unpack(RustHost.P17AsBehQuatNormalize(Pack(q)));

    /// <summary><c>Yaw(Quaternion const&amp;)</c> @0x5b68b0 -- degrees about Z.</summary>
    internal static float Yaw(in Quat q) => RustHost.P17AsBehQuatYaw(Pack(q));

    /// <summary><c>Pitch(Quaternion const&amp;)</c> @0x5b69b0 -- degrees about X.</summary>
    internal static float Pitch(in Quat q) => RustHost.P17AsBehQuatPitch(Pack(q));

    /// <summary><c>Roll(Quaternion)</c> @0x5b6ac0 -- degrees about Y.</summary>
    internal static float Roll(in Quat q) => RustHost.P17AsBehQuatRoll(Pack(q));

    /// <summary>The camera solvers' own expansion of <c>q * +Z</c>.</summary>
    internal static Vector3 Forward(in Quat q) => RustHost.P17AsBehQuatForward(Pack(q));

    /// <summary>The clamp every camera-follow axis uses: <c>max(min(v, hi), lo)</c>.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static float Clamp(float v, float lo, float hi) => RustHost.P17AsBehClamp(v, lo, hi);

    /// <summary>The engine's round-half-up, overflow-safe for extreme/NaN inputs.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int Round(float v) => RustHost.P17AsBehRound(v);

    /// <summary><c>Yaw(Vector const&amp;)</c> @0x5b6cc0 -- bearing in degrees (<c>+Y = 0</c>, <c>+X = -90</c>).</summary>
    internal static float YawOf(in Vector3 v) => RustHost.P17AsBehYawOf(v);

    /// <summary><c>cross(Vector const&amp;, Vector const&amp;)</c> @0x5b3aa0, for the navigate solver's strafe axis.</summary>
    internal static Vector3 Cross(in Vector3 a, in Vector3 b) => RustHost.P17AsBehCross(a, b);
}
