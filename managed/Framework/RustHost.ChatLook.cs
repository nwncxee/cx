using System;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>A screen rect, y down (Rust <c>chat_look::Rect</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxRect
{
    public float X, Y, W, H;

    public CxRect(float x, float y, float w, float h) { X = x; Y = y; W = w; H = h; }

    public readonly float Right => X + W;
    public readonly float Bottom => Y + H;
    public readonly bool Has(float x, float y) => x >= X && x < X + W && y >= Y && y < Y + H;
}

/// <summary>Where the pieces of an input line lie; the handles are empty on one that cannot be moved.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxStripParts
{
    public CxRect Button, Handle, Edge;
    public float TextX0, TextX1, TextY, LabelX, LabelY;
}

/// <summary>A window's vertical extent and the height it unfolds to, 0 while not folded.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxFold
{
    public float Y, H, OpenH;
}

/// <summary>A piece of one of the game's chat sheets over a screen rect. V runs up from the sheet's bottom; with
/// <see cref="Turned"/> set, U runs down the screen and V across it. <see cref="Dark"/> makes it darker than its sheet.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxArtQuad
{
    public uint Sheet, Turned;
    public float X0, Y0, X1, Y1, U0, V0, U1, V1, Dark;
}

/// <summary>What a window in the game's look is drawn from: its rect, the GUI scale, the height an input line takes of
/// its bottom, and the height of the text in sight, of all of it, and above the view.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxWindowArt
{
    public CxRect Rect;
    public float Scale, StripH, View, Total, Top;
}

/// <summary>Lengths a window in the game's look and its channel list are laid out with, in screen px
/// (Rust <c>chat_look::Sizes</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxChatSizes
{
    public float Bar, Folded, Strip, Window, TextX, TextEnd, PortraitX, PortraitY, PortraitW, PortraitH, Frame, LineGap, PortraitGap,
                 BottomPad, ScrollW, ListRow, ListText;
}

/// <summary>The piece of an input line under the pointer.</summary>
internal enum ChatStripZone : uint { None, Button, Field, Move, Width }

/// <summary>Which window of the game's chat layout: the only one, or a half of the split one.</summary>
internal enum ChatPane : uint { Whole, Left, Right }

public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_look_window(float screenW, float screenH, float scale, uint pane, float height, CxRect* outRect);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_look_strip(float screenW, float screenH, float scale, CxRect* outRect);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_look_strip_parts(CxRect* strip, float scale, float text, byte movable, CxStripParts* outParts);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_chat_look_strip_zone(CxRect* strip, float scale, byte movable, float x, float y);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_look_fold(CxFold* fold, float foldedH, float defaultH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_look_sizes(float scale, float text, CxChatSizes* outSizes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_chat_look_max_quads();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_chat_look_caret_x(float x, float scale);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_chat_look_saved_height(float setting);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_chat_look_header_top(float windowY, float headerH, float barH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_look_header_shows(byte shown, byte overBar, byte overHeader, byte dragging);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_look_old_default(byte* saved, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_look_scroll(CxWindowArt* input, CxRect* outColumn, float* outThumb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_chat_look_window_art(CxWindowArt* input, CxArtQuad* outQuads, uint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_chat_look_strip_art(CxRect* strip, float scale, byte hot, byte overQuickbar, CxArtQuad* outQuads, uint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_look_list(CxRect* strip, float scale, uint rows, CxRect* outRect);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_chat_look_list_row_top(CxRect* list, float scale, float text, uint row);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_look_portrait_letter(byte given, float width);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_chat_look_pushes(float content, float view, float grow);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_chat_look_list_art(CxRect* rect, float scale, CxArtQuad* outQuads, uint cap);

    /// <summary>The lengths at a GUI scale, for the game's chat text at <paramref name="text"/> GUI px.</summary>
    internal static CxChatSizes ChatSizes(float scale, float text)
    {
        CxChatSizes z;
        cxrs_chat_look_sizes(scale, text, &z);
        return z;
    }

    /// <summary>The most quads one window's art, one input line's or one list's takes.</summary>
    internal static int ChatMaxQuads() => (int)cxrs_chat_look_max_quads();

    /// <summary>Where the game's caret, a <c>|</c> of its font, stands for a pen <paramref name="x"/>.</summary>
    internal static float ChatCaretX(float x, float scale) => cxrs_chat_look_caret_x(x, scale);

    /// <summary>The window height, in GUI px, behind the game's saved chat height; 0 when it saved none.</summary>
    internal static float ChatSavedHeight(float setting) => cxrs_chat_look_saved_height(setting);

    /// <summary>The game's chat window on a screen, <paramref name="height"/> GUI px tall, or as tall as the game's at 0.</summary>
    internal static CxRect ChatStockWindow(float screenW, float screenH, float scale, ChatPane pane = ChatPane.Whole, float height = 0f)
    {
        CxRect r;
        cxrs_chat_look_window(screenW, screenH, scale, (uint)pane, height, &r);
        return r;
    }

    /// <summary>The game's input line on a screen.</summary>
    internal static CxRect ChatStockStrip(float screenW, float screenH, float scale)
    {
        CxRect r;
        cxrs_chat_look_strip(screenW, screenH, scale, &r);
        return r;
    }

    internal static CxStripParts ChatStripParts(CxRect strip, float scale, float text, bool movable)
    {
        CxStripParts p;
        cxrs_chat_look_strip_parts(&strip, scale, text, movable ? (byte)1 : (byte)0, &p);
        return p;
    }

    internal static ChatStripZone ChatStripZoneAt(CxRect strip, float scale, bool movable, float x, float y)
        => (ChatStripZone)cxrs_chat_look_strip_zone(&strip, scale, movable ? (byte)1 : (byte)0, x, y);

    /// <summary>Folds a window down to its bar, or unfolds it, its bottom edge still.</summary>
    internal static CxFold ChatFold(CxFold fold, float foldedH, float defaultH)
    {
        cxrs_chat_look_fold(&fold, foldedH, defaultH);
        return fold;
    }

    /// <summary>Top of the header over such a window: above it, or under its bar at the top of the screen.</summary>
    internal static float ChatHeaderTop(float windowY, float headerH, float barH) => cxrs_chat_look_header_top(windowY, headerH, barH);

    internal static bool ChatHeaderShows(bool shown, bool overBar, bool overHeader, bool dragging)
        => cxrs_chat_look_header_shows(shown ? (byte)1 : (byte)0, overBar ? (byte)1 : (byte)0, overHeader ? (byte)1 : (byte)0,
                                       dragging ? (byte)1 : (byte)0) != 0;

    /// <summary>Whether saved windows, as <c>key=value</c> lines, are CX's former default nobody changed. Cold.</summary>
    internal static bool ChatIsOldDefault(string saved)
    {
        byte[] b = Encoding.UTF8.GetBytes(saved);
        fixed (byte* p = b) return cxrs_chat_look_old_default(p, (nuint)b.Length) != 0;
    }

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_look_same_setup(byte* a, nuint aLen, byte* b, nuint bLen);

    /// <summary>Whether two sets of saved windows, as <c>key=value</c> lines, are set up alike wherever the windows are. Cold.</summary>
    internal static bool ChatSameSetup(string a, string b)
    {
        byte[] x = Encoding.UTF8.GetBytes(a), y = Encoding.UTF8.GetBytes(b);
        fixed (byte* p = x) fixed (byte* q = y) return cxrs_chat_look_same_setup(p, (nuint)x.Length, q, (nuint)y.Length) != 0;
    }

    /// <summary>The scrollbar's column and its thumb's top and height; an empty column on a window too low for one.</summary>
    internal static CxRect ChatScrollbar(in CxWindowArt art, out float thumbTop, out float thumbH)
    {
        CxRect column;
        float* thumb = stackalloc float[2];
        fixed (CxWindowArt* p = &art) cxrs_chat_look_scroll(p, &column, thumb);
        thumbTop = thumb[0]; thumbH = thumb[1];
        return column;
    }

    /// <summary>Lays out the window's art into <paramref name="quads"/>; returns how many it takes, which may be more than fit.</summary>
    internal static int ChatWindowArt(in CxWindowArt art, Span<CxArtQuad> quads)
    {
        fixed (CxWindowArt* p = &art)
        fixed (CxArtQuad* q = quads)
            return (int)cxrs_chat_look_window_art(p, q, (uint)quads.Length);
    }

    /// <summary>The input line's art, its channel button lit when <paramref name="hot"/>, its lower gold line darkened as by
    /// the ends of the game's quickbar when <paramref name="overQuickbar"/>.</summary>
    internal static int ChatStripArt(CxRect strip, float scale, bool hot, bool overQuickbar, Span<CxArtQuad> quads)
    {
        fixed (CxArtQuad* q = quads)
            return (int)cxrs_chat_look_strip_art(&strip, scale, hot ? (byte)1 : (byte)0, overQuickbar ? (byte)1 : (byte)0, q, (uint)quads.Length);
    }

    /// <summary>The channel list of <paramref name="rows"/> channels over an input line, and the top of one of its rows.</summary>
    internal static CxRect ChatList(CxRect strip, float scale, int rows)
    {
        CxRect r;
        cxrs_chat_look_list(&strip, scale, (uint)rows, &r);
        return r;
    }

    internal static float ChatListRowTop(CxRect list, float scale, float text, int row) => cxrs_chat_look_list_row_top(&list, scale, text, (uint)row);

    /// <summary>The size letter of the portrait texture to draw <paramref name="width"/> px wide in the game's look, for one
    /// named with <paramref name="given"/>.</summary>
    internal static byte ChatPortraitLetter(byte given, float width) => cxrs_chat_look_portrait_letter(given, width);

    /// <summary>How much of <paramref name="grow"/> px of new text moves the text above it in a view filled from the top.</summary>
    internal static float ChatPushes(float content, float view, float grow) => cxrs_chat_look_pushes(content, view, grow);

    /// <summary>The opened channel list's plate.</summary>
    internal static int ChatListArt(CxRect rect, float scale, Span<CxArtQuad> quads)
    {
        fixed (CxArtQuad* q = quads) return (int)cxrs_chat_look_list_art(&rect, scale, q, (uint)quads.Length);
    }
}
