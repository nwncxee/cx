using CX.Framework;

namespace CX.Alloy;

/// <summary>The <c>fog</c> group (spec §4.3): the storage <see cref="SceneFog"/> and the cull's fog gate
/// read. The master is live: off, every dial reads as 0 through <see cref="SceneFog"/>'s accessors, which is
/// the area author's flat fog exactly as vanilla draws it. Touched from
/// <see cref="RenderCommands.Register"/> so the group declares at Initialize on the main thread.</summary>
internal static class Fog
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, Origin, Cull;
    internal static readonly Knob<float> Sky, Sun, SunExp, SkyBand, Height, Floor, CullZ;
    internal static readonly Knob<float> ExteriorIntensity, ExteriorDensity, InteriorIntensity, InteriorDensity;

    static Fog()
    {
        G = KnobGroup.Declare("fog", "Graphics", "Environment", master: "Enhanced fog",
            masterHelp: "Blends distance fog naturally with the sky color, sunlight glow, and height. "
                      + "Turn off to use the original flat area fog.",
            order: 642, title: "Fog", alloyOnly: true);
        Enabled = G.Master!.Ladder(Quality.Preset, Quality.Classic(false, true)).AllowServer();
        G.Status = SceneFog.Describe;

        Sky = G.Slider("sky", "Sky color blend", 0f, 1f, 0.05f, 0.75f,
                       help: "How much distance fog picks up the color of the sky instead of staying flat. 0 keeps the area's original fog color.").AllowServer();
        G.Section("Strength");
        ExteriorIntensity = G.Slider("extintensity", "Exterior intensity", 0f, 3f, 0.05f, 1f, "x", Tier.Advanced,
                                     help: "Multiplier on fog strength outdoors. 1 keeps the area's default fog; 0 disables exterior fog.").AllowServer();
        ExteriorDensity = G.Slider("extdensity", "Exterior density", 0f, 3f, 0.05f, 1f, "x", Tier.Advanced,
                                   help: "Scales how closely authored fog rolls in outdoors. 1 keeps the area's default start distance; higher pulls foggy areas closer.").AllowServer();
        InteriorIntensity = G.Slider("intintensity", "Interior intensity", 0f, 3f, 0.05f, 1f, "x", Tier.Advanced,
                                     help: "Multiplier on fog strength indoors. 1 keeps the area's default fog; 0 disables interior fog.").AllowServer();
        InteriorDensity = G.Slider("intdensity", "Interior density", 0f, 3f, 0.05f, 1f, "x", Tier.Advanced,
                                   help: "Scales how closely authored fog rolls in indoors. 1 keeps the area's default start distance; higher pulls foggy areas closer.").AllowServer();
        G.Section("Sun & horizon");
        Sun = G.Slider("sun", "Sun glow in fog", 0f, 2f, 0.05f, 0.35f, tier: Tier.Advanced,
                       help: "How strongly distance fog brightens when looking toward the sun. 0 disables the glow.").AllowServer();
        SunExp = G.Slider("sunexp", "Sun glow focus", 1f, 64f, 1f, 8f, tier: Tier.Advanced,
                          help: "How tightly the sunlight glow concentrates around the sun. Higher makes a focused halo; lower spreads across the sky.").AllowServer();
        SkyBand = G.Slider("skyband", "Horizon blend height", 0f, 1f, 0.05f, 0.15f, tier: Tier.Advanced,
                           help: "How high above the horizon distance fog blends into the sky.").AllowServer();
        G.Section("Height");
        Height = G.Slider("height", "Height thinning", 0f, 1f, 0.005f, 0f, tier: Tier.Advanced,
                          help: "Makes fog thicker near the ground and clearer higher up. 0 keeps fog uniform at all heights.").AllowServer();
        Floor = G.Slider("floor", "Thinning start height", 0f, 50f, 1f, 0f, "m", Tier.Advanced,
                         help: "Height above your feet where fog begins to thin out when Height thinning is active.").AllowServer();
        G.Section("");
        Origin = G.Toggle("origin", "Measure from the player", true, Tier.ChatOnly,
                          help: "Off = stock view-depth fog (zooming out pushes the fog).").AllowServer();
        Cull = G.Toggle("cull", "Cull fully-fogged geometry", true, Tier.ChatOnly).AllowServer();
        CullZ = G.Slider("cullz", "cullz", 0f, 500f, 1f, 30f, tier: Tier.ChatOnly).AllowServer();
    }
}
