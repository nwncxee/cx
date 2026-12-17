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
    /// <summary>The pair and the resolve on one device.</summary>
    private sealed class VkOitState
    {
        public VkBackend? Dev;
        public ImageId Accum, Reveal, FrontDepth, FolAlbedo, FolNormal;
        public int W, H, FolW, FolH;
        public GuiVkProg? Resolve, ReactProg;
        /// <summary>The composite's blend, the plain one a <c>/alloy oitviz</c> view draws with,
        /// the fused compute composite (when <c>s.OitOut == 0</c>), and the reactive-only R8 pass.</summary>
        public PipelineId Blended, Plain, ResolveCs, ReactPipe;
        /// <summary>Deferred once-per-pixel foliage lighting compute stages (<c>cx_oitfol_cs</c>), scalar and wave-lockstep.</summary>
        public VkDefStage? FolLight, FolWave;
        public int Viz = -1, BlendDepth = -1, ReactBlendDepth = -1, ResolveCsGroup;
        public int FrontDepthMoves;
        public bool Tried, ComputeTried, Live, FrontDepthCleared, FolTried, FolWaveFailed, FolLive;
    }

    private static VkOitState _vkOit = new();

    /// <summary>Drop the compiled Vulkan OIT resolve program and pipelines on <paramref name="vk"/> while preserving OIT targets.</summary>
    private static void VkOitDropPrograms(VkBackend vk)
    {
        VkOitState o = _vkOit;
        if (o.Dev != vk) return;
        vk.Destroy(o.Blended); o.Blended = default;
        vk.Destroy(o.Plain); o.Plain = default;
        vk.Destroy(o.ResolveCs); o.ResolveCs = default;
        vk.Destroy(o.ReactPipe); o.ReactPipe = default;
        o.Resolve?.Destroy(vk); o.Resolve = null;
        o.ReactProg?.Destroy(vk); o.ReactProg = null;
        VkDefStageFree(vk, ref o.FolLight);
        VkDefStageFree(vk, ref o.FolWave);
        o.Tried = false;
        o.ComputeTried = false;
        o.FolTried = false;
        o.FolWaveFailed = false;
    }

    /// <summary>Does the blended range go through the pair this frame? GL's gate -- something blended, no capture,
    /// <see cref="OitPass.OrderFree"/> -- and the pair and resolve made at the render size.</summary>
    private static bool VkOitArm(VkBackend vk, int w, int h, ExtenderLog log)
    {
        VkOitState o = _vkOit;
        if (o.Dev != vk) _vkOit = o = new VkOitState { Dev = vk };
        if (_gBlendEnd <= _gOpaqueEnd || _capturing || !OitPass.OrderFree) return false;
        if (!o.Tried)
        {
            o.Tried = true;
            o.Resolve = PostChainVk.Program(vk, PostChain.FullscreenVs, OitPass.OitResolveFs, "oit resolve", q =>
            {
                o.Viz = q.Loc("uViz");
                o.BlendDepth = q.Loc("uBlendDepth");
            }, log);
            if (o.Resolve != null)
            {
                o.Blended = VkOitPipe(vk, o.Resolve, true);
                o.Plain = VkOitPipe(vk, o.Resolve, false);
            }
            if (o.Resolve == null || o.Blended.IsNull || o.Plain.IsNull)
            {
                vk.Destroy(o.Blended); o.Blended = default;
                vk.Destroy(o.Plain); o.Plain = default;
                o.Resolve?.Destroy(vk); o.Resolve = null;
                log.Always("AlloyRenderer: the Vulkan OIT resolve was REFUSED (logged above) -- the blended class draws in "
                         + "its route's order on Vulkan this session, which is not back to front");
            }
        }
        if (o.Resolve == null) return false;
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

    /// <summary>The resolve into the scene colour (weighted mean under ONE_MINUS_SRC_ALPHA / SRC_ALPHA, or unblended)
    /// and into the reactive mask, with the blended class's coverage (zero from the viz view).</summary>
    private static PipelineId VkOitPipe(VkBackend vk, GuiVkProg p, bool blend)
    {
        var d = new PipelineDesc { Vs = p.Vs, Fs = p.Fs, Label = blend ? "vk oit resolve" : "vk oit resolve viz" };
        d.Targets.ColorCount = 2;
        d.Targets.Colors[0] = Format.Rgba16F;
        d.Targets.Colors[1] = Format.R8;
        d.Targets.Samples = 1;
        if (blend)
            d.Blend[0] = new AttachmentBlend(true, BlendFactor.OneMinusSrcAlpha, BlendFactor.SrcAlpha,
                                             BlendFactor.OneMinusSrcAlpha, BlendFactor.SrcAlpha);
        d.Blend[1] = ReactiveBlend(OitPass.OitResolveFs.Contains("fragReact", StringComparison.Ordinal));
        return vk.CreatePipeline(in d);
    }

    /// <summary>Single-attachment R8 reactive-only pipeline paired with <see cref="VkOitResolveCompute"/> when FSR/TAA is active.</summary>
    private static PipelineId VkOitReactPipe(VkBackend vk, GuiVkProg p)
    {
        var d = new PipelineDesc { Vs = p.Vs, Fs = p.Fs, Label = "vk oit reactive" };
        d.Targets.ColorCount = 1;
        d.Targets.Colors[0] = Format.R8;
        d.Targets.Samples = 1;
        d.Blend[0] = ReactiveBlend(true);
        return vk.CreatePipeline(in d);
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct VkOitResolvePush { public int DisplayBlend; }

    /// <summary>Ensure the fused compute OIT composite (<c>cx_oitresolve_cs</c>) and its R8 reactive-only companion
    /// are compiled on <paramref name="vk"/>. False falls back to the classic <c>hdr to display</c> + graphics resolve path.</summary>
    private static bool VkOitComputeReady(VkBackend vk, ExtenderLog log)
    {
        VkOitState o = _vkOit;
        if (o.Dev != vk) return false;
        if (!o.ComputeTried)
        {
            o.ComputeTried = true;
            o.ResolveCsGroup = VkHdrSpaceGroupFor(vk.Caps.MaxComputeInvocations);
            string src = ShaderStages.WithDefine(ShaderResource.Tokens(ShaderSource.Get("cx_oitresolve_cs.glsl")),
                                                 $"CX_OITRESOLVE_GROUP {o.ResolveCsGroup}");
            o.ResolveCs = vk.CreateCompute(src, "vk oit resolve compute");
            o.ReactProg = PostChainVk.Program(vk, PostChain.FullscreenVs,
                                              ShaderStages.WithDefine(OitPass.OitResolveFs, "CX_OIT_REACT_ONLY 1"),
                                              "oit reactive", q => { o.ReactBlendDepth = q.Loc("uBlendDepth"); }, log);
            if (o.ReactProg != null) o.ReactPipe = VkOitReactPipe(vk, o.ReactProg);
            if (o.ResolveCs.IsNull || o.ReactProg == null || o.ReactPipe.IsNull)
            {
                vk.Destroy(o.ResolveCs); o.ResolveCs = default;
                vk.Destroy(o.ReactPipe); o.ReactPipe = default;
                o.ReactProg?.Destroy(vk); o.ReactProg = null;
                log.Always("AlloyRenderer: the Vulkan fused OIT compute resolve was REFUSED (logged above) -- "
                         + "falling back to the display-bracket graphics resolve");
            }
        }
        return !o.ResolveCs.IsNull && o.ReactProg != null && !o.ReactPipe.IsNull;
    }

    /// <summary>Fused OIT composite in compute when no blended batch sat OIT out (<c>s.OitOut == 0</c>) and viz is off:
    /// skips opaque pixels on the single <c>uReveal</c> fetch, fuses display-space blending in registers without
    /// touching <c>cx_hdrspace_cs</c>, and updates <c>s.React</c> via a reveal-only R8 pass when FSR/TAA is active.</summary>
    private static bool VkOitResolveCompute(CommandList cl, CommandList side, VkColourState s, int w, int h,
                                            bool displayBlend, ExtenderLog log)
    {
        VkOitState o = _vkOit;
        ReadOnlySpan<ImageId> read = [o.Accum, o.Reveal];
        cl.ReadImages(read);
        ReadOnlySpan<ImageBinding> sampled = [new(0, o.Accum, s.Raw), new(1, o.Reveal, s.Raw)];
        ReadOnlySpan<ImageBinding> storage = [new(0, s.Hdr)];
        var push = new VkOitResolvePush { DisplayBlend = displayBlend ? 1 : 0 };
        cl.SetPipeline(o.ResolveCs);
        VkBindTally.Count(VkBindBy.Post);
        cl.BindSet(0, new BindSet(default, default, sampled, storage));
        cl.PushConstants(0, MemoryMarshal.AsBytes(new ReadOnlySpan<VkOitResolvePush>(in push)));
        int grp = o.ResolveCsGroup;
        cl.Dispatch((w + grp - 1) / grp, (h + grp - 1) / grp);

        if (Fsr.On || PostChain.TaaOn)
        {
            GuiVkProg p = o.ReactProg!;
            side.Reset();
            int arena0 = s.ArenaUsed;
            Array.Clear(p.Block);
            LooseBlock.Capture(p.Members, p.Block);
            LooseBlock.Set(o.ReactBlendDepth, _blendDepth && _prepassFeat ? 1 : 0);
            LooseBlock.EndCapture();
            int at = p.Block.Length == 0 ? 0 : VkArena(p.Block);
            if (at < 0) return false;
            Span<BufferBinding> ubo = stackalloc BufferBinding[1];
            Span<ImageBinding> img = stackalloc ImageBinding[2];
            int nu = 0, ni = 0;
            foreach (VkOpaque op in p.Opaques)
            {
                if (op.Set != 0) continue;
                if (op.Kind == VkBindKind.UniformBlock && nu < ubo.Length) ubo[nu++] = new BufferBinding(op.Binding, s.Arena, at, p.Block.Length);
                else if (op.Kind == VkBindKind.Sampled && ni < img.Length)
                    img[ni++] = new ImageBinding(op.Binding, op.Name == "uAccum" ? o.Accum : o.Reveal, s.Raw);
            }
            side.SetPipeline(o.ReactPipe);
            side.SetViewport(0, 0, w, h);
            VkBindTally.Count(VkBindBy.Post);
            side.BindSet(0, new BindSet(ubo[..nu], default, img[..ni], default));
            side.Draw(3);
            ReadOnlySpan<ColorAttachment> react = [VkReactiveAttach(s)];
            VkFlushPass(cl, side, arena0, new RenderPassDesc(react), writesDepth: false);
        }

        if (!o.Live)
        {
            o.Live = true;
            log.Always($"AlloyRenderer: the Vulkan OIT is LIVE at {w}x{h} -- the blended class unsorted into the weighted "
                     + $"pair, composited once; {s.OitOut} batch(es) sat it out and drew after, then the class's depth");
        }
        return true;
    }

    /// <summary>The accumulation's own pass: the pair cleared to (0, 1) — plus the aliased foliage albedo/normal
    /// pair cleared to 0 when deferred foliage lighting is active — against the scene depth tested and not written.</summary>
    private static void VkOitFlush(CommandList cl, CommandList side, VkColourState s, int arena0, bool foliage = false)
    {
        VkOitState o = _vkOit;
        if (foliage)
        {
            ReadOnlySpan<ColorAttachment> quad =
            [
                new(o.Accum, 0, 0, LoadOp.Clear, StoreOp.Store, Vector4.Zero),
                new(o.Reveal, 0, 0, LoadOp.Clear, StoreOp.Store, Vector4.One),
                new(o.FolAlbedo, 0, 0, LoadOp.Clear, StoreOp.Store, Vector4.Zero),
                new(o.FolNormal, 0, 0, LoadOp.Clear, StoreOp.Store, Vector4.Zero),
            ];
            VkFlushPass(cl, side, arena0, new RenderPassDesc(quad, new DepthAttachment(s.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear)));
            return;
        }
        ReadOnlySpan<ColorAttachment> pair =
        [
            new(o.Accum, 0, 0, LoadOp.Clear, StoreOp.Store, Vector4.Zero),
            new(o.Reveal, 0, 0, LoadOp.Clear, StoreOp.Store, Vector4.One),
        ];
        VkFlushPass(cl, side, arena0, new RenderPassDesc(pair, new DepthAttachment(s.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear)));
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
            o.FolLight = VkDefBuild(vk, ShdOitFolCs, null, "vk oit foliage light", log);
            if (o.FolLight == null)
                log.Always("AlloyRenderer: the Vulkan OIT foliage lighting stage was REFUSED (logged above) -- "
                         + "soft-alpha foliage stays on forward LitBlended this session");
        }
        if (o.FolLight == null) return false;
        if (vk.WaveOps && Lighting.DeferredWave.V && o.FolWave == null && !o.FolWaveFailed)
        {
            o.FolWave = VkDefBuild(vk, ShdOitFolCs, VkDefWave, "vk oit foliage light (wave)", log);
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
        int tiles = VkDefTiles(Lighting.DeferredTiles.V, table, lights);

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

        VkDeferredState d = _vkdef;
        ref DeferredBlock b = ref d.Blk;
        b.Rect = new Int4(viewport[0], viewport[1], w, h);
        b.InvVp = invVp;
        b.Proj = proj;
        b.View = view;
        b.EyePos = camToWorld.Translation;
        b.LightCount = lights;
        b.Tiles = tiles;
        b.ShSize = default;
        b.ShRes = 0;
        Span<byte> blk = stackalloc byte[Std140.BlockBytes<DeferredBlock>()];
        blk.Clear();
        MemoryMarshal.Write(blk, in b);
        cl.UpdateBuffer(d.Block, 0, blk);
        int len = (s.ArenaUsed - arena0 + 3) & ~3;
        if (len > 0) cl.UpdateBuffer(s.Arena, arena0, s.ArenaBytes.AsSpan(arena0, Math.Min(len, ArenaCap - arena0)));

        ReadOnlySpan<ImageId> read = [o.FolAlbedo, o.FolNormal];
        cl.ReadImages(read);
        cl.SetPipeline(st.Pipe);
        VkDefBindSet(cl, st, o.Accum, default, loose, pass, slots, depthOn: false,
                     lightVol: volOn ? _vkLightVol.Image : default,
                     folAlbedo: o.FolAlbedo, folNormal: o.FolNormal);
        cl.Dispatch((w + VkDefGroup - 1) / VkDefGroup, (h + VkDefGroup - 1) / VkDefGroup);

        if (!o.FolLive)
        {
            o.FolLive = true;
            log.Always($"AlloyRenderer: deferred OIT foliage lighting is LIVE at {w}x{h} (light.oitfoliage)");
        }
        return true;
    }

    /// <summary>The composite over the scene colour, in a pass of its own. False only when the uniform arena is full.</summary>
    private static bool VkOitResolve(CommandList cl, CommandList side, VkColourState s, int w, int h, ExtenderLog log)
    {
        VkOitState o = _vkOit;
        GuiVkProg p = o.Resolve!;
        side.Reset();
        int arena0 = s.ArenaUsed;
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        LooseBlock.Set(o.Viz, OitPass.Viz);
        LooseBlock.Set(o.BlendDepth, _blendDepth && _prepassFeat ? 1 : 0);
        LooseBlock.EndCapture();
        int at = p.Block.Length == 0 ? 0 : VkArena(p.Block);
        if (at < 0) return false;
        Span<BufferBinding> ubo = stackalloc BufferBinding[1];
        Span<BufferBinding> ssbo = stackalloc BufferBinding[4];
        Span<ImageBinding> img = stackalloc ImageBinding[4];
        int nu = 0, ns = 0, ni = 0;
        foreach (VkOpaque op in p.Opaques)
        {
            if (op.Set != 0) continue;
            if (op.Kind == VkBindKind.UniformBlock && nu < ubo.Length) ubo[nu++] = new BufferBinding(op.Binding, s.Arena, at, p.Block.Length);
            else if (op.Kind == VkBindKind.StorageBlock && ns < ssbo.Length) ssbo[ns++] = new BufferBinding(op.Binding, s.ZeroSsbo);
            else if (op.Kind == VkBindKind.Sampled && ni < img.Length)
                img[ni++] = new ImageBinding(op.Binding, op.Name == "uAccum" ? o.Accum : o.Reveal, s.Linear);
        }
        side.SetPipeline(OitPass.Viz == 0 ? o.Blended : o.Plain);
        side.SetViewport(0, 0, w, h);
        VkBindTally.Count(VkBindBy.Post);
        side.BindSet(0, new BindSet(ubo[..nu], ssbo[..ns], img[..ni], default));
        side.Draw(3);
        ReadOnlySpan<ImageId> read = [o.Accum, o.Reveal];
        cl.ReadImages(read);
        ReadOnlySpan<ColorAttachment> colour = [new(s.Hdr, 0, 0, LoadOp.Load, StoreOp.Store, default), VkReactiveAttach(s)];
        VkFlushPass(cl, side, arena0, new RenderPassDesc(colour));
        if (!o.Live)
        {
            o.Live = true;
            log.Always($"AlloyRenderer: the Vulkan OIT is LIVE at {w}x{h} -- the blended class unsorted into the weighted "
                     + $"pair, composited once; {s.OitOut} batch(es) sat it out and drew after, then the class's depth");
        }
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
    private static void VkOitFrontDepth(CommandList cl, CommandList side, VkColourState s, int w, int h,
                                        in Matrix4x4 vp, int* viewport, float near, float far, bool indirect)
    {
        VkOitState o = _vkOit;
        if (s.Dev!.MovedBack(ref o.FrontDepthMoves, o.FrontDepth)) o.FrontDepthCleared = false;
        int arena0 = s.ArenaUsed;
        var b = new VkBound { Fmt = -1, Tex = -1 };
        bool any = false;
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
                    side.Reset();
                    VkPassStart(side, w, h);
                    any = true;
                }
                push.Pull = WashPulls(_gWash[g]) ? pull : 0f;
                VkBatch(side, ref b, p, g, VkTargets.OitDepth, 0, depth, VkRaster(g), slots, 0, ref push, vp, viewport,
                        near, far, CullPassVk.PhaseColour, indirect);
            }
        }
        if (any)
            VkFlushPass(cl, side, arena0, new RenderPassDesc(default, new DepthAttachment(o.FrontDepth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear)));
        else if (!o.FrontDepthCleared)
        {
            side.Reset();
            VkFlushPass(cl, side, arena0, new RenderPassDesc(default, new DepthAttachment(o.FrontDepth, 0, 0, LoadOp.Clear, StoreOp.Store, WorldDepth.Clear)));
        }
        o.FrontDepthCleared = !any;
        ReadOnlySpan<ImageId> read = [o.FrontDepth];
        cl.ReadImages(read);
    }

    /// <summary>The depth the blended class lays once the composite is down, as GL's sweep lays it: the colour phase's
    /// draws through the depth-feature program, colour masked, inside the forward pass. True when at least one batch drew.</summary>
    private static bool VkBlendDepth(CommandList side, ref VkBound b, in Matrix4x4 vp, int* viewport, float near, float far,
                                     bool indirect)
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
            if (VkBatch(side, ref b, p, g, VkTargets.ForwardDepth, 0, depth, VkRaster(g), slots, 0, ref push, vp, viewport,
                        near, far, CullPassVk.PhaseColour, indirect))
                any = true;
        }
        return any;
    }
}
