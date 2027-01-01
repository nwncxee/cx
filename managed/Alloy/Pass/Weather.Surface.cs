using System;
using System.Diagnostics;
using System.Numerics;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>The world's response -- wet, snowed and puddled surfaces in the lit stage. Exposure is the rain
/// occlusion map sampled per fragment; HOW MUCH is three CPU integrators, uniforms the lit program reads, with
/// no per-texel storage. Puddle placement is the AO the lit stage already receives (ADR 0061), gated on a flat
/// up-facing normal, broken by world-space noise and ringed where the rain view's depth really is lower.</summary>
internal static unsafe partial class Weather
{
    /// <summary>The cover view's depth range is <c>2 x radius + margin</c> with margin = radius (CasterPass.Cover).</summary>
    private const float CoverDepthRadii = 3f;
    /// <summary>World height step a neighbour must stand above a point for the ring test to call it a hollow.</summary>
    private const float HollowStepM = 0.12f;
    /// <summary>Weather that starts this soon after an area edge was already running there: arrive soaked.</summary>
    private const float ArriveWindowSec = 10f;
    /// <summary>A server weather stop or kind switch within this many seconds of placement retracts a provisional
    /// arrival snap: the <c>ClientArea</c> packet carries pre-<c>OnAreaEnter</c> weather, which area-enter scripts
    /// often clear or replace right after placement.</summary>
    private const float ArriveCancelSec = 3f;
    /// <summary>R5: the share of the cover-edge knob the shelter kernel's world radius takes. The ramp a
    /// disk of that radius produces is about twice the radius across, so the knob stays "the feather, in
    /// metres" and the kernel is what delivers it.</summary>
    private const float EdgeKernelShare = 0.4f;
    /// <summary>...floored, so a zeroed cover-edge knob still filters at roughly one cover texel rather
    /// than collapsing to a single compare and its stair steps.</summary>
    private const float EdgeKernelMinM = 0.06f;
    /// <summary>The tap ceiling <c>cx_wx_edge</c>'s loop is written to.</summary>
    private const int EdgeTapsMax = 12;

    internal static Knob<bool> Arrive = null!;
    internal static Knob<float> EdgeBreak = null!, RunOff = null!, ShoreRim = null!;
    internal static Knob<int> EdgeTaps = null!;
    internal static Knob<float> WetStrength = null!, SnowStrength = null!, AccumSec = null!, DrySec = null!, MeltSec = null!,
                                PuddleThreshold = null!, PuddleEdge = null!, Splash = null!,
                                SnowAlbedo = null!, SnowSlope = null!, SnowPile = null!, SnowBump = null!, SnowSparkle = null!, SnowClump = null!, SnowWrap = null!, SnowSky = null!, SnowPileWidth = null!, SnowVary = null!, SnowDepth = null!, SnowSteps = null!;
    private static float _wet, _snow, _puddle;
    private static long _surfTicks;

    internal static float Snow => _snow;

    /// <summary>The wetness the lit stage's splice is handed (0 while the weather is off), for ground the
    /// wetness map has not reached and for stages that read neither map nor cover.</summary>
    internal static float WetShown => !_off && Enabled.V ? _wet * WetStrength.V : 0f;
    /// <summary>The snow cover a footfall answers to (0 while the weather is off).</summary>
    internal static float SnowShown => !_off && Enabled.V ? _snow * SnowStrength.V : 0f;

    private static void DeclareSurfaceUserKnobs()
    {
        G.Section("Precipitation & ground");
        WetStrength = G.Slider("wet", "Wet surfaces", 0f, 1f, 0.05f, 1f,
                               help: "Darkens exposed ground and roofs into glossy, reflective rain-soaked surfaces with puddles. 0 disables wet surfaces.").AllowServer();
        SnowStrength = G.Slider("snow", "Snow cover", 0f, 1f, 0.05f, 1f,
                                help: "Coats exposed ground, roofs, and ledges with accumulating snow and drifts during snowfall. 0 disables snow buildup.").AllowServer();
    }

    private static void DeclareSurfaceAdvKnobs()
    {
        G.Section("Ground & puddles");
        AccumSec = G.Slider("accum", "Soak & snow buildup time", 5f, 600f, 5f, 60f, "s", Tier.Advanced,
                            help: "Seconds of heavy rain or snow needed for surfaces to become fully soaked or snow-covered. How much snow an area settles at depends on the area and the module's date, and is the same for every player there.").AllowServer();
        DrySec = G.Slider("dry", "Ground dry-out time", 10f, 1800f, 10f, 180f, "s", Tier.Advanced,
                          help: "Seconds it takes for wet ground and puddles to dry after rain stops.").AllowServer();
        MeltSec = G.Slider("melt", "Snow melt time", 30f, 7200f, 30f, 150f, "s", Tier.Advanced,
                           help: "Seconds a full cover of snow takes to melt away after the snow stops falling. Rain melts it three times as fast.").AllowServer();
        G.Section("");
        Arrive = G.Toggle("arrive", "Arrive into settled weather", true, Tier.ChatOnly,
                          help: "Where rain or snow is already falling when you enter an area, the ground is already soaked or snow-covered, instead of becoming so in front of you.").AllowServer();
        Splash = G.Slider("splash", "Puddle ripples", 0f, 1f, 0.05f, 1f, tier: Tier.ChatOnly,
                          help: "Rings spread where drops hit standing water, at their own size in the world -- they shrink with distance like anything else. 0 = off.")
                  .Ladder(Quality.Weather, 0f, 1f, 1f, 1f).AllowServer();
        EdgeBreak = G.Slider("edgebreak", "Shelter edge breakup", 0f, 1f, 0.05f, 0.5f, tier: Tier.ChatOnly,
                             help: "How ragged the line between wet and sheltered ground is. 0 draws the roof's own outline; higher lets splash-back and gusts wander it, which is what a real eave leaves.").AllowServer();
        EdgeTaps = G.Slider("edgetaps", "Shelter edge taps", 1, EdgeTapsMax, 1, 8, tier: Tier.ChatOnly,
                            help: "Depth compares each wet fragment makes against the cover map to find the edge. Fewer is cheaper and grainier at the boundary.")
                    .Ladder(Quality.Weather, 3, 5, 8, EdgeTapsMax).AllowServer();
        RunOff = G.Slider("runoff", "Run-off on walls", 0f, 1f, 0.05f, 0.6f, tier: Tier.ChatOnly,
                          help: "Rain running down a wall it strikes: streaks rather than an even sheen, and a darker band where the run-off collects at the foot. 0 = even.").AllowServer();
        ShoreRim = G.Slider("shorerim", "Puddle rim", 0f, 1f, 0.05f, 0.7f, tier: Tier.ChatOnly,
                            help: "Ground right at a puddle's edge is soaked through: a darker, more saturated rim around standing water. 0 = none.").AllowServer();
        SnowAlbedo = G.Slider("snowalbedo", "Snow brightness", 0.3f, 1f, 0.05f, 0.75f, tier: Tier.ChatOnly,
                              help: "Albedo of settled snow. Fresh snow is near white.").AllowServer();
        SnowSlope = G.Slider("snowslope", "Snow holds to", 10f, 85f, 5f, 55f, "°", Tier.ChatOnly,
                             help: "Steepest slope snow still lies on. Higher = snow on steeper roofs and banks.").AllowServer();
        SnowPile = G.Slider("snowpile", "Drift against walls", 0f, 2f, 0.1f, 1f, tier: Tier.ChatOnly,
                            help: "Mounds banked against walls and ledges, rising toward whatever stands higher. 0 = even cover.").AllowServer();
        SnowPileWidth = G.Slider("snowpilewidth", "Drift width", 0.3f, 4f, 0.1f, 1.5f, "m", Tier.ChatOnly,
                                 help: "How far out from a wall its drift reaches before the cover is level again.").AllowServer();
        SnowVary = G.Slider("snowvary", "Ground variation", 0f, 1f, 0.05f, 0.5f, tier: Tier.ChatOnly,
                            help: "Uneven depth across open ground: patches of thinner and thicker cover.").AllowServer();
        SnowDepth = G.Slider("snowdepth", "Snow depth", 0f, 0.6f, 0.02f, 0.25f, "m", Tier.ChatOnly,
                             help: "Height prominence of wind-sculpted drifts, mound relief and crevice shadowing. 0 = flat shading only.").AllowServer();
        SnowSteps = G.Slider("snowsteps", "Relief steps", 4f, 24f, 1f, 10f, tier: Tier.ChatOnly,
                             help: "Retained for preset compatibility.")
                     .Ladder(Quality.Weather, 4f, 6f, 10f, 16f).AllowServer();
        SnowBump = G.Slider("snowbump", "Mound relief", 0f, 1f, 0.05f, 0.5f, tier: Tier.ChatOnly,
                            help: "Soft mounds in the cover, so it lights like drifted snow rather than paint. 0 = flat.").AllowServer();
        SnowSparkle = G.Slider("snowsparkle", "Sparkle", 0f, 1f, 0.05f, 0.5f, tier: Tier.ChatOnly,
                               help: "Glints on lit snow that shift as the view moves. 0 = off.").AllowServer();
        SnowClump = G.Slider("snowclump", "Crunchy snow", 0f, 1f, 0.05f, 0.7f, tier: Tier.ChatOnly,
                             help: "Trodden snow breaks into lumps: round footprints, on paths, and along the edge where the cover runs out. 0 = smooth.").AllowServer();
        SnowWrap = G.Slider("snowwrap", "Soft lighting", 0f, 1f, 0.05f, 0.4f, tier: Tier.ChatOnly,
                            help: "Light scatters inside snow, so the terminator wraps past the sun-facing edge. 0 = hard.").AllowServer();
        SnowSky = G.Slider("snowsky", "Sky in the shade", 0f, 2f, 0.1f, 0.6f, tier: Tier.ChatOnly,
                           help: "Shaded snow takes the sky's colour (the blue in a snow shadow). 0 = off.").AllowServer();
        PuddleThreshold = G.Slider("puddle", "Puddle threshold", 0f, 1f, 0.05f, 0.5f, tier: Tier.ChatOnly,
                                   help: "Wetness at which puddles start to fill. 1 = never.").AllowServer();
        PuddleEdge = G.Slider("puddleedge", "Puddle edge", 0.02f, 0.5f, 0.01f, 0.2f, tier: Tier.ChatOnly,
                              help: "Softness of a puddle's shoreline, as a share of its depth.").AllowServer();
        DeclareSnowGroundKnobs();
    }

    /// <summary>The surface integrator's own lifetime: the frame it last integrated. A frame makes as many lit
    /// uploads as the issue loop has program switches, and the wetness must not follow that count.</summary>
    private sealed class SurfaceTickState { public int Frame = -1; }
    private static SurfaceTickState _surfTick = new();

    /// <summary>An area transition's arrival lifetime: between <c>CNWCArea::LoadArea</c> and
    /// <c>SendPlayerToServerArea_AreaLoaded</c> leaving the client (including any <see cref="LightmapBake"/> hold),
    /// the player is not yet placed on the server and <c>OnAreaEnter</c> has not run -- surface integrators wait
    /// for placement, and an immediate post-placement stop or kind switch retracts provisional arrival cover.</summary>
    private sealed class ArrivalState
    {
        public SendAreaLoadedFn* PlacedSlot;
        public bool AwaitingPlacement;
        public bool PendingArrive;
        public long PlacedTicks;
    }
    private static ArrivalState _arr = new();

    private static bool InEarlyStopWindow(long now)
        => _arr.AwaitingPlacement
        || (_arr.PlacedTicks != 0 && (now - _arr.PlacedTicks) / (float)Stopwatch.Frequency < ArriveCancelSec);

    /// <summary>The integrators, by wall clock, ONCE in frame <paramref name="frame"/>: every later lit upload in
    /// the same frame integrates nothing, so wetness and snow follow elapsed time and not how many times the frame
    /// bound a lit program.</summary>
    private static void TickSurface(int frame)
    {
        if (frame == _surfTick.Frame) return;
        _surfTick.Frame = frame;
        long now = Stopwatch.GetTimestamp();
        float dt = _surfTicks == 0 ? 0f : MathF.Min((float)(now - _surfTicks) / Stopwatch.Frequency, 0.25f);
        _surfTicks = now;
        if (_off || !Enabled.V)
        {
            _wet = _snow = _puddle = 0f;
            TickSnowFill(dt);   // the prints go with the snow they were pressed in
            return;
        }
        bool rain = CurrentKind == Kind.Rain && Density > 0f, snow = CurrentKind == Kind.Snow && Density > 0f;
        bool early = InEarlyStopWindow(now);
        ref readonly RustSnowAreaNow area = ref TickSnowArea(dt, snow, early);
        if (_arr.AwaitingPlacement) { _wet = _snow = _puddle = 0f; return; }
        bool fresh = _arr.PendingArrive && _arr.PlacedTicks != 0 && (float)(now - _arr.PlacedTicks) / Stopwatch.Frequency < ArriveWindowSec;
        // snow a server holds here needs no snowfall, and what it asks for as the player enters is not seen to build up
        bool lying = fresh && area.Lies != 0 && _snow == 0f;
        if (Arrive.V && (area.Changed != 0 ? early : lying)) _snow = area.Cover;
        if (_arr.PendingArrive && (rain || snow))
        {
            _arr.PendingArrive = false;
            _mapArrive = fresh && Arrive.V && rain;
            if (fresh && Arrive.V) { _wet = rain ? 1f : 0f; _snow = area.Cover; _puddle = rain && PuddleThreshold.V < 1f ? 1f : 0f; }
        }
        RustP18SurfaceIntegrators next = RustHost.P18EnvSurfaceTickStep(
            new RustP18SurfaceIntegrators { Wet = _wet, Snow = _snow, Puddle = _puddle },
            dt, rain, Density, AccumSec.V, DrySec.V, PuddleThreshold.V, in area);
        _wet = next.Wet;
        _snow = next.Snow;
        _puddle = next.Puddle;
        TickSnowFill(dt);
    }

    /// <summary>The footprints' clock and box as the frame's first lit bind read them: a clock that ran on would refill every
    /// lit block at every pass.</summary>
    internal struct TrackLatch
    {
        public int Frame;
        public bool On;
        public Vector2 Clock;
        public Vector4 Bounds;
    }

    /// <summary>The lit stage's <c>uWeather</c>: how wet, how much snow, how full of puddles, and which <c>/weather viz</c> view. The
    /// same all frame, which <see cref="AlloyRenderer.VkSurfaces"/> goes by.</summary>
    internal static Vector4 SurfaceTerms(bool capturing)
    {
        TickSurface(AlloyRenderer.FrameSeq);
        return capturing || _off || !Enabled.V ? default : new Vector4(_wet * WetStrength.V, _snow * SnowStrength.V, _puddle, Viz.V);
    }

    /// <summary>What a lit stage reads of the weather: the amounts, the look, and the cover view (zero matrix = no map, which
    /// the stage reads as fully exposed).</summary>
    internal static void LitTerms(ref RustAlloyLitTerms t, bool capturing, ref TrackLatch tracks)
    {
        t.Weather = SurfaceTerms(capturing);
        bool on = !capturing && !_off && Enabled.V;
        float radius = MathF.Max(CoverRange.V, 1f);
        // w = the water film's roughness in the engine's alpha units; the knob is perceptual
        t.WeatherLook = new Vector4(WetDark.V, SnowAlbedo.V, PuddleEdge.V, FilmRough.V * FilmRough.V);
        t.SnowLook = new Vector4(SnowSparkle.V, SnowBump.V, SnowPile.V, MathF.Cos(SnowSlope.V * MathF.PI / 180f));
        // z = the drift width in cover-view uv (the fit is 2 x radius across), w = ground variation
        t.SnowLight = new Vector4(SnowWrap.V, SnowSky.V, SnowPileWidth.V * 0.5f / radius, SnowVary.V);
        t.SnowPom = new Vector4(SnowDepth.V, SnowSteps.V, TilesetSkipsSnow ? 1f : 0f, SnowFillNow);
        SnowTerms(ref t, on);
        bool cover = on && Cover.V && CasterPass.CoverFresh;
        t.CoverVp = cover ? CasterPass.CoverVp : default;
        // z = uv per metre in the cover view (the fit is 2 x radius across), for the soft-edge taps
        t.CoverLayer = new Vector4(CasterPass.CoverLayer, HollowStepM / (CoverDepthRadii * radius), CoverSoft.V * 0.5f / radius, SplashRate(capturing));
        t.WxEdge = EdgeTerms(cover);
        t.WxCache = CacheTerm(cover);
        BindTracks();
        if (tracks.Frame != AlloyRenderer.FrameSeq || tracks.On != on)
            tracks = new TrackLatch { Frame = AlloyRenderer.FrameSeq, On = on, Clock = TrackUniform(on), Bounds = TrackBoundsUniform(on) };
        t.WxRun = new Vector4(on ? RunOff.V : 0f, on ? ShoreRim.V : 0f, tracks.Clock.X, tracks.Clock.Y);
        t.TrackBounds = tracks.Bounds;
    }

    /// <summary>R5: the shelter kernel <c>cx_wx_edge</c>'s <c>CxWetOpen</c> runs -- uv per metre in the cover
    /// view, the kernel's world radius, the breakup amount and the tap count. A zero uv per metre is "no
    /// cover map" and every consumer falls back to its own coarse read, so this is also how the test stands
    /// down on a captured or weather-less frame.</summary>
    private static Vector4 EdgeTerms(bool cover)
    {
        float radius = MathF.Max(CoverRange.V, 1f);
        return new Vector4(cover ? 0.5f / radius : 0f, MathF.Max(CoverSoft.V * EdgeKernelShare, EdgeKernelMinM), EdgeBreak.V, RustHost.P18EnvWeatherEdgeTapsClamp(EdgeTaps.V));
    }

    /// <summary>What a grass stage reads of the weather: the cover view, its layer and the kernel, so a blade draws the SAME
    /// boundary the ground under it does, the wetness map and the snow field. The lit stage gets these through
    /// <see cref="LitTerms"/>; nothing else may grow its own shelter test.</summary>
    internal static void GrassTerms(ref RustAlloyGrassTerms t)
    {
        MapTerms(false, out t.WxMapXf, out t.WxMapP);
        bool cover = !_off && Enabled.V && Cover.V && CasterPass.CoverFresh;
        t.CoverVp = cover ? CasterPass.CoverVp : default;
        t.CoverLayer = new Vector4(CasterPass.CoverLayer, 0f, 0f, 0f);
        t.WxEdge = EdgeTerms(cover);
        t.WxCache = CacheTerm(cover);
        t.CoverEsm = EsmTerms(false);
    }

    /// <summary>Drops per cell per period, 0..1: the density under the splash knob while it rains.</summary>
    internal static float SplashRate(bool capturing)
        => !capturing && !_off && Enabled.V && CurrentKind == Kind.Rain ? Density * Splash.V : 0f;

    /// <summary>The value a GLSL library declares for <c>const float NAME = V;</c>, or NaN when it does not
    /// declare one. Read once at SelfCheck to hold the ripple library's own constants to each other.</summary>
    private static float GlslConst(string src, string name)
    {
        int at = src.IndexOf("const float " + name + " = ", StringComparison.Ordinal);
        if (at < 0) return float.NaN;
        at += 12 + name.Length + 3;
        int end = src.IndexOf(';', at);
        return end > at && float.TryParse(src.AsSpan(at, end - at), System.Globalization.NumberStyles.Float,
                                          System.Globalization.CultureInfo.InvariantCulture, out float v) ? v : float.NaN;
    }

    /// <summary>Clears lying surface weather and re-arms arrival without moving the placement clock or gate.</summary>
    private static void ClearArrivalSurface()
    {
        _wet = _snow = _puddle = 0f;
        _arr.PendingArrive = true;
        _surfTick.Frame = -1;
        ResetCoverDir();
        MapReset();
        TrackReset();
    }

    private static void ResetSurface()
    {
        ClearArrivalSurface();
        _arr.AwaitingPlacement = false;
        _arr.PlacedTicks = Stopwatch.GetTimestamp();
    }

    private static string SurfaceStats() => $" wet {_wet:F2} snow {_snow:F2}{SnowAreaStats()} puddle {_puddle:F2}{TrackStats()}";

    /// <summary>The ripple library is world-sized and the pixel footprint only fades it: a text check on the
    /// library plus a real arithmetic one on its constants -- the 2x2 cell neighbourhood <see cref="RippleLib"/>
    /// walks is exact ONLY while the crest reach stays under half a cell, and a ring appearing from a cell
    /// nobody sampled is a hole in the field with no log line behind it.</summary>
    private static void RippleSelfCheck(Checker check)
    {
        string r = RippleLib;
        check.Expect(!r.Contains("CX_IMPACT_RUNGS") && !r.Contains("CX_IMPACT_STEP") && !r.Contains("CxWeatherImpactAt(")
          && !r.Contains("vec2 CxWeatherImpact(") && !r.Contains("CxWeatherImpactRough("),
          "the mip ladder and its entry points are gone from the ripple library");
        float cell = GlslConst(r, "CX_RIPPLE_CELL_M"), reach = GlslConst(r, "CX_RIPPLE_REACH_M");
        float life = GlslConst(r, "CX_RIPPLE_LIFE"), crest = GlslConst(r, "CX_RIPPLE_CREST_M");
        check.Expect(reach > 0.04f && reach < 0.12f && life >= 0.35f && life <= 0.7f && crest > 0.004f && crest < reach,
          $"a ring is a real drop's ring: {reach * 100f:F0} cm of reach over {life:F2} s, crest {crest * 100f:F1} cm");
        check.Expect(reach < cell * 0.5f,
          $"the 2x2 cell walk covers the reach ({reach:F3} m < half of the {cell:F2} m cell)");
        string tile = ShaderSource.Get("cx_wx_ripl_c.glsl");
        check.Expect(r.Contains("vec2 CxRippleLayer(vec2 p, float rate, float salt)")
          && r.Contains("kept = CxWeatherRippleFade(px);") && r.Contains("textureLod(uWxRipple, p / (CX_RIPPLE_CELL_M * CX_RIPPLE_WRAP), 0.0).xy * kept;")
          && tile.Contains("vec2 g = CxRippleLayer(p, uRate, 0.0) + CxRippleLayer(p + CX_RIPPLE_CELL_M * 0.5, uRate, 37.0);")
          && tile.Contains("imageStore(uOut, t, vec4(-g, 0.0, 0.0));"),
          "the footprint FADES the baked rings and never reaches the lattice or the reach that size them");
        check.Expect(GlslConst(r, "CX_RIPPLE_WRAP") == GlslConst(tile, "CX_RIPPLE_WRAP") && r.Contains($"layout(binding = {RippleUnit}) uniform sampler2D uWxRipple;"),
          "the ripple tile wraps the lattice at the period the stages read it at");
        check.Expect(ShaderStages.Source(AlloyRenderer.ShdLitFs).Contains("CxWeatherRipple(vWorld.xy, uCoverLayer.w, wxPx, wxRing)")
          && ShaderStages.Source(AlloyRenderer.ShdWaterFs).Contains("CxWeatherRipple(vWaterSurfaceCoords.xy, uSplash, CxWeatherImpactPx(vWorld, V), fSplashFade)"),
          "the film and the water surface both ring from the one library");
    }

    /// <summary>The world-space ripple library: rings of a fixed physical size, spawned per world cell, and
    /// the footprint fade that takes them out once a crest is thinner than a pixel or two. The water stage
    /// includes it too, so the sea and the puddles ring alike.</summary>
    internal static string RippleLib => ShaderSource.Get("cx_wx_impact.glsl");

    /// <summary>The lit main's splice, between material synthesis and the lighting: exposure, then the three
    /// masks, then the surface rewritten under them, on every surface: content that hosts its own weather body
    /// (<c>td_ground_fs</c>) stands it down on <c>CX_ALLOY</c>. <c>/weather viz 2</c> paints exposure.</summary>
    internal static string LitSplice => ShaderSource.Get("cx_wx_litsplice.glsl");

    /// <summary>The wet reflection, after the material's own probe term, in the ENGINE's form: the probe
    /// sample TINTS the light already arriving, behind a Schlick Fresnel. Added radiance gave the probe's one
    /// capture point away -- a fire's reflection smeared past the range the light itself reaches -- while a
    /// tint cannot exceed the light that is there. Kept blurry: one cube cannot mirror a plaza sharply.</summary>
    internal static string LitSpliceProbe => ShaderSource.Get("cx_wx_litprobe.glsl");

    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        string lit = ShaderStages.Source(AlloyRenderer.ShdLitFs);
        check.Expect(lit.IndexOf("uniform sampler2DArrayShadow uSunShadow;", StringComparison.Ordinal) < lit.IndexOf("float CxWeatherExposure(", StringComparison.Ordinal),
          "the weather lib composes after the sun shadow lib it samples");
        check.Expect(lit.Contains(LitSplice) && lit.Contains(LitSpliceProbe), "the lit main carries both splices");
        check.Expect(lit.IndexOf("float spec = pbr.x, rough = pbr.y, metal = pbr.z;", StringComparison.Ordinal) < lit.IndexOf("float wxWet = 0.0", StringComparison.Ordinal)
          && lit.IndexOf("float wxWet = 0.0", StringComparison.Ordinal) < lit.IndexOf("vec3 base = albedo * matDiffuse;", StringComparison.Ordinal),
          "the surface splice sits after synthesis and before the lighting reads albedo/rough/spec");
        check.Expect(!LitSplice.Contains("vec3 Ng =") && LitSplice.Contains("CX_SLOT_NOSHADOW")
          && LitSplice.Contains("CX_SLOT_NOSNOW") && LitSplice.Contains("CX_SLOT_NOWET"),
          "the surface splice keeps the face-flipped geometric normal and rejects no-shadow transition sheets and no-snow/no-wet materials");
        check.Expect(lit.Contains("uniform vec3 uFogSkyColor;") && lit.IndexOf("float sunVis = ", StringComparison.Ordinal) < lit.IndexOf("if (wxSnow > 0.0)\n            {\n                // scatter", StringComparison.Ordinal)
          && lit.IndexOf("vec3 ambient = ", StringComparison.Ordinal) < lit.IndexOf("ambient += wxFill", StringComparison.Ordinal),
          "the snow light block sees the sky colour, the sun visibility and the ambient it adds to");
        check.Expect(lit.Contains("uniform int uOit;") && lit.IndexOf("uniform int uOit;", StringComparison.Ordinal) < lit.IndexOf("uCoverEsmP.z > 0.5 && uOit == 0", StringComparison.Ordinal),
          "the exposure read sees the OIT mode before it picks the filtered map");
        check.Expect(WeatherCull.Contains("uniform float uBack;") && WeatherCull.Contains("sunVis = CxSunShadow(P, uAreaDir, 1.0, 1.0);") && WeatherCull.Contains("CxWxPhase(-uAreaDir, V, g) * sunVis"), "the sun reaches a drop through its phase lobe and the cascades");
        check.Expect(WeatherCull.Contains("uniform sampler2DArrayShadow uCover;") && WeatherCull.Contains("CxCovered(Pc)) >= 0.5") && WeatherCull.Contains("if (!keep ||"),
          "the precipitation cull tests each drop against the cover map and drops the covered");
        check.Expect(WeatherCull.Contains("uKind == 3 ? CxLip(P, R, U)") && WeatherCull.Contains("if (CxCovered(P) >= 0.5) return 0.0;"),
          "a drip instance survives only under a lip: covered here, open within the feather");
        check.Expect(ShaderContract.LinearSafe(RainFs) && ShaderContract.LinearSafe(SnowFs), "the precipitation stages stay linear");
        check.Expect(WeatherCull.IndexOf("vec3 CxWxLampsDir(", StringComparison.Ordinal) < WeatherCull.IndexOf("if (uLit != 0)", StringComparison.Ordinal)
          && WeatherCull.Contains("#define CX_CLUSTER_XY cxClusterXY") && WeatherVs.Contains("vLight = q.light;")
          && RainFs.Contains("uTint * vLight") && SnowFs.Contains("uTint * vLight"),
          "rain and snow take the light rig once per drop in the cull and both fragment stages multiply it in");
        check.Expect(KindOf(1) == Kind.Rain && KindOf(2) == Kind.Snow && KindOf(0) == Kind.None && KindOf(7) == Kind.None,
          "stock rows 1/2 map to rain/snow, row 0 and the fog row to none");
        RippleSelfCheck(check);
        SplashSelfCheck(check);
        TrackSelfCheck(check);
        SnowTreadSelfCheck(check);
        FootDustSelfCheck(check);
        SnowStepApprovedExamples(check);
        ExtenderLog? wasLog = _log;
        _log ??= log;
        try { CreaturePrintApprovedExamples(check); }
        finally { _log = wasLog; }
        AreaEdgeSelfCheck(check);
        StepSelfCheck(check);
        SnowAreaSelfCheck(check);
        check.Expect(RustHost.cxrs_alloy_weather_abi_size(0) == (nuint)System.Runtime.CompilerServices.Unsafe.SizeOf<RustAlloyWeatherBegin>()
                     && RustHost.cxrs_alloy_weather_abi_size(1) == (nuint)System.Runtime.CompilerServices.Unsafe.SizeOf<RustAlloyWeatherOut>(),
                     "the precipitation cull's begin and record answers are the size Rust writes");
        check.Expect(RustHost.cxrs_alloy_wx_surface_abi_size(0) == (nuint)System.Runtime.CompilerServices.Unsafe.SizeOf<RustAlloyWxSurfaceBegin>()
                     && RustHost.cxrs_alloy_wx_surface_abi_size(1) == (nuint)System.Runtime.CompilerServices.Unsafe.SizeOf<RustAlloyWxSurfaceOut>()
                     && RustHost.cxrs_alloy_wx_surface_abi_size(2) == (nuint)System.Runtime.CompilerServices.Unsafe.SizeOf<RustAlloyWxStep>(),
                     "the weather surface's begin, record answer and dispatch are the size Rust reads and writes");
        float d = Density; Kind k = CurrentKind; bool en = Enabled.V;
        // the rates are the player's cx.cfg (weather.accum=5 reads 20x faster): pin the declared ones
        float accum = AccumSec.V, dry = DrySec.V, melt = MeltSec.V;
        AccumSec.V = AccumSec.Default; DrySec.V = DrySec.Default; MeltSec.V = MeltSec.Default;
        Enabled.V = true; Density = 1f; CurrentKind = Kind.Rain; _wet = 0f; _surfTicks = Stopwatch.GetTimestamp() - Stopwatch.Frequency / 10;
        TickSurface(1); check.Expect(_wet > 0f && _wet < 0.01f, $"one 100ms rain tick soaks a little, not a lot (wet {_wet:F4}, accum {AccumSec.V:F0}s, interior {FrameInputs.Interior}, arrive {_arr.PendingArrive})");
        CurrentKind = Kind.None; Density = 0f; float w = _wet; _surfTicks = Stopwatch.GetTimestamp() - Stopwatch.Frequency / 10;
        TickSurface(2); check.Expect(_wet < w, "a dry tick decays");
        ResetSurface(); Density = 1f; CurrentKind = Kind.Snow; _surfTicks = Stopwatch.GetTimestamp() - Stopwatch.Frequency / 10;
        TickSurface(3); check.Expect(_snow == SnowTarget && _snow is >= 0.35f and <= 0.95f && _wet == 0f, $"snow already running at the area edge arrives as deep as the area has it (snow {_snow:F2} of {SnowTarget:F2})");
        _arr.PendingArrive = true; _arr.AwaitingPlacement = false; _arr.PlacedTicks = Stopwatch.GetTimestamp() - Stopwatch.Frequency * 60;
        _snow = 0f; _surfTicks = Stopwatch.GetTimestamp() - Stopwatch.Frequency / 10;
        TickSurface(4); check.Expect(_snow > 0f && _snow < 0.01f, $"snow starting a minute after the edge accumulates from nothing (snow {_snow:F4})");
        // CX-530: the oracle is elapsed time, not the call count -- a frame that binds the lit program forty times
        // must soak exactly as much as one that binds it once, which is what lets the bind reuse its staged block
        _arr.PendingArrive = false; _wet = 0f; Density = 1f; CurrentKind = Kind.Rain;
        _surfTicks = Stopwatch.GetTimestamp() - Stopwatch.Frequency / 10;
        TickSurface(5); float once = _wet;
        _surfTicks = Stopwatch.GetTimestamp() - Stopwatch.Frequency / 10;
        TickSurface(5);
        check.Expect(_wet == once, $"a second lit upload inside frame 5 integrates nothing (wet {_wet:F5}, was {once:F5})");
        TickSurface(6);
        check.Expect(_wet > once, $"frame 6 integrates the 100 ms that passed (wet {_wet:F5}, was {once:F5})");
        // Interior-flagged areas (CNWCArea.Flags bit 0): vanilla allows scripted weather there (fake exteriors,
        // skyboxed courtyards) while dry interiors receive no weather and must remain idle.
        bool intWas = FrameInputs.Interior, covWas = Cover.V, mapWetWas = _vks.MapWetted, offWas = _off, failWas = _failed;
        int vizWas = Viz.V, maxWas = MaxCount.V, cntWas = _count, dripWas = _drips, drawnWas = _drawn;
        long tickWas = _ticks;
        float dsWas = DensityScale.V, wobWas = _wobble, spTWas = _splashT;
        double phWas = _phase;
        Vector3 fallWas = _fall;
        _off = false; _failed = false; DensityScale.V = 1f; MaxCount.V = MaxCount.Default;
        FrameInputs.Interior = true; Cover.V = true; _vks.MapWetted = false; Viz.V = 0;
        CurrentKind = Kind.None; Density = 0f; _wet = _snow = _puddle = 0f;
        check.Expect(VeilShare == 0f && !CoverWanted && !SurfacesVk && StageVk(Vector2.Zero, out _, out _) < 0,
          "a dry interior-flagged area stays idle with no precipitation, veil, cover bake, or surface pass");
        CurrentKind = Kind.Rain; Density = 1f; _arr.PendingArrive = false;
        _surfTicks = Stopwatch.GetTimestamp() - Stopwatch.Frequency / 10;
        TickSurface(7);
        check.Expect(_wet > 0f && VeilShare > 0f && CoverWanted && SurfacesVk && StageVk(Vector2.Zero, out _, out _) > 0,
          $"an interior-flagged area receiving rain runs Alloy precipitation, veil, cover, and surface wetting like vanilla (wet {_wet:F4})");
        FrameInputs.Interior = intWas; Cover.V = covWas; _vks.MapWetted = mapWetWas; Viz.V = vizWas;
        _off = offWas; _failed = failWas; DensityScale.V = dsWas; MaxCount.V = maxWas;
        _count = cntWas; _drips = dripWas; _drawn = drawnWas; _ticks = tickWas;
        _wobble = wobWas; _splashT = spTWas; _phase = phWas; _fall = fallWas;
        Density = d; CurrentKind = k; Enabled.V = en; _wet = _snow = _puddle = 0f; _surfTicks = 0;
        _arr.PendingArrive = false; _arr.AwaitingPlacement = false; _arr.PlacedTicks = 0;
        _surfTick = new SurfaceTickState();
        AccumSec.V = accum; DrySec.V = dry; MeltSec.V = melt;
        MapSelfCheck(check, lit);
        SurfaceLookSelfCheck(check, lit);
        StormSelfCheck(check);
        log.Info(check.Ok ? "Weather.SelfCheck: passed" : "Weather.SelfCheck: FAILED");
    }
}
