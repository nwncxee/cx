using System;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>The game's own text look (<c>cx_core::ui::game_text</c>): its whole-pixel pen, and its contrast and outline
/// as two layers of a glyph.</summary>
public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_game_text_pen_gap(float spacing, float px, float nominal);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_game_text_pen_step(float advance, float gap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_game_text_filter(byte* plane, nuint len, uint side, uint bodyX, uint bodyY, uint underX, uint underY,
                                                     uint w, uint h, float contrast, float opacity);

    /// <summary>The extra advance after each glyph, in px, of a font whose <c>.txi</c> says <paramref name="spacing"/>, drawn
    /// <paramref name="px"/> high where the game's text is <paramref name="nominal"/> high at GUI scale 1.</summary>
    internal static float GameTextPenGap(float spacing, float px, float nominal) => cxrs_game_text_pen_gap(spacing, px, nominal);

    /// <summary>How far the game's pen moves over a glyph: a whole number of px.</summary>
    internal static float GameTextPenStep(float advance, float gap) => cxrs_game_text_pen_step(advance, gap);

    /// <summary>Fills the black layer at (<paramref name="underX"/>, <paramref name="underY"/>) from the letter's raw coverage at
    /// (<paramref name="x"/>, <paramref name="y"/>), then applies the contrast to the letter. False when a box is off the plane.</summary>
    internal static bool GameTextFilter(Span<byte> plane, int side, int x, int y, int underX, int underY, int w, int h, float contrast, float opacity)
    {
        if (side <= 0 || x < 0 || y < 0 || underX < 0 || underY < 0 || w <= 0 || h <= 0) return false;
        fixed (byte* p = plane)
            return cxrs_game_text_filter(p, (nuint)plane.Length, (uint)side, (uint)x, (uint)y, (uint)underX, (uint)underY,
                                         (uint)w, (uint)h, contrast, opacity) != 0;
    }
}
