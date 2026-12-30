using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>What the device offers: the device-local heaps' budget, reported by the driver where it takes
/// VK_EXT_memory_budget and estimated by the allocator where it does not.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Probe once, then keep the free-VRAM figure fresh: the device-local heaps' budget, the driver's
    /// own figure where the device takes VK_EXT_memory_budget. Called from the frame, so <c>/knobs</c> can read a
    /// number rather than query from the chat thread.</summary>
    internal static void SampleVram()
    {
        if (_log == null || AlloyDevice.VulkanMade is not VkBackend vk) return;
        SampleVram(vk, _log);
    }

    /// <summary>Runs <paramref name="read"/> with the probe and the texture budget settled from <paramref name="vk"/> as
    /// a first frame on it settles them, then puts the session's back: a check reads the live figures of a device of its own.</summary>
    internal static T WithVramOf<T>(VkBackend vk, Func<T> read)
    {
        VramState was = _vram;
        RustRendererVramSnapshotPod rustWas = RustHost.P19RendererVramSnapshot();
        TexBudgetInputs period = TexBudget.Inputs;
        _vram = new VramState();
        RustHost.P19RendererVramRestore(default);
        try
        {
            SampleVram(vk, null);
            return read();
        }
        finally
        {
            _vram = was;
            RustHost.P19RendererVramRestore(in rustWas);
            TexBudget.BeginPeriod(period);
        }
    }

    /// <summary>Runs <paramref name="read"/> as on a card of <paramref name="totalMib"/> that had <paramref name="freeMib"/> free when
    /// the lightmap bake held <paramref name="bakeMib"/>, then puts the probe's own figures back.</summary>
    internal static T WithVram<T>(long totalMib, long freeMib, long bakeMib, Func<T> read)
    {
        VramState was = _vram;
        _vram = new VramState { Probed = true, TotalKib = (int)(totalMib * 1024), FreeKib = (int)(freeMib * 1024), BakeMib = bakeMib };
        try { return read(); }
        finally { _vram = was; }
    }

    /// <summary>A player for a check off the game, whose block of runtime data holds nothing but where they stand.</summary>
    internal sealed class PlayerForCheck : IDisposable
    {
        private readonly byte* _was = _runtime;
        private readonly byte[] _block = GC.AllocateArray<byte>(1024, pinned: true);

        internal PlayerForCheck() => _runtime = (byte*)Marshal.UnsafeAddrOfPinnedArrayElement(_block, 0);

        internal Vector3 At { get => Rt.PlayerPos; set => Rt.PlayerPos = value; }

        public void Dispose()
        {
            _runtime = _was;
            GC.KeepAlive(_block);
        }
    }

    /// <summary>Start a texture budget period from <paramref name="vk"/>'s figures now: its heaps' budget, and what
    /// Alloy holds there beyond the two texture caches.</summary>
    private static void BeginTexPeriod(VkBackend vk)
    {
        vk.DeviceLocalBytes(out _, out long budget, out long size, out long held);
        long other = Math.Max(0, held - TexRegistry.HeldBytes - OwnedTextures.CacheBytes);
        TexBudget.BeginPeriod(TexBudget.InputsFrom(Renderer.TexCache.Boot, budget, size, other));
    }

    private static void SampleVram(VkBackend vk, ExtenderLog? log)
    {
        // the free figure and the bake's own share of it belong to one moment
        if (LightmapBake.LettingGo(vk) || !RustHost.P19RendererVramBeginSample()) return;
        vk.DeviceLocalBudget(out long usage, out long budget, out long size);
        RustRendererVramSampleOut res = RustHost.P19RendererVramCommitSample(usage, budget, size);
        _vram.FreeKib = res.FreeKib;
        _vram.BakeMib = LightmapBake.HeldMib;
        if (res.FirstProbe == 0) return;
        _vram.Probed = true;
        _vram.Ext = vk.MemoryBudget ? "VK_EXT_memory_budget" : "the Vulkan allocator's estimate (no VK_EXT_memory_budget)";
        _vram.TotalKib = res.TotalKib;
        BeginTexPeriod(vk);
        log?.Info($"AlloyRenderer: [vram] {_vram.Ext}, {_vram.TotalKib / 1024}MiB device-local, {_vram.FreeKib / 1024}MiB free");
    }

    /// <summary>The frame line's memory part: what Alloy's allocations hold, the device's use against its budget, what
    /// sits in system RAM and what idle models hold, and the largest allocations by name. Empty with no budget -- before a frame has read the
    /// device, and on a device that answers no memory query -- because a row of zeros reads as a card holding none.</summary>
    internal static string VramLine(long heldBytes, long usageBytes, long budgetBytes, ReadOnlySpan<(string Name, long Bytes)> top,
                                    long systemRamBytes = 0, long idleModelBytes = 0)
    {
        const int Shift = 20;
        if (budgetBytes <= 0) return "";
        long held = Math.Max(heldBytes, 0), usage = Math.Max(usageBytes, 0);
        long sys = Math.Max(systemRamBytes, 0), idle = Math.Max(idleModelBytes, 0);
        var line = new System.Text.StringBuilder($", vram {held >> Shift}MiB held, {usage >> Shift}/{budgetBytes >> Shift}MiB of the budget used");
        if (usage > budgetBytes) line.Append($", OVER BUDGET by {(usage - budgetBytes) >> Shift}MiB");
        line.Append($", in system RAM {sys >> Shift}MiB, held by idle models {idle >> Shift}MiB");
        for (int i = 0; i < top.Length; i++) line.Append(i == 0 ? "; largest " : ", ").Append($"{top[i].Name} {Math.Max(top[i].Bytes, 0) >> Shift}MiB");
        return line.ToString();
    }

    /// <summary>What a load kept for itself and no longer needs, let go before the heap compacts.</summary>
    internal static void DropLoadCaches()
    {
        TexScan.DropPixelPool();
        LightmapBake.ReleaseIdleReads();
    }

    /// <summary>Rows of the frame line's by-owner VRAM list.</summary>
    private const int VramOwnerRows = 14;

    /// <summary>The frame line's memory part as the device reads now, closed by the texture budget period it ends;
    /// empty before the first frame, which makes the device. The ladder takes the period's use, then the next period
    /// begins from the device's figures after whatever it gave.</summary>
    internal static string FrameVram()
    {
        if (_log == null || !_vram.Probed || AlloyDevice.VulkanMade is not VkBackend vk) return "";
        string line = FrameVram(vk) + "; " + TexRegistry.BudgetLine();
        vk.DeviceLocalBytes(out long usage, out long budget, out _, out _);
        VramLadder.Period(usage >> 20, budget >> 20);
        BeginTexPeriod(vk);
        return line;
    }

    /// <summary>The frame line's memory part as <paramref name="vk"/> reads now; an allocation first seen in system
    /// RAM is warned about by Rust, on the process log.</summary>
    internal static string FrameVram(VkBackend vk)
    {
        vk.DeviceLocalBytes(out long usage, out long budget, out _, out long held);
        return FrameVram(held, usage, budget, vk.SystemRamBytes(), vk.Largest(3)) + $"; host-visible {vk.HostHeldBytes() >> 20}MiB; device blocks {vk.DeviceBlockBytes() >> 20}MiB; owners {vk.Owners(VramOwnerRows)}";
    }

    /// <summary>The frame line's memory part from the device's figures, bytes, and <paramref name="systemRamBytes"/> of
    /// Alloy's allocations in system RAM; what idle models hold it reads itself.</summary>
    internal static string FrameVram(long heldBytes, long usageBytes, long budgetBytes, long systemRamBytes,
                                     ReadOnlySpan<(string Name, long Bytes)> top)
        => VramLine(heldBytes, usageBytes, budgetBytes, top, systemRamBytes, DrawRecipe.IdleModelTextureBytes());

    /// <summary>The device's memory figures as last sampled, KiB, and which query answered: what the probe
    /// settled for the session, beside the free figure every bracket resamples.</summary>
    private sealed class VramState
    {
        public int FreeKib;
        /// <summary>What the lightmap bake itself held at that moment, MiB.</summary>
        public long BakeMib;
        public bool Probed;
        public string? Ext;
        public int TotalKib;
    }

    private static VramState _vram = new();

    /// <summary>The probe's total, MiB; 0 before the probe or when the device answers nothing.</summary>
    internal static long VramTotalMib => _vram.TotalKib / 1024;
    /// <summary>Free of that, MiB: 0 for a card used up to its budget or past it, -1 before the probe or when the device
    /// answers nothing.</summary>
    internal static long VramFreeMib => _vram.TotalKib > 0 ? _vram.FreeKib / 1024 : -1;
    /// <summary>MiB the lightmap bake held when <see cref="VramFreeMib"/> was read, which is not free but is the bake's to use.</summary>
    internal static long VramBakeMib => _vram.BakeMib;

    /// <summary>The <c>/knobs</c> residency line: what Alloy is holding, and what the device will say about
    /// the pool it is holding it in. Null until the bracket has probed, which is the honest answer before a
    /// frame has run.</summary>
    internal static string? VramNote()
    {
        if (!_vram.Probed) return null;
        string device = _vram.Ext == null
            ? "the device answers no memory query"
            : $"{_vram.Ext}: " + (_vram.TotalKib > 0 ? $"{_vram.TotalKib / 1024}MiB total, " : "")
              + $"{_vram.FreeKib / 1024}MiB free";
        return $"[vram] Alloy holds {OwnedTextures.PeakMib}MiB of textures at high water; {device}";
    }
}
