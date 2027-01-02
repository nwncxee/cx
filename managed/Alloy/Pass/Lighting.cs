using CX.Framework;

namespace CX.Alloy;

/// <summary>The <c>light</c> group (spec §4.3 Lighting), and the storage <see cref="AlloyLights"/> and
/// <see cref="EnvProbe"/> read: the point-light curve's dials, the area-term scales, the wrap terms, the
/// receiver's departed-light fade, and the environment probe. No master: lighting is the lit stage, and off
/// is Renderer off.</summary>
internal static class Lighting
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<float> Gain, Ambient, Sun, Sky, Overbright, Sss, Wrap, WrapNdl, Hot, HotSize, Radius, Falloff,
                                         ProbeGain, BinReach, AmbientDir, AmbientWrap, Bounce, FarDist,
                                         Daylight, DayLow, DayHigh, Flicker, FlickerSpeed, SsrRough, Relevance, Floor, FullModel;
    internal static readonly Knob<int> Fadeout, ProbeSize, BinCap, SsrDetail, SsrPlanarRes;
    internal static readonly Knob<bool> Probe, ReachFade, HiddenLights, Brdf, Grazing, SpecAa, Ssr, SsrPlanar,
                                        Deferred, DeferredTiles, DeferredWave, LightRec, TileVolume, BlendVolume, OitFoliage;

    static Lighting()
    {
        G = KnobGroup.Declare("light", "Graphics", "Lighting", order: 620, title: "Scene lighting", alloyOnly: true);
        G.Status = AlloyLights.DayStatus;

        Gain = G.Slider("gain", "Point-light brightness", 0f, 4f, 0.05f, 1f,
                        help: "Adjusts the brightness of torches, lamps, and spell lights. 1 keeps each area's default brightness.").AllowServer();
        Ambient = G.Slider("ambient", "Ambient light", 0f, 4f, 0.05f, 1f,
                           help: "Adjusts the base fill light across an area. Higher brightens shadowed areas; 1 keeps the area default.").AllowServer();
        Sun = G.Slider("sun", "Sun & moonlight", 0f, 4f, 0.05f, 1f,
                       help: "Adjusts the strength of outdoor sunlight and moonlight. 1 keeps the area default.").AllowServer();
        Sky = G.Slider("sky", "Shade under cover", 0f, 1f, 0.05f, 0.25f,
                       help: "Darkens outdoor ambient light under roofs, arches, and overhangs when shadows are enabled. 0 restores uniform outdoor lighting.").AllowServer();
        Flicker = G.Slider("flicker", "Fire flicker", 0f, 2f, 0.05f, 1f,
                           help: "Makes torches and braziers flicker naturally in brightness instead of pulsing in size. 0 restores the classic pulse.").AllowServer();
        FlickerSpeed = G.Slider("flickerspeed", "Flicker speed", 0.1f, 4f, 0.05f, 1f, tier: Tier.Advanced,
                                help: "How quickly firelight flickers. Higher feels livelier; 1 matches a steady hearth fire.").AllowServer();
        Overbright = G.Slider("overbright", "Carried-light punch", 0f, 1f, 0.05f, 0f, tier: Tier.Advanced,
                              help: "Boosts brightness right around carried torches and lanterns instead of just extending their reach. 0 matches the classic look.").AllowServer();
        Daylight = G.Slider("daylight", "Daylight lamp dimming", 1f, 10f, 0.25f, 3f, tier: Tier.Advanced,
                            help: "Dims outdoor torches and lamps during bright daylight so they naturally stand out again at dusk. 1 keeps lamps equally bright all day.").AllowServer();
        Sss = G.Slider("sss", "Soft character lighting", 0f, 1f, 0.05f, 0.25f, tier: Tier.Advanced,
                       help: "Lets light reach a little past the edge of a surface's shaded side, for softer shading. It acts on everything Alloy lights, not on characters alone. 0 gives sharper shadow edges and turns off the light of skin that a material asks for.").AllowServer();
        AmbientDir = G.Slider("ambientdir", "Directional ambient", 0f, 1f, 0.05f, 0.5f, tier: Tier.Advanced,
                              help: "Shades ambient light softly from sky above and ground below for deeper depth. 0 restores flat classic shading.").AllowServer();
        AmbientWrap = G.Slider("ambientwrap", "Shaded-side darkening", 0f, 1f, 0.05f, 0f, tier: Tier.Advanced,
                               help: "Darkens ambient light on surfaces turned away from the sun or moon, for a moodier look. 0 keeps the classic look, where the shaded side of a character still gets the area's full ambient light.").AllowServer();
        Bounce = G.Slider("bounce", "Bounce light", 0f, 1f, 0.05f, 0.15f, tier: Tier.Advanced,
                          help: "Lets sunlight, torches and lamps reflect off the ground onto creatures and movable objects, so the side turned away from a light keeps some color. Higher is stronger; about 0.35 is what bare ground really reflects. 0 turns it off, as in the classic game.").AllowServer();
        FarDist = G.Slider("fardist", "Point-light distance", 0f, 400f, 10f, 120f, "m", Tier.Advanced,
                           help: "Distance from the camera past which distant point lights smoothly fade out and stop costing GPU time. Wide area fill lights whose radius reaches closer stay lit. 0 disables distance fading.")
                   .Ladder(Quality.Lighting, 70f, 95f, 120f, 200f).AllowServer();

        G.Place("Graphics", "Shadows & Reflections", 632, "Reflections");
        Probe = G.Toggle("probe", "Environment reflections", true,
                         help: "Reflects the actual surrounding area on shiny armor, water, and glossy materials instead of a generic placeholder.")
                 .Ladder(Quality.Reflections, false, true, true, true).AllowServer();
        Ssr = G.Toggle("ssr", "Screen-space reflections", true,
                       help: "Adds detailed real-time reflections of nearby scenery, grass, and creatures on glossy and rain-wet surfaces.")
               .Ladder(Quality.Reflections, false, true, true, true).AllowServer();
        SsrPlanar = G.Toggle("ssrplanar", "Mirror wet ground", false,
                             help: "Draws full mirrored reflections on flat wet ground without screen-edge gaps. Higher GPU cost and slightly darker under dynamic lights.").AllowServer();
        ProbeSize = G.Dropdown("probesize", "Environment capture resolution", new[] { 64, 128, 256, 512 }, 64, tier: Tier.Advanced,
                               effect: Effect.Restart,
                               help: "Resolution used to capture surrounding reflections. Higher looks sharper on shiny surfaces at a higher GPU cost. Requires a restart.")
                     .Ladder(Quality.Reflections, 64, 64, 64, 256);
        SsrDetail = G.Dropdown("ssrdetail", "Screen-space reflection quality", new[] { 0, 1, 2 }, 1, new[] { "full", "half", "quarter" },
                               tier: Tier.Advanced,
                               help: "Resolution used to trace screen-space reflections. Higher looks cleaner and less grainy; lower improves frame rate.")
                     .Ladder(Quality.Reflections, 2, 2, 1, 1).AllowServer();
        G.Place();

        DayLow = G.Slider("daylow", "Daylight starts at", 0f, 1f, 0.01f, 0.1f, tier: Tier.ChatOnly,
                          help: "Sun brightness (linear) below which lamps are at full strength.").AllowServer();
        DayHigh = G.Slider("dayhigh", "Full daylight at", 0f, 2f, 0.01f, 0.6f, tier: Tier.ChatOnly,
                           help: "Sun brightness (linear) at which lamps are dimmed the full Daylight amount.").AllowServer();
        Wrap = G.Slider("wrap", "Sphere-light wrap", 0f, 4f, 0.05f, 1f, tier: Tier.ChatOnly,
                        help: "Near lights soften the shadow line on low-poly models; 0 = point lights.").AllowServer();
        WrapNdl = G.Slider("wrapndl", "Diffuse wrap", 0f, 2f, 0.05f, 0f, tier: Tier.ChatOnly,
                           help: "Distance-independent softening of every terminator.").AllowServer();
        Hot = G.Slider("hot", "Near-field core", 0f, 2f, 0.05f, 0f, tier: Tier.ChatOnly,
                       help: "Adds intensity at a light's centre only.").AllowServer();
        HotSize = G.Slider("hotsize", "Core size", 0f, 1f, 0.01f, 0.15f, tier: Tier.ChatOnly,
                           help: "Fraction of the range the core covers.").AllowServer();
        Radius = G.Slider("radius", "Source radius", 0f, 4f, 0.05f, 1f, tier: Tier.ChatOnly,
                          help: "Wrap radius and self-shadow skip base.").AllowServer();
        Falloff = G.Slider("falloff", "Rim fade exponent", 0.1f, 4f, 0.05f, 1f, tier: Tier.ChatOnly,
                           help: "1 = stock falloff exactly.").AllowServer();
        Fadeout = G.Slider("fadeout", "Departed-light fade", 0, 120, 1, SceneInputs.FadeFramesBoot, "frames", Tier.ChatOnly,
                           help: "Frames a light takes to fade after it leaves.").AllowServer();
        // CX-188 (ADR 0029): deferred point lights are THE path now -- on, the opaque and cutout passes write the
        // G-buffer and one compute pass lights them; off is the old forward loop inside the lit stage, kept as a
        // cfg key because it is the one lever that moves the whole point-light cost between two shapes.
        Deferred = G.Toggle("deferred", "Deferred point lights", true, Tier.ChatOnly,
                            help: "Point lights on solid surfaces are added in one screen pass after the world is drawn, instead of "
                                + "inside every surface's shader. Same image, faster with many lights. Off is the previous path.").AllowServer();
        // Which light list the deferred pass walks. On, each 16x16 group gathers the froxels its own pixels read, tests
        // every entry against the slab between its nearest and farthest pixel, and the whole tile walks that one list
        // in step; off, each pixel walks its own froxel's list, the forward loop's input and so the parity A/B.
        // Chat-only: the image is the same either way, and the question is a bench question, not a setting.
        // <para>ON by default: on the docks save the walk took 0.81 ms against the froxel lists' 0.97. A pixel's
        // froxel changes slice every few pixels down a sloped floor, so a wave walked several lists at once; the
        // tile's list is one, and its depth bound is the surface's own.</para>
        DeferredTiles = G.Toggle("deferredtiles", "deferredtiles", true, Tier.ChatOnly).AllowServer();
        // On a device whose subgroups offer ballot, 1 has a wave read each light index once and broadcast it, and reduce the
        // tile's depth slab before one atomic. Chat-only; the deferred pick falls back automatically when wave ops are absent.
        DeferredWave = G.Toggle("deferredwave", "deferredwave", true, Tier.ChatOnly).AllowServer();
        TileVolume = G.Toggle("tilevolume", "Bake steady tile lights", true, Tier.ChatOnly,
                              help: "Tile lights that hold still are added up once into a 3D map of the area, and each pixel reads the "
                                  + "map instead of adding every light again. Lights that flicker or change stay live. Same image, faster "
                                  + "in areas lit by many tiles.").AllowServer();
        // The A/B for the blended lit stage reading the same volume: 0 has every see-through fragment add each baked
        // tile light itself again, as it did before the stage read the volume.
        BlendVolume = G.Toggle("blendvolume", "blendvolume", true, Tier.ChatOnly).AllowServer();
        // CX-786: light stock-shader soft-alpha foliage once per pixel after OIT material accumulation instead of once
        // per overlapping leaf layer; 0 restores per-layer forward lighting (LitBlended) for A/B parity comparison.
        OitFoliage = G.Toggle("oitfoliage", "oitfoliage", true, Tier.ChatOnly).AllowServer();
        // CX-188: the fallback light record's A/B -- allows unfurled ground decals to inherit the deferred pass's
        // surface lighting when the decal fold layer is unavailable; independent blended meshes always walk lights.
        LightRec = G.Toggle("lightrec", "lightrec", true, Tier.ChatOnly).AllowServer();
        ProbeGain = G.Slider("probegain", "Reflection strength", 0f, 4f, 0.05f, 1f, tier: Tier.ChatOnly,
                             help: "1 is the stock weighting. Fainter reflections are also cheaper: too faint a one traces no ray.").AllowServer();
        SsrRough = G.Slider("ssrrough", "Screen-space reflection roughness", 0.05f, 1f, 0.05f, 0.5f, tier: Tier.ChatOnly,
                            help: "Surfaces rougher than this keep the capture alone. Lower is cheaper.").AllowServer();
        SsrPlanarRes = G.Dropdown("ssrplanarres", "Mirror reflection detail", new[] { 2, 3, 4, 6, 8 }, 8,
                                  new[] { "half", "third", "quarter", "sixth", "eighth" },
                                  tier: Tier.ChatOnly,
                                  help: "The resolution the mirrored scene is drawn at. Lower is cheaper and softer.")
                        .Ladder(Quality.Reflections, 8, 8, 8, 4).AllowServer();
        HiddenLights = G.Toggle("hidden", "Hidden lights do not reflect", true, Tier.ChatOnly,
                                help: "A wet or glossy surface mirrors a light only where that light's shadow lets it -- a lamp on a terrace reflects in the street from where the ground sees over the parapet, not from the wall's foot.").AllowServer();
        Brdf = G.Toggle("brdf", "Modern materials", true, Tier.ChatOnly,
                        help: "Energy-conserving highlights, reflections that brighten at grazing angles and fade in crevices, and the "
                            + "extra material layers (metal, clear coat, sheen, glow) a .mtr can declare for Alloy. Off is the stock shading exactly.")
               .AllowServer();
        Grazing = G.Toggle("grazing", "Grazing sheen on classic materials", true, Tier.ChatOnly,
                           help: "Surfaces without a glTF material brighten at low viewing angles the way the stock renderer does. "
                               + "Off holds them at their head-on specularity. Rain still wets them.").AllowServer();
        SpecAa = G.Toggle("specaa", "Smooth highlights", true, Tier.ChatOnly,
                          help: "Widens a highlight that is narrower than a pixel, so glossy and normal-mapped surfaces do not sparkle "
                              + "or crawl in motion. Needs Modern materials.").AllowServer();
        G.Section("");
        BinReach = G.Slider("binreach", "Light reach", 0.1f, 4f, 0.05f, 0.65f, tier: Tier.ChatOnly,
                            help: "Fraction of each light's authored radius that lights the scene. 1 is the stock radius; lower is cheaper.")
                    .Ladder(Quality.Lighting, 0.5f, 0.6f, 0.65f, 1f).AllowServer();
        BinCap = G.Slider("bincap", "Lights per cluster", 0, AlloyLights.SortCap, 1, 0, tier: Tier.ChatOnly,
                          help: "0 keeps every light and lets the faint-light cutoff thin them per pixel. A cap keeps the N strongest per screen cluster: cheaper, but it draws the cluster grid where more lights overlap.")
                  .Ladder(Quality.Lighting, 16, 24, 0, 0).AllowServer();
        Relevance = G.Slider("relevance", "Faint-light cutoff", 0f, 0.1f, 0.005f, 0.01f, tier: Tier.ChatOnly,
                             help: "A light dimmer than this share of the brightest light at a pixel fades out and is skipped. Decided per pixel, so it never draws a grid. 0 = every light.")
                     .Ladder(Quality.Lighting, 0.03f, 0.02f, 0.01f, 0.005f).AllowServer();
        // CX-188 budget: the PERCEPTUAL reach. Where `binreach` scales every light's authored radius by one
        // number -- a look change, because the engine's curve still sits at ~14% of its peak at 0.8R -- this is
        // an ABSOLUTE brightness, so each light's walked and binned radius ends where that light stops being
        // visible. Chosen from first principles: at the foot of the sRGB ramp one 8-bit code step is 1/(12.92 x
        // 255) = 0.00030 display-linear, and a surface's own albedo and N.L take the light's contribution to
        // well under half of that again, so a light cut at 0.0003 cannot move a pixel by a code value.
        // <para>Measured honestly: on the engine's RANGE-NORMALISED curve that cut lands inside the last ~0.1%
        // of an ordinary lamp's radius, so it saves nothing there. What it does remove entirely is the dim end
        // -- a light mid-fade (light.fadeout), a faint glow, a lamp under full daylight -- whose cut radius
        // collapses to zero and which then costs no bin entry, no walk and no shadow at all.</para>
        Floor = G.Slider("floor", "Faint-light floor", 0f, 0.004f, 0.0001f, 0.0003f, tier: Tier.ChatOnly,
                         help: "A light stops reaching where its own brightness falls under this, instead of at its authored radius. "
                             + "The default is one display step at the darkest end, so the cut cannot be seen; raising it trades "
                             + "a visible dimming at the edge of every lamp's reach for a shorter walk. 0 = the authored radius.")
                 .Ladder(Quality.Lighting, 0.001f, 0.0005f, 0.0003f, 0.0003f).AllowServer();
        // CX-188 budget: the LIGHTING LOD. The three refinements Alloy adds to the engine's curve -- the
        // near-field core (#142), the sphere-sized specular lobe (#139) and the subsurface leak (#375) -- are
        // all shaped by a light you are standing in. On the fifth lamp down the street they are arithmetic
        // nobody can see, and the walk pays for them per light per pixel.
        // <para>Expressed as a SHARE of the pixel's brightest light, not as a count of the strongest N. A count
        // needs the Nth-largest contribution, which means loop-carried candidate slots in the hottest loop in
        // the renderer -- occupancy the feature would cost whether or not it is on, which is the lesson of the
        // reverted screen-space shadow mask. The share is light.relevance's own quantity, already computed:
        // continuous in position and in the light set, so a light drifting across the cut fades rather than
        // pops, and it costs three multiplies when it is off.</para>
        // <para>Shipped at 0.08: lights below 4% of the pixel's brightest skip specular, near-field core,
        // source-sized spread and subsurface leak on non-glossy surfaces, fading smoothly over 4%..8%. Glossy
        // surfaces keep their full specular lobes and mirror taps; set 0 for exact bit-parity benchmarking.</para>
        FullModel = G.Slider("fullmodel", "Full lighting model above", 0f, 0.5f, 0.01f, 0.08f, tier: Tier.ChatOnly,
                             help: "Lights contributing less than this share of the brightest light at a pixel are drawn with the "
                                 + "plain falloff: no extra punch at the centre, no source-sized highlight, no light bleeding "
                                 + "through the surface, and diffuse-only shading on non-glossy surfaces. Cheaper where many lamps overlap. 0 = every light gets everything.").AllowServer();
        ReachFade = G.Toggle("reachfade", "reachfade", true, Tier.ChatOnly).AllowServer();
    }
}
