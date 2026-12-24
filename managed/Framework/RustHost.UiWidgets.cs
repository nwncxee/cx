using System;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>C-ABI mirror of <c>cx_core::ui_widgets_core::WrapRow</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustWrapRow
{
    public int Start;
    public int End;
    public byte HardBreak;
    private byte _p0, _p1, _p2;

    public RustWrapRow(int start, int end, bool hardBreak)
    {
        Start = start;
        End = end;
        HardBreak = hardBreak ? (byte)1 : (byte)0;
        _p0 = _p1 = _p2 = 0;
    }
}

/// <summary>C-ABI mirror of <c>cx_core::ui_widgets_core::CascadeDwellState</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustCascadeDwellState
{
    public int Level;
    public int Row;
    public long SinceMs;
    public byte Done;
    private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;

    public static RustCascadeDwellState Initial => new()
    {
        Level = -1,
        Row = -1,
        SinceMs = -1,
        Done = 0,
    };
}

/// <summary>C-ABI mirror of <c>cx_core::ui_widgets_core::TooltipState</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustTooltipState
{
    public long Since;
    public long LeftAt;
    public float LeftAlpha;
    public byte Hovering;
    public byte ShownAtTick;
    private byte _p0, _p1;
}

/// <summary>C-ABI mirror of <c>cx_core::ui_widgets_core::UiRectF</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustUiRectF
{
    public float X, Y, W, H;
}

/// <summary>
/// Managed-to-Rust bridge for Phase 15 Slice 3 interactive UI widgets (`rust/cx_ffi/src/ui_widgets_p15.rs`).
/// </summary>
public static unsafe partial class RustHost
{
    internal const byte UiTextActNone = 0;
    internal const byte UiTextActSelectAll = 1;
    internal const byte UiTextActCopy = 2;
    internal const byte UiTextActCut = 3;
    internal const byte UiTextActPaste = 4;
    internal const byte UiTextActUndo = 5;
    internal const byte UiTextActRedo = 6;
    internal const byte UiTextActNewline = 7;
    internal const byte UiTextActBackspace = 8;
    internal const byte UiTextActDelete = 9;
    internal const byte UiTextActLeft = 10;
    internal const byte UiTextActRight = 11;
    internal const byte UiTextActUp = 12;
    internal const byte UiTextActDown = 13;
    internal const byte UiTextActPageUp = 14;
    internal const byte UiTextActPageDown = 15;
    internal const byte UiTextActHome = 16;
    internal const byte UiTextActEnd = 17;

    // ---- TextInput & MultilineTextInput ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_text_key_classify(uint sdlKey, int sdlMods, byte multiline);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_text_prev_char_u16(char* ptr, int len, int idx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_text_next_char_u16(char* ptr, int len, int idx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_text_word_left_u16(char* ptr, int len, int pos);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_text_word_right_u16(char* ptr, int len, int pos);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_text_truncate_u16(char* ptr, int len, int room);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_typed_number(byte* ptr, nuint len, double lo, double hi, double* @out);

    /// <summary>The number typed as <paramref name="text"/>, kept from <paramref name="lo"/> to <paramref name="hi"/>: 1 as typed, 2 brought to an
    /// end of the range, 0 for no number. A comma is a decimal point too, and <c>18:30</c> is eighteen and a half.</summary>
    internal static byte UiTypedNumber(string text, double lo, double hi, out double v)
    {
        byte[] b = System.Text.Encoding.UTF8.GetBytes(text);
        double got = 0;
        byte r;
        fixed (byte* p = b) r = cxrs_ui_typed_number(p, (nuint)b.Length, lo, hi, &got);
        v = got;
        return r;
    }

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_text_normalize_singleline_u16(char* src, int srcLen, char* dst, int dstCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_text_normalize_multiline_u16(char* src, int srcLen, char* dst, int dstCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_ui_text_sel_bounds(int anchor, int caret, int len, int* outLo, int* outHi);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_text_paragraph_bounds_u16(char* ptr, int len, int idx, int* outStart, int* outEnd);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_text_select_word_at_u16(char* ptr, int len, int idx, int* outA, int* outZ);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_text_find_caret_row(RustWrapRow* rows, int count, int caret);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_text_clamp_vertical_row(int cur, int delta, int rowCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_text_clamp_col_in_row(int caret, int rowStart, int rowEnd);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_text_ensure_caret_visible(int caretRow, float lineH, float pad, float viewH, float curOffset, float contentH);

    internal static byte UiTextKeyClassify(uint sdlKey, int sdlMods, bool multiline)
        => cxrs_ui_text_key_classify(sdlKey, sdlMods, multiline ? (byte)1 : (byte)0);

    internal static int UiTextPrevChar(string s, int idx)
    {
        if (string.IsNullOrEmpty(s)) return 0;
        fixed (char* p = s)
            return cxrs_ui_text_prev_char_u16(p, s.Length, idx);
    }

    internal static int UiTextNextChar(string s, int idx)
    {
        if (string.IsNullOrEmpty(s)) return 0;
        fixed (char* p = s)
            return cxrs_ui_text_next_char_u16(p, s.Length, idx);
    }

    internal static int UiTextWordLeft(string s, int pos)
    {
        if (string.IsNullOrEmpty(s)) return 0;
        fixed (char* p = s)
            return cxrs_ui_text_word_left_u16(p, s.Length, pos);
    }

    internal static int UiTextWordRight(string s, int pos)
    {
        if (string.IsNullOrEmpty(s)) return 0;
        fixed (char* p = s)
            return cxrs_ui_text_word_right_u16(p, s.Length, pos);
    }

    internal static int UiTextTruncateFit(ReadOnlySpan<char> s, int room)
    {
        if (s.IsEmpty || room <= 0) return 0;
        fixed (char* p = s)
            return cxrs_ui_text_truncate_u16(p, s.Length, room);
    }

    internal static int UiTextNormalizeSingleline(ReadOnlySpan<char> src, Span<char> dst)
    {
        if (src.IsEmpty) return 0;
        fixed (char* sp = src)
        fixed (char* dp = dst)
        {
            int n = cxrs_ui_text_normalize_singleline_u16(sp, src.Length, dp, dst.Length);
            return n < 0 ? 0 : Math.Min(n, dst.Length);
        }
    }

    internal static string UiTextNormalizeMultiline(string s)
    {
        if (string.IsNullOrEmpty(s)) return "";
        if (s.Length <= 256)
        {
            Span<char> buf = stackalloc char[s.Length];
            fixed (char* sp = s)
            fixed (char* dp = buf)
            {
                int n = cxrs_ui_text_normalize_multiline_u16(sp, s.Length, dp, buf.Length);
                return n <= 0 ? "" : new string(buf[..Math.Min(n, buf.Length)]);
            }
        }
        char[] heap = new char[s.Length];
        fixed (char* sp = s)
        fixed (char* dp = heap)
        {
            int n = cxrs_ui_text_normalize_multiline_u16(sp, s.Length, dp, heap.Length);
            return n <= 0 ? "" : new string(heap, 0, Math.Min(n, heap.Length));
        }
    }

    internal static void UiTextSelBounds(int anchor, int caret, int len, out int lo, out int hi)
    {
        int a = 0, b = 0;
        cxrs_ui_text_sel_bounds(anchor, caret, len, &a, &b);
        lo = a;
        hi = b;
    }

    internal static void UiTextParagraphBounds(string s, int idx, out int start, out int end)
    {
        if (string.IsNullOrEmpty(s)) { start = 0; end = 0; return; }
        int a = 0, b = 0;
        fixed (char* p = s)
            _ = cxrs_ui_text_paragraph_bounds_u16(p, s.Length, idx, &a, &b);
        start = a;
        end = b;
    }

    internal static void UiTextSelectWordAt(string s, int idx, out int a, out int z)
    {
        if (string.IsNullOrEmpty(s)) { a = 0; z = 0; return; }
        int la = 0, lz = 0;
        fixed (char* p = s)
            _ = cxrs_ui_text_select_word_at_u16(p, s.Length, idx, &la, &lz);
        a = la;
        z = lz;
    }

    internal static int UiTextFindCaretRow(ReadOnlySpan<RustWrapRow> rows, int caret)
    {
        if (rows.IsEmpty) return -1;
        fixed (RustWrapRow* p = rows)
            return cxrs_ui_text_find_caret_row(p, rows.Length, caret);
    }

    internal static int UiTextClampVerticalRow(int cur, int delta, int rowCount)
        => cxrs_ui_text_clamp_vertical_row(cur, delta, rowCount);

    internal static int UiTextClampColInRow(int caret, int rowStart, int rowEnd)
        => cxrs_ui_text_clamp_col_in_row(caret, rowStart, rowEnd);

    internal static float UiTextEnsureCaretVisible(int caretRow, float lineH, float pad, float viewH, float curOffset, float contentH)
        => cxrs_ui_text_ensure_caret_visible(caretRow, lineH, pad, viewH, curOffset, contentH);

    // ---- SelectableText ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_sel_is_active(int anchor, int cursor);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_sel_range(int anchor, int cursor, int runeCount, int* outA, int* outB);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_sel_row_hit_index(float* edges, int edgesLen, int start, int count, float x);

    internal static bool UiSelIsActive(int anchor, int cursor)
        => cxrs_ui_sel_is_active(anchor, cursor) != 0;

    internal static bool UiSelRange(int anchor, int cursor, int runeCount, out int a, out int b)
    {
        int la = 0, lb = 0;
        byte ok = cxrs_ui_sel_range(anchor, cursor, runeCount, &la, &lb);
        a = la;
        b = lb;
        return ok != 0;
    }

    internal static int UiSelRowHitIndex(ReadOnlySpan<float> edges, int start, int count, float x)
    {
        if (edges.IsEmpty || count <= 0) return start;
        fixed (float* p = edges)
            return cxrs_ui_sel_row_hit_index(p, edges.Length, start, count, x);
    }

    // ---- CascadeMenu & ContextMenu ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_cascade_max_visible(float vpH, float itemH, byte hasBack);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_cascade_can_open_child(int depth, int level, int row, int itemsLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_cascade_close_to(int depth, int level);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_cascade_place_level(float x, float y, float w, int itemCount, float itemH, float vpW, float vpH, byte hasBack, RustUiRectF* outRect);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_cascade_place_child_x(float parentX, float parentW, float childW, float vpW);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_cascade_dwell_reset(RustCascadeDwellState* st);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_cascade_dwell_hover(RustCascadeDwellState* st, int level, int row);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_cascade_dwell_tick(RustCascadeDwellState* st, long nowMs, long dwellMs, byte open, byte drill, byte rowDrag);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_cascade_step_hover(int cur, int itemCount, byte down);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_cascade_scroll_hover(int hover, float itemH, float curOffset, float listH, float contentH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_cascade_item_at(float contentY, float itemH, int itemCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_cascade_drop_target(int at, int pressLevel, byte drill, byte isDropTarget);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_cascade_drop_gap(float contentY, float itemH, int itemCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_cascade_takes_key(uint sdlKey);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_cascade_anim(long nowMs, long openedMs, int animMs, byte motionEnabled, byte isRoot, byte drill, float slidePx, float baseAlpha, float* outAlpha, float* outOx, float* outOy);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_context_menu_route(byte kind, int level, int depth, int row, int itemsLen);

    internal static int UiCascadeMaxVisible(float vpH, float itemH, bool hasBack)
        => cxrs_ui_cascade_max_visible(vpH, itemH, hasBack ? (byte)1 : (byte)0);

    internal static bool UiCascadeCanOpenChild(int depth, int level, int row, int itemsLen)
        => cxrs_ui_cascade_can_open_child(depth, level, row, itemsLen) != 0;

    internal static int UiCascadeCloseTo(int depth, int level)
        => cxrs_ui_cascade_close_to(depth, level);

    internal static RustUiRectF UiCascadePlaceLevel(float x, float y, float w, int itemCount, float itemH, float vpW, float vpH, bool hasBack)
    {
        RustUiRectF rect = default;
        _ = cxrs_ui_cascade_place_level(x, y, w, itemCount, itemH, vpW, vpH, hasBack ? (byte)1 : (byte)0, &rect);
        return rect;
    }

    internal static float UiCascadePlaceChildX(float parentX, float parentW, float childW, float vpW)
        => cxrs_ui_cascade_place_child_x(parentX, parentW, childW, vpW);

    internal static void UiCascadeDwellReset(ref RustCascadeDwellState st)
    {
        fixed (RustCascadeDwellState* p = &st)
            _ = cxrs_ui_cascade_dwell_reset(p);
    }

    internal static void UiCascadeDwellHover(ref RustCascadeDwellState st, int level, int row)
    {
        fixed (RustCascadeDwellState* p = &st)
            _ = cxrs_ui_cascade_dwell_hover(p, level, row);
    }

    internal static bool UiCascadeDwellTick(ref RustCascadeDwellState st, long nowMs, long dwellMs, bool open, bool drill, bool rowDrag)
    {
        fixed (RustCascadeDwellState* p = &st)
            return cxrs_ui_cascade_dwell_tick(p, nowMs, dwellMs, open ? (byte)1 : (byte)0, drill ? (byte)1 : (byte)0, rowDrag ? (byte)1 : (byte)0) != 0;
    }

    internal static int UiCascadeStepHover(int cur, int itemCount, bool down)
        => cxrs_ui_cascade_step_hover(cur, itemCount, down ? (byte)1 : (byte)0);

    internal static float UiCascadeScrollHover(int hover, float itemH, float curOffset, float listH, float contentH)
        => cxrs_ui_cascade_scroll_hover(hover, itemH, curOffset, listH, contentH);

    internal static int UiCascadeItemAt(float contentY, float itemH, int itemCount)
        => cxrs_ui_cascade_item_at(contentY, itemH, itemCount);

    internal static int UiCascadeDropTarget(int at, int pressLevel, bool drill, bool isDropTarget)
        => cxrs_ui_cascade_drop_target(at, pressLevel, drill ? (byte)1 : (byte)0, isDropTarget ? (byte)1 : (byte)0);

    internal static int UiCascadeDropGap(float contentY, float itemH, int itemCount)
        => cxrs_ui_cascade_drop_gap(contentY, itemH, itemCount);

    internal static bool UiCascadeTakesKey(uint sdlKey)
        => cxrs_ui_cascade_takes_key(sdlKey) != 0;

    internal static void UiCascadeAnim(long nowMs, long openedMs, int animMs, bool motionEnabled, bool isRoot, bool drill, float slidePx, float baseAlpha, out float alpha, out float ox, out float oy)
    {
        float la = baseAlpha, lox = 0f, loy = 0f;
        _ = cxrs_ui_cascade_anim(nowMs, openedMs, animMs, motionEnabled ? (byte)1 : (byte)0, isRoot ? (byte)1 : (byte)0, drill ? (byte)1 : (byte)0, slidePx, baseAlpha, &la, &lox, &loy);
        alpha = la; ox = lox; oy = loy;
    }

    internal static byte UiContextMenuRoute(byte kind, int level, int depth, int row, int itemsLen)
        => cxrs_ui_context_menu_route(kind, level, depth, row, itemsLen);

    // ---- Dropdown ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_dropdown_place(int n, float itemH, float anchorTop, float anchorBottom, float clampBottom, byte search, float* outY, float* outH, byte* outAbove);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_dropdown_initial_scroll(int selected, int n, float itemH, float listH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_dropdown_item_at(byte open, byte inList, byte overBar, float contentY, float itemH, int shown);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_dropdown_filter_char_allowed(int curLen, ushort ch);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_dropdown_accept(byte open, byte searching, int shown, int firstVis, int exactMatch, int totalChoices);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_dropdown_anim(long elapsedTicks, long freq, float animSec, byte openedAbove, float itemH, float* outSlideY, float* outAnimA);

    internal static void UiDropdownPlace(int n, float itemH, float anchorTop, float anchorBottom, float clampBottom, bool search, out float y, out float h, out bool openedAbove)
    {
        float ly = 0f, lh = 0f;
        byte la = 0;
        _ = cxrs_ui_dropdown_place(n, itemH, anchorTop, anchorBottom, clampBottom, search ? (byte)1 : (byte)0, &ly, &lh, &la);
        y = ly; h = lh; openedAbove = la != 0;
    }

    internal static float UiDropdownInitialScroll(int selected, int n, float itemH, float listH)
        => cxrs_ui_dropdown_initial_scroll(selected, n, itemH, listH);

    internal static int UiDropdownItemAt(bool open, bool inList, bool overBar, float contentY, float itemH, int shown)
        => cxrs_ui_dropdown_item_at(open ? (byte)1 : (byte)0, inList ? (byte)1 : (byte)0, overBar ? (byte)1 : (byte)0, contentY, itemH, shown);

    internal static bool UiDropdownFilterCharAllowed(int curLen, char ch)
        => cxrs_ui_dropdown_filter_char_allowed(curLen, ch) != 0;

    internal static int UiDropdownAccept(bool open, bool searching, int shown, int firstVis, int exactMatch, int totalChoices)
        => cxrs_ui_dropdown_accept(open ? (byte)1 : (byte)0, searching ? (byte)1 : (byte)0, shown, firstVis, exactMatch, totalChoices);

    internal static void UiDropdownAnim(long elapsedTicks, long freq, float animSec, bool openedAbove, float itemH, out float slideY, out float animA)
    {
        float lsy = 0f, laa = 1f;
        _ = cxrs_ui_dropdown_anim(elapsedTicks, freq, animSec, openedAbove ? (byte)1 : (byte)0, itemH, &lsy, &laa);
        slideY = lsy; animA = laa;
    }

    // ---- Tooltip ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_tooltip_visible(byte hovering, long now, long since, long delayTicks);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_tooltip_alpha(RustTooltipState* st, long now, long delayTicks, long fadeInTicks, long fadeOutTicks);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_ui_tooltip_hover_since(long now, float shownAlpha, long delayTicks, long fadeInTicks);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_tooltip_tick(byte* shownAtTick, byte visible);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_tooltip_wrap_width(float limit, float clampRight, float pad);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_tooltip_place_box(float ax, float atop, float abottom, float widest, int lines, float lh, float pad, float clampR, float clampB, RustUiRectF* outRect);

    internal static bool UiTooltipVisible(bool hovering, long now, long since, long delayTicks)
        => cxrs_ui_tooltip_visible(hovering ? (byte)1 : (byte)0, now, since, delayTicks) != 0;

    internal static float UiTooltipAlpha(in RustTooltipState st, long now, long delayTicks, long fadeInTicks, long fadeOutTicks)
    {
        RustTooltipState copy = st;
        return cxrs_ui_tooltip_alpha(&copy, now, delayTicks, fadeInTicks, fadeOutTicks);
    }

    internal static long UiTooltipHoverSince(long now, float shownAlpha, long delayTicks, long fadeInTicks)
        => cxrs_ui_tooltip_hover_since(now, shownAlpha, delayTicks, fadeInTicks);

    internal static bool UiTooltipTick(ref byte shownAtTick, bool visible)
    {
        fixed (byte* p = &shownAtTick)
            return cxrs_ui_tooltip_tick(p, visible ? (byte)1 : (byte)0) != 0;
    }

    internal static float UiTooltipWrapWidth(float limit, float clampRight, float pad)
        => cxrs_ui_tooltip_wrap_width(limit, clampRight, pad);

    internal static RustUiRectF UiTooltipPlaceBox(float ax, float atop, float abottom, float widest, int lines, float lh, float pad, float clampR, float clampB)
    {
        RustUiRectF rect = default;
        _ = cxrs_ui_tooltip_place_box(ax, atop, abottom, widest, lines, lh, pad, clampR, clampB, &rect);
        return rect;
    }

    // ---- ScrollColumn ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_scroll_max_offset(float contentH, float h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_scroll_clamp(float offset, float contentH, float h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_scroll_travel(float h, float thumbH, byte native, float barW, float padY);

    internal static float UiScrollMaxOffset(float contentH, float h)
        => cxrs_ui_scroll_max_offset(contentH, h);

    internal static float UiScrollClamp(float offset, float contentH, float h)
        => cxrs_ui_scroll_clamp(offset, contentH, h);

    internal static float UiScrollTravel(float h, float thumbH, bool native, float barW, float padY)
        => cxrs_ui_scroll_travel(h, thumbH, native ? (byte)1 : (byte)0, barW, padY);

    // ---- ScrollColumn options (grip-inset track, bottom anchoring, held drag, jump-to-pointer, glide steps) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_scroll_tick_smooth_snap(float residual, float dt, float rate, float snap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_scroll_track_h(float h, float endInset);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_scroll_top_offset(float displayOff, float contentH, float h, byte bottom);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_scroll_thumb_track(float y, float trackH, float viewH, float contentH, float displayOff, byte native, float barW, float padY, float minNativeThumb, float minFlatThumb, byte bottom, float* outTop, float* outH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_scroll_step(float offset, float residual, float contentH, float h, float delta, byte smooth, float cap, float* outOffset, float* outResidual);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_scroll_mouse_wheel_anchored(float offset, float residual, float contentH, float h, int dy, float step, byte smooth, byte bottom, float capSteps, float* outOffset, float* outResidual);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_scroll_drag_move_ex(float current, float grabOff, float grabY, float my, float contentH, float h, float travel, byte bottom, byte hold);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_scroll_centre(float py, float y, float trackH, float viewH, float contentH, byte native, float barW, float padY, float minNativeThumb);

    internal static float UiScrollTickSmoothSnap(float residual, float dt, float rate, float snap)
        => cxrs_ui_scroll_tick_smooth_snap(residual, dt, rate, snap);

    internal static float UiScrollTrackH(float h, float endInset)
        => cxrs_ui_scroll_track_h(h, endInset);

    internal static float UiScrollTopOffset(float displayOff, float contentH, float h, bool bottom)
        => cxrs_ui_scroll_top_offset(displayOff, contentH, h, bottom ? (byte)1 : (byte)0);

    internal static bool UiScrollThumbTrack(float y, float trackH, float viewH, float contentH, float displayOff, bool native, float barW, float padY, float minNativeThumb, float minFlatThumb, bool bottom, out float top, out float thumbH)
    {
        float lt = 0f, lh = 0f;
        byte vis = cxrs_ui_scroll_thumb_track(y, trackH, viewH, contentH, displayOff, native ? (byte)1 : (byte)0, barW, padY, minNativeThumb, minFlatThumb, bottom ? (byte)1 : (byte)0, &lt, &lh);
        top = lt; thumbH = lh;
        return vis != 0;
    }

    internal static bool UiScrollStep(float offset, float residual, float contentH, float h, float delta, bool smooth, float cap, out float nextOffset, out float nextResidual)
    {
        float lo = offset, lr = residual;
        byte moved = cxrs_ui_scroll_step(offset, residual, contentH, h, delta, smooth ? (byte)1 : (byte)0, cap, &lo, &lr);
        nextOffset = lo; nextResidual = lr;
        return moved != 0;
    }

    internal static bool UiScrollMouseWheelAnchored(float offset, float residual, float contentH, float h, int dy, float step, bool smooth, bool bottom, float capSteps, out float nextOffset, out float nextResidual)
    {
        float lo = offset, lr = residual;
        byte moved = cxrs_ui_scroll_mouse_wheel_anchored(offset, residual, contentH, h, dy, step, smooth ? (byte)1 : (byte)0, bottom ? (byte)1 : (byte)0, capSteps, &lo, &lr);
        nextOffset = lo; nextResidual = lr;
        return moved != 0;
    }

    internal static float UiScrollDragMoveEx(float current, float grabOff, float grabY, float my, float contentH, float h, float travel, bool bottom, bool hold)
        => cxrs_ui_scroll_drag_move_ex(current, grabOff, grabY, my, contentH, h, travel, bottom ? (byte)1 : (byte)0, hold ? (byte)1 : (byte)0);

    internal static float UiScrollCentre(float py, float y, float trackH, float viewH, float contentH, bool native, float barW, float padY, float minNativeThumb)
        => cxrs_ui_scroll_centre(py, y, trackH, viewH, contentH, native ? (byte)1 : (byte)0, barW, padY, minNativeThumb);
}
