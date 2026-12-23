using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// The content's own full-screen post chain -- the engine's <c>fsfbpostpr</c> program, framebuffer effect 2 of
/// <c>Camera::DoFrameBufferEffects</c> @0x4a8eb0 -- hosted as one stage of the display-space stack: a content repo's
/// grade, noir, sky rays, status overlay and its own <c>main</c>'s telegraphs. A <c>// $VANILLA-MAIN fsfbpostpr</c>
/// region runs the resource chain's copy whole; the stub between the markers is a pass-through.
/// </summary>
internal static unsafe class FbPostStage
{
    /// <summary>The stage's resref (an override point), same rules as every stack stage.</summary>
    internal const string ShdFs = "cx_fbpost_fs";
    /// <summary><c>Camera::GetIsFBEffectEnabled(2)</c> @0x5a6530: bit 2 of <c>m_nFramebufferEffectsEnabled</c>.
    /// <c>ConfigureFBEffectPostProcessing</c> @0x66ad40 sets it from a LONG read at CClientOptions+0x118, i.e.
    /// option mask != 0 OR <c>run-shader-even-with-no-effects</c> (+0x11c) -- so it is the engine's own
    /// answer to "does the post program run this session".</summary>
    internal const uint EffectPost = 1u << 2;
    /// <summary>The option bits stripped from the hosted text -- ALL of them. Depth of field 0x02 is the <c>dof</c> group's
    /// instead, and dynamic contrast 0x04 has a vertex half this fullscreen triangle does not run; gamma 0x10, toon 0x20, sharpen 0x01 and
    /// vibrance 0x08 are stages of Alloy's own. With the mask at 0 no option-gated stock pass compiles inside an Alloy
    /// program; the current <c>inc_postpr</c>'s tonemap and debug pass are unconditional, and both leave display-space input as it is.</summary>
    internal const int MaskStripped = 0x3f;   // not-an-offset: every inc_postpr.shd option bit
    /// <summary><c>GetGlobalShaderParami(7)</c>: the client's shader quality option, the preamble's
    /// <c>SHADER_QUALITY_MODE</c> (the same read <see cref="AlloyLights"/> makes for the subsurface term);
    /// the content's <c>inc_config</c> branches on it.</summary>
    internal const uint QualityParam = 7;   // not-an-offset: engine shader-param index

    /// <summary>Stock 45° vertical FOV fallback (<c>tan(22.5°)</c>) when the pass has no perspective projection.</summary>
    internal const float DefaultNdcToView = 0.41421356f;

    private static ExtenderLog? _log;
    private static Matrix4x4 _view = Matrix4x4.Identity;
    private static float _near = 0.1f, _far = 100f;
    /// <summary>What the hosted stage was last built against, in one object: a device change replaces it, so
    /// no token from the one before survives as a field nobody remembered to reset.</summary>
    private sealed class FbPostState
    {
        /// <summary>The chain's native stage the program was built from (<see cref="StageResources"/>), -1 for the chain.</summary>
        public int Native = -1;
        public int BuildMask = -1, BuildQuality = -1;
        public float NdcToView = DefaultNdcToView;
    }

    private static FbPostState _gl = new();
    internal static float NdcToView => _gl.NdcToView;

    /// <summary>What the text is built against: expanded into the source as <c>$POSTMASK$</c> and <c>$SQM$</c>
    /// by <see cref="RustHost.ShdTokens"/>. -1 = not built yet.</summary>
    internal static int BuildMask { get => _gl.BuildMask; private set { _gl.BuildMask = value; ShaderResource.TellSizes(); } }
    internal static int BuildQuality { get => _gl.BuildQuality; private set { _gl.BuildQuality = value; ShaderResource.TellSizes(); } }

    internal static void Attach(ExtenderLog log) => _log = log;
    /// <summary>Device loss: the build tokens name a stage the next device rebuilds.</summary>
    internal static void Forget() { _gl = new FbPostState(); ShaderResource.TellSizes(); }
    /// <summary>The stage is dropped (module change, option change) and rebuilt on the next frame.</summary>
    internal static void DropProgram() { BuildMask = -1; BuildQuality = -1; }

    /// <summary>The bits the hosted text carries, of the engine's mask.</summary>
    internal static int HostedMask(int mask) => mask & ~MaskStripped;
    /// <summary>Does the built program disagree with the options now, or did the native stage it runs stand down? The
    /// stack drops and rebuilds it -- from the chain itself, once the refusal is latched.</summary>
    internal static bool Stale(int mask, int quality) => BuildMask >= 0 && (HostedMask(mask) != BuildMask || quality != BuildQuality
                                                         || (_gl.Native >= 0 && !StageResources.Live(_gl.Native)));

    /// <summary>The engine's post program: the stage the wrapper's region hosts, and the marker that names it.</summary>
    internal const string ChainStage = "fsfbpostpr";

    /// <summary>The wrapper text a build compiles: the region retargeted at the chain's native stage (<c>cx_fsfbpostpr</c>)
    /// and built with <c>CX_NATIVE</c> where one is declared and live, else <paramref name="fs"/> as it is. Cold.</summary>
    internal static string Hosting(string fs, ExtenderLog? log)
    {
        _gl.Native = -1;
        string? native = StageResources.NativeOf(ChainStage);
        if (native == null) return fs;
        int id = StageResources.Declare(native, log);
        if (!StageResources.Live(id)) return fs;
        _gl.Native = id;
        return ShaderStages.WithDefine(fs.Replace(VanillaShader.Main + ChainStage + "\n", VanillaShader.Main + native + "\n", StringComparison.Ordinal),
                                       StageResources.NativeDefine);
    }

    /// <summary>Is the program being built from the chain's native stage? Its host then builds the wrapper as given.</summary>
    internal static bool HostsNative => _gl.Native >= 0;

    /// <summary>The native stage the program is built from, -1 for the chain itself.</summary>
    internal static int NativeId => _gl.Native;

    /// <summary>The native stage's program would not do: latched (said by <see cref="StageResources.Fail"/>), so the
    /// next <see cref="Hosting"/> hands back the chain itself.</summary>
    internal static void RefuseNative(string why, ExtenderLog? log)
    {
        StageResources.Fail(_gl.Native, why, log);
        _gl.Native = -1;
    }
    /// <summary>Pin the tokens ahead of a build.</summary>
    internal static void Arm(int mask, int quality) { BuildMask = HostedMask(mask); BuildQuality = quality; }

    /// <summary>From the pass, beside the toon stage's projection: the camera the content's sun and lens
    /// maths project through (<c>m_view</c>, its inverse for a world position off the depth, and the near/far the
    /// depth decode needs). <paramref name="proj"/> is the world's folded projection.</summary>
    internal static void SetCamera(Matrix4x4* view, Matrix4x4* proj)
    {
        _view = *view;
        _gl.NdcToView = AlloyLights.TryPerspective(WorldDepth.Unfold(*proj), out _, out float p11, out _near, out _far) && p11 > 1e-4f
            ? 1f / p11 : DefaultNdcToView;
    }

    /// <summary>The hosted draw's camera into <paramref name="t"/>, for a target <paramref name="w"/> x <paramref name="h"/>:
    /// <c>m_view</c> and its inverse, the pixel and clip triples and <c>uNdcToView</c>. Rust writes them by name with the
    /// engine's feature terms (<c>cx_alloy::stack::HostTerms</c>). Hot: allocates nothing.</summary>
    internal static void CameraTerms(int w, int h, ref RustAlloyHostTerms t)
    {
        t.View = _view;
        if (!Matrix4x4.Invert(_view, out t.ViewInv)) t.ViewInv = Matrix4x4.Identity;
        float fw = w > 0 ? w : 1f, fh = h > 0 ? h : 1f;
        t.PixelParams = new Vector3(1f / fw, 1f / fh, fw / fh);
        t.Clip = new Vector3(_near, _far, 1f - _near / MathF.Max(_far, 1e-6f));
        t.NdcToView = _gl.NdcToView;
    }

    /// <summary>The stage text: the environment the chain reads (inc_common/inc_uniforms as the fragment half
    /// of a post program sees them, under the engine's names), then the chain itself off the resource chain.
    /// <c>inc_postpr</c> defines <c>POSTPROCESSING</c>/<c>LIGHTING</c>/<c>FOG</c> for itself, so none are set
    /// here; <c>inc_lighting</c>/<c>inc_fog</c> are the engine's forward pipeline and are skipped.</summary>
    internal static string FbPostFs => ShaderSource.Get("cx_fbpost_f.glsl");

    /// <summary>Off-device: the mask stripping is what the doc says, the gate is effect 2's bit, and the text
    /// neither claims the chain's own defines nor loses its stub.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        // CX-93: the point of the whole half. Whatever the chain answers with, no option bit reaches it, so
        // every stock inc_postpr_* include preprocesses away and only the content's own passes are compiled.
        check.Expect(HostedMask(0x3f) == 0,
          "every one of inc_postpr.shd's six option bits is stripped before the hosted text: no option-gated stock post "
          + "pass compiles here");
        check.Expect(!FbPostFs.Contains("#define LIGHTING") && !FbPostFs.Contains("#define FOG") && !FbPostFs.Contains("#define POSTPROCESSING 1"),
          "inc_postpr's own defines are left to it");
        check.Expect(FbPostFs.Contains("// $VANILLA-MAIN fsfbpostpr\n") && FbPostFs.Contains("void " + VanillaShader.MainEntry + "() {"),
          "the whole-stage region and its stub, under the name the bridge renames main() to");
        check.Expect(FbPostFs.Contains("uniform highp mat4 m_view_inv;"), "the inverse view a content main() takes world positions through");
        check.Expect(FbPostFs.Contains("#define texFBColor uSrc") && FbPostFs.Contains("#define texFBDepth uDepth"),
          "texFBColor and texFBDepth alias the stack's uSrc/uDepth so Vulkan never duplicates bindings on units 10/12");
        check.Expect(FbPostFs.Contains("uniform highp float uNdcToView;") && FbPostFs.Contains("#define fNDCToView uNdcToView"),
          "fNDCToView tracks the live camera projection rather than a hardcoded 45° literal");
        // Verify MainText strips inc_framebuffer's sampler declarations and hardcoded 45° FOV #defines without
        // #undef-ing the environment's live FOV macros, and leaves zero Vulkan sampler-unit clashes.
        string stageSrc = ShaderStages.Source(ShdFs);
        int mainAt = stageSrc.IndexOf(VanillaShader.Main, StringComparison.Ordinal);
        string env = mainAt > 0 ? stageSrc[..mainAt] : "";
        const string fbChainSample =
            "uniform sampler2D texFBColor;\n"
          + "uniform sampler2D texFBDepth;\n"
          + "#define fFOV 0.78539816\n"
          + "#define fPixelToDistanceCoeffModifier 0.828427\n"
          + "#define fNDCToView 0.414214\n"
          + "void main() { gl_FragColor = texture2D(texFBColor, vVertexTexCoords) + vec4(fNDCToView, fPixelToDistanceCoeffModifier, fFOV, texture2D(texFBDepth, vVertexTexCoords).r); }\n";
        string? spliced = VanillaShader.MainText(fbChainSample, ChainStage, env);
        check.Expect(spliced != null, "MainText splices a framebuffer-reading fsfbpostpr body");
        if (spliced != null)
        {
            string? clash = RustHost.ProgSharedUnit(env + spliced);
            check.Expect(clash == null, $"spliced fsfbpostpr has no shared Vulkan sampler units, not {clash}");
            check.Expect(!spliced.Contains("0.414214") && !spliced.Contains("0.828427") && !spliced.Contains("0.78539816"),
              "inc_framebuffer's hardcoded 45° FOV macros are stripped so uNdcToView governs");
            check.Expect(!spliced.Contains("#undef fNDCToView") && !spliced.Contains("#undef fPixelToDistanceCoeffModifier")
                         && !spliced.Contains("#undef fFOV"),
              "MainText never #undefs environment-supplied FOV macros");
        }
        // Independent oracle: tan(fovY / 2) for 45°, jittered 70°, and non-perspective fallback.
        Matrix4x4 savedView = _view;
        float savedNear = _near, savedFar = _far, savedNdc = _gl.NdcToView;
        try
        {
            static Matrix4x4 GlPerspective(float fovDeg, float aspect, float n, float f)
            {
                float t = 1f / MathF.Tan(fovDeg * MathF.PI / 360f);
                return new Matrix4x4(
                    t / aspect, 0f, 0f, 0f,
                    0f, t, 0f, 0f,
                    0f, 0f, -(f + n) / (f - n), -1f,
                    0f, 0f, -(2f * f * n) / (f - n), 0f);
            }
            Matrix4x4 eye = Matrix4x4.Identity;
            Matrix4x4 p45 = WorldDepth.Fold(GlPerspective(45f, 16f / 9f, 0.1f, 200f));
            SetCamera(&eye, &p45);
            check.Expect(MathF.Abs(NdcToView - MathF.Tan(MathF.PI / 8f)) < 1e-5f,
              $"SetCamera extracts tan(22.5°) at 45° FOV (got {NdcToView})");
            Matrix4x4 p70Raw = GlPerspective(70f, 16f / 9f, 0.1f, 200f);
            p70Raw.M31 += 0.015f * p70Raw.M34;
            p70Raw.M32 -= 0.025f * p70Raw.M34;
            Matrix4x4 p70 = WorldDepth.Fold(p70Raw);
            SetCamera(&eye, &p70);
            check.Expect(MathF.Abs(NdcToView - MathF.Tan(35f * MathF.PI / 180f)) < 1e-5f,
              $"SetCamera extracts tan(35°) at jittered 70° FOV (got {NdcToView})");
            Matrix4x4 ortho = Matrix4x4.Identity;
            SetCamera(&eye, &ortho);
            check.Expect(MathF.Abs(NdcToView - DefaultNdcToView) < 1e-6f,
              $"SetCamera falls back to DefaultNdcToView for non-perspective matrices (got {NdcToView})");
        }
        finally { _view = savedView; _near = savedNear; _far = savedFar; _gl.NdcToView = savedNdc; }
        check.Expect(RustHost.cxrs_alloy_stack_hosted_abi_size(0) == (nuint)sizeof(RustAlloyFeatTerms)
                  && RustHost.cxrs_alloy_stack_hosted_abi_size(1) == (nuint)sizeof(RustAlloyHostTerms),
            $"the hosted stage's feature and host terms are {sizeof(RustAlloyFeatTerms)} and {sizeof(RustAlloyHostTerms)} bytes here and "
          + $"{RustHost.cxrs_alloy_stack_hosted_abi_size(0)} and {RustHost.cxrs_alloy_stack_hosted_abi_size(1)} in Rust");
        RustAlloyHostTerms cam = default;
        CameraTerms(200, 100, ref cam);
        check.Expect(cam.PixelParams == new Vector3(1f / 200f, 1f / 100f, 2f) && cam.NdcToView == _gl.NdcToView,
          $"pixelParams is (1/w, 1/h, w/h) of the target, not {cam.PixelParams}");
        CameraTerms(0, 0, ref cam);
        check.Expect(cam.PixelParams == new Vector3(1f, 1f, 1f), "a target with no size reads as one pixel, never a division by zero");
        // The chain declares the cx frame uniforms itself, so a chain written for this build still compiles on one that sets nothing.
        check.Expect(!FbPostFs.Contains("cxOverlay") && !FbPostFs.Contains("cxFrame"), "the environment leaves the cx frame uniforms to the chain that reads them");
        check.Expect(FbPostFs.Contains("$POSTMASK$") && FbPostFs.Contains("$SQM$"), "the option tokens are in the text");
        check.Expect(!RustHost.ShdTokens("$POSTMASK$ $SQM$").Contains('$'), "the tokens expand");
        check.Expect(!Stale(0, 0), "an unbuilt stage is never stale");
        Arm(MaskStripped, 2);
        check.Expect(BuildMask == 0 && !Stale(MaskStripped, 2) && !Stale(0, 2) && Stale(MaskStripped, 1),
          "stale = the quality moved; an option bit no longer rebuilds, because none of them reaches the text");
        BuildMask = -1; BuildQuality = -1;
        return check.Ok;
    }
}
