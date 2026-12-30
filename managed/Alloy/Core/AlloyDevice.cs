using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The render seam's device: the Vulkan backend that renders the frame into the screen. Made on
/// first use inside the frame's draw, dropped whole with the device.</summary>
internal static class AlloyDevice
{
    private sealed class DeviceState
    {
        public VkBackend? Vk;
        /// <summary>The driver refused the device (logged); its user stands down without asking again.</summary>
        public bool VkRefused;
    }

    private static DeviceState _s = new();

    /// <summary>The Vulkan backend if a frame has made it already; never makes one.</summary>
    internal static VkBackend? VulkanMade => _s.Vk;

    /// <summary>The Vulkan backend on Vulkan, null otherwise or when it refused (logged).</summary>
    internal static VkBackend? Vulkan(ExtenderLog log)
    {
        var s = _s;
        if (Renderer.OnVulkan && s.Vk == null && !s.VkRefused)
        {
            UserFolders.Settle(log);   // before the pipeline cache opens: it lives in the game's CACHE folder
            s.VkRefused = (s.Vk = VkBackend.TryCreate(log,
                oneQueue: Renderer.OneQueue.Boot,
                capMib: Renderer.VramCap.Boot,
                lowLatency: Renderer.LowLatency.V,
                dynBlend: Renderer.DynBlend.Boot,
                gpl: Renderer.Gpl.Boot,
                gpuDebug: Renderer.GpuDebug.Boot,
                shareScreen: Renderer.ShareScreen.Boot)) == null;
            // the seam's image copies and the translation counters against fixtures, when self-checks or GPU debug are on
            if (SelfCheckGuard.Enabled || Renderer.GpuDebug.Boot)
            {
                s.Vk?.CopyDeviceCheck(log);
                s.Vk?.TallyDeviceCheck(log);
            }
            if (s.Vk != null) VramLadder.Reset(log, Shadows.CubeSize.Boot, Shadows.DynSize.Boot);
        }
        return s.Vk;
    }

    /// <summary>The frame's backend is <paramref name="vk"/> from here on; null when none was made.</summary>
    internal static void SeatForCheck(VkBackend? vk) => _s = new DeviceState { Vk = vk };

    /// <summary>Device loss: the backend and the screen's images go with it.</summary>
    internal static void Forget()
    {
        _s.Vk?.Dispose();
        _s = new();
    }
}
