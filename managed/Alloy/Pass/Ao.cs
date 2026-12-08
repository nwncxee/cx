using CX.Framework;

namespace CX.Alloy;

/// <summary>The <c>ao</c> group (spec §4.3): the storage <see cref="SsaoPass"/> reads. No master -- the
/// game's own Ambient Occlusion video option is the switch; <see cref="On"/> is the chat-only bypass for an
/// A/B. <c>radius</c> is world-space (NWN units are metres), so 0.6 is contact occlusion rather than
/// room-scale gloom, and <c>direct</c> ships at 1, as ADR 0061 has it.</summary>
internal static class Ao
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<float> Radius, Strength, Direct, Cutout, MaxPx;
    internal static readonly Knob<int> Dirs, Steps;
    internal static readonly Knob<bool> Blur, On;
    /// <summary>The material AO map switch. The game's video option does not govern it: the map is not screen-space.</summary>
    internal static readonly Knob<bool> Map;

    static Ao()
    {
        G = KnobGroup.Declare("ao", "Graphics", "Lighting", order: 622, title: "Ambient occlusion",
            header: "Controlled by the game's built-in Ambient Occlusion video setting.", alloyOnly: true);
        G.Status = SsaoPass.Describe;

        Radius = G.Slider("radius", "Occlusion radius", 0.1f, 2f, 0.05f, 0.6f, "m",
                          help: "How far contact shadows spread from corners and under objects. Lower tightens crevices; higher darkens whole corners.")
                  .Ladder(Quality.Ao, 0.5f, 0.6f, 0.6f, 0.8f).AllowServer();
        Strength = G.Slider("strength", "Occlusion strength", 0.5f, 4f, 0.1f, 2.2f,
                            help: "Overall darkness of ambient occlusion shadows, multiplied by the game's built-in intensity slider.").AllowServer();
        Dirs = G.Slider("dirs", "Sample directions", 1, 8, 1, 1, tier: Tier.Advanced,
                        help: "How many directions are checked around each point for nearby surfaces. Higher looks smoother but costs more GPU time.")
                .Ladder(Quality.Ao, 1, 1, 1, 2).AllowServer();
        Steps = G.Slider("steps", "Sample steps", 1, 8, 1, 3, tier: Tier.Advanced,
                         help: "How many distance steps are checked along each direction. Higher improves accuracy at a higher GPU cost.")
                 .Ladder(Quality.Ao, 2, 2, 3, 4).AllowServer();
        Direct = G.Slider("direct", "Darken lit surfaces", 0f, 1f, 0.05f, 1f, tier: Tier.ChatOnly,
                          help: "How much of the occlusion the sun, the lamps and the baked light take: 1 is all of it, and 0 leaves occlusion on ambient light alone.").AllowServer();
        Cutout = G.Slider("cutout", "On cutout surfaces", 0f, 1f, 0.05f, 1f, tier: Tier.ChatOnly,
                          help: "How much occlusion leaf and grass cards take: 1 = full (a card stamps its silhouette on the card behind it).").AllowServer();
        MaxPx = G.Slider("maxpx", "Screen radius cap", 16f, 256f, 8f, 130f, "px", Tier.ChatOnly)
                 .Ladder(Quality.Ao, 48f, 64f, 130f, 130f).AllowServer();
        Blur = G.Toggle("blur", "Blur", true, Tier.ChatOnly).AllowServer();
        On = G.Toggle("on", "on", true, Tier.ChatOnly).AllowServer();
        Map = G.Toggle("map", "AO maps", true, Tier.ChatOnly,
                       help: "Darken ambient light with each material's AO map (texture11). Turn it off to compare a model without its map.").AllowServer();
    }
}
