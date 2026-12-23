using CX.Framework;

namespace CX.Alloy;

/// <summary>The <c>vfog</c> group: the volumetric fog <see cref="FogVolume"/> draws in place of the <c>fog</c>
/// group's ramp. Off by default; the panel shows its switch and keeps every dial under Advanced. Every key is one a
/// server may hold (<c>docs/ui-policy-contract.md</c>). Touched from <see cref="RenderCommands.Register"/>.</summary>
internal static class VolumetricFog
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, LightShadows, Async;
    internal static readonly Knob<string> Quality;
    internal static readonly Knob<float> Haze, Sun, Lights, Reach, Sky, Aniso, Height, Floor, Noise, NoiseSize, Wind, Top, Aerial, FarView, Temporal;

    /// <summary>The <see cref="Quality"/> values, index-aligned with <see cref="Grids"/>.</summary>
    internal static readonly string[] Levels = { "low", "medium", "high", "ultra" };
    /// <summary>Froxels per axis (screen x, screen y, depth slices) at each <see cref="Levels"/> entry.</summary>
    internal static readonly (int W, int H, int D)[] Grids = { (96, 54, 48), (160, 90, 64), (192, 108, 96), (240, 135, 128) };

    static VolumetricFog()
    {
        G = KnobGroup.Declare("vfog", "Graphics", "Environment", master: "Volumetric fog", masterDefault: false,
            masterHelp: "Replaces standard fog with 3D drifting mist featuring sunlight shafts and glowing lamps. Higher GPU cost.",
            order: 644, title: "Volumetric fog", alloyOnly: true);
        Enabled = G.Master!.AllowServer();
        G.Status = FogVolume.Describe;
        Quality = G.Dropdown("quality", "Fog quality", Levels, "medium", new[] { "Low", "Medium", "High", "Ultra" },
                             tier: Tier.Advanced,
                             help: "Resolution of the 3D fog effect. Higher produces crisper light shafts and softer gradients at a higher GPU cost.")
                   .Ladder(CX.Alloy.Quality.Effects, "low", "low", "medium", "high").AllowServer();

        G.Section("Look");
        Haze = G.Slider("haze", "Nearby haze", 0f, 0.9f, 0.001f, 0f, tier: Tier.Advanced,
                        help: "How much mist hangs in the air close to you. Higher makes sunbeams and lamp glows more visible; 0 keeps nearby air clear.").Taper().AllowServer();
        Sun = G.Slider("sun", "Sunbeam strength", 0f, 1f, 0.05f, 0.5f, tier: Tier.Advanced,
                       help: "How strongly sunlight cuts bright beams and dark shadows through the fog. 0 keeps fog evenly lit.").AllowServer();
        Lights = G.Slider("lights", "Lamp glow", 0f, 4f, 0.05f, 0.15f, tier: Tier.Advanced,
                          help: "How brightly torches, lamps, and spell lights glow inside the fog.").AllowServer();
        Reach = G.Slider("reach", "Large-lamp boost", 0f, 1f, 0.05f, 0.1f, tier: Tier.Advanced,
                         help: "Makes wide-reaching lights glow more strongly in fog than small candles. 0 treats all lamps evenly.").AllowServer();
        Sky = G.Slider("sky", "Sky color blend", 0f, 1f, 0.05f, 0.5f, tier: Tier.Advanced,
                       help: "How much the fog's glow shifts from the area's fog color toward the sky color. 0 uses the area color.").AllowServer();

        G.Section("Shape");
        Aniso = G.Slider("aniso", "Light scatter direction", 0f, 0.9f, 0.05f, 0.4f, tier: Tier.Advanced,
                         help: "Makes fog glow brighter when looking toward the sun or a lamp than away from it.").AllowServer();
        Height = G.Slider("height", "Height thinning", 0f, 0.2f, 0.005f, 0.08f, "/m", Tier.Advanced,
                          help: "How quickly nearby haze clears as it rises above the ground. 0 keeps haze uniform at all heights.").AllowServer();
        Floor = G.Slider("floor", "Haze floor height", -20f, 50f, 1f, 0f, "m", Tier.Advanced,
                         help: "Height relative to your feet where nearby haze starts thinning upward.").AllowServer();
        Noise = G.Slider("noise", "Mist patchiness", 0f, 1f, 0.05f, 0.6f, tier: Tier.Advanced,
                         help: "Adds swirling thick and thin patches to the haze. 0 makes smooth, uniform mist.").AllowServer();
        NoiseSize = G.Slider("noisesize", "Patch size", 2f, 64f, 1f, 16f, "m", Tier.Advanced,
                             help: "Size of the drifting mist clouds when Mist patchiness is enabled.").AllowServer();
        Wind = G.Slider("wind", "Drift speed", 0f, 8f, 0.1f, 1.5f, "m/s", Tier.Advanced,
                        help: "How quickly mist patches drift across the area with the wind.").AllowServer();
        Top = G.Slider("top", "Fog ceiling", 2f, 100f, 1f, 15f, "m", Tier.Advanced,
                       help: "Height above the ground where volumetric fog starts thinning toward the sky. Areas with distant fog raise it on their own.").AllowServer();
        Aerial = G.Slider("aerial", "Distance haze", 0f, 1f, 0.05f, 0.5f, tier: Tier.Advanced,
                          help: "How much thin haze fades distant hills, treetops and the low sky above the fog. 0 leaves everything above the fog clear.").AllowServer();

        FarView = G.Slider("farview", "View distance above fog", 0f, 1000f, 10f, 300f, "m", Tier.Advanced,
                           help: "How far away tall things that rise out of the fog, like cave ceilings, cliffs and towers, stay drawn. 0 cuts everything off at the fog's end.").AllowServer();

        G.Section("");
        Temporal = G.Slider("temporal", "temporal", 0f, 0.98f, 0.01f, 0.9f, tier: Tier.ChatOnly,
                            help: "Share of the last frames' fog kept each frame: smooths the shafts, 0 shows each frame's own samples.").AllowServer();
        LightShadows = G.Toggle("lightshadows", "Lamp shadows in fog", true, Tier.ChatOnly,
                                help: "Lamps cast their shadows through the fog. Off is cheaper.").AllowServer();
        Async = G.Toggle("async", "Async compute fog", false, Tier.ChatOnly,
                         help: "Run the volumetric fog compute passes on the async compute queue beside prepass/G-buffer/sky. Off keeps one coalesced graphics submit.").AllowServer();
    }

    /// <summary>The froxel grid <see cref="Quality"/> names; Medium's for a value not in <see cref="Levels"/>.</summary>
    internal static (int W, int H, int D) Grid
    {
        get { int i = System.Array.IndexOf(Levels, Quality.V); return Grids[i < 0 ? 1 : i]; }
    }
}
