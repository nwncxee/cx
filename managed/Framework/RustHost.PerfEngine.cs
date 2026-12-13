using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_perf_engine_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_perf_engine_refresh_knobs();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_perf_engine_status(byte* dst, nuint cap);

    internal static uint PerfEngineInit(HookService hooks)
        => cxrs_perf_engine_init(hooks.RustHandle, FrameRegistry.Global.RustHandle);

    internal static void PerfEngineRefreshKnobs()
        => cxrs_perf_engine_refresh_knobs();

    internal static string PerfEngineStatus()
    {
        byte* buf = stackalloc byte[512];
        nuint n = cxrs_perf_engine_status(buf, 512);
        int len = (int)(n > 512 ? 512 : n);
        return len > 0 ? Encoding.UTF8.GetString(buf, len) : "perf: inactive";
    }
}
