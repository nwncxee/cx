using System;
using System.Buffers.Binary;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// Alloy's reader of both DDS containers the engine accepts: the legacy 20-byte BioWare header (container 1) and
/// the 124-byte Microsoft one behind <c>'DDS '</c> (container 2). Allocation sizes and answer tracking are
/// validated and stored in Rust.
/// </summary>
internal static unsafe partial class DdsReader
{
    private const short OurTag = 0x0cd5;   // not-an-offset: a tag value
    internal static readonly int PrefixBytes = Headroom<DdsMsPrefix>.Size;

    private static delegate* unmanaged<IntPtr, int*, int*, int*, int*, int*, float*, byte*> _engGet;
    private static delegate* unmanaged<byte*, int, int, int, int, int, void> _engRelease;
    private static IntPtr* _getSlot, _releaseSlot;
    private static bool _armed;
    internal static bool Armed => _armed;
    private static ExtenderLog? _log;
    private static long _agreed, _padded, _refused, _mismatched, _swaps;
    private const int LogCap = 8;

    internal static void Attach(ExtenderLog log)
    {
        _log = log;
        if (!Renderer.DdsRead.Boot) { log.Info("DdsReader: off (alloy.ddsread=0) -- the engine reads every DDS"); return; }
        _getSlot = (IntPtr*)Native.Sym(SymbolMap.AurGetCompressedImage);
        _releaseSlot = (IntPtr*)Native.Sym(SymbolMap.AurReleaseRaster);
        if (_getSlot == null || _releaseSlot == null)
        {
            log.Info("DdsReader: REFUSED -- AurGetCompressedImage or AurReleaseRaster unresolved; the engine reads every DDS");
            return;
        }
        _armed = true;
        log.Info("DdsReader: armed -- from the first Alloy frame every DDS the engine reads is re-parsed and checked, partial mip chains padded (alloy.ddsread=0 disables)");
    }

    internal static void Tick()
    {
        if (!_armed) return;
        Probe();
        IntPtr get = (IntPtr)(delegate* unmanaged<IntPtr, int*, int*, int*, int*, int*, float*, byte*>)&OnGet;
        IntPtr rel = (IntPtr)(delegate* unmanaged<byte*, int, int, int, int, int, void>)&OnRelease;
        IntPtr g = *_getSlot, r = *_releaseSlot;
        if (g == get && r == rel) return;
        if (g == IntPtr.Zero || r == IntPtr.Zero) return;
        if (r != rel) _engRelease = (delegate* unmanaged<byte*, int, int, int, int, int, void>)r;
        if (g != get) _engGet = (delegate* unmanaged<IntPtr, int*, int*, int*, int*, int*, float*, byte*>)g;
        *_releaseSlot = rel;
        *_getSlot = get;
        _log?.Info($"DdsReader: decoder slots swapped (#{++_swaps})");
    }

    internal static bool OwnsRelease
        => _releaseSlot != null && *_releaseSlot == (IntPtr)(delegate* unmanaged<byte*, int, int, int, int, int, void>)&OnRelease;

    internal static string Note()
        => _armed ? $"dds: {_agreed} agreed, {_padded} partial chains padded, {_mismatched} MISMATCHED, {_refused} refused{FormatsNote()}" : "dds: engine";

    /// <summary>Worker-safe: parse <paramref name="raw"/> and lay its padded mip chain out with Verus-verified
    /// allocation bounds.</summary>
    internal static byte* Prepare(ReadOnlySpan<byte> raw, out Info info, out string? why)
    {
        if (!Parse(raw, out info, out why)) return null;
        long allocBytes = RustHost.P19TexDdsPrepareAllocSize(info.ChainBytes, PrefixBytes);
        if (allocBytes <= 0) { why = $"chain size {info.ChainBytes} overflows buffer"; return null; }
        byte* mem = (byte*)NativeMemory.Alloc((nuint)allocBytes);
        byte* ours = (byte*)Headroom<DdsMsPrefix>.PayloadOf(mem);
        CopyChain(raw, info, new Span<byte>(ours, (int)info.ChainBytes));
        return ours;
    }

    internal static void FreePrepared(byte* level0)
    {
        if (level0 != null) NativeMemory.Free(Headroom<DdsMsPrefix>.BlockOf((nint)level0));
    }

    private static byte* Serve(byte* ours, in Info i, int* container, int* w, int* h, int* ch, int* size, float* alpha)
    {
        if (!EngineUploads(i.Format) && !Uploadable(i.Format, out _))
        {
            FreePrepared(ours);
            return null;
        }
        var tag = new DdsTag(ours, i.Container == ContainerMs);
        tag.Type = OurTag; tag.Owner = IntPtr.Zero;
        *container = i.Container; *w = i.W; *h = i.H; *ch = i.Channels; *size = i.Level0; *alpha = i.AlphaMean;
        StoreAnswer((nint)ours, in i);
        return ours;
    }

    private static byte* FromCache(IntPtr name, int* container, int* w, int* h, int* ch, int* size, float* alpha)
    {
        byte* ours = TexLoad.Take(name, out Info i);
        if (ours == null) return null;
        return Serve(ours, i, container, w, h, ch, size, alpha);
    }

    [UnmanagedCallersOnly]
    private static byte* OnGet(IntPtr name, int* container, int* w, int* h, int* ch, int* size, float* alpha)
    {
        if (!ForUnpack)
        {
            byte* prepared = FromCache(name, container, w, h, ch, size, alpha);
            if (prepared != null) return prepared;
        }
        long nested = FrameZones.Ticks(FrameZones.Zone.TexRead);
        long tr = FrameZones.Now;
        byte* data = _engGet(name, container, w, h, ch, size, alpha);
        FrameZones.Add(FrameZones.Zone.TexRead, tr, Math.Max(0, FrameZones.Ticks(FrameZones.Zone.TexRead) - nested));
        if (data == null) return null;
        long td = FrameZones.Now;
        byte* r = Reparse(name, data, container, w, h, ch, size, alpha);
        FrameZones.Add(FrameZones.Zone.TexDecode, td);
        return r;
    }

    private static byte* Reparse(IntPtr name, byte* data, int* container, int* w, int* h, int* ch, int* size, float* alpha)
    {
        int c = *container;
        if (c != ContainerLegacy && c != ContainerMs) return data;
        IntPtr owner = new DdsTag(data, c == ContainerMs).Owner;
        var res = new CRes(owner == IntPtr.Zero ? IntPtr.Zero : new CAuroraCompressedTextureDDS(owner).Res);
        if (res.IsNull || res.Data == IntPtr.Zero || res.Size < 0)
        {
            if (++_refused <= LogCap) Disagree(name, "no resource behind the pointer");
            return data;
        }
        byte* raw = (byte*)res.Data;
        var bytes = new ReadOnlySpan<byte>(raw, res.Size);
        if (!Parse(bytes, out Info i, out string? why))
        {
            if (!i.EngineReads) return Drop(name, data, c, w, h, ch, size, why!);
            if (++_refused <= LogCap) Disagree(name, why!);
            return data;
        }
        if (!i.EngineReads) return Beyond(name, data, bytes, i, container, w, h, ch, size, alpha);
        bool resized = c == ContainerLegacy && i.Level0 != *size;
        if (i.Container != c || i.W != *w || i.H != *h || i.Channels != *ch || (i.Level0 != *size && !resized)
            || i.AlphaMean != *alpha || data - raw != i.DataOffset)
        {
            if (++_mismatched <= LogCap)
                Disagree(name, $"engine c{c} {*w}x{*h} ch{*ch} l0 {*size} a{*alpha} at +{data - raw} vs ours c{i.Container} {i.W}x{i.H} ch{i.Channels} l0 {i.Level0} a{i.AlphaMean} at +{i.DataOffset}");
            return data;
        }
        _agreed++;
        if (ForUnpack) { StoreAnswer((nint)data, in i); return data; }
        if (i.Present == i.Levels && !resized) return data;
        long allocBytes = RustHost.P19TexDdsPrepareAllocSize(i.ChainBytes, PrefixBytes);
        if (allocBytes <= 0)
        {
            if (++_refused <= LogCap) Disagree(name, $"chain size {i.ChainBytes} overflows buffer");
            return data;
        }
        byte* mem = (byte*)NativeMemory.Alloc((nuint)allocBytes);
        byte* ours = (byte*)Headroom<DdsMsPrefix>.PayloadOf(mem);
        CopyChain(bytes, i, new Span<byte>(ours, (int)i.ChainBytes));
        var tag = new DdsTag(ours, c == ContainerMs);
        tag.Type = OurTag; tag.Owner = IntPtr.Zero;
        _engRelease(data, *w, *h, *ch, *size, c);
        if (resized)
        {
            if (++_padded <= LogCap)
                _log?.Always($"DdsReader: {Marshal.PtrToStringAnsi(name)} says level 0 is {*size} bytes, its {i.W}x{i.H} grid is {i.Level0} -- copied out at the grid's size (the engine would walk the file's)");
            *size = i.Level0;
        }
        else if (++_padded <= LogCap)
            _log?.Info($"DdsReader: {Marshal.PtrToStringAnsi(name)} carries {i.Present} of {i.Levels} mip levels -- padded (the engine would read past the resource)");
        return ours;
    }

    [UnmanagedCallersOnly]
    private static void OnRelease(byte* data, int w, int h, int ch, int size, int container)
    {
        RustHost.P19TexDdsAnswersRemove((nint)data);
        if (size == 0 && TexLoad.FreeRaster(data, w, h, ch)) return;
        if (data != null && size != 0 && (container == ContainerLegacy || container == ContainerMs)
            && new DdsTag(data, container == ContainerMs).Type == OurTag)
        { NativeMemory.Free(Headroom<DdsMsPrefix>.BlockOf((nint)data)); return; }
        _engRelease(data, w, h, ch, size, container);
    }

    private static void Disagree(IntPtr name, string why)
        => _log?.Always($"DdsReader: {Marshal.PtrToStringAnsi(name)}: {why} -- the engine's read is used");

    internal static bool SelfCheck(ExtenderLog log)
    {
        bool ok = true;
        byte[] leg = new byte[LegacyHeader + 56];
        BinaryPrimitives.WriteUInt32LittleEndian(leg, 8);
        BinaryPrimitives.WriteUInt32LittleEndian(leg.AsSpan(4), 8);
        BinaryPrimitives.WriteUInt32LittleEndian(leg.AsSpan(8), 3);
        BinaryPrimitives.WriteUInt32LittleEndian(leg.AsSpan(12), 32);
        BinaryPrimitives.WriteSingleLittleEndian(leg.AsSpan(16), 0.75f);
        ok &= Parse(leg, out Info a, out _) && a.Container == ContainerLegacy && a.W == 8 && a.Levels == 4
              && a.Present == 4 && a.Level0 == 32 && a.ChainBytes == 56 && a.AlphaMean == 0.75f && a.DataOffset == LegacyHeader;
        BinaryPrimitives.WriteUInt32LittleEndian(leg.AsSpan(12), 0x7fff_0000);   // not-an-offset: bogus legacy level-0 size fixture
        ok &= Parse(leg, out Info big, out _) && big.Level0 == 32;
        BinaryPrimitives.WriteUInt32LittleEndian(leg.AsSpan(12), 0xffff_ffff);   // not-an-offset: bogus negative legacy level-0 size fixture
        ok &= Parse(leg, out Info neg, out _) && neg.Level0 == 32;
        BinaryPrimitives.WriteUInt32LittleEndian(leg.AsSpan(12), 32);

        byte[] ms = new byte[MsHeader + 32];
        BinaryPrimitives.WriteUInt32LittleEndian(ms, MagicDds);
        BinaryPrimitives.WriteUInt32LittleEndian(ms.AsSpan(MsHeight), 4);
        BinaryPrimitives.WriteUInt32LittleEndian(ms.AsSpan(MsWidth), 8);
        BinaryPrimitives.WriteUInt32LittleEndian(ms.AsSpan(MsFourCC), FourDxt5);
        for (int i = 0; i < 32; i++) ms[MsHeader + i] = (byte)(i + 1);
        ok &= Parse(ms, out Info b, out _) && b.Container == ContainerMs && b.W == 8 && b.H == 4 && b.Channels == 4
              && b.AlphaMean == 0.5f && b.Levels == 4 && b.Present == 1 && b.ChainBytes == 32 + 16 * 3;
        var chain = new byte[b.ChainBytes];
        CopyChain(ms, b, chain);
        ok &= chain[0] == 1 && chain[31] == 32;
        ok &= PartialMipsDownsample();

        BinaryPrimitives.WriteUInt32LittleEndian(ms.AsSpan(MsFourCC), FourAti1);
        ok &= Parse(ms, out Info c, out _) && c.Channels == 1 && c.Level0 == 16 && c.AlphaMean == 1.0f && c.EngineReads;
        BinaryPrimitives.WriteUInt32LittleEndian(ms.AsSpan(MsFourCC), FourDxt3);
        ok &= Parse(ms, out Info d3, out _) && d3.Format == Fmt.Bc2 && d3.Channels == 4 && !d3.EngineReads;
        BinaryPrimitives.WriteUInt32LittleEndian(ms.AsSpan(MsFourCC), 0x32545844);   // not-an-offset: FourCC 'DXT2'
        ok &= !Parse(ms, out Info d2, out string? why) && why != null && !d2.EngineReads;
        ok &= !Parse(leg.AsSpan(0, LegacyHeader + 8), out _, out _);

        byte[] dx = new byte[Dx10Header + 7 * 16];
        ms.AsSpan(0, MsHeader).CopyTo(dx);
        BinaryPrimitives.WriteUInt32LittleEndian(dx.AsSpan(MsHeight), 8);
        BinaryPrimitives.WriteUInt32LittleEndian(dx.AsSpan(MsFourCC), FourDx10);
        BinaryPrimitives.WriteUInt32LittleEndian(dx.AsSpan(Dx10Format), 99);
        BinaryPrimitives.WriteUInt32LittleEndian(dx.AsSpan(Dx10Dim), Dim2D);
        BinaryPrimitives.WriteUInt32LittleEndian(dx.AsSpan(Dx10Array), 1);
        ok &= Parse(dx, out Info d, out _) && !d.EngineReads && d.Format == Fmt.Bc7 && d.Srgb && d.Channels == 4
              && d.DataOffset == Dx10Header && d.Present == 4 && d.Faces == 1 && !EngineUploads(d.Format);
        BinaryPrimitives.WriteUInt32LittleEndian(dx.AsSpan(Dx10Array), 2);
        ok &= !Parse(dx, out Info arr, out _) && !arr.EngineReads;
        BinaryPrimitives.WriteUInt32LittleEndian(dx.AsSpan(Dx10Array), 1);
        BinaryPrimitives.WriteUInt32LittleEndian(dx.AsSpan(Dx10Misc), MiscCube);
        ok &= !Parse(dx, out _, out _);
        byte[] cube = new byte[Dx10Header + 6 * 7 * 16];
        dx.AsSpan(0, Dx10Header).CopyTo(cube);
        BinaryPrimitives.WriteUInt32LittleEndian(cube.AsSpan(MsMips), 4);
        ok &= Parse(cube, out Info cu, out _) && cu.Faces == 6 && cu.FaceStride == 7 * 16 && cu.Present == 4;

        log.Info(ok ? "DdsReader.SelfCheck: passed" : "DdsReader.SelfCheck: FAILED");
        return ok;
    }

    private static bool PartialMipsDownsample()
    {
        const ushort Grey = 0x8410, Black = 0;   // not-an-offset: RGB565 colours, (132,130,132) and (0,0,0)
        byte[] f = new byte[MsHeader + 32];
        BinaryPrimitives.WriteUInt32LittleEndian(f, MagicDds);
        BinaryPrimitives.WriteUInt32LittleEndian(f.AsSpan(MsHeight), 8);
        BinaryPrimitives.WriteUInt32LittleEndian(f.AsSpan(MsWidth), 8);
        BinaryPrimitives.WriteUInt32LittleEndian(f.AsSpan(MsFourCC), FourDxt1);
        for (int k = 0; k < 4; k++)
        {
            ushort c = k == 0 ? Grey : Black;
            BinaryPrimitives.WriteUInt16LittleEndian(f.AsSpan(MsHeader + k * 8), c);
            BinaryPrimitives.WriteUInt16LittleEndian(f.AsSpan(MsHeader + k * 8 + 2), c);
        }
        if (!Parse(f, out Info i, out _) || i.Present != 1 || i.Levels != 4 || i.ChainBytes != 56) return false;
        var chain = new byte[i.ChainBytes];
        CopyChain(f, i, chain);
        Span<byte> l1 = stackalloc byte[4 * 4 * 3], l3 = stackalloc byte[3];
        BcnDecode.Unpack(chain.AsSpan(32, 8), 4, 4, Fmt.Bc1, l1);
        BcnDecode.Unpack(chain.AsSpan(48, 8), 1, 1, Fmt.Bc1, l3);
        bool grey00 = Math.Abs(l1[0] - 132) < 24 && Math.Abs(l1[1] - 130) < 24 && Math.Abs(l1[2] - 132) < 24;
        int at33 = (3 * 4 + 3) * 3;
        bool black33 = l1[at33] < 24 && l1[at33 + 1] < 24 && l1[at33 + 2] < 24;
        bool mean = Math.Abs(l3[0] - 33) < 12 && Math.Abs(l3[1] - 32) < 12 && Math.Abs(l3[2] - 33) < 12;
        return grey00 && black33 && mean;
    }
}
