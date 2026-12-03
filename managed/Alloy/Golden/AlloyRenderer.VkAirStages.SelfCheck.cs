using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Every air stage the frame builds compiles on this device — dust compute, upsample, air particles, and
    /// hero wind ribbons — as each is built the first frame its layer shows. Oracle: the device's own compiler.</summary>
    internal static void VkAirStagesSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        (string Resref, string? Define, string Label)[] stages =
        [
            (AirScene.ShdCs, VkAirDiv, "golden air dust"),
        ];
        foreach ((string resref, string? define, string label) in stages)
        {
            VkDefStage? st = VkDefBuild(vk, resref, define, label, log, null, out _);
            check.Expect(st != null, $"the {label} stage did not build (logged above)");
            if (st != null) vk.Destroy(st.Pipe);
        }
        foreach ((string vs, string fs, string? define, string label) in (ReadOnlySpan<(string, string, string?, string)>)
                 [(AirScene.PartVs, AirScene.PartFs, null, "golden air particles"),
                  (AirScene.RibbonVs, AirScene.RibbonFs, null, "golden air ribbons"),
                  ("cx_fullscreen_v", AirScene.DustUpFs, VkAirDiv, "golden air dust up")])
        {
            check.Expect(VkAirGfxBuildCheck(vk, vs, fs, label, log, define), $"the {label} program did not build (logged above)");
        }
    }
}
