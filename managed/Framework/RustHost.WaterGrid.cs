using System;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>World XY to water grid cell: <c>(x - OriginX) * InvX</c>, truncated (Rust <c>WaterGridHead</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxWaterGridHead
{
    public float OriginX;
    public float OriginY;
    public float InvX;
    public float InvY;
}

/// <summary>Bridge to the Rust water box grid (<c>cx_core::alloy::sims::water_grid</c>).</summary>
public static unsafe partial class RustHost
{
    /// <summary>Cells per side of the water grid (Rust <c>WATER_GRID_RES</c>).</summary>
    public const int WaterGridRes = 64;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_water_grid_build(
        CxFluidWaterSliceBand* boxes,
        uint count,
        float pad,
        uint* starts,
        uint startsLen,
        uint* items,
        uint itemsLen,
        CxWaterGridHead* outHead);

    /// <summary>File <paramref name="boxes"/>, each grown by <paramref name="pad"/>, under their grid. Returns the
    /// entries that takes: more than <paramref name="items"/> holds means nothing was filed and the caller asks again
    /// with that much room. -1 when <paramref name="starts"/> is not one longer than the cell count.</summary>
    public static long WaterGridBuild(ReadOnlySpan<CxFluidWaterSliceBand> boxes, float pad, Span<uint> starts,
                                      Span<uint> items, out CxWaterGridHead head)
    {
        CxWaterGridHead h = default;
        long need;
        fixed (CxFluidWaterSliceBand* bp = boxes)
        fixed (uint* sp = starts)
        fixed (uint* ip = items)
            need = cxrs_water_grid_build(bp, (uint)boxes.Length, pad, sp, (uint)starts.Length, ip, (uint)items.Length, &h);
        head = h;
        return need;
    }
}
