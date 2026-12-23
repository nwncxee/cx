using System;
using CX.Framework;
using CX.Graphics;
using CX.Rhi;
using CX.Graphics.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Holds that a dispatch is made for what <paramref name="vk"/> runs, whether its pass takes it or the renderer owns it:
    /// turns red when either way asks for the wave text on a device without wave operations, or for the plain one on a device
    /// with them. No device is one without. Oracle: the shadow record's two texts, compiled apart from the load.</summary>
    internal static void DispatchWaveSelfCheck(VkBackend? vk, Checker check)
    {
        bool wave = vk?.WaveOps ?? false;
        byte[] Module(bool on) => VulkanToolchain.Compile(SlotPrograms.Text(RustHost.PassDeferred, RustHost.DefSlotShadow, new ProgAt(Wave: on)).Cs,
                                                          "wave check", ShaderStage.Compute, out _) ?? [];
        byte[] want = Module(wave), other = Module(!wave), offered = [];
        check.Expect(want.Length > 0 && other.Length > 0 && !want.AsSpan().SequenceEqual(other), "the shadow record has a text with wave operations and one without");
        RustHost.ProgTaker = o => { offered = o.Vs; return 0; };
        try
        {
            VkDefLoaded(vk, RustHost.PassDeferred, RustHost.DefSlotShadow);
            check.Expect(offered.AsSpan().SequenceEqual(want), $"a pass's dispatch is made for a device {(wave ? "with" : "without")} wave operations");
            offered = [];
            VkDefOwned(vk, RustHost.PassDeferred, RustHost.DefSlotShadow);
            check.Expect(offered.AsSpan().SequenceEqual(want), $"a dispatch the renderer owns is made for a device {(wave ? "with" : "without")} wave operations");
        }
        finally { RustHost.ProgTaker = null; }
    }
}
