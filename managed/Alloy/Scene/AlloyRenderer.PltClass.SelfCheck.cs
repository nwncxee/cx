using System;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Off-device: a palette part with no env map blends where it wears a graded row and cuts where it does
    /// not, and the split it then takes keeps its depth. Oracle: hand-written rows -- the cloth ramp of
    /// <c>pal_cloth01</c> row 44 (alpha 255 down to 112) and row 61 (alpha 0 throughout) -- and hand-written masks.</summary>
    private static bool GradedPltSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AlloyRenderer.GradedPltSelfCheck");
        byte[] Row(params byte[] alphas)
        {
            var rgba = new byte[alphas.Length * sizeof(uint)];
            Span<uint> px = MemoryMarshal.Cast<byte, uint>(rgba.AsSpan());
            for (int i = 0; i < alphas.Length; i++) px[i] = (uint)alphas[i] << 24;
            return rgba;
        }
        check.Expect(PltPalettes.GradedRow(Row(255, 200, 112)), "the cloth ramp 255..112 is not graded");
        check.Expect(!PltPalettes.GradedRow(Row(0, 0, 0)), "row 61, alpha 0 throughout, is graded");
        check.Expect(!PltPalettes.GradedRow(Row(255, 255, 255)), "a solid row is graded");
        check.Expect(!PltPalettes.GradedRow(Row(255, 51, 0)), "a row whose shades are solid or cut at 0.2 is graded");
        check.Expect(PltPalettes.GradedRow(Row(255, 52)) && PltPalettes.GradedRow(Row(252)),
                     "an alpha the 0.2 cut keeps and the 0.99 solid test does not, 52 or 252, is not graded");
        check.Expect(!PltPalettes.GradedRow(Row(253)), "an alpha the split draws solid, 253, is graded");

        check.Expect(PltImage.LayerMask([9, 0, 9, 4, 9, 4]) == 0b10001, "pairs on layers 0 and 4 do not mask 0b10001");
        check.Expect(PltImage.LayerMask([9, 12, 9, 9]) == 1 << 9, "layer 12, past the ten the engine colours, is masked");

        ushort[] rows = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9];
        bool[] graded = new bool[10];
        graded[4] = true;
        check.Expect(WearsGraded(1 << 4, rows, graded), "a PLT wearing a graded row on its layer 4 does not blend");
        check.Expect(!WearsGraded(0b1111, rows, graded), "a PLT whose layers 0..3 are solid blends for a layer it never uses");
        check.Expect(WearsGraded(0, rows, graded), "a PLT not decoded yet does not ask every layer");
        ushort[] far = [0, 0, 0, 0, 900, 0, 0, 0, 0, 0];
        check.Expect(!WearsGraded(1 << 4, far, graded), "a row past the graded table reads past it");

        const byte O = (byte)AlloyClass.Opaque, C = (byte)AlloyClass.Cutout, B = (byte)AlloyClass.Blended, A = (byte)AlloyClass.Additive;
        check.Expect(PltClass(O, plt: true, envMapped: false, graded: true) == B, "a cloak in a graded colour is not blended");
        check.Expect(PltClass(O, plt: true, envMapped: false, graded: false) == C, "a cloak in a solid colour is not a cutout");
        check.Expect(PltClass(O, plt: true, envMapped: true, graded: true) == O, "an env-mapped PLT, whose alpha is reflectivity, is not opaque");
        check.Expect(PltClass(O, plt: false, envMapped: false, graded: true) == O, "a plain texture is not opaque");
        check.Expect(PltClass(A, plt: true, envMapped: false, graded: true) == A, "an additive recipe lost its class");

        check.Expect(!WashPulls(WashBody) && WashSplits(WashBody), "a blended body is pulled toward the eye, or does not split");
        check.Expect(WashPulls(WashWhole) && WashPulls(WashSplit) && !WashPulls(0), "a wash stopped pulling, or a body started");
        check.Expect(BodySplits(plt: false, softAlpha: true, env: false, altersAlpha: false), "a soft-alpha leaf blends whole, its solid texels lit forward");
        check.Expect(BodySplits(plt: true, softAlpha: false, env: false, altersAlpha: false), "a cloak in a graded colour does not split");
        check.Expect(BodySplits(plt: true, softAlpha: false, env: false, altersAlpha: true), "an alpha-altering content stage stopped a graded cloak splitting");
        check.Expect(!BodySplits(plt: false, softAlpha: false, env: false, altersAlpha: false), "a body with neither a palette nor soft alpha splits");
        check.Expect(!BodySplits(plt: true, softAlpha: true, env: true, altersAlpha: false), "an env-mapped body, whose alpha is reflectivity, splits");
        check.Expect(!BodySplits(plt: false, softAlpha: true, env: false, altersAlpha: true), "a soft texture under an alpha-altering content stage splits");
        check.Expect(WashSplits(WashSplit) && !WashSplits(WashWhole) && !WashSplits(0), "a split wash stopped splitting, or a whole one started");

        const int SA = Issue.AuroraSrcAlpha, ISA = Issue.AuroraOneMinusSrcAlpha;
        const byte BL = (byte)AlloyClass.Blended;
        check.Expect(BodyPrepasses(BL, WashBody, altersAlpha: false, SA, ISA), "a blended leaf or non-alpha-altering content body's solid interior is not laid in the depth prepass");
        check.Expect(BodyPrepasses(BL, 0, altersAlpha: false, SA, ISA, twin: true), "a deferred-twin content batch's solid interior is not laid in the depth prepass");
        check.Expect(!BodyPrepasses(BL, WashSplit, altersAlpha: false, SA, ISA), "a pulled split wash lays an unpulled depth its rest blends behind");
        check.Expect(!BodyPrepasses(BL, WashBody, altersAlpha: true, SA, ISA), "an alpha-altering content pair's body is laid by the plain depth program");
        check.Expect(!BodyPrepasses(BL, WashBody, altersAlpha: false, SA, Issue.AuroraOne), "an additive body is laid in the depth prepass");
        check.Expect(!BodyPrepasses(BL, 0, altersAlpha: false, SA, ISA), "a blended part that does not split is laid in the depth prepass");
        check.Expect(!BodyPrepasses((byte)AlloyClass.Cutout, WashBody, altersAlpha: false, SA, ISA), "a cutout batch still holding a body wash is laid at the solid cut, holing its soft texels");
        // World passes keep deferred-capable custom shaders deferred (except blended alpha-altering fringes like
        // fs_plt_hair), while forward-only pairs (no deferred twin, e.g. Risenholm vsworn/fsworn/fsplt) run through
        // lean ContentVariant.Forward on opaque/cutout passes with G-buffer writes masked off.
        check.Expect(Issue.WorldContentVariant(deferred: true, hostedDeferred: true) == ContentVariant.Deferred,
                     "a deferred G-buffer pass with a deferred-capable content pair did not pick ContentVariant.Deferred");
        check.Expect(Issue.WorldContentVariant(deferred: true, hostedDeferred: true, opaqueForward: true, forwardOnly: false) == ContentVariant.Deferred,
                     "a deferred-capable pair must pick ContentVariant.Deferred, never Forward, in the G-buffer pass");
        check.Expect(Issue.WorldContentVariant(deferred: true, hostedDeferred: false, opaqueForward: true, forwardOnly: true) == ContentVariant.Forward,
                     "an opaque/cutout forward-only custom shader (e.g. Risenholm fsworn/fsplt) did not pick lean ContentVariant.Forward in the G-buffer pass");
        check.Expect(Issue.WorldContentVariant(deferred: false, hostedDeferred: false, opaqueForward: true, forwardOnly: true) == ContentVariant.Forward,
                     "an opaque/cutout forward-only custom shader did not pick lean ContentVariant.Forward on non-deferred passes (cover / viz / light.deferred 0)");
        check.Expect(Issue.WorldContentVariant(deferred: false, hostedDeferred: true, altersAlpha: true, opaqueForward: true, coveragePass: true) == ContentVariant.Forward
                     && Issue.WorldContentVariant(deferred: false, hostedDeferred: true, altersAlpha: false, opaqueForward: true, coveragePass: true) == ContentVariant.Forward
                     && Issue.WorldContentVariant(deferred: false, hostedDeferred: false, opaqueForward: true, forwardOnly: true, coveragePass: true) == ContentVariant.Forward
                     && Issue.WorldContentVariant(deferred: false, hostedDeferred: false, opaqueForward: true, coveragePass: true) == null,
                     "the multisample coverage pass keeps both deferred-capable and forward-only custom pairs and leaves stock cutouts plain");
        check.Expect(Issue.WorldContentVariant(deferred: false, hostedDeferred: true, blendForward: true, altersAlpha: true) == ContentVariant.Forward,
                     "a blended alpha-altering custom shader (e.g. fs_plt_hair) did not pick lean ContentVariant.Forward");
        check.Expect(Issue.WorldContentVariant(deferred: false, hostedDeferred: false, blendForward: true, altersAlpha: true) == ContentVariant.Forward,
                     "a forward-only blended alpha-altering custom shader (e.g. fs_plt_hair with post-lighting hook) did not pick lean ContentVariant.Forward");
        check.Expect(Issue.WorldContentVariant(deferred: false, hostedDeferred: true, blendForward: true, altersAlpha: false) == null
                     && Issue.WorldContentVariant(deferred: false, hostedDeferred: true, blendForward: false, altersAlpha: true) == null
                     && Issue.WorldContentVariant(deferred: false, hostedDeferred: true, opaqueForward: true, forwardOnly: false) == null
                     && Issue.WorldContentVariant(deferred: false, hostedDeferred: true) == null
                     && Issue.WorldContentVariant(deferred: true, hostedDeferred: false) == null
                     && Issue.WorldContentVariant(deferred: true, hostedDeferred: false, blendForward: false, altersAlpha: true) == null
                     && Issue.WorldContentVariant(deferred: false, hostedDeferred: false, blendForward: true, altersAlpha: false) == null
                     && Issue.WorldContentVariant(deferred: false, hostedDeferred: false, blendForward: true, altersAlpha: false, opaqueForward: false, forwardOnly: true) == null
                     && Issue.WorldContentVariant(deferred: false, hostedDeferred: false, blendForward: false, altersAlpha: true) == null,
                     "world issue selected a content variant outside deferred G-buffer, opaque forward-only, or blended alpha-altering forward hosting");
        check.Expect(!Issue.SplitsSolid(WashBody, twin: false, decal: false, SA, ISA, unhostedAlpha: true)
                     && Issue.SplitsSolid(WashBody, twin: false, decal: false, SA, ISA, unhostedAlpha: false),
                     "a forward-only alpha-altering blended body split solid in Pass 1 without a deferred twin");
        check.Expect(!Issue.SitsOitOut(blendedAlphaHost: false, SA, ISA)
                     && Issue.SitsOitOut(blendedAlphaHost: true, SA, ISA)
                     && Issue.SitsOitOut(blendedAlphaHost: false, SA, Issue.AuroraOne),
                     "OIT sit-out did not match alpha-altering custom shaders and non-SrcAlpha/OneMinusSrcAlpha blends");
        VkRange fwdRange = new(false, true, false, false, VkTargets.Forward, false, DecalLayer.ModeNone);
        VkRange hostedRange = VkHostedRange(fwdRange);
        check.Expect(hostedRange.DepthMask && hostedRange.Oit == VkOitPart.Hosted && hostedRange.Targets == VkTargets.Forward,
                     "hosted blended pass dropped DepthMask, breaking depth self-occlusion on two-sided graded hair/heads");
        check.Expect(Issue.SkipPlainBlendedFallback(hostedDeferred: true, altersAlpha: true, mayMove: false, splitRan: true)
                  && Issue.SkipPlainBlendedFallback(hostedDeferred: true, altersAlpha: false, mayMove: true, splitRan: true)
                  && !Issue.SkipPlainBlendedFallback(hostedDeferred: true, altersAlpha: false, mayMove: false, splitRan: true)
                  && !Issue.SkipPlainBlendedFallback(hostedDeferred: true, altersAlpha: true, mayMove: true, splitRan: false)
                  && !Issue.SkipPlainBlendedFallback(hostedDeferred: false, altersAlpha: true, mayMove: true, splitRan: true),
                     "blended deferred custom shaders skip plain OIT fallback only when Pass 1 ran and the shader alters alpha or moves vertices");
        check.Expect(ShaderSource.Get("cx_ownlit_head.glsl").Contains(
                         $"CX_SOLID_ALPHA = {AlloyClasses.SolidCut.ToString(System.Globalization.CultureInfo.InvariantCulture)};"),
                     "the prepass's solid cut differs from the colour pass's CX_SOLID_ALPHA, so its Equal draw finds holes");
        check.Expect(PrepassBatchEnd(CullPassVk.PhasePrepass, 10, 14) == 14,
                     "phase one of the depth prepass stopped taking solid-interior blended batches");
        check.Expect(PrepassBatchEnd(CullPassVk.PhaseRetest, 10, 14) == 10,
                     "the hi-Z retest walks past opaqueEnd into sorted blended batches whose retest commands are never written");

        // CX-786: deferred once-per-pixel OIT foliage eligibility and WashFoliage split/prepass invariants.
        check.Expect(!WashPulls(WashFoliage) && WashSplits(WashFoliage),
                     "WashFoliage must split solid interiors without pulling toward the eye");
        check.Expect(BodyPrepasses(BL, WashFoliage, altersAlpha: false, SA, ISA),
                     "WashFoliage solid interiors must lay depth in the prepass like WashBody");
        check.Expect(Issue.SplitsSolid(WashFoliage, twin: false, decal: false, SA, ISA, unhostedAlpha: false),
                     "WashFoliage must split solid interiors in the colour pass");
        var white = new System.Numerics.Vector3(1f, 1f, 1f);
        var zero = System.Numerics.Vector3.Zero;
        var green = new System.Numerics.Vector3(0.4f, 0.7f, 0.3f);
        var red = new System.Numerics.Vector3(0.9f, 0.2f, 0.2f);
        ParamRow bare = default;
        MtrParams.ResetExt(ref bare.Ext);
        ParamRow pbrSpec = bare; pbrSpec.Specularity = 0.2f;
        ParamRow pbrRough = bare; pbrRough.Ext.Ext0.Y = 0.3f;
        ParamRow pbrCoat = bare; pbrCoat.Ext.Ext0.Z = 0.5f;
        ParamRow pbrOrm = bare; pbrOrm.SetOrm(true);
        const int SrcA = DrawRecipe.BlendSrcAlpha, InvSrcA = DrawRecipe.BlendInvSrcAlpha;
        check.Expect(FoliageOitEligible(lit: true, hasTex: true, plt: false, softAlpha: true, env: false, feat: 0,
                                        SrcA, InvSrcA, slots: 0, in bare, in white, in white, in zero),
                     "bare stock matte soft-alpha foliage must be eligible for deferred OIT foliage lighting");
        check.Expect(FoliageOitEligible(lit: true, hasTex: true, plt: false, softAlpha: true, env: false, feat: 0,
                                        SrcA, InvSrcA, slots: 1 | NoSnowBit | BorderBit, in bare, in green, in green, in zero),
                     "normal-mapped, no-snow, or area-border stock matte foliage must remain eligible");
        check.Expect(!FoliageOitEligible(lit: false, hasTex: true, plt: false, softAlpha: true, env: false, feat: 0,
                                         SrcA, InvSrcA, slots: 0, in bare, in white, in white, in zero)
                  && !FoliageOitEligible(lit: true, hasTex: false, plt: false, softAlpha: true, env: false, feat: 0,
                                         SrcA, InvSrcA, slots: 0, in bare, in white, in white, in zero)
                  && !FoliageOitEligible(lit: true, hasTex: true, plt: true, softAlpha: true, env: false, feat: 0,
                                         SrcA, InvSrcA, slots: 0, in bare, in white, in white, in zero)
                  && !FoliageOitEligible(lit: true, hasTex: true, plt: false, softAlpha: false, env: false, feat: 0,
                                         SrcA, InvSrcA, slots: 0, in bare, in white, in white, in zero)
                  && !FoliageOitEligible(lit: true, hasTex: true, plt: false, softAlpha: true, env: true, feat: 0,
                                         SrcA, InvSrcA, slots: 0, in bare, in white, in white, in zero)
                  && !FoliageOitEligible(lit: true, hasTex: true, plt: false, softAlpha: true, env: false, feat: (int)ShaderFeature.Content0,
                                         SrcA, InvSrcA, slots: 0, in bare, in white, in white, in zero),
                     "unlit, untextured, PLT, non-soft, env-mapped, or custom-shader batches must stay on LitBlended");
        var dimEmi = new System.Numerics.Vector3(0.1f, 0f, 0f);
        check.Expect(!FoliageOitEligible(lit: true, hasTex: true, plt: false, softAlpha: true, env: false, feat: 0,
                                         SrcA, DrawRecipe.BlendOne, slots: 0, in bare, in white, in white, in zero)
                  && !FoliageOitEligible(lit: true, hasTex: true, plt: false, softAlpha: true, env: false, feat: 0,
                                         SrcA, InvSrcA, slots: 0, in bare, in white, in white, in dimEmi)
                  && !FoliageOitEligible(lit: true, hasTex: true, plt: false, softAlpha: true, env: false, feat: 0,
                                         SrcA, InvSrcA, slots: 0, in bare, in red, in green, in zero)
                  && !FoliageOitEligible(lit: true, hasTex: true, plt: false, softAlpha: true, env: false, feat: 0,
                                         SrcA, InvSrcA, slots: 0, in pbrSpec, in white, in white, in zero)
                  && !FoliageOitEligible(lit: true, hasTex: true, plt: false, softAlpha: true, env: false, feat: 0,
                                         SrcA, InvSrcA, slots: 0, in pbrRough, in white, in white, in zero)
                  && !FoliageOitEligible(lit: true, hasTex: true, plt: false, softAlpha: true, env: false, feat: 0,
                                         SrcA, InvSrcA, slots: 0, in pbrCoat, in white, in white, in zero)
                  && !FoliageOitEligible(lit: true, hasTex: true, plt: false, softAlpha: true, env: false, feat: 0,
                                         SrcA, InvSrcA, slots: 0, in pbrOrm, in white, in white, in zero),
                     "non-SrcAlpha/OneMinusSrcAlpha, emissive, split ambient/diffuse tint, or PBR-overridden materials must stay on LitBlended");
        foreach (int bit in (ReadOnlySpan<int>)[1, 2, 3, 4, 6, 7, 8, 22])
            check.Expect(!FoliageOitEligible(lit: true, hasTex: true, plt: false, softAlpha: true, env: false, feat: 0,
                                             SrcA, InvSrcA, slots: 1 << bit, in bare, in white, in white, in zero),
                         $"disallowed material slot bit {bit} must exclude a batch from deferred OIT foliage lighting");
        return check.Ok;
    }
}
