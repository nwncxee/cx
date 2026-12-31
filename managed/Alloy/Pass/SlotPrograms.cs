using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The programs Rust makes, asked for by the slot a pass holds one in or by its number in the table:
/// Rust reads the text, builds it and offers it to the slot (<see cref="RustHost.ProgLoad"/>). Here is what a load needs of
/// the shim around it: the toolchain's folders ahead of a compile, and the fallback count after an override is lost. Cold;
/// the game's thread.</summary>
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
        declared = p.Declares.Opaques;
        return p.Code;
    }

    private static ProgLoaded Run(VkBackend? vk, byte pass, uint slot, uint form, ProgHosted? hosted)
    {
        VulkanToolchain.Prepare();
        ProgLoaded p = RustHost.ProgLoad(vk?.Handle ?? 0, pass, slot, form, hosted, VulkanToolchain.ScalarBlocks);
        VulkanToolchain.DrainCacheDamage();
        foreach (string name in p.Lost) AlloyRenderer.NotePassShaderFallback(name);
        return p;
    }

    /// <summary>Every program compiled before the frame that draws it (<see cref="RustHost.ProgWarm"/>): <paramref name="early"/>,
    /// as the window opens, the shipped texts on a thread of Rust's; else all of them as content has them, waited for.</summary>
    internal static void Warm(VkBackend vk, bool early)
    {
        VulkanToolchain.Prepare();
        RustHost.ProgWarm(vk.Handle, early, PostChainVk.BloomPacks(vk), VulkanToolchain.ScalarBlocks);
        VulkanToolchain.DrainCacheDamage();
    }

    /// <summary>The world's programs compiled on a thread as the resource chain now has them
    /// (<see cref="RustHost.ProgWarmWorld"/>).</summary>
    internal static void WarmWorld(VkBackend vk)
    {
        VulkanToolchain.Prepare();
        RustHost.ProgWarmWorld(vk.Handle, VulkanToolchain.ScalarBlocks);
        VulkanToolchain.DrainCacheDamage();
    }

    /// <summary>Program <paramref name="id"/> of the table on <paramref name="vk"/> (<see cref="RustHost.ProgGet"/>).</summary>
    internal static ProgGot Get(VkBackend? vk, uint id, uint flags = 0, ulong held = 0)
    {
        VulkanToolchain.Prepare();
        return Settled(RustHost.ProgGet(vk?.Handle ?? 0, id, flags, held, VulkanToolchain.ScalarBlocks));
    }

    /// <summary>The program after one whose pipeline was refused (<see cref="RustHost.ProgNext"/>).</summary>
    internal static ProgGot Next(VkBackend vk, ulong handle)
    {
        VulkanToolchain.Prepare();
        return Settled(RustHost.ProgNext(vk.Handle, handle, VulkanToolchain.ScalarBlocks));
    }

    /// <summary>A pair whose text the caller has (<see cref="RustHost.ProgBuild"/>).</summary>
    internal static ProgGot Pair(VkBackend vk, string label, string vs, string fs, IReadOnlyDictionary<string, uint> units, uint flags = 0)
    {
        VulkanToolchain.Prepare();
        return Settled(RustHost.ProgBuild(vk.Handle, label, vs, fs, units, flags, VulkanToolchain.ScalarBlocks));
    }

    /// <summary>How far a content pair's program is (<see cref="RustHost.ContentAsk"/>).</summary>
    internal static ContentPoll Content(VkBackend? vk, ulong pair, ContentVariant v, string images, bool peek, out ulong handle, out string why)
    {
        // a peek compiles nothing, and is asked every frame
        if (!peek) VulkanToolchain.Prepare();
        ContentPoll at = RustHost.ContentAsk(vk?.Handle ?? 0, pair, v, images, VulkanToolchain.ScalarBlocks, peek, out handle, out why);
        VulkanToolchain.DrainCacheDamage();
        return at;
    }

    /// <summary>How far program <paramref name="whole"/> cut for surfaces <paramref name="on"/> is (<see cref="RustHost.ProgCut"/>).</summary>
    internal static ContentPoll Cut(VkBackend vk, ulong whole, Surfaces on, out ulong handle, out string why)
    {
        VulkanToolchain.Prepare();
        ContentPoll at = RustHost.ProgCut(vk.Handle, whole, on, VulkanToolchain.ScalarBlocks, out handle, out why);
        VulkanToolchain.DrainCacheDamage();
        return at;
    }

    /// <summary>A server's sky (<see cref="RustHost.SkyBuild"/>).</summary>
    internal static (ProgGot Got, ContentStage.Param[] Params)? Sky(VkBackend vk, in PairNames names, string images)
    {
        VulkanToolchain.Prepare();
        if (RustHost.SkyBuild(vk.Handle, in names, images, VulkanToolchain.ScalarBlocks) is not { } sky) return null;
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
        uint code = RustHost.ProgLoadInterface(vk?.Handle ?? 0, id, label, vs, fs, units, VulkanToolchain.ScalarBlocks);
        VulkanToolchain.DrainCacheDamage();
        return code == 0;
    }

    /// <summary>The shipped program of a slot as Vulkan GLSL, over <paramref name="hosted"/>'s text when given. Any thread.</summary>
    internal static VkProgramText Text(byte pass, uint slot, ProgHosted? hosted = null)
        => RustHost.ProgSlotText(pass, slot, RustHost.ProgPlain, hosted, live: false, VulkanToolchain.ScalarBlocks);

    /// <summary>The text of a dispatch slot made at <paramref name="at"/>: the shipped one, or, <paramref name="live"/> and on the
    /// game's thread, what a load would build first.</summary>
    internal static VkProgramText Text(byte pass, uint slot, ProgAt at, bool live = false)
        => RustHost.ProgSlotText(pass, slot, at.Form(owned: false), null, live, VulkanToolchain.ScalarBlocks);

    /// <summary>Pass <paramref name="resref"/> of a native stage as a pipeline the caller owns
    /// (<see cref="RustHost.ProgLoadStagePass"/>). Null, logged, when refused.</summary>
    internal static ProgLoaded? StagePass(VkBackend? vk, string resref, string what, string images, out (int X, int Y, int Z) group)
    {
        VulkanToolchain.Prepare();
        ProgLoaded? p = RustHost.ProgLoadStagePass(vk?.Handle ?? 0, resref, what, images, VulkanToolchain.ScalarBlocks, out group);
        VulkanToolchain.DrainCacheDamage();
        return p;
    }

    /// <summary>A native stage's passes asked for as one set, which the workers make (<see cref="RustHost.ProgSetPasses"/>).</summary>
    internal static ulong AskPasses(string passes, string images) => RustHost.ProgSetPasses(passes, images, VulkanToolchain.ScalarBlocks);

    /// <summary>The program of a sky asked for the same way (<see cref="RustHost.ProgSetSky"/>).</summary>
    internal static ulong AskSky(in PairNames names, string images) => RustHost.ProgSetSky(in names, images, VulkanToolchain.ScalarBlocks);

    /// <summary>How far such a set is (<see cref="RustHost.ProgSetPoll"/>), the pipeline workers woken for what it asked for.</summary>
    internal static ContentPoll Poll(VkBackend vk, ulong set, bool all)
    {
        VulkanToolchain.Prepare();
        ContentPoll at = RustHost.ProgSetPoll(vk.Handle, set, all);
        VulkanToolchain.DrainCacheDamage();
        vk.WakeLinkerIfQueued();
        return at;
    }

    /// <summary>Program <paramref name="id"/>'s stages as GL would compile them: the overrides, the program's own edits, the
    /// splice and the sizes. <see cref="VkProgramText.Error"/> says why it has none.</summary>
    internal static VkProgramText Gl(ProgId id, ExtenderLog? log, bool embeddedOnly = false) => Gl((uint)id, log, embeddedOnly);

    /// <summary><see cref="Gl(ProgId, ExtenderLog?, bool)"/> for an effect's program.</summary>
    internal static VkProgramText Gl(ProgEffect id, ExtenderLog? log, bool embeddedOnly = false) => Gl((uint)id, log, embeddedOnly);

    private static VkProgramText Gl(uint id, ExtenderLog? log, bool embeddedOnly)
    {
        VkProgramText gl = RustHost.ProgText(id, embeddedOnly, quiet: log == null, out bool fellBack);
        if (fellBack)
            AlloyRenderer.NotePassShaderFallback(id == (uint)ProgEffect.Halos ? "halos"
                : (ProgId)id is ProgId.GrassBlade or ProgId.GrassBladeFar or ProgId.GrassBladeDepth or ProgId.GrassBladeMotion ? "GrassField Vulkan Blades" : "GrassField Vulkan Cards");
        return gl;
    }

    /// <summary>The text <see cref="Gl(ProgEffect, ExtenderLog?, bool)"/> gave for <paramref name="id"/>, translated for
    /// Vulkan; one with an error stands as it is.</summary>
    internal static VkProgramText Vulkan(ProgEffect id, VkProgramText gl) => Vulkan((uint)id, gl);

    private static VkProgramText Vulkan(uint id, VkProgramText gl)
        => gl.Error != null ? gl : RustHost.ProgTranslate(id, gl.Ts, gl.Ts.Length > 0 ? gl.Ms : gl.Vs, gl.Fs, VulkanToolchain.ScalarBlocks);

    /// <summary>The program translated for Vulkan; <see cref="VkProgramText.Error"/> says why not.</summary>
    internal static VkProgramText Text(ProgId id, ExtenderLog? log, bool embeddedOnly = false) => Vulkan((uint)id, Gl(id, log, embeddedOnly));

    /// <summary>An effect's program translated for Vulkan.</summary>
    internal static VkProgramText Text(ProgEffect id, ExtenderLog? log, bool embeddedOnly = false) => Vulkan(id, Gl(id, log, embeddedOnly));

    /// <summary>The loose block <paramref name="p"/>'s dispatch lays out for <paramref name="t"/>, what it declares; empty for
    /// none.</summary>
    internal static LooseMember[] Loose(this ProgLoaded p, VkProgramText t)
    {
        if (p.BlockBytes == 0) return [];
        var at = new Dictionary<string, (int Offset, int Size)>(t.Loose.Count, StringComparer.Ordinal);
        for (int i = 0; i < t.Loose.Count; i++) at[t.Loose[i].Name] = (p.Fields[i].Offset, p.Fields[i].Size);
        return LooseMember.Of(t.Loose, at);
    }
}
