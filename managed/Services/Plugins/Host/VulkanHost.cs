using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Services.Plugins.Host;

/// <summary>sdk/services/cx_vulkan.h <c>CxVulkanDevice</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct CxVulkanDeviceInfo
{
    public uint Version, Size;
    public void* Instance, PhysicalDevice, Device, Queue;
    public uint QueueFamily, VendorId, ApiVersion, Features;
    public void* GetInstanceProcAddr, GetDeviceProcAddr;
}

/// <summary>sdk/services/cx_vulkan.h <c>CxVulkanService</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct CxVulkanTable
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<int, byte**, int, int> InstanceExtensions;
    public delegate* unmanaged[Cdecl]<int, byte**, int, uint, uint, int> DeviceExtensions;
    public delegate* unmanaged[Cdecl]<int, byte*, int, int> Granted;
    public delegate* unmanaged[Cdecl]<CxVulkanDeviceInfo*> Device;
}

/// <summary>The <c>cx.vulkan</c> service: extensions and features plugins ask for on Alloy's instance and device, which
/// VkBackend reads while it creates them and answers through <see cref="Grant"/>, and the live device's handles, handed out
/// between <see cref="Up"/> (point <c>vulkan.ready</c>) and <see cref="Down"/> (point <c>vulkan.lost</c>).</summary>
internal sealed unsafe class VulkanHost : IPluginHostService
{
    public string Name => "cx.vulkan";
    public uint Version => 1;
    /// <summary>cx_vulkan.h <c>CX_VK_FEATURE_BUFFER_DEVICE_ADDRESS</c>.</summary>
    internal const uint FeatureBufferDeviceAddress = 0x1;  // not-an-offset: plugin ABI flag bits
    internal const uint KnownFeatures = FeatureBufferDeviceAddress;
    internal const int MaxRequests = 16, MaxNames = 32;
    internal const string ReadyPoint = "vulkan.ready", LostPoint = "vulkan.lost";

    /// <summary>One request: names for the instance or (on <see cref="Vendor"/>'s GPU, with <see cref="Features"/>) the
    /// device; <see cref="Granted"/> is -1 until VkBackend decides it.</summary>
    internal sealed class Request
    {
        public required string Plugin;
        public required string[] Names;
        public bool Device;
        public uint Vendor, Features;
        public int Granted = -1;
        public string Why = "";
    }

    private sealed class VulkanHostState
    {
        public readonly List<Request> Requests = [];
        public int Ready = -1, Lost = -1;
        public CxVulkanTable* Table;
        public CxVulkanDeviceInfo* Info;
        public bool Live;
        /// <summary>The backend the handles are of, for cx.upscale's retire.</summary>
        public VkBackend? Backend;
    }

    private static readonly VulkanHostState _s = new();

    /// <summary>Every request, in the order plugins made them.</summary>
    internal static IReadOnlyList<Request> Requests => _s.Requests;

    /// <summary>The backend between <see cref="Up"/> and <see cref="Down"/>, else null.</summary>
    internal static VkBackend? Backend => _s.Live ? _s.Backend : null;

    public void Prepare(HookService hooks, ExtenderLog log)
    {
        _s.Ready = HookPoints.DeclareHost(ReadyPoint);
        _s.Lost = HookPoints.DeclareHost(LostPoint);
    }

    public void* Table(string pluginId)
    {
        if (_s.Table != null) return _s.Table;
        var t = (CxVulkanTable*)NativeMemory.AllocZeroed((nuint)sizeof(CxVulkanTable));
        t->Version = Version;
        t->Size = (uint)sizeof(CxVulkanTable);
        t->InstanceExtensions = &HInstance;
        t->DeviceExtensions = &HDevice;
        t->Granted = &HGranted;
        t->Device = &HDeviceInfo;
        _s.Table = t;
        return t;
    }

    /// <summary>VkBackend's answer to request <paramref name="id"/>: names enabled, and why not all (empty when all were).</summary>
    internal static void Grant(int id, int enabled, string why)
    {
        if ((uint)id >= (uint)_s.Requests.Count) return;
        _s.Requests[id].Granted = enabled;
        _s.Requests[id].Why = why;
    }

    /// <summary>The device is up: its handles are handed out and <c>vulkan.ready</c> fires. Cold: once per device.</summary>
    internal static void Up(VkBackend backend, in CxVulkanDeviceInfo info)
    {
        if (_s.Info == null) _s.Info = (CxVulkanDeviceInfo*)NativeMemory.AllocZeroed((nuint)sizeof(CxVulkanDeviceInfo));
        *_s.Info = info;
        _s.Info->Version = 1;
        _s.Info->Size = (uint)sizeof(CxVulkanDeviceInfo);
        _s.Backend = backend;
        _s.Live = true;
        Fire(_s.Ready);
    }

    /// <summary>The device is going, idle and still whole: <c>vulkan.lost</c> fires, then the handles are withdrawn.</summary>
    internal static void Down(VkBackend backend)
    {
        if (!_s.Live || !ReferenceEquals(_s.Backend, backend)) return;
        Fire(_s.Lost);
        _s.Live = false;
        _s.Backend = null;
        *_s.Info = default;
    }

    private static void Fire(int point)
    {
        if (!HookPoints.Hooked(point)) return;
        HookPoints.Before(point, _s.Info);
        HookPoints.After(point, _s.Info);
    }

    private static string[]? Names(byte** names, int count)
    {
        if (names == null || count <= 0 || count > MaxNames) return null;
        var list = new string[count];
        for (int i = 0; i < count; i++)
        {
            string n = names[i] == null ? "" : Marshal.PtrToStringUTF8((IntPtr)names[i]) ?? "";
            if (!ExtensionName(n)) return null;
            list[i] = n;
        }
        return list;
    }

    /// <summary>A Vulkan extension name: <c>VK_</c>, then letters, digits and underscores.</summary>
    internal static bool ExtensionName(string n)
    {
        if (n.Length < 4 || n.Length > 255 || !n.StartsWith("VK_", StringComparison.Ordinal)) return false;
        foreach (char c in n) if (!(char.IsAsciiLetterOrDigit(c) || c == '_')) return false;
        return true;
    }

    private static int Add(int self, byte** names, int count, bool device, uint vendor, uint features)
    {
        string id = NativeHost.InitializingId(self);
        if (id.Length == 0) return -5;
        if ((features & ~KnownFeatures) != 0) return -2;
        if (Names(names, count) is not { } list) return -1;
        if (_s.Requests.Count == MaxRequests) return -3;
        _s.Requests.Add(new Request { Plugin = id, Names = list, Device = device, Vendor = vendor, Features = features });
        return _s.Requests.Count - 1;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HInstance(int self, byte** names, int count) => Add(self, names, count, false, 0, 0);

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HDevice(int self, byte** names, int count, uint vendor, uint features) => Add(self, names, count, true, vendor, features);

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HGranted(int request, byte* why, int cap)
    {
        if ((uint)request >= (uint)_s.Requests.Count) return -1;
        Request r = _s.Requests[request];
        Copy(r.Why, why, cap);
        return r.Granted;
    }

    /// <summary><paramref name="text"/> into a plugin's buffer, NUL-terminated and cut at <paramref name="cap"/> - 1 bytes. Cold.</summary>
    internal static void Copy(string text, byte* to, int cap)
    {
        if (to == null || cap <= 0) return;
        byte[] b = Encoding.UTF8.GetBytes(text);
        int n = Math.Min(b.Length, cap - 1);
        Marshal.Copy(b, 0, (IntPtr)to, n);
        to[n] = 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static CxVulkanDeviceInfo* HDeviceInfo() => _s.Live ? _s.Info : null;

    /// <summary>For the self-check: drops every request and any device.</summary>
    internal static void ForgetSelfCheck()
    {
        _s.Requests.Clear();
        _s.Live = false;
        _s.Backend = null;
    }
}
