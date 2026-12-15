using System;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>Thin C# P/Invoke bridge to <c>rust/cx_host/src/runtime/tracy.rs</c> (<c>nwmain</c>'s embedded Tracy 0.10 C API).</summary>
public static unsafe partial class RustHost
{
    [DllImport("cxrs")] private static extern byte cxrs_tracy_connected();
    [DllImport("cxrs")] private static extern void cxrs_tracy_plot(byte* nameZ, double value);
    [DllImport("cxrs")] private static extern ulong cxrs_tracy_zone_begin(byte* name, nuint len);
    [DllImport("cxrs")] private static extern void cxrs_tracy_zone_end(ulong ctx);
    [DllImport("cxrs")] private static extern void cxrs_tracy_gpu_new_context(byte ctxId, long gpuTime, float periodNs, byte* name, nuint len);
    [DllImport("cxrs")] private static extern void cxrs_tracy_gpu_zone_begin(byte ctxId, ushort queryId, byte* name, nuint len);
    [DllImport("cxrs")] private static extern void cxrs_tracy_gpu_zone_end(byte ctxId, ushort queryId);
    [DllImport("cxrs")] private static extern void cxrs_tracy_gpu_time(byte ctxId, ushort queryId, long gpuTime);

    internal static bool TracyConnected() => cxrs_tracy_connected() != 0;

    internal static void TracyPlot(ReadOnlySpan<byte> nameZ, double value)
    {
        if (nameZ.IsEmpty) return;
        fixed (byte* p = nameZ) cxrs_tracy_plot(p, value);
    }

    internal static ulong TracyZoneBegin(ReadOnlySpan<byte> name)
    {
        if (name.IsEmpty) return 0;
        fixed (byte* p = name) return cxrs_tracy_zone_begin(p, (nuint)name.Length);
    }

    internal static void TracyZoneEnd(ulong ctx)
    {
        if (ctx != 0) cxrs_tracy_zone_end(ctx);
    }

    internal static void TracyGpuNewContext(byte ctxId, long gpuTime, float periodNs, ReadOnlySpan<byte> name)
    {
        fixed (byte* p = name) cxrs_tracy_gpu_new_context(ctxId, gpuTime, periodNs, p, (nuint)name.Length);
    }

    internal static void TracyGpuZoneBegin(byte ctxId, ushort queryId, ReadOnlySpan<byte> name)
    {
        if (name.IsEmpty) return;
        fixed (byte* p = name) cxrs_tracy_gpu_zone_begin(ctxId, queryId, p, (nuint)name.Length);
    }

    internal static void TracyGpuZoneEnd(byte ctxId, ushort queryId) => cxrs_tracy_gpu_zone_end(ctxId, queryId);

    internal static void TracyGpuTime(byte ctxId, ushort queryId, long gpuTime) => cxrs_tracy_gpu_time(ctxId, queryId, gpuTime);
}
