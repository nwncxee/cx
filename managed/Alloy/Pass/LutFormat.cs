using System;
using System.Collections.Generic;
using System.Globalization;
using CX.Alloy.Seam;
using CX.Framework;

namespace CX.Alloy;

/// <summary>A 3D color LUT decoded and kept by Rust (<c>cx_alloy::lut</c>), which uploads it as a <c>Tex3D</c>
/// (<c>Rgba16F</c>) volume when a frame first wants it.</summary>
internal sealed class LutCube
{
    public required string ResRef { get; init; }
    public required string Source { get; init; }
    public required int Size { get; init; }
    /// <summary>The cube's id for <see cref="RustAlloyLutFrame.Want"/>.</summary>
    public required uint Id { get; init; }
}

/// <summary>One per-area LUT rule from <c>lut.area.&lt;area&gt;</c> policy or <c>cx_lut.2da</c>.
/// An empty <see cref="ResRef"/> explicitly selects no LUT for that area (suppressing global/wildcard defaults).</summary>
internal readonly record struct LutAreaRule(string ResRef, float? Strength, float? Fade);

/// <summary>Decoders (Rust's) and validators for 3D color LUT assets: Adobe/Iridas <c>.cube</c> text (<c>.txt</c>),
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

    /// <summary>Validate and normalize a NWN resref (1..16 ASCII letters, digits, or <c>_</c>). Returns empty string if invalid.</summary>
    internal static string SanitizeResRef(string? raw)
        => RustHost.P18PassLightLutSanitizeResRef(raw) ?? "";

    /// <summary>True when <paramref name="raw"/> explicitly requests no LUT (<c>""</c> or <c>"none"</c>).</summary>
    internal static bool IsNone(string? raw)
        => string.IsNullOrWhiteSpace(raw) || RustHost.P18PassLightLutIsNone(raw);

    /// <summary>Decode an Adobe/Iridas <c>.cube</c> 3D LUT (UTF-8/ASCII, shipped as a <c>.txt</c> resource) or a lossless
    /// 24-bit or 32-bit TGA, either a 2D horizontal strip (<c>N²×N</c>, e.g. <c>256×16</c>, <c>1024×32</c>) or a Hald CLUT
    /// square (<c>L³×L³</c>, e.g. <c>64×64</c>, <c>512×512</c>), into a cube Rust keeps. Game thread, cold.</summary>
    internal static bool TryLoad(string resref, ReadOnlySpan<byte> raw, bool tga, out LutCube? cube, out string why)
    {
        RustAlloyLutLoadOut o = RustHost.AlloyLutLoad(resref, raw, tga ? RustHost.LutKindTga : RustHost.LutKindCube);
        if (o.Id == 0)
        {
            cube = null;
            why = tga ? DescribeTgaError(in o, raw) : DescribeCubeError(in o);
            return false;
        }
        why = "";
        cube = new LutCube
        {
            ResRef = resref,
            Source = o.Source switch { RustHost.LutSrcStrip => "tga-strip", RustHost.LutSrcHald => "tga-hald", _ => "cube" },
            Size = o.Size,
            Id = o.Id,
        };
        return true;
    }

    private static string DescribeCubeError(in RustAlloyLutLoadOut h) => h.Err switch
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
        12 => $"truncated .cube data for size {h.Size} (found {h.ErrLine} entries)",
        13 => "DOMAIN_MAX must be strictly greater than DOMAIN_MIN on all channels",
        _ => "invalid .cube LUT",
    };

    private static string DescribeTgaError(in RustAlloyLutLoadOut h, ReadOnlySpan<byte> raw) => h.Err switch
    {
        RustHost.LutErrTgaShort => "TGA shorter than 18-byte header",
        RustHost.LutErrTooLarge => $"TGA exceeds {MaxFileBytes} byte limit",
        // the reader's own wording for what it refused
        RustHost.LutErrTgaInvalid => RasterReader.ParseTga(raw, out _, out string? parseWhy) != RasterReader.Verdict.Pixels
            ? parseWhy ?? "invalid TGA" : "invalid TGA",
        RustHost.LutErrTgaBpp => $"LUT TGA must be 24-bit or 32-bit RGB(A), got {h.Bits}-bit",
        RustHost.LutErrTgaDims => $"TGA dimensions {h.W}x{h.H} are neither an N²xN strip (2..{MaxTgaCubeSize}) nor a Hald CLUT square (64x64, 512x512, ...)",
        RustHost.LutErrTgaDecode => "TGA pixel decode failed",
        _ => "invalid TGA LUT",
    };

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
}
