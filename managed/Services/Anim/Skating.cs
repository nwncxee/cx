using System;
using CX.Framework;

namespace CX.Services.Anim;

/// <summary>
/// The combat shuffle the engine never paces, backed by Rust (<c>cx_core::legs_core</c> / <c>cx_host::services::anim_bridge</c>).
/// </summary>
internal static class Skating
{
    internal static bool IsShuffle(int anim) => RustHost.AnimSkatingIsShuffle(anim);

    internal static float Speed(IntPtr creature, float measured) => RustHost.AnimSkatingSpeed(creature, measured);

    internal static float Speed(float gap, uint ms, float measured) => RustHost.AnimSkatingSpeed(gap, ms, measured);

    internal static bool SelfCheck()
    {
        if (!IsShuffle(0x18) || !IsShuffle(0x1b) || IsShuffle(0x17) || IsShuffle(0x1c) || IsShuffle(2)) return false;
        return MathF.Abs(Speed(0.6f, 512, 9f) - 1.171875f) < 1e-4f && MathF.Abs(Speed(0.6f, 0, 9f) - 9f) < 1e-4f;
    }
}
