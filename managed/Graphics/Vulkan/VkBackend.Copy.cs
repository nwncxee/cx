using System;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Rhi;
using Vortice.ShaderCompiler;
using Vortice.Vulkan;

namespace CX.Graphics.Rhi;

/// <summary>
/// The seam's two image copies on Vulkan: <see cref="Op.CopyImage"/> texel for texel and <see cref="Op.BlitImage"/>
/// scaled. Both move their images into the transfer layouts themselves and leave them there -- the next bind or
/// attachment transitions them on -- and both refuse inside a render pass, where Vulkan forbids a barrier.
/// </summary>
internal sealed unsafe partial class VkBackend
{
    /// <summary>A block of <paramref name="c"/>'s source into its destination, texel for texel, one mip and one
    /// layer of each. The two must share an aspect: a depth image copies to a depth image, colour to colour.</summary>
    private bool CopyImg(in CopyImageCmd c)
    {
        if (_inPass) return Fault("CopyImage inside a render pass -- a copy is not a draw, and its barriers cannot run there");
        if (!_images.TryGet(c.Src.Value, out VkImg src)) return Fault("CopyImage: stale source image");
        if (!_images.TryGet(c.Dst.Value, out VkImg dst)) return Fault("CopyImage: stale destination image");
        if (c.W <= 0 || c.H <= 0 || c.D <= 0) return Fault($"CopyImage {src.Desc.Label} to {dst.Desc.Label}: a {c.W}x{c.H}x{c.D} block");
        if (CopyMissing(src.Desc.Use, true) is { } sw) return Fault($"CopyImage: {src.Desc.Label} {sw}");
        if (CopyMissing(dst.Desc.Use, false) is { } dwhy) return Fault($"CopyImage: {dst.Desc.Label} {dwhy}");
        if (Aspect(src.Desc.Fmt) != Aspect(dst.Desc.Fmt))
            return Fault($"CopyImage {src.Desc.Label} ({src.Desc.Fmt}) to {dst.Desc.Label} ({dst.Desc.Fmt}): different aspects");
        if (CopySizeMismatch(src.Desc.Fmt, dst.Desc.Fmt) is string size)
            return Fault($"CopyImage {src.Desc.Label} ({src.Desc.Fmt}) to {dst.Desc.Label} ({dst.Desc.Fmt}): {size}");
        // a size-compatible copy between a block format and one texel per block counts its extent in the SOURCE's texels
        bool sc = src.Desc.Fmt.IsCompressed(), dc = dst.Desc.Fmt.IsCompressed();
        int dw = sc == dc ? c.W : dc ? c.W * 4 : c.W / 4, dh = sc == dc ? c.H : dc ? c.H * 4 : c.H / 4;
        if (!Inside(src, c.From, c.W, c.H, c.D, out string why)) return Fault($"CopyImage: the source block is {why} of {src.Desc.Label}");
        if (!Inside(dst, c.To, dw, dh, c.D, out why)) return Fault($"CopyImage: the destination block is {why} of {dst.Desc.Label}");
        if (NeedsFullAliasInit(dst) && !CoversWholeMip(dst, c.To, dw, dh, c.D))
            return Fault($"CopyImage into aliased {dst.Desc.Label} ({dst.Group!.Name}): partial region ({c.To.X}, {c.To.Y}) {dw}x{dh} "
                       + "leaves uninitialized aliased memory/metadata after UNDEFINED transition");
        Transition(src, VkImageLayout.TransferSrcOptimal);
        Transition(dst, VkImageLayout.TransferDstOptimal);
        Flush();
        var r = new VkImageCopy
        {
            srcSubresource = Sub(src, c.From), srcOffset = At(src, c.From),
            dstSubresource = Sub(dst, c.To), dstOffset = At(dst, c.To),
            extent = new VkExtent3D { width = (uint)c.W, height = (uint)c.H, depth = (uint)c.D },
        };
        _vkd.vkCmdCopyImage(_cmd, src.Image, VkImageLayout.TransferSrcOptimal, dst.Image,
                            VkImageLayout.TransferDstOptimal, 1, &r);
        dst.Written = true;
        return true;
    }

    /// <summary><see cref="Op.ClearImage"/>: every mip and layer of a colour image zeroed.</summary>
    private bool ClearImg(ImageId i)
    {
        if (_inPass) return Fault("ClearImage inside a render pass");
        if (!_images.TryGet(i.Value, out VkImg img)) return Fault("ClearImage: stale image");
        if (Aspect(img.Desc.Fmt) != VkImageAspectFlags.Color) return Fault($"ClearImage: {img.Desc.Label} is not a colour image");
        if (CopyMissing(img.Desc.Use, false) is { } why) return Fault($"ClearImage: {img.Desc.Label} {why} -- a clear outside a pass is a transfer");
        Transition(img, VkImageLayout.TransferDstOptimal);
        Flush();
        var zero = new VkClearColorValue();
        var range = new VkImageSubresourceRange
        {
            aspectMask = VkImageAspectFlags.Color, levelCount = Vortice.Vulkan.Vulkan.VK_REMAINING_MIP_LEVELS,
            layerCount = Vortice.Vulkan.Vulkan.VK_REMAINING_ARRAY_LAYERS,
        };
        _vkd.vkCmdClearColorImage(_cmd, img.Image, VkImageLayout.TransferDstOptimal, &zero, 1, &range);
        img.Written = true;
        return true;
    }

    /// <summary><see cref="Op.ClearDepthLayers"/>: a run of a depth array's layers set to one depth, as a transfer.
    /// The barrier it takes still covers the whole image, so the run is thrift in passes and clears, not in ordering.</summary>
    private bool ClearDepthLayersImg(in ClearDepthCmd c)
    {
        if (_inPass) return Fault("ClearDepthLayers inside a render pass");
        if (!_images.TryGet(c.Image.Value, out VkImg img)) return Fault("ClearDepthLayers: stale image");
        if ((Aspect(img.Desc.Fmt) & VkImageAspectFlags.Depth) == 0)
            return Fault($"ClearDepthLayers: {img.Desc.Label} is not a depth image");
        if (CopyMissing(img.Desc.Use, false) is { } why)
            return Fault($"ClearDepthLayers: {img.Desc.Label} {why} -- a clear outside a pass is a transfer");
        int layers = Layers(img.Desc);
        if (c.Layers <= 0 || !Bounds.Inside(c.First, c.Layers, layers))
            return Fault($"ClearDepthLayers: layers {c.First}..{c.First + c.Layers - 1} of {img.Desc.Label}, which has {layers}");
        Transition(img, VkImageLayout.TransferDstOptimal);
        Flush();
        var value = new VkClearDepthStencilValue(c.Depth, 0);
        var range = new VkImageSubresourceRange
        {
            aspectMask = Aspect(img.Desc.Fmt), levelCount = Vortice.Vulkan.Vulkan.VK_REMAINING_MIP_LEVELS,
            baseArrayLayer = (uint)c.First, layerCount = (uint)c.Layers,
        };
        _vkd.vkCmdClearDepthStencilImage(_cmd, img.Image, VkImageLayout.TransferDstOptimal, &value, 1, &range);
        img.Written = true;
        return true;
    }

    /// <summary><see cref="Op.GenerateMips"/>: the chain blitted down from the base, the image left shader-readable.</summary>
    private bool MipsImg(ImageId i)
    {
        if (_inPass) return Fault("GenerateMips inside a render pass");
        if (_onAsync) return Fault("GenerateMips on the async compute queue, which cannot blit");
        if (!_images.TryGet(i.Value, out VkImg img)) return Fault("GenerateMips: stale image");
        return img.Desc.Mips == 1 || BlitMips(img);
    }

    /// <summary>A scaled copy of <paramref name="c"/>'s source rectangle into its destination rectangle, mip 0 and
    /// layer 0. A depth blit filters NEAREST whatever the command asked: Vulkan allows a linear filter on the colour
    /// aspect alone.</summary>
    private bool BlitImg(in BlitImageCmd c)
    {
        if (_inPass) return Fault("BlitImage inside a render pass -- a blit is not a draw, and its barriers cannot run there");
        if (_onAsync) return Fault("BlitImage on the async compute queue, which cannot blit");
        if (!_images.TryGet(c.Src.Value, out VkImg src)) return Fault("BlitImage: stale source image");
        if (!_images.TryGet(c.Dst.Value, out VkImg dst)) return Fault("BlitImage: stale destination image");
        if (c.From.W <= 0 || c.From.H <= 0 || c.To.W <= 0 || c.To.H <= 0)
            return Fault($"BlitImage {src.Desc.Label} to {dst.Desc.Label}: {c.From.W}x{c.From.H} to {c.To.W}x{c.To.H}");
        if (src.Desc.Samples > 1)
            return Fault($"BlitImage: {src.Desc.Label} is multisampled, and a resolve takes vkCmdResolveImage, which is not on this backend");
        if (CopyMissing(src.Desc.Use, true) is { } sw) return Fault($"BlitImage: {src.Desc.Label} {sw}");
        if (CopyMissing(dst.Desc.Use, false) is { } dw) return Fault($"BlitImage: {dst.Desc.Label} {dw}");
        if (Aspect(src.Desc.Fmt) != Aspect(dst.Desc.Fmt))
            return Fault($"BlitImage {src.Desc.Label} ({src.Desc.Fmt}) to {dst.Desc.Label} ({dst.Desc.Fmt}): different aspects");
        if (!Inside(src, new ImageRegion(0, c.From.X, c.From.Y, 0), c.From.W, c.From.H, 1, out string why))
            return Fault($"BlitImage: the source rectangle is {why} of {src.Desc.Label}");
        if (!Inside(dst, new ImageRegion(0, c.To.X, c.To.Y, 0), c.To.W, c.To.H, 1, out why))
            return Fault($"BlitImage: the destination rectangle is {why} of {dst.Desc.Label}");
        if (NeedsFullAliasInit(dst) && !CoversWholeMip(dst, new ImageRegion(0, c.To.X, c.To.Y, 0), c.To.W, c.To.H, 1))
            return Fault($"BlitImage into aliased {dst.Desc.Label} ({dst.Group!.Name}): partial region ({c.To.X}, {c.To.Y}) {c.To.W}x{c.To.H} "
                       + "leaves uninitialized aliased memory/metadata after UNDEFINED transition");
        Transition(src, VkImageLayout.TransferSrcOptimal);
        Transition(dst, VkImageLayout.TransferDstOptimal);
        Flush();
        var b = new VkImageBlit
        {
            srcSubresource = new VkImageSubresourceLayers { aspectMask = Aspect(src.Desc.Fmt), layerCount = 1 },
            dstSubresource = new VkImageSubresourceLayers { aspectMask = Aspect(dst.Desc.Fmt), layerCount = 1 },
        };
        b.srcOffsets[0] = new VkOffset3D { x = c.From.X, y = c.From.Y, z = 0 };
        b.srcOffsets[1] = new VkOffset3D { x = c.From.X + c.From.W, y = c.From.Y + c.From.H, z = 1 };
        b.dstOffsets[0] = new VkOffset3D { x = c.To.X, y = c.To.Y, z = 0 };
        b.dstOffsets[1] = new VkOffset3D { x = c.To.X + c.To.W, y = c.To.Y + c.To.H, z = 1 };
        VkFilter f = c.Filter == Filter.Linear && !src.Desc.Fmt.IsDepth() ? VkFilter.Linear : VkFilter.Nearest;
        _vkd.vkCmdBlitImage(_cmd, src.Image, VkImageLayout.TransferSrcOptimal, dst.Image,
                            VkImageLayout.TransferDstOptimal, 1, &b, f);
        dst.Written = true;
        return true;
    }

    /// <summary>One region's subresource: its mip, and the layer <see cref="ImageRegion.Z"/> names for an array or a
    /// cube (a 3D image has one layer and spends Z on the slice instead).</summary>
    private static VkImageSubresourceLayers Sub(VkImg img, in ImageRegion r) => new()
    {
        aspectMask = Aspect(img.Desc.Fmt), mipLevel = (uint)r.Mip,
        baseArrayLayer = (uint)(img.Desc.Kind == ImageKind.Tex3D ? 0 : r.Z), layerCount = 1,
    };

    /// <summary>One region's texel origin; a 3D image's <see cref="ImageRegion.Z"/> is its slice.</summary>
    private static VkOffset3D At(VkImg img, in ImageRegion r)
        => new() { x = r.X, y = r.Y, z = img.Desc.Kind == ImageKind.Tex3D ? r.Z : 0 };

    /// <summary>True when <paramref name="dst"/> is an aliased image whose next transfer write transitions from
    /// <c>VK_IMAGE_LAYOUT_UNDEFINED</c> (either claiming the lane for this frame or never initialized yet).</summary>
    private static bool NeedsFullAliasInit(VkImg dst)
        => dst.Group is AliasGroup g && (g.Owner != dst.AliasMemberId || dst.Layout == VkImageLayout.Undefined);

    /// <summary>True when the destination region covers every texel of <paramref name="at"/>'s mip (and every slice for 3D).</summary>
    private static bool CoversWholeMip(VkImg img, in ImageRegion at, int w, int h, int d)
    {
        int lw = Math.Max(img.Desc.W >> at.Mip, 1), lh = Math.Max(img.Desc.H >> at.Mip, 1);
        int ld = img.Desc.Kind == ImageKind.Tex3D ? Math.Max(img.Desc.D >> at.Mip, 1) : 1;
        return at.X == 0 && at.Y == 0 && w == lw && h == lh
            && (img.Desc.Kind != ImageKind.Tex3D || (at.Z == 0 && d == ld));
    }

    /// <summary>Does the block fit inside <paramref name="img"/>? Validation would say so too, but a named refusal
    /// points at the pass rather than at the driver.</summary>
    private static bool Inside(VkImg img, in ImageRegion r, int w, int h, int d, out string why)
    {
        why = "";
        if (r.Mip < 0 || r.Mip >= img.Desc.Mips) { why = $"on mip {r.Mip}, past the {img.Desc.Mips}"; return false; }
        int layers = img.Desc.Kind is ImageKind.Cube or ImageKind.CubeArray ? img.Desc.Layers * 6
                   : img.Desc.Kind == ImageKind.Tex3D ? 1 : img.Desc.Layers;
        int lw = Math.Max(img.Desc.W >> r.Mip, 1), lh = Math.Max(img.Desc.H >> r.Mip, 1);
        int ld = img.Desc.Kind == ImageKind.Tex3D ? Math.Max(img.Desc.D >> r.Mip, 1) : 1;
        if (img.Desc.Kind == ImageKind.Tex3D)
        {
            if (!Bounds.Inside(r.Z, d, ld)) { why = $"slices {r.Z}..{r.Z + d} of {ld}"; return false; }
        }
        else if (r.Z < 0 || r.Z >= layers || d != 1) { why = $"layer {r.Z} of {layers} with depth {d}"; return false; }
        if (!Bounds.Inside(r.X, w, lw) || !Bounds.Inside(r.Y, h, lh))
        {
            why = $"({r.X}, {r.Y}) + {w}x{h}, outside the mip's {lw}x{lh}";
            return false;
        }
        return true;
    }

    /// <summary>One texel's bytes, or one 4x4 block's for a compressed format: what a texel-for-texel copy between
    /// two formats needs to match.</summary>
    private static int TexelOrBlockBytes(Format f) => f.IsCompressed() ? f.BlockBytes() : TexelBytes(f);

    /// <summary>Why a texel-for-texel copy between these two formats is illegal, or null where it is legal: Vulkan's
    /// size compatibility, which asks only that one texel of each -- one 4x4 block where a format has them -- weigh
    /// the same, and converts nothing, so two sizes need a blit.</summary>
    private static string? CopySizeMismatch(Format src, Format dst)
    {
        if (TexelOrBlockBytes(src) == TexelOrBlockBytes(dst)) return null;
        if (src.IsCompressed() != dst.IsCompressed()) return "a block is not one texel's size";
        if (src.IsCompressed()) return "two block formats whose blocks are different sizes";
        return "a copy converts nothing, so the two formats must be one size -- BlitImage converts";
    }

    /// <summary>The copy stage's local size, as <c>cx_readback_c.glsl</c> declares it.</summary>
    private const int CopyCheckGroup = 8;
    /// <summary>The fixture's size: a 4x4 source, copied as a 2x2 block and blitted as a 2:1 reduction.</summary>
    private const int CopyCheckSize = 4;

    /// <summary>Both copies on this device, once per device, against a hand-made fixture. Oracle: a 4x4 R32F ramp of
    /// 1..16 written by hand, and the destination texels worked out here for a 2x2 block copy at an offset and for a
    /// 1:2 NEAREST blit whose destination centres all land inside a source texel -- never on its boundary, where
    /// nearest is the driver's choice.</summary>
    internal void CopyDeviceCheck(ExtenderLog log)
    {
        var check = new Checker(log, "VkBackend.CopyDeviceCheck");
        const int n = CopyCheckSize, half = n / 2;
        var ramp = new float[n * n];
        for (int i = 0; i < ramp.Length; i++) ramp[i] = i + 1;
        ImageId src = Fixture(n, n, "copy check source"), dst = Fixture(n, n, "copy check destination"),
                big = Fixture(n, n, "copy check blit target");
        BufferId outBuf = CreateBuffer(new BufferDesc(ramp.Length * sizeof(uint), BufferUse.Storage | BufferUse.CopySrc,
                                                      MemoryKind.Device, "copy check read-back"));
        PipelineId copier = CopyChecker();
        bool made = !src.IsNull && !dst.IsNull && !big.IsNull && !outBuf.IsNull && !copier.IsNull;
        check.Expect(made, "the fixture's three images, read-back buffer and copy stage exist");
        if (made)
        {
            var cl = new CommandList("vk copy check", 4096, log);
            // a fresh image holds undefined texels, so "untouched" below needs a known zero under the copy
            bool up = Upload(src, 0, 0, MemoryMarshal.AsBytes(ramp.AsSpan()))
                   && Upload(dst, 0, 0, MemoryMarshal.AsBytes(new float[ramp.Length].AsSpan()));
            check.Expect(up, "the 4x4 ramp uploads into the source and the destination is zeroed");
            // the source's bottom-right 2x2 -- 11, 12 over 15, 16 -- into the destination's top-left
            cl.CopyImage(new CopyImageCmd(src, new ImageRegion(0, half, half, 0), dst, new ImageRegion(0, 0, 0, 0), half, half, 1));
            var got = new float[ramp.Length];
            check.Expect(Submit(cl) && Read(cl, copier, dst, outBuf, n, n, got),
                "the copy submits and the destination reads back");
            check.Expect(got[0] == 11f && got[1] == 12f && got[n] == 15f && got[n + 1] == 16f,
                $"the copied 2x2 lands as 11, 12 over 15, 16 (got {got[0]}, {got[1]}, {got[n]}, {got[n + 1]})");
            check.Expect(got[half] == 0f && got[n * half] == 0f,
                $"...and nothing outside the block is touched (got {got[half]}, {got[n * half]})");

            cl.Reset();
            // the source's top-left 2x2 -- 1, 2 over 5, 6 -- stretched over the whole 4x4: each destination centre
            // sits at a quarter or three quarters of a source texel, so NEAREST doubles every one
            cl.BlitImage(new BlitImageCmd(src, new Rect(0, 0, half, half), big, new Rect(0, 0, n, n), Filter.Nearest));
            var grown = new float[ramp.Length];
            check.Expect(Submit(cl) && Read(cl, copier, big, outBuf, n, n, grown),
                "the blit submits and its target reads back");
            check.Expect(grown[0] == 1f && grown[1] == 1f && grown[2] == 2f && grown[3] == 2f,
                $"the 1:2 blit's first row is 1, 1, 2, 2 (got {grown[0]}, {grown[1]}, {grown[2]}, {grown[3]})");
            check.Expect(grown[n] == 1f && grown[n * 2] == 5f && grown[n * 3 + 3] == 6f,
                $"...its second row repeats the first, and its lower half doubles 5 and 6 (got {grown[n]}, {grown[n * 2]}, {grown[n * 3 + 3]})");
            PackedBlitCheck(check, copier, outBuf, log);
        }
        Destroy(src); Destroy(dst); Destroy(big); Destroy(outBuf); Destroy(copier);
        log.Info(check.Ok ? "VkBackend.CopyDeviceCheck: passed" : "VkBackend.CopyDeviceCheck: FAILED -- see above");
    }

    /// <summary>The 1:1 converting blit the grass ground copy makes -- half floats into three packed ones -- on a
    /// device that offers the packed format the way a ground copy is reached; nothing where one does not, since there
    /// the copy takes half floats too. Oracle: a red ramp of 1..16, a green one of 100 up and a flat blue 200, every
    /// value a step both formats land on exactly, so red comes back unchanged and neither other in its place.</summary>
    private void PackedBlitCheck(Checker check, PipelineId copier, BufferId outBuf, ExtenderLog log)
    {
        const int n = CopyCheckSize;
        const float green = 100f, blue = 200f;
        const ImageUse packedUse = ImageUse.Sampled | ImageUse.CopyDst;
        if (FormatMissing(Format.R11G11B10F, packedUse) is string why)
        {
            log.Info($"VkBackend.CopyDeviceCheck: no converting blit to check -- {why}, so no target takes it");
            return;
        }
        ImageId wide = CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, n, n, 1, 1, 1, 1,
                                                 ImageUse.Sampled | ImageUse.CopySrc | ImageUse.CopyDst, "copy check half source"));
        ImageId packed = CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R11G11B10F, n, n, 1, 1, 1, 1,
                                                   packedUse, "copy check packed target"));
        var texels = new Half[n * n * 4];
        for (int i = 0; i < n * n; i++)
        {
            texels[i * 4] = (Half)(i + 1);
            texels[i * 4 + 1] = (Half)(green + i);
            texels[i * 4 + 2] = (Half)blue;
            texels[i * 4 + 3] = (Half)1f;
        }
        bool made = !wide.IsNull && !packed.IsNull
                 && Upload(wide, 0, 0, MemoryMarshal.AsBytes(texels.AsSpan()));
        check.Expect(made, "the converting blit's half-float source and packed target exist and the ramp uploads");
        if (made)
        {
            var cl = new CommandList("vk packed blit check", 1024, log);
            var whole = new Rect(0, 0, n, n);
            cl.BlitImage(new BlitImageCmd(wide, whole, packed, whole, Filter.Nearest));
            var got = new float[n * n];
            check.Expect(Submit(cl) && Read(cl, copier, packed, outBuf, n, n, got),
                "the converting blit submits and the packed target reads back");
            int bad = -1;
            for (int i = 0; i < got.Length; i++) if (got[i] != i + 1) { bad = i; break; }
            check.Expect(bad < 0, $"every packed red comes back as its 1..16 ramp (texel {bad} came back {(bad < 0 ? 0f : got[bad])}, "
                                + $"not {bad + 1}; green was {green} up and blue {blue})");
        }
        Destroy(wide); Destroy(packed);
    }

    private ImageId Fixture(int w, int h, string label)
        => CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R32F, w, h, 1, 1, 1, 1,
                                     ImageUse.Sampled | ImageUse.CopySrc | ImageUse.CopyDst, label));

    /// <summary>The one-word float copy stage of <c>cx_readback_c.glsl</c>.</summary>
    private PipelineId CopyChecker()
    {
        const string Version = VkGlsl.Version;
        string src = CX.Alloy.ShaderSource.Get("cx_readback_c.glsl").Replace(Version, Version + "#define CX_READBACK_WORDS 1\n");
        return CreateCompute(src, "vk copy check reader");
    }

    /// <summary><paramref name="img"/>'s texels through the copy stage into <paramref name="buf"/>, submitted and
    /// read back as floats.</summary>
    private bool Read(CommandList cl, PipelineId copier, ImageId img, BufferId buf, int w, int h, float[] into)
    {
        cl.Reset();
        cl.SetPipeline(copier);
        cl.BindSet(0, new BindSet(default, [new BufferBinding(CX.Alloy.SsboSlots.ReadbackOut, buf)], [new ImageBinding(0, img)], default));
        cl.Dispatch((w + CopyCheckGroup - 1) / CopyCheckGroup, (h + CopyCheckGroup - 1) / CopyCheckGroup);
        return Submit(cl) && ReadBack(buf, MemoryMarshal.AsBytes(into.AsSpan(0, w * h)));
    }
}
