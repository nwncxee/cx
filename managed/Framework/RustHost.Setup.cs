using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>A rectangle in screen pixels, matching <c>cx_core::ui::setup::RectF</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRectF
{
    public float X0, Y0, X1, Y1;
    public readonly float W => X1 - X0;
    public readonly float H => Y1 - Y0;
    public readonly bool Any => X1 > X0 && Y1 > Y0;
}

/// <summary>The setup window's state, matching <c>cx_core::ui::setup::SetupModel</c> (24 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSetupModel
{
    public byte Page, Card, Flags, Keys;
    public uint Focus;
    public int Hover, Pressed;
    public float Scroll, Grab;
}

/// <summary>One row of the second page, matching <c>cx_core::ui::setup::SetupRow</c> (8 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSetupRow
{
    public byte Choices, Value, Flags, HelpLines;
    public float ChoicesW;
}

/// <summary>Where a row sits, matching <c>cx_core::ui::setup::SetupRowRects</c> (48 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSetupRowRects
{
    public RustRectF Section, Row, Control;
}

/// <summary>What the text measures, matching <c>cx_core::ui::setup::SetupIn</c> (76 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustSetupIn
{
    public float Vw, Vh, Scale, BodyH, SmallH, TitleH;
    public uint IntroLines, NoteLines;
    public fixed uint CardLines[RustHost.SetupCards];
    public fixed float ButtonsW[RustHost.SetupButtons];
}

/// <summary>Where every part of the window sits, matching <c>cx_core::ui::setup::SetupLayout</c> (300 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustSetupLayout
{
    private fixed float _rects[RustHost.SetupRects * 4];
    public float ContentH, ViewH, Scale;

    public readonly RustRectF this[int i] => new()
    {
        X0 = _rects[i * 4], Y0 = _rects[i * 4 + 1], X1 = _rects[i * 4 + 2], Y1 = _rects[i * 4 + 3],
    };
}

/// <summary>The setup window's exports (<c>rust/cx_ffi/src/ui/setup.rs</c>).</summary>
public static unsafe partial class RustHost
{
    internal const int SetupCards = 5, SetupButtons = 6, SetupRects = 18;
    internal const byte SetupChoose = 1, SetupAdjust = 2, SetupRestart = 3;
    internal const byte SetupNoCard = 255, SetupNoGpu = 1, SetupRowOff = 1, SetupRowSection = 2;

    /// <summary><c>cx_core::ui::setup</c>'s actions. A button's index among the button rects is its action less one.</summary>
    internal const byte SetupNone = 0, SetupUse = 1, SetupToAdjust = 2, SetupSkip = 3, SetupBack = 4, SetupQuit = 5, SetupLater = 6, SetupMoved = 7;

    /// <summary>Indexes into <see cref="RustSetupLayout"/>.</summary>
    internal const int SetupRWindow = 0, SetupRHeader = 1, SetupRIntro = 2, SetupRCard = 3, SetupRButton = 8, SetupRList = 14,
                       SetupRBar = 15, SetupRNote = 16, SetupRFooter = 17;

    /// <summary>What <see cref="RustSetupModel.Hover"/> counts from: a button, the scroll bar, a row's choice.</summary>
    internal const int SetupHitButton = 16, SetupHitBar = 32, SetupHitRow = 64;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_setup_scale(float vw, float vh, float gui, float* widths);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_ui_setup_open(RustSetupModel* m, byte firstRun, byte noGpu);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_ui_setup_go(RustSetupModel* m, byte page);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_ui_setup_layout(RustSetupModel* m, RustSetupIn* input, RustSetupRow* rows, RustSetupRowRects* rects, uint len, RustSetupLayout* o);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_setup_pointer(RustSetupModel* m, RustSetupLayout* l, RustSetupRow* rows, RustSetupRowRects* rects, uint len, byte what, float x, float y);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_ui_setup_wheel(RustSetupModel* m, RustSetupLayout* l, float dy);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_setup_key(RustSetupModel* m, RustSetupLayout* l, RustSetupRow* rows, RustSetupRowRects* rects, uint len, uint sdl, byte shift);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_setup_marks(RustSetupModel* m, RustSetupLayout* l, RustSetupRow* rows, uint len, float* thumb);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_setup_card_enabled(byte flags, byte card);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_setup_suggest_preset(byte kind, ulong localBytes);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_ui_setup_opens(uint* steady, byte atMenu, byte ready);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_ui_setup_abi_size(byte which);

    /// <summary>The scale the window is drawn at, and the room for its own lines, a card's lines and a row's help.</summary>
    internal static float SetupScale(float vw, float vh, float gui, out float text, out float card, out float help)
    {
        float* w = stackalloc float[3];
        float s = cxrs_ui_setup_scale(vw, vh, gui, w);
        (text, card, help) = (w[0], w[1], w[2]);
        return s;
    }

    internal static RustSetupModel SetupOpen(bool firstRun, bool noGpu)
    {
        RustSetupModel m = default;
        cxrs_ui_setup_open(&m, firstRun ? (byte)1 : (byte)0, noGpu ? (byte)1 : (byte)0);
        return m;
    }

    internal static void SetupGo(ref RustSetupModel m, byte page)
    {
        fixed (RustSetupModel* p = &m) cxrs_ui_setup_go(p, page);
    }

    internal static void SetupLayout(ref RustSetupModel m, in RustSetupIn input, RustSetupRow[] rows, RustSetupRowRects[] rects, out RustSetupLayout l)
    {
        fixed (RustSetupModel* p = &m)
        fixed (RustSetupIn* i = &input)
        fixed (RustSetupRow* r = rows)
        fixed (RustSetupRowRects* o = rects)
        fixed (RustSetupLayout* to = &l)
        {
            *to = default;
            cxrs_ui_setup_layout(p, i, r, o, (uint)rows.Length, to);
        }
    }

    /// <summary>The pointer moved (<paramref name="down"/> null), or its left button went down or up: what to do.</summary>
    internal static byte SetupPointer(ref RustSetupModel m, in RustSetupLayout l, RustSetupRow[] rows, RustSetupRowRects[] rects, bool? down, float x, float y)
    {
        byte what = down switch { null => 0, true => 1, false => 2 };
        fixed (RustSetupModel* p = &m)
        fixed (RustSetupLayout* at = &l)
        fixed (RustSetupRow* r = rows)
        fixed (RustSetupRowRects* o = rects)
            return cxrs_ui_setup_pointer(p, at, r, o, (uint)rows.Length, what, x, y);
    }

    internal static void SetupWheel(ref RustSetupModel m, in RustSetupLayout l, float dy)
    {
        fixed (RustSetupModel* p = &m)
        fixed (RustSetupLayout* at = &l)
            cxrs_ui_setup_wheel(p, at, dy);
    }

    /// <summary>A key press: what to do.</summary>
    internal static byte SetupKey(ref RustSetupModel m, in RustSetupLayout l, RustSetupRow[] rows, RustSetupRowRects[] rects, uint sdlKey, bool shift)
    {
        fixed (RustSetupModel* p = &m)
        fixed (RustSetupLayout* at = &l)
        fixed (RustSetupRow* r = rows)
        fixed (RustSetupRowRects* o = rects)
            return cxrs_ui_setup_key(p, at, r, o, (uint)rows.Length, sdlKey, shift ? (byte)1 : (byte)0);
    }

    /// <summary>The rect of the button the keyboard is on, or -1.</summary>
    internal static int SetupFocusedButton(in RustSetupModel m, in RustSetupLayout l, RustSetupRow[] rows)
    {
        fixed (RustSetupModel* p = &m)
        fixed (RustSetupLayout* at = &l)
        fixed (RustSetupRow* r = rows)
            return cxrs_ui_setup_marks(p, at, r, (uint)rows.Length, null);
    }

    internal static bool SetupCardEnabled(byte flags, int card) => cxrs_ui_setup_card_enabled(flags, (byte)card) != 0;

    /// <summary>The quality level for a card, as an index into low, medium, high.</summary>
    internal static int SetupSuggestPreset(byte kind, ulong localBytes) => cxrs_ui_setup_suggest_preset(kind, localBytes);

    /// <summary>One frame at or away from the main menu: whether the window opens on it.</summary>
    internal static bool SetupOpens(ref uint steady, bool atMenu, bool ready)
    {
        fixed (uint* s = &steady) return cxrs_ui_setup_opens(s, atMenu ? (byte)1 : (byte)0, ready ? (byte)1 : (byte)0) != 0;
    }

    /// <summary>The mirrors above are Rust's size.</summary>
    internal static string? SetupAbiMismatch()
    {
        nuint[] here = [(nuint)sizeof(RustSetupModel), (nuint)sizeof(RustSetupRow), (nuint)sizeof(RustSetupRowRects), (nuint)sizeof(RustSetupIn), (nuint)sizeof(RustSetupLayout)];
        for (byte i = 0; i < here.Length; i++)
            if (cxrs_ui_setup_abi_size(i) != here[i]) return $"record {i} is {here[i]} bytes here and {cxrs_ui_setup_abi_size(i)} in Rust";
        return null;
    }
}
