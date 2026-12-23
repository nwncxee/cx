using System;
using CX.Framework;

namespace CX.Services.Anim;

/// <summary>
/// The playback-rate half of stride matching, backed by Rust (<c>cx_core::legs_core</c> / <c>cx_host::services::anim_bridge</c>).
/// </summary>
internal static class Stride
{
    internal const int TrackedRuns = 4;

    internal static float LockedTime(float own, float ownLength, float body, float bodyLength, float lead, bool looping)
        => RustHost.AnimStrideLockedTime(own, ownLength, body, bodyLength, lead, looping);

    internal static bool SelfCheck()
        => LockedTime(1.7f, 2.4f, 0.1f, 1.2f, 0f, true) == 1.7f && LockedTime(0.2f, 2.4f, 2.3f, 1.2f, 0f, true) == 0.2f
        && MathF.Abs(LockedTime(0.5f, 1.2f, 0.9f, 1.2f, 0.1f, true) - 0.8f) < 1e-5f
        && MathF.Abs(LockedTime(0.5f, 1.2f, 0.05f, 1.2f, 0.1f, true) - 1.15f) < 1e-5f
        && LockedTime(0.5f, 1.2f, 0.05f, 1.2f, 0.1f, false) == 0f;

    internal static float EngineRate(ReadOnlySpan<PoseService.RunRate> rates, RunRef r)
    {
        float cur = r.Rate;
        long id = r.Id;
        for (int k = 0; k < TrackedRuns; k++)
            if (rates[k].Id == id) return cur == rates[k].Written ? rates[k].Engine : cur;
        return cur;
    }
}
