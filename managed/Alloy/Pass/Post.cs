using CX.Framework;
using CX.Services.Plugins.Host;

namespace CX.Alloy;

/// <summary>The <c>post</c> group: the storage <see cref="PostChain"/>, <see cref="PostStack"/> and
/// <see cref="ToonStage"/> read. No master -- the resolve IS the Alloy frame; <c>hdr</c> is the Renderer group's.
/// There is no auto exposure: <c>exposure</c> is one fixed linear gain on the resolved frame BEFORE the tonemap, because adaptation re-grades an area away from its builder's lighting.</summary>
internal static class Post
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<float> Scale, Exposure, Bloom, Threshold, Knee,
                                         AcesMix, TmKnee, Dither, TaaBlend, TaaSharp, ToonBands, ToonInk, ToonEdge;
    internal static readonly Knob<string> Aa;
    internal static readonly Knob<bool> Taau, HalfRes, Stack, FbPost, ClearViz, SkyRaw;
    internal static readonly Knob<int> Smaa, Tonemap, Viz;
    /// <summary>Anisotropic samples a linear mipmapped texture's sampler asks for; clamped to the device's
    /// ceiling at sampler creation. Samplers are minted with the texture, so this is read as <c>Boot</c>.</summary>
    internal static readonly Knob<int> Aniso;
    /// <summary><see cref="Aa"/>'s built-in values: the anti-aliaser that draws. TAA is none of them: it draws only where
    /// FSR cannot. Plugin upscalers (cx.upscale) join them by id.</summary>
    internal const string AaFsr = "fsr", AaSmaa = "smaa", AaOff = "off";
    /// <summary>A temporal upscaler is picked: FSR 3.1, or a plugin's (FSR draws wherever it is refused or not loaded).</summary>
    internal static bool Upscaler => Aa.V != AaSmaa && Aa.V != AaOff;

    static Post()
    {
        G = KnobGroup.Declare("post", "Graphics", "Post-Processing", order: 610, title: "Anti-aliasing & image", alloyOnly: true);
        G.Status = PostChain.Describe;
        G.PanelStatus = CX.Alloy.Fsr.PanelLine;

        G.Section("Anti-aliasing & scaling");
        string[] aaValues = [AaFsr, AaSmaa, AaOff], aaLabels = ["FSR 3.1", "SMAA", "Off"];
        // open: a plugin upscaler's id saved in cx.cfg holds before its plugin registers it
        Aa = G.Dropdown("aa", "Anti-aliasing", aaValues, AaFsr, aaLabels, open: true, parse: v => (UpscaleHost.MayName(v), v),
                        help: "Smooths jagged edges. FSR 3.1 blends multiple frames and supports render scaling; an upscaler a plugin adds does the same (where it cannot, FSR draws instead); SMAA smooths each frame cleanly; Off disables smoothing.",
                        changed: OnAa)
             .Ladder(Quality.Preset, Quality.Classic(AaSmaa, AaFsr)).AllowServer();
        UpscaleHost.Bind(Aa, aaValues, aaLabels);
        Scale = G.Slider("scale", "Render scale", 0.25f, 2f, 0.05f, 0.9f,
                         help: "3D resolution relative to your screen. Below 1 boosts frame rate using FSR 3.1 upscaling; above 1 sharpens the image. Menus stay full resolution.").AllowServer();
        Scale.ShowIf = static () => Upscaler;
        Smaa = G.Dropdown("smaa", "SMAA quality", new[] { 1, 2, 3 }, 2, new[] { "medium", "high", "ultra" },
                          help: "How carefully SMAA smooths jagged edges. Higher looks cleaner on long edges at a small GPU cost.").AllowServer();
        Smaa.ShowIf = static () => Aa.V == AaSmaa;
        Aniso = G.Dropdown("aniso", "Anisotropic filtering", new[] { 1, 2, 4, 8, 16 }, 16,
                           new[] { "off", "2x", "4x", "8x", "16x" }, effect: Effect.Restart,
                           help: "Keeps floor and wall textures crisp when viewed at sharp angles. Higher looks sharper in the distance. Requires a restart.");
        TaaSharp = G.Slider("taasharp", "Temporal sharpening", 0f, 1f, 0.05f, 0.3f, tier: Tier.Advanced,
                            help: "Restores fine texture crispness softened by FSR 3.1 or temporal anti-aliasing. 0 disables extra sharpening.").AllowServer();
        G.Section("Color & bloom");
        Exposure = G.Slider("exposure", "Exposure", 0.25f, 4f, 0.05f, 1f,
                            help: "Adjusts overall image brightness before tone mapping. 1 keeps the area's natural brightness.").AllowServer();
        Tonemap = G.Dropdown("tonemap", "Tone mapping", new[] { PostChain.TonemapShoulder, PostChain.TonemapAces, PostChain.TonemapNeutral },
                             PostChain.TonemapAces,
                             help: "Controls how bright highlights compress to screen colors: ACES gives rich contrast, Shoulder stays close to classic, Neutral keeps colors balanced.",
                             format: v => v switch { PostChain.TonemapShoulder => "shoulder", PostChain.TonemapNeutral => "neutral", _ => "aces" })
                  .Ladder(Quality.Preset, Quality.Classic(PostChain.TonemapShoulder, PostChain.TonemapAces)).AllowServer();
        Bloom = G.Slider("bloom", "Bloom", 0f, 0.5f, 0.01f, 0.06f,
                         help: "Adds a soft glow around bright lights and spells. Higher increases glow strength; 0 turns bloom off.")
                .Ladder(Quality.Preset, Quality.Classic(0f, 0.06f)).AllowServer();
        Threshold = G.Slider("threshold", "Bloom threshold", 0f, 4f, 0.05f, 1f, tier: Tier.Advanced,
                             help: "Minimum brightness a surface or light must reach before it blooms. Higher limits glow to only the brightest lights.").AllowServer();
        Knee = G.Slider("knee", "Bloom transition", 0f, 1f, 0.05f, 0.5f, tier: Tier.Advanced,
                        help: "How smoothly bloom fades in around the threshold. Higher gives a gentler transition; 0 makes a sharp cutoff.").AllowServer();
        G.Section("");
        AcesMix = G.Slider("acesmix", "ACES mix", 0f, 1f, 0.05f, 0.5f, tier: Tier.ChatOnly, help: "Only affects ACES tone mapping.").AllowServer();
        TmKnee = G.Slider("tmknee", "Shoulder knee", 0f, 1f, 0.05f, 0.8f, tier: Tier.ChatOnly, help: "Only affects shoulder and ACES tone mapping.")
                 .Ladder(Quality.Preset, Quality.Classic(1f, 0.8f)).AllowServer();
        Dither = G.Slider("dither", "Output dither", 0f, 2f, 0.1f, 1f, tier: Tier.ChatOnly).AllowServer();
        // Never 0 (a frozen history would never converge) and never above 0.5 (the raw jitter, "an earthquake").
        TaaBlend = G.Slider("taablend", "TAA history weight", 0.02f, 0.5f, 0.01f, 0.1f, tier: Tier.ChatOnly).AllowServer();
        Taau = G.Toggle("taau", "Temporal upsampling", true, Tier.ChatOnly, help: "With render scale below 1.",
                        changed: TaaStage.Reset).AllowServer();
        // Never a ladder rung: it only looks clean under TAA/temporal accumulation, and a feature must look right with TAA off.
        HalfRes = G.Toggle("halfres", "Half-resolution ambient occlusion", true, Tier.ChatOnly,
                           help: "Ambient occlusion is computed at a quarter of the pixels and upsampled bilaterally into full-resolution temporal history.").AllowServer();
        Stack = G.Toggle("stack", "Game post-effects", true, Tier.ChatOnly,
                         help: "The stock framebuffer effects (gamma, sharpen, vibrance, SMAA, toon…) on the Alloy frame.").AllowServer();
        FbPost = G.Toggle("fbpost", "Hosted content post", true, Tier.ChatOnly).AllowServer();
        ToonBands = G.Slider("toonbands", "Toon bands", 1f, 32f, 1f, 1f, tier: Tier.ChatOnly,
                             help: "With the game's Toon option; 1 = no posterise.").AllowServer();
        ToonInk = G.Slider("toonink", "Toon ink", 0f, 1f, 0.05f, 1f, tier: Tier.ChatOnly).AllowServer();
        ToonEdge = G.Slider("toonedge", "Toon edge", 1f, 8f, 0.5f, 1f, tier: Tier.ChatOnly).AllowServer();
        Viz = G.Slider("viz", "viz", 0, PostChain.VizMotion, 1, 0, tier: Tier.ChatOnly);
        ClearViz = G.Toggle("clearviz", "clearviz", false, Tier.ChatOnly);
        SkyRaw = G.Toggle("skyraw", "skyraw", true, Tier.ChatOnly).AllowServer();
    }

    /// <summary>A new anti-aliaser starts its history over.</summary>
    private static void OnAa()
    {
        CX.Alloy.Fsr.Revoke();
        TaaStage.Reset();
    }
}
