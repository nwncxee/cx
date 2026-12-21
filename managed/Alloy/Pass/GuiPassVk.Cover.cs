using System;
using System.Collections.Generic;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

internal static unsafe partial class GuiPassVk
{
    private static bool IsCoverage(in GuiCapture.Draw d)
        => d.Arena && AlloyClasses.Covers((int)d.ModelClass, d.ModelCoverage);

    private static void ReleaseCoverage(VkBackend vk, View view)
    {
        vk.Destroy(view.MsColour);
        vk.Destroy(view.MsDepth);
        view.MsColour = view.MsDepth = default;
        view.MsSamples = 0;
    }

    private static readonly Dictionary<string, uint> CoverSeedUnits = new(StringComparer.Ordinal) { ["uDepth"] = 0 };
    private static readonly Dictionary<string, uint> EmptyUnits = new(StringComparer.Ordinal);

    private static Dictionary<string, uint> SeedUnits() => CoverSeedUnits;

    // Keep the offscreen seed and depth resolve at 2x even when the world uses more samples.
    private static int ModelSamples(int selected, int limit) => selected >= 2 && limit >= 2 ? 2 : 1;

    private static PipelineId CreateCoverSeedPipe(VkBackend vk, GuiVkProg p, int samples)
    {
        var d = new PipelineDesc
        {
            Vs = p.Vs, Fs = p.Fs,
            Depth = new DepthState(true, true, CompareOp.Always),
            Raster = new RasterState(CullMode.None),
            Label = $"vk model coverage seed {samples}x",
        };
        d.Targets.ColorCount = 1;
        d.Targets.Colors[0] = Format.Rgba16F;
        d.Targets.Depth = DepthFormat;
        d.Targets.Samples = samples;
        d.Blend[0] = new AttachmentBlend(Masked: ColorMask.All);
        return vk.CreatePipeline(in d);
    }

    private static PipelineId CreateCoverResolvePipe(VkBackend vk, GuiVkProg p)
    {
        var d = new PipelineDesc
        {
            Vs = p.Vs, Fs = p.Fs,
            Depth = new DepthState(true, true, GlDepth.NearerOrEqual),
            Raster = new RasterState(CullMode.None),
            Label = "vk model coverage resolve",
        };
        d.Targets.ColorCount = 1;
        d.Targets.Colors[0] = ViewFormat;
        d.Targets.Depth = DepthFormat;
        d.Targets.Samples = 1;
        d.Blend[0] = new AttachmentBlend(true, BlendFactor.One, BlendFactor.OneMinusSrcAlpha, BlendFactor.One, BlendFactor.OneMinusSrcAlpha);
        return vk.CreatePipeline(in d);
    }

    // Check every pipeline before omitting any part from the single-sample pass.
    private static int PrepareCoverage(VkBackend vk, View v, in GuiCapture.Layer l, ExtenderLog log)
    {
        var s = _s;
        int samples = ModelSamples(Renderer.A2c.V, vk.Caps.MaxSamples);
        if (v.MsSamples != 0 && Math.Abs(v.MsSamples) != samples) ReleaseCoverage(vk, v);
        if (samples < 2 || s.CoverFailed || v.MsSamples < 0) return 1;
        bool any = false;
        for (int i = l.First; i < l.First + l.Count; i++)
        {
            ref var d = ref GuiCapture.Draws[i];
            if (!IsCoverage(in d)) continue;
            if ((uint)d.ArenaFmt >= MeshArena.Formats || Topo(d.Prim, log) is not { } topo) return 1;
            var layout = s.ArenaLayout[d.ArenaFmt];
            if (layout.IsNull) return 1;
            var pair = d.Content == 0 ? null : ContentProgram(vk, d.Content, d.ConAt, log, true);
            if (pair?.Twin != null && (d.ConAt < 0 || s.ConRows.IsNull)) return 1;
            if (Pipeline(pair?.Program ?? s.Prog!, layout, 0, topo, Format.Rgba16F, log, samples, true).IsNull)
                return 1;
            any = true;
        }
        if (!any) return 1;
        if (v.MsSamples == samples) return samples;
        s.CoverSeed ??= BuildProg(vk, "cx_fullscreen_v.glsl", "cx_a2cseed_f.glsl", CoverSeedUnits,
            "model coverage seed", _ => { }, log, out _);
        s.CoverResolve ??= BuildProg(vk, "cx_fullscreen_v.glsl", "cx_mvcover_f.glsl",
            EmptyUnits, "model coverage resolve", _ => { }, log, out _);
        if (s.CoverSeed == null || s.CoverResolve == null)
        {
            s.CoverFailed = true;
            log.Always("GuiPassVk: model coverage shaders unavailable, using single-sample cutouts");
            return 1;
        }
        if (s.CoverSeedPipe.IsNull) s.CoverSeedPipe = CreateCoverSeedPipe(vk, s.CoverSeed, samples);
        if (s.CoverResolvePipe.IsNull) s.CoverResolvePipe = CreateCoverResolvePipe(vk, s.CoverResolve);
        if (!s.CoverSeedPipe.IsNull && !s.CoverResolvePipe.IsNull)
        {
            v.MsColour = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, v.W, v.H, 1, 1, 1, samples,
                ImageUse.ColorTarget | ImageUse.Sampled, "model coverage colour"));
            v.MsDepth = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, DepthFormat, v.W, v.H, 1, 1, 1, samples,
                ImageUse.DepthTarget | ImageUse.Sampled, "model coverage depth"));
            if (!v.MsColour.IsNull && !v.MsDepth.IsNull)
            {
                log.Always($"GuiPassVk: model coverage ready at {samples}x for target {v.Tex} ({v.W}x{v.H})");
                v.MsSamples = samples;
                return samples;
            }
        }
        ReleaseCoverage(vk, v);
        v.MsSamples = -samples;
        log.Always($"GuiPassVk: model coverage unavailable at {samples}x, using single-sample cutouts");
        return 1;
    }

    private static void CoverSeedDraw(CommandList cl, ref Bound b, View v, PipelineId pipe, ImageId depth)
    {
        cl.ReadImages([depth]);
        var side = _s.Side!;
        side.SetViewport(0, 0, v.W, v.H);
        side.SetScissor(0, 0, v.W, v.H);
        side.SetDepthRange(0f, 1f);
        side.SetPipeline(pipe);
        side.SetRasterState(default);
        side.SetDepthState(new DepthState(true, true, CompareOp.Always));
        ReadOnlySpan<ImageBinding> maps = [new(0, depth, _s.Nearest)];
        VkBindTally.Count(VkBindBy.Gui);
        side.BindSet(0, new BindSet(default, default, maps, default));
        side.Draw(3);
        b = new Bound();
    }

    private static void CoverResolveDraw(CommandList cl, ref Bound b, View v, PipelineId pipe, ImageId colour, ImageId depth)
    {
        cl.ReadImages([colour, depth]);
        var side = _s.Side!;
        side.SetViewport(0, 0, v.W, v.H);
        side.SetScissor(0, 0, v.W, v.H);
        side.SetDepthRange(0f, 1f);
        side.SetPipeline(pipe);
        side.SetRasterState(default);
        side.SetDepthState(new DepthState(true, true, GlDepth.NearerOrEqual));
        ReadOnlySpan<ImageBinding> maps = [new(0, colour, _s.Nearest), new(1, depth, _s.Nearest)];
        VkBindTally.Count(VkBindBy.Gui);
        side.BindSet(0, new BindSet(default, default, maps, default));
        side.Draw(3);
        b = new Bound();
    }

    private static bool DrawCoverage(VkBackend vk, CommandList cl, ref Pass pass, ref Bound b, View v,
                                     in GuiCapture.Layer l, bool gamma, ExtenderLog log)
    {
        ImageId dest = pass.Colour;
        Open(cl, ref pass, ref b, v.MsColour, v.MsDepth, v.W, v.H, true, true);
        CoverSeedDraw(cl, ref b, v, _s.CoverSeedPipe, v.Depth);
        Rect(_s.Side!, in l);
        if (!Draws(vk, _s.Side!, ref b, in l, true, gamma, log, ModelPhase.Coverage, samples: v.MsSamples)) return false;
        Open(cl, ref pass, ref b, dest, v.Depth, v.W, v.H, false, false);
        CoverResolveDraw(cl, ref b, v, _s.CoverResolvePipe, v.MsColour, v.MsDepth);
        Rect(_s.Side!, in l);
        return true;
    }
}
