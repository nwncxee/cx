using CX.Rhi;

namespace CX.Alloy;

/// <summary>What both halves of order-independent transparency share: the knobs the route and the resolve read,
/// the resolve's own stage, and the period line's clause. The pass itself is <c>AlloyRenderer.VkOit</c>, which
/// draws the weighted-blended pair (McGuire &amp; Bavoil 2013) -- one unsorted pass, depth-tested and writing no
/// depth, composited in one full-screen draw.</summary>
internal static class OitPass
{
    internal static void Attachments(ref PipelineDesc d)
    {
        d.Targets.ColorCount = 2;
        d.Targets.Colors[0] = Format.Rgba16F;
        d.Targets.Colors[1] = Format.R16F;
        d.Blend[0] = new AttachmentBlend(true, BlendFactor.One, BlendFactor.One, BlendFactor.One, BlendFactor.One);
        d.Blend[1] = new AttachmentBlend(true, BlendFactor.Zero, BlendFactor.OneMinusSrcColor, BlendFactor.Zero, BlendFactor.OneMinusSrcColor);
    }

    /// <summary>The 4-attachment OIT pass when deferred foliage lighting (<c>light.oitfoliage</c>) is active:
    /// <c>oAccum</c> (0, Rgba16F), <c>oReveal</c> (1, R16F), <c>oFolAlbedo</c> (2, Rgba16F), <c>oFolNormal</c>
    /// (3, Rgba16F). <c>LitOitFoliage</c> masks off <c>oAccum</c> and additively accumulates into the foliage
    /// pair; every other OIT writer masks off the foliage pair and writes <c>oAccum</c> as usual. Both share
    /// <c>oReveal</c>.</summary>
    internal static void FoliageAttachments(ref PipelineDesc d, bool isFoliageWriter)
    {
        d.Targets.ColorCount = 4;
        d.Targets.Colors[0] = Format.Rgba16F;
        d.Targets.Colors[1] = Format.R16F;
        d.Targets.Colors[2] = Format.Rgba16F;
        d.Targets.Colors[3] = Format.Rgba16F;
        var add = new AttachmentBlend(true, BlendFactor.One, BlendFactor.One, BlendFactor.One, BlendFactor.One);
        var masked = new AttachmentBlend(Masked: ColorMask.All);
        d.Blend[0] = isFoliageWriter ? masked : add;
        d.Blend[1] = new AttachmentBlend(true, BlendFactor.Zero, BlendFactor.OneMinusSrcColor, BlendFactor.Zero, BlendFactor.OneMinusSrcColor);
        d.Blend[2] = isFoliageWriter ? add : masked;
        d.Blend[3] = isFoliageWriter ? add : masked;
    }

    /// <summary><c>/alloy oit</c>: 0 = the sorted, depth-writing pass (A/B instrument), 1 = the weighted pair.</summary>
    internal static int Mode => Renderer.Oit.V;

    /// <summary><c>/alloy oitviz</c>: 1 = revealage as grey, 2 = accumulated mean colour, 3 = accumulated weight/10.
    /// Unblended.</summary>
    internal static int Viz => Renderer.OitViz.V;

    /// <summary>Will the blended range go through the pair this frame, as far as the route can tell before it? The
    /// route then orders that range by state, not distance.</summary>
    internal static bool OrderFree => Mode != 0;

    /// <summary>Will the resolve composite each object id once this frame? Never: there are no per-pixel lists,
    /// so an object's overlapping parts thicken it as the weighted pair does.</summary>
    internal static bool Dedupes => false;

    /// <summary>Composite: colour = accum.rgb / accum.a (the weighted mean), alpha = revealage, under
    /// ONE_MINUS_SRC_ALPHA / SRC_ALPHA.</summary>
    internal static string OitResolveFs => ShaderSource.Get("cx_oitresolve_f.glsl");

    internal static string Stats(int frames) => Mode == 0 ? "oit off" : "oit on";
}
