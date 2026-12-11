using System;
using CX.Framework;

namespace CX.Ui;

/// <summary>NWN's inline colour tokens as the game's own text reads them: <c>&lt;c</c>, three colour bytes and <c>&gt;</c>
/// open a colour, <c>&lt;/c&gt;</c> closes it, and colours nest. Every CX text draw reads them through here.</summary>
public static class ColorTokens
{
    /// <summary>How deep colours nest; an open past it is dropped, so its close pops the colour under it.</summary>
    public const int MaxDepth = 16;

    /// <summary>The length of the token at <paramref name="i"/> (0 when none starts there); an open one's colour is
    /// <paramref name="rgb"/> as 0xRRGGBB.</summary>
    public static int At(ReadOnlySpan<char> s, int i, out bool open, out uint rgb)
    {
        RustInlineTokenParse p = RustHost.UiChromeParseInlineToken(s, i, false, default);
        if (p.NeedsMap != 0)
        {
            Span<int> cp = stackalloc int[128];
            for (int k = 0; k < 128; k++) cp[k] = Native.Codepoint((byte)(0x80 + k));
            p = RustHost.UiChromeParseInlineToken(s, i, true, cp);
        }
        open = p.Open != 0;
        rgb = p.Rgb;
        return (int)p.Len;
    }

    /// <summary>Decode Latin-1 engine text for display while keeping <c>&lt;cRGB&gt;</c> bytes intact: copies
    /// <c>&lt;cRGB&gt;</c> and <c>&lt;/c&gt;</c> verbatim so high colour bytes (including undefined cp1252 bytes) are
    /// never mangled, and maps every non-token byte in 0x80..0xff through <see cref="Native.Codepoint"/>. Cold.</summary>
    public static string DecodeEngineText(string raw) => DecodeEngineText(raw, Native.Codepoint);

    internal static string DecodeEngineText(string raw, Func<byte, int> codepoint)
    {
        if (string.IsNullOrEmpty(raw)) return raw;
        Span<ushort> cpMap = stackalloc ushort[128];
        for (int k = 0; k < 128; k++) cpMap[k] = (ushort)codepoint((byte)(0x80 + k));
        if (!RustHost.UiChromeDecodeEngineTextNeeds(raw, cpMap)) return raw;
        char[] buf = new char[raw.Length];
        _ = RustHost.UiChromeDecodeEngineText(raw, cpMap, buf);
        return new string(buf);
    }

    /// <summary>One text walk's colour: the caller's own under every token, then each open one, on a stack the
    /// caller gives (<see cref="MaxDepth"/> long, so a draw allocates nothing).</summary>
    public ref struct Pen(Span<uint> stack, uint baseRgb)
    {
        private readonly Span<uint> _stack = stack;
        private int _depth;

        /// <summary>The colour the next glyph draws in, as 0xRRGGBB.</summary>
        public readonly uint Rgb => RustHost.UiChromePenCurrentRgb(_stack, _depth, baseRgb);

        /// <summary>Takes the token at <paramref name="i"/> into the colour and returns its length; 0 for a glyph.</summary>
        public int Step(ReadOnlySpan<char> s, int i)
        {
            int n = At(s, i, out bool open, out uint rgb);
            if (n == 0) return 0;
            RustHost.UiChromeStepPenStack(_stack, ref _depth, open, rgb);
            return n;
        }
    }

    /// <summary>Off-device. Oracle: hand-written token strings and the colours and lengths they spell out byte by byte,
    /// with the stub host's Latin-1 codepage.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        string name = "<c\u00ffB|>Sabel</c>";
        check.Expect(At(name, 0, out bool open, out uint rgb) == 6 && open && rgb == 0xff427c, $"an open token reads its three bytes ({rgb:x6})");
        check.Expect(At(name, 11, out open, out _) == 4 && !open, "</c> is a 4-char close");
        check.Expect(At("<cat", 0, out _, out _) == 0 && At("<cats", 0, out _, out _) == 0, "a token cut short is text");
        check.Expect(At("<c\u0102\u0000\u0000>", 0, out _, out _) == 0, "a colour char no codepage byte maps to is text");
        check.Expect(At("a<b>", 1, out _, out _) == 0, "other markup is text");

        Span<uint> stack = stackalloc uint[MaxDepth];
        var pen = new Pen(stack, 0x123456);
        string nested = "<c\u0010\u0020\u0030>A<c\u0040\u0050\u0060>B</c>C</c>D</c>";
        uint[] want = [0x102030, 0x405060, 0x102030, 0x123456];
        int seen = 0, i = 0;
        while (i < nested.Length)
        {
            int n = pen.Step(nested, i);
            if (n > 0) { i += n; continue; }
            check.Expect(seen < want.Length && pen.Rgb == want[seen], $"glyph {nested[i]} draws in {pen.Rgb:x6}");
            seen++; i++;
        }
        check.Expect(seen == 4, $"only the four letters are glyphs ({seen})");

        // DecodeEngineText preserves raw <cRGB> bytes (including undefined cp1252 bytes 0x81, 0x90, 0x9d)
        // while mapping non-token high bytes through the codepage mapper.
        string rawRgb = "<c\u0081\u0090\u009d>Hello</c>";
        check.Expect(ReferenceEquals(DecodeEngineText(rawRgb), rawRgb),
            "DecodeEngineText fast-paths when high bytes appear only inside colour tokens");
        check.Expect(At(rawRgb, 0, out open, out rgb) == 6 && open && rgb == 0x81909d,
            $"undefined cp1252 colour bytes survive intact ({rgb:x6})");
        static int FakeCp1252(byte b) => b switch
        {
            0x80 => 0x20AC, // not-an-offset: euro sign
            0x93 => 0x201C, // not-an-offset: left double quote
            0x81 or 0x90 or 0x9d => 0xFFFD, // not-an-offset: undefined cp1252 slots
            _ => b,
        };
        string mixed = "<c\u0081\u0090\u009d>\u0080\u0093</c>\u009d";
        string decoded = DecodeEngineText(mixed, FakeCp1252);
        check.Expect(decoded == "<c\u0081\u0090\u009d>\u20AC\u201C</c>\uFFFD",
            "DecodeEngineText leaves token bytes untouched and maps non-token high bytes");
        check.Expect(At(decoded, 0, out open, out rgb) == 6 && open && rgb == 0x81909d,
            $"decoded text still yields the exact token RGB ({rgb:x6})");
        string ascii = "Plain ASCII";
        check.Expect(ReferenceEquals(DecodeEngineText(ascii, FakeCp1252), ascii),
            "DecodeEngineText returns the original string when no high byte changes");
        log.Info(check.Ok ? "ColorTokens.SelfCheck: passed" : "ColorTokens.SelfCheck: FAILED");
    }
}
