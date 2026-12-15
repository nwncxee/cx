using System;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>The engine's in-string markup, <c>CAurFont::ProcessTextMarkup</c> @0x496070: exactly two tokens,
/// <c>&lt;c</c> + three raw bytes + <c>&gt;</c> (6 bytes) and <c>&lt;/c</c> (4 bytes, closing <c>&gt;</c>
/// optional); anything else is a literal glyph, and markup consumes no width. The colour stack is the engine's
/// own PROCESS-WIDE 16-entry ring, mutated by measuring too, so an unbalanced token leaks into the next.</summary>
public static class TextMarkup
{
    private const int Depth = 16;
    private static readonly float[] Stack = NewStack();
    private static int _index;

    private static float[] NewStack()
    {
        var s = new float[Depth * 4];
        for (int i = 0; i < s.Length; i++) s[i] = 1f;
        return s;
    }

    /// <summary>Put the ring back to its one-time-initialised state (all white, index 0). Not something the engine
    /// does -- only the self-check, so one case cannot bleed into the next.</summary>
    internal static void ResetStack()
    {
        for (int i = 0; i < Stack.Length; i++) Stack[i] = 1f;
        _index = 0;
    }

    /// <summary>Try to read a token at <paramref name="at"/>. Returns the bytes consumed (6, 4) or 0 when this is
    /// not markup. On 6 the out colour is the token's; on 4 it is the popped one; on 0 the outs are the inputs.
    /// <paramref name="r"/>..<paramref name="a"/> carry the CURRENT colour in and the new one out.</summary>
    public static int Process(ReadOnlySpan<byte> s, int at, ref float r, ref float g, ref float b, ref float a)
    {
        uint tok = RustHost.P18SaTextMarkupClassify(s, at);
        if (tok == 4)
        {
            _index = (_index + Depth - 1) % Depth;
            int o = _index * 4;
            r = Stack[o]; g = Stack[o + 1]; b = Stack[o + 2]; a = Stack[o + 3];
            return 4;
        }
        if (tok == 6)
        {
            int p = _index * 4;
            Stack[p] = r; Stack[p + 1] = g; Stack[p + 2] = b; Stack[p + 3] = a;
            _index = (_index + 1) % Depth;
            r = s[at + 2] / 255f; g = s[at + 3] / 255f; b = s[at + 4] / 255f; a = 1f;   // the engine forces alpha to 1
            return 6;
        }
        return 0;
    }

    /// <summary>The measuring entry: the measure pass runs the same parser -- and so mutates the same global
    /// ring, exactly as the engine does -- but never uses the colour it produces.</summary>
    public static int Skip(ReadOnlySpan<byte> s, int at)
    {
        float r = 1f, g = 1f, b = 1f, a = 1f;
        return Process(s, at, ref r, ref g, ref b, ref a);
    }
}
