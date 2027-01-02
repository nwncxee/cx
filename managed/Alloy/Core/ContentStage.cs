using System;
using System.Collections.Generic;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// A CONTENT pair -- the <c>customShaderVS</c>/<c>customShaderFS</c> a <c>.mtr</c> names -- rewritten to run inside a lit
/// program of its own (<see cref="ContentPrograms"/>): the vertex half over Alloy's own vertex outputs, the fragment half
/// as the surface body and its edits after <c>ApplyStandardShader</c> on the lit colour. Rust translates
/// (<c>cx_core::alloy::shader::content</c>); <c>cx_content_v.glsl</c> and <c>cx_content_f.glsl</c> are the environments the halves compile in.
/// </summary>
internal static partial class ContentStage
{
    /// <summary>How the engine's upload feeds a content uniform from a <c>.mtr</c> <c>parameter</c> line.</summary>
    internal enum ParamKind : byte
    {
        /// <summary>A <c>float</c>: a one-value <c>parameter float</c> line (<c>glUniform1f</c>).</summary>
        Float,
        /// <summary>An <c>int</c>: a <c>parameter int</c> line (<c>glUniform1i</c>).</summary>
        Int,
        /// <summary>A <c>bool</c>: either of the two scalar uploads.</summary>
        Bool,
        /// <summary>A <c>vec4</c>: a two-to-four-value <c>parameter float</c> line (<c>glUniform4fv</c>).</summary>
        Vec4,
    }

    /// <summary>One content uniform the content table feeds: its name as the shader spells it, how the engine would
    /// upload into it, and its lane in the row. A name both halves declare is one uniform in the engine's program,
    /// so it is one lane.</summary>
    internal readonly record struct Param(string Name, ParamKind Kind, int Lane);

    /// <summary>Lanes a sky pair's parameters may take in its <c>cxSkyP*</c> / <c>cxSkyOn*</c> uniforms.</summary>
    internal const int SkyMaxLanes = 64;

    /// <summary>What a translation produced. <see cref="Refused"/> non-null means the stage cannot run under Alloy
    /// and says why; everything else is then empty.</summary>
    internal sealed class Result
    {
        public string Host = "";
        /// <summary>The pair's lanes so far: a vertex half's own, a fragment half's on top of its vertex half's.</summary>
        public Param[] Params = [];
        /// <summary>Does the fragment half discard or write its own coverage? Its depth is then the stage's, not the
        /// cutout test the depth prepass makes.</summary>
        public bool Cuts;
        /// <summary>Does it read the engine's PLT scheme feed? Its records then carry the wearer's palette rows.</summary>
        public bool ReadsPlt;
        /// <summary>Does it read the engine's per-light arrays, i.e. light itself? They are filled per fragment from the
        /// light clusters, which only the forward program walks.</summary>
        public bool ReadsLights;
        /// <summary>Does the fragment half run code on the LIT colour -- after its <c>ApplyStandardShader()</c>, or all of
        /// it for a stage that never calls it? Only the forward program has a lit colour to hand it.</summary>
        public bool Post;
        /// <summary>Does the post body only set the alpha and cut on it, so the deferred twin can run it ahead of the lights?</summary>
        public bool AlphaPost;
        /// <summary>Does the post body unconditionally overwrite <c>FragmentColor</c> without reading the lit colour,
        /// so the deferred twin can run it directly and bypass the deferred light walk?</summary>
        public bool UnlitPost;
        /// <summary>Does the post body write the fragment's alpha (whether alpha-only or alongside colour edits), so a
        /// <c>Transparency 1</c> material blends off what the stage writes?</summary>
        public bool SetsAlpha;
        /// <summary>Does the fragment half write <c>gl_FragDepth</c> (in OpenGL <c>[0, 1]</c> window depth)?</summary>
        public bool WritesDepth;
        /// <summary>Does the pair have to draw forward, with no deferred twin?</summary>
        public bool ForwardOnly => Post && !AlphaPost && !UnlitPost || ReadsLights || WritesDepth;
        /// <summary>What the pair's log line says about its route.</summary>
        public string RouteNote => (!Post ? "" : AlphaPost ? ", sets its alpha after the lighting call"
                                    : UnlitPost ? ", replaces colour after the lighting call (unlit deferred)"
                                    : ", edits on the lit colour (forward only)")
                                 + (ReadsLights ? ", lights itself (forward only)" : "")
                                 + (WritesDepth ? ", writes its own depth (forward only)" : "");
        /// <summary>Does the fragment half name <see cref="ContentStage.SelfIllumName"/>, or add light after its own lighting call? Only then does its program zero and add it,
        /// so an environment override that predates the term still compiles every stage that never sets it.</summary>
        public bool SelfIllum;
        /// <summary>The kinds of layer the fragment half sets per pixel, by the capabilities it uses (<c>cx_core</c>'s <c>CX_CAPS</c>).
        /// The G-buffer then carries them.</summary>
        public SurfaceKind Kinds;
        /// <summary>Does the fragment half set more than the surface itself: light of its own, or a layer over it? The decal layer
        /// holds neither, so such a pair's sheets are drawn over the ground.</summary>
        public bool PastSurface;
        /// <summary>Does the fragment half switch keyholing off (<c>#define KEYHOLING 0</c>)? Its parts never dissolve.</summary>
        public bool NoKeyhole;
        /// <summary>Does the fragment half name <see cref="ContentStage.AoName"/> under an environment defining <c>CX_AO</c>?
        /// Only then does its program seed and apply it, so an older environment override compiles every stage cleanly.</summary>
        public bool Ao;
        /// <summary>The varyings a vertex half declares of its own, by name: the fragment half reads them as written.</summary>
        public readonly HashSet<string> Outputs = new(StringComparer.Ordinal);
        /// <summary>What the translation could only approximate, one clause each, for the log.</summary>
        public readonly List<string> Notes = new();
        public string? Refused;
    }

    /// <summary>The content environment's self-illumination term: linear light a stage sets ahead of its
    /// <c>ApplyStandardShader()</c>, zeroed before the stage runs and added where the illumination map's is.</summary>
    internal const string SelfIllumName = "cxSelfIllum";

    /// <summary>The content environment's ambient-only occlusion term: seeded from <c>texture11</c> R (1.0 when unbound)
    /// ahead of the stage and applied after it runs, disabled by <c>/ao map 0</c> (ADR 0061).</summary>
    internal const string AoName = "cxAo";

    /// <summary>The name a stage's own local or parameter <c>FragmentColor</c> takes, so it no longer hides the global.</summary>
    internal const string ShadowName = "cxOwnFragmentColor";

    /// <summary>Translate content stage <paramref name="resref"/>, whose text and includes <paramref name="chain"/> reads
    /// off the resource chain. <paramref name="env"/> is the environment's text, <paramref name="vanillaDefs"/> the lit
    /// stage's own vanilla macros (a fragment half; empty for a vertex or sky one) and <paramref name="ahead"/> the program's
    /// text ahead of the region. A fragment half takes its vertex half's translation as <paramref name="vertex"/>. Any
    /// thread; <paramref name="chain"/> runs on the caller's.</summary>
    internal static Result Translate(string resref, bool fragment, Func<string, string?> chain, string env, string vanillaDefs,
                                     string ahead, int buildVersion, int buildRevision, Result? vertex = null, string partner = "",
                                     bool sky = false, bool modelView = false)
        => RustHost.ShdTranslate(resref, fragment, chain, env, vanillaDefs, ahead, buildVersion, buildRevision, vertex, partner, sky, modelView);

    /// <summary>Does this stage add nothing to its stock counterpart -- defines and the engine's own includes, and a
    /// <c>main</c> that is the stock opener, the two standard calls and the hand-off? Such a half IS Alloy's own stage,
    /// so the pair needs no translation of it. Read off the stage's own text: an include of its own may add anything.</summary>
    internal static bool StockShaped(string text, bool fragment) => RustHost.P17AcStockShaped(text, fragment);

    /// <summary>Translate the material vertex stage for a skinned model preview.</summary>
    internal static Result ModelVertex(string vs, string fs, Func<string, string?> chain, string ahead, CX.Framework.ExtenderLog log)
    {
        (int v, int rev) = Build();
        string env = ShaderSource.Lib(ShaderSource.Get("cx_modelenv.glsl"), log, "model vertex");
        return Translate(vs, false, chain, env, "", ahead, v, rev, partner: fs, modelView: true);
    }

    /// <summary>Fragment half <paramref name="fs"/> translated for a GUI part, in the world's environment and ahead of
    /// that program's <paramref name="ahead"/>. It reads the rows the world's lanes laid out, so a name in
    /// <paramref name="lanes"/> keeps its lane, and any other reads past a row's end, which is its own default.</summary>
    internal static Result GuiHalf(string vs, string fs, ContentStage.Param[] lanes, Func<string, string?> chain,
                                   string ahead, CX.Framework.ExtenderLog? log, Result? modelVertex = null)
    {
        (int v, int rev) = Build();
        return Translate(fs, true, chain, EnvFs(log), AlloyRenderer.VanillaEnvDefs, ahead, v, rev, modelVertex ?? new Result { Params = lanes }, vs);
    }

    /// <summary>The fragment environment's text, bracketed so a content override of it swaps in.</summary>
    private static string EnvFs(CX.Framework.ExtenderLog? log)
    {
        const string resref = "cx_content_f";
        return ShaderSource.Content(ShaderSource.LibMark + resref + "\n" + AlloyRenderer.ContentEnvFs + ShaderSource.EndMark + resref + "\n", log);
    }

    /// <summary>The running client's <c>BUILD_VERSION</c> and <c>BUILD_REVISION</c> as the engine prologue states them,
    /// off the build file's name (<c>8193.37-17</c>); the build CX is pinned to.</summary>
    private static (int Version, int Revision) Build()
        => RustHost.P17AcParseBuildVersion(CX.Framework.ClientBuilds.Current?.Name ?? "");
}
