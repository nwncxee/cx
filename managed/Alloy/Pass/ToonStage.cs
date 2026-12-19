using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>Cel shading as a post-stack stage, on the client's own Toon video option and its three sliders;
/// nothing of the engine's <c>inc_postpr_toon</c> is carried over. The ink is a plane fit -- each neighbour
/// pair PREDICTS this pixel's depth in raw window z and only the residual inks, taken relative to view
/// distance -- so a flat surface at a grazing angle predicts itself. Ahead of taa/aa, so the ink is smoothed.</summary>
internal static unsafe class ToonStage
{
    /// <summary><c>POSTPROCESSING_TOON 0x0020</c> in <c>inc_postpr.shd</c>; confirmed as the bit the
    /// engine's own setter ORs in (<c>or $0x20</c> @0x66ae7c).</summary>
    internal const int MaskToon = 0x20;   // not-an-offset: engine FB-effect mask bit

    private static ExtenderLog? _log;
    private static Matrix4x4 _proj;
    private static float* _depthEdge, _colorEdge, _hardness;
    /// <summary>Everything the device owns, in one object: context loss replaces it, so no program name or
    /// uniform location from the dead device survives as a field nobody remembered to zero.</summary>
    private sealed class ToonState
    {
        public uint Prog;
        public int LocProj, LocBands, LocInk, LocEdge, LocDepthThresh, LocColorThresh, LocHardness;
    }

    private static ToonState _gl = new();
    /// <summary>Stock defaults, and what the stage assumes if a slider's global is unresolved.</summary>
    private const float StockDepthEdge = 0.02f, StockColorEdge = 1f, StockHardness = 0.8f;

    /// <summary>Floor for positive thresholds so a tiny non-zero slider cannot divide by a subnormal; zero disables the detector.</summary>
    private const float MinPositiveThreshold = 1e-4f;

    internal static void Attach(ExtenderLog log)
    {
        _log = log;
        _depthEdge = (float*)Native.Sym(SymbolMap.ToonDepthEdge);
        _colorEdge = (float*)Native.Sym(SymbolMap.ToonColorEdge);
        _hardness = (float*)Native.Sym(SymbolMap.ToonEdgeHardness);
        if (_depthEdge == null || _colorEdge == null || _hardness == null)
            log.Info("ToonStage: a Toon slider global is unresolved -- the stage runs on the stock values "
                   + $"({StockDepthEdge:F2} / {StockColorEdge:F2} / {StockHardness:F2}) and the sliders are inert");
    }

    /// <summary>Context loss: the locations belong to a program the stack rebuilds.</summary>
    internal static void Forget() { _gl = new ToonState(); }

    /// <summary>From the frame, beside the post stack: the projection this frame drew with.
    /// Only <c>[2].z</c>/<c>[3].z</c> are read, which the TAA jitter does not touch.</summary>
    internal static void SetProj(Matrix4x4* proj) => _proj = *proj;

    private static float DepthEdge => _depthEdge == null ? StockDepthEdge : *_depthEdge;
    private static float ColorEdge => _colorEdge == null ? StockColorEdge : *_colorEdge;
    /// <summary>The stock stage's own off switch: at hardness 0 it returns before inking anything.</summary>
    private static float Hardness => _hardness == null ? StockHardness : *_hardness;

    /// <summary>The dials are <c>post.toonbands / toonink / toonedge</c>; 1 band = no posterise, the option's
    /// own sliders are the default look. No knob for the thresholds or the hardness: those are the player's
    /// own sliders (a knob the client already owns does not get a second home here).</summary>
    internal static string Describe()
    {
        string ink = Hardness <= 0f ? "OFF (edge hardness 0)"
                   : DepthEdge <= 0f && ColorEdge <= 0f ? "OFF (both thresholds 0)"
                   : Post.ToonInk.V.ToString("F2");
        string depth = DepthEdge <= 0f ? "0.000 (off)" : DepthEdge.ToString("F3");
        string colour = ColorEdge <= 0f ? "0.00 (off)" : ColorEdge.ToString("F2");
        return $"bands {Post.ToonBands.V:F0} ink {ink} edge {Post.ToonEdge.V:F1}px | sliders: depth {depth} colour {colour} hardness {Hardness:F2}";
    }

    /// <summary>Pure slider resolution: non-positive thresholds disable their detector (matching stock
    /// <c>inc_postpr_toon</c>, where <c>ToonColorEdgeThreshold == 0</c> disables colour edges) instead of clamping
    /// to a tiny divisor; positive thresholds floor at <see cref="MinPositiveThreshold"/>.</summary>
    internal static (float Ink, float Depth, float Colour, float Hard) ResolveDials(
        float inkKnob, float depthEdge, float colorEdge, float hardness)
    {
        float depth = depthEdge > 0f ? MathF.Max(depthEdge, MinPositiveThreshold) : 0f;
        float colour = colorEdge > 0f ? MathF.Max(colorEdge, MinPositiveThreshold) : 0f;
        float hard = hardness > 0f ? Math.Clamp(hardness, 0f, 1f) : 0f;
        float ink = hard > 0f && (depth > 0f || colour > 0f) && inkKnob > 0f ? Math.Clamp(inkKnob, 0f, 1f) : 0f;
        return (ink, depth, colour, hard);
    }

    /// <summary>The ink, the two thresholds and the hardness as the stage reads them, off the sliders this frame.</summary>
    private static (float Ink, float Depth, float Colour, float Hard) Dials()
        => ResolveDials(Post.ToonInk.V, DepthEdge, ColorEdge, Hardness);

    /// <summary>The stage's terms on its Vulkan program, -1 where the program does not read one.</summary>
    internal readonly record struct VkLocs(int Proj, int Bands, int Ink, int Edge, int DepthThresh, int ColorThresh, int Hardness);

    /// <summary>...resolved inside that program's open resolve.</summary>
    internal static VkLocs LocateVk(GuiVkProg p)
        => new(p.Loc("uProj"), p.Loc("uBands"), p.Loc("uInk"), p.Loc("uEdge"), p.Loc("uDepthThresh"), p.Loc("uColorThresh"),
               p.Loc("uHardness"));

    /// <summary><see cref="Prepare"/>'s terms into the open capture of the Vulkan stage. Hot: allocates nothing.</summary>
    internal static void WriteVk(in VkLocs l)
    {
        (float ink, float depth, float colour, float hard) = Dials();
        LooseBlock.Set(l.Proj, _proj);
        LooseBlock.Set(l.Bands, Post.ToonBands.V);
        LooseBlock.Set(l.Ink, ink);
        LooseBlock.Set(l.Edge, Post.ToonEdge.V);
        LooseBlock.Set(l.DepthThresh, depth);
        LooseBlock.Set(l.ColorThresh, colour);
        LooseBlock.Set(l.Hardness, hard);
    }

    /// <summary><see cref="Prepare"/>'s terms into Rust's stage frame (the stack draws the stage there). Hot: allocates nothing.</summary>
    internal static void TermsVk(ref RustAlloyStageFrame f)
    {
        (float ink, float depth, float colour, float hard) = Dials();
        f.Proj = _proj;
        (f.Bands, f.Ink, f.Edge, f.DepthThresh, f.ColorThresh, f.Hardness) = (Post.ToonBands.V, ink, Post.ToonEdge.V, depth, colour, hard);
    }

    /// <summary>The stage text. Display space in, display space out; depth taps step by <c>uDepth</c> texels and
    /// colour taps step by <c>uSrc</c> texels so upscaled frames stay aligned on both.</summary>
    internal static string StageFs => ShaderSource.Get("cx_toon_f.glsl");

    /// <summary>Off-device: the maths that makes this better than the stock stage is the maths that is here,
    /// and the three sliders it is the player's copy of.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        check.Expect(StageFs.Contains("CxViewDist(zx) - d0"), "the ink is a plane fit against the neighbours' prediction");
        // ...and the prediction is made in RAW depth, which is the property the string cannot assert. A plane
        // is affine in window z, so the average of two neighbours IS the centre; average linearised distances
        // instead and the same plane reads as an edge, which is the bug this replaced.
        {
            const float near = 0.1f, far = 400f;
            float m22 = (far + near) / (near - far), m32 = 2f * far * near / (near - far);
            float Dist(float d) => m32 / (d * 2f - 1f + m22);
            float z0 = 0.5f, zl = 0.45f, zr = 0.55f;   // affine in screen space: a plane, seen at an angle
            float fit = MathF.Abs(Dist((zl + zr) * 0.5f) - Dist(z0)) / Dist(z0);
            float linear = MathF.Abs(Dist(zl) + Dist(zr) - 2f * Dist(z0)) / Dist(z0);
            check.Expect(fit < 1e-5f, "the plane fit reads ZERO on a plane at an angle");
            check.Expect(linear > 1e-2f, "...where differencing linearised distance would have inked it");
        }
        check.Expect(StageFs.Contains("uniform float uDepthThresh;") && StageFs.Contains("uniform float uColorThresh;")
          && StageFs.Contains("uniform float uHardness;"), "the three Toon sliders are the stage's dials");
        check.Expect(StageFs.Contains("/ (d0 * uDepthThresh)") && StageFs.Contains("/ uColorThresh"),
          "both thresholds are a residual RATIO, so the sliders mean what they say");
        check.Expect(StageFs.Contains("if (uDepthThresh > 0.0)") && StageFs.Contains("if (uColorThresh > 0.0)"),
          "non-positive thresholds disable their detector instead of dividing by a tiny floor");
        check.Expect(StageFs.Contains("textureSize(uSrc, 0)"),
          "colour taps step by uSrc texels so upscaled frames stay aligned");
        check.Expect(StageFs.Contains("mix(0.9, 0.02, uHardness)"), "hardness is the width of the ramp at the threshold");
        check.Expect(StageFs.Contains("fwidth(t)"), "the band boundary is antialiased across one fwidth");
        check.Expect(StageFs.IndexOf("uBands >= 2.0", StringComparison.Ordinal) < StageFs.IndexOf("uInk > 0.0", StringComparison.Ordinal),
          "the bands run BEFORE the ink: ink on a banded colour is one line, and it stays out of the fwidth");
        check.Expect(ResolveDials(1f, StockDepthEdge, StockColorEdge, StockHardness) == (1f, StockDepthEdge, StockColorEdge, StockHardness),
          "stock slider values pass through unchanged");
        check.Expect(ResolveDials(1f, 0.02f, 0f, 1f) == (1f, 0.02f, 0f, 1f),
          "colour-edge threshold 0 stays 0 (disabled, matching stock) instead of clamping to 1e-4");
        check.Expect(ResolveDials(1f, 0f, 0.5f, 0.8f) == (1f, 0f, 0.5f, 0.8f),
          "depth-edge threshold 0 stays 0 (disabled) while colour edges remain active");
        check.Expect(ResolveDials(1f, 0f, 0f, 1f) == (0f, 0f, 0f, 1f),
          "both thresholds 0 disables inking");
        check.Expect(ResolveDials(1f, 0.02f, 1f, 0f) == (0f, 0.02f, 1f, 0f),
          "hardness 0 disables inking");
        check.Expect(ResolveDials(1f, -0.5f, float.NaN, float.NaN) == (0f, 0f, 0f, 0f),
          "negative and NaN slider values resolve safely to 0");
        check.Expect(ResolveDials(1f, 1e-7f, 1e-7f, 0.5f) == (1f, MinPositiveThreshold, MinPositiveThreshold, 0.5f),
          "tiny positive thresholds still floor at MinPositiveThreshold");
        check.Expect(Post.ToonBands.Default == 1f && Post.ToonBands.Min == 1f, "bands are OFF by default -- the sliders are the default look");
        check.Expect(Post.G.Get("toonsens") == null && Post.G.Get("toondepth") == null, "the sliders have no second home under /post");
        check.Expect(Post.ToonEdge.TryParse("99", out float edge) && edge == 8f, "the edge width is clamped");
        log.Info(check.Ok ? "ToonStage.SelfCheck: passed" : "ToonStage.SelfCheck: FAILED");
        return check.Ok;
    }
}
