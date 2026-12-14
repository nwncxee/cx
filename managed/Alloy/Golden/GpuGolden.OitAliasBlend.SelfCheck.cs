using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;
using Vortice.ShaderCompiler;

namespace CX.Alloy;

/// <summary>
/// Aliased OIT accumulation and resolve: aliases <see cref="Format.Rgba16F"/> (<c>accum</c>) and
/// <see cref="Format.R16F"/> (<c>reveal</c>) onto the same lanes as <see cref="Format.Rgba32Ui"/> G-buffer
/// stand-ins, exercises <c>VK_IMAGE_CREATE_ALIAS_BIT</c> + baked multi-attachment OIT blending
/// (<c>One/One</c> + <c>Zero/OneMinusSrcColor</c>) and resolves with <c>OneMinusSrcAlpha/SrcAlpha</c>
/// alongside the reactive mask. Oracle: hand-worked McGuire-Bavoil weighted-blended OIT for alpha 1.0 and 0.5.
/// </summary>
internal static partial class GpuGolden
{
    [StructLayout(LayoutKind.Sequential)]
    private struct OitLayerPush { public Vector4 Color; }

    private const string OitAccumFs =
        "#version 460 core\n"
      + "layout(push_constant) uniform CxOitTest { vec4 uColor; };\n"
      + "layout(location = 0) out vec4 oAccum;\n"
      + "layout(location = 1) out float oReveal;\n"
      + "void main() {\n"
      + "    float a = clamp(uColor.a, 0.0, 1.0);\n"
      + "    float w = 4.0;\n"
      + "    oAccum = vec4(uColor.rgb * a, a) * w;\n"
      + "    oReveal = a;\n"
      + "}\n";

    private const string OitResolveTestFs =
        "#version 460 core\n"
      + "layout(binding = 0) uniform sampler2D uAccum;\n"
      + "layout(binding = 1) uniform sampler2D uReveal;\n"
      + "layout(location = 0) out vec4 frag;\n"
      + "layout(location = 1) out float fragReact;\n"
      + "void main() {\n"
      + "    ivec2 p = ivec2(gl_FragCoord.xy);\n"
      + "    float reveal = texelFetch(uReveal, p, 0).r;\n"
      + "    if (!(reveal < 1.0)) discard;\n"
      + "    vec4 accum = texelFetch(uAccum, p, 0);\n"
      + "    vec3 c = accum.rgb / max(accum.a, 1e-5);\n"
      + "    frag = vec4(c, max(reveal, 0.0));\n"
      + "    fragReact = clamp(1.0 - reveal, 0.0, 0.9);\n"
      + "}\n";

    private static void OitAliasBlendSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        const int side = BlendSide;
        const int bpp = 8;
        const string laneWide = "golden oit wide", laneSecond = "golden oit second";

        byte[]? vsSpv = VulkanToolchain.Compile(BlendVs, "golden oit vs", ShaderKind.VertexShader, out string ve);
        byte[]? accSpv = VulkanToolchain.Compile(OitAccumFs, "golden oit accum fs", ShaderKind.FragmentShader, out string ae);
        byte[]? resSpv = VulkanToolchain.Compile(OitResolveTestFs, "golden oit resolve fs", ShaderKind.FragmentShader, out string re);
        ShaderId vs = vsSpv == null ? default : vk.CreateShader(ShaderStage.Vertex, vsSpv, "golden oit vs");
        ShaderId accFs = accSpv == null ? default : vk.CreateShader(ShaderStage.Fragment, accSpv, "golden oit accum fs");
        ShaderId resFs = resSpv == null ? default : vk.CreateShader(ShaderStage.Fragment, resSpv, "golden oit resolve fs");

        PipelineId accPipe = default, resPipe = default;
        if (!vs.IsNull && !accFs.IsNull && !resFs.IsNull)
        {
            var ad = new PipelineDesc
            {
                Vs = vs, Fs = accFs, Topo = Topology.Triangles, Raster = new RasterState(CullMode.None),
                Depth = new DepthState(false, false, CompareOp.Always), Label = "golden oit accum",
            };
            ad.Targets.ColorCount = 2;
            ad.Targets.Colors[0] = Format.Rgba16F;
            ad.Targets.Colors[1] = Format.R16F;
            ad.Targets.Depth = Format.Unknown;
            ad.Targets.Samples = 1;
            ad.Blend[0] = new AttachmentBlend(true, BlendFactor.One, BlendFactor.One, BlendFactor.One, BlendFactor.One);
            ad.Blend[1] = new AttachmentBlend(true, BlendFactor.Zero, BlendFactor.OneMinusSrcColor,
                                              BlendFactor.Zero, BlendFactor.OneMinusSrcColor);
            accPipe = vk.CreatePipeline(in ad);

            var rd = new PipelineDesc
            {
                Vs = vs, Fs = resFs, Topo = Topology.Triangles, Raster = new RasterState(CullMode.None),
                Depth = new DepthState(false, false, CompareOp.Always), Label = "golden oit resolve",
            };
            rd.Targets.ColorCount = 2;
            rd.Targets.Colors[0] = Format.Rgba16F;
            rd.Targets.Colors[1] = Format.R8;
            rd.Targets.Depth = Format.Unknown;
            rd.Targets.Samples = 1;
            rd.Blend[0] = new AttachmentBlend(true, BlendFactor.OneMinusSrcAlpha, BlendFactor.SrcAlpha,
                                              BlendFactor.OneMinusSrcAlpha, BlendFactor.SrcAlpha);
            rd.Blend[1] = new AttachmentBlend(true, BlendFactor.One, BlendFactor.OneMinusSrcColor,
                                              BlendFactor.One, BlendFactor.OneMinusSrcColor);
            resPipe = vk.CreatePipeline(in rd);
        }

        ImageId g0 = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba32Ui, side, side, 1, 1, 1, 1,
                                                  ImageUse.Sampled | ImageUse.ColorTarget, "golden g0", laneWide));
        ImageId g1 = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba32Ui, side, side, 1, 1, 1, 1,
                                                  ImageUse.Sampled | ImageUse.ColorTarget, "golden g1", laneSecond));
        ImageId accum = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, side, side, 1, 1, 1, 1,
                                                     ImageUse.Sampled | ImageUse.ColorTarget, "golden oit accum", laneWide));
        ImageId reveal = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R16F, side, side, 1, 1, 1, 1,
                                                      ImageUse.Sampled | ImageUse.ColorTarget, "golden oit reveal", laneSecond));
        ImageId hdr = PostImage(vk, Format.Rgba16F, side, side, ImageUse.ColorTarget | ImageUse.CopySrc, "golden oit hdr");
        ImageId react = PostImage(vk, Format.R8, side, side, ImageUse.ColorTarget | ImageUse.CopySrc, "golden oit react");
        SamplerId nearest = vk.CreateSampler(new SamplerDesc(Filter.Nearest, Filter.Nearest, MipMode.None, Wrap.Clamp));
        BufferId rb = vk.CreateBuffer(new BufferDesc(side * side * bpp, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden oit read"));

        if (accPipe.IsNull || resPipe.IsNull || g0.IsNull || g1.IsNull || accum.IsNull || reveal.IsNull
            || hdr.IsNull || react.IsNull || nearest.IsNull || rb.IsNull)
        {
            check.Expect(false, $"OIT alias/blend golden refused to build ({(vsSpv == null ? ve : accSpv == null ? ae : resSpv == null ? re : vk.LastFault)})");
        }
        else
        {
            try
            {
                var bg = new Vector4(0.2f, 0.4f, 0.6f, 1f);
                // Case 1: solid alpha = 1.0 (like an unsplit cloth banner) must overwrite bg completely, not discard.
                Vector4? solid = RunOitAliasCase(vk, log, g0, g1, accum, reveal, hdr, react, nearest, accPipe, resPipe, rb,
                                                 bg, new Vector4(0.8f, 0.2f, 0.1f, 1.0f), "golden oit solid");
                check.Expect(solid.HasValue, "aliased OIT alpha=1.0 readback succeeded");
                if (solid is Vector4 s)
                {
                    Near(check, "aliased OIT alpha=1.0 R", s.X, 0.8f, 2e-3);
                    Near(check, "aliased OIT alpha=1.0 G", s.Y, 0.2f, 2e-3);
                    Near(check, "aliased OIT alpha=1.0 B", s.Z, 0.1f, 2e-3);
                }

                // Case 2: alpha = 0.5 must blend 50/50 over bg: 0.5*(0.8, 0.2, 0.1) + 0.5*(0.2, 0.4, 0.6) = (0.5, 0.3, 0.35).
                Vector4? half = RunOitAliasCase(vk, log, g0, g1, accum, reveal, hdr, react, nearest, accPipe, resPipe, rb,
                                                bg, new Vector4(0.8f, 0.2f, 0.1f, 0.5f), "golden oit half");
                check.Expect(half.HasValue, "aliased OIT alpha=0.5 readback succeeded");
                if (half is Vector4 h)
                {
                    Near(check, "aliased OIT alpha=0.5 R", h.X, 0.5f, 2e-3);
                    Near(check, "aliased OIT alpha=0.5 G", h.Y, 0.3f, 2e-3);
                    Near(check, "aliased OIT alpha=0.5 B", h.Z, 0.35f, 2e-3);
                }
                if (solid is Vector4 sv && half is Vector4 hv)
                    log.Info(FormattableString.Invariant(
                        $"GpuGolden: aliased OIT blend, a=1 ({sv.X:F3},{sv.Y:F3},{sv.Z:F3}), a=0.5 ({hv.X:F3},{hv.Y:F3},{hv.Z:F3})"));
            }
            finally
            {
                vk.EndAliasFrame();
            }
        }

        vk.Destroy(rb); vk.Destroy(nearest); vk.Destroy(react); vk.Destroy(hdr);
        vk.Destroy(reveal); vk.Destroy(accum); vk.Destroy(g1); vk.Destroy(g0);
        vk.Destroy(resPipe); vk.Destroy(accPipe);
        vk.Destroy(resFs); vk.Destroy(accFs); vk.Destroy(vs);
    }

    private static Vector4? RunOitAliasCase(VkBackend vk, ExtenderLog log, ImageId g0, ImageId g1,
                                            ImageId accum, ImageId reveal, ImageId hdr, ImageId react, SamplerId nearest,
                                            PipelineId accPipe, PipelineId resPipe, BufferId rb,
                                            Vector4 bg, Vector4 layer, string label)
    {
        const int side = BlendSide;
        const int bpp = 8;
        vk.EndAliasFrame();
        var cl = new CommandList(label, 1 << 13, log);

        // Step 1: write G-buffer stand-ins (Rgba32Ui) on the same alias lanes and hand them off as read.
        ReadOnlySpan<ColorAttachment> gbufAt =
        [
            new ColorAttachment(hdr, 0, 0, LoadOp.Clear, StoreOp.Store, bg),
            new ColorAttachment(g0, 0, 0, LoadOp.Clear, StoreOp.Store, new Vector4(1f, 2f, 3f, 4f)),
            new ColorAttachment(g1, 0, 0, LoadOp.Clear, StoreOp.Store, new Vector4(5f, 6f, 7f, 8f)),
        ];
        cl.BeginRenderPass(new RenderPassDesc(gbufAt));
        cl.EndRenderPass();
        ReadOnlySpan<ImageId> gbufRead = [g0, g1];
        cl.ReadImages(gbufRead);

        // Step 2: claim the same lanes as OIT accum (Rgba16F) and reveal (R16F), clear to (0, 1), and accumulate.
        ReadOnlySpan<ColorAttachment> oitAt =
        [
            new ColorAttachment(accum, 0, 0, LoadOp.Clear, StoreOp.Store, Vector4.Zero),
            new ColorAttachment(reveal, 0, 0, LoadOp.Clear, StoreOp.Store, Vector4.One),
        ];
        cl.BeginRenderPass(new RenderPassDesc(oitAt));
        cl.SetViewport(0, 0, side, side);
        cl.SetScissor(0, 0, side, side);
        cl.SetPipeline(accPipe);
        var push = new OitLayerPush { Color = layer };
        cl.PushConstants(0, MemoryMarshal.AsBytes(new ReadOnlySpan<OitLayerPush>(in push)));
        cl.Draw(3);
        cl.EndRenderPass();
        ReadOnlySpan<ImageId> oitRead = [accum, reveal];
        cl.ReadImages(oitRead);

        // Step 3: resolve onto hdr + react with OneMinusSrcAlpha / SrcAlpha.
        ReadOnlySpan<ColorAttachment> resAt =
        [
            new ColorAttachment(hdr, 0, 0, LoadOp.Load, StoreOp.Store, default),
            new ColorAttachment(react, 0, 0, LoadOp.Clear, StoreOp.Store, Vector4.Zero),
        ];
        cl.BeginRenderPass(new RenderPassDesc(resAt));
        cl.SetViewport(0, 0, side, side);
        cl.SetScissor(0, 0, side, side);
        cl.SetPipeline(resPipe);
        Span<ImageBinding> imgs =
        [
            new ImageBinding(0, accum, nearest),
            new ImageBinding(1, reveal, nearest),
        ];
        cl.BindSet(0, new BindSet(default, default, imgs, default));
        cl.Draw(3);
        cl.EndRenderPass();

        if (!vk.Submit(cl) || PostRead(vk, log, hdr, side, side, bpp, rb) is not { } bytes) return null;
        return new Vector4((float)BitConverter.ToHalf(bytes, 0), (float)BitConverter.ToHalf(bytes, 2),
                           (float)BitConverter.ToHalf(bytes, 4), (float)BitConverter.ToHalf(bytes, 6));
    }
}
