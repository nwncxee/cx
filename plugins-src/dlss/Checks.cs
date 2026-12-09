// /dlsscheck: the plugin's pure logic, and the layouts cxdlss.cpp reads, checked without a device.
using CX.PluginSdk;

namespace CX.Plugins.Dlss;

internal static unsafe class Checks
{
    /// <summary>Every check; "passed (n)" or the failures, one line.</summary>
    internal static string Run()
    {
        var fails = new List<string>();
        int n = 0;
        void Expect(bool ok, string what) { n++; if (!ok) fails.Add(what); }

        // cxdlss.cpp's CxDlssImage and CxDlssDispatch, member for member (x64)
        Expect(sizeof(CxUpscaleImage) == 32, $"an image is 32 bytes as CxDlssImage is (got {sizeof(CxUpscaleImage)})");
        Expect(sizeof(DlssDispatch) == 168, $"a dispatch is 168 bytes as CxDlssDispatch is (got {sizeof(DlssDispatch)})");
        Expect(sizeof(DlssDevice) == 40, $"the device is five pointers as CxDlssDevice is (got {sizeof(DlssDevice)})");

        Expect(Plugin.InitWhy(1).Contains("RTX", StringComparison.Ordinal), "init code 1: no DLSS on this GPU");
        Expect(Plugin.InitWhy(2).Contains("update", StringComparison.Ordinal), "init code 2: the driver needs an update");
        Expect(Plugin.InitWhy(unchecked((int)0xBAD00005)).Contains("0xbad00005", StringComparison.Ordinal), "any other code is NGX's, in hex");
        Expect(Plugin.DeviceWhy(0x1002, "x").Contains("not NVIDIA's", StringComparison.Ordinal), "another vendor's GPU says so");
        Expect(Plugin.DeviceWhy(Plugin.NvidiaVendor, "the driver lacks bufferDeviceAddress") == "the driver lacks bufferDeviceAddress",
               "on NVIDIA, cx.vulkan's reason stands");

        var r = new CxUpscaleRecord
        {
            Cmd = (void*)0x1234, JitterX = 0.25f, JitterY = -0.5f, MvScaleX = 1f, MvScaleY = 1f, RenderW = 1280, RenderH = 720,
            FrameMs = 16.7f, Reset = 1, Output = new CxUpscaleImage { Image = 7, View = 8, Format = 97, Width = 1920, Height = 1080 },
        };
        DlssDispatch d = Plugin.ToDispatch(&r, false, false);
        Expect(d.JitterX == 0.25f && d.JitterY == -0.5f, "unflipped, the jitter is cx.upscale's");
        d = Plugin.ToDispatch(&r, true, true);
        Expect(d.JitterX == -0.25f && d.JitterY == 0.5f, "flipped, both signs turn");
        Expect(d.Cmd == r.Cmd && d.RenderW == 1280 && d.RenderH == 720 && d.Reset == 1 && d.FrameMs == 16.7f
               && d.Output.Image == 7 && d.Output.View == 8 && d.Output.Width == 1920, "the rest carries over unchanged");

        return fails.Count == 0 ? $"dlsscheck: passed ({n})" : $"dlsscheck: FAILED {fails.Count}/{n}: {string.Join("; ", fails)}";
    }
}
