namespace CX.Graphics.Rhi;

/// <summary>Driver low-latency frame-pacing extension chosen for a Vulkan device (Rust <c>lat_kind</c>).</summary>
internal enum LowLatencyKind : byte
{
    /// <summary>Neither <c>VK_NV_low_latency2</c> nor <c>VK_AMD_anti_lag</c> is active on this device.</summary>
    None = 0,
    /// <summary><c>VK_NV_low_latency2</c> paired with <c>VK_KHR_present_id</c>.</summary>
    NvLowLatency2 = 1,
    /// <summary><c>VK_AMD_anti_lag</c> with <c>antiLag</c> enabled.</summary>
    AmdAntiLag = 2,
}
