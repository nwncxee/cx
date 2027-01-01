using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// The graphics quality presets (ADR 0030): one preset, a dropdown per area laddered on it, and every real knob
/// of an area laddered on that area (<see cref="Knob{T}.Ladder"/>). <c>post.scale</c> belongs to no area, so it
/// ladders on the preset itself. A ladder member's default IS its rung, so
/// <c>cx.cfg</c> keeps only what the player changed from the preset, and a later release's retune reaches every
/// knob nobody touched. High is the shipped defaults.
/// </summary>
internal static class Quality
{
    internal static readonly KnobGroup G;
    /// <summary>The stored values of every ladder driver here, index-aligned with the rung arrays members pass.</summary>
    internal static readonly string[] Levels = { "low", "medium", "high", "ultra" };
    private static readonly string[] LevelNames = { "Low", "Medium", "High", "Ultra" };
    internal static readonly Knob<string> Preset, Shadows, Lighting, Reflections, Ao, Detail, Grass, Weather, Effects;

    static Quality()
    {
        G = KnobGroup.Declare("quality", "Graphics", "Renderer & Quality", order: 602, title: "Quality presets",
            header: "Choose an overall preset, then fine-tune individual areas below. Click any blue dot to reset a setting.",
            alloyOnly: true);
        G.PanelStatus = Status;
        Preset = G.Dropdown("preset", "Graphics preset", Levels, "high", LevelNames,
            help: "Sets all quality areas and the render scale at once. Low favors older GPUs; "
                + "Ultra maximizes shadows and reflections. Some changes need a restart.");
        G.Section("Areas");
        Shadows = Area("shadows", "Shadows", "Shadow sharpness, draw distance, softness, and how many lights cast shadows.");
        Lighting = Area("lighting", "Lighting", "How far lights reach and how many nearby lights illuminate each surface.");
        Reflections = Area("reflections", "Reflections", "Quality of environment and screen-space reflections on wet and glossy surfaces.");
        Ao = Area("ao", "Ambient occlusion", "Soft shadowing in corners and crevices. Controlled by the game's Ambient Occlusion option.");
        Detail = Area("detail", "Model detail", "Distance at which models simplify or stop drawing to save performance.");
        Grass = Area("grass", "Grass", "Grass blade density, shading distance, and shadow detail.");
        Weather = Area("weather", "Weather", "Rain and snow density, splashes, puddles, and wet ground detail.");
        Effects = Area("effects", "Effects", "Particles, light halos, volumetric fog, and airborne dust detail.");
    }

    private static Knob<string> Area(string key, string label, string help)
        => G.Dropdown(key, label, Levels, "high", LevelNames, help: help).Ladder(Preset, Levels);

    /// <summary>"High · 3 settings changed": the members (recursively) that left their rung.</summary>
    private static string Status()
    {
        int n = Changed(Preset);
        string level = LevelNames[System.Math.Max(0, Preset.ChoiceIndex)];
        return n == 0 ? $"{level}, as set." : $"{level}, {n} setting{(n == 1 ? "" : "s")} changed from it.";
    }

    private static int Changed(Knob driver)
    {
        if (driver.Members == null) return 0;
        int n = 0;
        foreach (Knob m in driver.Members) n += (m.StoredIsDefault ? 0 : 1) + Changed(m);
        return n;
    }

    /// <summary>Verifies the preset ladder structure and shipped defaults without mutating live config.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        check.Expect(Preset.ChoiceCount == Levels.Length && !Preset.TryParse("classic", out _) && Preset.Default == "high",
          "quality.preset offers Low/Medium/High/Ultra (no Classic) and defaults to High");
        var areas = new[] { Shadows, Lighting, Reflections, Ao, Detail, Grass, Weather, Effects };
        check.Expect(Preset.Members?.Count == areas.Length + 1 && Preset.Members.Contains(Post.Scale),
          "quality.preset ladders only the eight area dropdowns and post.scale");
        check.Expect(Post.Scale.RungValue(0) == 0.65f && Post.Scale.RungValue(1) == 0.75f
          && Post.Scale.RungValue(2) == 0.9f && Post.Scale.RungValue(3) == 0.9f,
          "post.scale: 0.65 at Low, 0.75 at Medium, the shipped 0.9 at High and Ultra");
        foreach (Knob<string> area in areas)
        {
            bool aligned = true;
            for (int i = 0; i < Levels.Length; i++) aligned &= area.RungValue(i) == Levels[i];
            check.Expect(aligned, $"{area.Key}: ladders 1:1 on quality.preset");
        }
        check.Expect(!CX.Alloy.Grass.Style.OnLadder && CX.Alloy.Grass.Style.Default == CX.Alloy.Grass.StyleBlades,
          "grass.style: blades by default, not laddered on preset");
        check.Expect(!CX.Alloy.Weather.Enabled.OnLadder && CX.Alloy.Weather.Enabled.Default, "weather.enabled: on by default");
        check.Expect(!Fog.Enabled.OnLadder && Fog.Enabled.Default, "fog.enabled: on by default");
        check.Expect(!Post.Bloom.OnLadder && Post.Bloom.Default == 0.06f, "post.bloom: 0.06 by default");
        check.Expect(!Post.Aa.OnLadder && Post.Aa.Default == Post.AaFsr, "post.aa: FSR 3.1 by default");
        check.Expect(!Post.Tonemap.OnLadder && Post.Tonemap.Default == PostChain.TonemapAces, "post.tonemap: ACES by default");
        check.Expect(!Post.TmKnee.OnLadder && Post.TmKnee.Default == 0.8f, "post.tmknee: 0.8 by default");
        check.Expect(!CX.Alloy.Lighting.Brdf.OnLadder && CX.Alloy.Lighting.Brdf.Default, "light.brdf: on by default");
        check.Expect(!CX.Alloy.Lighting.Bounce.OnLadder && CX.Alloy.Lighting.Bounce.Default == 0.15f, "light.bounce: 0.15 by default");
        check.Expect(!CX.Alloy.Lighting.Probe.RungValue(0) && !CX.Alloy.Lighting.Ssr.RungValue(0) && !CX.Alloy.Lighting.SsrPlanar.RungValue(0)
          && CX.Alloy.Effects.Halos.RungValue(0) == 0f, "light.probe/ssr/ssrplanar and effects.halos: off at the Low area rung");
        log.Info(check.Ok ? "Quality.SelfCheck: passed" : "Quality.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>Declare the group: the renderer touches it before any member can.</summary>
    internal static void Touch() { }
}
