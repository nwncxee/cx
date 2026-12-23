using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Holds that the engine block's layout is the opened device's: turns red when nobody takes
    /// <c>scalarBlockLayout</c> over from it, which no picture shows, for std140 reads right too, or when a device without it
    /// is handed scalar blocks.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void EngineLayoutSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AlloyRenderer.EngineLayoutSelfCheck");
        bool was = VulkanToolchain.ScalarBlocks;
        try
        {
            foreach (byte has in (byte[])[1, 0, 1])
            {
                VkBackend.Adopt(new VkNative.DeviceFeaturesFfi { ScalarBlocks = has });
                check.Expect(VulkanToolchain.ScalarBlocks == (has != 0), $"a device {(has != 0 ? "with" : "without")} scalarBlockLayout has its blocks laid out so");
                int bytes = EngineBytes, staged = RustHost.EngineBlockBytes(default, VulkanToolchain.ScalarBlocks).Length;
                check.Expect(bytes == staged && (has != 0 ? bytes < 4096 : bytes > 10240), $"...and {bytes} B of engine block, {staged} B of it staged");
            }
        }
        finally { VulkanToolchain.ScalarBlocks = was; }
        log.Info(check.Ok ? "AlloyRenderer.EngineLayoutSelfCheck: passed" : "AlloyRenderer.EngineLayoutSelfCheck: FAILED");
    }
}
