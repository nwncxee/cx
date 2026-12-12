using System;
using System.Globalization;
using System.Numerics;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// The Alloy colour pass's HDR target and the post chain that resolves it -- bloom, tonemap, encode. The
/// passes render into an RGBA16F attachment holding LINEAR values, unclamped, so a carried torch keeps its
/// overbright range instead of flattening to 8-bit white, and one full-screen pass spends it. The target owns
/// its depth too, and a refusal is the whole frame's business: <see cref="Begin"/> is asked before staging.
/// </summary>
internal static unsafe class PostChain
{
    /// <summary>Tonemap operators, <c>post.tonemap</c>'s stored value; the cfg and chat form is the name
    /// (<c>post.tonemap=aces</c>). There is no off: the shoulder is the identity below its knee and differs
    /// from a clip only on highlights. ACES is the default, mixed against that shoulder by
    /// <c>post.acesmix</c>; Neutral is Khronos PBR Neutral, fixed, whose toe darkens 0.01 linear 16x.</summary>
    internal const int TonemapShoulder = 1, TonemapAces = 2, TonemapNeutral = 3;

    /// <summary>The Alloy colour passes of THIS pass are drawing into the HDR target. The owned frame does
    /// not run at all when this is false -- there is no un-resolved variant of it.</summary>
    internal static bool Armed { get; private set; }

    /// <summary>Resolves this session -- the [alloy] period line prints it. A number that stays 0 while the
    /// world renders is the "HDR never engaged, you are seeing the fallback" case, and the arm-time log line
    /// says which target refused.</summary>
    internal static int Resolves { get; private set; }
    /// <summary>Resolves since boot, never reset -- "did a world frame cover the screen this frame" is a
    /// compare against the value at the last present.</summary>
    internal static int ResolveSeq { get; private set; }

    /// <summary>A frame outside the post chain covered the whole present image (the Vulkan frame): counted as a resolve.</summary>
    internal static void Painted() { Resolves++; ResolveSeq++; }

    private static bool _on = true;
    /// <summary>The <c>hdr</c> boot decision, published because it is a REFUSAL the cutover has to know
    /// about at arm time: <c>hdr=0</c> makes <see cref="Precheck"/> refuse every pass forever, and there is
    /// no engine frame behind that refusal -- the world would be bare clear colour for the session. Reported
    /// apart from a latched stand-down, because that is a CHOICE and this an INCAPACITY (ADR 0010).</summary>
    internal static bool Configured => _on;

    /// <summary>...and the latched half.</summary>
    internal static bool Failed => _down.Failed;
    private static readonly StandDown _down = new("PostChain");
    private static ExtenderLog? _log;
    /// <summary>The colour the HDR buffer was last cleared to -- the void, for the period line.</summary>
    private static Vector3 _lastClear;

    /// <summary>The engine's clear colour the last pass began with, display space, as the engine set it.</summary>
    internal static Vector3 LastClear => _lastClear;

    /// <summary>The engine's own gamma gate, <c>GetGlobalShaderParami(0)</c> -- the value that becomes
    /// <c>#define GAMMA_CORRECTION</c> in every engine shader and makes <c>ApplyColorSpace</c> the identity
    /// when it is 0. Asked once per pass in <see cref="Precheck"/>: it is a settings-driven global and
    /// reading it is one call. Unresolved means "on", which is what this client measures.</summary>
    private static RiGetGlobalShaderParamiFn _gammaParam;
    private const uint GammaParam = 0;

    /// <summary>The RENDER scale -- the owned 3D frame's size as a fraction of the display target's, per axis.
    /// <c>post.scale</c> under FSR, whose choice alone shows the slider and has a temporal upscaler to answer for it; 1
    /// under SMAA and Off. The engine's 2D UI never sees it. The knob's range is <see cref="MinScale"/>..<see cref="MaxScale"/>
    /// because a 0x0 target is a refusal, not a look.</summary>
    private static float _scale => Post.Aa.V == Post.AaFsr ? Post.Scale.V : 1f;
    internal const float MinScale = 0.25f, MaxScale = 2f;


    internal static void Attach(ExtenderLog log)
    {
        _log = log;
        // The one boot decision in this class: since #132 there is no Alloy frame without the resolve, so
        // alloy.hdr=0 is not a look toggle but a stand-down of the whole Alloy frame -- Restart, read through Boot.
        _on = Renderer.Hdr.Boot;
        _gammaParam = EngineFn.RiGetGlobalShaderParami;
        if (_gammaParam == null)
            log.Info("PostChain: RenderInterface::GetGlobalShaderParami unresolved -- the resolve encodes "
                   + "unconditionally, which is what this client measures anyway (#102)");
        log.Info(_on ? $"PostChain: armed -- {Describe()}; /post retunes every dial live"
                     : "PostChain: alloy.hdr=0 -- the Alloy frame stands down; the world renders vanilla");
    }

    /// <summary>The <c>/post</c> status line.</summary>
    internal static string Describe() =>
        $"hdr {(_on ? "on" : "off")}  bloom {Post.Bloom.V:F3}{(StockConfig.HdrBloom ? "" : " (OFF: stock HDR/Bloom option)")}  threshold {Post.Threshold.V:F2}  knee {Post.Knee.V:F2}  " +
        $"exposure {Post.Exposure.V:F2}  tonemap {Post.Tonemap.Format()}  acesmix {Post.AcesMix.V:F2}  tmknee {Post.TmKnee.V:F2}  " +
        $"dither {Post.Dither.V:F2}  scale {_scale:F2} (lod bias {LodBias:F2})  aa {Post.Aa.V}{(Post.Aa.V == Post.AaFsr && !Fsr.On ? " (FSR off: " + (Fsr.PanelLine().Length > 0 ? "refused" : "scale above 1") + ")" : "")}  taa {(TaaOn ? "on" : "off")} (taablend {Post.TaaBlend.V:F2}, taasharp {Post.TaaSharp.V:F2}, taau {(Post.Taau.V ? 1 : 0)})  halfres {(Post.HalfRes.V ? "on" : "off")}"
        + (Post.Viz.V > 0 ? $"  VIZ {Post.Viz.V}" : "")
        + (Post.ClearViz.V ? "  CLEARVIZ (target cleared magenta)" : "")
        + " | " + PostStack.Describe();

    /// <summary>The resolve's dither in the unit the shader takes: one LSB of the 8-bit target, or 0.
    /// Whichever stage WRITES that target applies it -- the resolve when the stack is empty, the stack's
    /// last stage otherwise -- so the frame is quantised exactly once.</summary>
    internal static float DitherLsb => Post.Dither.V / 255f;

    /// <summary>A display extent at the render scale, never below one pixel.</summary>
    internal static int RenderSize(int display) => Math.Max((int)MathF.Round(display * _scale), 1);

    /// <summary>The texture LOD bias every owned material sample takes: <c>log2(scale)</c>, so a frame
    /// rendered at fewer pixels picks the mips the DISPLAY footprint would have, clamped at 0 so supersampling
    /// keeps its detail. FSR takes the same: AMD's further -1 makes distant textures shimmer in motion.</summary>
    internal static float LodBias => MathF.Min(MathF.Log2(_scale), 0f);

    /// <summary>TAA draws and its stage can build: <c>post.aa</c> picks FSR while FSR cannot draw (a render scale
    /// above 1, or a refusal) -- the gate the jitter and the accumulator share.</summary>
    /// <summary>A program's grade terms: the tone curve, its knee, the exposure before it and the ACES mix.</summary>
    internal readonly record struct GradeLocs(int Mode, int Knee, int Exposure, int AcesMix)
    {
        internal static readonly GradeLocs None = new(-1, -1, -1, -1);
    }

    /// <summary>...resolved through <paramref name="loc"/> inside the program's open resolve.</summary>
    internal static GradeLocs LocateGrade(Func<string, int> loc)
        => new(loc("uMode"), loc("uKnee"), loc("uExposure"), loc("uAcesMix"));

    /// <summary>A program's grade values, in the order the stages declare them: the tone curve, its knee, the
    /// exposure before it and the ACES mix.</summary>
    internal struct GradeTerms
    {
        public int Mode;
        public float Knee, Exposure, AcesMix;

        /// <summary>The grade the knobs stand at, for the three stages that take it whole: the resolve, the
        /// reactive mask and the taa copy-out.</summary>
        internal static GradeTerms Now
            => new() { Mode = Post.Tonemap.V, Knee = Post.TmKnee.V, Exposure = Post.Exposure.V, AcesMix = Post.AcesMix.V };
    }

    /// <summary>The frame's grade into the open capture: the reactive mask and the taa copy-out take it here, the
    /// resolve pushes <see cref="GradeTerms"/> instead.</summary>
    internal static void WriteGrade(GradeLocs l)
    {
        GradeTerms g = GradeTerms.Now;
        LooseBlock.Set(l.Mode, g.Mode);
        LooseBlock.Set(l.Knee, g.Knee);
        LooseBlock.Set(l.Exposure, g.Exposure);
        LooseBlock.Set(l.AcesMix, g.AcesMix);
    }

    internal static bool TaaOn => PostStack.StagesDraw && !PostStack.TaaVkFailed && Post.Aa.V == Post.AaFsr && !Fsr.On;
    /// <summary>The projection jitters this frame: TAA or FSR reconstructs from it.</summary>
    internal static bool Jittered => TaaOn || Fsr.On;
    internal static float TaaBlend => Post.TaaBlend.V;
    /// <summary>Temporal upsampling: under a render scale below 1 with TAA on, the accumulator keeps its
    /// history at DISPLAY size and reconstructs from the jittered render-size frames, instead of the resolve
    /// upscaling bilinearly and TAA smoothing the result. <c>/post taau 0</c> is the A/B.</summary>
    internal static bool TaaUpsample => Post.Taau.V;
    /// <summary>This pass's projection jitter in NDC, as <see cref="Jitter"/> handed it out (0 with TAA off);
    /// the accumulator reads it to place the current frame's samples on the display grid.</summary>
    internal static float JitterX, JitterY;
    /// <summary>The jitter as a uv offset: a target drawn under it holds the clean image at uv plus this.</summary>
    internal static Vector2 JitterUv => new(JitterX * 0.5f, JitterY * 0.5f);
    /// <summary>TAA's jitter sequence length -- Halton(2,3), eight points, then it repeats.</summary>
    internal const int JitterCount = 8;
    /// <summary>The jitter sequence length this frame takes at a <paramref name="displayW"/>-wide display.</summary>
    internal static int JitterPhases(int displayW)
    {
        return Fsr.On ? Fsr.PhaseCount(RenderSize(displayW), displayW) : JitterCount;
    }
    /// <summary>This frame's sub-pixel jitter in NDC for a render target of <paramref name="w"/> x
    /// <paramref name="h"/>: Halton(2,3) over <paramref name="phases"/> frames, centred on zero, one render
    /// pixel of spread. Pure, so the self-check can walk the sequence.</summary>
    internal static void Jitter(int frameSeq, int w, int h, int phases, out float jx, out float jy)
    {
        int i = (frameSeq & 0x7fffffff) % Math.Max(phases, 1) + 1;
        jx = (Halton(i, 2) - 0.5f) * 2f / Math.Max(w, 1);
        jy = (Halton(i, 3) - 0.5f) * 2f / Math.Max(h, 1);
    }
    private static float Halton(int i, int b)
    {
        float f = 1f, r = 0f;
        while (i > 0) { f /= b; r += f * (i % b); i /= b; }
        return r;
    }
    /// <summary><c>/post viz 4</c>: the velocity target, painted by the resolve in place of the frame.</summary>
    internal const int VizMotion = 4;

    /// <summary>Context loss / disarm: the frame is no longer armed and the stand-down record starts over.</summary>
    internal static void Forget()
    {
        Armed = false; _down.Forget();
    }

    /// <summary>The refusals decidable ahead of the colour bracket, from the engine's own state, before the
    /// Alloy pass pays for its preamble; false stands the whole pass down to vanilla.</summary>
    internal static bool Precheck(int* viewport)
    {
        // config hdr=0 is a deliberate setting and Attach already said so; it is not a refusal to report.
        if (!_on || _down.Failed) return false;
        // #215/#467: the default framebuffer IS the target, every frame and on purpose. Keyed on the shim
        // WINDOW rather than on its setting: with the key on but the shim branch not taken, the engine is
        // still drawing this pass and the refusal is still the right answer.
        if (viewport[0] != 0 || viewport[1] != 0) return Refuse("the engine's viewport is offset");
        return true;
    }

    /// <summary>The engine's gamma pipeline is off (stock Enhanced Lighting off). Only the GUI follows it: the
    /// Alloy world stages compile with <c>GAMMA_CORRECTION 1</c> whatever the engine's is. Unresolved reads as "on".</summary>
    internal static bool GammaOff() => _gammaParam != null && _gammaParam(GammaParam) == 0;

    /// <summary>Point the Alloy colour passes at the HDR target for this pass (on Vulkan, only note the clear); a false
    /// answer stands the whole Alloy frame down to vanilla, so this is asked BEFORE anything is staged. The target
    /// starts as the engine's clear COLOUR rather than a blit of its buffer: a blit would copy a display-space value
    /// into a linear target, wrong by a gamma wherever an area clears to non-black.</summary>
    internal static bool Begin(int* viewport, float* clearRgba)
    {
        Armed = false;
        if (!_on || _down.Failed) return false;
        // the Vulkan frame clears its own HDR target to this colour (VkPasses)
        _lastClear = new Vector3(clearRgba[0], clearRgba[1], clearRgba[2]);
        Armed = true;
        return true;
    }

    /// <summary>Say why the HDR target is not arming, once per distinct reason, and go on checking. A refusal
    /// taken inside the shim window ALSO latches the frame verdict -- the engine's frame is already gone by
    /// then, so the next frame goes vanilla with this reason rather than the world staying empty. NOT latched
    /// otherwise: the engine's target is a per-pass fact, so a session that refused once must still arm.</summary>
    private static bool Refuse(string why)
    {
        AlloyGate.Fail(why);   // #263: nothing to hand this pass back to, and no restart-free way to get it
        return _down.Refuse(_log, why, "the HDR target is not armed; #132: the Alloy frame stands down for those "
                                     + "passes and the engine renders them vanilla");
    }

    /// <summary>The one term the [alloy] period line carries: did the resolve run, and how often. Resets the
    /// counter, like every other period statistic.</summary>
    internal static string Stats(int frames)
    {
        int n = Resolves;
        Resolves = 0;
        if (!_on) return "off (config hdr=0)";
        // The clear colour rides along because it IS the void: every pixel the world does not cover comes out
        // of this buffer's clear, in both modes, and no other period line reports it.
        string clear = $", clear=({_lastClear.X:F3},{_lastClear.Y:F3},{_lastClear.Z:F3})";
        return n == 0 ? $"NOT RESOLVING ({(_down.Reason.Length == 0 ? "never reached the pass" : _down.Reason)}){clear}"
                      : $"{(float)n / MathF.Max(frames, 1):F2} resolves/frame (scale {_scale:F2}){clear}";
    }

    /// <summary>Resrefs a content author overrides the post stages at, same rules as every other owned
    /// program. All three share <see cref="FullscreenVs"/>, so overriding <c>cx_post_vs</c> replaces the
    /// vertex stage of all three at once.</summary>
    internal const string ShdPostVs = "cx_post_vs", ShdBloomDownFs = "cx_bloomdn_fs";
    internal const string ShdBloomUpFs = "cx_bloomup_fs", ShdResolveFs = "cx_resolve_fs";

    /// <summary>The resref of the chain's compute stage, which folds the two fragment ones into one dispatch per
    /// level on Vulkan. Overriding either fragment stage stands it down, so the three agree on what the chain is.</summary>
    internal const string ShdBloomCs = "cx_bloom_cs";

    /// <summary>The full-screen triangle every post stage draws: three vertices, no buffers, no attributes.
    /// A triangle rather than a quad because the diagonal seam of a two-triangle quad costs a second
    /// rasterisation of every pixel along it and buys nothing.</summary>
    internal static string FullscreenVs => ShaderSource.Get("cx_fullscreen_v.glsl");

    /// <summary>The frame's one encode, and the only colour-space conversion left anywhere in the Alloy
    /// pipeline. Its own text rather than a share of <see cref="AlloyLights.FragmentLib"/>, which declares
    /// the light SSBOs and the cluster grid a full-screen pass has no use for. Unconditional: the engine's
    /// gamma parameter is asked in <see cref="Precheck"/>, which stands the whole pass down when it is off.</summary>
    private static string PostColorLib => ShaderSource.Get("cx_postcolor.glsl");

    /// <summary>The frame's one dither, shared by the resolve and every <see cref="PostStack"/> stage: the
    /// whole frame is computed in RGBA16F and written ONCE into an 8-bit target, so a smooth shallow gradient
    /// -- a bloom halo -- lands its steps as contour bands. TRIANGULAR PDF, two independent samples summed:
    /// a uniform dither leaves bands faintly standing, the triangular sum decorrelates the error outright.</summary>
    internal static string PostDitherLib => ShaderSource.Get("cx_postdither.glsl");

    /// <summary>Progressive downsample, the 13-tap filter with the four-group Karis average (Jimenez'
    /// "Next Generation Post Processing"). The Karis weighting is not decoration: a plain box filter over a
    /// single very bright texel makes the bloom flicker as that texel crosses a pixel boundary, which on a
    /// carried torch is every frame. Level 0 is also the only pass that applies the threshold.</summary>
    internal static string BloomDownFs => ShaderSource.Get("cx_bloomdown_f.glsl");

    /// <summary>The 3x3 tent back up the chain, added into the level below with ONE/ONE. Tent rather than
    /// bilinear: the upsample is what turns nine discrete mips into one continuous falloff, and a plain
    /// bilinear read leaves each level's own resolution visible as a ring.</summary>
    internal static string BloomUpFs => ShaderSource.Get("cx_bloomup_f.glsl");

    /// <summary>The resolve: add the bloom, tonemap, and do the frame's ONE encode. <c>uMode</c> 1 is a
    /// shoulder (identity below the knee, asymptotic to 1 above it), 2 is ACES (Narkowicz' fit) mixed against
    /// that shoulder, and 3 is Khronos PBR Neutral -- a 0.04 offset up to 0.76, then a hue-preserving
    /// roll-off, reading neither <c>uKnee</c> nor <c>uAcesMix</c>.</summary>
    internal static string ResolveFs => ShaderSource.Get("cx_resolve_f.glsl");

    /// <summary>The resolve's one call into <c>cx_tonemap</c>: the frame's tone curve lives there and nowhere else,
    /// so the reactive mask measures the change through the very same call.</summary>
    private const string ToneCall = "c = CxTonemap(c, uMode, uKnee, uAcesMix);";

    /// <summary>Off-device (run-demo.sh): the knob table has the shape the frame relies on and the shoulder
    /// really is the identity below its knee -- which is the whole parity argument, and the one property no
    /// compile check covers. Writes <c>V</c> directly (a Set would run Changed and arm the cfg writer) and
    /// restores whatever it touched.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        ExtenderLog? quiet = _log; _log = null;
        var check = new Checker(log);

        float sc = _scale, tb = Post.TaaBlend.V;
        string aa = Post.Aa.V;
        bool on = _on, armed = Armed;
        int vz = Post.Viz.V, sm = Post.Smaa.V;
        Post.Aa.V = Post.AaFsr; Post.Scale.V = 1.5f;
        try
        {
            check.Expect(Post.G.Get("hdr") == null && Renderer.G.Get("scale") == null && Post.G.Get("scale") == Post.Scale,
              "hdr is the Renderer's boot setting, and the render scale is post.scale, beside the anti-aliasing");
            check.Expect(Post.Tonemap.Default == TonemapAces && Post.Tonemap.FormatDefault() == "aces" && Post.Tonemap.RangeText() == "shoulder, aces, neutral",
              "the tonemap knob stores the operator index and formats its name");
            check.Expect(Post.Tonemap.TryParse("shoulder", out int tm) && tm == TonemapShoulder && Post.Tonemap.TryParse("0", out tm) && tm == TonemapShoulder
              && Post.Tonemap.TryParse("neutral", out tm) && tm == TonemapNeutral,
              "...and parses a name or an index");
            check.Expect(!Post.Tonemap.TryParse("off", out _), "there is no off: the shoulder is the minimal curve");
            // post.aa picks one anti-aliaser. The jitter sequence is centred, one render pixel wide, and
            // repeats -- and is exactly zero-width at no size.
            Post.Viz.V = 0;
            PostStack.StockGettersFixture(true);
            check.Expect(TaaOn && Jittered && !Fsr.On && !SmaaStage.Active, "post.aa fsr above render scale 1: TAA draws in FSR's place, jittered, and SMAA does not");
            PostStack.StockGettersFixture(false);
            Post.Aa.V = Post.AaSmaa; check.Expect(!TaaOn && !Jittered, "post.aa smaa: no TAA and no jitter");
            Post.Aa.V = Post.AaOff; check.Expect(!TaaOn && !Jittered && !SmaaStage.Active, "post.aa off: no anti-aliaser draws");
            check.Expect(!Post.Aa.TryParse("taa", out _), "TAA is no choice of post.aa: it draws only where FSR cannot");
            check.Expect(Post.Scale.ShowIf != null && !Post.Scale.ShowIf() && Post.Smaa.ShowIf != null && !Post.Smaa.ShowIf(),
              "post.aa off: the panel shows neither the render scale nor the SMAA quality");
            Post.Aa.V = Post.AaSmaa;
            check.Expect(!Post.Scale.ShowIf() && Post.Smaa.ShowIf(), "post.aa smaa: the panel shows the SMAA quality and not the render scale");
            Post.Aa.V = Post.AaFsr;
            check.Expect(Post.Scale.ShowIf() && !Post.Smaa.ShowIf(), "post.aa fsr: the panel shows the render scale and not the SMAA quality");
            Post.Aa.V = Post.AaSmaa; Post.Scale.V = sc;
            float sx = 0f, sy = 0f, mx = 0f;
            for (int f = 0; f < JitterCount; f++)
            {
                Jitter(f, 1000, 500, JitterCount, out float jx, out float jy);
                sx += jx; sy += jy; mx = MathF.Max(mx, MathF.Max(MathF.Abs(jx) * 500f, MathF.Abs(jy) * 250f));
            }
            Jitter(0, 1000, 500, JitterCount, out float j0x, out float j0y); Jitter(JitterCount, 1000, 500, JitterCount, out float j8x, out float j8y);
            // Halton's first eight points are not exactly balanced (base 2 sums to 3.5625, a mean of -0.055
            // px): a mean under a tenth of a pixel is what this asserts, not zero.
            check.Expect(MathF.Abs(sx) * 500f / JitterCount < 0.1f && MathF.Abs(sy) * 250f / JitterCount < 0.1f, "the jitter sequence is centred within 0.1 px");
            check.Expect(mx <= 0.5f + 1e-4f, "...and stays within half a render pixel");
            check.Expect(j0x == j8x && j0y == j8y, "...and repeats every JitterCount frames");
            check.Expect(Post.TaaBlend.TryParse("0", out float blend) && blend == 0.02f, "taablend never reaches 0: a frozen history would never converge");
            check.Expect(Post.TaaBlend.TryParse("1", out blend) && blend == 0.5f, "...nor 1: that is the raw jitter with nothing averaging it");
            // #391: the render size and lod bias the scale produces never hit 0; the clamp itself is
            // post.scale's range, MinScale..MaxScale. Plain field writes on the knob: nothing runs or is written.
            check.Expect(Post.Scale.Min == MinScale && Post.Scale.Max == MaxScale, "post.scale spans exactly the resolve's range");
            Post.Aa.V = Post.AaFsr; Post.Scale.V = 0.67f;
            check.Expect(RenderSize(2560) == 1715 && RenderSize(1) == 1, "render size rounds, never below one pixel");
            check.Expect(MathF.Abs(LodBias + 0.578f) < 0.001f, $"the lod bias under FSR is log2(scale) below 1 (got {LodBias:F3})");
            Post.Scale.V = 1.5f; check.Expect(LodBias == 0f, "...and 0 above it: supersampling keeps its detail");
            Post.Scale.V = 1f; check.Expect(RenderSize(2560) == 2560, "1.0 is pixel-identical");
            // The panel hides the slider unless FSR is picked, so a scale stored under FSR must not reach any other choice.
            // 0.25 x 1920 = 480 and 0.25 x 1013 = 253.25, worked by hand.
            Post.Aa.V = Post.AaFsr; Post.Scale.V = 0.25f;
            check.Expect(RenderSize(1920) == 480 && RenderSize(1013) == 253, $"post.aa fsr at 0.25: the world draws at 480x253 (got {RenderSize(1920)}x{RenderSize(1013)})");
            Post.Aa.V = Post.AaOff;
            check.Expect(RenderSize(1920) == 1920 && RenderSize(1013) == 1013, $"post.aa off with 0.25 stored: the world draws at 1920x1013 (got {RenderSize(1920)}x{RenderSize(1013)})");
            check.Expect(LodBias == 0f, $"post.aa off with 0.25 stored: textures take no mip bias (got {LodBias:F2})");
            Post.Aa.V = Post.AaSmaa;
            check.Expect(RenderSize(1920) == 1920 && LodBias == 0f, $"post.aa smaa with 0.25 stored: full size, no mip bias (got {RenderSize(1920)}, {LodBias:F2})");
            Post.Aa.V = Post.AaFsr;
            check.Expect(RenderSize(1920) == 480, $"post.aa back to fsr: the stored 0.25 still answers (got {RenderSize(1920)})");
            Post.Aa.V = Post.AaSmaa; Post.Scale.V = 1f;
            check.Expect(Describe().Contains("bloom") && Describe().Contains("tonemap") && Describe().Contains("dither")
              && Describe().Contains("exposure") && Describe().Contains("scale") && Describe().Contains("aa "),
              "Describe names every knob group");
            check.Expect(ResolveFs.Contains("if (uViz == 4)") && ResolveFs.Contains("textureLod(uBloom, vUV, 0.0).rg"),
              "viz 4 paints the velocity target off the bloom unit");
            check.Expect(ResolveFs.Contains(ToneCall) && !ResolveFs.Contains("uMode == 1"),
              "the resolve grades through CxTonemap and keeps no mode chain of its own");
            // Exposure is scene-referred: it multiplies the linear frame BEFORE the tonemap and the encode,
            // never the display value -- a gain after the encode is a gamma-wrong brightness slider.
            check.Expect(ResolveFs.IndexOf("c *= uExposure;", StringComparison.Ordinal)
              < ResolveFs.IndexOf(ToneCall, StringComparison.Ordinal)
              && ResolveFs.IndexOf("c *= uExposure;", StringComparison.Ordinal)
              < ResolveFs.IndexOf("vec3 outc = CxEncode(c);", StringComparison.Ordinal),
              "exposure is applied in linear, before the tonemap and the encode");
            check.Expect(ResolveFs.Contains("if (mode == 2) return mix(CxShoulder(c, knee), CxAces(c), acesMix);"),
              "ACES is mixed against the shoulder, so the darks below the knee are never crushed past the mix");
            check.Expect(ResolveFs.Contains("if (mode == 3) return CxNeutral(c);")
              && ResolveFs.IndexOf(ToneCall, StringComparison.Ordinal)
              < ResolveFs.IndexOf("vec3 outc = CxEncode(c);", StringComparison.Ordinal),
              "mode 3 is PBR Neutral, in the one tone curve the resolve calls before the encode");
            check.Expect(ResolveFs.IndexOf("c += overlay;", StringComparison.Ordinal)
                         > ResolveFs.IndexOf(ToneCall, StringComparison.Ordinal)
              && ResolveFs.IndexOf("c += overlay;", StringComparison.Ordinal)
                 < ResolveFs.IndexOf("vec3 outc = CxEncode(c);", StringComparison.Ordinal)
              && ResolveFs.Contains("raw = CxGlowOver(CxEncode(c + g + overlay), glow);"),
              "a native stage's overlay is added after the tone curve on both arms, so a lens ghost over a ridgeline is one ghost");
            check.Expect(ResolveFs.IndexOf("outc = CxGlowOver(outc, glow);", StringComparison.Ordinal)
                         > ResolveFs.IndexOf("vec3 outc = CxEncode(c);", StringComparison.Ordinal)
              && ResolveFs.IndexOf("vec3 outc = CxEncode(c);", StringComparison.Ordinal) >= 0,
              "the glow layer goes on after the encode on both arms, as the stock client's 8-bit target takes it");
            // The resolve is the ONLY place the Alloy frame meets 8-bit, so it is the only place a dither
            // can go. A resolve that lost it would band again, and the symptom (faint contour stripes over
            // smooth gradients) reads as a lighting bug rather than as a missing line here.
            check.Expect(PostDitherLib.Contains("(r1 + r2 - 1.0) * lsb") && ResolveFs.Contains("CxDither(outc, gl_FragCoord.xy, uDither)"),
              "the resolve dithers with a TRIANGULAR pdf -- two samples summed, not one");
            check.Expect(ResolveFs.IndexOf("vec3 outc = CxEncode(c);", StringComparison.Ordinal)
              < ResolveFs.IndexOf("CxDither(outc, gl_FragCoord.xy, uDither)", StringComparison.Ordinal),
              "...and it dithers in DISPLAY space, after the encode -- dithering before it is shaped by the "
              + "curve and stops matching the quantisation step it exists to break up");
            // #132: this resolve is the frame's ONLY encode, and it is gated on the engine's own
            // GAMMA_CORRECTION. A resolve that read the HDR colour through a decode would be undoing an
            // encode nobody applies any more -- the #102 failure, whole-frame and in the other direction.
            check.Expect(!ResolveFs.Contains("CxLinear") && !BloomDownFs.Contains("CxLinear"),
              "nothing in the chain decodes: the target is linear");
            // ...and it is UNCONDITIONAL: the Alloy decodes are compiled at GAMMA_CORRECTION 1 whatever the
            // engine's is, so an encode that followed the engine would leave every surface a gamma dark.
            check.Expect(ResolveFs.Contains("vec3 outc = CxEncode(c);") && !PostColorLib.Contains("uniform"),
              "the resolve's encode is unconditional -- it pairs with the stages' fixed decode, not the engine's gamma");

            // The debug VIEWS default off, so /post reset (every Default) clears a stray /post viz with the rest.
            // post.aa is FSR 3.1 at render scale 0.9 -- the shipped look, and reset must put both back.
            check.Expect(Post.Aa.Default == "fsr" && Post.Scale.Default == 0.9f && Post.Viz.Default == 0 && !Post.ClearViz.Default,
              "the debug views default OFF, and post.aa defaults to FSR 3.1 at post.scale 0.9: reset restores the shipped look");

            // The shoulder, in C#, mirroring the GLSL: identity below the knee, and never past 1.
            static float Shoulder(float c, float k)
            {
                if (k <= 0f || k >= 1f) return c;
                float m = 1f - k, t = MathF.Max(c - k, 0f);
                return MathF.Min(c, k) + m * t / (m + t);
            }
            for (float x = 0f; x <= 0.8f; x += 0.1f)
                check.Expect(MathF.Abs(Shoulder(x, 0.8f) - x) < 1e-5f, $"shoulder is the identity at {x:F1}");
            check.Expect(Shoulder(4f, 0.8f) < 1f && Shoulder(4f, 0.8f) > 0.9f, "shoulder compresses 4.0 into (0.9, 1)");
            check.Expect(Shoulder(100f, 0.8f) < 1f, "shoulder never reaches 1 however bright the input");
            check.Expect(Shoulder(1.5f, 0.8f) < Shoulder(3f, 0.8f), "shoulder stays monotonic, so detail survives it");

            // CX-47: PBR Neutral on a grey, mirroring CxNeutral: the 0.04 offset below 0.76, 1 never reached.
            static float Neutral(float c)
            {
                c -= c < 0.08f ? c - 6.25f * c * c : 0.04f;
                if (c < 0.76f) return c;
                const float d = 0.24f;
                return 1f - d * d / (c + d - 0.76f);
            }
            check.Expect(Neutral(0f) == 0f && MathF.Abs(Neutral(0.5f) - 0.46f) < 1e-5f, "neutral keeps black and only offsets the mids");
            check.Expect(MathF.Abs(Neutral(0.08f) - 0.04f) < 1e-5f, "...with a toe that meets the offset at 0.08");
            check.Expect(Neutral(100f) < 1f && Neutral(1.5f) < Neutral(3f), "neutral is monotonic and never reaches 1");
        }
        finally
        {
            // Every knob the check drove goes back: a missed one would ship its test value as the live value,
            // which is how /post viz once booted every session into the bloom-debug view.
            Post.Scale.V = sc; Post.TaaBlend.V = tb;
            Post.Aa.V = aa; Post.Smaa.V = sm; _on = on; Armed = armed; Post.Viz.V = vz;
            _log = quiet;
        }
        log.Info(check.Ok ? "PostChain.SelfCheck: passed" : "PostChain.SelfCheck: FAILED");
        return check.Ok;
    }
}
