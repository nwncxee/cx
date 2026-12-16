using System;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>
/// The DDS files the engine's reader cannot answer -- a <c>DX10</c> header, a DXT3 or BC4U/BC5U-style FourCC,
/// or a cube map. Live answer table, format admission, and copy-span bounds live in Rust.
/// </summary>
internal static unsafe partial class DdsReader
{
    /// <summary>Set by <see cref="RasterReader"/> around its getter call.</summary>
    internal static bool ForUnpack;

    private static RustDdsInfoPod ToPod(in Info i) => new()
    {
        ChainBytes = i.ChainBytes, FaceStride = i.FaceStride,
        Container = i.Container, W = i.W, H = i.H, Channels = i.Channels, Level0 = i.Level0,
        DataOffset = i.DataOffset, Levels = i.Levels, Present = i.Present, Faces = i.Faces,
        AlphaMean = i.AlphaMean, Format = (byte)i.Format,
        EngineReads = i.EngineReads ? (byte)1 : (byte)0,
        Srgb = i.Srgb ? (byte)1 : (byte)0,
    };

    private static Info FromPod(in RustDdsInfoPod p) => new()
    {
        Container = p.Container, W = p.W, H = p.H, Channels = p.Channels, Level0 = p.Level0,
        AlphaMean = p.AlphaMean, DataOffset = p.DataOffset, Levels = p.Levels, Present = p.Present,
        ChainBytes = p.ChainBytes, Format = (Fmt)p.Format, EngineReads = p.EngineReads != 0,
        Srgb = p.Srgb != 0, Faces = p.Faces, FaceStride = p.FaceStride,
    };

    private static void StoreAnswer(nint ptr, in Info i) => RustHost.P19TexDdsAnswersPut(ptr, ToPod(in i));

    /// <summary>What <paramref name="data"/> (a pointer this reader handed out and has not seen released) was parsed as.</summary>
    internal static bool Lookup(byte* data, out Info info)
    {
        if (RustHost.P19TexDdsAnswersLookup((nint)data, out RustDdsInfoPod pod))
        {
            info = FromPod(in pod);
            return true;
        }
        info = default;
        return false;
    }

    /// <summary>A format only Alloy can upload, on a device that samples it.</summary>
    private static bool Uploadable(Fmt f, out string? no)
    {
        byte rc = RustHost.P19TexDdsUploadable((byte)f, OwnedTextures.OwnsUploads, RustHost.P19TexDdsProbedMask());
        no = rc switch
        {
            RustHost.P19TexDdsUploadOk => null,
            RustHost.P19TexDdsUploadNoOwn => "Alloy does not own the upload (alloy.ownedtex/texsingle off, or the render device is not up yet)",
            RustHost.P19TexDdsUploadNotProbed => "the format admission has not run yet",
            _ => "it is not an admitted format",
        };
        return rc == RustHost.P19TexDdsUploadOk;
    }

    /// <summary>The answer for a file the engine's reader gets wrong. Copy bounds are Verus-verified in Rust.</summary>
    private static byte* Beyond(IntPtr name, byte* data, ReadOnlySpan<byte> bytes, in Info i, int* container, int* w, int* h, int* ch, int* size, float* alpha)
    {
        int c = *container;
        if (!ForUnpack && !EngineUploads(i.Format) && !Uploadable(i.Format, out string? no))
            return Drop(name, data, c, w, h, ch, size, $"{Describe(i)}: {no}");
        long n = RustHost.P19TexDdsBeyondCopyBytes(
            ForUnpack, i.Faces, i.ChainBytes, i.FaceStride, i.Level0, i.DataOffset, bytes.Length, PrefixBytes);
        if (n <= 0)
            return Drop(name, data, c, w, h, ch, size, $"{Describe(i)}: payload span exceeds resource or buffer bounds");
        byte* mem = (byte*)NativeMemory.Alloc((nuint)(PrefixBytes + n));
        byte* ours = (byte*)Headroom<DdsMsPrefix>.PayloadOf(mem);
        if (ForUnpack) bytes.Slice(i.DataOffset, (int)n).CopyTo(new Span<byte>(ours, (int)n));
        else CopyChain(bytes, i, new Span<byte>(ours, (int)n));
        var tag = new DdsTag(ours, c == ContainerMs);
        tag.Type = OurTag; tag.Owner = IntPtr.Zero;
        _engRelease(data, *w, *h, *ch, *size, c);
        *w = i.W; *h = i.H; *ch = i.Channels; *size = i.Level0; *alpha = i.AlphaMean;
        StoreAnswer((nint)ours, in i);
        RustHost.P19TexDdsNoteBeyond(accepted: true, out long beyond, out _);
        if (beyond <= LogCap)
            _log?.Info($"DdsReader: {Marshal.PtrToStringAnsi(name)} is {Describe(i)} -- read by Alloy (the engine's reader knows only DXT1/DXT5/ATI1/ATI2 behind one header)"
                       + (EngineUploads(i.Format) || ForUnpack ? "" : "; Alloy uploads it"));
        return ours;
    }

    private static byte* Drop(IntPtr name, byte* data, int c, int* w, int* h, int* ch, int* size, string why)
    {
        _engRelease(data, *w, *h, *ch, *size, c);
        RustHost.P19TexDdsNoteBeyond(accepted: false, out _, out long refused);
        if (refused <= LogCap)
            _log?.Always($"DdsReader: {Marshal.PtrToStringAnsi(name)} NOT LOADED -- {why} (the engine's own read of it is garbage)");
        return null;
    }

    private static string Describe(in Info i)
        => $"{i.Format}{(i.Srgb ? " sRGB (sampled as UNORM)" : "")}{(i.Faces == 6 ? " cube" : "")} {i.W}x{i.H}";

    private static void Probe()
    {
        if (RustHost.P19TexDdsProbeOnce(out _))
            _log?.Info("DdsReader: [formats] BC2/4/5/6H/7 sampled natively (textureCompressionBC, required of the device)");
    }

    private static string FormatsNote()
    {
        RustHost.P19TexDdsBeyondCounts(out long beyond, out long refused);
        return $"; dds beyond the engine: {beyond} read, {refused} NOT LOADED";
    }
}
