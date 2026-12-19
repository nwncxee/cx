using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The alpha-to-coverage layer (<see cref="PassId.CoverageOwned"/>) on Vulkan: <see cref="CoverageLayer"/>'s run --
/// the MSAA colour target fast-cleared to zero and only depth seeded from the scene, the <c>NWN_ALPHA_MODE 2</c> tail
/// drawn forward with hardware alpha-to-coverage, then a single resolve pass compositing covered samples over the lit
/// frame, marking partial pixels in the reactive mask, and writing back the half-covered depth -- scissored to the
/// tail's rect.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The multisampled pair, the two full-screen programs and their pipelines on one device.</summary>
    private sealed class VkCoverState
    {
        public VkBackend? Dev;
        public ImageId Col, Dep;
        public int W, H, Samples, Idling;
        public GuiVkProg? Seed, Resolve;
        public PipelineId SeedPipe, ResolvePipe;
        public bool Tried, Live, AheadFailed;
        /// <summary>This frame's run: armed, and its viewport-space rectangle.</summary>
        public bool Armed;
        public int Rx, Ry, Rw, Rh;
    }

    private static VkCoverState _vkCover = new();

    /// <summary>Drop compiled Vulkan coverage layer programs and pipelines on <paramref name="vk"/> while preserving MSAA targets.</summary>
    private static void VkCoverDropPrograms(VkBackend vk)
    {
        VkCoverState c = _vkCover;
        if (c.Dev != vk) return;
        vk.Destroy(c.SeedPipe); c.SeedPipe = default;
        vk.Destroy(c.ResolvePipe); c.ResolvePipe = default;
        c.Seed?.Destroy(vk); c.Seed = null;
        c.Resolve?.Destroy(vk); c.Resolve = null;
        c.Samples = 0;
        c.Tried = c.AheadFailed = false;
    }

    /// <summary>Does the coverage tail wait for the layer this frame? GL's gate -- a tail, no capture, the layer armed --
    /// with the targets made at the render size. False leaves the tail in the cutout pass, cut.</summary>
    private static bool VkCoverArm(VkBackend vk, in Matrix4x4 vp, int* viewport, ExtenderLog log)
    {
        VkCoverState c = _vkCover;
        if (c.Dev != vk) _vkCover = c = new VkCoverState { Dev = vk };
        c.Armed = false;
        if (_capturing) return false;
        if (_gA2cStart >= _gOpaqueEnd || !CoverageLayer.Armed)
        {
            if (!c.Col.IsNull && ++c.Idling >= CoverIdleFrames) VkCoverRelease(vk, c);
            return false;
        }
        if (!VkCoverEnsure(vk, c, viewport[2], viewport[3], log)) return false;
        Matrix4x4 m = vp;
        CoverageRect(&m, viewport, out c.Rx, out c.Ry, out c.Rw, out c.Rh);
        c.Rx -= viewport[0]; c.Ry -= viewport[1];
        c.Idling = 0;
        c.Armed = c.Rw > 0 && c.Rh > 0;
        return true;
    }

    /// <summary>Frames with no coverage tail before the multisampled pair goes, as GL's layer frees its own.</summary>
    private const int CoverIdleFrames = 600;

    /// <summary>The run, after the deferred walk lit the frame: depth-only seed and coverage tail in one multisampled
    /// pass (colour target fast-cleared to zero), then one unified resolve pass for colour, reactive mask, and
    /// half-covered depth write-back. False only when the uniform arena is full.</summary>
    private static bool VkCoverPass(CommandList cl, VkColourState s, in Matrix4x4 vp, int* viewport, float near, float far,
                                    bool indirect, ExtenderLog log)
    {
        VkCoverState c = _vkCover;
        if (!c.Armed) return true;
        int w = viewport[2], h = viewport[3];
        CommandList side = s.Side!;
        side.Reset();
        int arena0 = s.ArenaUsed;
        VkPassStart(side, w, h);
        side.SetScissor(c.Rx, c.Ry, c.Rw, c.Rh);
        if (!VkCoverDraw(side, s, c.Seed!, c.SeedPipe, s.Depth, default)) return false;
        cl.ReadImages([s.Depth]);
        VkHandOverReads(cl, s);
        var b = new VkBound { Tex = -1 };
        var cover = new VkRange(false, true, false, false, VkTargets.Cover, false, VkDecalFold);
        // the tail gathers for Rust, which records its batches after the seed, inside the pass opened here
        VkWorldBegin(WorldKindCover);
        if (!VkIssue(ref b, _gA2cStart, _gOpaqueEnd, cover, vp, viewport, near, far, indirect))
        {
            VkWorldAbandon(arena0);
            return false;
        }
        ReadOnlySpan<ColorAttachment> ms = [new(c.Col, 0, 0, LoadOp.Clear, StoreOp.Store, default)];
        var msDepth = new DepthAttachment(c.Dep, 0, 0, LoadOp.DontCare, StoreOp.Store, WorldDepth.Clear);
        if (!VkWorldRecord(s, arena0, ms, in msDepth, w, h, indirect, CullPassVk.PhaseColour, inside: true)) return false;
        VkFlushPass(cl, side, arena0, new RenderPassDesc(ms, msDepth), rust: _vkWorld.Bytes);

        side.Reset();
        arena0 = s.ArenaUsed;
        side.SetViewport(0, 0, w, h);
        side.SetScissor(c.Rx, c.Ry, c.Rw, c.Rh);
        if (!VkCoverDraw(side, s, c.Resolve!, c.ResolvePipe, c.Col, c.Dep)) return false;
        cl.ReadImages([c.Col, c.Dep]);
        ReadOnlySpan<ColorAttachment> frame = [new(s.Hdr, 0, 0, LoadOp.Load, StoreOp.Store, default), VkReactiveAttach(s)];
        VkFlushPass(cl, side, arena0, new RenderPassDesc(frame, new DepthAttachment(s.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear)));
        CoverageLayer.CountVk(c.Samples, (long)c.Rw * c.Rh, (long)w * h);
        if (!c.Live)
        {
            c.Live = true;
            log.Always($"AlloyRenderer: the Vulkan coverage layer is LIVE -- {c.Samples}x at {w}x{h}, depth-seeded with "
                     + "single-pass colour, reactive, and half-covered depth resolve"
                     + (Renderer.A2cMask.V ? "; alloy.a2cmask's shaped mask is not on Vulkan, the hardware's coverage draws it" : ""));
        }
        return true;
    }

    /// <summary>One full-screen triangle of <paramref name="p"/>: <c>uDepthMs</c> bound to <paramref name="b"/> and
    /// any other sampler (<c>uDepth</c> or <c>uColMs</c>) bound to <paramref name="a"/>.</summary>
    private static bool VkCoverDraw(CommandList side, VkColourState s, GuiVkProg p, PipelineId pipe, ImageId a, ImageId b)
    {
        int at = 0;
        if (p.Block.Length > 0)
        {
            Array.Clear(p.Block);
            at = VkArena(p.Block);
            if (at < 0) return false;
        }
        Span<BufferBinding> ubo = stackalloc BufferBinding[1];
        Span<ImageBinding> img = stackalloc ImageBinding[2];
        int nu = 0, ni = 0;
        foreach (VkOpaque op in p.Opaques)
        {
            if (op.Set != 0) continue;
            if (op.Kind == VkBindKind.UniformBlock && nu < ubo.Length) ubo[nu++] = new BufferBinding(op.Binding, s.Arena, at, p.Block.Length);
            else if (op.Kind == VkBindKind.Sampled && ni < img.Length)
                img[ni++] = new ImageBinding(op.Binding, op.Name == "uDepthMs" ? b : a, s.Raw);
        }
        side.SetPipeline(pipe);
        VkBindTally.Count(VkBindBy.Effects);
        side.BindSet(0, new BindSet(ubo[..nu], default, img[..ni], default));
        side.Draw(3);
        return true;
    }

    /// <summary>The programs once per device, and the pair (with the seed's pipeline, which bakes the sample count) at
    /// the render size and the knob's count. A refusal is said once and the tail draws cut in the cutout pass.</summary>
    internal static int CoverSamples(int requested, int limit)
    {
        if (requested < 2 || limit < 2) return 0;
        while (requested > limit) requested >>= 1;
        return requested >= 2 ? requested : 0;
    }

    // Only programs and pipelines. A size change does not change their formats.
    // Yield between builds on the hold path. A real request finishes immediately.
    private static bool VkCoverPrograms(VkBackend vk, VkCoverState c, int samples, ExtenderLog log, long deadline)
    {
        if (c.Tried) return c.Seed != null && !c.SeedPipe.IsNull && c.Samples == samples;
        c.Seed ??= PostChainVk.Program(vk, PostChain.FullscreenVs, CoverageLayer.SeedFs, "a2c seed", _ => { }, log);
        if (c.Seed == null) return false;
        if (deadline > 0 && System.Diagnostics.Stopwatch.GetTimestamp() >= deadline) return true;
        c.Resolve ??= PostChainVk.Program(vk, PostChain.FullscreenVs, CoverageLayer.ResolveFs, "a2c resolve", _ => { }, log);
        if (c.Resolve == null) return false;
        if (deadline > 0 && System.Diagnostics.Stopwatch.GetTimestamp() >= deadline) return true;
        if (c.ResolvePipe.IsNull) c.ResolvePipe = VkCoverResolvePipe(vk, c.Resolve);
        if (c.ResolvePipe.IsNull) return false;
        if (deadline > 0 && System.Diagnostics.Stopwatch.GetTimestamp() >= deadline) return true;
        c.SeedPipe = VkCoverSeedPipe(vk, c.Seed, samples);
        if (c.SeedPipe.IsNull) return false;
        c.Samples = samples;
        c.Tried = true;
        return true;
    }

    private static void VkWarmCoverage(VkBackend vk, ExtenderLog log, long deadline)
    {
        VkCoverState c = _vkCover;
        if (c.Dev != vk) _vkCover = c = new VkCoverState { Dev = vk };
        if (c.AheadFailed || c.Tried || !c.Col.IsNull || !CoverageLayer.Armed) return;
        int samples = CoverSamples(Renderer.A2c.V, (int)vk.Caps.MaxSamples);
        if (samples == 0) return;
        if (!VkCoverPrograms(vk, c, samples, log, deadline))
        {
            VkCoverDropPrograms(vk);
            c.AheadFailed = true; // one ordinary on-demand attempt is still allowed
        }
    }

    private static bool VkCoverEnsure(VkBackend vk, VkCoverState c, int w, int h, ExtenderLog log)
    {
        int samples = CoverSamples(Renderer.A2c.V, (int)vk.Caps.MaxSamples);
        if (c.Tried && c.Seed == null) return false;
        if (c.Samples != samples && c.Samples != 0)
        {
            VkCoverRelease(vk, c);
            vk.Destroy(c.SeedPipe); c.SeedPipe = default;
            c.Samples = 0;
            c.Tried = false;
        }
        if (samples == 0 || !VkCoverPrograms(vk, c, samples, log, 0))
        {
            VkCoverRelease(vk, c);
            VkCoverDropPrograms(vk);
            c.Tried = true;
            log.Always("AlloyRenderer: the Vulkan coverage layer's programs were REFUSED (logged above) -- coverage "
                     + "parts draw as cutouts on Vulkan this session");
            return false;
        }
        if (!c.Col.IsNull && c.W == w && c.H == h) return true;
        VkCoverRelease(vk, c);
        c.Col = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, w, h, 1, 1, 1, samples,
                                             ImageUse.Sampled | ImageUse.ColorTarget, "vk a2c colour", AliasLanes.Wide));
        c.Dep = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.D32F, w, h, 1, 1, 1, samples,
                                             ImageUse.Sampled | ImageUse.DepthTarget, "vk a2c depth", AliasLanes.Second));
        if (c.Col.IsNull || c.Dep.IsNull || c.SeedPipe.IsNull)
        {
            bool tried = c.Tried;
            VkCoverRelease(vk, c);
            VkCoverDropPrograms(vk);
            c.Tried = tried;
            log.Always($"AlloyRenderer: the Vulkan coverage layer's {samples}x {w}x{h} pair was REFUSED (logged above) -- "
                     + "coverage parts draw as cutouts on Vulkan this session");
            return false;
        }
        c.W = w; c.H = h; c.Samples = samples;
        log.Info($"AlloyRenderer: the Vulkan coverage layer is {samples}x RGBA16F + D32F at {w}x{h} "
               + $"({(long)w * h * samples * 12 / (1024 * 1024)} MB)");
        return true;
    }

    /// <summary>Depth-only seed pipeline into the multisampled pair: masks colour writes so <see cref="VkCoverState.Col"/>
    /// remains hardware fast-cleared to zero until coverage draws touch it.</summary>
    private static PipelineId VkCoverSeedPipe(VkBackend vk, GuiVkProg p, int samples)
    {
        var d = new PipelineDesc
        {
            Vs = p.Vs, Fs = p.Fs,
            Depth = new DepthState(true, true, CompareOp.Always),
            Raster = new RasterState(CullMode.None),
            Label = "vk a2c seed",
        };
        d.Targets.ColorCount = 1;
        d.Targets.Colors[0] = Format.Rgba16F;
        d.Targets.Depth = Format.D32F;
        d.Targets.Samples = samples;
        d.Blend[0] = new AttachmentBlend(Masked: ColorMask.All);
        return vk.CreatePipeline(in d);
    }

    /// <summary>Unified resolve pipeline: premultiplied composite into scene colour, partial share into the reactive
    /// mask, and half-covered depth write-back under <see cref="WorldDepth.NearerOrEqual"/>.</summary>
    private static PipelineId VkCoverResolvePipe(VkBackend vk, GuiVkProg p)
    {
        var d = new PipelineDesc
        {
            Vs = p.Vs, Fs = p.Fs,
            Depth = new DepthState(true, true, WorldDepth.NearerOrEqual),
            Raster = new RasterState(CullMode.None),
            Label = "vk a2c resolve",
        };
        d.Targets.ColorCount = 2;
        d.Targets.Colors[0] = Format.Rgba16F;
        d.Targets.Colors[1] = Format.R8;
        d.Targets.Depth = Format.D32F;
        d.Targets.Samples = 1;
        d.Blend[0] = new AttachmentBlend(true, BlendFactor.One, BlendFactor.OneMinusSrcAlpha, BlendFactor.Zero, BlendFactor.One);
        d.Blend[1] = ReactiveBlend(true);
        return vk.CreatePipeline(in d);
    }

    private static void VkCoverRelease(VkBackend vk, VkCoverState c)
    {
        vk.Destroy(c.Col); vk.Destroy(c.Dep);
        c.Col = c.Dep = default;
        c.W = c.H = c.Idling = 0;
    }
}
