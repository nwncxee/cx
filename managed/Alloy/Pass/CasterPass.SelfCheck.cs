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
    internal static int ListVersionForCheck => _listVer;

    /// <summary>Set the pending shadow invalidate to <paramref name="on"/> and answer what it was. For a check of an edge.</summary>
    internal static bool InvalidateForCheck(bool on)
    {
        bool was = _invalidate;
        _invalidate = on;
        return was;
    }

    /// <summary>Drive <see cref="ResolveBatchTex"/> against a synthetic DB slot/staged-texture pair on batch 0 and
    /// restore batch 0 afterward, so off-device checks verify live mask resolution without GL.</summary>
    internal static int ResolveBatchTexForCheck(Db.TexId id, int stagedTex)
    {
        Db.TexId prevId = _gTexId[0];
        int prevTex = _gTex[0];
        try
        {
            _gTexId[0] = id;
            _gTex[0] = stagedTex;
            return ResolveBatchTex(0);
        }
        finally
        {
            _gTexId[0] = prevId;
            _gTex[0] = prevTex;
        }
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
                  && CutFor(coverage: true, envAlpha: false) == CasterCut.Coverage
                  && CutFor(coverage: true, envAlpha: true) == CasterCut.Coverage
                  && CutFor(coverage: false, envAlpha: true) == CasterCut.EnvAlpha
                  && CutFor(coverage: false, envAlpha: false) == CasterCut.Cutout
                  && ContentCutFor(opaque: false, faded: false, blended: false, coverage: false, envAlpha: true, ownAlpha: true) == CasterCut.Cutout
                  && ContentCutFor(opaque: false, faded: false, blended: false, coverage: false, envAlpha: true, ownAlpha: false) == CasterCut.EnvAlpha
                  && ContentCutFor(opaque: true, faded: false, blended: false, coverage: false, envAlpha: false, ownAlpha: false) == CasterCut.Opaque
                  && ContentCutFor(opaque: true, faded: true, blended: false, coverage: false, envAlpha: false, ownAlpha: false) == CasterCut.OpaqueFade
                  // ...a cut-out's alpha is a blend weight only where the draw blends by it: a leaf is cut and never dithered
                  // on its own alpha, glass and a blended or faded content stage are
                  && MaskCutFor(CasterCut.Cutout, weighs: false) == CasterCut.Cutout
                  && MaskCutFor(CasterCut.Cutout, weighs: true) == CasterCut.Graded
                  && MaskCutFor(CasterCut.EnvAlpha, weighs: true) == CasterCut.EnvAlpha
                  && MaskCutFor(CasterCut.Coverage, weighs: true) == CasterCut.Coverage
                  && ContentCutFor(opaque: false, faded: false, blended: true, coverage: false, envAlpha: false, ownAlpha: true) == CasterCut.Graded
                  && ContentCutFor(opaque: false, faded: true, blended: false, coverage: false, envAlpha: false, ownAlpha: true) == CasterCut.Graded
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
                  // the kind is a 3-bit key field at KeyCut (0..7)
                  && (int)CasterCut.OpaqueFade <= 7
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
        {   // #302: the vanish detector, which is the ONLY thing standing between a caster that stops casting
            // and the views it stood in keeping its shadow forever. It is a frame STAMP compared against a
            // previous-frame list -- no hash, no bucket, no eviction -- so what it has to get right is that a
            // slot present in both frames does not ghost and a slot present in only the first one does.
            int ghosts0 = _ghostCount; bool inv0 = _invalidate;
            _frameSeq = 7;
            _prevSlots[0] = 3; _prevSlots[1] = 9; _prevCount = 2;
            _liveStamp[3] = 7; _liveStamp[9] = 6;      // slot 3 collected this frame, slot 9 not
            AlloyRenderer.SelfCheckCasterSphere(3, 1f, 2f, 3f, 4f);
            AlloyRenderer.SelfCheckCasterSphere(9, 5f, 6f, 7f, 8f);
            _ghostCount = 0; _invalidate = false;
            VanishSweep();
            bool sweep = _ghostCount == 1 && _ghostCx[0] == 5f && _ghostR[0] == 8f && !_invalidate;
            // ...and one whose stored sphere was never written takes the blanket rather than ghosting a
            // zero-radius sphere that would invalidate nothing.
            AlloyRenderer.SelfCheckCasterSphere(9, 0f, 0f, 0f, 0f);
            _ghostCount = 0;
            VanishSweep();
            sweep &= _ghostCount == 0 && _invalidate;
            _frameSeq = 0; _prevCount = 0; _liveStamp[3] = 0; _liveStamp[9] = 0;
            AlloyRenderer.SelfCheckCasterSphere(3, 0f, 0f, 0f, 0f);
            _ghostCount = ghosts0; _invalidate = inv0;
            if (!sweep)
            { ok = false; log.Info("CasterPass.SelfCheck FAIL: the vanish sweep misses a caster that stopped casting (frozen shadows)"); }
        }
        if (ok)
        {   // #328: the predicate is ONE function for the full collect and the standing-list refresh. Pin
            // what it must say: a still caster is live but not a mover; one that starts moving is dynamic
            // AND a static-set event; one that keeps moving is dynamic only; an appearance is an event.
            int hold = _dynHold; Shadows.DynHold.V = 0;   // plain knob writes: nothing runs, nothing is written
            _frameSeq = 9; _moverCount = _dMoverCount = _sMoverCount = 0;
            _dynStamp[5] = 0; _dynStamp[6] = 0; _dynStamp[7] = 8;
            Admit(0, 5, skinned: false, appeared: false, recMoved: false, dangly: false, creature: false);
            Admit(1, 6, skinned: false, appeared: false, recMoved: true, dangly: false, creature: false);
            Admit(2, 7, skinned: false, appeared: false, recMoved: true, dangly: false, creature: false);
            Admit(3, 8, skinned: false, appeared: true, recMoved: false, dangly: false, creature: false);
            bool pred = _moverCount == 3 && _moverIdx[0] == 1 && _moverIdx[1] == 2 && _moverIdx[2] == 3
                        && _dMoverCount == 2 && _dMoverIdx[0] == 1 && _dMoverIdx[1] == 2
                        && _sMoverCount == 2 && _sMoverIdx[0] == 1 && _sMoverIdx[1] == 3
                        && !_liveDyn[0] && _liveDyn[1] && _liveStamp[8] == 9;
            // #336: the hold. At 4 frames a caster last moved 3 frames ago is still dynamic and no event;
            // one that last moved 5 frames ago flips back -- once -- and is a static event.
            Shadows.DynHold.V = 4; _moverCount = _dMoverCount = _sMoverCount = 0;
            _dynStamp[5] = 6; _dynStamp[6] = 4;
            Admit(0, 5, skinned: false, appeared: false, recMoved: false, dangly: false, creature: false);
            Admit(1, 6, skinned: false, appeared: false, recMoved: false, dangly: false, creature: false);
            pred &= _moverCount == 0 && _dMoverCount == 1 && _dMoverIdx[0] == 0 && _sMoverCount == 1 && _sMoverIdx[0] == 1
                    && _liveDyn[0] && !_liveDyn[1];
            Shadows.DynHold.V = hold;
            // First event removes a formerly static shape. Last two dynamic events only affect
            // the dynamic pass. All five must remain visible to the combined and event consumers.
            int[] events = { 0, 1, 2, 1, 3 };
            bool[] movingSet = { true, true, false, false };
            int prefix = StaticEventPrefix(events, events.Length, 1, movingSet);
            pred &= prefix == 3 && events[0] == 0 && !movingSet[events[1]] && !movingSet[events[2]]
                    && events[3] == 1 && events[4] == 1
                    && StaticEventPrefix(events, events.Length, events.Length, movingSet) == events.Length;
            _frameSeq = 0; _moverCount = _dMoverCount = _sMoverCount = 0; _mvMatrix = 0; _mvAppear = 0;
            for (int q = 5; q <= 8; q++) { _dynStamp[q] = 0; _liveStamp[q] = 0; _held.MoveHits[q] = 0; }
            _liveDyn[0] = _liveDyn[1] = _liveDyn[2] = false;
            if (!pred)
            { ok = false; log.Info("CasterPass.SelfCheck FAIL: the mover predicate misclassifies a caster (a shadow that stops tracking, or a static page that never re-bakes)"); }
        }
        if (ok)
        {   // #336: the refresh's visit set. Three still casters; slot 21's record changed
            // in the colour build, slot 22 was dynamic last frame, slot 20 nothing named -- so exactly two are
            // visited and the third keeps its verdict, and the refreshall A/B visits all three.
            // Off-device every ownership slot reads skinned (an unenrolled bone slot is 0), so the three
            // sit in the creature half; the visit set is the same question either way.
            _frameSeq = 12; _collectSeq = 3; _liveCount = 3;
            for (int q = 0; q < 3; q++)
            { _liveSlot[q] = 20 + q; _liveVao[q] = 0; _liveIdx[20 + q] = q; _liveIdxSeq[20 + q] = 3; _liveVisit[q] = 0; _liveDyn[q] = false; _liveOff[q] = false; _liveCreature[q] = true; _liveSkinned[q] = true; AlloyRenderer.SelfCheckCastOk(20 + q, true); }
            AlloyRenderer.ResetCasterTouched(); AlloyRenderer.NoteCasterTouched(21);
            _dPrevIdx[0] = 2; _dPrevCount = 1; _dynStamp[22] = 11;
            long visits = _visitSum, touched = _touchedSum; _visitSum = 0;
            bool part = Refresh() && _visitSum == 2 && _liveVisit[0] != 12 && _liveVisit[1] == 12 && _liveVisit[2] == 12
                        && !_liveDyn[0] && _moverCount == 2;   // two visited, both skinned = both movers
            Shadows.RefreshAll.V = true; _frameSeq = 13; _visitSum = 0;
            bool all = Refresh() && _visitSum == 3;
            // A flip off is a ghost and a zero-count entry, not a re-collect; a flip back on is an appearance.
            AlloyRenderer.SelfCheckCastOk(21, false); _frameSeq = 14; _ghostCount = 0;
            bool off = Refresh() && _liveOff[1] && _ghostCount == 1 && _moverCount == 2 && InList(20) && InList(21);
            AlloyRenderer.SelfCheckCastOk(21, true); _frameSeq = 15;
            bool on = Refresh() && !_liveOff[1] && _moverCount == 3;
            // ...and an off-flip outside the stage (a freed slot) reaches the list through the off queue.
            // ...queued as the LIVE index: the slot is re-pointed at a new entry before the refresh runs, and
            // it is the old entry that must go off.
            AlloyRenderer.SelfCheckCastOk(20, false); NoteSlotOff(20); _liveIdx[20] = 2; _frameSeq = 16; Shadows.RefreshAll.V = false;
            bool queued = Refresh() && _liveOff[0] && !_liveOff[2] && _offN == 0;
            _liveIdx[20] = 0;
            Shadows.RefreshAll.V = true;
            all &= off && on && queued;
            _touchedSum = touched;
            Shadows.RefreshAll.V = false; _frameSeq = 0; _collectSeq = 0; _liveCount = 0; _collectedAt = -1;
            _dPrevCount = 0; _moverCount = _dMoverCount = _sMoverCount = 0; _mvMatrix = 0; _mvBone = 0; _liveSum = 0; _moverSum = 0; _degenSum = 0;
            _visitSum = visits;
            for (int q = 0; q < 3; q++) { _dynStamp[20 + q] = 0; _liveStamp[20 + q] = 0; _liveDyn[q] = false; _liveVisit[q] = 0; _liveIdxSeq[20 + q] = 0; _liveOff[q] = false; _liveCreature[q] = false; _liveSkinned[q] = false; AlloyRenderer.SelfCheckCastOk(20 + q, false); }
            _ghostCount = 0;
            AlloyRenderer.ResetCasterTouched();
            // Before any collect (_collectSeq == 0) or after a repack drops the list (_liveCount == 0),
            // zero/stale _liveIdxSeq entries must neither claim membership nor enqueue into _offQ.
            NoteSlotOff(20);
            all &= !InList(20) && _offN == 0 && !_offOverflow;
            _collectSeq = 3; _liveIdxSeq[20] = 3; _liveIdx[20] = 0;
            NoteSlotOff(20);
            all &= !InList(20) && _offN == 0 && !_offOverflow;
            _collectSeq = 0; _liveIdxSeq[20] = 0;
            if (!part || !all)
            { ok = false; log.Info($"CasterPass.SelfCheck FAIL: the refresh visit set is wrong (partial {part}, all {all}) -- a caster's motion goes unseen, or the walk is O(world) again"); }
        }
        if (ok)
        {   // #286's staging, against what the dispatch and the draw stages read back out of it. Not a GL
            // call in sight: this is a memory layout shared with GLSL, and a field one slot over is a caster
            // baking at its neighbour's geometry.
            // #303: the source is an index range, the OWNERSHIP slot (word 3 -- the sphere the dispatch
            // culls and the baseInstance the depth stages read uDraw through) and the batch pair. A slot off
            // by one is a caster baking at another part's matrix, with nothing in the log.
            _liveCount = 2; _liveSkinned[0] = true; _liveSkinned[1] = false;
            for (int i = 0; i < 2; i++)
            {
                _liveIdxCount[i] = 30 + i; _liveFirst[i] = (uint)(100 + i); _liveBaseVert[i] = (uint)(7 + i);
                _liveCut[i] = CasterCut.Cutout; _liveSlot[i] = 4100 + i;
                _liveDyn[i] = i == 1;   // #305: the set flag, one of each, so a swap fails
            }
            CasterSrcRec* recs = stackalloc CasterSrcRec[2];
            uint* src = (uint*)recs;
            // CX-50: the WHOLE record, every word of it. Filled with a sentinel first, because stackalloc is
            // not zeroed and the staging array is not either: a word StageOne leaves alone is whatever the
            // last staging left there, which for a level's (count, first) is another mesh's geometry.
            for (int w = 0; w < 2 * CasterGather.SrcUints; w++) src[w] = 2989u;
            StageOne(recs, 0, 0, 0, 0); StageOne(recs, 1, 1, 1, 1);
            bool whole = sizeof(CasterSrcRec) == 11 * sizeof(uint);
            for (int w = 0; w < 2 * CasterGather.SrcUints; w++) whole &= src[w] != 2989u;
            StageOne(recs, 0, 0, 0, 0);
            _liveOff[1] = true; StageOne(recs, 1, 1, 1, 1);
            bool off = src[CasterGather.SrcUints] == 0;
            _liveOff[1] = false; StageOne(recs, 1, 1, 1, 1);
            bool pack = src[0] == 30 && src[1] == 100 && src[2] == 7 && src[3] == 4100 && src[4] == 0
                        && src[5] == 0 && src[6] == 0
                        && src[CasterGather.SrcUints] == 31
                        && src[CasterGather.SrcUints + 3] == 4101 && src[CasterGather.SrcUints + 4] == 1
                        && src[CasterGather.SrcUints + 5] == 1 && src[CasterGather.SrcUints + CasterGather.SetFlagWord] == 1
                        && off && whole
                        // CX-50: a caster with no coarse run of its own stages zeros, which is what makes
                        // every view's pick fall back to its base run rather than to a stale pair.
                        && src[CasterGather.Cnt1Word] == 0 && src[CasterGather.First1Word] == 0
                        && src[CasterGather.Cnt2Word] == 0 && src[CasterGather.First2Word] == 0;
            // SL1/SL2: the per-frame word rewrite, and the per-batch dynamic population it maintains. The
            // rewrite is what a frame does INSTEAD of re-reading all 37k staged draws, and the population is
            // what lets a view's set skip a batch outright -- both silent when wrong (a caster at another
            // frame's index count, a mover whose batch is never issued into its own page).
            _liveCount = 2; _liveSkinned[0] = false; _liveSkinned[1] = false;
            _gLen[0] = 1; _gLen[1] = 1; _gDynN[0] = 0; _gDynN[1] = 1;
            _liveOff[0] = false; _liveOff[1] = false;
            _liveDyn[0] = false; _liveDyn[1] = true;
            src[4] = 0; src[CasterGather.SrcUints + 4] = 1;              // each entry its own batch
            bool words = !WriteStagedWords(recs, 0, 0) && !WriteStagedWords(recs, 1, 1);   // already in step
            _liveDyn[0] = true;                                         // a still caster starts moving
            words &= WriteStagedWords(recs, 0, 0) && src[CasterGather.SetFlagWord] == 1 && _gDynN[0] == 1;
            _liveOff[0] = true;
            words &= WriteStagedWords(recs, 0, 0) && src[0] == 0 && _gDynN[0] == 1;   // off, still dynamic
            _liveDyn[0] = false; _liveOff[0] = false;
            words &= WriteStagedWords(recs, 0, 0) && src[0] == 30 && _gDynN[0] == 0;
            // ...and the skip: a batch with no dynamic caster is nothing to a dynamic view, a batch with
            // nothing else is nothing to a static view, and a mixed chunk skips neither.
            // batch 0 holds the still caster, batch 1 the mover.
            bool idle = BatchIdle(0, 1 << CasterGather.SetDynamic) && !BatchIdle(1, 1 << CasterGather.SetDynamic)
                        && !BatchIdle(0, 1 << CasterGather.SetStatic) && BatchIdle(1, 1 << CasterGather.SetStatic)
                        && !BatchIdle(0, 1 << CasterGather.SetAll) && !BatchIdle(1, 1 << CasterGather.SetAll)
                        && !BatchIdle(1, (1 << CasterGather.SetDynamic) | (1 << CasterGather.SetStatic));
            _gLen[0] = 0; _gLen[1] = 0; _gDynN[0] = 0; _gDynN[1] = 0;
            _liveCount = 0; _liveDyn[0] = false; _liveDyn[1] = false; _liveSkinned[0] = false; _liveSkinned[1] = false;
            if (!pack)
            { ok = false; log.Info("CasterPass.SelfCheck FAIL: the compute gather's staging drifted from the source the dispatch reads"); }
            if (!words)
            { ok = false; log.Info("CasterPass.SelfCheck FAIL: the per-frame staged-word rewrite does not track the live entry"); }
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

            // S8: the dynamic source is a VERBATIM copy of the staged movers -- same batch id, same output
            // base, same index range -- because that is the whole argument for dispatching over it: a survivor
            // lands in the region and the batch it would have landed in from the full source. A word of drift
            // here is a mover's shadow baked at another caster's geometry, and only its own page shows it.
            _liveCount = 2; _gN = 2;
            _liveDyn[0] = false; _liveDyn[1] = true;
            _liveOff[0] = false; _liveOff[1] = false;
            src[CasterGather.SetFlagWord] = 0u; src[CasterGather.SrcUints + CasterGather.SetFlagWord] = 1u;
            _gAt[0] = 0; _gAt[1] = 1;
            _dMoverIdx[0] = 1; _dMoverCount = 1;
            CasterSrcRec* dynRecs = stackalloc CasterSrcRec[2];
            uint* dyn = (uint*)dynRecs;
            for (int i = 0; i < 2 * CasterGather.SrcUints; i++) dyn[i] = 0xdeadu;
            int dm = CopyDynamicSource(recs, dynRecs);
            bool copy = dm == 1;
            for (int w = 0; w < CasterGather.SrcUints; w++)
                copy &= dyn[w] == src[CasterGather.SrcUints + w];   // the MOVER's record, word for word
            long missWas = _dSrcMiss;
            AuditDynamicSource(recs, dynRecs, dm);
            copy &= _dSrcMiss == missWas;   // one staged mover, one copied: no miss
            // ...and both directions of the audit actually fire. Missing: the copy drops the mover. Extra: it
            // takes a still caster, which the shader's set filter would reject but which means the copy walked
            // the wrong set -- the direction "would draw" on both sides cannot see.
            AuditDynamicSource(recs, dynRecs, 0);
            copy &= _dSrcMiss == missWas + 1;
            dyn[CasterGather.SetFlagWord] = 0u;
            AuditDynamicSource(recs, dynRecs, dm);
            copy &= _dSrcMiss == missWas + 3 && _dSrcExtra == 1;   // one for want != dyn, one for the extra
            dyn[CasterGather.SetFlagWord] = 1u;
            _dSrcExtra = 0;
            // ...and a mover the staging does not hold is skipped rather than copied as slot -1.
            _gAt[1] = -1;
            copy &= CopyDynamicSource(recs, dynRecs) == 0;
            _gAt[0] = 0; _gAt[1] = 0; _dMoverCount = 0; _gN = 0; _liveCount = 0;
            _liveDyn[1] = false;
            _dSrcMiss = missWas; _dSrcAudits = 0;
            if (!copy)
            { ok = false; log.Info("CasterPass.SelfCheck FAIL: the dynamic source is not a verbatim copy of the staged movers"); }
            // The rotation's write-after-read argument holds only above a floor of 2: at 1 no barrier stands
            // between a view's indirect reads and the next view's dispatch rewriting the same pair.
            if (CasterGather.Rotation < 2)
            { ok = false; log.Info("CasterPass.SelfCheck FAIL: the gather's buffer rotation is below 2, so a view's commands can be rewritten while its draws still source them"); }
        }
        // #100's face cull, brute-forced over the +X face (forward = +X, so t = dx and the pyramid is
        // |dy| <= dx, |dz| <= dx). The invariant that matters is one-directional: NOTHING inside the pyramid
        // may be culled. Admitting a little extra is the deliberate cost of a rotation-invariant test.
        for (int a = 1; a <= 12 && ok; a++)
            for (int b = -12; b <= 12 && ok; b++)
                for (int c = -12; c <= 12 && ok; c++)
                {
                    float dx = a, dy = b * a / 12f, dz = c * a / 12f;   // strictly inside: |dy|,|dz| <= dx
                    if (!FaceCulls(dx * dx + dy * dy + dz * dz, dx, 0f)) continue;
                    ok = false;
                    log.Info($"CasterPass.SelfCheck FAIL: face cull rejects ({dx},{dy},{dz}), inside the 90deg face");
                }
        // and it must still reject the obvious misses, else it is culling nothing at all
        if (ok && (!FaceCulls(100f, -10f, 0f) || !FaceCulls(101f, 1f, 0f)))
        { ok = false; log.Info("CasterPass.SelfCheck FAIL: face cull admits geometry behind or beside the face"); }
        // #336: the per-face event mask. Out of reach = no face; straight down +X = face 0 alone; a sphere
        // around the light = every face. A mask that drops a face is a mover shadow that never updates.
        if (ok && (FacesOf(Vector3.Zero, 10f, 20f, 0f, 0f, 1f) != 0 || FacesOf(Vector3.Zero, 10f, 5f, 0f, 0f, 0.1f) != 1
                   || FacesOf(Vector3.Zero, 10f, 0f, -5f, 0f, 0.1f) != 8 || FacesOf(Vector3.Zero, 10f, 0f, 0f, 0f, 1f) != AllFaces))
        { ok = false; log.Info("CasterPass.SelfCheck FAIL: the per-face event mask names the wrong faces"); }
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
        ok &= KeySafe(log);
        ok &= TailAppendSafe(log);
        ok &= MoverClusterSafe(log);
        ok &= DynBakeBudgetSafe(log);

        log.Info(ok
            ? "CasterPass.SelfCheck: passed"
            : $"CasterPass.SelfCheck: FAILED -- indirect/per-draw contract drifted (command {CmdBytes}B, " +
              "gl_BaseInstance-as-ownership-slot indexing); standing down");
        return ok;
    }

    /// <summary>Every field a batch key writes is one the grouping loop decodes, and back. Decoded from the field
    /// positions, not from the packing expression: a flag written above the mask name and read nowhere splits the
    /// list into batches identical to draw, and one read there and never written is a stage no frame reaches.</summary>
    private static bool KeySafe(ExtenderLog log)
    {
        const int tex = 4660, texOther = 9999, vao = 7, prim = 4, feat = (int)ShaderFeature.Content0 + 5;
        long solid = BatchKey(0, (int)CasterCut.Cutout, vao, prim);
        long cut = BatchKey(tex, (int)CasterCut.Cutout, vao, prim);
        long cutOtherTex = BatchKey(texOther, (int)CasterCut.Cutout, vao, prim);
        long cutEnv = BatchKey(tex, (int)CasterCut.EnvAlpha, vao, prim);
        long cutCov = BatchKey(tex, (int)CasterCut.Coverage, vao, prim);
        long content = BatchKey(StageContent, (int)CasterCut.Opaque, vao, prim, feat);
        long contentBlend = BatchKey(StageContentBlend, (int)CasterCut.Cutout, vao, prim, feat);
        // the window between the 32-bit payload and the (VAO, prim) pair: no field lives there, so no key may set it
        long spare = ((1L << KeyPrim) - 1) & ~0xffffffffL;
        bool ok = (solid & 0xffffffffL) == 0 && (cut & 0xffffffffL) == 0
                  // bindless masked casters with distinct textures coalesce into one batch when (cut, vao, prim) match,
                  // while distinct CasterCut kinds stay separated
                  && cut == cutOtherTex && cutEnv != cut && cutCov != cut && cutCov != cutEnv
                  && (content & 0xffffffffL) == feat && (contentBlend & 0xffffffffL) == feat
                  && (solid & spare) == 0 && (cut & spare) == 0 && (content & spare) == 0 && (contentBlend & spare) == 0
                  && StageOfKey(solid) == StageSolid && StageForTex(0) == StageSolid
                  && StageOfKey(cut) == StageMask && StageForTex(tex) == StageMask
                  && StageOfKey(cutEnv) == StageMask && StageOfKey(cutCov) == StageMask
                  && StageOfKey(content) == StageContent && IsContentStage(StageOfKey(content))
                  && StageOfKey(contentBlend) == StageContentBlend && IsContentStage(StageOfKey(contentBlend))
                  // stage ordering: solid < mask < content < contentBlend
                  && cut > solid && content > cut && contentBlend > content
                  && ((solid >> KeyVao) & 0xffff) == vao && ((solid >> KeyPrim) & 0xff) == prim
                  && ((solid >> KeyCut) & 7) == (long)CasterCut.Cutout
                  && ((cut >> KeyCut) & 7) == (long)CasterCut.Cutout
                  && ((cutEnv >> KeyCut) & 7) == (long)CasterCut.EnvAlpha
                  && ((cutCov >> KeyCut) & 7) == (long)CasterCut.Coverage
                  && ((content >> KeyCut) & 7) == (long)CasterCut.Opaque
                  && ((contentBlend >> KeyCut) & 7) == (long)CasterCut.Cutout;
        if (!ok) log.Info("CasterPass.SelfCheck FAIL: a caster batch key field is written and not decoded, or decoded "
                        + "and not written -- the draw loop would pick a stage no key can name");
        return ok;
    }

    /// <summary>Incremental tail appends open new batches without shifting earlier records, extend the last group
    /// when keys match, and respect tombstone / tail-group bounds while keeping dynamic-source audits exact.</summary>
    private static bool TailAppendSafe(ExtenderLog log)
    {
        int prevLive = _liveCount, prevGN = _gN, prevGroups = _gGroups, prevMasked = _gMasked, prevCreatures = _gCreatures;
        long prevMiss = _dSrcMiss, prevExtra = _dSrcExtra, prevAudits = _dSrcAudits;
        int prevDynCount = _dMoverCount;
        try
        {
            _gInc.ResetFull();
            CasterSrcRec* recs = stackalloc CasterSrcRec[8];
            CasterSrcRec* dynRecs = stackalloc CasterSrcRec[8];
            long keyA = BatchKey(0, (int)CasterCut.Cutout, AlloyRenderer.DbVaoBase, 0);
            long keyB = BatchKey(123, (int)CasterCut.Cutout, AlloyRenderer.DbVaoBase, 0);
            long keyC = BatchKey(456, (int)CasterCut.EnvAlpha, AlloyRenderer.DbVaoBase, 0);

            // Seed one standing group (group 0: 1 static solid caster at d=0).
            _liveCount = 4;
            for (int i = 0; i < 4; i++)
            {
                _liveSlot[i] = 100 + i;
                _liveIdxCount[i] = 30 + i * 3;
                _liveFirst[i] = (uint)(10 * i);
                _liveBaseVert[i] = (uint)i;
                _liveVao[i] = AlloyRenderer.DbVaoBase;
                _livePrim[i] = 0;
                _liveCut[i] = i == 3 ? CasterCut.EnvAlpha : CasterCut.Cutout;
                _liveOff[i] = false;
                _liveDyn[i] = i == 1 || i == 3;
                _liveSkinned[i] = i == 1;
                _gAt[i] = -1;
                _gDirtyMark[i] = false;
            }
            _gN = 1; _gGroups = 1; _gMasked = 0; _gCreatures = 0;
            _gStart[0] = 0; _gLen[0] = 1; _gDynN[0] = 0;
            _gVao[0] = AlloyRenderer.DbVaoBase; _gPrim[0] = 0; _gStage[0] = StageSolid; _gContent[0] = 0; _gTex[0] = 0; _gTexId[0] = default;
            _gCut[0] = CasterCut.Cutout; _gInc.GroupKey[0] = keyA;
            _gLive[0] = 0; _gKey[0] = keyA; _gAt[0] = 0;
            StageOne(recs, 0, 0, 0, 0);

            // Append two entries: live 1 with brand-new masked keyB, live 2 matching standing group 0's keyA (becomes
            // a tail group after keyB because AddKey sorts keyA < keyB -> keyA extends group 0 in place, then keyB opens group 1!).
            _gInc.EnsureAddCap(2);
            _gInc.AddLive[0] = 1; _gInc.AddKey[0] = keyB;
            _gInc.AddLive[1] = 2; _gInc.AddKey[1] = keyA;
            int appendFrom = -1;
            bool ok = AppendSortedTail(recs, 2, ref appendFrom)
                      && appendFrom == 1 && _gN == 3 && _gGroups == 2
                      && _gStart[0] == 0 && _gLen[0] == 2 && _gStart[1] == 2 && _gLen[1] == 1
                      && _gAt[0] == 0 && _gAt[2] == 1 && _gAt[1] == 2
                      && _gDynN[0] == 0 && _gDynN[1] == 1 && _gMasked == 1 && _gCreatures == 1
                      && _gInc.TailGroups == 1 && recs[0].Slot == 100u && recs[2].Batch == 1u && recs[2].OutBase == 2u;

            // Tombstone live 1 at d=2 and append live 3 with new masked keyC: dynamic audit must see live 3 alone.
            recs[2].IndexCount = 0u; recs[2].SetFlag = 0u; _gLive[2] = -1; _gAt[1] = -1; _gDynN[1]--; _gMasked--; _gCreatures--;
            _gInc.Tombstones++;
            _gInc.AddLive[0] = 3; _gInc.AddKey[0] = keyC;
            ok &= AppendSortedTail(recs, 1, ref appendFrom)
                  && appendFrom == 1 && _gN == 4 && _gGroups == 3 && _gAt[3] == 3
                  && _gStart[2] == 3 && _gLen[2] == 1 && _gDynN[2] == 1 && _gMasked == 1
                  && _gStage[1] == StageMask && _gCut[1] == CasterCut.Cutout && _gTex[1] == 0
                  && _gStage[2] == StageMask && _gCut[2] == CasterCut.EnvAlpha && _gTex[2] == 0;

            _dMoverIdx[0] = 3; _dMoverCount = 1;
            int dm = CopyDynamicSource(recs, dynRecs);
            long m0 = _dSrcMiss;
            AuditDynamicSource(recs, dynRecs, dm);
            ok &= dm == 1 && _dSrcMiss == m0 && dynRecs[0].Slot == 103u && dynRecs[0].Batch == 2u;

            if (!ok) log.Info("CasterPass.SelfCheck FAIL: incremental tail append or tombstone drifted from staging layout");
            return ok;
        }
        finally
        {
            for (int i = 0; i < 4; i++)
            {
                _gAt[i] = 0; _gLive[i] = 0; _gKey[i] = 0; _gLen[i] = 0; _gStart[i] = 0; _gDynN[i] = 0;
                _gStage[i] = 0; _gContent[i] = 0; _gTex[i] = 0; _gTexId[i] = default; _liveDyn[i] = false; _liveSkinned[i] = false; _liveOff[i] = false;
            }
            _gInc.ResetFull();
            _liveCount = prevLive; _gN = prevGN; _gGroups = prevGroups; _gMasked = prevMasked; _gCreatures = prevCreatures;
            _dMoverCount = prevDynCount;
            _dSrcMiss = prevMiss; _dSrcExtra = prevExtra; _dSrcAudits = prevAudits;
        }
    }

    /// <summary>Per-owner dynamic-mover aggregation, <c>shadow.dynmin</c> filtering, large-spread separation,
    /// conservative <see cref="EventFaceMask"/> / <see cref="CubeDynSphere"/> bounds, cube key stability across
    /// sub-mm wobble and flicker headroom, and the multi-tier dynamic cadence ladder.</summary>
    private static bool MoverClusterSafe(ExtenderLog log)
    {
        const int count = 15;
        int prevDynN = _dMoverCount, prevMoverN = _moverCount, prevSMoverN = _sMoverCount, prevGhostN = _ghostCount;
        int prevClDyn = _moverClusters.DynCount, prevClEv = _moverClusters.EvCount;
        long prevNan = _nanMovers;
        long prevHotSlots = HotSlots, prevHotSpheres = HotSpheres, prevHotEngulf = HotEngulf, prevHotRoam = HotRoam;
        float prevDynMin = Shadows.DynMin.V;
        var svCx = new float[count]; var svCy = new float[count]; var svCz = new float[count]; var svR = new float[count];
        var svObj = new int[count]; var svCr = new bool[count]; var svSk = new bool[count];
        var svDIdx = new int[count]; var svMIdx = new int[count];
        Array.Copy(_liveCx, svCx, count); Array.Copy(_liveCy, svCy, count);
        Array.Copy(_liveCz, svCz, count); Array.Copy(_liveR, svR, count);
        Array.Copy(_liveObj, svObj, count); Array.Copy(_liveCreature, svCr, count);
        Array.Copy(_liveSkinned, svSk, count);
        Array.Copy(_dMoverIdx, svDIdx, count); Array.Copy(_moverIdx, svMIdx, count);
        try
        {
            void Seed(int i, int owner, bool creature, float x, float y, float z, float r)
            {
                _liveObj[i] = owner; _liveCreature[i] = creature; _liveSkinned[i] = false;
                _liveCx[i] = x; _liveCy[i] = y; _liveCz[i] = z; _liveR[i] = r;
                _dMoverIdx[i] = i; _moverIdx[i] = i;
            }

            Shadows.DynMin.V = 0.5f;
            Seed(0, 42, true, 10f, 0f, 1f, 0.6f);          // creature 42 torso
            Seed(1, 42, true, 10f, 0f, 1.8f, 0.3f);        // creature 42 head
            Seed(2, 42, true, 9.4f, 0.2f, 1.2f, 0.35f);    // creature 42 arm
            Seed(3, 42, true, 10.8f, -0.3f, 1.1f, 0.5f);   // creature 42 weapon
            Seed(4, 42, false, 100f, 0f, 0f, 0.1f);        // sub-DynMin non-creature sharing owner 42: must drop before merge
            Seed(5, 77, false, 2f, 2f, 1f, 0.1f);          // sub-DynMin non-creature on own owner: must drop
            Seed(6, 88, false, 50f, 0f, 1f, 1f);           // non-creature >= DynMin: kept
            Seed(7, 99, true, -6f, 4f, 1f, 0.2f);          // creature < DynMin: kept
            Seed(8, 99, true, -5.5f, 4.2f, 1.4f, 0.4f);    // creature 99 sibling: merges with 7
            Seed(9, -1, true, 0f, 8f, 1f, 0.5f);           // no owner (-1): standalone
            Seed(10, 0, true, 0f, -8f, 1f, 0.5f);          // null owner (0): standalone
            Seed(11, 123, true, 0f, 0f, 5f, 0.5f);         // owner 123 anchor
            Seed(12, 123, true, 14f, 0f, 5f, 0.5f);        // owner 123 disconnected 14m away: > MaxClusterRadius -> standalone
            Seed(13, 123, true, 0.3f, 0f, 5f, 0.2f);       // owner 123 inside anchor -> absorbed
            Seed(14, 42, true, float.NaN, 0f, 0f, 0.5f);   // NaN mover: skipped & counted without poisoning owner 42

            _dMoverCount = count; _moverCount = count; _sMoverCount = 0; _ghostCount = 0;
            long nan0 = _nanMovers;
            BuildMoverClusters();

            // 7 expected spheres: owner 42 (1), owner 88 (1), owner 99 (1), unowned -1 (1), null 0 (1), owner 123 (2).
            bool ok = _moverClusters.DynCount == 7 && _moverClusters.EvCount == 7 && _nanMovers == nan0 + 1;
            for (int c = 0; c < _moverClusters.DynCount && ok; c++)
            {
                ref readonly MoverSphere s = ref _moverClusters.Dyn[c];
                ok &= float.IsFinite(s.Center.X + s.Center.Y + s.Center.Z + s.Radius)
                      && s.Radius <= MoverClusterState.MaxClusterRadius
                      && s.Center.X < 60f;
            }
            int[] qual = [0, 1, 2, 3, 6, 7, 8, 9, 10, 11, 12, 13];
            for (int q = 0; q < qual.Length && ok; q++)
            {
                int m = qual[q];
                var p = new Vector3(_liveCx[m], _liveCy[m], _liveCz[m]);
                bool covered = false;
                for (int c = 0; c < _moverClusters.DynCount && !covered; c++)
                {
                    ref readonly MoverSphere s = ref _moverClusters.Dyn[c];
                    covered = Vector3.Distance(p, s.Center) + _liveR[m] <= s.Radius + 1e-4f;
                }
                ok &= covered;
            }

            // EventFaceMask must cover every face any qualifying constituent part touches, and ignore filtered flames.
            int rawMask = 0;
            for (int q = 0; q < qual.Length; q++)
            {
                int m = qual[q];
                rawMask |= FacesOf(Vector3.Zero, 20f, _liveCx[m], _liveCy[m], _liveCz[m], _liveR[m]);
            }
            int clMask = EventFaceMask(Vector3.Zero, 20f);
            ok &= rawMask != 0 && (clMask & rawMask) == rawMask
                  && EventFaceMask(new Vector3(100f, 0f, 0f), 5f) == 0;

            // CubeDynSphere built from coarse clusters must contain every qualifying part in light reach.
            MoverBox* box = stackalloc MoverBox[DynSpheres];
            int boxes = 0;
            for (int c = 0; c < _moverClusters.DynCount; c++)
            {
                ref readonly MoverSphere s = ref _moverClusters.Dyn[c];
                float mr = 20f + s.Radius;
                if (s.Center.LengthSquared() <= mr * mr)
                    boxes = AddMoverBox(box, boxes, s.Center.X, s.Center.Y, s.Center.Z, s.Radius);
            }
            WriteDynSpheres(0, boxes, box, Vector3.Zero, 20f);
            ok &= boxes == 6;   // all 7 clusters except owner 88 at x=50
            ReadOnlySpan<Vector4> dynSph = MemoryMarshal.Cast<float, Vector4>(CubeDynSphere.AsSpan());
            for (int q = 0; q < qual.Length && ok; q++)
            {
                int m = qual[q];
                if (m == 6) continue;   // outside 20m reach
                bool inSphere = false;
                for (int s = 0; s < DynSpheres && !inSphere; s++)
                {
                    Vector4 sp = dynSph[s];
                    if (sp.W < 0f) continue;
                    float dx = _liveCx[m] - sp.X, dy = _liveCy[m] - sp.Y, dz = _liveCz[m] - sp.Z;
                    inSphere = MathF.Sqrt(dx * dx + dy * dy + dz * dz) + _liveR[m] <= sp.W + 1e-3f;
                }
                ok &= inSphere;
            }
            WriteDynSpheres(0, 0, box, Vector3.Zero, 20f);

            // Cube key stability (sub-mm wobble + flicker far hysteresis) and multi-tier dynamic cadence ladder.
            IntPtr idA = (IntPtr)1, idB = (IntPtr)2;
            ok &= !CubeKeyChanged(true, idA, Vector3.Zero, 10f, idA, new Vector3(0.5e-3f, 0f, 0f), 10f)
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

            if (!ok) log.Info("CasterPass.SelfCheck FAIL: per-owner mover clustering, cube key hysteresis, or cadence ladder drifted");
            return ok;
        }
        finally
        {
            Array.Copy(svCx, _liveCx, count); Array.Copy(svCy, _liveCy, count);
            Array.Copy(svCz, _liveCz, count); Array.Copy(svR, _liveR, count);
            Array.Copy(svObj, _liveObj, count); Array.Copy(svCr, _liveCreature, count);
            Array.Copy(svSk, _liveSkinned, count);
            Array.Copy(svDIdx, _dMoverIdx, count); Array.Copy(svMIdx, _moverIdx, count);
            _dMoverCount = prevDynN; _moverCount = prevMoverN; _sMoverCount = prevSMoverN; _ghostCount = prevGhostN;
            _moverClusters.DynCount = prevClDyn; _moverClusters.EvCount = prevClEv;
            _nanMovers = prevNan;
            HotSlots = prevHotSlots; HotSpheres = prevHotSpheres; HotEngulf = prevHotEngulf; HotRoam = prevHotRoam;
            Shadows.DynMin.V = prevDynMin;
        }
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
