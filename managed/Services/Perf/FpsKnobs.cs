using CX.Framework;
using CX.Ui;

namespace CX.Services.Perf;

/// <summary>The <c>fps</c> group: the master is the overlay's visibility and persists; <see cref="Text"/> is the
/// readout's own size (14 unless set), typeface and outline; <see cref="Scale"/>, <see cref="Opacity"/>,
/// <see cref="AboveNui"/>, and <see cref="Placement"/> control the overlay's frame and position.</summary>
internal static class FpsKnobs
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled;
    internal static readonly Knob<float> Scale;
    internal static readonly Knob<float> Opacity;
    internal static readonly Knob<bool> AboveNui;
    internal static readonly Knob<string> Anchor;
    internal static readonly WindowPlacement Placement;
    internal static readonly TextStyle Text;

    static FpsKnobs()
    {
        G = KnobGroup.Declare("fps", "Interface", "Windows & HUD", master: "Show FPS and ping", masterDefault: false,
            masterHelp: "Displays your frame rate, frame time, and server ping in the top-right corner.",
            masterChanged: FpsOverlayService.VisibilityChanged, order: 207, title: "FPS & ping overlay");
        Enabled = G.Master!.AllowServer();
        Scale = G.Slider("scale", "Overlay scale", 0.75f, 2.5f, 0.05f, 1f, "x", Tier.Advanced,
            help: "Scales the FPS and ping overlay.").AllowServer();
        Opacity = G.Slider("opacity", "Background opacity", 0f, 1f, 0.05f, 0.65f, "", Tier.Advanced,
            help: "Background opacity of the FPS and ping overlay. Set to 0 for text only.").AllowServer();
        AboveNui = G.Toggle("abovenui", Window.AboveNuiLabel, false, Tier.Advanced,
            help: Window.AboveNuiHelp).AllowServer();
        Anchor = G.Dropdown("anchor", "Anchor point", UiAnchor.ModeKeys, UiAnchor.ModeAuto, UiAnchor.ModeLabels,
            tier: Tier.Advanced, help: UiAnchor.AnchorHelp, changed: FpsOverlayService.Reanchor).AllowServer();
        Placement = new WindowPlacement(G, anchor: Anchor);
        G.Section("Text");
        Text = new TextStyle(G, "the readout", size: 14, changed: FpsOverlayService.FaceChanged, tier: Tier.Advanced);
    }
}
