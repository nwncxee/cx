using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Order-independent transparency on Vulkan: <see cref="OitPass"/>'s weighted pair -- the blended class unsorted into
/// it, one composite over the scene colour -- then the batches that sat it out and the depth the class lays.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The pair's targets on one device, and the foliage stages' reflection; the composite's programs and
    /// pipelines, and the foliage stages' pipelines, are the Rust pass's (<c>cx_alloy::oit</c>).</summary>
    private sealed class VkOitState
    {
        public VkBackend? Dev;
        public ImageId Accum, Reveal, FrontDepth, FolAlbedo, FolNormal;
        public int W, H, FolW, FolH;
        /// <summary>The fused composite's group side on this device, its text built with it.</summary>
        public int Group;
        /// <summary>Deferred once-per-pixel foliage lighting compute stages (<c>cx_oitfol_cs</c>), scalar and wave-lockstep:
        /// the bind plan and loose block of the stage whose pipeline Rust holds.</summary>
        public VkDefStage? FolLight, FolWave;
        public int FrontDepthMoves;
        public bool FrontDepthCleared, FolTried, FolWaveFailed;
    }

    private static VkOitState _vkOit = new();

    /// <summary>Drop the compiled Vulkan OIT resolve program and pipelines on <paramref name="vk"/> while preserving OIT targets.</summary>
    private static void VkOitDropPrograms(VkBackend vk)
    {
        VkOitState o = _vkOit;
        if (o.Dev != vk) return;
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassOit);
        o.FolLight = null;
        o.FolWave = null;
        o.FolTried = false;
        o.FolWaveFailed = false;
    }

    /// <summary>Does the blended range go through the pair this frame? GL's gate -- something blended, no capture,
    /// <see cref="OitPass.OrderFree"/> -- and the pair and resolve made at the render size.</summary>
    private static bool VkOitArm(VkBackend vk, int w, int h, ExtenderLog log)
    {
        if (_vkOit.Dev != vk) _vkOit = new VkOitState { Dev = vk, Group = VkHdrSpaceGroupFor(vk.Caps.MaxComputeInvocations) };
        if (_gBlendEnd <= _gOpaqueEnd || _capturing || !OitPass.OrderFree) return false;
        return VkOitReady(vk, w, h, log);
    }

    /// <summary>The pair and the composite made at the render size on <paramref name="vk"/>, whatever the frame holds.</summary>
    private static bool VkOitReady(VkBackend vk, int w, int h, ExtenderLog log)
    {
        VkOitState o = _vkOit;
        if (o.Dev != vk) _vkOit = o = new VkOitState { Dev = vk, Group = VkHdrSpaceGroupFor(vk.Caps.MaxComputeInvocations) };
        // the composite and its two pipelines, made once; Rust says a refusal once, and the class keeps its route's order
        RustAlloyOitOut r;
        RustHost.cxrs_alloy_oit_arm(vk.Handle, &r);
        if (r.Status == RustHost.PassNeedPrograms)
        {
            VkOitLoad(vk, r.Need, log);
            RustHost.cxrs_alloy_oit_arm(vk.Handle, &r);
        }
        if (r.Status != RustHost.PassReady) return false;
        if (o.Accum.IsNull || o.W != w || o.H != h)
        {
            vk.Destroy(o.Accum); vk.Destroy(o.Reveal); vk.Destroy(o.FrontDepth);
            vk.Destroy(o.FolAlbedo); vk.Destroy(o.FolNormal);
            o.FolAlbedo = default; o.FolNormal = default;
            o.FolW = 0; o.FolH = 0;
            o.Accum = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, w, h, 1, 1, 1, 1,
                                                   ImageUse.Sampled | ImageUse.ColorTarget | ImageUse.Storage, "vk oit accum", AliasLanes.Wide));
            o.Reveal = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R16F, w, h, 1, 1, 1, 1,
                                                    ImageUse.Sampled | ImageUse.ColorTarget, "vk oit reveal", AliasLanes.Second));
            o.FrontDepth = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.D32F, w, h, 1, 1, 1, 1,
                                                        ImageUse.Sampled | ImageUse.DepthTarget | ImageUse.CopyDst,
                                                        "vk oit front depth"));
            o.W = w; o.H = h;
            o.FrontDepthCleared = false;
            o.FrontDepthMoves = vk.MovesOf(o.FrontDepth);
        }
        return !o.Accum.IsNull && !o.Reveal.IsNull && !o.FrontDepth.IsNull;
    }

    /// <summary>The composite's stages Rust asked for, built and handed over: each slot ends loaded or refused, so
    /// the next call does not ask again. Cold: once per device and shader reload.</summary>
    private static void VkOitLoad(VkBackend vk, byte need, ExtenderLog log)
    {
        if ((need & (1 << RustHost.OitSlotResolve)) != 0)
            PostChainVk.LoadReflected(vk, RustHost.PassOit, RustHost.OitSlotResolve, VkOitSource(RustHost.OitSlotResolve), last: true, log);
        if ((need & (1 << RustHost.OitSlotReact)) != 0)
            PostChainVk.LoadReflected(vk, RustHost.PassOit, RustHost.OitSlotReact, VkOitSource(RustHost.OitSlotReact), last: true, log);
        if ((need & (1 << RustHost.OitSlotComposite)) != 0)
        {
            const string label = "vk oit resolve compute";
            byte[]? cs = VulkanToolchain.Compile(VkBackend.Translate(VkOitResolveText(_vkOit.Group)), label, ShaderStage.Compute, out string error);
            if (cs == null) log.Always($"AlloyRenderer: {label} did not compile -- {error}");
            VkOitLoadCs(vk, RustHost.OitSlotComposite, cs ?? [], last: true);
        }
        vk.WakeLinkerIfQueued();
    }

    /// <summary>The composite's full-screen program for <paramref name="slot"/>: the resolve, or its reactive mask alone.</summary>
    private static PostChainVk.PostSource VkOitSource(byte slot)
        => slot == RustHost.OitSlotResolve
            ? new(PostChain.FullscreenVs, OitPass.OitResolveFs, "oit resolve")
            : new(PostChain.FullscreenVs, ShaderStages.WithDefine(OitPass.OitResolveFs, "CX_OIT_REACT_ONLY 1"), "oit reactive");

    /// <summary>The compute composite at workgroup side <paramref name="group"/>, in Vulkan GLSL.</summary>
    private static string VkOitResolveText(int group)
        => ShaderStages.WithDefine(ShaderResource.Tokens(ShaderSource.Get("cx_oitresolve_cs.glsl")), $"CX_OITRESOLVE_GROUP {group}");

    /// <summary>A compute stage's SPIR-V into Rust's slot; empty is a refusal (for good under <paramref name="last"/>).</summary>
    private static bool VkOitLoadCs(VkBackend vk, byte slot, byte[] spirv, bool last)
    {
        fixed (byte* p = spirv)
            return RustHost.cxrs_alloy_program_load(vk.Handle, RustHost.PassOit, slot, p, (nuint)spirv.Length, null, 0,
                                                    last ? (byte)1 : (byte)0) == 0;
    }

    /// <summary><c>cx_oitfol_cs</c> (with <paramref name="define"/>) built into Rust's <paramref name="slot"/>, its
    /// reflection kept here; null, and the slot refused, when it did not build.</summary>
    private static VkDefStage? VkOitFolBuild(VkBackend vk, byte slot, string? define, string label, ExtenderLog log)
    {
        VkDefStage? st = VkDefBuild(vk, ShdOitFolCs, define, label, log, ShaderResource.Override(ShdOitFolCs, log), out _, default,
                                    (spirv, last) => VkOitLoadCs(vk, slot, spirv, last));
        if (st == null) VkOitLoadCs(vk, slot, [], last: true);
        return st;
    }

    /// <summary><c>cx_oitresolve_cs</c>'s push constant, as Rust pushes it (the foliage golden records the stage itself).</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct VkOitResolvePush { public int DisplayBlend; }

    /// <summary>The accumulation's own pass, gathered for Rust: the pair cleared to (0, 1) — plus the aliased foliage
    /// albedo/normal pair cleared to 0 when deferred foliage lighting is active — against the scene depth tested and
    /// not written (the accumulation range masks depth, so the snapshot stays fresh).</summary>
    private static bool VkOitFlush(CommandList cl, VkColourState s, int arena0, int w, int h, bool foliage, bool indirect)
    {
        VkOitState o = _vkOit;
        ReadOnlySpan<ColorAttachment> quad =
        [
            new(o.Accum, 0, 0, LoadOp.Clear, StoreOp.Store, Vector4.Zero),
            new(o.Reveal, 0, 0, LoadOp.Clear, StoreOp.Store, Vector4.One),
            new(o.FolAlbedo, 0, 0, LoadOp.Clear, StoreOp.Store, Vector4.Zero),
            new(o.FolNormal, 0, 0, LoadOp.Clear, StoreOp.Store, Vector4.Zero),
        ];
        var depth = new DepthAttachment(s.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear);
        return VkWorldFlush(cl, s, arena0, foliage ? quad : quad[..2], in depth, w, h, indirect, CullPassVk.PhaseColour, writesDepth: false);
    }

    /// <summary>True when at least one eligible <see cref="WashFoliage"/> batch sits in the blended range and the
    /// deferred foliage targets (<c>oFolAlbedo</c> on <see cref="AliasLanes.Record"/>, <c>oFolNormal</c> on
    /// <see cref="AliasLanes.Narrow"/>) and <c>cx_oitfol_cs</c> pipeline are ready on <paramref name="vk"/>.</summary>
    private static bool VkOitFoliageActive(VkBackend vk, int w, int h, ExtenderLog log)
    {
        VkOitState o = _vkOit;
        if (o.Dev != vk) return false;
        VkProg? folProg = _vkc.Progs[(int)VkPrograms.Id.LitOitFoliage];
        if (folProg == null || !folProg.OitFoliage) return false;
        bool any = false;
        for (int g = _gOpaqueEnd; g < _gBlendEnd; g++)
        {
            if (_gWash[g] == WashFoliage && _gLit[g] && !ShaderFeatures.IsContent(_gFeat[g]) && !_gDecal[g]
                && !Issue.SitsOitOut(false, _gSrc[g], _gDst[g]))
            {
                any = true;
                break;
            }
        }
        if (!any) return false;
        if (!o.FolTried)
        {
            o.FolTried = true;
            o.FolLight = VkOitFolBuild(vk, RustHost.OitSlotFoliage, null, "vk oit foliage light", log);
            if (o.FolLight == null)
                log.Always("AlloyRenderer: the Vulkan OIT foliage lighting stage was REFUSED (logged above) -- "
                         + "soft-alpha foliage stays on forward LitBlended this session");
        }
        if (o.FolLight == null) return false;
        if (vk.WaveOps && Lighting.DeferredWave.V && o.FolWave == null && !o.FolWaveFailed)
        {
            o.FolWave = VkOitFolBuild(vk, RustHost.OitSlotFoliageWave, VkDefWave, "vk oit foliage light (wave)", log);
            if (o.FolWave == null) o.FolWaveFailed = true;
        }
        if (o.FolAlbedo.IsNull || o.FolNormal.IsNull || o.FolW != w || o.FolH != h)
        {
            vk.Destroy(o.FolAlbedo); vk.Destroy(o.FolNormal);
            o.FolAlbedo = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, w, h, 1, 1, 1, 1,
                                                       ImageUse.Sampled | ImageUse.ColorTarget, "vk oit foliage albedo", AliasLanes.Record));
            o.FolNormal = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, w, h, 1, 1, 1, 1,
                                                       ImageUse.Sampled | ImageUse.ColorTarget, "vk oit foliage normal", AliasLanes.Narrow));
            o.FolW = w; o.FolH = h;
        }
        return !o.FolAlbedo.IsNull && !o.FolNormal.IsNull;
    }

    /// <summary>Light the weighted-average foliage surface accumulated in <c>o.FolAlbedo</c>/<c>o.FolNormal</c> once
    /// per covered pixel (<c>cx_oitfol_cs</c>) and add the weighted lit colour into <c>o.Accum</c> ahead of OIT resolve.</summary>
    private static bool VkOitFoliageLight(VkBackend vk, CommandList cl, VkColourState s, in Matrix4x4 vp, in Matrix4x4 view,
                                          in Matrix4x4 proj, int* viewport, float near, float far, BufferId slots,
                                          bool displayBlend, ExtenderLog log)
    {
        VkOitState o = _vkOit;
        int w = viewport[2], h = viewport[3];
        if (w <= 0 || h <= 0) return true;
        if (!Matrix4x4.Invert(vp, out Matrix4x4 invVp) || !Matrix4x4.Invert(view, out Matrix4x4 camToWorld)) return true;
        if (!VkDefEnsureBlock(vk)) return false;
        ReadOnlySpan<byte> rig = MemoryMarshal.AsBytes(AlloyLights.Staged);
        if (!VkDefLights(vk, cl, rig, AlloyLights.UploadGen, log)) return false;

        VkDefStage st = vk.WaveOps && Lighting.DeferredWave.V && o.FolWave != null ? o.FolWave : o.FolLight!;
        bool table = !VkClusterCounts.IsNull;
        bool volOn = _vkLightVol.FrameMap.W > 0f && !_vkLightVol.Image.IsNull;
        int lights = volOn ? _vkLightVol.FrameLive : AlloyLights.UploadedLights;

        int arena0 = s.ArenaUsed;
        Array.Clear(st.Block);
        LooseBlock.Capture(st.Members, st.Block);
        try
        {
            BindPass(st.L.Cubes, viewport, near, far);
            UploadMaterialModel(st.L.Material);
            LooseBlock.Set(st.L.LightOcc, [Lighting.HiddenLights.V ? 1f : 0f, GlossyRough]);
            LooseBlock.Set(st.L.LightVolMap, volOn ? _vkLightVol.FrameMap : Vector4.Zero);
            LooseBlock.Set(st.L.LightVolLive, volOn ? _vkLightVol.FrameLive : 0);
            LooseBlock.Set(st.L.SunMedia, 0f);
            LooseBlock.Set(st.L.DisplayBlend, displayBlend ? 1 : 0);
            if (st.L.Feat.Fog >= 0) UploadFog(st.L.Feat);
            SkyView.UploadLitVk(st.L.SkyVp, st.L.SkyTerm, VkSkyMap, capturing: false);
            Weather.UploadLit(st.L.Weather, st.L.WeatherLook, st.L.CoverVp, st.L.CoverLayer,
                              -1, -1, -1, st.L.WxEdge, -1, -1, -1, capturing: false);
            Weather.UploadMap(st.L.WxMapXf, st.L.WxMapP, capturing: false);
        }
        finally { LooseBlock.EndCapture(); }
        int loose = VkArena(st.Block);
        int pass = VkArenaPass();
        if (loose < 0 || pass < 0) return false;
        int len = (s.ArenaUsed - arena0 + 3) & ~3;
        if (len > 0) cl.UpdateBuffer(s.Arena, arena0, s.ArenaBytes.AsSpan(arena0, Math.Min(len, ArenaCap - arena0)));

        // the deferred block and the walk's dispatch, recorded by Rust over the stage's set 0
        var f = new RustAlloyOitFoliageFrame
        {
            View = new RustAlloyDeferredView
            {
                InvVp = invVp, Proj = proj, View = view, Eye = camToWorld.Translation,
                X = viewport[0], Y = viewport[1], W = w, H = h,
            },
            Albedo = o.FolAlbedo.Value, Normal = o.FolNormal.Value, W = w, H = h, Lights = lights,
            TilesKnob = Lighting.DeferredTiles.V ? (byte)1 : (byte)0, Table = table ? (byte)1 : (byte)0,
            Wave = st == o.FolWave ? (byte)1 : (byte)0,
        };
        Span<BufferBinding> ub = stackalloc BufferBinding[(int)UboSlots.Budget];
        Span<BufferBinding> sb = stackalloc BufferBinding[(int)SsboSlots.Budget];
        Span<ImageBinding> tb = stackalloc ImageBinding[(int)VkBackend.SampledSlots];
        Span<ImageBinding> ib = stackalloc ImageBinding[(int)VkBackend.ImageSlots];
        var bs = new VkDefSetMem(ub, sb, tb, ib);
        RustAlloyOitOut r;
        fixed (BufferBinding* pu = ub, ps = sb)
        fixed (ImageBinding* pt = tb, pi = ib)
        {
            bs.Pu = pu;
            bs.Ps = ps;
            bs.Pt = pt;
            bs.Pi = pi;
            RustAlloyFogBindSet set = VkDefSet(ref bs, 0, st, o.Accum, default, loose, pass, slots, depthOn: false,
                                               lightVol: volOn ? _vkLightVol.Image : default,
                                               folAlbedo: o.FolAlbedo, folNormal: o.FolNormal);
            RustHost.cxrs_alloy_oit_foliage(vk.Handle, &f, &set, &r);
        }
        if (r.Status == RustHost.PassNeedPrograms)
        {
            // the stage went with a reload Rust saw first: built again next frame, the foliage unlit this one
            o.FolTried = false;
            o.FolLight = o.FolWave = null;
            o.FolWaveFailed = false;
            return true;
        }
        if (r.Status != RustHost.PassRecorded) return false;
        cl.AppendRust(r.Bytes);
        VkBindTally.Count(VkBindBy.Compute, r.Binds);
        return true;
    }

    /// <summary>The composite over the scene colour, recorded by Rust: the fused compute stage when nothing sat the
    /// pair out and no visualiser shows it (with the reactive mask drawn after it under FSR or TAA), else one graphics
    /// pass into the scene colour and the mask, behind the scene colour's step into display space where Rust says.
    /// <paramref name="disp"/> answers whether the hosted batches blend in display space, <paramref name="hdrDisplayed"/>
    /// whether the step was recorded here. False when the composite could not be recorded.</summary>
    private static bool VkOitResolve(VkBackend vk, CommandList cl, VkColourState s, int w, int h, bool drew, bool oitDisp,
                                     ref bool disp, ref bool hdrDisplayed, ExtenderLog log)
    {
        VkOitState o = _vkOit;
        var f = new RustAlloyOitFrame
        {
            Accum = o.Accum.Value, Reveal = o.Reveal.Value, Hdr = s.Hdr.Value, React = s.React.Value, Raw = s.Raw.Value,
            StandIn2D = VkStandIn2D.Value, StandIn3D = VkStandIn3D.Value, W = w, H = h, Seq = PostChainVk.Gen, Group = o.Group,
            Viz = OitPass.Viz, OitOut = s.OitOut, Drew = drew ? (byte)1 : (byte)0,
            BlendDepth = _blendDepth && _prepassFeat ? (byte)1 : (byte)0, OitDisp = oitDisp ? (byte)1 : (byte)0,
            ReactWanted = Fsr.On || PostChain.TaaOn ? (byte)1 : (byte)0,
        };
        RustAlloyOitOut r = default;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < VkFogMaxRounds; round++)
        {
            f.LastTry = lastTry ? (byte)1 : (byte)0;
            RustHost.cxrs_alloy_oit_resolve(vk.Handle, &f, &r);
            if (r.Status == RustHost.PassNeedPrograms) VkOitLoad(vk, r.Need, log);
            else if (r.Status != RustHost.PassNeedRoom || !vk.MakeRoom(32 << 10, ref evictions, ref lastTry)) break;
        }
        disp = (r.Display & RustHost.OitDisplayHosted) != 0;
        if (r.Status == RustHost.PassIdle) return true;
        if (r.Status != RustHost.PassRecorded) return false;
        hdrDisplayed = (r.Display & RustHost.OitDisplayFirst) != 0;
        if (hdrDisplayed) VkHdrToDisplayAhead(vk, cl, s, w, h, r.Bytes);
        cl.BeginLabel("oit resolve"u8);
        if (hdrDisplayed) cl.Append(s.Side!);
        else cl.AppendRust(r.Bytes);
        VkBindTally.Count(VkBindBy.Post, r.Binds);
        cl.EndLabel();
        return true;
    }

    /// <summary>Alpha floor for the OIT front-depth anchor: dense foliage interiors above it anchor the exponential
    /// depth decay in <c>cx_oitout.glsl</c>, while soft fringes and translucent veils below it leave layers behind
    /// them free to blend.</summary>
    internal const float OitFrontDepthCut = 0.50f;

    /// <summary>Does a blended batch anchor <c>uOitDepth</c> in <see cref="VkOitFrontDepth"/>? Only depth-laying,
    /// OIT-resident batches that actually write colour into the accumulation buffer: ground decals are skipped while
    /// <see cref="VkDecalPass"/> is live because their on-surface fragments discard in OIT (<c>uDecal == 2</c>),
    /// which would otherwise anchor <c>uOitDepth</c> with no colour and black out washes buried past
    /// <c>CX_OIT_BURIED</c> at grazing angles.</summary>
    internal static bool OitFrontDepthDrawsBatch(bool laysDepth, bool sitsOitOut, bool decal, bool decalsLive)
        => laysDepth && !sitsOitOut && !(decal && decalsLive);

    /// <summary>Nearest dense blended depth ahead of OIT accumulation, sampled through <c>uOitDepth</c> so lower
    /// crown layers behind a dense upper leaf cannot bleed through it. Seeded with the scene depth, so foliage behind a wall
    /// fails early: a blended fragment that passes the scene test lies nearer than that depth, so the decay sees no change.</summary>
    private static void VkOitFrontDepth(CommandList cl, VkColourState s, int w, int h,
                                        in Matrix4x4 vp, int* viewport, float near, float far, bool indirect)
    {
        VkOitState o = _vkOit;
        if (s.Dev!.MovedBack(ref o.FrontDepthMoves, o.FrontDepth)) o.FrontDepthCleared = false;
        int arena0 = s.ArenaUsed;
        var b = new VkBound { Tex = -1 };
        bool any = false;
        VkWorldBegin(WorldKindOitFront);
        if (_prepassFeat)
        {
            VkProg p = s.Progs[(int)VkPrograms.Id.DepthFeat]!;
            BufferId slots = indirect ? CullPassVk.Slots(CullPassVk.PhaseColour) : s.Slots;
            var depth = new DepthState(true, true, WorldDepth.NearerOrEqual);
            float pull = WorldDepth.Pull(near, far);
            var push = new VkBatchPush { AlphaCut = OitFrontDepthCut };
            bool decalsLive = _vkDecals.Live;
            for (int g = _gOpaqueEnd; g < _gBlendEnd; g++)
            {
                bool sitsOut = Issue.SitsOitOut(Issue.BlendedAlphaHost(_gLit[g], _gFeat[g]), _gSrc[g], _gDst[g]);
                if (!OitFrontDepthDrawsBatch(BlendLaysDepth(g), sitsOut, _gDecal[g], decalsLive)) continue;
                if (!any)
                {
                    cl.CopyImage(new CopyImageCmd(s.Depth, new ImageRegion(0, 0, 0, 0), o.FrontDepth, new ImageRegion(0, 0, 0, 0), w, h, 1));
                    any = true;
                }
                push.Pull = WashPulls(_gWash[g]) ? pull : 0f;
                VkWorldBatch(ref b, p, g, VkTargets.OitDepth, 0, depth, VkRaster(g), slots, 0, in push, in vp, viewport,
                             near, far, indirect);
            }
        }
        // the seeded copy with the class's depth over it, or with no batch a clear the next frames can keep
        if (any || !o.FrontDepthCleared)
        {
            var front = new DepthAttachment(o.FrontDepth, 0, 0, any ? LoadOp.Load : LoadOp.Clear, StoreOp.Store, WorldDepth.Clear);
            bool recorded = VkWorldFlush(cl, s, arena0, default, in front, w, h, indirect, CullPassVk.PhaseColour);
            o.FrontDepthCleared = !any && recorded;
        }
        else VkWorldAbandon(arena0);
        ReadOnlySpan<ImageId> read = [o.FrontDepth];
        cl.ReadImages(read);
    }

    /// <summary>The depth the blended class lays once the composite is down, as GL's sweep lays it: the colour phase's
    /// draws through the depth-feature program, colour masked, inside the forward pass. True when at least one batch drew.</summary>
    private static bool VkBlendDepth(ref VkBound b, in Matrix4x4 vp, int* viewport, float near, float far, bool indirect)
    {
        if (!_blendDepth || !_prepassFeat) return false;
        VkColourState s = _vkc;
        VkProg p = s.Progs[(int)VkPrograms.Id.DepthFeat]!;
        BufferId slots = indirect ? CullPassVk.Slots(CullPassVk.PhaseColour) : s.Slots;
        var depth = new DepthState(true, true, WorldDepth.NearerOrEqual);
        float pull = WorldDepth.Pull(near, far);
        var push = new VkBatchPush();
        bool any = false;
        for (int g = _gOpaqueEnd; g < _gBlendEnd; g++)
        {
            if (!BlendLaysDepth(g)) continue;
            if (Issue.SitsOitOut(Issue.BlendedAlphaHost(_gLit[g], _gFeat[g]), _gSrc[g], _gDst[g])) continue;
            push.AlphaCut = AlloyClasses.Discard(_gCls[g]);
            push.Pull = WashPulls(_gWash[g]) ? pull : 0f;
            if (VkWorldBatch(ref b, p, g, VkTargets.ForwardDepth, 0, depth, VkRaster(g), slots, 0, in push, in vp, viewport,
                             near, far, indirect))
                any = true;
        }
        return any;
    }
}
