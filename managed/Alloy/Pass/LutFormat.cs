using System;
using System.Collections.Generic;
using System.Globalization;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Seam;
using CX.Framework;

namespace CX.Alloy;

/// <summary>One RGBA16F texel in a 3D LUT texture, named fields rather than flat lane indices.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct LutTexel
{
    public Half R, G, B, A;
}

/// <summary>One 24-bit RGB pixel decoded by <see cref="RasterReader.DecodeTga"/>.</summary>
[StructLayout(LayoutKind.Sequential, Pack = 1)]
internal struct LutRgb24
{
    public byte R, G, B;
}

/// <summary>One 32-bit RGBA pixel decoded by <see cref="RasterReader.DecodeTga"/>.</summary>
[StructLayout(LayoutKind.Sequential, Pack = 1)]
internal struct LutRgba32
{
    public byte R, G, B, A;
}

/// <summary>A decoded 3D color LUT ready for Vulkan <c>Tex3D</c> (<c>Rgba16F</c>) upload.</summary>
internal sealed class LutCube
{
    public required string ResRef { get; init; }
    public required string Source { get; init; }
    public required int Size { get; init; }
    public required Vector3 DomainMin { get; init; }
    public required Vector3 DomainMax { get; init; }
    public required LutTexel[] Texels { get; init; }

    /// <summary>UV scale mapping input color into the half-texel-inset <c>[0.5/N, 1 - 0.5/N]</c> sample range
    /// over <see cref="DomainMin"/>..<see cref="DomainMax"/>.</summary>
    public Vector3 Scale
    {
        get
        {
            if (Size < 2) return Vector3.Zero;
            float span = (Size - 1f) / Size;
            Vector3 dom = DomainMax - DomainMin;
            float dx = float.IsFinite(dom.X) && dom.X >= 1e-6f ? span / dom.X : 0f;
            float dy = float.IsFinite(dom.Y) && dom.Y >= 1e-6f ? span / dom.Y : 0f;
            float dz = float.IsFinite(dom.Z) && dom.Z >= 1e-6f ? span / dom.Z : 0f;
            return new Vector3(dx, dy, dz);
        }
    }

    /// <summary>UV bias paired with <see cref="Scale"/> so <c>c * Scale + Bias</c> maps <see cref="DomainMin"/> to
    /// <c>0.5/N</c> and <see cref="DomainMax"/> to <c>1 - 0.5/N</c>.</summary>
    public Vector3 Bias
    {
        get
        {
            if (Size < 2) return Vector3.Zero;
            float half = 0.5f / Size;
            Vector3 s = Scale;
            return new Vector3(half - DomainMin.X * s.X, half - DomainMin.Y * s.Y, half - DomainMin.Z * s.Z);
        }
    }
}

/// <summary>One per-area LUT rule from <c>lut.area.&lt;area&gt;</c> policy or <c>cx_lut.2da</c>.
/// An empty <see cref="ResRef"/> explicitly selects no LUT for that area (suppressing global/wildcard defaults).</summary>
internal readonly record struct LutAreaRule(string ResRef, float? Strength, float? Fade);

/// <summary>Pure decoders and validators for 3D color LUT assets: Adobe/Iridas <c>.cube</c> text (<c>.txt</c>),
/// lossless <c>.tga</c> 2D horizontal strips (<c>N²×N</c>) and Hald CLUT squares (<c>L³×L³</c>), and
/// <c>cx_lut.2da</c> per-area mapping tables.</summary>
internal static class LutFormat
{
    /// <summary>Supported 3D cube side bounds for <c>.cube</c> text LUTs (covers 16, 17, 32, 33, 64, 65).</summary>
    internal const int MinCubeSize = 2, MaxCubeSize = 65;

    /// <summary>Supported 3D cube side ceiling for <c>.tga</c> strips (<c>4096×64</c>) and Hald CLUTs (<c>512×512</c>).</summary>
    internal const int MaxTgaCubeSize = 64;

    /// <summary>Maximum raw asset byte size accepted for a single LUT file (16 MiB).</summary>
    internal const int MaxFileBytes = 16 * 1024 * 1024;

    /// <summary>Sentinel value explicitly disabling LUT grading (stops fallback to global or 2DA defaults).</summary>
    internal const string NoneToken = "none";

    private const byte TgaTopOriginBit = 0x20, TgaRightOriginBit = 0x10;   // not-an-offset: TGA descriptor origin flags

    /// <summary>Validate and normalize a NWN resref (1..16 ASCII letters, digits, or <c>_</c>). Returns empty string if invalid.</summary>
    internal static string SanitizeResRef(string? raw)
        => RustHost.P18PassLightLutSanitizeResRef(raw) ?? "";

    /// <summary>True when <paramref name="raw"/> explicitly requests no LUT (<c>""</c> or <c>"none"</c>).</summary>
    internal static bool IsNone(string? raw)
        => string.IsNullOrWhiteSpace(raw) || RustHost.P18PassLightLutIsNone(raw);

    /// <summary>Parse an Adobe/Iridas <c>.cube</c> 3D LUT from UTF-8/ASCII bytes (shipped as a <c>.txt</c> resource).</summary>
    internal static bool TryParseCube(string resref, ReadOnlySpan<byte> utf8, out LutCube? cube, out string why)
    {
        cube = null;
        RustLutCubeHeaderOut hdr = RustHost.P18PassLightLutParseCubeHeader(utf8);
        if (hdr.Err != 0)
        {
            why = DescribeCubeError(in hdr);
            return false;
        }
        int floatsLen = RustHost.P18PassLightLutCubeFloatCount(hdr.Size);
        if (floatsLen <= 0 || hdr.EntryCount * 3 != floatsLen)
        {
            why = $"invalid cube size {hdr.Size}";
            return false;
        }
        float[] rgb = new float[floatsLen];
        hdr = RustHost.P18PassLightLutParseCube(utf8, rgb);
        if (hdr.Err != 0)
        {
            why = DescribeCubeError(in hdr);
            return false;
        }
        var texels = new LutTexel[hdr.EntryCount];
        Half one = (Half)1f;
        for (int i = 0; i < hdr.EntryCount; i++)
        {
            int o = i * 3;
            texels[i] = new LutTexel { R = (Half)rgb[o], G = (Half)rgb[o + 1], B = (Half)rgb[o + 2], A = one };
        }
        why = "";
        cube = new LutCube
        {
            ResRef = resref,
            Source = "cube",
            Size = hdr.Size,
            DomainMin = new Vector3(hdr.DomMinX, hdr.DomMinY, hdr.DomMinZ),
            DomainMax = new Vector3(hdr.DomMaxX, hdr.DomMaxY, hdr.DomMaxZ),
            Texels = texels,
        };
        return true;
    }

    private static string DescribeCubeError(in RustLutCubeHeaderOut h) => h.Err switch
    {
        1 => "empty file",
        2 => $"exceeds {MaxFileBytes} byte limit",
        3 => "1D .cube LUTs are not supported; export a 3D LUT (LUT_3D_SIZE)",
        4 => $"duplicate LUT_3D_SIZE on line {h.ErrLine}",
        5 => $"LUT_3D_SIZE must be {MinCubeSize}..{MaxCubeSize} (line {h.ErrLine})",
        6 => $"malformed domain directive on line {h.ErrLine}",
        7 => $"unrecognized directive on line {h.ErrLine}",
        8 => $"RGB entry on line {h.ErrLine} before LUT_3D_SIZE",
        9 => $"too many RGB entries on line {h.ErrLine}",
        10 => $"malformed RGB triple on line {h.ErrLine}",
        11 => "missing LUT_3D_SIZE",
        12 => $"truncated .cube data for size {h.Size} (found {h.EntryCount} entries)",
        13 => "DOMAIN_MAX must be strictly greater than DOMAIN_MIN on all channels",
        _ => "invalid .cube LUT",
    };

    /// <summary>Parse a lossless 24-bit or 32-bit TGA as either a 2D horizontal LUT strip (<c>N²×N</c>,
    /// e.g. <c>256×16</c>, <c>1024×32</c>) or a Hald CLUT square (<c>L³×L³</c>, e.g. <c>64×64</c>, <c>512×512</c>).</summary>
    internal static bool TryParseTga(string resref, ReadOnlySpan<byte> raw, out LutCube? cube, out string why)
    {
        cube = null;
        if (raw.Length < 18) { why = "TGA shorter than 18-byte header"; return false; }
        if (raw.Length > MaxFileBytes) { why = $"TGA exceeds {MaxFileBytes} byte limit"; return false; }

        if (RasterReader.ParseTga(raw, out RasterReader.Tga t, out string? parseWhy) != RasterReader.Verdict.Pixels)
        {
            why = parseWhy ?? "invalid TGA";
            return false;
        }
        if (t.Px is not (3 or 4))
        {
            why = $"LUT TGA must be 24-bit or 32-bit RGB(A), got {t.Px * 8}-bit";
            return false;
        }

        bool isStrip = RustHost.P18PassLightLutTgaIsStrip(t.W, t.H);
        int haldN = !isStrip ? HaldCubeSize(t.W, t.H) : 0;
        if (!isStrip && haldN == 0)
        {
            why = $"TGA dimensions {t.W}x{t.H} are neither an N²xN strip (2..{MaxTgaCubeSize}) nor a Hald CLUT square (64x64, 512x512, ...)";
            return false;
        }

        byte[] decoded = new byte[t.Bytes];
        if (!RasterReader.DecodeTga(raw, in t, decoded))
        {
            why = "TGA pixel decode failed";
            return false;
        }

        byte descriptor = raw[17];
        bool topDown = (descriptor & TgaTopOriginBit) != 0;
        bool rightToLeft = (descriptor & TgaRightOriginBit) != 0;

        int n = isStrip ? t.H : haldN;
        int texelCount = RustHost.P18PassLightLutCubeTexelCount(n);
        if (texelCount <= 0) { why = $"invalid LUT cube size {n}"; return false; }
        var texels = new LutTexel[texelCount];
        Half one = (Half)1f;
        const float inv255 = 1f / 255f;

        if (t.Px == 3)
        {
            ReadOnlySpan<LutRgb24> px = MemoryMarshal.Cast<byte, LutRgb24>(decoded);
            if (isStrip)
                FillStrip24(px, t.W, t.H, n, topDown, rightToLeft, inv255, one, texels);
            else
                FillHald24(px, t.W, t.H, topDown, rightToLeft, inv255, one, texels);
        }
        else
        {
            ReadOnlySpan<LutRgba32> px = MemoryMarshal.Cast<byte, LutRgba32>(decoded);
            if (isStrip)
                FillStrip32(px, t.W, t.H, n, topDown, rightToLeft, inv255, one, texels);
            else
                FillHald32(px, t.W, t.H, topDown, rightToLeft, inv255, one, texels);
        }

        why = "";
        cube = new LutCube
        {
            ResRef = resref,
            Source = isStrip ? "tga-strip" : "tga-hald",
            Size = n,
            DomainMin = Vector3.Zero,
            DomainMax = Vector3.One,
            Texels = texels,
        };
        return true;
    }

    /// <summary>Parse a <c>cx_lut.2da</c> text table into per-area rules and an optional <c>*</c> wildcard default.</summary>
    internal static (Dictionary<string, LutAreaRule> Areas, LutAreaRule? Wildcard) ParseTable2da(string text)
    {
        var areas = new Dictionary<string, LutAreaRule>(StringComparer.OrdinalIgnoreCase);
        LutAreaRule? wildcard = null;
        List<(int Row, string[] Values)> rows = CreaturePrefetch.Parse2da(text, ["Area", "Lut", "Strength", "Fade"]);
        foreach ((_, string[] vals) in rows)
        {
            string rawArea = vals[0].Trim();
            if (rawArea.Length == 0) continue;

            string rawLut = vals[1].Trim();
            string lutResRef;
            if (IsNone(rawLut)) lutResRef = "";
            else
            {
                lutResRef = SanitizeResRef(rawLut);
                if (lutResRef.Length == 0) continue;
            }

            float? strength = TryParseClampedFloat(vals[2], 0f, 1f);
            float? fade = TryParseClampedFloat(vals[3], 0f, 10f);
            var rule = new LutAreaRule(lutResRef, strength, fade);

            if (rawArea == "*") wildcard = rule;
            else
            {
                string areaKey = SanitizeResRef(rawArea);
                if (areaKey.Length > 0) areas[areaKey] = rule;
            }
        }
        return (areas, wildcard);
    }

    private static float? TryParseClampedFloat(string s, float lo, float hi)
        => !string.IsNullOrWhiteSpace(s)
           && float.TryParse(s.Trim(), NumberStyles.Float, CultureInfo.InvariantCulture, out float f)
           && float.IsFinite(f)
            ? Math.Clamp(f, lo, hi)
            : null;

    /// <summary>Cube side <c>N = L²</c> for a Hald CLUT square of side <c>L³</c> (<c>L in 2..8</c>); 0 otherwise.</summary>
    internal static int HaldCubeSize(int w, int h) => RustHost.P18PassLightLutHaldCubeSize(w, h);

    private static void FillStrip24(ReadOnlySpan<LutRgb24> px, int w, int h, int n, bool topDown, bool rtl,
                                    float inv255, Half one, LutTexel[] dst)
    {
        for (int b = 0; b < n; b++)
        {
            int bBase = b * n * n;
            int xOff = b * n;
            for (int g = 0; g < n; g++)
            {
                int srcRow = (topDown ? g : h - 1 - g) * w;
                int rowOut = bBase + g * n;
                for (int r = 0; r < n; r++)
                {
                    int x = xOff + r;
                    int sx = rtl ? w - 1 - x : x;
                    LutRgb24 p = px[srcRow + sx];
                    dst[rowOut + r] = new LutTexel { R = (Half)(p.R * inv255), G = (Half)(p.G * inv255), B = (Half)(p.B * inv255), A = one };
                }
            }
        }
    }

    private static void FillStrip32(ReadOnlySpan<LutRgba32> px, int w, int h, int n, bool topDown, bool rtl,
                                    float inv255, Half one, LutTexel[] dst)
    {
        for (int b = 0; b < n; b++)
        {
            int bBase = b * n * n;
            int xOff = b * n;
            for (int g = 0; g < n; g++)
            {
                int srcRow = (topDown ? g : h - 1 - g) * w;
                int rowOut = bBase + g * n;
                for (int r = 0; r < n; r++)
                {
                    int x = xOff + r;
                    int sx = rtl ? w - 1 - x : x;
                    LutRgba32 p = px[srcRow + sx];
                    dst[rowOut + r] = new LutTexel { R = (Half)(p.R * inv255), G = (Half)(p.G * inv255), B = (Half)(p.B * inv255), A = one };
                }
            }
        }
    }

    private static void FillHald24(ReadOnlySpan<LutRgb24> px, int w, int h, bool topDown, bool rtl,
                                   float inv255, Half one, LutTexel[] dst)
    {
        int idx = 0;
        for (int y = 0; y < h; y++)
        {
            int srcRow = (topDown ? y : h - 1 - y) * w;
            for (int x = 0; x < w; x++)
            {
                int sx = rtl ? w - 1 - x : x;
                LutRgb24 p = px[srcRow + sx];
                dst[idx++] = new LutTexel { R = (Half)(p.R * inv255), G = (Half)(p.G * inv255), B = (Half)(p.B * inv255), A = one };
            }
        }
    }

    private static void FillHald32(ReadOnlySpan<LutRgba32> px, int w, int h, bool topDown, bool rtl,
                                   float inv255, Half one, LutTexel[] dst)
    {
        int idx = 0;
        for (int y = 0; y < h; y++)
        {
            int srcRow = (topDown ? y : h - 1 - y) * w;
            for (int x = 0; x < w; x++)
            {
                int sx = rtl ? w - 1 - x : x;
                LutRgba32 p = px[srcRow + sx];
                dst[idx++] = new LutTexel { R = (Half)(p.R * inv255), G = (Half)(p.G * inv255), B = (Half)(p.B * inv255), A = one };
            }
        }
    }

}
