using System;
using CX.Engine;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// The display-space post stack (ADR 0020) -- the full-screen stages that run AFTER the resolve has turned
/// the linear frame into the 8-bit-referred image the engine's own <c>fsfbpostpr</c> chain ran on. Each stage
/// reads the previous output and the LAST draws into the frame's target; a stage that does not build is
/// dropped with a log line, the frame resolving without it.
/// </summary>
internal static unsafe partial class PostStack
{
    /// <summary><c>GetGlobalShaderParami(2)</c>: the client's post-effect option mask, <c>#define
    /// POSTPROCESSING_TYPES_ENABLED</c> in every stock shader preamble (LoadAndCompileSingleShader).</summary>
    private const uint PostMaskParam = 2;
    /// <summary><c>GetGlobalShaderParamf(0x0b)</c>: the gamma option, uploaded to stock programs as the
    /// <c>Gamma</c> uniform. Clamped to [0, 1000] by the setter.</summary>
    private const uint GammaParam = 0x0b;   // not-an-offset: engine shader-param index
    /// <summary><c>POSTPROCESSING_GAMMA 0x0010</c> in <c>inc_postpr.shd</c> -- the same value in both stock
    /// shader generations (base_shaders.bif and ovr.bif) and in the split-include forks; SetGamma sets it iff
    /// |g - 2.2| &gt;= 9e-5.</summary>
    internal const int MaskGamma = 0x10;   // not-an-offset: engine FB-effect mask bit
    /// <summary><c>POSTPROCESSING_TOON 0x0020</c> -- the client's Toon video option; see
    /// <see cref="ToonStage"/> for the engine setter this was read off.</summary>
    internal const int MaskToon = ToonStage.MaskToon;
    /// <summary><c>POSTPROCESSING_SHARPEN 0x0001</c> and <c>POSTPROCESSING_VIBRANCE 0x0008</c> in
    /// <c>inc_postpr.shd</c> -- the client's Sharpen and Vibrance video options, each a stage of this
    /// stack rather than a stock include compiled inside the hosted chain.</summary>
    internal const int MaskSharpen = 0x01, MaskVibrance = 0x08;   // not-an-offset: engine FB-effect mask bits
    /// <summary><c>GetGlobalShaderParamf(7)</c>: the Vibrance amount, uploaded to stock programs as the
    /// <c>Vibrance</c> uniform (<c>GLRender::SetUniforms</c> @0x4ccbf0 writes
    /// <c>m_globalShaderConstantsf[7]</c> into it). The base is the one <see cref="GammaParam"/> indexes, so
    /// the two cross-check each other.</summary>
    private const uint VibranceParam = 7;   // not-an-offset: engine shader-param index
    /// <summary>The engine's own reference gamma: the stage is the identity at exactly this value.</summary>
    internal const float EngineGamma = 2.2f;

    private static ExtenderLog? _log;
    private static RiGetGlobalShaderParamiFn _gspI;
    private static RiGetGlobalShaderParamfFn _gspF;
    /// <summary><c>enableFBeffects</c>, the engine's console gate on the whole framebuffer-effect walk
    /// (<c>DoFrameBufferEffects</c> returns at once when it is 0). Null reads as on.</summary>
    private static int* _fbEffects;
    /// <summary><c>Camera::m_nFramebufferEffectsEnabled</c>, whose bit 2 is the engine's own "the post
    /// program runs" answer. Null (unresolved) reads as off.</summary>
    private static uint* _fbMask;
    /// <summary>Latched: the display-space target could not be completed on this context. Distinct from the
    /// <c>/post stack</c> bypass, which is a live choice; this clears only with the context.</summary>
    private static bool _targetBad;
    private static int _runs;

    /// <summary>One display-space stage. <see cref="Active"/> is asked once per frame from the engine's
    /// own globals; <see cref="Value"/> is the stage's single float uniform, <see cref="Param"/>.
    /// ponytail: one float per stage. A stage that needs more uploads its own in a switch on its name.</summary>
    private sealed class Stage
    {
        public required string Name, Resref, Fs;
        public string? Param;
        public required Func<bool> Active;
        public Func<float>? Value;
        /// <summary>Latched: the stage was refused on this device and sits the session out.</summary>
        public bool Failed;
        /// <summary>The stage's debug label, made at its first draw.</summary>
        public byte[]? Label;
    }

    /// <summary>The stack, in order. Adding a stage is one entry here, one resref in <see cref="ShaderStages"/>,
    /// one program in <c>check-shaders.py</c>.</summary>
    private static readonly Stage[] _stages =
    {
        new()
        {
            Name = "gamma", Resref = ShdGammaFs, Fs = GammaStageFs, Param = "uGamma",
            Active = static () => GammaActive(Mask()),
            Value = static () => Gamma(),
        },
        // The cel stage ahead of taa/aa: the ink and the band boundaries are what the anti-aliaser is
        // there to smooth, and the option's own users reach for it partly for the edges.
        new()
        {
            Name = "toon", Resref = ShdToonFs, Fs = ToonStage.StageFs,
            Active = static () => ToonActive(Mask()),
        },
        // CX-93: the two post effects the hosted chain used to bring in as STOCK engine GLSL (the option
        // bits are stripped from what the chain compiles, see FbPostStage.MaskStripped), as Alloy's own
        // stages. Ahead of the chain because that is where inc_postpr ran them -- before its tonemap and
        // before anything a content fork appends.
        new()
        {
            Name = "sharpen", Resref = ShdSharpenFs, Fs = SharpenStageFs,
            Active = static () => SharpenActive(Mask()),
        },
        new()
        {
            Name = "vibrance", Resref = ShdVibranceFs, Fs = VibranceStageFs, Param = "uVibrance",
            Active = static () => VibranceActive(Mask()),
            Value = static () => Vibrance(),
        },
        // #352: the content's post chain where vanilla ran it -- after gamma and toon (inc_postpr's own order
        // with those bits stripped) and before the anti-aliaser, which wants the ink and CA in front of it.
        new()
        {
            Name = "fbpost", Resref = FbPostStage.ShdFs, Fs = FbPostStage.FbPostFs,
            Active = static () => FbPostActive(),
        },
        // #389: TAA ahead of SMAA in the table; post.aa picks at most one of them, so whichever runs is the
        // last stage and writes the engine's target.
        new()
        {
            Name = "taa", Resref = ShdTaaFs, Fs = TaaStage.StageFs, Param = "uSharp",
            Active = static () => PostChain.TaaOn,
            Value = static () => Post.TaaSharp.V,
        },
        new()
        {
            Name = "aa", Resref = SmaaStage.ShdBlendFs, Fs = SmaaStage.BlendStageFs,
            Active = static () => SmaaStage.Active,
        },
    };

    /// <summary>The hosted-chain stage, the one the stack drops and rebuilds on its own.</summary>
    private static readonly Stage _fbpost = Array.Find(_stages, static s => s.Name == "fbpost")!;
    /// <summary>The taa, sharpen, vibrance and aa stages' places in <see cref="_stages"/>.</summary>
    private static readonly int TaaAt = Array.FindIndex(_stages, static s => s.Name == "taa"),
                                SharpenAt = Array.FindIndex(_stages, static s => s.Name == "sharpen"),
                                VibranceAt = Array.FindIndex(_stages, static s => s.Name == "vibrance"),
                                AaAt = Array.FindIndex(_stages, static s => s.Name == "aa");

    /// <summary>True when no Alloy anti-aliaser ran or is queued this frame, so Sharpen keeps stock's built-in edge AA.</summary>
    internal static bool SharpAaOn(bool fsr, bool taa, bool smaa) => !fsr && !taa && !smaa;

    internal static void Attach(ExtenderLog log)
    {
        _log = log;
        _gspI = EngineFn.RiGetGlobalShaderParami;
        _gspF = EngineFn.RiGetGlobalShaderParamf;
        _fbEffects = (int*)Native.Sym(SymbolMap.EnableFBEffects);
        _fbMask = (uint*)Native.Sym(SymbolMap.FbEffectsMask);
        FbPostStage.Attach(log);
        ToonStage.Attach(log);
        if (_gspI == null || _gspF == null)
            log.Info("PostStack: the global shader param getters are unresolved -- every stage stays off");
        // ADR 0013: /knobs is where a client option this build serves or takes away has to be visible.
        KnobSurface.Note(static () => _gspI == null ? null
            : $"the client's Gamma video option (settings.tml graphics.gamma = {Gamma():F2}) is the Alloy post "
            + $"stack's (#375): {(_stages[0].Failed ? "the gamma stage did NOT build and is dropped -- the option is inert"
                                : _targetBad ? "the stack's target is incomplete on this device -- the option is inert"
                                : !Post.Stack.V ? "BYPASSED by /post stack 0"
                                : GammaActive(Mask()) ? "pow(c, g/2.2) runs after the resolve"
                                : "at 2.2 the engine skips the stage and so does Alloy")}");
        KnobSurface.Note(static () =>
            "the client's Anti-Aliasing video option (settings.tml graphics.video.anti-aliasing.mode) is inert under Alloy: "
            + $"post.aa picks the anti-aliaser, and the aa stage is {(_stages[^1].Failed ? "dropped, it did NOT build"
                                                                      : !Post.Stack.V ? "BYPASSED by /post stack 0"
                                                                      : SmaaStage.Active ? "live " : "idle ")}{SmaaStage.Describe()}");
        KnobSurface.Note(static () => _gspI == null ? null
            : "the client's Toon video option and its three sliders (settings.tml graphics.fbo.toon.enabled, "
            + ".depth-edge-threshold, .color-edge-threshold, .edge-hardness) are the Alloy post stack's cel "
            + $"stage: {(_stages[1].Failed ? "the toon stage did NOT build and is dropped -- the option is inert"
                         : _targetBad ? "the stack's target is incomplete on this device -- the option is inert"
                         : !Post.Stack.V ? "BYPASSED by /post stack 0"
                         : ToonActive(Mask()) ? "on -- " + ToonStage.Describe()
                         : "off -- " + ToonStage.Describe() + " (/post toonbands, toonink, toonedge)")}");
        KnobSurface.Note(static () => _gspI == null ? null
            : "the client's Sharpen and Vibrance video options are Alloy's own post-stack stages (CX-93, no longer "
            + $"stock GLSL inside the hosted chain): sharpen {(_stages[2].Failed ? "did NOT build" : SharpenActive(Mask()) ? "on" : "off")}, "
            + $"vibrance {(_stages[3].Failed ? "did NOT build" : VibranceActive(Mask()) ? $"on at {Vibrance():F2}" : "off")}");
        KnobSurface.Note(static () => _fbMask == null ? "the engine's post program (fsfbpostpr, the content's inc_postpr chain) "
            + "is NOT hosted: Camera::m_nFramebufferEffectsEnabled is unresolved (#352)"
            : "the engine's post program (fsfbpostpr: the content's inc_postpr chain -- status overlay, grade, noir, "
            + "rays, flare) is the Alloy post stack's (#352): "
            + $"{(_fbpost.Failed ? "the fbpost stage is DOWN -- inc_postpr is not in this module's chain, or the spliced text did not build; the chain is off under Alloy"
                : _targetBad ? "the stack's target is incomplete on this device -- the chain is off"
                : !Post.Stack.V ? "BYPASSED by /post stack 0"
                : !Post.FbPost.V ? "BYPASSED by /post fbpost 0"
                : FbPostActive() ? "hosted after the resolve (CX-93: every option bit is stripped, so nothing stock "
                                   + "compiles in it -- only the content's own passes)"
                : "off -- the engine would not run it either (option mask 0 and run-shader-even-with-no-effects off)")}");
        log.Info($"PostStack: attached -- {Describe()}");
    }

    private static int Mask() => _gspI == null ? 0 : _gspI(PostMaskParam);
    private static float Gamma() => _gspF == null ? EngineGamma : _gspF(GammaParam);
    /// <summary>The gamma stage's own bit of the option mask -- pure, so the self-check can assert it.</summary>
    internal static bool GammaBit(int mask) => (mask & MaskGamma) != 0;
    /// <summary>The gamma stage's gate, the engine's: the option-mask bit, under the console gate.</summary>
    private static bool GammaActive(int mask) => GammaBit(mask) && (_fbEffects == null || *_fbEffects != 0);
    /// <summary>The cel stage's gate, the engine's: the Toon option bit, under the same console gate.</summary>
    private static bool ToonActive(int mask) => (mask & MaskToon) != 0 && (_fbEffects == null || *_fbEffects != 0);
    /// <summary>The sharpen stage's gate, the engine's own option bit under the console gate.</summary>
    internal static bool SharpenActive(int mask) => (mask & MaskSharpen) != 0 && (_fbEffects == null || *_fbEffects != 0);
    /// <summary>The vibrance stage's, the same shape. A zero amount still runs the stage, which is the
    /// engine's behaviour too -- and the shader is the identity at zero.</summary>
    internal static bool VibranceActive(int mask) => (mask & MaskVibrance) != 0 && (_fbEffects == null || *_fbEffects != 0);
    /// <summary>The client's Vibrance amount.</summary>
    private static float Vibrance() => _gspF == null ? 0f : _gspF(VibranceParam);
    /// <summary>The hosted chain's gate, the engine's: effect 2's bit, under the console gate.</summary>
    private static bool FbPostActive()
        => Post.FbPost.V && _fbMask != null && (*_fbMask & FbPostStage.EffectPost) != 0 && (_fbEffects == null || *_fbEffects != 0);
    /// <summary>The client's shader quality option (int param 7), the preamble's <c>SHADER_QUALITY_MODE</c>.</summary>
    private static int Quality() => _gspI == null ? 0 : _gspI(FbPostStage.QualityParam);

    internal static string Describe()
    {
        int mask = Mask();
        string s = $"stack {(_targetBad ? "STOOD DOWN (incomplete target)" : Post.Stack.V ? "on" : "BYPASSED")}  mask 0x{mask:x}";
        foreach (Stage st in _stages)
            s += $"  {st.Name} {(st.Failed ? "FAILED" : st.Active() ? "live" : "idle")}"
               + (st.Name == "gamma" ? $" (g {Gamma():F2})" : st.Name == "aa" ? " " + SmaaStage.Describe()
                  : st.Name == "toon" ? " (" + ToonStage.Describe() + ")"
                  : st.Name == "vibrance" ? $" ({Vibrance():F2})"
                  : st.Name == "fbpost" ? $" ({(FbPostStage.BuildMask < 0 ? "unbuilt" : "hosted")}{(Post.FbPost.V ? "" : ", /post fbpost 0")})" : "");
        return s;
    }

    /// <summary>Device loss: forget every stage's verdict, so the next frame builds them again.</summary>
    internal static void Forget()
    {
        _targetBad = false;
        foreach (Stage st in _stages) st.Failed = false;
        FbPostStage.Forget();
        ToonStage.Forget();
    }

    /// <summary>Whether the taa stage ran this frame -- the receiver dithers only when something
    /// integrates it.</summary>
    internal static bool TaaLive;
    /// <summary>The [alloy] period term: how often the stack ran, and which stages actually executed or folded into resolve.</summary>
    internal static string Stats(int frames)
    {
        int n = _runs; _runs = 0;
        if (_targetBad) return "poststack STOOD DOWN (incomplete target)";
        if (!Post.Stack.V) return "poststack BYPASSED (/post stack 1)";
        if (_vk.VkRecorded)
        {
            if (n == 0 && _vk.ExecutedMask == 0 && _vk.FoldedMask == 0) return "poststack idle";
            string vkLive = VkStatsNames(_vk.ExecutedMask, _vk.FoldedMask, _vk.FusedSharpVib, ", ");
            if (vkLive.Length == 0) vkLive = "none";
            return $"poststack {(float)n / MathF.Max(frames, 1):F2} runs/frame ({vkLive})";
        }
        if (n == 0) return "poststack idle";
        string live = "";
        foreach (Stage st in _stages) if (st.Active()) live += (live.Length == 0 ? "" : "+") + st.Name;
        return $"poststack {(float)n / MathF.Max(frames, 1):F2} runs/frame ({live})";
    }

    /// <summary>From <c>Programs.DropSpliced</c> on the module-unload edge: the hosted chain is
    /// spliced from the resource chain, so it has a module lifetime like the lit program's regions.</summary>
    internal static void DropSpliced() => DropSplicedVk();

    /// <summary>Drop all compiled Vulkan stack programs for live shader hot-reload.</summary>
    internal static void DropAllPrograms(VkBackend vk) => DropAllProgramsVk(vk);

    /// <summary>The gamma stage's resref (an override point), same rules as every post-chain stage.</summary>
    internal const string ShdGammaFs = "cx_postgam_fs";
    /// <summary>The cel stage's resref (an override point), same rules as every post-chain stage.</summary>
    internal const string ShdToonFs = "cx_toon_fs";
    /// <summary>The sharpen and vibrance stages' resrefs (override points).</summary>
    internal const string ShdSharpenFs = "cx_sharpen_fs", ShdVibranceFs = "cx_vibrance_fs";

    /// <summary>The client's Sharpen video option as Alloy's own stage -- stock's asymmetric edge darkening,
    /// global lift, desktop depth attenuation, alpha-boundary guard, corner-sharpening suppression, and built-in
    /// edge AA when no Alloy anti-aliaser runs.</summary>
    internal static string SharpenStageFs => ShaderSource.Get("cx_sharpen_f.glsl");
    /// <summary>The client's Vibrance video option as Alloy's own stage -- the stock maths, which is
    /// the definition of the effect, on the engine's own amount.</summary>
    internal static string VibranceStageFs => ShaderSource.Get("cx_vibrance_f.glsl");
    /// <summary>The taa stage's resref (an override point, like every stack stage). Only the copy-out of
    /// the history is overridable here; the accumulator (<see cref="TaaStage.TaaFs"/>) is embedded.</summary>
    internal const string ShdTaaFs = "cx_taa_fs";

    /// <summary>What every stack stage sees: the previous output, the frame's depth, and the dither the
    /// last stage owes the 8-bit target. Display space in, display space out -- no stage converts.</summary>
    internal static string PostStageHead => ShaderSource.Get("cx_poststg_head.glsl");

    /// <summary>The engine's <c>inc_postpr_gam.shd</c>, verbatim in its maths: <c>pow(Color.rgb,
    /// vec3(Gamma/2.2))</c>. Alpha passes through, as the stock stage leaves it.</summary>
    internal static string GammaStageFs => ShaderSource.Get("cx_gamma_f.glsl");

    /// <summary>The shared main: stage, then the dither -- AFTER the stage so the noise lands on the value
    /// that is about to quantise, which is the only place it breaks banding up.</summary>
    internal static string PostStageMain => ShaderSource.Get("cx_poststg_main.glsl");

    /// <summary>Off-device (run-demo.sh): the stage table composes, the gamma stage IS the engine's maths,
    /// its gate is the engine's mask bit, and the stack's tuning route through <c>/post</c> is reachable.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        ExtenderLog? quiet = _log; _log = null;
        var check = new Checker(log);
        string aa = Post.Aa.V;
        float scale = Post.Scale.V;
        Post.Aa.V = Post.AaFsr; Post.Scale.V = 1.5f;
        try
        {
            foreach (Stage st in _stages)
            {
                string src = ShaderStages.Source(st.Resref);
                check.Expect(src.Length > 0 && st.Resref.Length <= ShaderResource.ResRefBytes, $"{st.Name}: resref composes");
                check.Expect(src.Contains("vec4 CxStage(vec4 c)"), $"{st.Name}: declares CxStage");
                check.Expect(ShaderContract.DisplaySafe(src) && RendererContract.SlotSafe(src, "uSrc"),
                  $"{st.Name}: display space end to end, and reads uSrc");
                if (st.Param != null) check.Expect(src.Contains($"uniform float {st.Param};"), $"{st.Name}: declares its param {st.Param}");
                check.Expect(src.IndexOf("CxStage(texture(uSrc, vUV))", StringComparison.Ordinal)
                  < src.IndexOf("CxDither(c.rgb", StringComparison.Ordinal), $"{st.Name}: dithers AFTER the stage");
                string? su = PostChainVk.SharedUnit(src);
                check.Expect(su == null, $"{st.Name}: every sampler on a unit of its own on Vulkan, not {su}");
            }
            foreach ((string name, string fs) in (ReadOnlySpan<(string, string)>)[("taa accumulate", TaaStage.TaaFs),
                         ("camera velocity", MotionVectors.CameraFs), ("resolve", PostChain.ResolveFs)])
            {
                string? su = PostChainVk.SharedUnit(fs);
                check.Expect(su == null, $"{name}: every sampler on a unit of its own on Vulkan, not {su}");
            }
            string? commented = PostChainVk.SharedUnit("/*\nuniform sampler2D uSrc;\n*/\nuniform sampler2D uHdr;\n");
            check.Expect(commented == null, $"a sampler inside a block comment claims no unit, not {commented}");
            string? overlayVel = PostChainVk.SharedUnit("uniform sampler2D uOverlay;\nuniform sampler2D uVel;\n");
            check.Expect(overlayVel == null, $"uOverlay and uVel each have a unit of their own, not {overlayVel}");
            string? bound = PostChainVk.SharedUnit("layout(binding = 3) uniform sampler2D uSrc;\nuniform sampler2D uHdr;\n");
            check.Expect(bound == null, $"a sampler on its own layout binding takes no unit from the table, not {bound}");
            // The whole point: the same expression as inc_postpr_gam.shd, exponent Gamma/2.2, so a client at
            // 2.2 is the identity and every other value moves the Alloy frame exactly as it moves vanilla's.
            check.Expect(GammaStageFs.Contains("vec3(uGamma / 2.2)"), "gamma is pow(c, g/2.2), the stock stage's exponent");
            // The option bits are the engine's own, written out here rather than restated from the consts:
            // POSTPROCESSING_GAMMA is 0x10 and POSTPROCESSING_TOON 0x20 (inc_postpr.shd, and the setter's
            // `or $0x20`), so a const that drifted off them fails instead of redefining the question.
            check.Expect(GammaBit(0x10) && !GammaBit(0x0f) && !GammaBit(0), "the gamma gate is inc_postpr's 0x10 bit");
            check.Expect(MathF.Abs(MathF.Pow(0.5f, EngineGamma / 2.2f) - 0.5f) < 1e-6f, "2.2 is the identity");
            Post.Stack.V = false; check.Expect(!Post.Stack.V, "post.stack off bypasses the stack: the resolve writes the frame itself");
            Post.Stack.V = true;
            check.Expect(Post.Stack.Default && Post.FbPost.Default, "the stack and the hosted chain default ON: /post reset lifts both bypasses");
            check.Expect(PostChain.Describe().Contains("stack"), "/post reports the stack");
            check.Expect(_stages[1].Name == "toon" && !ToonActive(0) && ToonActive(0x20), "the toon gate is inc_postpr's 0x20 bit");
            check.Expect(ToonStage.SelfCheck(log), "the toon stage's own checks");
            // CX-93: sharpen and vibrance sit between the cel stage and the chain -- inc_postpr's own order
            // for them, and ahead of anything a content fork appends to it.
            check.Expect(_stages[2].Name == "sharpen" && _stages[3].Name == "vibrance", "sharpen then vibrance, after toon");
            check.Expect(!SharpenActive(0) && SharpenActive(MaskSharpen) && !VibranceActive(0) && VibranceActive(MaskVibrance),
              "each of the two gates is its own option bit");
            check.Expect(SharpenStageFs.Contains("CX_SH_AMOUNT = 0.065") && VibranceStageFs.Contains("uniform float uVibrance;"),
              "the two stages carry inc_postpr_shrp's amount and the engine's own Vibrance value");
            check.Expect(SharpenStageFs.Contains("CX_SH_DEPTH_FALLOFF = 0.075")
              && SharpenStageFs.Contains("CxDepthViewZ(")
              && SharpenStageFs.Contains("uniform vec2 uDepthLin;")
              && SharpenStageFs.Contains("uniform float uSharpAa;")
              && SharpenStageFs.Contains("(1.0 - 2.0 * aaMod)")
              && SharpenStageFs.Contains("if (c.a != ca.a) a = 0.0;"),
              "sharpen matches stock desktop depth attenuation, alpha-edge guard, corner suppression and conditional edge AA");
            check.Expect(SharpAaOn(fsr: false, taa: false, smaa: false)
              && !SharpAaOn(fsr: true, taa: false, smaa: false)
              && !SharpAaOn(fsr: false, taa: true, smaa: false)
              && !SharpAaOn(fsr: false, taa: false, smaa: true),
              "sharpen's built-in edge AA runs only when no Alloy anti-aliaser ran or is queued this frame");
            check.Expect(_fbpost == _stages[4], "the hosted chain is stage 4, after the four Alloy-owned effects");
            check.Expect(FbPostStage.SelfCheck(log), "the hosted chain's own checks");
            check.Expect(PostChainVk.SelfCheck(log), "the post draw's own checks");
            check.Expect(ReflectedProgram.SelfCheck(log), "the reflected programs' own checks");
            check.Expect(VanillaShader.Splice(FbPostStage.FbPostFs, null, "x", fromContent: false) == FbPostStage.FbPostFs,
              "a chain with no fsfbpostpr leaves the text untouched, which is what Build reads as the stand-down");
            bool fb = Post.FbPost.V; Post.FbPost.V = false; check.Expect(!FbPostActive(), "post.fbpost off stands the hosted chain down"); Post.FbPost.V = fb;
            check.Expect(SmaaStage.SelfCheck(log), "the aa stage's own checks");
            check.Expect(TaaStage.SelfCheck(log), "the taa stage's own checks");
            check.Expect(_stages[^1].Name == "aa", "aa is the LAST stage: it smooths what the frame actually shows");
            // #389: ...and TAA is exclusive with it, so it is last whenever it is live -- its stage draw is
            // the dithered write and the history never carries the dither.
            check.Expect(_stages[^2].Name == "taa", "taa sits right before aa, and the two are never live together");
            StockGettersFixture(true);
            check.Expect(!SmaaStage.Active && _stages[^2].Active(), "with TAA in FSR's place the aa stage is idle and the taa stage live");
            StockGettersFixture(false);
            string vkStats = VkStatsNames((1 << SharpenAt) | (1 << VibranceAt), 1 << GammaAt, fusedSharpVib: true, ", ");
            check.Expect(vkStats == "gamma(resolve), sharpen+vibrance(fused)",
              $"VkStatsNames reports folded resolve stages and fused passes cleanly (got '{vkStats}')");
        }
        finally { _log = quiet; Post.Stack.V = true; Post.Aa.V = aa; Post.Scale.V = scale; }
        log.Info(check.Ok ? $"PostStack.SelfCheck: passed ({_stages.Length} stage(s))" : "PostStack.SelfCheck: FAILED");
        return check.Ok;
    }
}
