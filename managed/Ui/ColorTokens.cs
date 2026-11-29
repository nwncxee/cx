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
        open = false; rgb = 0;
        if (i + 3 >= s.Length || s[i] != '<') return 0;
        if (s[i + 1] == '/' && s[i + 2] == 'c' && s[i + 3] == '>') return 4;
        if (i + 5 >= s.Length || s[i + 1] != 'c' || s[i + 5] != '>') return 0;
        if (!ByteOf(s[i + 2], out byte r) || !ByteOf(s[i + 3], out byte g) || !ByteOf(s[i + 4], out byte b)) return 0;
        open = true; rgb = ((uint)r << 16) | ((uint)g << 8) | b;
        return 6;
    }

    /// <summary>The codepage byte a colour char stands for: itself in raw engine text, and in text already decoded for
    /// display (<see cref="Native.EngineText"/>) the byte the client's codepage maps to it.</summary>
    private static bool ByteOf(char c, out byte b)
    {
        b = (byte)c;
        if (c <= 0xff) return true;
        for (int x = 0x80; x <= 0xff; x++)
            if (Native.Codepoint((byte)x) == c) { b = (byte)x; return true; }
        return false;
    }

    /// <summary>One text walk's colour: the caller's own under every token, then each open one, on a stack the
    /// caller gives (<see cref="MaxDepth"/> long, so a draw allocates nothing).</summary>
    public ref struct Pen(Span<uint> stack, uint baseRgb)
    {
        private readonly Span<uint> _stack = stack;
        private int _depth;

        /// <summary>The colour the next glyph draws in, as 0xRRGGBB.</summary>
        public readonly uint Rgb => _depth > 0 ? _stack[_depth - 1] : baseRgb;

        /// <summary>Takes the token at <paramref name="i"/> into the colour and returns its length; 0 for a glyph.</summary>
        public int Step(ReadOnlySpan<char> s, int i)
        {
            int n = At(s, i, out bool open, out uint rgb);
            if (n == 0) return 0;
            if (!open) { if (_depth > 0) _depth--; }
            else if (_depth < _stack.Length) _stack[_depth++] = rgb;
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
        log.Info(check.Ok ? "ColorTokens.SelfCheck: passed" : "ColorTokens.SelfCheck: FAILED");
    }
}
