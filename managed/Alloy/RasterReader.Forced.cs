using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// The textures the engine forces uncompressed, read from a DDS anyway. Unpack dimensions, face counts,
/// strides, and buffer bounds are Verus-verified in Rust.
/// </summary>
public sealed unsafe partial class RasterReader
{
    private const int ForcedPriority = 10;
    private static AurGetImageWrapperFn* _wrapperNext;
    private static AurTextureConstructImageFn* _constructNext;
    private static IntPtr* _ddsGetSlot, _ddsReleaseSlot;
    private static IntPtr _building;
    private static byte* _unpacked;
    private static long _ddsUnpacked, _ddsRefused;
    internal static IntPtr Unpacked;

    private static void InstallForced(ExtenderLog log, HookService hooks)
    {
        _ddsGetSlot = (IntPtr*)Native.Sym(SymbolMap.AurGetCompressedImage);
        _ddsReleaseSlot = (IntPtr*)Native.Sym(SymbolMap.AurReleaseRaster);
        if (_ddsGetSlot == null || _ddsReleaseSlot == null)
        {
            log.Always("RasterReader: forced-uncompressed DDS REFUSED -- AurGetCompressedImage or AurReleaseRaster unresolved; a DDS-only cube, grid or controller texture stays unloaded");
            return;
        }
        _wrapperNext = hooks.ChainAurGetImageWrapper(&OnImage, ForcedPriority);
        _constructNext = hooks.ChainAurTextureConstructImage(&OnConstruct, ForcedPriority);
        log.Info(_wrapperNext != null && _constructNext != null
            ? "RasterReader: a DDS-only cube, grid or controller texture (which the engine never reads a DDS for) is unpacked by Alloy"
            : "RasterReader: forced-uncompressed DDS REFUSED -- AurGetImageWrapper or ConstructImage did not chain; such textures stay unloaded");
    }

    [UnmanagedCallersOnly]
    private static void OnConstruct(IntPtr tex)
    {
        IntPtr outer = _building;
        _building = tex; _unpacked = null;
        (*_constructNext)(tex);
        var b = new CAurTextureBasic(tex);
        bool ours = _unpacked != null && (byte*)b.Image == _unpacked;
        if (ours) b.FlagRasterRelease = 0;
        Unpacked = ours ? tex : IntPtr.Zero;
        _building = outer; _unpacked = null;
    }

    [UnmanagedCallersOnly]
    private static IntPtr OnImage(IntPtr name, int* w, int* h, int* bpp, int* size, int* container, int* format, float* alpha, int allow)
    {
        IntPtr r = (*_wrapperNext)(name, w, h, bpp, size, container, format, alpha, allow);
        if (r != IntPtr.Zero || allow != 0 || _building == IntPtr.Zero) return r;
        var b = new CAurTextureBasic(_building);
        if (name != (IntPtr)Unsafe.AsPointer(ref b.ResolvedName) || b.FileRange != 0 || b.Schemes != IntPtr.Zero || b.FlagBump != 0)
            return r;
        long t0 = FrameZones.Now;
        long rd = FrameZones.Ticks(FrameZones.Zone.TexRead), dc = FrameZones.Ticks(FrameZones.Zone.TexDecode);
        IntPtr u = Unpack(name, b.FlagCube != 0, w, h, bpp, size, container, format, alpha);
        FrameZones.Add(FrameZones.Zone.TexDecode, t0,
                       FrameZones.Ticks(FrameZones.Zone.TexRead) - rd + FrameZones.Ticks(FrameZones.Zone.TexDecode) - dc);
        return u;
    }

    private static IntPtr Unpack(IntPtr name, bool cube, int* w, int* h, int* bpp, int* size, int* container, int* format, float* alpha)
    {
        var get = (delegate* unmanaged<IntPtr, int*, int*, int*, int*, int*, float*, byte*>)*_ddsGetSlot;
        var release = (delegate* unmanaged<byte*, int, int, int, int, int, void>)*_ddsReleaseSlot;
        if (get == null || release == null || _znam == null) return IntPtr.Zero;
        int c, dw, dh, ch, sz;
        float am = *alpha;
        DdsReader.ForUnpack = true;
        byte* data = get(name, &c, &dw, &dh, &ch, &sz, &am);
        DdsReader.ForUnpack = false;
        if (data == null) return IntPtr.Zero;
        bool parsed = DdsReader.Lookup(data, out DdsReader.Info i);
        if (DdsReader.Armed && !parsed)
        {
            release(data, dw, dh, ch, sz, c);
            if (++_ddsRefused <= LogCap) _log?.Always($"RasterReader: {Marshal.PtrToStringAnsi(name)} was refused by DdsReader -- refusing forced DDS unpack");
            return IntPtr.Zero;
        }
        var f = parsed ? i.Format : ch == 4 ? DdsReader.Fmt.Bc3 : ch == 3 ? DdsReader.Fmt.Bc1 : DdsReader.Fmt.None;
        RustRasterForcedCheckOut chk = RustHost.P19TexRasterValidateForcedUnpack(
            c, (byte)f, dw, dh, parsed, cube, parsed ? i.Faces : 1,
            parsed ? i.FaceStride : 0, parsed ? i.Level0 : 0, sz);
        if (chk.Ok == 0)
        {
            string why = chk.Reason switch
            {
                RustHost.P19TexForcedBadContainer => $"container {c} (KTX)",
                RustHost.P19TexForcedBadFormat => $"{(f == DdsReader.Fmt.None ? $"{ch} channel(s)" : f.ToString())}: only BC1/BC2/BC3/BC7 are unpacked",
                RustHost.P19TexForcedBadStride => $"buffer/stride too short for {dw}x{dh} {f}",
                _ => $"size {dw}x{dh}",
            };
            release(data, dw, dh, ch, sz, c);
            if (++_ddsRefused <= LogCap) _log?.Always($"RasterReader: {Marshal.PtrToStringAnsi(name)} is forced uncompressed and ships only a DDS Alloy does not unpack ({why}) -- it stays unloaded, as in vanilla");
            return IntPtr.Zero;
        }
        int faces = chk.Faces, px = chk.Px, face = chk.FaceBytes, n = chk.TotalBytes, l0 = chk.Level0Bytes;
        byte* pixels = (byte*)_znam((nuint)(n + TgaTagTail));
        if (pixels == null)
        {
            release(data, dw, dh, ch, sz, c);
            if (++_ddsRefused <= LogCap) _log?.Always($"RasterReader: {Marshal.PtrToStringAnsi(name)}: engine operator new[] returned null for {n + TgaTagTail} bytes");
            return IntPtr.Zero;
        }
        MemoryMarshal.Write(new Span<byte>(pixels, n + TgaTagTail).Slice(n + 4), (short)0);
        if (faces == 1)
            BcnDecode.Unpack(new ReadOnlySpan<byte>(data, l0), dw, dh, f, new Span<byte>(pixels, n));
        else
        {
            byte[] tmp = new byte[face];
            var faceBytes = new ReadOnlySpan<byte>(data, chk.SrcSpanBytes);
            for (int k = 0; k < faces; k++)
            {
                BcnDecode.Unpack(faceBytes.Slice((int)(k * i.FaceStride), l0), dw, dh, f, tmp);
                CubeStrip.Place(tmp, dw, px, k, new Span<byte>(pixels, n));
            }
        }
        release(data, dw, dh, ch, sz, c);
        *w = dw; *h = dh * faces; *bpp = px; *size = 0; *alpha = am;
        *container = RasterContainer; *format = px == 4 ? RasterRgba : RasterRgb;
        _unpacked = pixels;
        if (++_ddsUnpacked <= LogCap) _log?.Info($"RasterReader: {Marshal.PtrToStringAnsi(name)} is forced uncompressed and ships only a DDS -- unpacked by Alloy ({dw}x{dh}, {f}{(faces == 6 ? ", six cube faces into the engine's strip" : "")})");
        return (IntPtr)pixels;
    }

    private const int RasterContainer = 0, RasterRgba = 0, RasterRgb = 1;

    private static string ForcedNote() => $"; dds unpacked: {_ddsUnpacked}, refused {_ddsRefused}";
}
