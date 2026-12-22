using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Every air stage the frame builds compiles on this device — dust compute, upsample, air particles, and
    /// hero wind ribbons — as each is built the first frame its layer shows. Oracle: the device's own compiler.</summary>
    internal static void VkAirStagesSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        VkDefStage? dust = VkDefOwned(vk, RustHost.PassAir, RustHost.AirSlotDust);
        check.Expect(dust != null, "the golden air dust stage did not build (logged above)");
        if (dust != null) vk.Destroy(dust.Pipe);
        foreach ((VkPrograms.Effect id, string label) in (ReadOnlySpan<(VkPrograms.Effect, string)>)
                 [(VkPrograms.Effect.AirParticles, "golden air particles"),
                  (VkPrograms.Effect.AirRibbons, "golden air ribbons"),
                  (VkPrograms.Effect.AirDustUp, "golden air dust up")])
        {
            check.Expect(VkAirGfxBuildCheck(vk, id, label, log), $"the {label} program did not build (logged above)");
        }
    }
}
