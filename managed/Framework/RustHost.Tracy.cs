using System;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>Thin C# P/Invoke bridge to <c>rust/cx_host/src/runtime/tracy.rs</c> (<c>nwmain</c>'s embedded Tracy 0.10 C API).</summary>
public static unsafe partial class RustHost
{
    [DllImport("cxrs")] private static extern void cxrs_tracy_plot(byte* nameZ, double value);
    [DllImport("cxrs")] private static extern ulong cxrs_tracy_zone_begin(byte* name, nuint len);
    [DllImport("cxrs")] private static extern void cxrs_tracy_zone_end(ulong ctx);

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
}
