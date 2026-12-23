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

    /// <summary>Every program compiled before the frame that draws it (<see cref="RustHost.ProgWarm"/>): <paramref name="early"/>,
    /// as the window opens, the shipped texts on a thread of Rust's; else all of them as content has them, waited for.</summary>
    internal static void Warm(VkBackend vk, bool early)
    {
        VulkanToolchain.Prepare();
        RustHost.ProgWarm(vk.Handle, early, PostChainVk.BloomPacks(vk), VkGlsl.ScalarBlocks);
        VulkanToolchain.DrainCacheDamage();
    }

    /// <summary>Program <paramref name="id"/> of the table on <paramref name="vk"/> (<see cref="RustHost.ProgGet"/>).</summary>
    internal static ProgGot Get(VkBackend? vk, uint id, uint flags = 0, ulong held = 0)
    {
        VulkanToolchain.Prepare();
        return Settled(RustHost.ProgGet(vk?.Handle ?? 0, id, flags, held, VkGlsl.ScalarBlocks));
    }

    /// <summary>The program after one whose pipeline was refused (<see cref="RustHost.ProgNext"/>).</summary>
    internal static ProgGot Next(VkBackend vk, ulong handle)
    {
        VulkanToolchain.Prepare();
        return Settled(RustHost.ProgNext(vk.Handle, handle, VkGlsl.ScalarBlocks));
    }

    /// <summary>A pair whose text the caller has (<see cref="RustHost.ProgBuild"/>).</summary>
    internal static ProgGot Pair(VkBackend vk, string label, string vs, string fs, IReadOnlyDictionary<string, uint> units, uint flags = 0)
    {
        VulkanToolchain.Prepare();
        return Settled(RustHost.ProgBuild(vk.Handle, label, vs, fs, units, flags, VkGlsl.ScalarBlocks));
    }

    /// <summary>How far a content pair's program is (<see cref="RustHost.ContentAsk"/>).</summary>
    internal static ContentPoll Content(VkBackend? vk, ulong pair, ContentVariant v, string images, bool peek, out ulong handle, out string why)
    {
        VulkanToolchain.Prepare();
        ContentPoll at = RustHost.ContentAsk(vk?.Handle ?? 0, pair, v, images, VkGlsl.ScalarBlocks, peek, out handle, out why);
        VulkanToolchain.DrainCacheDamage();
        return at;
    }

    /// <summary>A server's sky (<see cref="RustHost.SkyBuild"/>).</summary>
    internal static (ProgGot Got, ContentStage.Param[] Params)? Sky(VkBackend vk, in PairNames names, string images)
    {
        VulkanToolchain.Prepare();
        if (RustHost.SkyBuild(vk.Handle, in names, images, VkGlsl.ScalarBlocks) is not { } sky) return null;
        return (Settled(sky.Got), sky.Params);
    }

    private static ProgGot Settled(ProgGot got)
    {
        VulkanToolchain.DrainCacheDamage();
        foreach (string name in got.Lost) AlloyRenderer.NotePassShaderFallback(name);
        return got;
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

    /// <summary>Pass <paramref name="resref"/> of a native stage as a pipeline the caller owns
    /// (<see cref="RustHost.ProgLoadStagePass"/>). Null, logged, when refused.</summary>
    internal static ProgLoaded? StagePass(VkBackend? vk, string resref, string what, string images, out (int X, int Y, int Z) group)
    {
        VulkanToolchain.Prepare();
        ProgLoaded? p = RustHost.ProgLoadStagePass(vk?.Handle ?? 0, resref, what, images, VkGlsl.ScalarBlocks, out group);
        VulkanToolchain.DrainCacheDamage();
        return p;
    }

    /// <summary>The loose block <paramref name="p"/>'s dispatch lays out for <paramref name="t"/>, what it declares; empty for
    /// none.</summary>
    internal static (LooseBlock.Member[] Members, byte[] Block) Loose(this ProgLoaded p, VkProgramText t) => Loose(p.BlockBytes, p.Fields, t);

    /// <summary>The same of a block of <paramref name="bytes"/> whose loose uniforms sit at <paramref name="fields"/>.</summary>
    internal static (LooseBlock.Member[] Members, byte[] Block) Loose(int bytes, ProgField[] fields, VkProgramText t)
    {
        if (bytes == 0) return ([], []);
        var at = new Dictionary<string, (int Offset, int Size)>(t.Loose.Count, StringComparer.Ordinal);
        for (int i = 0; i < t.Loose.Count; i++) at[VkGlsl.Spelling(t.Loose[i].Name)] = (fields[i].Offset, fields[i].Size);
        return (LooseBlock.Members(t.Loose, at), new byte[bytes]);
    }
}
