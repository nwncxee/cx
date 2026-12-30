using CX.Framework;
using CX.Ui;
using CX.Services.Setup;

namespace CX.Services.CombatText;

/// <summary>The <c>combattext</c> group, read by <see cref="CombatTextService"/> and <see cref="FloatyTable"/>:
/// the master (off = the hook forwards and the stock floating text draws), the User rows, the Advanced banner
/// and <see cref="Text"/> rows (the numbers' own size / typeface / outline), and the pixel spacings. Vanilla's
/// two floating-text knobs are not duplicated -- the engine composes the strings, so stock settings apply.</summary>
internal static class CombatTextKnobs
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled;
    internal static readonly TextStyle Text;
    internal static readonly Knob<int> Max, Life, BannerLife, Rise, Stack, Lift;
    internal static readonly Knob<float> BannerSize;

    static CombatTextKnobs()
    {
        G = KnobGroup.Declare("combattext", "Interface", "Nameplates & Combat", master: "Enable CX combat text",
            masterHelp: "Draws crisp, outlined damage numbers and combat banners stacked neatly above each target. Off uses stock floating text.",
            parent: "nameplate.enabled", order: 222, title: "Combat text");
        Enabled = G.Master!.Ladder(SetupKnobs.Interface, false, true, true).AllowServer();
        Max = G.Slider("max", "Max numbers per target", 1, 16, 1, 6,
                       help: "Maximum damage numbers shown on one creature at once before older ones disappear.").AllowServer();
        Life = G.Slider("life", "Display duration", 200, 6000, 100, 1200, "ms",
                        help: "How long each damage number remains on screen.").AllowServer();
        BannerLife = G.Slider("bannerlife", "Banner duration", 200, 6000, 100, 1500, "ms", Tier.Advanced,
                              help: "How long combat callouts like *Sneak Attack!* stay visible.").AllowServer();
        BannerSize = G.Slider("bannersize", "Banner scale", 1f, 4f, 0.1f, 1.3f, "×", Tier.Advanced,
                              help: "Size of combat banners relative to regular damage numbers.", changed: CombatTextService.RequestPeakFace).AllowServer();
        Rise = G.Slider("rise", "Rise distance", 0, 400, 4, 52, "px", Tier.ChatOnly,
                        help: "How far a number floats up over its life.").AllowServer();
        Stack = G.Slider("stack", "Stack spacing", 0, 120, 2, 20, "px", Tier.ChatOnly).AllowServer();
        Lift = G.Slider("lift", "Banner lift", 0, 300, 2, 34, "px", Tier.ChatOnly,
                        help: "Banners start this far above the damage column.").AllowServer();
        G.Section("Text");
        Text = new TextStyle(G, "damage numbers and banners", outline: 1, changed: CombatTextService.RequestPeakFace,
                             tier: Tier.Advanced);
    }
}
