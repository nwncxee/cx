using CX.Framework;
using CX.Ui;

namespace CX.Services.Dialog;

/// <summary>The <c>dialog</c> group, read by <see cref="DialogService"/>: the master (off = the stock panel from
/// the next conversation node on, since it is live per node), the User rows, the Advanced fade and
/// <see cref="Text"/> rows (the window's own size / typeface / outline), and the rect as Hidden state, with
/// <see cref="Placed"/> false until a first move or resize so a fresh install takes the auto layout.</summary>
internal static class DialogKnobs
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, Lock, Justify, Anim, AboveNui, Placed;
    internal static readonly Knob<int> MaxHeight, FadeIn, FadeOut;
    internal static readonly Knob<float> X, Y, W;
    internal static readonly TextStyle Text;

    /// <summary>Breakpoint range (px): the content height past which the window stops stretching and scrolls.</summary>
    internal const int MaxHMin = 120, MaxHMax = 1600;
    /// <summary>Rect coordinates are screen px; the window clamps itself on-screen at every layout.</summary>
    private const float RectMax = 16384f;

    static DialogKnobs()
    {
        G = KnobGroup.Declare("dialog", "Interface", "Dialog", master: "Enable CX dialog window",
            masterHelp: "Replaces the stock conversation box with a resizable, scrollable CX window. Falls back to stock while the HUD is hidden (such as in cutscenes).",
            order: 240, title: "Dialog window");
        Enabled = G.Master!.AllowServer();
        Lock = G.Toggle("lock", "Lock position & size", false,
                        help: "Prevents moving or resizing the dialog window by accident.").AllowServer();
        MaxHeight = G.Slider("maxheight", "Max height before scrolling", MaxHMin, MaxHMax, 10, 320, "px",
                             help: "The window grows to fit dialog text up to this height, then adds a scrollbar.").AllowServer();
        Justify = G.Toggle("justify", "Justify dialog text", false,
                           help: "Aligns text evenly to both left and right edges instead of ragged right.",
                           changed: DialogService.Relayout).AllowServer();
        Anim = G.Toggle("anim", "Fade animations", true,
                        help: "Smoothly fades text in and out between dialog lines. Off switches lines immediately.").AllowServer();
        AboveNui = G.Toggle("abovenui", CX.Ui.Window.AboveNuiLabel, false, help: CX.Ui.Window.AboveNuiHelp).AllowServer();
        FadeIn = G.Slider("fadein", "Text fade-in time", 0, 500, 10, 180, "ms", Tier.Advanced,
                          help: "How long new dialog text takes to fade in when a line appears (0 is instant).").AllowServer();
        FadeOut = G.Slider("fadeout", "Text fade-out time", 0, 500, 10, 140, "ms", Tier.Advanced,
                           help: "How long previous dialog text takes to fade out before the next line appears (0 is instant).").AllowServer();
        G.Section("Text");
        Text = new TextStyle(G, "the dialog window", changed: DialogService.Relayout, tier: Tier.Advanced);
        X = G.Slider("x", "x", 0f, RectMax, 1f, 0f, tier: Tier.Hidden);
        Y = G.Slider("y", "y", 0f, RectMax, 1f, 0f, tier: Tier.Hidden);
        W = G.Slider("w", "w", 0f, RectMax, 1f, 0f, tier: Tier.Hidden);
        Placed = G.Toggle("placed", "placed", false, Tier.Hidden);
    }
}
