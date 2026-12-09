// sdk/services/cx_vulkan.h for C# plugins.
using System.Runtime.InteropServices;

namespace CX.PluginSdk;

/// <summary>cx_vulkan.h constants.</summary>
public static class CxVk
{
    public const uint FeatureBufferDeviceAddress = 0x1;
    /// <summary>The host points the service fires, ctx a <see cref="CxVulkanDevice"/>*.</summary>
    public const string Ready = "vulkan.ready", Lost = "vulkan.lost";
}

[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxVulkanDevice
{
    public uint Version, Size;
    public void* Instance, PhysicalDevice, Device, Queue;
    public uint QueueFamily, VendorId, ApiVersion, Features;
    public void* GetInstanceProcAddr, GetDeviceProcAddr;
}

[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxVulkanService
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<int, byte**, int, int> InstanceExtensions;
    public delegate* unmanaged[Cdecl]<int, byte**, int, uint, uint, int> DeviceExtensions;
    public delegate* unmanaged[Cdecl]<int, byte*, int, int> Granted;
    public delegate* unmanaged[Cdecl]<CxVulkanDevice*> Device;
}
