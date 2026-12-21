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
    private enum ModelPhase { Base, Coverage, Front, Accumulate, Hosted }
    private enum ModelRoute { Fallback, Captured, Solid, Fringe, Sorted, Weighted, Coverage }

    // Same material body for both passes. The preview stores positive view depth directly
    // because its projection does not use the world's reversed depth mapping.
    private static string? WeightedText(string fs, bool front, ExtenderLog log)
    {
        int at = fs.LastIndexOf("void main()", StringComparison.Ordinal);
        if (at < 0 || !fs.Contains("out vec4 frag;", StringComparison.Ordinal)) return null;
        string body = fs.Remove(at, "void main()".Length).Insert(at, "void CxModelShade()")
            .Replace("out vec4 frag;", "layout(location = 0) out vec4 frag;", StringComparison.Ordinal);
        string tail = Text(front ? "cx_mvfront.glsl" : "cx_mvoit.glsl", log);
        if (front) tail = tail.Replace("CX_MODEL_FRONT_CUT",
            AlloyRenderer.OitFrontDepthCut.ToString("R", System.Globalization.CultureInfo.InvariantCulture), StringComparison.Ordinal);
        return body + "\n" + tail;
    }

    private static GuiVkProg? Variant(VkBackend vk, GuiVkProg p, bool front, ExtenderLog log)
    {
        if (p.ModelVs == null || p.ModelFs == null || WeightedText(p.ModelFs, front, log) is not { } fs) return null;
        var variant = GuiVkProg.Build(vk, p.ModelVs, fs, EmptyUnits,
            p.Label + (front ? " front" : " accumulation"), q => q.ModelTerms = GuiContent.LocateTwin(q), log);
        if (variant != null)
        {
            variant.IsAccum = !front;
            variant.ModelVs = variant.ModelFs = null;
        }
        return variant;
    }

    private static PipelineId CreateModelResolvePipe(VkBackend vk, GuiVkProg p)
    {
        var d = new PipelineDesc
        {
            Vs = p.Vs, Fs = p.Fs,
            Depth = default,
            Raster = new RasterState(CullMode.None),
            Label = "vk model OIT resolve",
        };
        d.Targets.ColorCount = 1;
        d.Targets.Colors[0] = ViewFormat;
        d.Targets.Depth = DepthFormat;
        d.Targets.Samples = 1;
        // Composite RGB by (1 - reveal, reveal) and preserve destination alpha (1.0 on opaque views and solve halves).
        d.Blend[0] = new AttachmentBlend(true, BlendFactor.OneMinusSrcAlpha, BlendFactor.SrcAlpha, BlendFactor.Zero, BlendFactor.One);
        return vk.CreatePipeline(in d);
    }

    private static bool WeightedReady(VkBackend vk, View v, GuiVkProg p, VertexLayoutId layout, Topology topo, ExtenderLog log)
    {
        GuiVkState s = _s;
        if (s.ResolveFailed || v.OitFailed || p.VariantFailed || layout.IsNull) return false;
        if (s.ModelResolve == null)
        {
            s.ModelResolve = BuildProg(vk, "cx_fullscreen_v.glsl", "cx_mvoit_f.glsl",
                EmptyUnits, "model OIT resolve", _ => { }, log, out _);
            if (s.ModelResolve != null) s.ModelResolvePipe = CreateModelResolvePipe(vk, s.ModelResolve);
            if (s.ModelResolve == null || s.ModelResolvePipe.IsNull)
            {
                vk.Destroy(s.ModelResolvePipe); s.ModelResolvePipe = default;
                s.ModelResolve?.Destroy(vk); s.ModelResolve = null;
                s.ResolveFailed = true;
                log.Always("GuiPassVk: weighted resolve unavailable, keeping sorted previews");
                return false;
            }
        }
        p.Front ??= Variant(vk, p, true, log);
        p.Accum ??= Variant(vk, p, false, log);
        if (p.Front == null || p.Accum == null)
        {
            p.VariantFailed = true;
            log.Always($"GuiPassVk: {p.Label} weighted variants unavailable, keeping sorted blending");
            return false;
        }
        if (Pipeline(p.Front, layout, 0, topo, Format.R32F, log).IsNull ||
            Pipeline(p.Accum, layout, 0, topo, Format.Rgba16F, log).IsNull) return false;
        if (!v.Accum.IsNull) return true;
        const ImageUse use = ImageUse.ColorTarget | ImageUse.Sampled;
        v.Front = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R32F, v.W, v.H, 1, 1, 1, 1, use, "model front distance"));
        v.FrontDepth = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, DepthFormat, v.W, v.H, 1, 1, 1, 1, ImageUse.DepthTarget, "model front depth"));
        v.Accum = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, v.W, v.H, 1, 1, 1, 1, use, "model accumulation"));
        v.Reveal = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R16F, v.W, v.H, 1, 1, 1, 1, use, "model revealage"));
        if (!v.Front.IsNull && !v.FrontDepth.IsNull && !v.Accum.IsNull && !v.Reveal.IsNull) return true;
        ReleaseWeighted(vk, v);
        v.OitFailed = true;
        log.Always($"GuiPassVk: refused weighted targets for {v.Tex}, using sorted blending");
        return false;
    }

    private static void ReleaseWeighted(VkBackend vk, View v)
    {
        vk.Destroy(v.Front); vk.Destroy(v.FrontDepth); vk.Destroy(v.Accum); vk.Destroy(v.Reveal);
        v.Front = v.FrontDepth = v.Accum = v.Reveal = default;
        v.OitFailed = false;
    }

    private static bool CanAccumulate(VkBackend vk, View v, in GuiCapture.Draw d, ExtenderLog log)
    {
        if (!OitPass.OrderFree || (uint)d.ArenaFmt >= MeshArena.Formats || Topo(d.Prim, log) is not { } topo) return false;
        GuiVkProg p = _s.Prog!;
        if (d.Content != 0)
        {
            if (d.ConAt < 0 || _s.ConRows.IsNull) return false;
            ref var c = ref GuiCapture.Con.Draws[d.ConAt];
            // A pending verdict must never send an alpha-changing pair through the plain path.
            if (!ContentPrograms.AskReady(c.Feat) || Issue.SitsOitOut(ContentPrograms.MayAlterAlpha(c.Feat),
                DrawRecipe.Src(c.Recipe), DrawRecipe.Dst(c.Recipe))) return false;
            var pair = ContentProgram(vk, d.Content, d.ConAt, log, true);
            if (pair?.Twin == null) return false;
            p = pair.Program;
        }
        return WeightedReady(vk, v, p, _s.ArenaLayout[d.ArenaFmt], topo, log);
    }

    private static void Rect(CommandList side, in GuiCapture.Layer l)
    {
        side.SetViewport(l.X, l.Y, l.W, l.H);
        side.SetScissor(l.SX, l.SY, l.SW, l.SH);
        side.SetDepthRange(l.Near, l.Far);
    }

    private static bool ModelLayer(VkBackend vk, CommandList cl, ref Pass pass, ref Bound b,
                                   in GuiCapture.Layer l, bool gamma, ExtenderLog log)
    {
        var s = _s;
        var v = ViewOf(vk, l.Target, l.W, l.H, log);
        int count = AlphaOrder(vk, v, in l, log, out bool weighted);
        int samples = PrepareCoverage(vk, v, in l, log);
        if (!Draws(vk, s.Side!, ref b, in l, true, gamma, log, ModelPhase.Base, samples: samples)) return false;
        if (samples > 1 && !DrawCoverage(vk, cl, ref pass, ref b, v, in l, gamma, log)) return false;
        if (weighted)
        {
            ImageId dest = pass.Colour;
            Open(cl, ref pass, ref b, v.Front, v.FrontDepth, l.W, l.H, true, true);
            Rect(s.Side!, in l);
            if (!Draws(vk, s.Side!, ref b, in l, true, gamma, log, ModelPhase.Front)) return false;
            Open(cl, ref pass, ref b, v.Accum, v.Depth, l.W, l.H, false, true);
            pass.Reveal = v.Reveal;
            cl.ReadImages([v.Front]);
            s.FrontSample = v.Front;
            Rect(s.Side!, in l);
            if (!Draws(vk, s.Side!, ref b, in l, true, gamma, log, ModelPhase.Accumulate)) return false;
            Open(cl, ref pass, ref b, dest, v.Depth, l.W, l.H, false, false);
            cl.ReadImages([v.Accum, v.Reveal]);
            CommandList side = s.Side!;
            side.SetViewport(0, 0, l.W, l.H);
            side.SetScissor(0, 0, l.W, l.H);
            side.SetDepthRange(0f, 1f);
            side.SetPipeline(s.ModelResolvePipe);
            side.SetDepthState(default);
            side.SetRasterState(default);
            ReadOnlySpan<ImageBinding> maps = [new(0, v.Accum, s.Nearest), new(1, v.Reveal, s.Nearest)];
            VkBindTally.Count(VkBindBy.Gui);
            side.BindSet(0, new BindSet(default, default, maps, default));
            side.Draw(3);
            b = new Bound();
            Rect(side, in l);
        }
        return count == 0 || Draws(vk, s.Side!, ref b, in l, true, gamma, log, ModelPhase.Hosted, count);
    }
}
