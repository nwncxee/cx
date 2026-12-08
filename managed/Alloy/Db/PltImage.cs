using System;
using System.Runtime.InteropServices;

namespace CX.Alloy.Db;

/// <summary>The PLT file decoded to the two channels the shader resolves from via the verified Rust core (<c>cxrs</c>).
/// Alloy uploads the (intensity, layer) pairs as an RG8 texture and resolves in the fragment shader, so the file loads
/// once however many creatures wear it.</summary>
internal static unsafe class PltImage
{
    /// <summary>Bytes per PLT pixel on the GPU: R = intensity, G = layer, as RG8.</summary>
    internal const int BytesPerPixel = 2;

    /// <summary>One PLT texel as the chain stores it: intensity, then layer.</summary>
    internal struct Texel { public byte Intensity, Layer; }
    internal const int HeaderBytes = 24;
    /// <summary><c>'PLT '</c>, the dword <c>OnResourceServiced</c> compares.</summary>
    internal const uint Magic = 0x20544c50;   // not-an-offset: the file's magic dword
    /// <summary>Header field offsets in the PLT container.</summary>
    internal const int OffLayers = 8, OffCompressed = 12, OffWidth = 16, OffHeight = 20;
    /// <summary>Engine limits from <c>LoadTexture</c>: side &lt;= 0x2000, layers &lt;= 0x20.</summary>
    internal const int MaxSide = 0x2000, MaxFileLayers = 0x20;   // not-an-offset: the engine's own limits
    /// <summary>Layers Alloy's per-instance row block carries (<see cref="SceneDb.PltLayers"/>).</summary>
    internal const int Layers = SceneDb.PltLayers;

    /// <summary>PLT files declaring more than <see cref="Layers"/> layers, and files with a pixel naming one past the last row.</summary>
    internal static long FilesOverLayers, PixelsOverLayers;

    [StructLayout(LayoutKind.Sequential)]
    private struct NativePltHeader
    {
        public int W, H, Layers;
        public byte Rle, Err;
        public long ErrDetail, ErrAvail;
    }

    [DllImport("cxrs")]
    private static extern long cxrs_plt_chain_bytes(int w, int h, int levels);
    [DllImport("cxrs")]
    private static extern int cxrs_plt_parse(byte* raw, nuint rawLen, NativePltHeader* header);
    [DllImport("cxrs")]
    private static extern byte cxrs_plt_unrle(byte* src, nuint srcLen, byte* dst, nuint dstLen, long* outA, long* outB);
    [DllImport("cxrs")]
    private static extern int cxrs_plt_layer_mask(byte* pairs, nuint len, byte* outMax);
    [DllImport("cxrs")]
    private static extern int cxrs_plt_build_mips(byte* chain, nuint len, int w, int h, int levels);
    [DllImport("cxrs")]
    private static extern uint cxrs_plt_resolve(byte* master, nuint masterLen, ushort* rows, nuint rowsLen, byte intensity, byte layer);

    /// <summary>The <c>[alloy]</c> clause, empty while the ten-layer block has cost nothing.</summary>
    internal static string Note()
        => FilesOverLayers + PixelsOverLayers == 0 ? ""
           : $"plt: {FilesOverLayers} file(s) declare more than {Layers} layers"
             + (PixelsOverLayers == 0 ? " (no pixel uses one)"
                                      : $", {PixelsOverLayers} with a pixel past layer {Layers - 1} -- CLAMPED");

    /// <summary>Bytes of an RG8 mip chain of <paramref name="levels"/> levels from <paramref name="w"/>x<paramref name="h"/>.</summary>
    internal static long ChainBytes(int w, int h, int levels) => cxrs_plt_chain_bytes(w, h, levels);

    /// <summary>Parse the header. False names why; nothing is allocated.</summary>
    internal static bool Parse(ReadOnlySpan<byte> raw, out int w, out int h, out int layers, out bool rle, out string? why)
    {
        NativePltHeader n = default;
        int ok;
        fixed (byte* p = raw) ok = cxrs_plt_parse(p, (nuint)raw.Length, &n);
        w = n.W; h = n.H; layers = n.Layers; rle = n.Rle != 0;
        if (ok != 0) { why = null; return true; }
        why = n.Err switch
        {
            1 => $"{n.ErrAvail} bytes, shorter than the 24-byte header",
            2 => "the first dword is not 'PLT '",
            3 => $"{w}x{h} is outside the engine's 1..{MaxSide}",
            4 => $"{layers} layers, outside the engine's 1..{MaxFileLayers}",
            5 => $"{n.ErrAvail} bytes of pairs for a {w}x{h} image, which needs {n.ErrDetail}",
            _ => "invalid PLT header",
        };
        return false;
    }

    /// <summary>The layers an (intensity, layer) pair stream uses, one bit each; a layer past <see cref="Layers"/> is ignored.</summary>
    internal static int LayerMask(ReadOnlySpan<byte> pairs)
    {
        fixed (byte* p = pairs) return cxrs_plt_layer_mask(p, (nuint)pairs.Length, null);
    }

    /// <summary>The file as an RG8 mip chain in one native buffer, levels packed base-first. Null with
    /// <paramref name="why"/> set on any refusal. The caller frees the buffer with <see cref="NativeMemory.Free"/>.</summary>
    internal static byte* Decode(ReadOnlySpan<byte> raw, out int w, out int h, out int levels, out string? why)
        => Decode(raw, out w, out h, out levels, out _, out why);

    /// <summary><see cref="Decode(ReadOnlySpan{byte}, out int, out int, out int, out string?)"/>, with the base
    /// level's <see cref="LayerMask"/>.</summary>
    internal static byte* Decode(ReadOnlySpan<byte> raw, out int w, out int h, out int levels, out int layerMask, out string? why)
    {
        levels = layerMask = 0;
        if (!Parse(raw, out w, out h, out int layers, out bool rle, out why)) return null;
        if (layers > Layers) FilesOverLayers++;
        levels = TexRegistry.Levels(w, h);
        long bytes = ChainBytes(w, h, levels);
        long want = (long)w * h * BytesPerPixel;
        if (bytes <= 0 || want <= 0 || want > bytes)
        {
            why = "invalid PLT mip chain dimensions";
            return null;
        }
        if (rle && !ValidateRleStream(raw[HeaderBytes..], want, out why))
            return null;
        byte* dst = (byte*)NativeMemory.Alloc((nuint)bytes);
        if (rle)
        {
            long a = 0, b = 0;
            byte err;
            ReadOnlySpan<byte> body = raw[HeaderBytes..];
            fixed (byte* sp = body) err = cxrs_plt_unrle(sp, (nuint)body.Length, dst, (nuint)want, &a, &b);
            if (err != 0)
            {
                why = UnrleError(err, a, b);
                NativeMemory.Free(dst);
                return null;
            }
        }
        else
        {
            ReadOnlySpan<byte> body = raw.Slice(HeaderBytes, (int)want);
            fixed (byte* sp = body) Buffer.MemoryCopy(sp, dst, bytes, want);
        }
        byte top = 0;
        layerMask = cxrs_plt_layer_mask(dst, (nuint)want, &top);
        if (top >= Layers) PixelsOverLayers++;
        if (cxrs_plt_build_mips(dst, (nuint)bytes, w, h, levels) == 0)
        {
            why = "PLT mip chain build failed";
            NativeMemory.Free(dst);
            return null;
        }
        return dst;
    }

    /// <summary>Zero-allocation pre-validation of an RLE PLT stream so malformed headers cannot trigger a full
    /// multi-level mip-chain allocation before failing.</summary>
    private static bool ValidateRleStream(ReadOnlySpan<byte> src, long want, out string? why)
    {
        int p = 0;
        long produced = 0;
        while (produced < want)
        {
            if (p >= src.Length) { why = UnrleError(6, produced, want); return false; }
            byte ctl = src[p++];
            long remain = want - produced;
            int rawCount = (ctl & 0x7f) + 1;   // not-an-offset: RLE packet count mask
            int count = rawCount < remain ? rawCount : (int)remain;
            if ((ctl & 0x80) != 0)   // not-an-offset: RLE repeat packet flag
            {
                if (p >= src.Length) { why = UnrleError(7, produced, want); return false; }
                p++;
            }
            else
            {
                if (count > src.Length - p) { why = UnrleError(8, count, want); return false; }
                p += count;
            }
            produced += count;
        }
        why = null;
        return true;
    }

    /// <summary><c>CResPLT::ReadRLEPLT</c>, byte for byte: control byte with low 7 bits as <c>count - 1</c>
    /// and top bit selecting repeat vs literal bytes.</summary>
    internal static bool Unrle(ReadOnlySpan<byte> src, Span<byte> dst, out string? why)
    {
        long a = 0, b = 0;
        byte err;
        fixed (byte* sp = src, dp = dst) err = cxrs_plt_unrle(sp, (nuint)src.Length, dp, (nuint)dst.Length, &a, &b);
        if (err == 0) { why = null; return true; }
        why = UnrleError(err, a, b);
        return false;
    }

    private static string UnrleError(byte err, long a, long b) => err switch
    {
        6 => $"the RLE stream ends after {a} of {b} bytes",
        7 => "the RLE stream ends on a run byte",
        8 => $"an RLE literal run of {a} overruns the stream",
        _ => "invalid PLT RLE stream",
    };

    /// <summary>The PLT mip chain, built once at load: majority layer of the four children, mean intensity over those carrying it.</summary>
    internal static void BuildMips(byte* chain, int w, int h, int levels)
        => cxrs_plt_build_mips(chain, (nuint)ChainBytes(w, h, levels), w, h, levels);

    /// <summary>The shader's resolve on the CPU: RGBA8 packed little-endian, matching <c>RasterReader.DecodePlt</c>.</summary>
    internal static uint Resolve(ReadOnlySpan<byte> master, ReadOnlySpan<ushort> rows, byte intensity, byte layer)
    {
        fixed (byte* mp = master)
        fixed (ushort* rp = rows)
            return cxrs_plt_resolve(mp, (nuint)master.Length, rp, (nuint)rows.Length, intensity, layer);
    }
}
