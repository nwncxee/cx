using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The programs the Rust passes hold by slot, loaded by name: Rust reads the text, builds it and offers it to the
/// slot (<see cref="RustHost.ProgLoad"/>). Here is what a load needs of the shim around it: the toolchain's folders ahead
/// of a compile, and the fallback count after an override is lost. Cold; the game's thread.</summary>
internal static class SlotPrograms
{
    /// <summary>Slot <paramref name="slot"/> of pass <paramref name="pass"/> (<c>RustHost.Pass*</c>), overrides first. False when
    /// it holds no program now; Rust has said why.</summary>
    internal static bool Load(VkBackend? vk, byte pass, uint slot) => Load(vk, pass, slot, RustHost.ProgPlain, null, out _, out _) == 0;

    /// <summary>The same in <paramref name="form"/>, over the hosted stage's text when it is that slot: 0, the pass's refusal, or
    /// <see cref="RustHost.ProgNothing"/>. <paramref name="fellBack"/>: an override was lost on the way.
    /// <paramref name="declared"/>: what the hosted stage's program declares.</summary>
    internal static uint Load(VkBackend? vk, byte pass, uint slot, uint form, ProgHosted? hosted, out bool fellBack, out List<VkOpaque> declared)
    {
        VulkanToolchain.Prepare();
        uint code = RustHost.ProgLoad(vk?.Handle ?? 0, pass, slot, form, hosted, VkGlsl.ScalarBlocks, out string[] lost, out var opaques);
        VulkanToolchain.DrainCacheDamage();
        foreach (string name in lost) AlloyRenderer.NotePassShaderFallback(name);
        fellBack = lost.Length > 0;
        declared = opaques.ConvertAll(VkGlsl.ToOpaque);
        return code;
    }

    /// <summary>Program <paramref name="id"/> of the GUI pass from two stages made here: a content pair's or a window's. False
    /// when it was refused, logged.</summary>
    internal static bool LoadInterface(VkBackend? vk, uint id, string label, string vs, string fs, IReadOnlyDictionary<string, uint> units)
    {
        VulkanToolchain.Prepare();
        uint code = RustHost.ProgLoadInterface(vk?.Handle ?? 0, id, label, vs, fs, units, VkGlsl.ScalarBlocks);
        VulkanToolchain.DrainCacheDamage();
        return code == 0;
    }

    /// <summary>The shipped program of a slot as Vulkan GLSL, over <paramref name="hosted"/>'s text when given. Any thread.</summary>
    internal static VkProgramText Text(byte pass, uint slot, ProgHosted? hosted = null)
        => VkGlsl.ToProgramText(RustHost.ProgSlotText(pass, slot, hosted, VkGlsl.ScalarBlocks));

    /// <summary>Compute stage <paramref name="cs"/> into slot <paramref name="slot"/> of pass <paramref name="pass"/>; empty
    /// is a refusal, for good under <paramref name="last"/>. False when the slot did not take it.</summary>
    internal static unsafe bool LoadCompute(VkBackend? vk, byte pass, byte slot, string label, byte[] cs, bool last)
    {
        if (RustHost.ProgTaker is { } take) return take(new ProgOffer(pass, slot, label, cs, [], last)) == 0;
        fixed (byte* p = cs)
            return RustHost.cxrs_alloy_program_load(vk?.Handle ?? 0, pass, slot, p, (nuint)cs.Length, null, 0, last ? (byte)1 : (byte)0) == 0;
    }
}
