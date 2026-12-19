using System;
using System.Runtime.CompilerServices;
using CX.Framework;
using CX.Rhi;

namespace CX.Alloy;

public sealed partial class AlloyRenderer
{
    /// <summary>Oracles: hand-written counts of the passes driven through <see cref="VkFlushPass"/> after the dust was
    /// marked laid, which is what <see cref="VkAirOrderLine"/> reports; it is never logged, so a live grader reads only the
    /// game's frames. The lists only record; no device sees them.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void AirOrderSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AlloyRenderer.AirOrderSelfCheck");
        VkColourState keep = _vkc;
        VkAirState keepAir = _vkAir;
        try
        {
            var scene = new ImageId(21);
            _vkc = new VkColourState { Depth = scene, DepthRead = new ImageId(22), W = 8, H = 8 };
            _vkAir = new VkAirState();
            var cl = new CommandList("vk air order self-check", 4096);
            var side = new CommandList("vk air order self-check draws", 1024);
            ReadOnlySpan<ColorAttachment> colors = [new(new ImageId(23), 0, 0, LoadOp.Load, StoreOp.Store, default)];
            var over = new DepthAttachment(scene, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear);
            var own = new DepthAttachment(new ImageId(24), 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear);

            VkFlushPass(cl, side, _vkc.ArenaUsed, new RenderPassDesc(colors, over));
            check.Expect(VkAirUnder() == 0, $"a pass with no dust laid counted {VkAirUnder()} over the dust (want 0)");
            VkAirMark();
            check.Expect(VkAirUnder() == 0, $"the dust laid after the passes counted {VkAirUnder()} over it (want 0)");
            VkFlushPass(cl, side, _vkc.ArenaUsed, new RenderPassDesc(colors, own));
            VkFlushPass(cl, side, _vkc.ArenaUsed, new RenderPassDesc(colors));
            check.Expect(VkAirUnder() == 0, $"passes over a depth of their own or none counted {VkAirUnder()} over the dust (want 0)");
            VkFlushPass(cl, side, _vkc.ArenaUsed, new RenderPassDesc(colors, over), false);
            VkFlushPass(cl, side, _vkc.ArenaUsed, new RenderPassDesc(colors, over));
            check.Expect(VkAirUnder() == 2, $"two passes over the scene depth after the dust counted {VkAirUnder()} (want 2)");
            string? said = VkAirOrderLine();
            check.Expect(said is not null && said.StartsWith("AlloyRenderer: 2 world pass(es)", StringComparison.Ordinal),
                $"the frame's report said '{said}' (want the 2 passes over the dust)");
            check.Expect(VkAirUnder() == 0 && _vkAir.AirToldUnder, "the frame's report did not close the count and note a pass over the dust");
            check.Expect(VkAirOrderLine() is null, "a frame with no dust laid spoke again");
            check.Expect(RustHost.cxrs_alloy_air_abi_size(0) == (nuint)Unsafe.SizeOf<RustAlloyAirFrame>()
                         && RustHost.cxrs_alloy_air_abi_size(1) == (nuint)Unsafe.SizeOf<RustAlloyAirDraw>()
                         && RustHost.cxrs_alloy_air_abi_size(2) == (nuint)Unsafe.SizeOf<RustAlloyAirOut>(),
                         "the air pass's mirrors do not match cx_alloy::air's sizes");
        }
        finally { _vkc = keep; _vkAir = keepAir; }
        log.Info(check.Ok ? "AlloyRenderer.AirOrderSelfCheck: passed" : "AlloyRenderer.AirOrderSelfCheck: FAILED");
    }
}
