using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Rhi;
using static CX.Graphics.Rhi.VkNative;

namespace CX.Graphics.Rhi;

internal sealed unsafe partial class VkBackend
{
    /// <summary>SPIR-V's OpDecorate and its Binding decoration, transcribed from the specification's tables.</summary>
    private const uint OpDecorate = 71, DecorationBinding = 33;

    /// <summary>vulkan_core.h's bits the barrier examples name, by hand: the draw stages VERTEX 0x8 | GEOMETRY 0x40 |
    /// FRAGMENT 0x80, COMPUTE_SHADER 0x800, and SHADER_STORAGE_READ 2^33 / WRITE 2^34.</summary>
    private const ulong DrawStageBits = 0xC8, ComputeStageBit = 0x800, StorageReadBit = 1ul << 33, StorageWriteBit = 1ul << 34;

    /// <summary>What a buffer use answers (<c>cx_core</c>'s <c>USE_FLAG_*</c>): it ordered an epoch, and it left a
    /// memory barrier pending.</summary>
    private const byte UseFlagOrdered = 1, UseFlagHasPending = 2;

    /// <summary>The present mode per swap interval, the copy and region rules and the ported passes' stages, asked of
    /// the Rust rules the device runs and proven off-device where shaderc loads. Oracles: vulkan_core.h's present modes
    /// (IMMEDIATE 0, FIFO 2, FIFO_RELAXED 3) and access bits by hand; the size-compatibility rule and level sizes written
    /// by hand; shaderc's acceptance of the translated text; SPIR-V binding numbers read by the specification's opcodes
    /// against hand-written ones.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        check.Expect(RustHost.P16VkPresentModeForInterval(0) == 0 && RustHost.P16VkPresentModeForInterval(1) == 2
                  && RustHost.P16VkPresentModeForInterval(2) == 2 && RustHost.P16VkPresentModeForInterval(-1) == 3,
            "a swap interval did not pick its present mode: 0 IMMEDIATE, 1 and 2 FIFO, -1 FIFO_RELAXED");
        check.Expect(!SizesMatch(Format.Rgba16F, Format.R11G11B10F) && !SizesMatch(Format.Bc1, Format.Bc3)
                  && SizesMatch(Format.Rgba8, Format.Bgra8) && SizesMatch(Format.Bc1, Format.Rgba16F),
            "a copy is refused between formats of unequal texel or block size alone: eight bytes into four and a BC1 block into a "
          + "BC3 one are, four bytes into four of another channel order and a BC1 block into one eight-byte texel are not");
        check.Expect(!Inside(0, 0, 0, 9, 8) && !Inside(4, 0, 0, 8, 8) && !Inside(0, 0, 1, 8, 8) && Inside(4, 4, 0, 4, 4),
            "a copy's or a blit's rectangle is refused where it is wider than its image, where its origin pushes it off the edge and "
          + "where its layer is past the one, and allowed where it ends on the edge");
        var bc1 = new ImageDesc(ImageKind.Tex2D, Format.Bc1, 64, 64, 1, 7, 1, 1, ImageUse.Sampled, "");
        var bc3 = new ImageDesc(ImageKind.Tex2D, Format.Bc3, 5, 3, 1, 1, 1, 1, ImageUse.Sampled, "");
        var rgba = new ImageDesc(ImageKind.Tex2D, Format.Rgba8, 7, 5, 1, 3, 1, 1, ImageUse.Sampled, "");
        check.Expect(LevelBytes(bc1, 0) == 2048 && LevelBytes(bc1, 6) == 8 && LevelBytes(bc3, 0) == 32 && LevelBytes(rgba, 1) == 24,
            "a level's bytes: BC1 64x64 is 16x16 blocks of 8 (2048), its 1x1 mip one block (8); BC3 5x3 is 2x1 blocks of 16 (32); RGBA8 7x5's mip 1 is 3x2 texels (24)");
        CheckReadOnlySsboBarriers(check);
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero)
        {
            check.Skip("on-device: the pilot's stages compile at the device's first pipeline, not at boot");
            return;
        }
        check.Expect(Translate("int i = gl_VertexID;") == "int i = gl_VertexIndex;", "GL's vertex index is spelled Vulkan's");
        bool staged = true;
        foreach (string leaf in VulkanToolchain.Libraries) staged &= VulkanToolchain.Load(leaf);
        if (!staged) { check.Skip("the staged shaderc did not load"); return; }
        Stage(check, "cx_fullscreen_v", ShaderStage.Vertex, []);
        Stage(check, "cx_post_vs", ShaderStage.Vertex, []);
        // a uniform block's GL point lands at 48 + point, a storage block's at 64 + point, a sampler on its unit
        Stage(check, "cx_ssao_fs", ShaderStage.Fragment, [0, 51]);
        Stage(check, "cx_ssaoblur_fs", ShaderStage.Fragment, [0, 1, 51]);
        Stage(check, "cx_cull_c", ShaderStage.Compute, [12, 51, 72, 73, 74, 75, 76, 77, 78, 79]);
        Stage(check, "cx_cullsort_c", ShaderStage.Compute, [51, 72, 74, 75, 77]);
        CheckSpirvWritableStorageMask(check);
        check.Expect(CX.Alloy.ShaderSource.Get("cx_cull_c.glsl").Contains($"layout(binding = {CX.Alloy.CullPass.PyramidUnit}) uniform sampler2D uPyramid;"),
            "the cull stage's pyramid sampler sits on the unit both backends bind it to");
        log.Info(check.Ok ? "VkBackend.SelfCheck: passed" : "VkBackend.SelfCheck: FAILED");

        static bool SizesMatch(Format a, Format b) => RustHost.P16VkCopySizeMismatch((byte)a, (byte)b) == RustHost.P16VkCopySizeOk;
        // an 8x8 single-layer, single-mip 2D image
        static bool Inside(int x, int y, int layer, int w, int h)
            => RustHost.P16VkImageRegionInside((byte)ImageKind.Tex2D, 8, 8, 1, 1, 1, 0, x, y, layer, w, h, 1).Code == RustHost.P16VkRegionOk;
    }

    /// <summary>Oracle: the read/write hazards by hand -- read after read orders nothing, a write after a read and a read
    /// after a write each order an epoch and leave a barrier -- against the barrier tracker the device records with.</summary>
    private static void CheckReadOnlySsboBarriers(Checker check)
    {
        IntPtr bars = cxrs_vk_barriers_new(0);
        if (bars == IntPtr.Zero) { check.Expect(false, "the barrier tracker was not made"); return; }
        try
        {
            cxrs_vk_barriers_reset_buf(bars, 1);
            cxrs_vk_barriers_reset_buf(bars, 2);
            uint* slots = stackalloc uint[2] { 1u, 2u };
            ulong* stages = stackalloc ulong[2] { DrawStageBits, DrawStageBits };
            ulong* roAccess = stackalloc ulong[2] { StorageReadBit, StorageReadBit };
            byte f0 = cxrs_vk_barriers_use_buffers(bars, slots, stages, roAccess, 2, 0);
            byte f1 = cxrs_vk_barriers_use_buffers(bars, slots, stages, roAccess, 2, 0);
            check.Expect(f0 == 0 && f1 == 0 && cxrs_vk_barriers_epoch(bars) == 0,
                "repeated read-only SSBO binds must not trigger an epoch order or pending memory barrier");

            byte fWar = cxrs_vk_barriers_use_buffer_checked(bars, 1u, ComputeStageBit, StorageReadBit | StorageWriteBit, 0);
            check.Expect(fWar == (UseFlagOrdered | UseFlagHasPending) && cxrs_vk_barriers_epoch(bars) == 1,
                "a writable SSBO bind after a read must order and queue a memory barrier (WAR)");
            cxrs_vk_barriers_drop(bars);

            byte fRaw = cxrs_vk_barriers_use_buffer_checked(bars, 1u, DrawStageBits, StorageReadBit, 0);
            check.Expect(fRaw == (UseFlagOrdered | UseFlagHasPending) && cxrs_vk_barriers_epoch(bars) == 2,
                "a read-only SSBO bind after a write must order and queue a memory barrier (RAW)");
            cxrs_vk_barriers_drop(bars);

            byte fRar = cxrs_vk_barriers_use_buffer_checked(bars, 1u, ComputeStageBit, StorageReadBit, 0);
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
        byte[]? spv = VulkanToolchain.Compile(src, "vk-ssbo-ro-check", ShaderStage.Compute, out string err);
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

    private static void Stage(Checker check, string name, ShaderStage kind, uint[] bindings)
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
