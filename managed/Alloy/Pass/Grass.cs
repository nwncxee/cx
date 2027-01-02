using CX.Framework;

namespace CX.Alloy;

/// <summary>The <c>grass</c> group (spec §4.3), and the storage <see cref="GrassField"/> reads: one
/// declaration per dial, bound from <c>cx.cfg</c> on first touch, set by <c>/grass</c> or the panel. The
/// Restart rows are read through <c>Boot</c>. Touched from <see cref="RenderCommands.Register"/> so the group
/// declares at Initialize, on the main thread, whether or not the pass arms.</summary>
internal static class Grass
{
    /// <summary><see cref="Style"/>'s values: procedural blades (default), or the atlas cards.</summary>
    internal const int StyleBlades = 0, StyleTextures = 1;

    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled;
    internal static readonly Knob<float> Density, Far, Wind, Push, WindSpeed, Lod, LodMin, LodWidth, LodHeight, Shade,
                                         CastWidth, PushRadius, PushExtent, CullShrink, CullMax, CullHeight, Edge, RootAo, GTint,
                                         SnowThin, SnowFall, SnowLook, Backlight, Sheen,
                                         BladeDensity, Width, Clump, BladeLod, GroundMatch;
    internal static readonly Knob<int> Style, Shadow, Tuft, GViz, HorizonPatches;
    internal static readonly Knob<bool> Cull, VLight;

    static Grass()
    {
        G = KnobGroup.Declare("grass", "Graphics", "Environment", master: "Grass",
            masterHelp: "Draws lush, wind-swayed, shadowed grass on outdoor ground. Turn off to hide grass entirely. "
                      + "Requires the game's Grass video setting to be enabled.",
            order: 640, title: "Grass", alloyOnly: true);
        Enabled = G.Master!.AllowServer();
        G.Status = GrassField.Describe;

        Style = G.Dropdown("style", "Grass style", new[] { StyleBlades, StyleTextures }, StyleBlades,
                           new[] { "Procedural blades", "Game textures" }, changed: GrassField.Rebake,
                           help: "Procedural blades draws dense 3D grass colored to match the area; Game textures uses the classic flat grass cards. "
                               + "Flowers stay classic either way.")
                .AllowServer();
        GroundMatch = G.Slider("groundmatch", "Match ground color", 0f, 1f, 0.05f, 0.9f,
                               help: "How much procedural grass takes the color of the ground it grows on. 0 keeps the color of the original grass texture.").AllowServer();
        Density = G.Slider("density", "Density", 0f, 4f, 0.25f, 3f,
                           help: "Amount of grass per patch compared to the original game. Higher looks fuller; lower improves performance.",
                           changed: GrassField.Rebake)
                   .Ladder(Quality.Grass, 1f, 1.75f, 3f, 4f).AllowServer();
        Far = G.Slider("far", "Draw distance", 0f, 1000f, 10f, 0f, "m",
                       help: "Maximum distance grass appears around you. 0 follows the game's built-in Grass Distance slider.").AllowServer();
        Push = G.Slider("push", "Bend around creatures", 0f, 1f, 0.05f, 0.15f,
                        help: "Bends grass blades aside as characters and creatures walk through them. 0 keeps grass upright.").AllowServer();
        G.Section("Motion & shadows");
        Wind = G.Slider("wind", "Wind sway", 0f, 4f, 0.1f, 1f, tier: Tier.Advanced,
                        help: "How strongly grass sways in the breeze. Higher bends blades further; 0 holds grass still.").AllowServer();
        Shadow = G.Dropdown("shadow", "Grass shadow distance", new[] { 0, 1, 2, 3, 4 }, 1, new[] { "none", "1", "2", "3", "4" },
                            tier: Tier.Advanced,
                            help: "How many sun shadow ranges include grass blades. Higher casts grass shadows farther away at a higher GPU cost.")
                  .Ladder(Quality.Grass, 0, 1, 1, 2).AllowServer();
        G.Section("Detail");
        BladeDensity = G.Slider("bladedensity", "Blades per tuft", 1f, 32f, 1f, 8f, tier: Tier.Advanced,
                                help: "Number of 3D grass blades in each tuft. Higher looks thicker at a higher GPU cost.")
                        .Ladder(Quality.Grass, 3f, 5f, 8f, 12f).AllowServer();
        Lod = G.Slider("lod", "Full-density distance", 5f, 200f, 1f, 40f, "m", Tier.Advanced,
                       help: "Distance within which every grass blade draws before thinning out smoothly in the distance.")
               .Ladder(Quality.Grass, 15f, 25f, 40f, 60f).AllowServer();
        BladeLod = G.Slider("bladelod", "Curved-blade distance", 5f, 200f, 1f, 18f, "m", Tier.Advanced,
                            help: "Distance within which 3D grass uses smooth curved blades instead of simpler flat triangles.")
                    .Ladder(Quality.Grass, 8f, 14f, 18f, 28f).AllowServer();
        Shade = G.Slider("shade", "Full-shading distance", 5f, 200f, 1f, 18f, "m", Tier.Advanced,
                         help: "Distance within which grass receives full dynamic lighting and shadows before switching to faster distant shading.")
                 .Ladder(Quality.Grass, 8f, 14f, 18f, 28f).AllowServer();
        G.Section("");
        SnowThin = G.Slider("snowthin", "Thinning under snow", 0f, 1f, 0.05f, 0.6f, tier: Tier.ChatOnly,
                            help: "Share of the blades that vanish under full snow cover. The rest stand in the snow, so only their tips or the tall ones show. 0 keeps them all.").AllowServer();
        SnowFall = G.Slider("snowfall", "Density while snowing", 0f, 1f, 0.05f, 0.1f, tier: Tier.ChatOnly,
                            help: "Share of the blades that stand while snow is falling, whatever the cover. 1 leaves the field alone.").AllowServer();
        SnowLook = G.Slider("snowlook", "Winter look", 0f, 1f, 0.05f, 1f, tier: Tier.ChatOnly,
                            help: "Blades left standing go straw-coloured and take snow on their tips. 0 keeps them green.").AllowServer();
        WindSpeed = G.Slider("windspeed", "Wind speed", 0f, 0.01f, 0.0001f, 0.001f, tier: Tier.ChatOnly).AllowServer();
        LodMin = G.Slider("lodmin", "Far density floor", 0.001f, 1f, 0.001f, 0.02f, tier: Tier.ChatOnly).AllowServer();
        LodWidth = G.Slider("lodwidth", "Far blade widening", 0f, 1f, 0.05f, 0.5f, tier: Tier.ChatOnly).AllowServer();
        LodHeight = G.Slider("lodheight", "Far blade growth", 0f, 1f, 0.05f, 0.25f, tier: Tier.ChatOnly).AllowServer();
        CastWidth = G.Slider("castwidth", "Shadow blade width", 0.5f, 8f, 0.1f, 1f, tier: Tier.ChatOnly).AllowServer();
        PushRadius = G.Slider("pushradius", "Push radius", 0f, 4f, 0.1f, 1f, tier: Tier.ChatOnly).AllowServer();
        PushExtent = G.Slider("pushextent", "Push field extent", 8f, 128f, 8f, 64f, "m", Tier.ChatOnly).AllowServer();
        Cull = G.Toggle("cull", "Clear grass under objects", true, Tier.ChatOnly).AllowServer();
        CullShrink = G.Slider("cullshrink", "Object footprint scale", 0f, 2f, 0.05f, 0.8f, tier: Tier.ChatOnly).AllowServer();
        CullMax = G.Slider("cullmax", "Footprint cap", 0f, 20f, 0.5f, 0f, "m", Tier.ChatOnly).AllowServer();
        CullHeight = G.Slider("cullheight", "Footprint height", 0f, 10f, 0.25f, 1.5f, "m", Tier.ChatOnly,
                              help: "Only the lowest part of an object, this tall from its base, clears grass: a tree clears under its trunk, not under its canopy. 0 clears under the whole object.").AllowServer();
        Tuft = G.Slider("tuft", "Cards per tuft", 1, 8, 1, 3, tier: Tier.ChatOnly).AllowServer();
        Edge = G.Slider("edge", "Edge ramp width", 0f, 4f, 0.1f, 2f, tier: Tier.ChatOnly).AllowServer();
        RootAo = G.Slider("rootao", "Root darkening", 0f, 1f, 0.05f, 0.5f, tier: Tier.ChatOnly).AllowServer();
        GTint = G.Slider("gtint", "Ground tint", 0f, 1f, 0.05f, 0.3f, tier: Tier.ChatOnly,
                         help: "Blade fades into the ground colour under its root.").AllowServer();
        Width = G.Slider("width", "Blade width", 0.02f, 0.4f, 0.01f, 0.05f, tier: Tier.ChatOnly,
                         help: "Procedural blade width at the root, relative to its height.").AllowServer();
        Clump = G.Slider("clump", "Clumping", 0f, 1f, 0.05f, 0.5f, tier: Tier.ChatOnly,
                         help: "How far patches of procedural grass differ from one another in height and shade. 0 grows an even field.").AllowServer();
        Backlight = G.Slider("backlight", "Backlit glow", 0f, 2f, 0.05f, 0.5f, tier: Tier.ChatOnly,
                             help: "How much low sun shines through the grass when you look toward it.").AllowServer();
        Sheen = G.Slider("sheen", "Sheen", 0f, 1f, 0.05f, 0.1f, tier: Tier.ChatOnly, help: "Specular glint on the grass.").AllowServer();
        VLight = G.Toggle("vlight", "Per-vertex lighting", true, Tier.ChatOnly, help: "Off = per-pixel (costlier).")
                  .Ladder(Quality.Grass, true, true, true, false).AllowServer();
        GViz = G.Slider("gviz", "gviz", 0, 4, 1, 0, tier: Tier.ChatOnly);
        HorizonPatches = G.Slider("maxpatches", "Horizon patch budget", 0, 512, 16, 128, tier: Tier.ChatOnly,
                                  help: "Soft cap on visible grass patches before far draw distance pulls in on wide horizon views. 0 disables the cap.")
                          .Ladder(Quality.Grass, 64, 96, 128, 224).AllowServer();
    }
}
