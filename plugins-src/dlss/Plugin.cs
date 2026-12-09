// NVIDIA DLSS Super Resolution as a CX upscaler (Windows only): NGX's extensions asked for through cx.vulkan, the
// upscale recorded through cx.upscale, NGX itself in cxdlss.dll beside this library.
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.PluginSdk;

namespace CX.Plugins.Dlss;

internal static unsafe class Plugin
{
    /// <summary>NVIDIA's PCI vendor id: NGX's device extensions are asked for only on its GPUs.</summary>
    internal const uint NvidiaVendor = 0x10DE;
    private const int WhyBytes = 256;

    /// <summary>What the plugin holds: the services, its rows, why DLSS cannot run (null when it may), and on the live
    /// device NGX's state and the one context with the sizes it is for.</summary>
    private sealed class DlssState
    {
        public CxVulkanService* Vk;
        public CxUpscaleService* Up;
        public int FlipX = -1, FlipY = -1;
        public int DeviceRequest = -1;
        public string? Why;
        public CxVulkanDevice* Device;
        public bool NgxUp;
        public nint Ctx;
        public uint MaxW, MaxH, DisplayW, DisplayH;
    }

    private static readonly DlssState _s = new();

    [UnmanagedCallersOnly(EntryPoint = "cx_plugin_init", CallConvs = [typeof(CallConvCdecl)])]
    private static int Init(CxHostTable* host, int self)
    {
        if (!Cx.Attach(host, self)) return 1;
        if (!OperatingSystem.IsWindows()) { Cx.Log("DLSS is Windows-only in this plugin: nothing to do on this system"); return 1; }
        _s.Vk = Cx.Service<CxVulkanService>("cx.vulkan", 1);
        _s.Up = Cx.Service<CxUpscaleService>("cx.upscale", 1);
        if (_s.Vk == null || _s.Up == null) { Cx.Log("this CX offers no cx.vulkan or cx.upscale: update CX"); return 1; }
        // DLSS's jitter sign is its own convention; these turn it if a test shows the picture swimming
        _s.FlipX = Cx.Toggle("flipx", "Flip jitter X", false, "Turns the jitter's X sign handed to DLSS.", CxAbi.TierChatOnly);
        _s.FlipY = Cx.Toggle("flipy", "Flip jitter Y", false, "Turns the jitter's Y sign handed to DLSS.", CxAbi.TierChatOnly);
        string dir = Helper.OwnFolder((void*)(delegate* unmanaged[Cdecl]<CxHostTable*, int, int>)&Init);
        _s.Why = dir.Length == 0 ? "Windows would not say where this plugin's library is" : Helper.Load(dir);
        if (_s.Why == null) Request();
        if (_s.Why != null) Cx.Log("DLSS unavailable: " + _s.Why);
        Cx.On(CxVk.Ready, CxAbi.After, &OnReady);
        Cx.On(CxVk.Lost, CxAbi.After, &OnLost);
        byte* id = stackalloc byte[] { (byte)'d', (byte)'l', (byte)'s', (byte)'s', 0 };
        byte* label = stackalloc byte[] { (byte)'D', (byte)'L', (byte)'S', (byte)'S', 0 };
        int rc = _s.Up->RegisterUpscaler(self, id, label, &Ready, &Record, null);
        if (rc != 0) { Cx.Log($"cx.upscale refused the DLSS upscaler ({rc})"); return 1; }
        Cx.Command("dlsscheck", "Runs the DLSS plugin's self-checks.", &OnCheck);
        return 0;
    }

    /// <summary>NGX's instance and device extensions, asked of cx.vulkan; the device ones on NVIDIA GPUs only, with
    /// bufferDeviceAddress, which NGX's DLSS allocates through.</summary>
    private static void Request()
    {
        uint ni = 0, nd = 0;
        byte** inst = null, dev = null;
        int e = Helper.Required(&ni, &inst, &nd, &dev);
        if (e != 0) { _s.Why = $"NGX would not list its extensions (NVSDK_NGX_Result 0x{e:x8})"; return; }
        if (ni > 0 && _s.Vk->InstanceExtensions(Cx.Self, inst, (int)ni) < 0) { _s.Why = "cx.vulkan refused NGX's instance extensions"; return; }
        if (nd == 0) return;
        _s.DeviceRequest = _s.Vk->DeviceExtensions(Cx.Self, dev, (int)nd, NvidiaVendor, CxVk.FeatureBufferDeviceAddress);
        if (_s.DeviceRequest < 0) _s.Why = "cx.vulkan refused NGX's device extensions";
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int OnReady(void* user, void* ctx)
    {
        _s.Device = (CxVulkanDevice*)ctx;
        return CxAbi.Continue;
    }

    /// <summary>The device is going, idle: the context and NGX go with it.</summary>
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int OnLost(void* user, void* ctx)
    {
        if (_s.Ctx != 0) Helper.Destroy(_s.Ctx);
        _s.Ctx = 0;
        if (_s.NgxUp) Helper.Shutdown();
        _s.NgxUp = false;
        _s.Device = null;
        return CxAbi.Continue;
    }

    /// <summary>cx.upscale's ready: NGX up on the device, the old context retired. The context itself is made at the next
    /// record, on the frame's own command buffer.</summary>
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Ready(void* user, int maxW, int maxH, int displayW, int displayH, byte* why, int cap)
    {
        string? no = Start();
        if (no != null) { Cx.Reply(why, cap, no); return CxUp.Refuse; }
        if (_s.Ctx != 0) _s.Up->Retire(&Retired, (void*)_s.Ctx);
        _s.Ctx = 0;
        (_s.MaxW, _s.MaxH, _s.DisplayW, _s.DisplayH) = ((uint)maxW, (uint)maxH, (uint)displayW, (uint)displayH);
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Retired(void* ctx) => Helper.Destroy((nint)ctx);

    /// <summary>Why DLSS cannot run on this device, or null once NGX is up on it.</summary>
    private static string? Start()
    {
        if (_s.Why != null) return _s.Why;
        if (_s.Device == null) return "the Vulkan device is not up";
        if (_s.DeviceRequest >= 0)
        {
            byte* buf = stackalloc byte[WhyBytes];
            int granted = _s.Vk->Granted(_s.DeviceRequest, buf, WhyBytes);
            if (granted <= 0) return DeviceWhy(_s.Device->VendorId, Marshal.PtrToStringUTF8((IntPtr)buf) ?? "");
        }
        if (_s.NgxUp) return null;
        var d = new DlssDevice
        {
            Instance = _s.Device->Instance, Gipa = _s.Device->GetInstanceProcAddr, Physical = _s.Device->PhysicalDevice,
            Device = _s.Device->Device, Gdpa = _s.Device->GetDeviceProcAddr,
        };
        int e;
        fixed (char* path = Path.GetTempPath() + "\0") e = Helper.Init(&d, path);
        if (e != 0) return InitWhy(e);
        _s.NgxUp = true;
        Cx.Log("NGX up, DLSS Super Resolution available");
        return null;
    }

    /// <summary>cx.upscale's record: the context made first when the sizes are new, then one evaluation. Per frame: no
    /// allocation unless it fails.</summary>
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Record(void* user, CxUpscaleRecord* r, byte* why, int cap)
    {
        if (_s.Ctx == 0)
        {
            nint ctx;
            int ce = Helper.Create(r->Cmd, _s.MaxW, _s.MaxH, _s.DisplayW, _s.DisplayH, &ctx);
            if (ce != 0) { Cx.Reply(why, cap, $"creating its context returned NVSDK_NGX_Result 0x{ce:x8}"); return CxUp.Refuse; }
            _s.Ctx = ctx;
            Cx.Log($"DLSS ready, up to {_s.MaxW}x{_s.MaxH} into {_s.DisplayW}x{_s.DisplayH}");
        }
        DlssDispatch d = ToDispatch(r, Cx.GetBool(_s.FlipX), Cx.GetBool(_s.FlipY));
        int e = Helper.Dispatch(_s.Ctx, &d);
        if (e != 0) { Cx.Reply(why, cap, $"DLSS's dispatch returned NVSDK_NGX_Result 0x{e:x8}"); return 1; }
        return 0;
    }

    // ---- pure logic, which /dlsscheck covers ----

    /// <summary>cxdlss_init's result as the panel says it: 1 and 2 are cxdlss's own codes, anything else NGX's.</summary>
    internal static string InitWhy(int e) => e switch
    {
        1 => "this GPU or driver does not offer DLSS (an NVIDIA RTX card is needed)",
        2 => "the NVIDIA driver is too old for this DLSS -- update it",
        _ => $"NGX would not start on this device (NVSDK_NGX_Result 0x{e:x8})",
    };

    /// <summary>Why NGX's device extensions are off, from cx.vulkan's answer.</summary>
    internal static string DeviceWhy(uint vendor, string granted)
        => vendor != NvidiaVendor ? "this GPU is not NVIDIA's (DLSS needs an RTX card)"
         : granted.Length > 0 ? granted : "the device was opened without NGX's extensions";

    /// <summary>One cx.upscale record as cxdlss's dispatch, the jitter turned where the rows say.</summary>
    internal static DlssDispatch ToDispatch(CxUpscaleRecord* r, bool flipX, bool flipY) => new()
    {
        Cmd = r->Cmd, Color = r->Color, Depth = r->Depth, Motion = r->Motion, Output = r->Output,
        JitterX = flipX ? -r->JitterX : r->JitterX, JitterY = flipY ? -r->JitterY : r->JitterY,
        MvScaleX = r->MvScaleX, MvScaleY = r->MvScaleY, RenderW = r->RenderW, RenderH = r->RenderH,
        FrameMs = r->FrameMs, Reset = r->Reset,
    };

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnCheck(void* user, byte* args, byte* reply, int cap) => Cx.Reply(reply, cap, Checks.Run());
}
