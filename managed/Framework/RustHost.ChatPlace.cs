using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>A screen rect, y down (Rust <c>chat_place::Rect</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxRect
{
    public float X, Y, W, H;

    public CxRect(float x, float y, float w, float h) { X = x; Y = y; W = w; H = h; }

    public readonly float Right => X + W;
    public readonly float Bottom => Y + H;
    public readonly bool Has(float x, float y) => x >= X && x < X + W && y >= Y && y < Y + H;
}

/// <summary>The handles at the right end of an input line of its own: one moves it, one changes its width.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxStripHandles
{
    public CxRect Move, Edge;
}

/// <summary>The piece of an input line under the pointer.</summary>
internal enum ChatStripZone { None, Button, Field, Move, Width }

/// <summary>Which window of the game's chat layout: the only one, or a half of the split one.</summary>
internal enum ChatPane : uint { Whole, Left, Right }

public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_place_window(float screenW, float screenH, float scale, uint pane, float height, CxRect* outRect);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_place_strip(float screenW, float screenH, float scale, CxRect* outRect);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_chat_place_strip_handles(CxRect* strip, float scale, CxStripHandles* outHandles);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_chat_place_saved_height(float setting);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_place_old_default(byte* saved, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_chat_place_same_setup(byte* a, nuint aLen, byte* b, nuint bLen);

    /// <summary>The window height, in GUI px, behind the game's saved chat height; 0 when it saved none.</summary>
    internal static float ChatSavedHeight(float setting) => cxrs_chat_place_saved_height(setting);

    /// <summary>The game's chat window on a screen, <paramref name="height"/> GUI px tall, or as tall as the game's at 0.</summary>
    internal static CxRect ChatStockWindow(float screenW, float screenH, float scale, ChatPane pane = ChatPane.Whole, float height = 0f)
    {
        CxRect r;
        cxrs_chat_place_window(screenW, screenH, scale, (uint)pane, height, &r);
        return r;
    }

    /// <summary>The game's input line on a screen.</summary>
    internal static CxRect ChatStockStrip(float screenW, float screenH, float scale)
    {
        CxRect r;
        cxrs_chat_place_strip(screenW, screenH, scale, &r);
        return r;
    }

    internal static CxStripHandles ChatStripHandles(CxRect strip, float scale)
    {
        CxStripHandles h;
        cxrs_chat_place_strip_handles(&strip, scale, &h);
        return h;
    }

    /// <summary>Whether saved windows, as <c>key=value</c> lines, are CX's former default nobody changed. Cold.</summary>
    internal static bool ChatIsOldDefault(string saved)
    {
        byte[] b = Encoding.UTF8.GetBytes(saved);
        fixed (byte* p = b) return cxrs_chat_place_old_default(p, (nuint)b.Length) != 0;
    }

    /// <summary>Whether two sets of saved windows, as <c>key=value</c> lines, are set up alike wherever the windows are. Cold.</summary>
    internal static bool ChatSameSetup(string a, string b)
    {
        byte[] x = Encoding.UTF8.GetBytes(a), y = Encoding.UTF8.GetBytes(b);
        fixed (byte* p = x) fixed (byte* q = y) return cxrs_chat_place_same_setup(p, (nuint)x.Length, q, (nuint)y.Length) != 0;
    }
}
