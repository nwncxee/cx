using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy;
using CX.Framework;

namespace CX.Services.Plugins.Host;

/// <summary>cx.vulkan and cx.upscale as a plugin meets them: their tables called through their own function pointers, a
/// stand-in plugin's requests and upscaler, registration closing after init, and the upscaler joining <c>post.aa</c>.
/// Oracle: sdk/services/cx_vulkan.h and cx_upscale.h, written out here.</summary>
internal static unsafe class VulkanHostSelfCheck
{
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "VulkanHost.SelfCheck");
        var g = new KnobGroup("plugin_selfcheck", "Graphics", "Plugins", "Self-check", "a throwaway", false, Effect.Live, null, null, "",
                              register: false);
        int self = NativeHost.BeginSelfCheck(g);
        string aa = Post.Aa.V;
        try
        {
            Vulkan(check, self);
            Upscale(check, self);
            NativeHost.EndInitForSelfCheck();
            Late(check, self);
        }
        finally
        {
            VulkanHost.ForgetSelfCheck();
            UpscaleHost.ForgetSelfCheck();
            NativeHost.ForgetSelfCheck();
            Post.Aa.V = aa;
        }
        log.Info(check.Ok ? "VulkanHost.SelfCheck: passed" : "VulkanHost.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>A NUL-terminated copy in <paramref name="to"/>.</summary>
    private static byte* U(string s, Span<byte> to)
    {
        int n = Encoding.UTF8.GetBytes(s, to);
        to[n] = 0;
        return (byte*)Unsafe.AsPointer(ref to[0]);
    }

    private static void Vulkan(Checker check, int self)
    {
        var t = (CxVulkanTable*)new VulkanHost().Table("selfcheck");
        check.Expect(t->Version == 1 && t->Size == (uint)sizeof(CxVulkanTable), "cx.vulkan says its version and size");
        Span<byte> a = stackalloc byte[64], b = stackalloc byte[64], why = stackalloc byte[64];
        byte** names = stackalloc byte*[2] { U("VK_KHR_push_descriptor", a), U("VK_NVX_binary_import", b) };
        int dev = t->DeviceExtensions(self, names, 2, 0x10DE, VulkanHost.FeatureBufferDeviceAddress);
        int inst = t->InstanceExtensions(self, names, 1);
        check.Expect(dev >= 0 && inst == dev + 1, $"requests number in order (got {dev}, {inst})");
        check.Expect(t->DeviceExtensions(self, names, 2, 0, 0x80) == -2, "an unknown feature is refused");
        names[1] = U("not an extension", b);
        check.Expect(t->DeviceExtensions(self, names, 2, 0, 0) == -1 && t->InstanceExtensions(self, names, 0) == -1,
                     "a malformed name or an empty list is refused");
        fixed (byte* w = why)
        {
            check.Expect(t->Granted(dev, w, 64) == -1, "a request is undecided until the device is made");
            VulkanHost.Grant(dev, 1, "the driver does not offer VK_NVX_binary_import");
            check.Expect(t->Granted(dev, w, 16) == 1 && Marshal.PtrToStringUTF8((IntPtr)w) == "the driver does",
                         "granted says the count and why, cut to the buffer");
            check.Expect(t->Granted(99, w, 64) == -1, "an unknown request reads -1");
        }
        check.Expect(t->Device() == null, "no device outside vulkan.ready..vulkan.lost");
    }

    private sealed class StandInState
    {
        public int Readies, Records;
        public uint RecordSize;
        public float JitterX;
    }

    private static readonly StandInState _st = new();

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int StandReady(void* user, int maxW, int maxH, int dw, int dh, byte* why, int cap)
    {
        _st.Readies++;
        if (maxW <= dw) return 0;
        VulkanHost.Copy("only upscales", why, cap);
        return UpscaleHost.Refuse;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int StandRecord(void* user, CxUpscaleRecordData* r, byte* why, int cap)
    {
        _st.Records++;
        _st.RecordSize = r->Size;
        _st.JitterX = r->JitterX;
        return 0;
    }

    private static void Upscale(Checker check, int self)
    {
        var t = (CxUpscaleTable*)new UpscaleHost().Table("selfcheck");
        check.Expect(t->Version == 1 && t->Size == (uint)sizeof(CxUpscaleTable), "cx.upscale says its version and size");
        Span<byte> a = stackalloc byte[64], b = stackalloc byte[64];
        byte* l = U("Stand-in", b);
        delegate* unmanaged[Cdecl]<void*, int, int, int, int, byte*, int, int> ready = &StandReady;
        delegate* unmanaged[Cdecl]<void*, CxUpscaleRecordData*, byte*, int, int> record = &StandRecord;
        check.Expect(t->RegisterUpscaler(self, U("stand", a), l, ready, record, null) == 0, "an upscaler registers");
        check.Expect(t->RegisterUpscaler(self, U("stand", a), l, ready, record, null) == -4, "an id registers once");
        foreach (string bad in new[] { "fsr", "smaa", "off", "taa", "Stand", "9x", "" })
            check.Expect(t->RegisterUpscaler(self, U(bad, a), l, ready, record, null) == -1, $"the id '{bad}' is refused");
        check.Expect(t->RegisterUpscaler(self, U("other", a), l, ready, null, null) == -1, "an upscaler without a record is refused");
        check.Expect(UpscaleHost.Find("stand") == 0 && UpscaleHost.Find("fsr") == -1 && UpscaleHost.Label(0) == "Stand-in",
                     "the upscaler is found by its id");
        check.Expect(Array.IndexOf(Post.Aa.Values, "stand") == 1 && Post.Aa.Choices[1] == "Stand-in",
                     $"it joins post.aa beside FSR ({string.Join(", ", Post.Aa.Values)})");
        check.Expect(Post.Aa.TryParse("dlss", out string held) && held == "dlss" && !Post.Aa.TryParse("taa", out _),
                     "post.aa keeps an unloaded plugin's id but never TAA");
        Post.Aa.V = "stand";
        check.Expect(Post.Upscaler && Fsr.Plugin == 0, "picking it makes it the upscaler");
        Post.Aa.V = "dlss";
        check.Expect(Post.Upscaler && Fsr.Plugin == -1 && Fsr.PanelLine().Contains("not loaded", StringComparison.Ordinal),
                     $"an unloaded one leaves FSR the upscaler and the panel says so ({Fsr.PanelLine()})");
        check.Expect(UpscaleHost.Ready(0, 800, 600, 1600, 1200, out string why) == 0 && why.Length == 0
                     && UpscaleHost.Ready(0, 1600, 1200, 800, 600, out why) == UpscaleHost.Refuse && why == "only upscales",
                     $"ready answers, with the plugin's reason ({why})");
        var r = new CxUpscaleRecordData { JitterX = 0.25f };
        byte* w = stackalloc byte[UpscaleHost.WhyBytes];
        check.Expect(UpscaleHost.Record(0, &r, w) == 0 && _st.RecordSize == (uint)sizeof(CxUpscaleRecordData) && _st.JitterX == 0.25f,
                     "record hands the plugin the record, its size set");
        check.Expect(UpscaleHost.Record(3, &r, w) == UpscaleHost.Refuse, "an unknown upscaler refuses");
        check.Expect(t->Retire(&Noop, null) == -1, "retire needs a live device");
    }

    /// <summary>Registration closed: both services refuse.</summary>
    private static void Late(Checker check, int self)
    {
        var v = (CxVulkanTable*)new VulkanHost().Table("selfcheck");
        var u = (CxUpscaleTable*)new UpscaleHost().Table("selfcheck");
        Span<byte> a = stackalloc byte[64], b = stackalloc byte[64];
        byte** names = stackalloc byte*[1] { U("VK_KHR_push_descriptor", a) };
        check.Expect(v->InstanceExtensions(self, names, 1) == -5, "a request after init is refused");
        check.Expect(u->RegisterUpscaler(self, U("late", a), U("Late", b), &StandReady, &StandRecord, null) == -5,
                     "an upscaler after init is refused");
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Noop(void* user) { }
}
