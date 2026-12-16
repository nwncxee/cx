using System;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// The TGA hand-back. Tag-offset validation delegates to Verus-verified Rust to prevent 32-bit
/// overflow crashes inside `[UnmanagedCallersOnly]` release callbacks.
/// </summary>
internal static unsafe partial class TexLoad
{
    private const short RasterTag = 0x0cd6;   // not-an-offset: a tag value
    private const int RasterTagAt = 4;

    /// <summary>The tag word <c>ReleaseRaster</c> reads past the <paramref name="bytes"/> pixels of a raster buffer of ours.</summary>
    private static void TagRaster(byte* px, long bytes)
    {
        if (px == null || bytes < 0 || bytes > int.MaxValue - RasterTagAt - sizeof(short)) return;
        short tag = RasterTag;
        int end = (int)bytes + RasterTagAt + sizeof(short);
        MemoryMarshal.Write(new Span<byte>(px, end).Slice((int)bytes + RasterTagAt), in tag);
    }

    private static bool HasRasterTagAt(byte* data, int tagOff)
        => tagOff >= 0 && tagOff <= int.MaxValue - sizeof(short)
           && MemoryMarshal.Read<short>(new ReadOnlySpan<byte>(data, tagOff + sizeof(short)).Slice(tagOff)) == RasterTag;

    private static delegate* unmanaged<IntPtr, int*, int*, int*, byte*> _engRaster;
    private static IntPtr* _rasterSlot, _releaseSlot;
    private static long _rasterSwaps;

    private static void AttachRaster(ExtenderLog log)
    {
        _rasterSlot = (IntPtr*)Native.Sym(SymbolMap.AurGetRaster);
        _releaseSlot = (IntPtr*)Native.Sym(SymbolMap.AurReleaseRaster);
        if (_rasterSlot == null || _releaseSlot == null)
        {
            _rasterSlot = null;
            log.Always("TexLoad: TGA REFUSED -- AurGetRaster or AurReleaseRaster unresolved; every TGA is read by the engine");
        }
    }

    internal static void SwapRaster()
    {
        if (!_armed || _rasterSlot == null || !DdsReader.OwnsRelease) return;
        IntPtr ours = (IntPtr)(delegate* unmanaged<IntPtr, int*, int*, int*, byte*>)&OnRaster;
        IntPtr g = *_rasterSlot;
        if (g == ours || g == IntPtr.Zero) return;
        _engRaster = (delegate* unmanaged<IntPtr, int*, int*, int*, byte*>)g;
        *_rasterSlot = ours;
        _log?.Info($"TexLoad: raster slot swapped (#{++_rasterSwaps})");
    }

    [UnmanagedCallersOnly]
    private static byte* OnRaster(IntPtr name, int* w, int* h, int* bpp)
    {
        byte* px = TakeTga(name, out RasterReader.Raster r);
        if (px == null)
        {
            byte* read = _engRaster(name, w, h, bpp);
            if (read != null) NoteEngineTga(name);
            return read;
        }
        TagRaster(px, (long)r.W * r.H * r.Px);
        *w = r.W; *h = r.H; *bpp = r.Px;
        return px;
    }

    /// <summary>From the release slot: true when the buffer is a TGA of ours, and it is freed.</summary>
    internal static bool FreeRaster(byte* data, int w, int h, int bpp)
    {
        if (data == null) return false;
        int tagOff = RustHost.P19TexLoadRasterTagOffset(w, h, bpp);
        if (tagOff < 0 || !HasRasterTagAt(data, tagOff)) return false;
        NativeMemory.Free(data);
        return true;
    }
}
