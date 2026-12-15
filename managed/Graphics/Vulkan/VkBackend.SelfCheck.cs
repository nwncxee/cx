using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Rhi;
using Vortice.ShaderCompiler;
using Vortice.Vulkan;

namespace CX.Graphics.Rhi;

internal sealed unsafe partial class VkBackend
{
    /// <summary>SPIR-V's OpDecorate and its Binding decoration, transcribed from the specification's tables.</summary>
    private const uint OpDecorate = 71, DecorationBinding = 33;

    /// <summary>The present mode per swap interval and the ported passes' stages, proven off-device where shaderc loads.
    /// Oracles: the interval-to-mode table and the size-compatibility rule written by hand; shaderc's acceptance of the
    /// translated text; SPIR-V binding numbers read by the specification's opcodes against hand-written ones; format
    /// tokens and each layout's barrier scope as vulkan_core.h's bits, by hand.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        DepthGateSelfCheck(check);
        string? noSwap = Gate(new VkVersion(1, 3, 0), n => n != "VK_KHR_swapchain");
        check.Expect(noSwap != null && noSwap.Contains("VK_KHR_swapchain", StringComparison.Ordinal),
            $"a Vulkan 1.3 GPU with no swapchain is not refused for it ({noSwap ?? "not refused"})");
        check.Expect(Mode(0) == VkPresentModeKHR.Immediate && Mode(1) == VkPresentModeKHR.Fifo && Mode(2) == VkPresentModeKHR.Fifo
                  && Mode(-1) == VkPresentModeKHR.FifoRelaxed, "a swap interval did not pick its present mode");
        check.Expect(ScopeIs(VkImageLayout.ColorAttachmentOptimal, 0x400, 0x180) && ScopeIs(VkImageLayout.DepthStencilAttachmentOptimal, 0x300, 0x600)
                  && ScopeIs(VkImageLayout.ShaderReadOnlyOptimal, 0x8C8, 0x100000000) && ScopeIs(VkImageLayout.General, 0x8C8, 0x600000000)
                  && ScopeIs(VkImageLayout.TransferSrcOptimal, 0x1000, 0x800) && ScopeIs(VkImageLayout.TransferDstOptimal, 0x1000, 0x1000)
                  && ScopeIs(VkImageLayout.Undefined, 0, 0),
            "a layout's barrier scope: colour = COLOR_ATTACHMENT_OUTPUT 0x400 with its read|write 0x180; depth = EARLY|LATE_FRAGMENT_TESTS "
          + "0x300 with 0x600; sampled = VERTEX|GEOMETRY|FRAGMENT|COMPUTE 0x8C8 with SHADER_SAMPLED_READ 2^32; general = the same "
          + "stages with SHADER_STORAGE_READ|WRITE; transfer = ALL_TRANSFER 0x1000 with TRANSFER_READ 0x800 / WRITE 0x1000; undefined none");
        check.Expect(((ulong)WriteAccess & 0x400001500) == 0x400001500 && ((ulong)WriteAccess & 0x300000A80) == 0,
            "a barrier's source makes the writes available -- SHADER_STORAGE_WRITE 2^34, COLOR_ATTACHMENT_WRITE 0x100, "
          + "DEPTH_STENCIL_ATTACHMENT_WRITE 0x400, TRANSFER_WRITE 0x1000 -- and no read: SHADER_SAMPLED_READ 2^32, SHADER_STORAGE_READ "
          + "2^33, COLOR_ATTACHMENT_READ 0x80, DEPTH_STENCIL_ATTACHMENT_READ 0x200, TRANSFER_READ 0x800");
        check.Expect(UsageMissing(ImageUse.Sampled | ImageUse.ColorTarget, true) != null && UsageMissing(ImageUse.Storage, true) == null
                  && UsageMissing(ImageUse.ColorTarget | ImageUse.Storage, false) != null && UsageMissing(ImageUse.Sampled, false) == null,
            "a bind is refused for the usage its image lacks: a colour target bound as storage, a storage-only image sampled");
        check.Expect(AttachMissing(ImageUse.Sampled | ImageUse.Storage, false) != null && AttachMissing(ImageUse.ColorTarget, false) == null
                  && AttachMissing(ImageUse.ColorTarget, true) != null && AttachMissing(ImageUse.DepthTarget, true) == null,
            "an attachment is refused for the usage its image lacks: a sampled and storage image as colour, a colour target as depth");
        check.Expect(CopyMissing(ImageUse.Sampled | ImageUse.ColorTarget, true) != null && CopyMissing(ImageUse.CopySrc, true) == null
                  && CopyMissing(ImageUse.CopySrc, false) != null && CopyMissing(ImageUse.CopyDst, false) == null,
            "a transfer is refused for the copy flag its image lacks: a plain target as a source, a source-only image as a destination");
        check.Expect(CopyMissing(BufferUse.Storage, MemoryKind.Device) != null && CopyMissing(BufferUse.Storage | BufferUse.CopySrc, MemoryKind.Device) == null
                  && CopyMissing(BufferUse.CopyDst, MemoryKind.Readback) == null,
            "a buffer copy is refused for the copy flag its source lacks: a storage-only buffer as a source, where a readback "
          + "buffer is one whatever it declared");
        check.Expect(Settled(ImageUse.Sampled | ImageUse.CopyDst) == VkImageLayout.ShaderReadOnlyOptimal
                  && Settled(ImageUse.Grey | ImageUse.CopyDst) == VkImageLayout.ShaderReadOnlyOptimal
                  && Settled(ImageUse.CopyDst) == VkImageLayout.TransferDstOptimal,
            "a filled image settles in a layout its usage does not allow: the shader-readable one asks for the sampled "
          + "usage an upload alone does not declare");
        CheckUsageMask(check);
        CheckAliasAndBlend(check);
        check.Expect(CopySizeMismatch(Format.Rgba16F, Format.R11G11B10F) != null && CopySizeMismatch(Format.Bc1, Format.Bc3) != null
                  && CopySizeMismatch(Format.Rgba8, Format.Bgra8) == null && CopySizeMismatch(Format.Bc1, Format.Rgba16F) == null,
            "a copy is refused between formats of unequal texel or block size alone: eight bytes into four and a BC1 block into a "
          + "BC3 one are, four bytes into four of another channel order and a BC1 block into one eight-byte texel are not");
        check.Expect((ulong)Needs(ImageUse.Sampled) == 0x1001 && (ulong)Needs(ImageUse.Grey) == 0x1001
                  && (ulong)Needs(ImageUse.ColorTarget) == 0x180 && (ulong)Needs(ImageUse.DepthTarget) == 0x200
                  && (ulong)Needs(ImageUse.Storage) == 0x2 && (ulong)Needs(ImageUse.CopySrc) == 0x4400
                  && (ulong)Needs(ImageUse.CopyDst) == 0x8800
                  && (ulong)Needs(ImageUse.Transient | ImageUse.Async) == 0,
            "a usage asks for the wrong format features: sampled = SAMPLED_IMAGE 0x1 | FILTER_LINEAR 0x1000; colour = "
          + "COLOR_ATTACHMENT 0x80 | its BLEND 0x100; depth = DEPTH_STENCIL_ATTACHMENT 0x200; storage = STORAGE_IMAGE 0x2; "
          + "a copy source = BLIT_SRC 0x400 | TRANSFER_SRC 0x4000 and a destination = BLIT_DST 0x800 | TRANSFER_DST 0x8000; "
          + "a transient or async image asks for none");
        ImageUse loose = 0;
        for (int b = 0; b < 16; b++)
        {
            var one = (ImageUse)(1 << b);
            if (((one & FeatureBound) != 0) != (Needs(one) != 0)) loose |= one;
        }
        check.Expect(loose == 0, $"a use is listed as mapped to a format feature and maps to none, or the other way about: {loose}");
        check.Expect(UnmappedUse((ImageUse)(1 << 15)) != null && UnmappedUse(ImageUse.Sampled | ImageUse.Transient) == null,
            "a use neither mapped to a format feature nor named feature-free passes as offered, rather than being the answer "
          + "a format is refused with");
        check.Expect((Needs(ImageUse.Sampled | ImageUse.ColorTarget)
                    & ~(VkFormatFeatureFlags.SampledImageFilterLinear | VkFormatFeatureFlags.ColorAttachmentBlend))
                   == (VkFormatFeatureFlags.SampledImage | VkFormatFeatureFlags.ColorAttachment),
            "a sampled colour target that excuses the linear filter and the attachment blend -- the record pair, which "
          + "every stage point-samples and no pass blends into -- asks for more than SAMPLED_IMAGE | COLOR_ATTACHMENT");
        check.Expect((ulong)Needs(ImageUse.Sampled | ImageUse.ColorTarget | ImageUse.Storage | ImageUse.CopySrc) == 0x5583,
            "a target that is sampled, attached, stored into and copied from asks for something other than the union "
          + "of the four's features (0x5583)");
        var eight = new VkImg { Desc = new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, 8, 8, 1, 1, 1, 1, ImageUse.CopySrc, "") };
        check.Expect(!Inside(eight, new ImageRegion(0, 0, 0, 0), 9, 8, 1, out _) && !Inside(eight, new ImageRegion(0, 4, 0, 0), 8, 8, 1, out _)
                  && !Inside(eight, new ImageRegion(0, 0, 0, 1), 8, 8, 1, out _) && Inside(eight, new ImageRegion(0, 4, 4, 0), 4, 4, 1, out _),
            "a copy's or a blit's rectangle is refused where it is wider than its image, where its origin pushes it off the edge and "
          + "where its layer is past the one, and allowed where it ends on the edge");
        CheckSetCache(check);
        CheckAsyncFamily(check);
        CheckTransferFamily(check);
        CheckToAsync(check);
        CheckReadOnlySsboBarriers(check);
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero)
        {
            check.Skip("on-device: the pilot's stages compile at the device's first pipeline, not at boot");
            return;
        }
        check.Expect(Translate("int i = gl_VertexID;") == "int i = gl_VertexIndex;", "GL's vertex index is spelled Vulkan's");
        check.Expect((int)Of(Format.R8) == 9 && (int)Of(Format.Rg16F) == 83 && (int)Of(Format.R32F) == 100
                  && (int)Of(Format.Rgba8) == 37 && (int)Of(Format.Rgba8Srgb) == 43 && (int)Of(Format.Bgra8) == 44 && (int)Of(Format.Rgba16F) == 97,
            "the seam's formats are vulkan_core.h's R8_UNORM 9, R16G16_SFLOAT 83, R32_SFLOAT 100, R8G8B8A8_UNORM 37, _SRGB 43, B8G8R8A8_UNORM 44, R16G16B16A16_SFLOAT 97");
        check.Expect((int)Winding(false) == 1 && (int)Winding(true) == 0,
            "GL's CCW front is vulkan_core.h's FRONT_FACE_CLOCKWISE 1 and its CW COUNTER_CLOCKWISE 0: Vulkan's area carries the opposite sign");
        check.Expect((int)Of(Format.D32F) == 126 && (int)Of(Format.Bc1) == 131 && (int)Of(Format.Bc1A) == 133
                  && (int)Of(Format.Bc3) == 137 && (int)Of(Format.Bc5) == 141 && (int)Of(Format.Bc7) == 145,
            "depth and BC formats are vulkan_core.h's D32_SFLOAT 126, BC1_RGB 131, BC1_RGBA 133, BC3 137, BC5 141, BC7 145");
        check.Expect((int)AttribFormat(new VertexAttrib(4, 4, VertexType.Packed1010102Norm, 0)) == 65
                  && (int)AttribFormat(new VertexAttrib(8, 4, VertexType.U8, 0)) == 39
                  && (int)AttribFormat(new VertexAttrib(5, 4, VertexType.U8Norm, 0)) == 37
                  && (int)AttribFormat(new VertexAttrib(0, 3, VertexType.Float, 0)) == 106,
            "the arena's attribute shapes are A2B10G10R10_SNORM_PACK32 65, R8G8B8A8_USCALED 39, _UNORM 37, R32G32B32_SFLOAT 106");
        var bc1 = new ImageDesc(ImageKind.Tex2D, Format.Bc1, 64, 64, 1, 7, 1, 1, ImageUse.Sampled, "");
        var bc3 = new ImageDesc(ImageKind.Tex2D, Format.Bc3, 5, 3, 1, 1, 1, 1, ImageUse.Sampled, "");
        var rgba = new ImageDesc(ImageKind.Tex2D, Format.Rgba8, 7, 5, 1, 3, 1, 1, ImageUse.Sampled, "");
        check.Expect(LevelBytes(bc1, 0) == 2048 && LevelBytes(bc1, 6) == 8 && LevelBytes(bc3, 0) == 32 && LevelBytes(rgba, 1) == 24,
            "a level's bytes: BC1 64x64 is 16x16 blocks of 8 (2048), its 1x1 mip one block (8); BC3 5x3 is 2x1 blocks of 16 (32); RGBA8 7x5's mip 1 is 3x2 texels (24)");
        bool staged = true;
        foreach (string leaf in VulkanToolchain.Libraries) staged &= VulkanToolchain.Load(leaf);
        if (!staged) { check.Skip("the staged shaderc did not load"); return; }
        Stage(check, "cx_fullscreen_v", ShaderKind.VertexShader, []);
        Stage(check, "cx_post_vs", ShaderKind.VertexShader, []);
        // a uniform block's GL point lands at 48 + point, a storage block's at 64 + point, a sampler on its unit
        Stage(check, "cx_ssao_fs", ShaderKind.FragmentShader, [0, 51]);
        Stage(check, "cx_ssaoblur_fs", ShaderKind.FragmentShader, [0, 1, 51]);
        Stage(check, "cx_cull_c", ShaderKind.ComputeShader, [12, 51, 72, 73, 74, 75, 76, 77, 78, 79]);
        Stage(check, "cx_cullsort_c", ShaderKind.ComputeShader, [51, 72, 74, 75, 77]);
        CheckSpirvWritableStorageMask(check);
        check.Expect(CX.Alloy.ShaderSource.Get("cx_cull_c.glsl").Contains($"layout(binding = {CX.Alloy.CullPass.PyramidUnit}) uniform sampler2D uPyramid;"),
            "the cull stage's pyramid sampler sits on the unit both backends bind it to");
        log.Info(check.Ok ? "VkBackend.SelfCheck: passed" : "VkBackend.SelfCheck: FAILED");
    }

    /// <summary>Oracle: vulkan_core.h's usage bits by hand -- TRANSFER_SRC 1, TRANSFER_DST 2, SAMPLED 4, STORAGE 8,
    /// COLOR 0x10, DEPTH_STENCIL 0x20, TRANSIENT 0x40 -- against what each declared use asks for.</summary>
    private static void CheckUsageMask(Checker check)
    {
        static uint U(ImageUse use, Format f = Format.Rgba8) => (uint)Usage(use, f);
        check.Expect(U(ImageUse.Sampled | ImageUse.ColorTarget) == 0x14 && U(ImageUse.Grey) == 4
                  && U(ImageUse.Storage | ImageUse.CopySrc | ImageUse.CopyDst) == 0xB,
            "a declared use asked for more or less than its own usage bits");
        check.Expect(U(ImageUse.DepthTarget, Format.D32F) == 0x20 && U(ImageUse.ColorTarget, Format.D32F) == 0x20
                  && U(ImageUse.Async) == 0 && U(ImageUse.DepthTarget | ImageUse.Transient, Format.D32F) == 0x60,
            "a depth format did not attach at the depth point, or a queue flag or a transient target asked wrongly");
        static string? R(ImageUse use, bool shared = false, Format f = Format.D32F)
            => UseRefusal(new ImageDesc(ImageKind.Tex2D, f, 4, 4, 1, 1, 1, 1, use, "", shared ? nameof(AliasGroup) : null));
        check.Expect(R(ImageUse.Async, f: Format.Rgba8) != null && R(ImageUse.DepthTarget) == null
                  && R(ImageUse.DepthTarget | ImageUse.Transient) == null
                  && R(ImageUse.DepthTarget | ImageUse.Transient | ImageUse.Sampled) != null
                  && R(ImageUse.Transient) != null && R(ImageUse.DepthTarget | ImageUse.Transient, shared: true) != null,
            "a useless or impossible image was not refused: no use at all, a transient target that is sampled, "
          + "a transient non-attachment, or a transient target in an alias lane");
    }

    /// <summary>Oracle: vulkan_core.h's create flags by hand -- CUBE_COMPATIBLE 0x10, ALIAS 0x400 -- and the
    /// multi-attachment independent-blend rule that bakes OIT / decal / masked-MRT blend state statically.</summary>
    private static void CheckAliasAndBlend(Checker check)
    {
        static uint FlagsOf(ImageKind kind, bool aliased)
            => (uint)ImageInfo(new ImageDesc(kind, Format.R16F, 16, 16, 1, 1, 1, 1, ImageUse.Sampled | ImageUse.ColorTarget, "",
                                             aliased ? nameof(AliasGroup) : null), null).flags;
        check.Expect(FlagsOf(ImageKind.Tex2D, false) == 0u
                  && FlagsOf(ImageKind.Tex2D, true) == 0x400u
                  && FlagsOf(ImageKind.Cube, false) == 0x10u
                  && FlagsOf(ImageKind.Cube, true) == 0x410u,
            "ImageInfo flags: aliased images must set VK_IMAGE_CREATE_ALIAS_BIT (0x400) alongside CUBE_COMPATIBLE (0x10) when cubed");

        var single = new PipelineDesc();
        single.Targets.ColorCount = 1;
        single.Targets.Colors[0] = Format.Rgba16F;
        single.Blend[0] = new AttachmentBlend(true, BlendFactor.SrcAlpha, BlendFactor.OneMinusSrcAlpha,
                                              BlendFactor.SrcAlpha, BlendFactor.OneMinusSrcAlpha);
        var uniformMrt = new PipelineDesc();
        uniformMrt.Targets.ColorCount = 2;
        uniformMrt.Targets.Colors[0] = Format.Rgba16F;
        uniformMrt.Targets.Colors[1] = Format.Rgba16F;
        var oitAccum = new PipelineDesc();
        oitAccum.Targets.ColorCount = 2;
        oitAccum.Targets.Colors[0] = Format.Rgba16F;
        oitAccum.Targets.Colors[1] = Format.R16F;
        oitAccum.Blend[0] = new AttachmentBlend(true, BlendFactor.One, BlendFactor.One, BlendFactor.One, BlendFactor.One);
        oitAccum.Blend[1] = new AttachmentBlend(true, BlendFactor.Zero, BlendFactor.OneMinusSrcColor,
                                                BlendFactor.Zero, BlendFactor.OneMinusSrcColor);
        var oitResolve = new PipelineDesc();
        oitResolve.Targets.ColorCount = 2;
        oitResolve.Targets.Colors[0] = Format.Rgba16F;
        oitResolve.Targets.Colors[1] = Format.R8;
        oitResolve.Blend[0] = new AttachmentBlend(true, BlendFactor.OneMinusSrcAlpha, BlendFactor.SrcAlpha,
                                                  BlendFactor.OneMinusSrcAlpha, BlendFactor.SrcAlpha);
        oitResolve.Blend[1] = new AttachmentBlend(true, BlendFactor.One, BlendFactor.OneMinusSrcColor,
                                                  BlendFactor.One, BlendFactor.OneMinusSrcColor);
        var decal = new PipelineDesc();
        decal.Targets.ColorCount = 2;
        decal.Targets.Colors[0] = Format.Rgba16F;
        decal.Targets.Colors[1] = Format.Rg32F;
        decal.Blend[0] = new AttachmentBlend(true, BlendFactor.One, BlendFactor.OneMinusSrcAlpha,
                                             BlendFactor.Zero, BlendFactor.OneMinusSrcAlpha);
        decal.Blend[1] = new AttachmentBlend(true, BlendFactor.One, BlendFactor.One, BlendFactor.One, BlendFactor.One, BlendOp.Min);
        var maskedMrt = new PipelineDesc();
        maskedMrt.Targets.ColorCount = 2;
        maskedMrt.Targets.Colors[0] = Format.Rgba16F;
        maskedMrt.Targets.Colors[1] = Format.Rgba32Ui;
        maskedMrt.Blend[1] = new AttachmentBlend(Masked: ColorMask.All);

        check.Expect(UseDynamicBlend(true, in single) && !UseDynamicBlend(false, in single) && UseDynamicBlend(true, in uniformMrt),
            "single-attachment and uniform-blend pipelines keep dynamic blend when the device offers it");
        check.Expect(!UseDynamicBlend(true, in oitAccum) && !UseDynamicBlend(true, in oitResolve)
                  && !UseDynamicBlend(true, in decal) && !UseDynamicBlend(true, in maskedMrt),
            "multi-attachment pipelines with independent per-attachment blends (OIT accum/reveal, OIT resolve, decals, masked MRT) bake blend statically");
        check.Expect(OutputKey(in oitAccum, UseDynamicBlend(true, in oitAccum)).Contains(" baked", StringComparison.Ordinal)
                  && OutputKey(in single, UseDynamicBlend(true, in single)).EndsWith(" dyn", StringComparison.Ordinal),
            "output library key reflects baked blend for OIT and dynamic blend for single-attachment forward draws");
    }

    /// <summary>Oracle: hand-written binding strings and set handles. A set comes back only for the bindings it was
    /// written with -- not for a prefix, a longer string or one field changed -- two strings that share a hash both
    /// stay, and a clear forgets every set.</summary>
    private static void CheckSetCache(Checker check)
    {
        static BindingKey K(uint binding, ulong obj = 7) => new(binding, VkDescriptorType.CombinedImageSampler, VkImageLayout.ShaderReadOnlyOptimal, obj, 3, 0, 0);
        using var c = new SetCache();
        BindingKey[] a = [K(1), K(2), K(3), K(4)], b = [K(1), K(2), K(3), K(4, obj: 8)];
        check.Expect(!c.TryGet(a, out _), "an empty cache held a set");
        c.Add(a, 11);
        check.Expect(c.TryGet(a, out ulong got) && got == 11, "the set written with bindings 1-4 did not come back for them");
        check.Expect(!c.TryGet(b, out _), "binding 4 on another view found the set written with the first");
        check.Expect(!c.TryGet(a.AsSpan(..3), out _) && !c.TryGet([.. a, K(5)], out _), "a prefix or an extension of bindings 1-4 found its set");
        c.Add(b, 12);
        c.AddHashed(a.AsSpan(..1), 7, 13);
        c.AddHashed(a.AsSpan(..2), 7, 14);
        check.Expect(c.TryGetHashed(a.AsSpan(..1), 7, out ulong h1) && h1 == 13 && c.TryGetHashed(a.AsSpan(..2), 7, out ulong h2) && h2 == 14,
            "two strings on one hash: one lost its set to the other");
        check.Expect(c.TryGet(a, out got) && got == 11 && c.TryGet(b, out got) && got == 12, "a later add lost an earlier set");
        BindingKey[] sameBucket = [K(1, obj: 99)];
        c.AddHashed(sameBucket, 7, 15);
        c.InvalidateObject(99);
        check.Expect(!c.TryGetHashed(sameBucket, 7, out _)
                  && c.TryGetHashed(a.AsSpan(..1), 7, out h1) && h1 == 13
                  && c.TryGetHashed(a.AsSpan(..2), 7, out h2) && h2 == 14,
            "invalidating one entry in a hash bucket tombstones it without hiding earlier entries on the same hash");
        c.InvalidateObject(8);
        check.Expect(!c.TryGet(b, out _) && c.TryGet(a, out got) && got == 11,
            "invalidating object 8 dropped b while keeping a");
        c.Add(b, 16);
        check.Expect(c.TryGet(b, out got) && got == 16, "re-adding b after invalidation did not return its new set");
        BindingKey[] samp = [new(1, VkDescriptorType.CombinedImageSampler, VkImageLayout.ShaderReadOnlyOptimal, 10, 42, 0, 0)];
        c.Add(samp, 17);
        c.InvalidateSampler(42);
        check.Expect(!c.TryGet(samp, out _) && c.TryGet(a, out got) && got == 11 && c.TryGet(b, out got) && got == 16,
            "invalidating sampler 42 dropped samp while keeping entries on sampler 3");
        c.Clear();
        check.Expect(!c.TryGet(a, out _) && !c.TryGet(b, out _) && !c.TryGetHashed(a.AsSpan(..1), 7, out _), "a cleared cache held a set");
        c.Add(b, 21);
        check.Expect(c.TryGet(b, out got) && got == 21 && !c.TryGet(a, out _), "after a clear, a new set did not come back alone");
    }

    /// <summary>Oracle: hand-written family tables shaped as an RTX 3070, an RDNA card and an Intel iGPU report them. The
    /// async queue is a family that computes without drawing; none, or one with no queues, leaves a single queue.</summary>
    private static void CheckAsyncFamily(Checker check)
    {
        static VkQueueFamilyProperties F(VkQueueFlags f, uint n) => new() { queueFlags = f, queueCount = n };
        const VkQueueFlags G = VkQueueFlags.Graphics | VkQueueFlags.Compute | VkQueueFlags.Transfer, C = VkQueueFlags.Compute | VkQueueFlags.Transfer;
        check.Expect(AsyncFamily([F(G, 16), F(VkQueueFlags.Transfer, 2), F(C, 8)]) == 2, "the 3070's compute family 2 was not the async one");
        check.Expect(AsyncFamily([F(G, 1), F(C, 4), F(VkQueueFlags.Transfer, 2)]) == 1, "the RDNA compute family 1 was not the async one");
        check.Expect(AsyncFamily([F(G, 1)]) == -1, "a device with one graphics family named an async one");
        check.Expect(AsyncFamily([F(G, 1), F(C, 0)]) == -1, "a compute family with no queues was taken");
        check.Expect(AsyncFamily([F(G, 1), F(G, 4)]) == -1, "a second graphics family was taken as the compute-only one");
    }

    /// <summary>Oracle: a hand-written RDNA family table, whose compute family (which also copies) comes before its
    /// copy-only one: the transfer queue is the copy-only family, never the async one.</summary>
    private static void CheckTransferFamily(Checker check)
    {
        VkExtent3D texel = new() { width = 1, height = 1, depth = 1 };
        VkQueueFamilyProperties F(VkQueueFlags f) => new() { queueFlags = f, queueCount = 2, minImageTransferGranularity = texel };
        check.Expect(TransferFamily([F(VkQueueFlags.Graphics | VkQueueFlags.Compute | VkQueueFlags.Transfer),
                                     F(VkQueueFlags.Compute | VkQueueFlags.Transfer), F(VkQueueFlags.Transfer)]) == 2,
            "the RDNA copy-only family 2 was not the transfer one");
    }

    /// <summary>Oracle: vulkan_core.h's bits, by hand. A barrier side on the async queue keeps its compute and transfer
    /// stages and only the accesses those make; ALL_COMMANDS keeps everything; a graphics-only side keeps nothing.</summary>
    private static void CheckToAsync(Checker check)
    {
        static (ulong, ulong) Cut(ulong stages, ulong access)
        {
            var s = (VkPipelineStageFlags2)stages;
            var a = (VkAccessFlags2)access;
            ToAsync(ref s, ref a);
            return ((ulong)s, (ulong)a);
        }
        check.Expect(Cut(0x888, 0x100000004) == (0x800, 0x100000000),
            "VERTEX|FRAGMENT|COMPUTE 0x888 with SHADER_SAMPLED_READ 2^32 and VERTEX_ATTRIBUTE_READ 4 is COMPUTE 0x800 with the sampled read alone");
        check.Expect(Cut(0x1080, 0x400001000) == (0x1000, 0x1000),
            "ALL_TRANSFER|FRAGMENT 0x1080 with SHADER_STORAGE_WRITE 2^34 and TRANSFER_WRITE 0x1000 is ALL_TRANSFER with TRANSFER_WRITE alone");
        check.Expect(Cut(0x400, 0x100) == (0, 0), "COLOR_ATTACHMENT_OUTPUT 0x400 with its write 0x100 is nothing on a compute queue");
        check.Expect(Cut(0x10000, 0x18000) == (0x10000, 0x18000), "ALL_COMMANDS 0x10000 with MEMORY_READ|WRITE 0x18000 stays whole");
    }

    /// <summary>Off-device: read-only SSBO binds do not trigger spurious barriers on read-after-read while writable
    /// SSBO binds still trigger write-after-read and read-after-write barriers, and SPIR-V inspection distinguishes
    /// <c>readonly buffer</c> from writable <c>buffer</c> / <c>writeonly buffer</c>.</summary>
    private static void CheckReadOnlySsboBarriers(Checker check)
    {
        IntPtr bars = cxrs_vk_barriers_new(0);
        try
        {
            cxrs_vk_barriers_reset_buf(bars, 1);
            cxrs_vk_barriers_reset_buf(bars, 2);
            uint* slots = stackalloc uint[2] { 1u, 2u };
            ulong* stages = stackalloc ulong[2] { (ulong)DrawStages, (ulong)DrawStages };
            ulong* roAccess = stackalloc ulong[2] { (ulong)VkAccessFlags2.ShaderStorageRead, (ulong)VkAccessFlags2.ShaderStorageRead };
            byte f0 = cxrs_vk_barriers_use_buffers(bars, slots, stages, roAccess, 2, 0);
            byte f1 = cxrs_vk_barriers_use_buffers(bars, slots, stages, roAccess, 2, 0);
            check.Expect(f0 == 0 && f1 == 0 && cxrs_vk_barriers_epoch(bars) == 0,
                "repeated read-only SSBO binds must not trigger an epoch order or pending memory barrier");

            byte fWar = cxrs_vk_barriers_use_buffer_checked(bars, 1u, (ulong)VkPipelineStageFlags2.ComputeShader, (ulong)StorageAccess, 0);
            check.Expect(fWar == (UseFlagOrdered | UseFlagHasPending) && cxrs_vk_barriers_epoch(bars) == 1,
                "a writable SSBO bind after a read must order and queue a memory barrier (WAR)");
            cxrs_vk_barriers_drop(bars);

            byte fRaw = cxrs_vk_barriers_use_buffer_checked(bars, 1u, (ulong)DrawStages, (ulong)VkAccessFlags2.ShaderStorageRead, 0);
            check.Expect(fRaw == (UseFlagOrdered | UseFlagHasPending) && cxrs_vk_barriers_epoch(bars) == 2,
                "a read-only SSBO bind after a write must order and queue a memory barrier (RAW)");
            cxrs_vk_barriers_drop(bars);

            byte fRar = cxrs_vk_barriers_use_buffer_checked(bars, 1u, (ulong)VkPipelineStageFlags2.ComputeShader, (ulong)VkAccessFlags2.ShaderStorageRead, 0);
            check.Expect(fRar == 0 && cxrs_vk_barriers_epoch(bars) == 2,
                "a second read-only SSBO bind in the post-write epoch must not re-order");
        }
        finally
        {
            cxrs_vk_barriers_free(bars);
        }
    }

    private static void CheckSpirvWritableStorageMask(Checker check)
    {
        const string src = """
            #version 450
            layout(local_size_x = 1) in;
            layout(std430, binding = 0) readonly buffer RoA { vec4 a1; vec4 a2[]; };
            layout(std430, binding = 1) buffer RwB { uint b[]; };
            layout(std430, binding = 2) writeonly buffer WoC { uint c[]; };
            layout(std430, binding = 3) readonly buffer RoD { uint d[]; };
            void main() { b[0] = uint(a1.x + a2[0].x) + d[0]; c[0] = b[0]; }
            """;
        byte[]? spv = VulkanToolchain.Compile(src, "vk-ssbo-ro-check", ShaderKind.ComputeShader, out string err);
        if (spv != null)
        {
            uint mask = VkSpirv.WritableStorageMask(spv, VulkanToolchain.StorageBase);
            check.Expect(mask == ((1u << 1) | (1u << 2)),
                $"SPIR-V writable storage mask expected 0x6 (slots 1,2 writable; slots 0,3 readonly), got 0x{mask:x}");
        }
        else
        {
            check.Expect(false, $"vk-ssbo-ro-check failed to compile ({err})");
        }
    }

    private static bool ScopeIs(VkImageLayout l, ulong stages, ulong access)
        => (ulong)Scope(l).Stages == stages && (ulong)Scope(l).Access == access;

    private static void Stage(Checker check, string name, ShaderKind kind, uint[] bindings)
    {
        string src = Translate(CX.Alloy.ShaderSource.Get(name + ".glsl"));
        byte[]? spirv = VulkanToolchain.Compile(src, name, kind, out string error);
        check.Expect(spirv != null, $"{name} compiles for Vulkan ({error})");
        if (spirv == null) return;
        var got = new SortedSet<uint>();
        ReadOnlySpan<uint> words = System.Runtime.InteropServices.MemoryMarshal.Cast<byte, uint>(spirv);
        for (int i = 5; i < words.Length;)
        {
            uint op = words[i] & 0xFFFF, n = words[i] >> 16;
            if (n == 0) break;
            if (op == OpDecorate && n >= 4 && words[i + 2] == DecorationBinding) got.Add(words[i + 3]);
            i += (int)n;
        }
        check.Expect(got.SetEquals(bindings), $"{name} binds [{string.Join(", ", got)}], expected [{string.Join(", ", bindings)}]");
    }
}
