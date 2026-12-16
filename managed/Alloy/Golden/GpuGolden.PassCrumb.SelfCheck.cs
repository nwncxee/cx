using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// A device-loss report names the last command list the GPU began, read from a breadcrumb each list's head fills.
/// Oracle: the names of the two lists submitted here, written by hand.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>Holds that each submitted graphics list leaves its own name in the breadcrumb once the GPU has run
    /// it; turns red when the executor stops recording it, which leaves every report saying "(none)".</summary>
    private static void PassCrumbSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        BufferId b = vk.CreateBuffer(new BufferDesc(64, BufferUse.Storage, MemoryKind.Upload, "golden crumb buffer"));
        check.Expect(!b.IsNull, "the buffer was refused (logged above)");
        if (b.IsNull) return;
        foreach (string name in (string[])["golden pass crumb one", "golden pass crumb two"])
        {
            var cl = new CommandList(name, 1 << 10, log);
            cl.UpdateBuffer(b, 0, new byte[16]);
            bool ran = vk.Submit(cl) && vk.WaitSubmitted();
            check.Expect(ran, $"the list \"{name}\" did not run: \"{vk.LastFault}\"");
            check.Expect(!ran || vk.LastGpuCrumb == name, $"after \"{name}\" ran the breadcrumb names \"{vk.LastGpuCrumb}\"");
        }
        vk.Destroy(b);
    }
}
