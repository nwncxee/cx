using System;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>
/// The one parser for a colour written as text: <c>#RRGGBB</c> (opaque) or <c>#RRGGBBAA</c>, as 0xRRGGBBAA. Every server colour
/// that takes the hex form reads it here.
/// </summary>
internal static unsafe class HexColour
{
    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hex_colour_parse(byte* ptr, nuint len, uint* outRgba);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_hex_colour_channels(uint rgba, float* outRgba);

    /// <summary>True, and <paramref name="rgba"/> set, for exactly <c>#</c> and six or eight hex digits (either case). Anything else is false.</summary>
    public static bool TryParse(string? s, out uint rgba)
    {
        rgba = 0;
        if (s is null) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(s);
        uint val = 0;
        fixed (byte* p = bytes)
        {
            if (cxrs_hex_colour_parse(p, (nuint)bytes.Length, &val) == 0) return false;
        }
        rgba = val;
        return true;
    }

    /// <summary>The channels of <paramref name="rgba"/> as 0-1 floats, red first and alpha last, into the first four of <paramref name="into"/>.</summary>
    public static void Channels(uint rgba, Span<float> into)
    {
        fixed (float* p = into) cxrs_hex_colour_channels(rgba, p);
    }

    /// <summary>The value of the hex digit <paramref name="c"/>, either case, or -1.</summary>
    internal static int Digit(char c) => c switch
    {
        >= '0' and <= '9' => c - '0',
        >= 'a' and <= 'f' => c - 'a' + 10,
        >= 'A' and <= 'F' => c - 'A' + 10,
        _ => -1,
    };

    /// <summary>Oracle: hand-written colours and refusals, none computed from the parser.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        check.Expect(TryParse("#112233", out uint c) && c == 0x112233FFu, "#RRGGBB is opaque");
        check.Expect(TryParse("#11223344", out c) && c == 0x11223344u, "#RRGGBBAA keeps its alpha");
        check.Expect(TryParse("#aBcDeF", out c) && c == 0xABCDEFFFu, "digits are either case");
        check.Expect(TryParse("#000000", out c) && c == 0x000000FFu, "black is opaque, not clear");
        string[] bad = { "", "#", "#12345", "#1234567", "#123456789", "#GGGGGG", "#12 456", "#+12345", "-12345", "112233", "0x112233", " #112233" };
        foreach (string b in bad)
            check.Expect(!TryParse(b, out c) && c == 0, $"'{b}' is refused");
        check.Expect(!TryParse(null, out _), "null is refused");
        Span<float> ch = stackalloc float[4];
        Channels(0xFF000080u, ch);
        check.Expect(ch[0] == 1f && ch[1] == 0f && ch[2] == 0f && Math.Abs(ch[3] - 0.5019608f) < 1e-6f, "channels are 0-1, red first, alpha last");
        log.Info(check.Ok ? "HexColour.SelfCheck: passed" : "HexColour.SelfCheck: FAILED");
    }
}
