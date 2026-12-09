using System;
using CX.Framework;

namespace CX.Ui;

/// <summary>
/// Global UI motion feel driven by <c>ui.motion</c>: <c>full</c> (gentle glides and fades),
/// <c>crisp</c> (snappy 2x-tighter tactile settles, default), or <c>off</c> (zero-inertia instant snaps).
/// </summary>
public static class UiMotion
{
    public const string Full = "full", Crisp = "crisp", Off = "off";

    static UiMotion() => UiCategory.Declare();

    /// <summary>True unless <c>ui.motion</c> is <c>off</c>.</summary>
    public static bool Enabled => !string.Equals(UiKnobs.MotionKnob.V, Off, StringComparison.OrdinalIgnoreCase);

    /// <summary>True when smooth wheel scrolling is allowed.</summary>
    public static bool SmoothScroll => Enabled;

    /// <summary>Exponential decay multiplier: 1x in Full, 2x in Crisp, 0 in Off (snap immediately).</summary>
    public static float RateScale => UiKnobs.MotionKnob.V switch
    {
        Off => 0f,
        Full => 1f,
        _ => 2f,
    };

    /// <summary>Animation duration multiplier: 1x in Full, 0.5x in Crisp, 0 in Off (instant).</summary>
    public static float DurationScale => UiKnobs.MotionKnob.V switch
    {
        Off => 0f,
        Full => 1f,
        _ => 0.5f,
    };

    /// <summary>Compact tier byte mirrored to Rust NUI hooks: 0 = Off, 1 = Crisp, 2 = Full.</summary>
    internal static byte ModeByte => UiKnobs.MotionKnob.V switch
    {
        Off => 0,
        Full => 2,
        _ => 1,
    };

    /// <summary>Mirror the current <c>ui.motion</c> tier to Rust NUI scrollbar hooks.</summary>
    internal static void SyncToRust() => RustHost.NuiSetMotion(ModeByte);

    /// <summary>Scale a duration in seconds according to <c>ui.motion</c>.</summary>
    public static float ScaleSec(float seconds) => seconds <= 0f ? 0f : seconds * DurationScale;

    /// <summary>Scale an exponential decay rate (1/s) according to <c>ui.motion</c>; returns 0 when <c>off</c>.</summary>
    public static float ScaleRate(float rate) => rate <= 0f ? 0f : rate * RateScale;

    /// <summary>Off-device: verifies all three motion tiers.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "UiMotion.SelfCheck");
        string saved = UiKnobs.MotionKnob.V;
        try
        {
            UiKnobs.MotionKnob.SetTransient(Full);
            check.Expect(Enabled && SmoothScroll && RateScale == 1f && DurationScale == 1f && ModeByte == 2, "Full keeps 1x rates and durations");
            UiKnobs.MotionKnob.SetTransient(Crisp);
            check.Expect(Enabled && SmoothScroll && RateScale == 2f && DurationScale == 0.5f && ModeByte == 1, "Crisp tightens rates 2x and halves durations");
            UiKnobs.MotionKnob.SetTransient(Off);
            check.Expect(!Enabled && !SmoothScroll && RateScale == 0f && DurationScale == 0f && ModeByte == 0 && ScaleSec(0.2f) == 0f, "Off snaps immediately");
        }
        finally
        {
            UiKnobs.MotionKnob.SetTransient(saved);
        }
        log.Info(check.Ok ? "UiMotion.SelfCheck: passed" : "UiMotion.SelfCheck: FAILED");
    }
}
