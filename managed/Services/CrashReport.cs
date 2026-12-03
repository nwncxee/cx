using System;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;

namespace CX.Services;

/// <summary>Marks the engine's crash report as one from a client running the extender and sends it to our tracker:
/// <c>native/cxthunk.c</c> stamps the report file's top and the crash dialog, while <c>cx_host::services::crash_report</c>
/// owns hooking <see cref="SymbolMap.ReportCrashToUser"/> and exposing the property line on frame 1.</summary>
public sealed unsafe class CrashReport : IExtenderService
{
    /// <summary>What the dialog and the report file lead with.</summary>
    internal static string Banner =>
        $"NWN:EE crashed while {Product.Name} {Product.Version} was loaded.\n"
        + Update.UpdateNotice.CrashLine(Product.Version, Settings.Raw(Update.UpdateKnobs.FoundKey))
        + $"{Product.Name} is an unofficial, third-party client extender. It is not made, supported or endorsed by Beamdog, "
        + "and Beamdog is not responsible for crashes that happen while it is installed.\n\n"
        + $"Please report this crash to {Product.Name}, not to Beamdog:\n  {Product.Issues}\n\n"
        + $"If the crash still happens after you uninstall {Product.Name}, report it to Beamdog at https://nwn.beamdog.net/crash/.";

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        fixed (byte* b = Encoding.UTF8.GetBytes(Banner + "\0"))
        {
            nint thunk = cx_report_thunk(b);
            nint orig = RustHost.CrashReportInit(hooks, thunk);
            cx_report_set_orig(orig);
        }
        CommandRegistry.Global.Register("/crashplease", "crash the game on purpose, to test the crash report", _ =>
        {
            log.Always("CrashReport: /crashplease -- crashing on purpose");
            cx_crash();
            return null;
        });
    }

    /// <summary>Files the props line once at the first frame.</summary>
    internal static void Expose() => RustHost.CrashReportExpose(Product.Version, Product.Issues);

    [DllImport("cxthunk")] private static extern void cx_crash();
    [DllImport("cxthunk")] private static extern nint cx_report_thunk(byte* banner);
    [DllImport("cxthunk")] private static extern void cx_report_set_orig(nint orig);
}
