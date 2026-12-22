using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// A CONTENT pair -- the <c>customShaderVS</c>/<c>customShaderFS</c> a <c>.mtr</c> names -- rewritten to run inside a lit
/// program of its own (<see cref="ContentPrograms"/>): the vertex half over Alloy's own vertex outputs, the fragment half
/// as the surface body and its edits after <c>ApplyStandardShader</c> on the lit colour. Pure text-to-text over a chain
/// reader; <c>cx_content_v.glsl</c> and <c>cx_content_f.glsl</c> are the environments the halves compile in.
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

    /// <summary>Lanes a pair's parameters may take, which is <see cref="Db.ContentTable.ContentLanes"/>: what GL
    /// guarantees a stage, so a pair stock NWN would run keeps every parameter.</summary>
    internal const int MaxLanes = Db.ContentTable.ContentLanes;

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
        /// <summary>Does the fragment half switch keyholing off (<c>#define KEYHOLING 0</c>)? Its parts never dissolve.</summary>
        public bool NoKeyhole;
        /// <summary>The varyings a vertex half declares of its own, by name: the fragment half reads them as written.</summary>
        public readonly HashSet<string> Outputs = new(StringComparer.Ordinal);
        /// <summary>What the translation could only approximate, one clause each, for the log.</summary>
        public readonly List<string> Notes = new();
        public string? Refused;
    }

    /// <summary>Includes the content environment stands in for and the resolver therefore never follows: the engine's
    /// interface (<c>inc_common</c>, <c>inc_uniforms</c>) and every piece of the forward pipeline <c>inc_standard</c> pulls
    /// in, which Alloy runs itself.</summary>
    private static readonly string[] Dropped =
    [
        "inc_common", "inc_uniforms", "inc_target", "inc_lighting", "inc_material", "inc_keyhole", "inc_fog",
        "inc_transform", "inc_envmap", "inc_random", "inc_tonemap", "inc_debug", "inc_displacement", "inc_framebuffer",
    ];

    /// <summary>Include nesting and count caps. The engine has neither, and no cycle guard; these turn a cycle into a
    /// refusal instead of a hang.</summary>
    private const int MaxDepth = 8, MaxIncludes = 64;

    /// <summary>The most text a stage may resolve to with its includes, and the most one .shd file the chain hands back may
    /// hold. The engine has no cap; the scans here are not all linear in it, so a larger stage is refused rather than read.</summary>
    internal const int MaxStageChars = 1 << 19;

    /// <summary>The engine's 16-character resref field, which its include scanner caps the name at.</summary>
    private const int ResRefChars = 16;

    /// <summary>The content environment's self-illumination term: linear light a stage sets ahead of its
    /// <c>ApplyStandardShader()</c>, zeroed before the stage runs and added where the illumination map's is.</summary>
    internal const string SelfIllumName = "cxSelfIllum";

    /// <summary>The names a fragment half's <c>main</c> is split into, a sky fragment stage's renamed to, and a vertex half's renamed to.</summary>
    private const string PreFn = "CxContentMain", PostFn = "CxContentPost", SkyMainFn = "CxVanMain", SkyBodyFn = "CxSkyBody", VertexFn = "CxContentVertexMain";

    /// <summary>Material-term macros defined by <c>cx_vanenv_defs</c> ahead of the content region. Undefining them
    /// before a fragment stage lets <c>#ifndef MATERIAL_*_VALUE</c> guards override them before <c>inc_standard</c>,
    /// matching vanilla <c>inc_material</c>.</summary>
    private static readonly (string Macro, string Fallback)[] MaterialValueMacros =
    [
        ("MATERIAL_ROUGHNESS_VALUE", "fRoughness"),
        ("MATERIAL_SPECULARITY_VALUE", "fSpecularity"),
        ("MATERIAL_METALLICNESS_VALUE", "fMetallicness"),
        ("MATERIAL_SPECULAR_COLOR_VALUE", "SpecularColor"),
    ];

    /// <summary>One file-scope parameter variable emitted in place of a <c>#define</c> macro, so helper function
    /// parameters, locals, or struct fields sharing a uniform's name follow standard GLSL scoping instead of
    /// expanding into a syntax error.</summary>
    private readonly record struct ParamVar(string Type, string Name, string Expr);

    /// <summary>Translate content stage <paramref name="resref"/>, whose text and includes <paramref name="chain"/> reads
    /// off the resource chain. <paramref name="env"/> is the environment's text, <paramref name="vanillaDefs"/> the lit
    /// stage's own vanilla macros (a fragment half; empty for a vertex or sky one) and <paramref name="ahead"/> the program's
    /// text ahead of the region. A fragment half takes its vertex half's translation as <paramref name="vertex"/>.
    /// The translation reads text a server supplies, so anything it throws on that text is the stage's refusal: the
    /// region keeps its stub, and the client runs on.</summary>
    internal static Result Translate(string resref, bool fragment, Func<string, string?> chain, string env, string vanillaDefs,
                                     string ahead, int buildVersion, int buildRevision, Result? vertex = null, string partner = "",
                                     bool sky = false, bool modelView = false)
    {
        try
        {
            return TranslateText(resref, fragment, chain, env, vanillaDefs, ahead, buildVersion, buildRevision, vertex, partner, sky, modelView);
        }
        catch (Exception e)
        {
            return new Result { Refused = $"{resref}.shd did not translate ({e.GetType().Name}: {e.Message})" };
        }
    }

    private static Result TranslateText(string resref, bool fragment, Func<string, string?> chain, string env, string vanillaDefs,
                                        string ahead, int buildVersion, int buildRevision, Result? vertex, string partner, bool sky, bool modelView)
    {
        var r = new Result();
        string? stage = chain(resref);
        if (stage == null) { r.Refused = $"{resref}.shd is not in the resource chain"; return r; }
        int count = 0;
        string standard = fragment ? (sky ? AlloyRenderer.VanillaWholeFs : AlloyRenderer.ContentStandardFs) : AlloyRenderer.ContentStandardVs;
        string? text = Resolve(stage, chain, standard, new List<string> { resref.ToLowerInvariant() }, 0, ref count, out string? missing);
        if (text == null) { r.Refused = missing; return r; }
        if (text.Length > MaxStageChars)
        { r.Refused = $"{resref}.shd resolves to {text.Length} characters with its includes, over the {MaxStageChars} a stage may be"; return r; }
        text = StageBranch(VanillaShader.GlDepth(RustHost.P17AcStripDirectives(text)), fragment);
        string[] cx = DefinedCx(env + "\n" + (vanillaDefs.Length > 0 ? vanillaDefs : ahead));
        if (fragment) text = AlloyBranch(text, cx);
        // the stage's OWN text, the stand-in left out and its CX_ALLOY branch taken: what its facts are read off
        count = 0;
        string flat = StageBranch(RustHost.P17AcStripCommentsToSpace(Resolve(stage, chain, "", new List<string> { resref.ToLowerInvariant() },
                                                                             0, ref count, out _) ?? text), fragment);
        if (fragment) flat = AlloyBranch(flat, cx);
        RustP17AcStageFacts facts = RustHost.P17AcStageFacts(text, flat, fragment, sky);
        if (facts.HasMain == 0) { r.Refused = $"{resref}.shd has no void main() to run"; return r; }
        if (facts.PassBuiltins != 0)
        { r.Refused = $"{resref}.shd names gl_Layer or gl_ViewportIndex, which are the pass's to set"; return r; }
        r.ReadsPlt = facts.ReadsPlt != 0;
        r.ReadsLights = facts.ReadsLights != 0;
        if (fragment)
        {
            r.Cuts = facts.Cuts != 0;
            r.NoKeyhole = facts.NoKeyhole != 0;
            r.SelfIllum = facts.SelfIllum != 0;
            r.WritesDepth = facts.WritesDepth != 0;
        }

        var supplied = Supplied(env, vanillaDefs, ahead);
        var undef = new List<string>();
        if (vertex != null)
            foreach (string o in vertex.Outputs)
                if (supplied.Remove(o)) undef.Add(o);
        bool mainOut = fragment && sky && VanillaShader.HasMainOut(ahead);
        text = MainFn.Replace(text, $"void {(fragment ? (sky ? SkyBodyFn : PreFn) : VertexFn)}()");
        if (fragment) text = ToWorkingColour(text, mainOut ? VanillaShader.MainOut : null);
        if (fragment && !sky)
        {
            text = TexUnit0Read.Replace(text, "CxTexUnit0(");
            text = TexFbColorRead.Replace(text, "CxTexFBColor(");
            text = TexFbColorLodRead.Replace(text, "CxTexFBColorLod(");
            text = TexFbColorFetchRead.Replace(text, "CxTexFBColorFetch(");
            if (r.WritesDepth) text = FragDepthUse.Replace(text, "cxContentFragDepth");
        }
        text = VanillaShader.PltSchemeDecl.Replace(text, "");
        text = RustHost.P17AcIndexedRewrite(text, "PLTscheme", fragment ? "CxPltScheme(vDraw, " : "CxPltScheme(cxConDraw, ");
        text = BonesDecl.Replace(text, "");
        text = RustHost.P17AcIndexedRewrite(text, "m_bones", "CxConBoneAt(");
        var paramList = new List<Param>(vertex?.Params ?? []);
        var paramVars = new List<ParamVar>();
        var macros = new List<string>();
        var skyLanes = sky ? new HashSet<int>() : null;
        text = Declarations(text, fragment, supplied, vertex?.Outputs, OwnNames(resref, stage, partner, chain), paramList, paramVars, macros, r,
                            sky, mainOut, skyLanes);
        if (r.Refused != null) return r;
        r.Params = paramList.ToArray();
        if (fragment && !sky) text = SplitMain(text, r);
        if (r.Refused != null) return r;

        text = OwnCopies(text, ahead);
        var guards = Guard.Matches(text).Select(m => m.Groups[1].Value).ToHashSet(StringComparer.Ordinal);
        var own = VanillaShader.OwnDefine.Matches(text).Select(m => m.Groups[1].Value)
                               .Where(n => !guards.Contains(n)).Distinct().ToList();
        var ownSet = own.ToHashSet(StringComparer.Ordinal);
        if (ownSet.Count > 0)
            text = VanillaShader.OwnDefine.Replace(text, m => ownSet.Contains(m.Groups[1].Value) ? $"#undef {m.Groups[1].Value}\n{m.Value}" : m.Value);
        var fns = FnDef.Matches(Comments.Replace(text, " ")).Select(m => m.Groups[1].Value).Distinct().ToList();
        if (ahead.Length > 0)
        {
            // Suppress guarded stubs in env (e.g. ApplyTargetGroundHighlighting from cx_content_f) when an earlier
            // spliced region (such as a server inc_target.shd) already defined the function ahead of this region.
            // ApplyColorSpace/RevertColorSpace stay unguarded because cx_vanenv_f only supplies their vec3 overloads
            // while cx_conhelp adds the float/vec4 overloads.
            var seenFn = new HashSet<string>(fns, StringComparer.Ordinal);
            foreach (Match m in FnDef.Matches(Comments.Replace(ahead, " ")))
            {
                string f = m.Groups[1].Value;
                if (f is "ApplyColorSpace" or "RevertColorSpace") continue;
                if (env.Contains("CX_CON_HAS_" + f, StringComparison.Ordinal) && seenFn.Add(f)) fns.Add(f);
            }
        }
        var envDefs = VanillaShader.OwnDefine.Matches(env).Select(m => m.Groups[1].Value).Distinct().ToList();
        var sb = new StringBuilder(text.Length + env.Length + 2048);
        sb.Append(fragment ? "// ---- content stage " : "// ---- content vertex stage ").Append(resref).Append('\n');
        sb.Append("#define BUILD_VERSION ").Append(buildVersion).Append('\n');
        sb.Append("#define BUILD_REVISION ").Append(buildRevision).Append('\n');
        if (fragment && !sky)
            sb.Append("#define CX_CONTENT_SLOT_MASK (~31 | ").Append(facts.MapSlotBits).Append(")\n");
        foreach (string f in fns) sb.Append("#define CX_CON_HAS_").Append(f).Append('\n');
        sb.Append(env);
        if (!env.EndsWith('\n')) sb.Append('\n');
        if (skyLanes != null && skyLanes.Count > 0)
            foreach (int l in skyLanes.OrderBy(x => x))
                sb.Append("uniform vec4 cxSkyP").Append(l).Append(";\nuniform int cxSkyOn").Append(l).Append(";\n");
        if (fragment && !sky && r.WritesDepth)
            sb.Append("float cxContentFragDepth = -1.0;\n");
        foreach (string n in undef) sb.Append("#undef ").Append(n).Append('\n');
        if (fragment && !sky)
            foreach (var (m, _) in MaterialValueMacros) sb.Append("#undef ").Append(m).Append('\n');
        foreach (ParamVar pv in paramVars) sb.Append(pv.Type).Append(' ').Append(pv.Name).Append(";\n");
        sb.Append(text).Append('\n');
        bool hasParams = paramVars.Count > 0;
        if (hasParams)
        {
            sb.Append("void CxConInitParams()\n{\n");
            foreach (ParamVar pv in paramVars)
                sb.Append("    ").Append(pv.Name).Append(" = ").Append(pv.Expr).Append(";\n");
            sb.Append("}\n");
        }
        if (fragment)
        {
            if (sky) SkyWrapper(sb, hasParams);
            else FragmentWrapper(sb, r, hasParams);
        }
        else if (modelView)
        {
            sb.Append("void CxModelVertex() {\n");
            if (hasParams) sb.Append("    CxConInitParams();\n");
            sb.Append("    ").Append(VertexFn).Append("();\n}\n");
        }
        else VertexWrapper(sb, sky, hasParams);
        foreach (string n in own) sb.Append("#undef ").Append(n).Append('\n');
        foreach (string n in envDefs.Concat(macros).Concat(fns.Select(f => "CX_CON_HAS_" + f)))
            sb.Append("#undef ").Append(n).Append('\n');
        sb.Append("#undef BUILD_VERSION\n#undef BUILD_REVISION\n");
        if (fragment && !sky)
        {
            foreach (var (m, _) in MaterialValueMacros) sb.Append("#undef ").Append(m).Append('\n');
            sb.Append(vanillaDefs);
            if (!vanillaDefs.EndsWith('\n')) sb.Append('\n');
            sb.Append("#define CX_CONTENT_PROGRAM 1\n");
            if (r.Cuts || r.SetsAlpha) sb.Append("#define CX_CONTENT_OWN_ALPHA 1\n");
            if (r.Post) sb.Append("#define CX_CONTENT_POST 1\n");
            if (r.AlphaPost) sb.Append("#define CX_CONTENT_ALPHA_POST 1\n");
            if (r.UnlitPost) sb.Append("#define CX_CONTENT_UNLIT_POST 1\n");
            if (facts.EnvStage != 0) sb.Append("#define CX_CONTENT_ENVMAP 1\n");
            if (r.SelfIllum) sb.Append("#define CX_CONTENT_SELFILLUM 1\n");
            if (r.WritesDepth) sb.Append("#define CX_CONTENT_FRAGDEPTH 1\n");
            sb.Append("bool CxHostSurface(int feat)\n{\n")
              .Append("    if (feat < CX_FEAT_CONTENT0) return false;\n")
              .Append("    CxContentBody();\n")
              .Append("    return true;\n}\n");
        }
        r.Host = sb.ToString();
        return r;
    }

    /// <summary>The sky fragment stage wrapper: initializes parameter variables before invoking the stage's body.</summary>
    private static void SkyWrapper(StringBuilder sb, bool hasParams)
    {
        sb.Append("void ").Append(SkyMainFn).Append("()\n{\n");
        if (hasParams) sb.Append("    CxConInitParams();\n");
        sb.Append("    ").Append(SkyBodyFn).Append("();\n}\n");
    }

    /// <summary>The fragment half's wrappers: the surface body (the stage up to its <c>ApplyStandardShader()</c>, with the
    /// material globals read back) and, for a stage that edits the lit colour, the post body over that colour.</summary>
    private static void FragmentWrapper(StringBuilder sb, Result r, bool hasParams)
    {
        foreach (var (m, fallback) in MaterialValueMacros)
            sb.Append("#ifndef ").Append(m).Append("\n#define ").Append(m).Append(' ').Append(fallback).Append("\n#endif\n");
        sb.Append("void CxContentBody()\n{\n")
          .Append("    cxConUV = CxHostUV;\n")
          .Append("    cxConRow = CxContentRow(vDraw);\n");
        if (hasParams) sb.Append("    CxConInitParams();\n");
        if (r.WritesDepth) sb.Append("    cxContentFragDepth = -1.0;\n");
        if (r.ReadsLights) sb.Append("    CxConFillLights();\n");
        if (r.SelfIllum) sb.Append("    ").Append(SelfIllumName).Append(" = vec3(0.0);\n");
        sb.Append("    fEnvMapLevel = CxHostMat.z;\n")
          .Append("    fOcclusion = 1.0;\n")
          .Append("    mat3 cxConViewR = mat3(m_view);\n")
          .Append("    vFragmentNormal = cxConViewR * vFragmentNormal;\n")
          .Append("    vSurfaceNormal = cxConViewR * vSurfaceNormal;\n")
          .Append("    vViewToSurface_n = cxConViewR * vViewToSurface_n;\n")
          .Append("    ").Append(PreFn).Append("();\n")
          .Append("    mat3 cxConViewInvR = mat3(m_view_inv);\n")
          .Append("    vFragmentNormal = cxConViewInvR * vFragmentNormal;\n")
          .Append("    vSurfaceNormal = cxConViewInvR * vSurfaceNormal;\n")
          .Append("    vViewToSurface_n = cxConViewInvR * vViewToSurface_n;\n")
          .Append("    fSpecularity = MATERIAL_SPECULARITY_VALUE;\n")
          .Append("    fRoughness = MATERIAL_ROUGHNESS_VALUE;\n")
          .Append("    fMetallicness = MATERIAL_METALLICNESS_VALUE;\n")
          .Append("    SpecularColor = MATERIAL_SPECULAR_COLOR_VALUE;\n}\n");
        if (!r.Post) return;
        // the engine hands the post body the colour ApplyStandardShader leaves: display space, and back again
        sb.Append("vec4 CxHostPost(vec4 c)\n{\n")
          .Append("    FragmentColor = vec4(RevertColorSpace(c.rgb), c.a);\n")
          .Append("    mat3 cxConViewR = mat3(m_view);\n")
          .Append("    vFragmentNormal = cxConViewR * vFragmentNormal;\n")
          .Append("    vSurfaceNormal = cxConViewR * vSurfaceNormal;\n")
          .Append("    vViewToSurface_n = cxConViewR * vViewToSurface_n;\n")
          .Append("    ").Append(PostFn).Append("();\n")
          .Append("    mat3 cxConViewInvR = mat3(m_view_inv);\n")
          .Append("    vFragmentNormal = cxConViewInvR * vFragmentNormal;\n")
          .Append("    vSurfaceNormal = cxConViewInvR * vSurfaceNormal;\n")
          .Append("    vViewToSurface_n = cxConViewInvR * vViewToSurface_n;\n")
          .Append("    return vec4(ApplyColorSpace(FragmentColor.rgb), FragmentColor.a);\n}\n");
    }

    /// <summary>The vertex half's wrapper: the stock outputs seeded from Alloy's own in view space (or camera-centred
    /// world space for sky stages, captures, and shadow casters) and OpenGL clip z, the stage run, and what it left
    /// converted back into Alloy's world varyings and reversed-Z clip space.</summary>
    private static void VertexWrapper(StringBuilder sb, bool sky, bool hasParams)
    {
        sb.Append("bool CxHostVertex(CxDraw d, int id, int bb)\n{\n")
          .Append("    cxConD = d;\n    cxConDraw = id;\n    cxConBone = bb;\n    cxConRow = CxContentRow(id);\n");
        if (hasParams) sb.Append("    CxConInitParams();\n");
        if (sky)
            sb.Append("    cxConV = CxConView(-uEyePos);\n    cxConVInv = CxConView(uEyePos);\n");
        else
            sb.Append("#if defined(CX_CAST) || defined(CX_CAST_LAYER)\n")
              .Append("    cxConV = CxConView(-uEyePos);\n    cxConVInv = CxConView(uEyePos);\n")
              .Append("#else\n")
              .Append("    cxConV = uCapture == 0 ? uEngView : CxConView(-uEyePos);\n")
              .Append("    cxConVInv = uCapture == 0 ? uEngViewInv : CxConView(uEyePos);\n")
              .Append("#endif\n");
        sb.Append("    cxConVpGl = CxConUnfoldVp(cxVP);\n")
          .Append("    cxConMv = cxConV * d.model;\n")
          .Append("    cxConMvp = cxConVpGl * d.model;\n")
          .Append("    cxConProj = cxConVpGl * cxConVInv;\n")
          .Append("    vPosView = (cxConV * vec4(vWorld, 1.0)).xyz;\n    vPosWorld = vWorld;\n")
          .Append("    vVertexNormal = mat3(cxConV) * vNrm;\n    vVertexTangent = mat3(cxConV) * cxTanW;\n    fTextureHandedness = aTangent.w;\n")
          .Append("    vVertexTexCoords = vUV;\n")
          .Append("#if !defined(CX_CAST) && !defined(CX_CAST_LAYER)\n")
          .Append("    float cxZBefore = gl_Position.z, cxWBefore = gl_Position.w;\n")
          .Append("    float cxGlZ = cxWBefore - 2.0 * cxZBefore;\n")
          .Append("    gl_Position.z = cxGlZ;\n")
          .Append("#endif\n")
          .Append("    ").Append(VertexFn).Append("();\n")
          .Append("#if !defined(CX_CAST) && !defined(CX_CAST_LAYER)\n")
          .Append("    if (gl_Position.z != cxGlZ || gl_Position.w != cxWBefore)\n")
          .Append("        gl_Position.z = 0.5 * (gl_Position.w - gl_Position.z);\n")
          .Append("    else\n")
          .Append("        gl_Position.z = cxZBefore;\n")
          .Append("#endif\n")
          .Append("    vWorld = (cxConVInv * vec4(vPosView, 1.0)).xyz;\n")
          .Append("    vNrm = mat3(cxConVInv) * vVertexNormal;\n")
          .Append("    vec3 tanW = mat3(cxConVInv) * vVertexTangent;\n")
          .Append("    vec3 b = cross(vNrm, tanW) * fTextureHandedness;\n")
          .Append("    vTan = vec4(d.rot.x * tanW - d.rot.y * b, fTextureHandedness);\n")
          .Append("    vUV = vVertexTexCoords;\n")
          .Append("    vDepth = gl_Position.w;\n")
          .Append("    return true;\n}\n");
    }

    /// <summary>The environment libraries' resrefs, bracketed in the region so a hak's <c>cx_content_f.shd</c>,
    /// <c>cx_content_v.shd</c> or <c>cx_skyenv_f.shd</c> replaces one like any other Alloy library.</summary>
    internal const string EnvFsResref = "cx_content_f", EnvVsResref = "cx_content_v", EnvSkyFsResref = "cx_skyenv_f";

    /// <summary>The last translation of each half this module, by its region's key: what its program's lanes, prepass
    /// routing and log line come from. One owner, replaced whole on a module change.</summary>
    private sealed class RegionState
    {
        public readonly Dictionary<string, Result> Last = new(StringComparer.OrdinalIgnoreCase);
    }

    private static RegionState _regions = new();

    /// <summary>A region's key: the half and both resrefs, as the region marker names them.</summary>
    internal static string Key(bool fragment, string vs, string fs) => (fragment ? "fs " : "vs ") + vs + " " + fs;

    /// <summary>A sky region's key: the half and both resrefs (<c>vs</c> empty for stock).</summary>
    internal static string SkyKey(bool fragment, string vs, string fs) => (fragment ? "sky fs " : "sky vs ") + vs + " " + fs;

    /// <summary>The <c>$VANILLA-CONTENT</c> region's body for <paramref name="fs"/> (or, <paramref name="fragment"/>
    /// false, <c>$VANILLA-CONTENT-VS</c>'s for <paramref name="vs"/>), from inside <see cref="VanillaShader.Splice"/>: an
    /// include an earlier region of the same program spliced resolves to nothing. Null when the stage is refused (the
    /// stub stays). <paramref name="ahead"/> is the program's text before the region.</summary>
    internal static string? Region(bool fragment, string vs, string fs, CX.Framework.ExtenderLog? log, string what,
                                   List<string> seen, string ahead)
    {
        (int v, int rev) = Build();
        Func<string, string?> chain = n => seen.Exists(s => s.Equals(n, StringComparison.OrdinalIgnoreCase)) ? "" : VanillaShader.ChainText(n);
        Result? vertex = fragment && vs.Length > 0 ? VertexHalf(vs, log, v, rev) : null;
        string resref = fragment ? fs : vs;
        Result r = Translate(resref, fragment, chain, Env(fragment, log), fragment ? AlloyRenderer.VanillaEnvDefs : "",
                             ahead, v, rev, vertex is { Refused: null } ? vertex : null, fragment ? vs : fs);
        _regions.Last[Key(fragment, vs, fs)] = r;
        if (r.Refused != null)
        {
            log?.Info($"{what}: {resref}.shd cannot run under Alloy -- {r.Refused}");
            return null;
        }
        return r.Host;
    }

    /// <summary>The <c>$VANILLA-SKY</c> / <c>$VANILLA-SKY-VS</c> region's body for a sky pair, translated whole in the
    /// sky environment (<see cref="SkyEnv"/>) and ahead of <paramref name="ahead"/>.</summary>
    internal static string? SkyRegion(bool fragment, string vs, string fs, CX.Framework.ExtenderLog? log, string what,
                                      List<string> seen, string ahead)
    {
        (int v, int rev) = Build();
        Func<string, string?> chain = n => seen.Exists(s => s.Equals(n, StringComparison.OrdinalIgnoreCase)) ? "" : VanillaShader.ChainText(n);
        Result? vertex = fragment && vs.Length > 0 ? VertexHalf(vs, log, v, rev, fs, sky: true) : null;
        string resref = fragment ? fs : vs;
        Result r = Translate(resref, fragment, chain, SkyEnv(fragment, log), "", ahead, v, rev,
                             vertex is { Refused: null } ? vertex : null, fragment ? vs : fs, sky: true);
        _regions.Last[SkyKey(fragment, vs, fs)] = r;
        if (r.Refused != null)
        {
            log?.Info($"{what}: {resref}.shd cannot run under Alloy -- {r.Refused}");
            return null;
        }
        return r.Host;
    }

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
        return Translate(fs, true, chain, Env(true, log), AlloyRenderer.VanillaEnvDefs, ahead, v, rev, modelVertex ?? new Result { Params = lanes }, vs);
    }

    /// <summary>What a function the stage defines is renamed to when the program already defines one by its name ahead
    /// of the region -- a monolithic fork's own copy of an <c>inc_common</c> helper. The stage keeps its own.</summary>
    internal const string OwnPrefix = "CxConOwn_";

    /// <summary><paramref name="text"/> with every function it defines that <paramref name="ahead"/> defines too renamed
    /// under <see cref="OwnPrefix"/>, calls and all: the stage's calls reach its own copy, the program's code its own.
    /// ponytail: by name, so a stage adding one overload while calling the program's others loses those; rename per
    /// signature if content ever does that.</summary>
    private static string OwnCopies(string text, string ahead) => RustHost.P17AcOwnCopies(text, ahead);

    /// <summary>A vertex half as its own region translates it, for its fragment half's lanes and varyings: against the
    /// lit vertex stage's text ahead of the region, as its own build sees it, since that decides the declarations it drops.</summary>
    private static Result VertexHalf(string vs, CX.Framework.ExtenderLog? log, int v, int rev, string partner = "", bool sky = false)
    {
        string lit = AlloyRenderer.OwnedLitVs;
        int at = lit.IndexOf(ShaderSource.LibMark + ContentPrograms.VsLib + "\n", StringComparison.Ordinal);
        return Translate(vs, false, VanillaShader.ChainText, Env(false, log), "", at < 0 ? lit : lit[..at], v, rev, partner: partner, sky: sky);
    }

    /// <summary>The environment text for a half, bracketed so a content override of it swaps in.</summary>
    private static string Env(bool fragment, CX.Framework.ExtenderLog? log)
    {
        string resref = fragment ? EnvFsResref : EnvVsResref;
        return ShaderSource.Content(ShaderSource.LibMark + resref + "\n" + (fragment ? AlloyRenderer.ContentEnvFs : AlloyRenderer.ContentEnvVs)
                                    + ShaderSource.EndMark + resref + "\n", log);
    }

    /// <summary>The environment text for a sky half, bracketed so a content override of <c>cx_skyenv_f</c> swaps in.</summary>
    private static string SkyEnv(bool fragment, CX.Framework.ExtenderLog? log)
        => fragment
         ? ShaderSource.Content(ShaderSource.LibMark + EnvSkyFsResref + "\n" + AlloyRenderer.SkyEnvFs + ShaderSource.EndMark + EnvSkyFsResref + "\n", log)
         : Env(false, log);

    /// <summary>The last translation of a pair's half this module, or null before its first build.</summary>
    internal static Result? Last(bool fragment, string vs, string fs)
        => _regions.Last.TryGetValue(Key(fragment, vs, fs), out Result? r) ? r : null;

    /// <summary>The last translation of a sky pair's half this module, or null before its first build.</summary>
    internal static Result? LastSky(bool fragment, string vs, string fs)
        => _regions.Last.TryGetValue(SkyKey(fragment, vs, fs), out Result? r) ? r : null;

    /// <summary>A module change: the next build reads the new module's files.</summary>
    internal static void Forget() => _regions = new RegionState();

    /// <summary>The running client's <c>BUILD_VERSION</c> and <c>BUILD_REVISION</c> as the engine prologue states them,
    /// off the build file's name (<c>8193.37-17</c>); the build CX is pinned to.</summary>
    private static (int Version, int Revision) Build()
        => RustHost.P17AcParseBuildVersion(CX.Framework.ClientBuilds.Current?.Name ?? "");
}
