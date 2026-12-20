using System;
using CX.Framework;

namespace CX.Ui;

/// <summary>The knobs both CX HUD panels (the action queue, the active effects) declare under the same keys and ranges:
/// the icon size, how rows wrap and overflow, the animation style and lengths, and the session-only preview. Rust
/// (<c>cx_host::services::hud</c>) reads all but <c>preview</c> by name into the panel's layout; <c>preview</c> reaches
/// it through <c>cxrs_*_set_preview</c>. <c>ui.motion</c> scales every length.</summary>
internal static class HudPanelKnobs
{
    internal static readonly string[] AnimNames = { "None", "Fade", "Slide", "Pop", "Slide + Fade" };
    internal static readonly int[] AnimValues =
        { RustHost.HudAnimNone, RustHost.HudAnimFade, RustHost.HudAnimSlide, RustHost.HudAnimPop, RustHost.HudAnimSlideFade };
    internal static readonly string[] OverflowNames = { "Grow", "Fade + scroll", "Pages", "Count" };
    internal static readonly int[] OverflowValues =
        { RustHost.HudOverflowGrow, RustHost.HudOverflowFadeScroll, RustHost.HudOverflowPages, RustHost.HudOverflowCount };
    /// <summary>Longest enter, exit or slide a slider offers, in ms.</summary>
    internal const int MaxMs = 2000;
    /// <summary>Slowest expiring pulse a slider offers, in ms per beat.</summary>
    internal const int MaxPulseMs = 3000;

    /// <summary>The <c>size</c> slider: one icon size, default and range for both panels.</summary>
    internal static Knob<int> IconSize(KnobGroup g, string help)
        => g.Slider("size", "Icon size", RustHost.HudIconPxMin, RustHost.HudIconPxMax, 2, RustHost.HudIconPx, "px", help: help);

    internal static readonly string[] DirectionNames = { "Right", "Left", "Down", "Up" };
    internal static readonly int[] DirectionValues = { RustHost.HudDirRight, RustHost.HudDirLeft, RustHost.HudDirDown, RustHost.HudDirUp };

    /// <summary>The <c>direction</c> dropdown: both panels grow the same way (<see cref="RustHost.HudDirDefault"/>) until
    /// you pick one.</summary>
    internal static Knob<int> Direction(KnobGroup g, string help)
        => g.Dropdown("direction", "Grow toward", DirectionValues, RustHost.HudDirDefault, DirectionNames, help: help);

    /// <summary>The <c>anchor</c> dropdown (#816's nine points, as the FPS overlay and the minimap have it): which screen
    /// point the panel's growth corner keeps its distance to when the game window resizes. The saved placement is that
    /// corner, a point (zero size), so Auto picks whichever of the nine points lies nearest it. A panel at home ignores it
    /// until it is moved, or until a point is picked, which pins it where it is (<see cref="WindowPlacement.Reanchor"/>).</summary>
    internal static Knob<string> Anchor(KnobGroup g, Action changed)
        => g.Dropdown("anchor", "Anchor point", UiAnchor.ModeKeys, UiAnchor.ModeAuto, UiAnchor.ModeLabels, tier: Tier.Advanced,
            help: "The screen point the panel keeps its distance to when the game window resizes, measured to the corner it grows from (where its first action or effect sits). Auto picks the nearest corner, edge middle or the centre whenever you move the panel, so one moved to the bottom right stays there on a bigger screen. Until you move it the panel keeps its home in the middle of the screen; picking a point pins it where it is.",
            changed: changed).AllowServer();

    /// <summary>The <c>overflow</c> dropdown.</summary>
    internal static Knob<int> Overflow(KnobGroup g, int def, string help)
        => g.Dropdown("overflow", "When there are too many", OverflowValues, def, OverflowNames, help: help);

    /// <summary>The <c>anim</c>, <c>enterms</c>, <c>exitms</c> and <c>slidems</c> rows, in an "Animation" section.</summary>
    internal static Motion Animation(KnobGroup g, string what, int enterMs, int exitMs, int slideMs)
    {
        g.Section("Animation");
        var anim = g.Dropdown("anim", "Animation", AnimValues, RustHost.HudAnimPop, AnimNames,
            help: $"How rows of {what} come and go. Fade: in and out. Slide: along the way the panel grows. Pop: scale up from small. Slide + Fade: both. None: no motion. Interface motion (ui.motion) scales every length, and Off stops all of it.");
        var enter = g.Slider("enterms", "Entrance length", 0, MaxMs, 10, enterMs, "ms", Tier.Advanced,
            help: $"How long a new row of {what} takes to arrive.");
        var exit = g.Slider("exitms", "Exit length", 0, MaxMs, 10, exitMs, "ms", Tier.Advanced,
            help: $"How long a row of {what} takes to leave.");
        var slide = g.Slider("slidems", "Slide and scroll length", 0, MaxMs, 10, slideMs, "ms", Tier.Advanced,
            help: $"How long rows of {what} take to slide to a new place when the order changes, and how long a scroll or page turn takes.");
        enter.ShowIf = exit.ShowIf = () => anim.V != RustHost.HudAnimNone;
        return new Motion(anim, enter, exit, slide);
    }

    /// <summary>The session-only <c>preview</c> toggle: off at every launch, never saved, never held by a server, and
    /// turned off when you leave the game.</summary>
    internal static Knob<bool> Preview(KnobGroup g, string what, string tables)
        => g.Toggle("preview", "Preview", false,
            help: $"Plays a made-up {what} on a loop so you can try the display, animation and overflow settings without waiting for the real thing. The rows are real entries from {tables}. Clicks do nothing in the preview. It turns itself off when you leave the game and is never saved; /{g.Name} preview 1 turns it on from chat.").Session();

    /// <summary>The animation rows one panel declared.</summary>
    internal sealed class Motion
    {
        internal readonly Knob<int> AnimStyle, EnterMs, ExitMs, SlideMs;

        internal Motion(Knob<int> anim, Knob<int> enterMs, Knob<int> exitMs, Knob<int> slideMs)
        {
            AnimStyle = anim; EnterMs = enterMs; ExitMs = exitMs; SlideMs = slideMs;
        }
    }
}
