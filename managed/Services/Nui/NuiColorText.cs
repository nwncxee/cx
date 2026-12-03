using System;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;

namespace CX.Services.Nui;

/// <summary>One stretch of a NUI text draw in one colour: its bytes in the drawn string, its x from the draw's
/// left edge, and its <c>nk_color</c> packed as nuklear passes it by value (r in the low byte, a in the high).</summary>
[StructLayout(LayoutKind.Sequential)]
internal readonly record struct ColorPiece(int Start, int Length, float X, uint Color);

/// <summary>A font's width of a byte run, as nuklear's <c>nk_text_width_f</c> asks it: the font's userdata, its
/// height, the UTF-8 bytes and their count.</summary>
internal readonly unsafe struct TextMeasure(IntPtr userData, float height, NkFontTextWidthFn width)
{
    internal readonly IntPtr UserData = userData;
    internal readonly float Height = height;
    internal readonly IntPtr WidthPtr = (IntPtr)width;

    /// <summary>The width of <paramref name="run"/> in this font.</summary>
    public float Of(ReadOnlySpan<byte> run)
    {
        fixed (byte* p = run) return width(UserData, Height, p, run.Length);
    }
}

/// <summary>Thin facade for <c>cx_core::nui_color_text</c> / <c>cx_host::services::nui_color</c>.</summary>
internal static unsafe class NuiColorText
{
    internal const int MaxPieces = 64;

    internal static int Plan(ReadOnlySpan<byte> utf8, uint fg, TextMeasure measure, Span<ColorPiece> into)
    {
        fixed (byte* up = utf8)
        fixed (ColorPiece* ip = into)
            return RustHost.NuiColorPlan(up, utf8.Length, fg, measure.UserData, measure.Height, (nuint)measure.WidthPtr, ip, into.Length);
    }

    internal static float Width(ReadOnlySpan<byte> utf8, TextMeasure measure)
    {
        fixed (byte* up = utf8)
            return RustHost.NuiColorWidth(up, utf8.Length, measure.UserData, measure.Height, (nuint)measure.WidthPtr);
    }

    internal static void BeginBlock() => RustHost.NuiColorBeginBlock();
    internal static void EndBlock() => RustHost.NuiColorEndBlock();
    internal static void Mark(ulong from, ulong to, bool edit) => RustHost.NuiColorMark(from, to, edit);

    internal static int PlanAt(ulong at, ReadOnlySpan<byte> utf8, uint fg, TextMeasure measure, Span<ColorPiece> into)
    {
        fixed (byte* up = utf8)
        fixed (ColorPiece* ip = into)
            return RustHost.NuiColorPlanAt(at, up, utf8.Length, fg, measure.UserData, measure.Height, (nuint)measure.WidthPtr, ip, into.Length);
    }

    internal static void EndFrame() => RustHost.NuiColorEndFrame();
    internal static void EnterEdit() => RustHost.NuiColorEnterEdit();
    internal static void LeaveEdit() => RustHost.NuiColorLeaveEdit();
}
