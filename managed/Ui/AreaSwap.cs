using System.Diagnostics;
using CX.Alloy;
using CX.Framework;

namespace CX.Ui;

/// <summary>The area-change effect (<c>ui.areaswap</c>): in place of the engine's load screen, the area being left goes and
/// the next one comes, in the style picked, as the look (<c>cx_areachange</c>, which a server may ship its own of) draws it. When it stands is
/// <c>cx_core::ui::area_swap</c>'s; <c>GuiPassVk.AreaSwap</c> keeps the pictures and draws. It only draws: the engine's
/// load and what the server hears are as they are without it. Past the area's first frame it stays for the load's wait
/// (<see cref="LoadProgress.WaitOwed"/>), whose words and input are the cover's (<c>LightmapBake.Hold</c>).</summary>
internal static class AreaSwap
{
    private sealed class AreaSwapPhase
    {
        public RustAreaSwapState Rust;
        public RustAreaSwapOut Now;
        public bool Covering;
    }

    private static AreaSwapPhase _s = new();

    /// <summary>The effect has the screen: the lighting cover and the compile notice stay down.</summary>
    internal static bool Covering => _s.Covering;

    /// <summary>The engine's load screen is not drawn: the effect, or the area it left, stands in its place.</summary>
    internal static bool HidesLoadScreen => _s.Now.Hide != 0;

    /// <summary>A style is picked, by the player or by the server.</summary>
    internal static bool On => UiKnobs.AreaSwap.V != 0 || UiKnobs.AreaSwap.Own == RustHost.AreaSwapStill;

    /// <summary>What this frame draws.</summary>
    internal static ref readonly RustAreaSwapOut Now => ref _s.Now;

    /// <summary>One frame, before its interface is drawn. Hot, zero-alloc but for the line a phase logs.</summary>
    internal static ref readonly RustAreaSwapOut Step(bool enabled, nint panel, bool world, ExtenderLog? log)
    {
        AreaSwapPhase s = _s;
        RustHost.LoadBarState(out _, out _, out float shown);
        var i = new RustAreaSwapIn
        {
            Now = Stopwatch.GetTimestamp(), Freq = Stopwatch.Frequency,
            Panel = (ulong)panel, Progress = shown / LoadScreen.EngineShare,
            Enabled = (byte)(enabled ? 1 : 0), World = (byte)(world ? 1 : 0), Waiting = (byte)(LoadScreen.Waiting ? 1 : 0),
            Style = (byte)UiKnobs.AreaSwap.V, Own = (byte)UiKnobs.AreaSwap.Own, Owed = (byte)(LoadProgress.WaitOwed ? 1 : 0),
        };
        s.Covering = RustHost.AreaSwapStep(ref s.Rust, in i, out s.Now);
        if (s.Now.Event != RustHost.AreaSwapNone) Say(s.Now.Event, s.Now.Time, log);
        return ref s.Now;
    }

    private static void Say(byte what, float at, ExtenderLog? log) => log?.Info(what switch
    {
        RustHost.AreaSwapLeft => "AreaSwap: leaving -- the effect is in the load screen's place",
        RustHost.AreaSwapArrived => $"AreaSwap: the new area comes {at:F2} s after leaving",
        RustHost.AreaSwapDone => $"AreaSwap: the new area is clear {at:F2} s after leaving",
        _ => $"AreaSwap: the load ended {at:F2} s after leaving with no area to show",
    });

    /// <summary>Drop the effect where it stands: its pictures were not drawn, or went with the device.</summary>
    internal static void Cancel() => _s = new AreaSwapPhase();

    /// <summary>Off-device: the mirrors are Rust's size, and the bridge carries a whole change (the timing's own cases are
    /// <c>cx_core</c>'s tests).</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AreaSwap.SelfCheck");
        check.Expect(RustHost.AreaSwapAbiMismatch() is null, $"the mirrors match Rust ({RustHost.AreaSwapAbiMismatch()})");
        check.Expect(UiKnobs.AreaSwap.Default == 0, "the effect is off until asked for");
        check.Expect(UiKnobs.AreaSwap.Values[^1] == RustHost.AreaSwapStill && UiKnobs.AreaSwap.Values.Length == UiKnobs.AreaSwap.Choices.Length,
            "the last style offered is the one that moves nothing");
        var st = new RustAreaSwapState();
        var i = new RustAreaSwapIn { Now = 1000, Freq = 1000, Enabled = 1, World = 1, Style = 1 };
        check.Expect(!RustHost.AreaSwapStep(ref st, in i, out RustAreaSwapOut o) && o.Keep == 1 && o.Shown == 0, "a world frame is kept and nothing is drawn");
        i = i with { Now = 1016, World = 0, Panel = 7 };
        check.Expect(RustHost.AreaSwapStep(ref st, in i, out o) && o.Promote == 1 && o.Event == RustHost.AreaSwapLeft && o.Shown == 1,
            "the load screen after it starts the effect");
        i = i with { Now = 1516, World = 1, Owed = 1 };
        check.Expect(RustHost.AreaSwapStep(ref st, in i, out o) && o.Event == RustHost.AreaSwapNone && o.Arrive == 0f, "a world frame with something still to wait for is not shown");
        i = i with { Now = 2016, Owed = 0 };
        check.Expect(RustHost.AreaSwapStep(ref st, in i, out o) && o.Event == RustHost.AreaSwapArrived && o.Time == 1f && o.Arrive > 0f, "the next world frame is the new area");
        i = i with { Now = 2116 };
        check.Expect(RustHost.AreaSwapStep(ref st, in i, out o) && o.Veil == 0f, "a tenth of a second later the interface is clear of it");
        i = i with { Now = 2516 };
        check.Expect(!RustHost.AreaSwapStep(ref st, in i, out o) && o.Shown == 0 && o.Event == RustHost.AreaSwapDone, "half a second later it is gone, the load screen still up");
        i = i with { Enabled = 0 };
        check.Expect(!RustHost.AreaSwapStep(ref st, in i, out o) && o.Keep == 0, "turned off, it keeps nothing");
        log.Info(check.Ok ? "AreaSwap.SelfCheck: passed" : "AreaSwap.SelfCheck: FAILED");
    }
}
