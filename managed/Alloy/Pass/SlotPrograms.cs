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
        ProgLoaded p = Run(vk, pass, slot, form, hosted);
        fellBack = p.Lost.Length > 0;
        declared = p.Declares.Opaques.ConvertAll(VkGlsl.ToOpaque);
        return p.Code;
    }

    private static ProgLoaded Run(VkBackend? vk, byte pass, uint slot, uint form, ProgHosted? hosted)
    {
        VulkanToolchain.Prepare();
        ProgLoaded p = RustHost.ProgLoad(vk?.Handle ?? 0, pass, slot, form, hosted, VkGlsl.ScalarBlocks);
        VulkanToolchain.DrainCacheDamage();
        foreach (string name in p.Lost) AlloyRenderer.NotePassShaderFallback(name);
        return p;
    }

    /// <summary>Dispatch slot <paramref name="slot"/> of <paramref name="pass"/> made at <paramref name="at"/>, overrides
    /// first.</summary>
    internal static ProgLoaded Dispatch(VkBackend? vk, byte pass, uint slot, ProgAt at = default) => Run(vk, pass, slot, at.Form(owned: false), null);

    /// <summary>The same as a pipeline the caller owns, the pass untouched: null in <see cref="ProgLoaded.Pipe"/> when
    /// refused.</summary>
    internal static ProgLoaded Owned(VkBackend? vk, byte pass, uint slot, ProgAt at = default)
    {
        ProgLoaded p = Run(vk, pass, slot, at.Form(owned: true), null);
        vk?.WakeLinkerIfQueued();
        return p;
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
        => VkGlsl.ToProgramText(RustHost.ProgSlotText(pass, slot, RustHost.ProgPlain, hosted, live: false, VkGlsl.ScalarBlocks));

    /// <summary>The text of a dispatch slot made at <paramref name="at"/>: the shipped one, or, <paramref name="live"/> and on the
    /// game's thread, what a load would build first.</summary>
    internal static VkProgramText Text(byte pass, uint slot, ProgAt at, bool live = false)
        => VkGlsl.ToProgramText(RustHost.ProgSlotText(pass, slot, at.Form(owned: false), null, live, VkGlsl.ScalarBlocks));
}
