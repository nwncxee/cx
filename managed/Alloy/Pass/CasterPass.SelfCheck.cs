using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Alloy;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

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

    /// <summary>Runs <paramref name="run"/> with the lightmap bake's cubes on <paramref name="vk"/> as a flush left them that found
    /// <paramref name="unmade"/> pipelines of its casters still to be made.</summary>
    internal static void WithBakeCubesForCheck(VkBackend vk, int unmade, Action run)
    {
        CasterVkState was = _vk;
        _vk = new CasterVkState { Dev = vk, Bake = new ImageId(1), DepthWaits = (1 << unmade) - 1 };
        try { run(); }
        finally { _vk = was; }
    }

    // Given shadow maps baked without a content pair's layered twin, which is on its way
    // When a worker is still at it, and when the pair is dropped before it comes
    // Then the maps wait for it, and in the second case bake once more and wait no longer, or every later load would wait with them
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void PendingContentSelfCheck(ExtenderLog log)
    {
        const string Vs = "cx_sc_stock_vs", Fs = "cx_fixcutpre";
        var check = new Checker(log, "CasterPass.PendingContentSelfCheck");
        (object pairs, bool invalidate) = (ContentPrograms.TakeForCheck(), _invalidate);
        VkBackend vk = VkBackend.Headless(log, 64);
        var s = new CasterVkState { Dev = vk };
        try
        {
            HostedFixture.Over(static n => n == Vs ? ContentStage.Stock.Vs : ContentStage.FixtureText(n), () =>
            {
                int feat = ContentPrograms.Register(Db.MtrDef.Parse(System.Text.Encoding.ASCII.GetBytes($"customshadervs {Vs}\ncustomshaderfs {Fs}\n"), "selfcheck"));
                bool? waits = null;
                for (int i = 0; waits == null && i < 8; i++)
                {
                    RustHost.ContentClear();
                    Asked(feat);
                    s.PendingContent.Add(feat);
                    VkPollPendingContent(vk, s);
                    bool kept = s.PendingContent.Remove(feat);
                    // a worker that was done before the maps looked says nothing about them
                    if (Asked(feat) == ContentPoll.Waiting) waits = kept;
                }
                check.Expect(waits == true, waits == null ? "precondition: the twin was never seen on its way" : "the maps do not wait for a twin that a worker is at");
                foreach ((string when, Action drop) in ((string, Action)[])
                    [("the module is left", static () => ContentPrograms.DropSpliced()), ("the content changes", static () => ContentPrograms.DropSpliced(keepWanted: true)),
                     ("all that was compiled is forgotten", RustHost.ContentClear)])
                {
                    check.Expect(Asked(feat) != ContentPoll.Unasked, $"precondition: the pair has a layered twin before {when}");
                    s.PendingContent.Add(feat);
                    drop();
                    _invalidate = false;
                    VkPollPendingContent(vk, s);
                    check.Expect(s.PendingContent.Count == 0 && _invalidate, $"{when}, and the maps still wait for a twin that nobody compiles");
                    s.PendingContent.Clear();
                }
                return true;
            });
        }
        finally
        {
            ContentPrograms.DropSpliced();
            ContentPrograms.PutBackForCheck(pairs);
            _invalidate = invalidate;
        }
        log.Info(check.Ok ? "CasterPass.PendingContentSelfCheck: passed" : "CasterPass.PendingContentSelfCheck: FAILED");

        static ContentPoll Asked(int feat)
        {
            ContentPrograms.Want(feat);
            ContentPrograms.EnsureWanted();
            return ContentPrograms.Ask(null, feat, ContentVariant.CasterLayer, out _, out _);
        }
    }

    /// <summary>An epoch's far plane holds while the camera's moves inside its band, and a frame whose cubes ran spends the
    /// epoch with no sun pass beside them: an interior's pages kept every face forced for good otherwise.</summary>
    private static bool ReceiverEpochHolds()
    {
        const float epoch = 45f + RxFarStep;
        if (RxFarLeft(45f, epoch) || RxFarLeft(epoch, epoch) || RxFarLeft(45f - RxFarStep, epoch)
            || !RxFarLeft(epoch + 0.1f, epoch) || !RxFarLeft(44.9f - RxFarStep, epoch) || !RxFarLeft(float.NaN, epoch)) return false;
        ref bool page = ref CasterBakes.PageOf[0].Baked;
        ref bool layer = ref CasterBakes.CascadeOf[0].MovingBaked;
        (bool sun, bool cube, bool pending, bool page, bool layer) was = (_sunRan, _cubeRan, _rxPending, page, layer);
        try
        {
            page = layer = true;
            (_sunRan, _cubeRan, _rxPending) = (false, true, true);
            ReceiverSpent();
            if (_rxPending || !page || layer) return false;
            (_sunRan, _cubeRan, _rxPending) = (true, false, true);
            ReceiverSpent();
            return !_rxPending && !page;
        }
        finally { (_sunRan, _cubeRan, _rxPending, page, layer) = was; }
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
                  // ...and both dither on the colour pass's blend weight, the record alpha included but for the fade before the camera
                  && CastMaskFs.Contains("float a = (uEnvAlpha != 0 ? 1.0 : t) * vAlpha;")
                  && CastMaskVs.Contains("vAlpha = CxCastAlpha(d.rot);") && CastLayerMaskVs.Contains("vAlpha = CxCastAlpha(d.rot);")
                  && AlloyRenderer.OwnedLitFsMain.Contains("float castA = coverage * CxCastAlpha(d.rot);")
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
        if (ok && !(ShouldConsumeInvalidate(sunRan: false, sunScanned: false, cubeRan: false, cubeScanned: false, coverRan: true, skyRan: false)
                    && ShouldConsumeInvalidate(sunRan: false, sunScanned: false, cubeRan: false, cubeScanned: false, coverRan: false, skyRan: true)
                    && !ShouldConsumeInvalidate(sunRan: false, sunScanned: false, cubeRan: false, cubeScanned: false, coverRan: false, skyRan: false)
                    && !ShouldConsumeInvalidate(sunRan: true, sunScanned: false, cubeRan: false, cubeScanned: false, coverRan: true, skyRan: false)
                    && !ShouldConsumeInvalidate(sunRan: false, sunScanned: false, cubeRan: true, cubeScanned: false, coverRan: true, skyRan: false)))
        { ok = false; log.Info("CasterPass.SelfCheck FAIL: night cover/sky flush leaves _invalidate stuck true or consumes it without a clean flush"); }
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
        {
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
        // the pad round a mover's ball (`caster_hot_pad`) is the shadow read's own reach, which the shader says
        if (ok && !(ShaderSource.Get("cx_localshadow.glsl").Contains("const float CX_LOCAL_NORMAL_OFFSET = 1.0;")
                    && ShaderSource.Get("cx_localshadow.glsl").Contains("const float CX_LOCAL_SLOPE_OFFSET = 0.75;")
                    && ShaderSource.Get("cx_localshadow.glsl").Contains("const float CX_LOCAL_SLOPE_MAX = 2.0;")))
        { ok = false; log.Info("CasterPass.SelfCheck FAIL: the shadow read reaches further than the room round a mover's ball"); }

        // CX-49: run unconditionally and last -- it names the pin that drifted, which the && chain above
        // would swallow.
        ok &= PcssCheck(log);

        log.Info(ok
            ? "CasterPass.SelfCheck: passed"
            : $"CasterPass.SelfCheck: FAILED -- indirect/per-draw contract drifted (command {CmdBytes}B, " +
              "gl_BaseInstance-as-ownership-slot indexing); standing down");
        return ok;
    }
}
