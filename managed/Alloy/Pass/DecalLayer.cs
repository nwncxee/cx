using System.Numerics;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>Deferred ground decals: ahead of the opaque pass every ground decal lying on the prepassed surface
/// over-blends its albedo into a screen layer, and each surface drawn under the nearest decal (ground, cutout, wash
/// interior) folds that layer into its albedo, so surface and decal are lit once. A decal its content pair's own body
/// draws brings its normal and material too, onto ground a content pair draws; any other takes the surface's. The rest stays in the blended pass:
/// <c>cx_ownlit_head</c>'s <c>CxDecalOn</c> splits every decal fragment between the two on the same inputs.</summary>
internal static unsafe partial class DecalLayer
{
    /// <summary>Image units the lit stage reads the layer, its surface depth and its content pairs' normal and
    /// material on (<c>cx_ownlit_head</c>).</summary>
    internal const uint ImgLayer = 6, ImgSurf = 7, ImgNrm = 4, ImgPbr = 5;

    /// <summary>What <see cref="Issue"/> does with a lit program's <c>uDecal</c> right now.</summary>
    internal const int ModeNone = 0, ModeFold = 1, ModeSkip = 2, ModeWrite = 3, ModeFoldOwn = 4,
                       ModeSpill = 5, ModeFoldSpill = 6;

    /// <summary>Everything the GL context owns, plus the frame's latches and the period's counters, in one
    /// object: context loss replaces it, keeping only the log.</summary>
    private sealed class DecalState
    {
        public ExtenderLog? Log;
        public bool Failed;
        /// <summary>The projection's M33 and M43, which turn a window depth back into a view depth.</summary>
        public float Z0, Z1;
        public long Frames, Groups;
        /// <summary>Recipes already named by <see cref="NoteRefused"/>, so each is logged once.</summary>
        public readonly int[] Refused = new int[RefusedMax];
        public int RefusedN;
    }

    /// <summary>The decal depth a pixel no decal reached clears to: farther than any surface, so none folds there.</summary>
    internal const float NoDecal = 1e30f;

    /// <summary>Flat see-through sheets <see cref="NoteRefused"/> names per session.</summary>
    private const int RefusedMax = 64;

    private static DecalState _s = new();

    internal static float Z0 => _s.Z0;
    internal static float Z1 => _s.Z1;

    internal static void Attach(ExtenderLog log) => _s.Log = log;

    /// <summary>The terms <see cref="Z0"/> and <see cref="Z1"/> carry, published for the Vulkan frame, whose decal
    /// pass is its own and never reaches <see cref="Run"/>.</summary>
    internal static void SetCamera(in Matrix4x4 proj) { _s.Z0 = proj.M33; _s.Z1 = proj.M43; }

    /// <summary>Context loss: the names went with it.</summary>
    internal static void Forget() => _s = new DecalState { Log = _s.Log };

    internal static void NoteRefused(int recipe, AlloyClass cls, string why)
    {
        var s = _s;
        if (s.RefusedN >= RefusedMax) return;
        for (int k = 0; k < s.RefusedN; k++) if (s.Refused[k] == recipe) return;
        s.Refused[s.RefusedN++] = recipe;
        s.Log?.Info($"[decals] flat sheet '{Db.DrawRecipe.Model(recipe)?.Name}' (tex '{Db.DrawRecipe.TexName(recipe, 0)}') "
                  + $"draws as a {cls.ToString().ToLowerInvariant()} wash, not a ground decal: {why}");
    }

    internal static string Stats(int frames)
    {
        var s = _s;
        long f = s.Frames, g = s.Groups;
        s.Frames = 0; s.Groups = 0;
        return s.Failed ? "decals STOOD DOWN" : f == 0 ? "decals idle"
             : $"decals {(float)g / f:F1} batches/frame folded on {(float)f / System.Math.Max(frames, 1) * 100f:F0}% of frames";
    }

    /// <summary>Off-device: the C# image units are the ones the lit stage declares, and the stage's writer and its
    /// blended-pass drop ask the same <c>CxDecalOn</c>. Oracle: the embedded GLSL text.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "DecalLayer.SelfCheck");
        string head = AlloyRenderer.OwnedLitFsHead, synth = ShaderSource.Get("cx_ownlit_synth.glsl");
        check.Expect(head.Contains($"layout(rgba16f, binding = {ImgLayer}) readonly uniform image2D uDecalLayer;"),
          "the albedo layer's image unit is the one cx_ownlit_head declares");
        check.Expect(head.Contains($"layout(rg32f, binding = {ImgSurf}) readonly uniform image2D uDecalSurf;"),
          "the surface depth's image unit is the one cx_ownlit_head declares");
        check.Expect(head.Contains($"layout(rgba16f, binding = {ImgNrm}) readonly uniform image2D uDecalNrm;")
          && head.Contains($"layout(rgba8, binding = {ImgPbr}) readonly uniform image2D uDecalPbr;"),
          "the decals' normal and material image units are the ones cx_ownlit_head declares");
        check.Expect(synth.Contains("oDecalSurf = vec2(z, vDepth);")
          && synth.Contains("vec2 ds = imageLoad(uDecalSurf, dp).rg;")
          && synth.Contains("CxDecalOn(gl_FragCoord.z, ds.g, dip, above)")
          && synth.Contains("uDecal == 2 && CxDecalOn(imageLoad(uDecalSurf, ivec2(gl_FragCoord.xy)).r, vDepth, "),
          "the writer stores (prepass depth, decal depth); the blended skip reads the first and a folding surface the second");
        check.Expect(synth.Contains("!CxDecalOn(z, vDepth, CX_DECAL_DIP, d.emi.w > 0.5 ? CX_DECAL_TILE_M : CX_DECAL_TOL_M)) discard;")
          && synth.Contains("uDecal == 2 && CxDecalOn(imageLoad(uDecalSurf, ivec2(gl_FragCoord.xy)).r, vDepth, CX_DECAL_DIP, d.emi.w > 0.5 ? CX_DECAL_TILE_M : CX_DECAL_TOL_M)) discard;"),
          "the writer and the blended pass split decal fragments on the same test");
        check.Expect(synth.Contains($"uDecal != {ModeFold} && uDecal != {ModeFoldOwn} && uDecal != {ModeFoldSpill}") && synth.Contains($"uDecal == {ModeSkip}")
          && synth.Contains($"(uDecal == {ModeFoldOwn} || uDecal == {ModeFoldSpill}) && cxDecalCover > 0.0")
          && synth.Contains("(int(abs(d.feat.w)) & 64) != 0")
          && synth.Contains("dp = CxSpillPixelD(sunk, du1, du2, dDepth, surfZ);")
          && synth.Contains("CxDecalOnView(surfZ, ds.g, dip, above)")
          && !synth.Contains("#ifdef CX_CONTENT_PROGRAM\n/// CX-273: where a decal wrote")
          && ShaderSource.Get("cx_spill_lit.glsl").Contains($"uDecal >= {ModeSpill}"),
          "the fold, skip, wall-decal bit, parallax lookup/depth test and stock material fold modes match the stage");
        check.Expect(ShaderSource.Get("cx_ownlit_v.glsl").Contains("invariant gl_Position;")
          && synth.Contains("|| CxSolidCut(coverage, alpha);"),
          "a split wash's interior and edge draws lay one depth, so GL_LESS drops exactly what the interior drew");
        check.Expect(synth.IndexOf("earlyA = CxLodAlpha(texture(uTex, vUV, uLodBias).a);") is > 0 and var early
          && early < synth.IndexOf("CxSunShadow(") && early < synth.IndexOf("uNrmTex, uv, tapDx, tapDy).rg")
          && synth.Contains("if (CxCoverCut(coverage, d.rot.w)) discard;"),
          "a plain-diffuse texel a pass discards on coverage never pays for the normal map or the sun's shadow taps");
        check.Expect(synth.IndexOf("if (earlyA >= 0.0) texel.a = earlyA;") is > 0 and var reuse
          && reuse > synth.IndexOf("vec4 texel = ") && reuse < synth.IndexOf("float coverage = "),
          "the full cut tests the alpha sampled before the early discard, the one the depth prepass tested");
        check.Expect(synth.Contains("earlyA = CxLodAlpha(texture(uTex, vUV, uLodBias).a);\n#if !defined(CX_CONTENT_OWN_ALPHA) && !defined(CX_CONTENT_ENVMAP)\n"),
          "a content stage's program takes that sample too: its cut must test the alpha its depth prepass tested");
        // D32F reversed-Z decal height tolerance: tight enough that a 1 cm rug above a ground decal never folds
        // the lower decal at gameplay distances, while still well above D32F ULP + large-coordinate rounding.
        // Tileset ground alone takes the wider dip and slope-bridge cap: its own road and splotch sheets lie
        // millimetres under it in places and bridge opposite quad diagonals up to ~0.46 m above it on slopes.
        const float tolM = 0.1f, tileM = 0.5f, tol = 5e-5f, dip = 0.001f;
        check.Expect(head.Contains("const float CX_DECAL_TOL_M = 0.1, CX_DECAL_TILE_M = 0.5, CX_DECAL_TOL = 5e-5;"),
          "cx_ownlit_head declares the D32F-tight CX_DECAL_TOL (5e-5), non-tile CX_DECAL_TOL_M (0.1) and tileset CX_DECAL_TILE_M (0.5)");
        check.Expect(head.Contains("const float CX_DECAL_DIP = 0.001;")
          && head.Contains("return h > -max(dip, CX_DECAL_TOL) * s && h < above + eps;"),
          "cx_ownlit_head declares the dip a decal may lie under tileset ground, and CxDecalOn enforces both bounds");
        check.Expect(synth.Contains("bool tileSurf = own > 0.5;")
          && synth.Contains("float dip = tileSurf ? CX_DECAL_DIP : CX_DECAL_TOL;")
          && synth.Contains("float above = tileSurf ? CX_DECAL_TILE_M : CX_DECAL_TOL_M;")
          && synth.Contains("CxDecalOn(gl_FragCoord.z, ds.g, dip, above)")
          && synth.Contains("CxDecalOnView(surfZ, ds.g, dip, above)"),
          "only a tileset's own surface (emi.w = 1) folds a dipping or slope-bridging decal; an object or a creature keeps tight bounds");
        static bool EvalDecalOn(float s, float h, float under, float above)
        {
            float eps = tol * s;
            return h > -System.MathF.Max(under, tol) * s && h < above + eps;
        }
        check.Expect(!EvalDecalOn(10f, -0.01f, tol, tolM) && !EvalDecalOn(15f, -0.01f, tol, tolM) && !EvalDecalOn(50f, -0.01f, tol, tolM) && !EvalDecalOn(100f, -0.01f, tol, tolM),
          "a 1 cm rug standing over a ground decal never folds the lower decal from 10 m through 100 m");
        check.Expect(EvalDecalOn(3f, -3e-5f, tol, tolM) && EvalDecalOn(10f, -3e-5f, tol, tolM) && EvalDecalOn(10f, 0.05f, tol, tolM) && !EvalDecalOn(10f, 0.15f, tol, tolM),
          "coplanar decals within D32F/large-coord rounding and decals <= 0.1 m above fold cleanly, while higher sheets do not");
        // The oracle is content: a rural tileset's road sheet measured 5.8 mm under its own tile's ground mesh,
        // and up to 16 cm / 46 cm above sloped terrain where road and ground quad diagonals cross (ttr01_h07_01).
        check.Expect(EvalDecalOn(10f, -0.0058f, dip, tileM) && EvalDecalOn(25f, -0.0058f, dip, tileM) && !EvalDecalOn(10f, -0.0058f, tol, tolM),
          "a road sheet dipping 5.8 mm under its tile's ground folds into it at play distances, which the tight tolerance alone refuses");
        check.Expect(EvalDecalOn(15f, -0.01f, dip, tileM) && !EvalDecalOn(15f, -0.01f, 0f, tolM),
          "the writer keeps a decal 1 cm under the prepassed surface for the surface to judge, and a surface asking for no dip still gets CX_DECAL_TOL");
        check.Expect(EvalDecalOn(10f, 0.16f, dip, tileM) && EvalDecalOn(10f, 0.46f, dip, tileM)
          && !EvalDecalOn(10f, 0.16f, tol, tolM) && !EvalDecalOn(10f, 1.38f, dip, tileM),
          "sloped tileset road sheets bridging up to 0.46 m fold into tileset ground, while objects stay at 0.1 m and high grates/overhangs stay out");
        log.Info(check.Ok ? "DecalLayer.SelfCheck: passed" : "DecalLayer.SelfCheck: FAILED");
    }
}
