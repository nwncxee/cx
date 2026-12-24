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
    private static extern int cxrs_plt_parse(byte* raw, nuint rawLen, NativePltHeader* header);
    [DllImport("cxrs")]
    private static extern void cxrs_plt_why(NativePltHeader* header, TexDecode.Line* why);
    [DllImport("cxrs")]
    private static extern void cxrs_plt_unrle_why(byte err, long a, long b, TexDecode.Line* why);
    [DllImport("cxrs")]
    private static extern byte cxrs_plt_unrle(byte* src, nuint srcLen, byte* dst, nuint dstLen, long* outA, long* outB);
    [DllImport("cxrs")]
    private static extern int cxrs_plt_layer_mask(byte* pairs, nuint len, byte* outMax);
    [DllImport("cxrs")]
    private static extern uint cxrs_plt_resolve(byte* master, nuint masterLen, ushort* rows, nuint rowsLen, byte intensity, byte layer);

    /// <summary>The <c>[alloy]</c> clause, empty while the ten-layer block has cost nothing.</summary>
    internal static string Note()
        => FilesOverLayers + PixelsOverLayers == 0 ? ""
           : $"plt: {FilesOverLayers} file(s) declare more than {Layers} layers"
             + (PixelsOverLayers == 0 ? " (no pixel uses one)"
                                      : $", {PixelsOverLayers} with a pixel past layer {Layers - 1} -- CLAMPED");

    /// <summary>Parse the header. False names why; nothing is allocated.</summary>
    internal static bool Parse(ReadOnlySpan<byte> raw, out int w, out int h, out int layers, out bool rle, out string? why)
    {
        NativePltHeader n = default;
        int ok;
        fixed (byte* p = raw) ok = cxrs_plt_parse(p, (nuint)raw.Length, &n);
        w = n.W; h = n.H; layers = n.Layers; rle = n.Rle != 0;
        if (ok != 0) { why = null; return true; }
        TexDecode.Line said;
        cxrs_plt_why(&n, &said);
        why = said.ToString();
        return false;
    }

    /// <summary>The layers an (intensity, layer) pair stream uses, one bit each; a layer past <see cref="Layers"/> is ignored.</summary>
    internal static int LayerMask(ReadOnlySpan<byte> pairs)
    {
        fixed (byte* p = pairs) return cxrs_plt_layer_mask(p, (nuint)pairs.Length, null);
    }

    /// <summary>The file as an RG8 mip chain in one buffer, levels packed base-first. False with <paramref name="why"/> set on
    /// any refusal. The caller gives the bytes back to <see cref="TexDecode.Free"/>.</summary>
    internal static bool Decode(ReadOnlySpan<byte> raw, out TexDecode.Picture p, out string? why)
    {
        bool made = TexDecode.Run(raw, "", TexDecode.Ask.Plt, 1, 1, out p);
        Count(in p);
        why = made ? null : p.Why.ToString();
        return made;
    }

    /// <summary>Note what a decode said of the file's layers.</summary>
    internal static void Count(in TexDecode.Picture p)
    {
        if (p.Has(TexDecode.Is.OverLayers)) System.Threading.Interlocked.Increment(ref FilesOverLayers);
        if (p.Has(TexDecode.Is.StrayPixels)) System.Threading.Interlocked.Increment(ref PixelsOverLayers);
    }

    /// <summary><c>CResPLT::ReadRLEPLT</c>, byte for byte: control byte with low 7 bits as <c>count - 1</c>
    /// and top bit selecting repeat vs literal bytes.</summary>
    internal static bool Unrle(ReadOnlySpan<byte> src, Span<byte> dst, out string? why)
    {
        long a = 0, b = 0;
        byte err;
        fixed (byte* sp = src, dp = dst) err = cxrs_plt_unrle(sp, (nuint)src.Length, dp, (nuint)dst.Length, &a, &b);
        if (err == 0) { why = null; return true; }
        TexDecode.Line said;
        cxrs_plt_unrle_why(err, a, b, &said);
        why = said.ToString();
        return false;
    }

    /// <summary>The shader's resolve on the CPU: RGBA8 packed little-endian, matching <c>RasterReader.DecodePlt</c>.</summary>
    internal static uint Resolve(ReadOnlySpan<byte> master, ReadOnlySpan<ushort> rows, byte intensity, byte layer)
    {
        fixed (byte* mp = master)
        fixed (ushort* rp = rows)
            return cxrs_plt_resolve(mp, (nuint)master.Length, rp, (nuint)rows.Length, intensity, layer);
    }
}
