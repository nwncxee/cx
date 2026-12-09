using System;
using System.Collections.Generic;
using System.Globalization;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Seam;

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
            float span = (Size - 1f) / Size;
            Vector3 dom = DomainMax - DomainMin;
            return new Vector3(span / dom.X, span / dom.Y, span / dom.Z);
        }
    }

    /// <summary>UV bias paired with <see cref="Scale"/> so <c>c * Scale + Bias</c> maps <see cref="DomainMin"/> to
    /// <c>0.5/N</c> and <see cref="DomainMax"/> to <c>1 - 0.5/N</c>.</summary>
    public Vector3 Bias
    {
        get
        {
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
    {
        if (string.IsNullOrWhiteSpace(raw)) return "";
        string s = raw.Trim().ToLowerInvariant();
        if (s.Length == 0 || s.Length > ShaderResource.ResRefBytes) return "";
        for (int i = 0; i < s.Length; i++)
        {
            char c = s[i];
            if (!((c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_'))
                return "";
        }
        return s;
    }

    /// <summary>True when <paramref name="raw"/> explicitly requests no LUT (<c>""</c> or <c>"none"</c>).</summary>
    internal static bool IsNone(string? raw)
        => string.IsNullOrWhiteSpace(raw) || raw.Trim().Equals(NoneToken, StringComparison.OrdinalIgnoreCase);

    /// <summary>Parse an Adobe/Iridas <c>.cube</c> 3D LUT from UTF-8/ASCII bytes (shipped as a <c>.txt</c> resource).</summary>
    internal static bool TryParseCube(string resref, ReadOnlySpan<byte> utf8, out LutCube? cube, out string why)
    {
        cube = null;
        if (utf8.IsEmpty) { why = "empty file"; return false; }
        if (utf8.Length > MaxFileBytes) { why = $"exceeds {MaxFileBytes} byte limit"; return false; }

        // Strip UTF-8 BOM if present.
        if (utf8.Length >= 3 && utf8[0] == 0xEF && utf8[1] == 0xBB && utf8[2] == 0xBF)   // not-an-offset: UTF-8 BOM bytes
            utf8 = utf8[3..];

        string text = Encoding.UTF8.GetString(utf8);
        int size = 0;
        Vector3 domMin = Vector3.Zero, domMax = Vector3.One;
        LutTexel[]? texels = null;
        int count = 0;
        Half one = (Half)1f;

        int pos = 0;
        int lineNo = 0;
        while (pos < text.Length)
        {
            int nl = text.IndexOf('\n', pos);
            ReadOnlySpan<char> line = nl < 0 ? text.AsSpan(pos) : text.AsSpan(pos, nl - pos);
            pos = nl < 0 ? text.Length : nl + 1;
            lineNo++;

            if (line.Length > 0 && line[^1] == '\r') line = line[..^1];
            int hash = line.IndexOf('#');
            if (hash >= 0) line = line[..hash];
            line = line.Trim();
            if (line.IsEmpty) continue;

            char first = line[0];
            if ((first >= 'A' && first <= 'Z') || (first >= 'a' && first <= 'z'))
            {
                int sp = FirstSpace(line);
                ReadOnlySpan<char> kw = sp < 0 ? line : line[..sp];
                ReadOnlySpan<char> rest = sp < 0 ? ReadOnlySpan<char>.Empty : line[(sp + 1)..].Trim();

                if (kw.Equals("TITLE", StringComparison.OrdinalIgnoreCase)) continue;
                if (kw.Equals("LUT_1D_SIZE", StringComparison.OrdinalIgnoreCase))
                {
                    why = "1D .cube LUTs are not supported; export a 3D LUT (LUT_3D_SIZE)";
                    return false;
                }
                if (kw.Equals("LUT_3D_SIZE", StringComparison.OrdinalIgnoreCase))
                {
                    if (size != 0) { why = $"duplicate LUT_3D_SIZE on line {lineNo}"; return false; }
                    if (!int.TryParse(rest, NumberStyles.Integer, CultureInfo.InvariantCulture, out size)
                        || size < MinCubeSize || size > MaxCubeSize)
                    {
                        why = $"LUT_3D_SIZE must be {MinCubeSize}..{MaxCubeSize} (line {lineNo})";
                        return false;
                    }
                    texels = new LutTexel[size * size * size];
                    continue;
                }
                if (kw.Equals("DOMAIN_MIN", StringComparison.OrdinalIgnoreCase))
                {
                    if (!TryParseTriple(rest, out domMin))
                    { why = $"malformed DOMAIN_MIN on line {lineNo}"; return false; }
                    continue;
                }
                if (kw.Equals("DOMAIN_MAX", StringComparison.OrdinalIgnoreCase))
                {
                    if (!TryParseTriple(rest, out domMax))
                    { why = $"malformed DOMAIN_MAX on line {lineNo}"; return false; }
                    continue;
                }
                if (kw.Equals("LUT_3D_INPUT_RANGE", StringComparison.OrdinalIgnoreCase))
                {
                    if (TryParsePair(rest, out float lo, out float hi))
                    { domMin = new Vector3(lo); domMax = new Vector3(hi); continue; }
                    why = $"malformed LUT_3D_INPUT_RANGE on line {lineNo}";
                    return false;
                }
                // Unknown metadata keywords (e.g. LUT_IN_VIDEO_RANGE) before data are ignored only if recognized;
                // reject unrecognized garbage so non-LUT .txt files fail cleanly.
                why = $"unrecognized directive '{kw.ToString()}' on line {lineNo}";
                return false;
            }

            if (texels == null)
            {
                why = $"RGB entry on line {lineNo} before LUT_3D_SIZE";
                return false;
            }
            if (count >= texels.Length)
            {
                why = $"more than {texels.Length} RGB entries (line {lineNo})";
                return false;
            }
            if (!TryParseTriple(line, out Vector3 rgb))
            {
                why = $"malformed RGB triple on line {lineNo}";
                return false;
            }
            texels[count++] = new LutTexel { R = (Half)rgb.X, G = (Half)rgb.Y, B = (Half)rgb.Z, A = one };
        }

        if (size == 0 || texels == null) { why = "missing LUT_3D_SIZE"; return false; }
        if (count != texels.Length) { why = $"expected {texels.Length} RGB entries for size {size}, found {count}"; return false; }
        if (!(domMax.X > domMin.X && domMax.Y > domMin.Y && domMax.Z > domMin.Z))
        { why = "DOMAIN_MAX must be strictly greater than DOMAIN_MIN on all channels"; return false; }

        why = "";
        cube = new LutCube
        {
            ResRef = resref,
            Source = "cube",
            Size = size,
            DomainMin = domMin,
            DomainMax = domMax,
            Texels = texels,
        };
        return true;
    }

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

        bool isStrip = t.H >= MinCubeSize && t.H <= MaxTgaCubeSize && t.W == t.H * t.H;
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
        var texels = new LutTexel[n * n * n];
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
    internal static int HaldCubeSize(int w, int h)
    {
        if (w != h) return 0;
        for (int l = 2; l <= 8; l++)
            if (l * l * l == w) return l * l;
        return 0;
    }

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

    private static int FirstSpace(ReadOnlySpan<char> s)
    {
        for (int i = 0; i < s.Length; i++)
            if (char.IsWhiteSpace(s[i])) return i;
        return -1;
    }

    private static bool TryParseTriple(ReadOnlySpan<char> s, out Vector3 v)
    {
        v = default;
        if (!NextFloat(ref s, out float x) || !NextFloat(ref s, out float y) || !NextFloat(ref s, out float z))
            return false;
        if (!s.Trim().IsEmpty) return false;
        v = new Vector3(x, y, z);
        return true;
    }

    private static bool TryParsePair(ReadOnlySpan<char> s, out float a, out float b)
    {
        a = b = 0f;
        if (!NextFloat(ref s, out a) || !NextFloat(ref s, out b)) return false;
        return s.Trim().IsEmpty;
    }

    private static bool NextFloat(ref ReadOnlySpan<char> s, out float value)
    {
        value = 0f;
        s = s.TrimStart();
        if (s.IsEmpty) return false;
        int end = FirstSpace(s);
        ReadOnlySpan<char> tok = end < 0 ? s : s[..end];
        s = end < 0 ? ReadOnlySpan<char>.Empty : s[end..];
        return float.TryParse(tok, NumberStyles.Float, CultureInfo.InvariantCulture, out value) && float.IsFinite(value);
    }
}
