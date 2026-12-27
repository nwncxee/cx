using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Alloy;
using CX.Graphics;
using CX.Graphics.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class CasterPass
{
    /// <summary>The caster list's version, which a re-stage of every caster's mask follows. For a check of an edge.</summary>
    internal static int ListVersionForCheck => CasterTable.Now.List;

    /// <summary>Set the pending shadow invalidate to <paramref name="on"/> and answer what it was. For a check of an edge.</summary>
    internal static bool InvalidateForCheck(bool on)
    {
        bool was = _invalidate;
        _invalidate = on;
        return was;
    }

    /// <summary>An epoch's far plane holds while the camera's moves inside its band, and a frame whose cubes ran spends the
    /// epoch with no sun pass beside them: an interior's pages kept every face forced for good otherwise.</summary>
    private static bool ReceiverEpochHolds()
    {
        const float epoch = 45f + RxFarStep;
        if (RxFarLeft(45f, epoch) || RxFarLeft(epoch, epoch) || RxFarLeft(45f - RxFarStep, epoch)
            || !RxFarLeft(epoch + 0.1f, epoch) || !RxFarLeft(44.9f - RxFarStep, epoch) || !RxFarLeft(float.NaN, epoch)) return false;
        (bool sun, bool cube, bool pending, bool[] pages, bool layer) was = (_sunRan, _cubeRan, _rxPending, _dynPageValid, _sunDynValid[0]);
        try
        {
            _dynPageValid = [true];
            _sunDynValid[0] = true;
            (_sunRan, _cubeRan, _rxPending) = (false, true, true);
            ReceiverSpent();
            if (_rxPending || !_dynPageValid[0] || _sunDynValid[0]) return false;
            (_sunRan, _cubeRan, _rxPending) = (true, false, true);
            ReceiverSpent();
            return !_rxPending && !_dynPageValid[0];
        }
        finally { (_sunRan, _cubeRan, _rxPending, _dynPageValid, _sunDynValid[0]) = was; }
    }

    /// <summary>Headless check of the contracts that fail SILENTLY -- a wrong SSBO binding or record stride
    /// reads a neighbour's matrix and misplaces geometry rather than erroring, and swapping
    /// <c>gl_BaseInstance</c> for <c>gl_DrawID</c> would look correct today and break the moment M4's culling
    /// compacts the command buffer. False = do not arm, per the house rule.</summary>
    private static bool SelfCheck(ExtenderLog log)
    {
        if (!ReceiverEpochHolds())
        {
            log.Always("CasterPass.SelfCheck: FAILED -- a spent camera epoch keeps forcing the moving casters' shadows");
            return false;
        }
        foreach (int side in (ReadOnlySpan<int>)[256, 512, 1024])
            for (int limit = 1; limit <= MaxCubes; limit++)
            {
                int held = 0;
                for (int used = 1; used <= limit; used++)
                {
                    int pages = LocalCubePages(used, held, limit, side);
                    if (pages < used || pages > limit || pages < held || LocalCubePages(0, pages, limit, side) != pages)
                        return false;
                    int tight = LocalCubePagesForHeap(used, held, limit, side, 4096);
                    if (tight < used || tight < held || tight > pages)
                        return false;
                    held = pages;
                }
            }
        if (LocalCubePages(1, 0, 48, 1024) != 4 || LocalCubePages(5, 4, 48, 1024) != 8
            || LocalCubePages(1, 0, 48, 512) != 8 || LocalCubePages(6, 0, 48, 1024) != 8
            || LocalCubePages(17, 8, 48, 256) != 32 || LocalCubePages(9, 8, 48, 1024) != 12
            || LocalCubePages(35, 0, 48, 1024) != 40 || LocalCubePages(13, 12, 48, 1024) != 16
            || LocalCubePages(41, 40, 48, 1024) != 48
            || LocalCubePagesForHeap(9, 0, 48, 1024, 4096) != 10
            || LocalCubePagesForHeap(9, 0, 48, 1024, 8192) != 12) return false;
        // A published cube slot IS the vec4 the receiver samples: position in xyz, reach in w. A record whose
        // fields reordered or gained padding would upload a light's reach as a coordinate and misplace every
        // cube shadow in the frame, with nothing to error on.
        Span<CubeCaster> one = stackalloc CubeCaster[1] { new CubeCaster(new Vector3(7f, 8f, 9f), 11f) };
        ReadOnlySpan<Vector4> asVec4 = MemoryMarshal.Cast<CubeCaster, Vector4>(one);
        // ...and the cutout stage really discards, at the engine's own threshold. A masked batch drawn by a
        // stage that lost the test writes the whole quad into the shadow map, which is the artefact the
        // masked path exists to remove and looks exactly like the pass working.
        string layerMaskFs = CastLayerMaskFs;
        VkProgramText maskVk = RustHost.GlslPair(CastLayerMaskVs, layerMaskFs, new Dictionary<string, uint>());
        bool ok = CastMaskFs.Contains("if (t <= uAlphaCut) discard;")
                  && CastMaskFs.Contains("uniform float uAlphaCut;")
                  && CastMaskFs.Contains("uniform int uDither;")
                  // #363: the stochastic discard, on the SAME sampled alpha, in both mask stages
                  && CastMaskFs.Contains("if (uDither > 0 && cxHash(uvec2(gl_FragCoord.xy) / uDither) > a) discard;")
                  // Layered masked casters sample Alloy's bindless handle table (CxTexH / uTexH) by
                  // vDraw = gl_BaseInstance & 0x3ffff so all textures in one cut kind draw in one batch,
                  // while non-bindless cx_castmask_f keeps bound uTex and compiles without vDraw.
                  && !CastMaskFs.Contains("uTexH")
                  && CastMaskFs.Contains("#ifdef CX_BINDLESS\nflat in int vDraw;\n#endif")
                  && CastLayerMaskVs.Contains("flat out int vDraw;")
                  && CastLayerMaskVs.Contains("vDraw = gl_BaseInstance & 0x3ffff;")
                  && layerMaskFs.Contains("#define CX_BINDLESS 1")
                  && layerMaskFs.Contains($"layout(std430, binding = {AlloyRenderer.BindTexH}) readonly buffer CxTexH {{ uint uTexH[]; }};")
                  && layerMaskFs.Contains("#define uTex sampler2D(CxTexHandle(uTexH[(vDraw << 3) + 0]))")
                  && !layerMaskFs.Contains("uniform sampler2D uTex;")
                  && layerMaskFs.Contains("if (t <= uAlphaCut) discard;")
                  && layerMaskFs.Contains("if (uDither > 0 && cxHash(uvec2(gl_FragCoord.xy) / uDither) > a) discard;")
                  && maskVk.Error == null
                  && maskVk.Fs.Contains("cxTex2D[nonuniformEXT(")
                  && maskVk.Vs.Contains("layout(location = 2) flat out int vDraw;")
                  && maskVk.Fs.Contains("layout(location = 2) flat in int vDraw;")
                  && maskVk.Opaques.Exists(static o => o.Kind == VkBindKind.StorageBlock && o.Binding == SsboSlots.TexH && o.Name == "CxTexH")
                  && !maskVk.Opaques.Exists(static o => o.Kind == VkBindKind.Sampled)
                  && AlloyRenderer.OwnedLitVs.Contains("#elif defined(CX_CAST)\n    int id = gl_BaseInstance;")
                  && AlloyRenderer.OwnedLitVs.Contains($"int vi = gl_BaseInstance >> {CasterGather.ViewShift};\n    int id = gl_BaseInstance & 0x3ffff;")
                  && CastMaskFs.Contains("float t = texture(uTex, vUV).a;")
                  // ...and both dither on the colour pass's blend weight, the record alpha included
                  && CastMaskFs.Contains("float a = (uEnvAlpha != 0 ? 1.0 : t) * vAlpha;")
                  && CastMaskVs.Contains("vAlpha = d.rot.w;") && CastLayerMaskVs.Contains("vAlpha = d.rot.w;")
                  && CastVs.Contains("gl_BaseInstance") && !CastVs.Contains("gl_DrawID")
                  // ...and the masked stage indexes its record the same way, for the same M4 reason
                  && CastMaskVs.Contains("gl_BaseInstance") && !CastMaskVs.Contains("gl_DrawID")
                  // #303: BOTH depth stages read the model matrix out of ALLOY's record, at the ownership
                  // slot baseInstance carries -- no shadow-side record block exists at all. A stage that went back to a matrix of its own would bake a world one data
                  // plane out of step with the one being drawn, and nothing would say so.
                  && CastVs.Contains("CxDraw d = uDraw[gl_BaseInstance];")
                  && CastMaskVs.Contains("CxDraw d = uDraw[gl_BaseInstance];")
                  && !CastVs.Contains("c.model") && !CastMaskVs.Contains("c.model")
                  && AlloyRenderer.DrawBufDecl.Contains($"binding = {BindDraw})")
                  // #96 through #302: the bone base is the RECORD's, at the colour path's binding, and the
                  // stage must still treat a negative base as rigid and guard every weighted lane.
                  && AlloyRenderer.BoneVs.Contains($"binding = {BindBones})")
                  && CastVs.Contains("int bb = CxBoneBase(d);")
                  && CastVs.Contains("if (bb >= 0)") && AlloyRenderer.BoneVs.Contains("aBoneWeight.w > 0.0")
                  // #119's standing constraint: the rigid arm is the prepass's clip expression verbatim,
                  // under the invariant. A caster whose depth disagrees with the colour pass's by a bit is
                  // acne no reviewer would trace to a re-spelled multiply.
                  && RendererContract.DepthSafe(CastVs) && RendererContract.DepthSafe(CastMaskVs)
                  && ShdCastVs.Length <= ShaderResource.ResRefBytes
                  && ShdCastFs.Length <= ShaderResource.ResRefBytes
                  // #161: the embedded caster stages satisfy the override guards they are checked against --
                  // a guard its own default trips rebuilds from that same default every session, which reads
                  // as the override silently not applying.
                  && CastVsSafe(CastVs) && CastFsSafe(CastFs)
                  // ...and the guards REFUSE each failure they exist for: a record short one vec4 (every
                  // caster bakes at its neighbour's matrix), a vertex stage that lost #96's skinning (every
                  // creature casts its bind pose), a fragment stage that discards (no shadow at all) or
                  // writes gl_FragDepth (acne). All four link cleanly and none says anything.
                  && !CastVsSafe(CastVs.Replace("uDraw[gl_BaseInstance]", "uDraw[0]"))
                  && !CastVsSafe(CastVs.Replace("uBone", "uNothing"))
                  && !CastFsSafe("#version 460 core\nvoid main() { discard; }")
                  && !CastFsSafe("#version 460 core\nvoid main() { gl_FragDepth = 0.5; }")
                  // the receiver's uSunVp array must be exactly as long as the cascade ceiling: a shorter one
                  // reads out of bounds on the outermost cascade, a longer one silently never fills
                  && AlloyLights.SunShadowLib.Contains($"uSunVp[{MaxCascades}]")
                  // same pin on the cube side: uLocalLight is indexed by a slot the CPU hands out, so a
                  // shorter array reads out of bounds the moment the count passes it
                  && AlloyLights.LocalShadowLib.Contains($"uLocalLight[{MaxCubes}]")
                  && asVec4.Length == 1 && asVec4[0] == new Vector4(7f, 8f, 9f, 11f)
                  // #305: the dynamic half. The page array is slot-indexed like uLocalLight; the compose is
                  // min() (depth is a min-of-blockers -- any other operator double-counts or hides one
                  // array); and the page guard reads "none" from the ZERO a program that never sets the
                  // uniform leaves behind, so a stale content override degrades to static-only.
                  && AlloyLights.LocalShadowLib.Contains($"uLocalDynPage[{MaxCubes}]")
                  && AlloyLights.LocalShadowLib.Contains("float v = min(vs, vd);")
                  && AlloyLights.LocalShadowLib.Contains("return mix(1.0, min(vs, vd), uLocalFade[slot]);")
                  && AlloyLights.LocalShadowLib.Contains("vec4 uLocalPcss;")
                  && AlloyLights.LocalShadowLib.Contains("if (src <= 0.0) return uLocalSoft.x;")
                  && AlloyLights.LocalShadowLib.Contains($"uLocalFade[{MaxCubes}]")
                  && AlloyLights.LocalShadowLib.Contains("pg > 0.5")
                  // #306: the sun's half of the split, in the cube's exact shape -- one min() compose, a
                  // per-layer freshness flag that reads "static only" off the zero an unset uniform leaves.
                  && AlloyLights.SunShadowLib.Contains("uniform sampler2DArrayShadow uSunDynShadow;")
                  && AlloyLights.SunShadowLib.Contains("if (uSunDyn[i] > 0.5)")
                  && AlloyLights.SunShadowLib.Contains("return min(vs, vd);")
                  // #307: the layered stages. The pack is pinned on BOTH sides (the dispatch writes
                  // slot | (view << shift), the stage unpacks with the same shift and its mask), the layer
                  // routing exists in both stages, the skinning branch survives, and the clip expression is
                  // still #119's under the invariant. Any of these drifting is a caster baked into the wrong
                  // layer or at the wrong matrix, with nothing in the log.
                  && CastLayerVs.Contains("#extension GL_ARB_shader_viewport_layer_array : require")
                  && CastLayerMaskVs.Contains("#extension GL_ARB_shader_viewport_layer_array : require")
                  && CastLayerVs.Contains("gl_Layer = int(uViewTbl[vi].c.w);")
                  && CastLayerMaskVs.Contains("gl_Layer = int(uViewTbl[vi].c.w);")
                  && CastLayerVs.Contains($"int vi = gl_BaseInstance >> {CasterGather.ViewShift};")
                  && CastLayerMaskVs.Contains($"int vi = gl_BaseInstance >> {CasterGather.ViewShift};")
                  && CastLayerVs.Contains("uDraw[gl_BaseInstance & 0x3ffff]")
                  && CastLayerMaskVs.Contains("uDraw[gl_BaseInstance & 0x3ffff]")
                  && (1 << CasterGather.ViewShift) - 1 == 0x3ffff
                  && (1 << CasterGather.ViewShift) >= AlloyRenderer.MaxOwned
                  && MaxBakeViews <= 1 << (30 - CasterGather.ViewShift)
                  && CastLayerVs.Contains($"binding = {CasterGather.BindView})")
                  && CastLayerMaskVs.Contains($"binding = {CasterGather.BindView})")
                  && CastLayerVs.Contains("int bb = CxBoneBase(d);")
                  // CX-227: the MASKED stages carry the solid one's skinning arm too -- a posed coverage
                  // part is alpha-tested, so a lost branch would punch its holes out of a bind pose and
                  // its shadow would stand where the creature was exported, not where it walks. Spelled
                  // character for character as the solid stages spell it, so the two cannot drift.
                  && CastMaskVs.Contains("int bb = CxBoneBase(d);")
                  && CastLayerMaskVs.Contains("int bb = CxBoneBase(d);")
                  && CastMaskVs.Contains("if (bb >= 0) gl_Position = uVP * d.model * (CxSkinMat(bb) * vec4(aPos, 1.0));")
                  && CastLayerMaskVs.Contains("if (bb >= 0) gl_Position = uVP * d.model * (CxSkinMat(bb) * vec4(aPos, 1.0));")
                  && CastVs.Contains("if (bb >= 0) gl_Position = uVP * d.model * (CxSkinMat(bb) * vec4(aPos, 1.0));")
                  // ...and the threshold kinds pick the numbers, each written out by hand: the layer's own cut for a
                  // declared coverage material, the env-alpha floor where the diffuse alpha is reflectivity, -1 for
                  // opaque content twins, 0.2 otherwise.
                  // ...a cut-out's alpha is a blend weight only where the draw blends by it: a leaf's own program never dithers on it
                  && ContentDitherFor(CasterCut.Cutout) == 0
                  && ContentDitherFor(CasterCut.Graded) == DitherFor(CasterCut.Graded)
                  && ContentDitherFor(CasterCut.Coverage) >= 1
                  && Threshold(CasterCut.Graded) == 0.2f
                  // the masked kinds are the ones the cut block holds; the opaque ones lie past it
                  && (int)CasterCut.Graded == CutKinds - 1 && (int)CasterCut.Opaque == CutKinds
                  && Threshold(CasterCut.Coverage) == 0.01f
                  && Threshold(CasterCut.EnvAlpha) == 0.02f
                  && Threshold(CasterCut.Cutout) == 0.2f
                  && Threshold(CasterCut.Opaque) == -1f
                  && Threshold(CasterCut.OpaqueFade) == -1f
                  && Threshold(CasterCut.Coverage) == CoverageLayer.Cut
                  && DitherFor(CasterCut.Opaque) == 0
                  // ...and a coverage batch always dithers: at 0 its cut would stamp a near-solid silhouette
                  && DitherFor(CasterCut.Coverage) >= 1
                  // Content caster twin shader contract: captures post-body alpha and runs ordered Bayer dither on CX_CAST.
                  && AlloyRenderer.OwnedLitFsMain.Contains("coverage = CxHostPost(FragmentColor).a;")
                  && AlloyRenderer.OwnedLitFsMain.Contains("CxCastHash(uvec2(gl_FragCoord.xy) / uCastDither) > castA")
                  && sizeof(RustAlloyWorldPush) == ProgramChecks.PushNames.Length * sizeof(int)
                  // the coverage source is ONE answer for the draw and the caster: the diffuse alpha, except under a
                  // content pair that makes its own, which casts through its own caster twin instead
                  && CoverageLayer.HasCoverageSource((int)ShaderFeature.None)
                  && CoverageLayer.HasCoverageSource((int)ShaderFeature.Skin)
                  && RendererContract.DepthSafe(CastLayerVs) && RendererContract.DepthSafe(CastLayerMaskVs)
                  && !CastLayerVs.Contains("discard")
                  && CasterGather.LayerSafe()
                  // #303: the gather dispatch culls the CPU reference's tests over the SHARED CxCullSphere
                  // buffer, conservative in the direction that costs a draw -- a cull that rejects a visible
                  // caster deletes a shadow; one that admits an invisible one costs a draw. GLSL cannot be
                  // run headless, so what is pinned is that every term is present and spelled from these same
                  // constants -- the cone slope is interpolated from FaceConeSlope rather than typed twice,
                  // and the NeverCull exemption gates the reach tests.
                  && CasterGather.SourceSafe();
        // #241: the re-bake predicate, each of its four invalidation sources verified RED on its own -- a
        // term silently dropped from ViewStale is a shadow that stops tracking, which reads as correct until
        // something moves.
        if (ok)
        {   // #282: the sun's staleness volume against the sun's CULL volume. The invariant is one-directional
            // -- nothing the cull would ADMIT may test as outside the fit, or a mover the cascade draws never
            // dirties it and its shadow freezes mid-walk. Up-light of the fit is the case a sphere test gets
            // wrong, so it is probed explicitly.
            Vector3 d = Vector3.Normalize(new Vector3(0.3f, -0.5f, -0.8f));
            bool fit = InFit(0f, 0f, 0f, 0f, d, 10f, 20f)                        // at the focus
                       && InFit(d.X * 19f, d.Y * 19f, d.Z * 19f, 0f, d, 10f, 20f)  // up-light, inside the extent
                       && InFit(-d.X * 19f, -d.Y * 19f, -d.Z * 19f, 0f, d, 10f, 20f)
                       && !InFit(d.X * 30f, d.Y * 30f, d.Z * 30f, 0f, d, 10f, 20f) // ...and past it
                       && InFit(d.X * 30f, d.Y * 30f, d.Z * 30f, 11f, d, 10f, 20f) // ...unless its radius reaches
                       && !InFit(0f, 40f, 0f, 0f, d, 10f, 20f);                    // off the axis entirely
            if (!fit)
            { ok = false; log.Info("CasterPass.SelfCheck FAIL: the sun's staleness fit rejects a caster its cull admits (frozen cascades)"); }
        }
        if (ok && !(ViewStale(true, false, false, false) && ViewStale(false, true, false, false)
                    && ViewStale(false, false, true, false) && ViewStale(false, false, false, true)
                    && !ViewStale(false, false, false, false)))
        { ok = false; log.Info("CasterPass.SelfCheck FAIL: the view re-bake predicate lost an invalidation source"); }
        if (ok && !(CoverRebakes(false, true, false, true, CoverArrivalHold) && !CoverRebakes(false, true, false, true, CoverArrivalHold - 1)
                    && !CoverRebakes(false, true, false, false, 1000) && CoverRebakes(false, true, true, false, 0) && CoverRebakes(false, false, false, false, 0)))
        { ok = false; log.Info("CasterPass.SelfCheck FAIL: ground that reaches the cover view after its bake stays out of the wetness map"); }
        if (ok && !(ShouldConsumeInvalidate(flushed: true, sunRan: false, sunScanned: false, cubeRan: false, cubeScanned: false, coverRan: true, skyRan: false)
                    && ShouldConsumeInvalidate(flushed: true, sunRan: false, sunScanned: false, cubeRan: false, cubeScanned: false, coverRan: false, skyRan: true)
                    && !ShouldConsumeInvalidate(flushed: false, sunRan: false, sunScanned: false, cubeRan: false, cubeScanned: false, coverRan: true, skyRan: false)
                    && !ShouldConsumeInvalidate(flushed: true, sunRan: false, sunScanned: false, cubeRan: false, cubeScanned: false, coverRan: false, skyRan: false)
                    && !ShouldConsumeInvalidate(flushed: true, sunRan: true, sunScanned: false, cubeRan: false, cubeScanned: false, coverRan: true, skyRan: false)
                    && !ShouldConsumeInvalidate(flushed: true, sunRan: false, sunScanned: false, cubeRan: true, cubeScanned: false, coverRan: true, skyRan: false)))
        { ok = false; log.Info("CasterPass.SelfCheck FAIL: night cover/sky flush leaves _invalidate stuck true or consumes it without a clean flush"); }
        if (ok && !(DegradeCounts(false, false, true) && DegradeCounts(false, true, false) && !DegradeCounts(false, false, false)))
        { ok = false; log.Info("CasterPass.SelfCheck FAIL: the sun degrade window counts a walking creature as a stale static half (far cascades stay combined)"); }
        if (ok)
        {   // Before any collect, and after a repack dropped the list, what is left of a slot's row neither claims membership nor
            // queues it to be turned off.
            ref CasterTable.Head now = ref CasterTable.Now;
            CasterTable.Seat seatWas = _seat[20]; int collectWas = now.Collect, countWas = now.Count, offsWas = now.Offs;
            (now.Collect, now.Count, now.Offs) = (0, 0, 0);
            NoteSlotOff(20);
            bool none = !InList(20) && SlotContent(20) == 0 && now.Offs == 0;
            (now.Collect, _seat[20]) = (3, new() { Row = 0, Of = 3 });
            NoteSlotOff(20);
            none &= !InList(20) && now.Offs == 0 && !now.OffsMore;
            (_seat[20], now.Collect, now.Count, now.Offs) = (seatWas, collectWas, countWas, offsWas);
            if (!none)
            { ok = false; log.Info("CasterPass.SelfCheck FAIL: a slot is taken for listed though there is no list"); }
        }
        if (ok)
        {   // The skip: a batch with no dynamic caster is nothing to a dynamic view, a batch with
            // nothing else is nothing to a static view, and a mixed chunk skips neither.
            // batch 0 holds the still caster, batch 1 the mover.
            (CasterTable.Batch was0, CasterTable.Batch was1) = (_gBatch[0], _gBatch[1]);
            (_gBatch[0], _gBatch[1]) = (new() { Len = 1 }, new() { Len = 1, Moving = 1 });
            bool idle = BatchIdle(0, 1 << CasterGather.SetDynamic) && !BatchIdle(1, 1 << CasterGather.SetDynamic)
                        && !BatchIdle(0, 1 << CasterGather.SetStatic) && BatchIdle(1, 1 << CasterGather.SetStatic)
                        && !BatchIdle(0, 1 << CasterGather.SetAll) && !BatchIdle(1, 1 << CasterGather.SetAll)
                        && !BatchIdle(1, (1 << CasterGather.SetDynamic) | (1 << CasterGather.SetStatic));
            (_gBatch[0], _gBatch[1]) = (was0, was1);
            if (!idle)
            { ok = false; log.Info("CasterPass.SelfCheck FAIL: a batch the view's set empties is not the one the skip names"); }

            // CX-50: the per-level bake tally's readout, over hand-set counts against a hand-written line.
            // The figure is per SAMPLED VIEW, so the period's totals divide by the samples that produced
            // them -- a tally that stopped dividing reads as a bake that grew with the period length.
            long[] tris = CasterGather.SampledTris;
            long kTris0 = tris[0], kTris1 = tris[1], kTris2 = tris[2];
            long kSamples = CasterGather.Samples, kSamplesDyn = CasterGather.SamplesDyn;
            tris[0] = 300; tris[1] = 200; tris[2] = 100;
            CasterGather.Samples = 1; CasterGather.SamplesDyn = 1;
            string tline = SampledTriLine();
            tris[0] = 0; tris[1] = 0; tris[2] = 0;
            string tzero = SampledTriLine();
            CasterGather.Samples = 0; CasterGather.SamplesDyn = 0;
            string tnone = SampledTriLine();
            tris[0] = kTris0; tris[1] = kTris1; tris[2] = kTris2;
            CasterGather.Samples = kSamples; CasterGather.SamplesDyn = kSamplesDyn;
            if (tline != ", baked 150/100/50 tris per sampled view at detail 0/1/2"
                || tzero != ", no triangles baked in the sampled views" || tnone.Length != 0)
            { ok = false; log.Info($"CasterPass.SelfCheck FAIL: the per-level bake tally reads '{tline}'"); }

            // The rotation's write-after-read argument holds only above a floor of 2: at 1 no barrier stands
            // between a view's indirect reads and the next view's dispatch rewriting the same pair.
            if (CasterGather.Rotation < 2)
            { ok = false; log.Info("CasterPass.SelfCheck FAIL: the gather's buffer rotation is below 2, so a view's commands can be rewritten while its draws still source them"); }
        }
        // the hot path's mover spheres: six movers folded into DynSpheres, every mover inside one of them. A
        // mover outside every sphere is a creature shadow missing from the baked ground.
        if (ok)
        {
            const int movers = DynSpheres + 6;
            const float big = 12f;   // the one mover the tightness bound below is measured against
            MoverBox* box = stackalloc MoverBox[DynSpheres];
            Vector4* mv = stackalloc Vector4[movers];
            for (int i = 0; i < movers; i++)
            {   // a ring of creatures round the light, and a 12 m mover among them
                mv[i] = new Vector4(25f * MathF.Cos(i * 0.9f), 25f * MathF.Sin(i * 0.9f), i % 3, i == 5 ? big : 0.5f + (i % 4) * 0.25f);
            }
            int n = 0;
            for (int i = 0; i < movers; i++) n = AddMoverBox(box, n, mv[i].X, mv[i].Y, mv[i].Z, mv[i].W);
            WriteDynSpheres(0, n, box, Vector3.Zero, 40f);
            bool held = n == DynSpheres && CubeDynSphere[(DynSpheres - 1) * 4 + 3] >= 0f;
            for (int i = 0; i < movers && held; i++)
            {
                bool inOne = false;
                for (int s = 0; s < DynSpheres && !inOne; s++)
                {
                    float sx = CubeDynSphere[s * 4], sy = CubeDynSphere[s * 4 + 1], sz = CubeDynSphere[s * 4 + 2], sr = CubeDynSphere[s * 4 + 3];
                    float dx = mv[i].X - sx, dy = mv[i].Y - sy, dz = mv[i].Z - sz;
                    inOne = sr >= 0f && MathF.Sqrt(dx * dx + dy * dy + dz * dz) + mv[i].W <= sr + 1e-3f;
                }
                held = inOne;
            }
            // ...and the fold is a fold, not a union: no sphere outgrows the 12 m mover's own (a fold into one box
            // reads 41,5 m here, a single sphere per slot 40)
            for (int s = 0; s < DynSpheres && held; s++) held = CubeDynSphere[s * 4 + 3] <= big * MathF.Sqrt(3f) * 1.001f + HotPad(40f);
            // a lone mover publishes its own sphere, not its box's corner sphere
            n = AddMoverBox(box, 0, 3f, 4f, 1f, 0.5f);
            WriteDynSpheres(0, n, box, Vector3.Zero, 40f);
            held &= MathF.Abs(CubeDynSphere[3] - 0.5f - HotPad(MathF.Sqrt(26f))) < 1e-5f && CubeDynSphere[4 + 3] < 0f;
            // the pad is the shadow read's own reach: an angle, so a mover twice as far from its light gets twice the share
            held &= MathF.Abs(HotPad(10f) - HotPad(0f) - 2f * (HotPad(5f) - HotPad(0f))) < 1e-5f && HotPad(0f) > 0f
                    && ShaderSource.Get("cx_localshadow.glsl").Contains("const float CX_LOCAL_NORMAL_OFFSET = 1.0;")
                    && ShaderSource.Get("cx_localshadow.glsl").Contains("const float CX_LOCAL_SLOPE_OFFSET = 0.75;")
                    && ShaderSource.Get("cx_localshadow.glsl").Contains("const float CX_LOCAL_SLOPE_MAX = 2.0;");
            WriteDynSpheres(0, 0, box, Vector3.Zero, 40f);
            if (!held) { ok = false; log.Info("CasterPass.SelfCheck FAIL: a mover falls outside every hot-path sphere, or the fold swallows the square"); }
        }

        // CX-49: run unconditionally and last -- it names the pin that drifted, which the && chain above
        // would swallow.
        ok &= PcssCheck(log);
        ok &= CubeKeySafe(log);
        ok &= DynBakeBudgetSafe(log);

        log.Info(ok
            ? "CasterPass.SelfCheck: passed"
            : $"CasterPass.SelfCheck: FAILED -- indirect/per-draw contract drifted (command {CmdBytes}B, " +
              "gl_BaseInstance-as-ownership-slot indexing); standing down");
        return ok;
    }

    /// <summary>Cube key stability across sub-mm wobble and flicker headroom, and the multi-tier dynamic cadence ladder.</summary>
    private static bool CubeKeySafe(ExtenderLog log)
    {
        // Cube key stability (sub-mm wobble + flicker far hysteresis) and multi-tier dynamic cadence ladder.
        IntPtr idA = (IntPtr)1, idB = (IntPtr)2;
        bool ok = !CubeKeyChanged(true, idA, Vector3.Zero, 10f, idA, new Vector3(0.5e-3f, 0f, 0f), 10f)
              && CubeKeyChanged(true, idA, Vector3.Zero, 10f, idA, new Vector3(2e-3f, 0f, 0f), 10f)
              && !CubeKeyChanged(true, idA, Vector3.Zero, 10f, idA, Vector3.Zero, 6f)
              && CubeKeyChanged(true, idA, Vector3.Zero, 10f, idA, Vector3.Zero, 4.9f)
              && CubeKeyChanged(true, idA, Vector3.Zero, 10f, idA, Vector3.Zero, 10.1f)
              && CubeKeyChanged(false, idA, Vector3.Zero, 10f, idA, Vector3.Zero, 10f)
              && CubeKeyChanged(true, idA, Vector3.Zero, 10f, idB, Vector3.Zero, 10f)
              && CubeBakeFar(false, idA, 10f, idA, 10f) == 10f
              && MathF.Abs(CubeBakeFar(true, idA, 10f, idA, 11f) - 11f * CubeFarGrowPad) < 1e-4f
              && CubeBakeFar(true, idA, 13.75f, idA, 11f) == 13.75f
              && CubeBakeFar(true, idA, 13.75f, idA, 5f) == 5f
              // a standing lamp's page starts at the cubes' own least near plane, a carried light's where the still cube does
              && RustHost.P18PassLightCasterDynPageNear(1f, false) == CubeNear && RustHost.P18PassLightCasterDynPageNear(1f, true) == 1f;
        int hNear = 0, hMid = 0, hFar = 0;
        for (int f = 0; f < 4; f++)
        {
            if (DynCadenceHolds(11, 12, f, 0)) hNear++;
            if (DynCadenceHolds(12, 12, f, 0)) hMid++;
            if (DynCadenceHolds(20, 12, f, 0)) hFar++;
        }
        ok &= hNear == 0 && hMid == 2 && hFar == 3;

        if (!ok) log.Info("CasterPass.SelfCheck FAIL: cube key hysteresis, or cadence ladder drifted");
        return ok;
    }

    /// <summary>Verifies <see cref="SelectDynBakes"/>: per-frame dynamic page cap, near-rank bypass, unbaked and
    /// roaming/forced bypass, clean-page skip, cadence/budget separation, and multi-frame round-robin fairness.</summary>
    private static bool DynBakeBudgetSafe(ExtenderLog log)
    {
        bool ok = true;
        Span<byte> held = stackalloc byte[MaxCubes];

        // 1. Cap enforcement & near-rank bypass (even when cap < nearRanks).
        const int n16 = 16;
        Span<DynBakeInput> c16 = stackalloc DynBakeInput[n16];
        Span<DynBakeAction> a16 = stackalloc DynBakeAction[n16];
        for (int i = 0; i < n16; i++)
            c16[i] = new DynBakeInput { Rank = i, Slot = i, Page = i, BakeMask = AllFaces, Forced = false, Valid = true };
        int baked8 = SelectDynBakes(c16, held, dynFull: n16, frameSeq: 0, bakeCap: DynBakeCap, nearRanks: DynFullNear, holdMax: DynHoldMax, a16);
        ok &= baked8 == DynBakeCap;
        for (int i = 0; i < n16; i++)
            ok &= a16[i] == (i < DynBakeCap ? DynBakeAction.Bake : DynBakeAction.HoldBudget);
        int bakedTiny = SelectDynBakes(c16, held, dynFull: n16, frameSeq: 0, bakeCap: 2, nearRanks: DynFullNear, holdMax: DynHoldMax, a16);
        ok &= bakedTiny == DynFullNear;
        for (int i = 0; i < n16; i++)
            ok &= a16[i] == (i < DynFullNear ? DynBakeAction.Bake : DynBakeAction.HoldBudget);

        // 2. Unbaked (!Valid) and roaming (Forced) bypass the cap without blinking, and count toward the budget.
        const int n12 = 12;
        Span<DynBakeInput> c12 = stackalloc DynBakeInput[n12];
        Span<DynBakeAction> a12 = stackalloc DynBakeAction[n12];
        for (int i = 0; i < n12; i++)
            c12[i] = new DynBakeInput
            {
                Rank = i, Slot = i, Page = i, BakeMask = AllFaces,
                Forced = i == 11, Valid = i != 10,
            };
        int bakedBypass = SelectDynBakes(c12, held, dynFull: n12, frameSeq: 0, bakeCap: DynBakeCap, nearRanks: DynFullNear, holdMax: DynHoldMax, a12);
        ok &= bakedBypass == DynBakeCap
              && a12[0] == DynBakeAction.Bake && a12[3] == DynBakeAction.Bake
              && a12[4] == DynBakeAction.Bake && a12[5] == DynBakeAction.Bake
              && a12[6] == DynBakeAction.HoldBudget && a12[9] == DynBakeAction.HoldBudget
              && a12[10] == DynBakeAction.Bake && a12[11] == DynBakeAction.Bake;

        // Burst of 10 unbaked/forced pages all bake immediately even past DynBakeCap.
        for (int i = 0; i < 10; i++)
            c12[i] = new DynBakeInput { Rank = i, Slot = i, Page = i, BakeMask = AllFaces, Forced = (i & 1) == 0, Valid = (i & 1) == 0 };
        int bakedBurst = SelectDynBakes(c12[..10], held, dynFull: n12, frameSeq: 0, bakeCap: DynBakeCap, nearRanks: DynFullNear, holdMax: DynHoldMax, a12[..10]);
        ok &= bakedBurst == 10;

        // 3. Clean valid pages skip without consuming budget; cap=0 bakes all ready candidates.
        for (int i = 0; i < n12; i++)
            c12[i] = new DynBakeInput { Rank = i, Slot = i, Page = i, BakeMask = i < 4 ? 0 : AllFaces, Forced = false, Valid = true };
        int bakedClean = SelectDynBakes(c12, held, dynFull: n12, frameSeq: 0, bakeCap: DynBakeCap, nearRanks: DynFullNear, holdMax: DynHoldMax, a12);
        ok &= bakedClean == 8 && a12[0] == DynBakeAction.SkipClean && a12[3] == DynBakeAction.SkipClean
              && a12[4] == DynBakeAction.Bake && a12[11] == DynBakeAction.Bake;
        int bakedUncapped = SelectDynBakes(c16, held, dynFull: n16, frameSeq: 0, bakeCap: 0, nearRanks: DynFullNear, holdMax: DynHoldMax, a16);
        ok &= bakedUncapped == n16;

        // 4. Cadence hold vs budget-deferred priority: heldRun==0 respects cadence, heldRun>0 bypasses cadence.
        Span<DynBakeInput> cCad = stackalloc DynBakeInput[1];
        Span<DynBakeAction> aCad = stackalloc DynBakeAction[1];
        cCad[0] = new DynBakeInput { Rank = 20, Slot = 0, Page = 20, BakeMask = AllFaces, Forced = false, Valid = true };
        held[20] = 0;
        ok &= SelectDynBakes(cCad, held, dynFull: 12, frameSeq: 1, bakeCap: DynBakeCap, nearRanks: DynFullNear, holdMax: DynHoldMax, aCad) == 0
              && aCad[0] == DynBakeAction.HoldCadence;
        held[20] = 1;
        ok &= SelectDynBakes(cCad, held, dynFull: 12, frameSeq: 1, bakeCap: DynBakeCap, nearRanks: DynFullNear, holdMax: DynHoldMax, aCad) == 1
              && aCad[0] == DynBakeAction.Bake;
        held.Clear();

        // 5. Multi-frame round-robin fairness and bounded hold latency over 20 active crowd lights.
        const int crowdN = 20, frames = 12;
        Span<DynBakeInput> cCrowd = stackalloc DynBakeInput[crowdN];
        Span<DynBakeAction> aCrowd = stackalloc DynBakeAction[crowdN];
        Span<int> counts = stackalloc int[crowdN];
        for (int i = 0; i < crowdN; i++)
            cCrowd[i] = new DynBakeInput { Rank = i, Slot = i, Page = i, BakeMask = AllFaces, Forced = false, Valid = true };
        int maxHeldSeen = 0, maxFrameBaked = 0;
        for (int f = 0; f < frames; f++)
        {
            int baked = SelectDynBakes(cCrowd, held, dynFull: 12, frameSeq: f, bakeCap: DynBakeCap, nearRanks: DynFullNear, holdMax: DynHoldMax, aCrowd);
            if (baked > maxFrameBaked) maxFrameBaked = baked;
            for (int i = 0; i < crowdN; i++)
            {
                if (aCrowd[i] == DynBakeAction.Bake) { counts[i]++; held[i] = 0; }
                else if (aCrowd[i] == DynBakeAction.HoldBudget)
                {
                    held[i]++;
                    if (held[i] > maxHeldSeen) maxHeldSeen = held[i];
                }
            }
        }
        bool nearEvery = true, outerFair = true;
        for (int i = 0; i < DynFullNear; i++) nearEvery &= counts[i] == frames;
        for (int i = DynFullNear; i < crowdN; i++) outerFair &= counts[i] >= 2;
        ok &= nearEvery && outerFair && maxHeldSeen <= DynHoldMax && maxFrameBaked <= DynBakeCap;

        if (!ok)
            log.Info($"CasterPass.SelfCheck FAIL: dynamic cube bake budget drifted (nearEvery={nearEvery}, outerFair={outerFair}, maxHeld={maxHeldSeen}/{DynHoldMax}, maxFrame={maxFrameBaked}/{DynBakeCap})");
        return ok;
    }
}
