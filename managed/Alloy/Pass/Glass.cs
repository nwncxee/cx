using CX.Framework;

namespace CX.Alloy;

/// <summary>The <c>glass</c> group: materials that declare <c>CxTransmission</c>. Touched from
/// <see cref="RenderCommands.Register"/> so the group declares at Initialize on the main thread.</summary>
internal static class Glass
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled;
    internal static readonly Knob<int> Layers;

    static Glass()
    {
        G = KnobGroup.Declare("glass", "Graphics", "Environment", master: "Glass",
            masterHelp: "Draws glass that a module or hak has set up for it: tinted, frosted and bending what is behind it. Off, those surfaces are plain transparent ones. Other windows are not affected.",
            masterTier: Tier.User, order: 650, title: "Glass", alloyOnly: true);
        Enabled = G.Master!.AllowServer();
        G.Status = AlloyRenderer.VkGlassDescribe;

        Layers = G.Slider("layers", "Glass seen through glass", 1, RustHost.GlassMaxLayers, 1, 4,
            tier: Tier.Advanced, effect: Effect.Live,
            help: "How many panes in a row still show each other. Each one costs another copy of the picture, and only where panes overlap.")
            .Ladder(Quality.Effects, 2, 3, 4, 6);
    }

    /// <summary>Is the glass class drawn? Off, or with its pass refused, a material that declares <c>CxTransmission</c> is
    /// classed by its texture and its alpha like any other.</summary>
    internal static bool Draws => Enabled.V && !AlloyRenderer.VkGlassFailed;
}
