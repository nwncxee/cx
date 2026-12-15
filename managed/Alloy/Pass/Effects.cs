using CX.Framework;

namespace CX.Alloy;

/// <summary>The <c>effects</c> group (spec §4.3): the sky, beam and halo passes' storage, one group because
/// each is one toggle. <see cref="Halos"/> controls Alloy halo brightness (0 also disables the pass);
/// <see cref="CX.Services.Halos.HalosKnobs.Enabled"/> is the cross-renderer master toggle for both Alloy and
/// the stock OpenGL renderer.</summary>
internal static class Effects
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Sky, Beams;
    /// <summary>Halo brightness, and the pass's switch: 0 draws none.</summary>
    internal static readonly Knob<float> Halos, HaloSize;
    internal static readonly Knob<int> HaloViz;

    /// <summary>Is the halo pass drawing at all?</summary>
    internal static bool HalosOn => CX.Services.Halos.HalosKnobs.Enabled.V && Halos.V > 0f;

    static Effects()
    {
        G = KnobGroup.Declare("effects", "Graphics", "Lighting", parent: "halos.enabled", order: 624, title: "Light halos", alloyOnly: true);
        G.Status = static () => $"{SkyBox.Stats()} | {CX.Alloy.Beams.Stats()} | halos {CX.Alloy.Halos.Describe()}";

        Halos = G.Slider("halos", "Light halo brightness", 0f, 4f, 0.1f, 1f,
                         help: "Brightness of soft glowing halos around torches and flaring lights in Alloy. 1 matches the classic intensity; 0 turns halos off.")
                 .Ladder(Quality.Effects, 0f, 1f, 1f, 1f).AllowServer();
        G.Section("");
        Sky = G.Toggle("sky", "Alloy sky", true, Tier.ChatOnly,
                       help: "The sky dome drawn through CX (fogged horizon, HDR). Off, no sky dome is drawn.").AllowServer();
        Beams = G.Toggle("beams", "Alloy light beams", true, Tier.ChatOnly, help: "Light shafts drawn through CX.").AllowServer();
        HaloSize = G.Slider("halosize", "Halo size", 0f, 2f, 0.1f, 1f, tier: Tier.ChatOnly,
                            help: "Size of the glow as a multiple of vanilla's flare size (1 is vanilla's).").AllowServer();
        HaloViz = G.Slider("haloviz", "haloviz", 0, 1, 1, 0, tier: Tier.ChatOnly);
    }
}
