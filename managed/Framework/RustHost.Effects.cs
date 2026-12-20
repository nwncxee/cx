using System;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>One engine effect button fed by hand to the model (cx_core EfSample, 12 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustEfSample
{
    public uint IconId;
    public byte Flashing;
    private byte _p0, _p1, _p2;
    public uint SortKey;
}

/// <summary>The effects layout (cx_core EfLayout, 88 bytes). PulseMs 0 holds the expiring pulse steady.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustEfLayout
{
    public uint Mode;
    public uint Sort;
    public uint Direction;
    public float CellPx;
    public float RowH;
    public float Gap;
    public float Width;
    public uint Wrap;
    public uint MaxVisible;
    public uint LingerMs;
    public uint Overflow;
    public uint AnimStyle;
    public float EnterMs;
    public float ExitMs;
    public float SlideMs;
    public float PulseMs;
    public float TextPx;
    /// <summary>Space the rows may fill, relative to the anchor (min x, min y, max x, max y): see
    /// <c>HudPanelDraw.Room</c>. All zero is no limit.</summary>
    public float RoomX0, RoomY0, RoomX1, RoomY1;
    private uint _pad;
}

/// <summary>One effects snapshot row (cx_core EfRow, 104 bytes). The rect is anchor-relative x, y, w, h.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustEfRow
{
    public uint Id;
    public uint IconId;
    public uint Flags;
    public uint SortKey;
    public uint AgeMs;
    public uint SeenMs;
    public uint FlashMs;
    public uint Refreshes;
    public uint RemainingMs;
    public uint ExpectedMs;
    public uint Samples;
    public float Progress;
    public float RectX, RectY, RectW, RectH;
    public float Alpha;
    public float Scale;
    public float Glow;
    public float Pulse;
    public float Hover;
    public float Press;
    public RustHudTextSpan Name;
    public RustHudTextSpan Icon;
}

/// <summary>An effects snapshot summary (cx_core EfFrame, 104 bytes). Bounds are min x, min y, max x, max y; the
/// pager and clip rects are anchor-relative x, y, w, h (zero size unless paging, or scrolling for the clip).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustEfFrame
{
    public uint Rows;
    public uint Live;
    public uint Hidden;
    public uint Overflow;
    public uint Ghosts;
    public uint Dropped;
    public float MinX, MinY, MaxX, MaxY;
    public float MoreX, MoreY, MoreW, MoreH;
    public uint Page;
    public uint Pages;
    public float Scroll;
    public float ScrollMax;
    public float PagerX, PagerY, PagerW, PagerH;
    public float ClipX, ClipY, ClipW, ClipH;
}

/// <summary>One row with its learned lifetime and flash lead (cx_core EfDetail, 152 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustEfDetail
{
    public RustEfRow Row;
    public RustHudDurationStats Lifetime;
    public RustHudDurationStats FlashLead;
}

public static unsafe partial class RustHost
{
    // Row flags (cx_core EF_*).
    internal const uint EfFlashing = 1u << 0, EfSinceKnown = 1u << 1, EfFlashStartSeen = 1u << 2, EfHasEstimate = 1u << 3,
                        EfEstFromFlash = 1u << 4, EfOverdue = 1u << 5, EfExpired = 1u << 6, EfGrace = 1u << 7,
                        EfRefreshed = 1u << 8, EfVisible = 1u << 9, EfCleared = 1u << 10;
    // EfMode and EfSort.
    internal const int EfModeIcons = 0, EfModeList = 1, EfModeBars = 2, EfModeText = 3;
    internal const int EfSortArrival = 0, EfSortNewest = 1, EfSortName = 2, EfSortExpiring = 3;
    /// <summary>Text cache namespaces the test seam seeds (host: effect name, effect icon).</summary>
    internal const uint EfTextName = 1, EfTextIcon = 2;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_effects_init(nint hooks, nint frames);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_effects_default_layout(float uiScale, float textPx, RustEfLayout* outLayout);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_effects_wheel(float notches);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_effects_page(int delta);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_effects_set_preview(byte on);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_effects_test_preview(uint* icons, uint n, ulong nowMs);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_effects_snapshot(RustEfLayout* layout, float motion, RustEfRow* rows, uint cap,
                                                     byte* strbuf, uint strCap, RustEfFrame* outFrame, uint* outStrNeed);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_effects_set_hidden(byte* list, uint len);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_effects_hover(uint id);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_effects_press(uint id);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_effects_hit_test(float x, float y);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_effects_detail(uint id, RustEfDetail* outDetail);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_effects_forget_learned();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_effects_invalidate_text();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_effects_reset_for_test();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_effects_test_inject(RustEfSample* samples, uint n, ulong nowMs);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_effects_test_tick(float dtMs, float motion);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_effects_test_release();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_effects_test_text(uint ns, uint id, byte* text, uint len);

    /// <summary>Install the effects panel's hooks and frame poll; false when a required symbol is missing.</summary>
    internal static bool EffectsInit(HookService hooks)
        => cxrs_effects_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;

    /// <summary>The layout the effects knobs ask for at <paramref name="uiScale"/>, rows sized for text of
    /// <paramref name="textPx"/> (at UI scale; 0 = the 14 px fallback).</summary>
    internal static RustEfLayout EffectsDefaultLayout(float uiScale, float textPx)
    {
        RustEfLayout l = default;
        cxrs_effects_default_layout(uiScale, textPx, &l);
        return l;
    }

    /// <summary>Scroll by wheel notches (positive = toward later rows), or turn a page under Pages; false when the
    /// panel does not scroll.</summary>
    internal static bool EffectsWheel(float notches) => cxrs_effects_wheel(notches) != 0;
    /// <summary>Turn <paramref name="delta"/> pages; false when nothing pages.</summary>
    internal static bool EffectsPage(int delta) => cxrs_effects_page(delta) != 0;
    /// <summary>The scripted preview on or off; false when turning it on found no usable rows in effecticons.2da.</summary>
    internal static bool EffectsSetPreview(bool on) => cxrs_effects_set_preview(on ? (byte)1 : (byte)0) != 0;

    /// <summary>Lay out and animate the effects into <paramref name="rows"/> and their text into <paramref name="strbuf"/>;
    /// returns rows written. <paramref name="strNeed"/> above the buffer's length means the text was cut: grow it.</summary>
    internal static int EffectsSnapshot(in RustEfLayout layout, float motion, Span<RustEfRow> rows, Span<byte> strbuf,
                                        out RustEfFrame frame, out uint strNeed)
    {
        RustEfFrame f = default;
        uint need = 0, n;
        RustEfLayout l = layout;
        fixed (RustEfRow* r = rows)
        fixed (byte* s = strbuf)
            n = cxrs_effects_snapshot(&l, motion, r, (uint)rows.Length, s, (uint)strbuf.Length, &f, &need);
        frame = f;
        strNeed = need;
        return (int)n;
    }

    /// <summary>Hand the effects.hidden text to the model; returns how many icon ids it kept.</summary>
    internal static uint EffectsSetHidden(ReadOnlySpan<byte> list)
    {
        fixed (byte* p = list)
            return cxrs_effects_set_hidden(p, (uint)list.Length);
    }

    internal static void EffectsHover(uint id) => cxrs_effects_hover(id);
    /// <summary>Animate a press and send the stock effect-icon click (none under the preview); returns the icon id, 0
    /// for no row.</summary>
    internal static uint EffectsPress(uint id) => cxrs_effects_press(id);
    /// <summary>The visible row under an anchor-relative point, 0 for none.</summary>
    internal static uint EffectsHitTest(float x, float y) => cxrs_effects_hit_test(x, y);

    internal static bool EffectsDetail(uint id, out RustEfDetail detail)
    {
        RustEfDetail d = default;
        bool ok = cxrs_effects_detail(id, &d) != 0;
        detail = d;
        return ok;
    }

    internal static void EffectsForgetLearned() => cxrs_effects_forget_learned();
    internal static void EffectsInvalidateText() => cxrs_effects_invalidate_text();
    internal static void EffectsResetForTest() => cxrs_effects_reset_for_test();

    internal static bool EffectsTestInject(ReadOnlySpan<RustEfSample> samples, ulong nowMs)
    {
        fixed (RustEfSample* p = samples)
            return cxrs_effects_test_inject(p, (uint)samples.Length, nowMs) != 0;
    }

    internal static void EffectsTestTick(float dtMs, float motion) => cxrs_effects_test_tick(dtMs, motion);
    internal static void EffectsTestRelease() => cxrs_effects_test_release();

    /// <summary>Test seam: hold the panel and drive the preview script at <paramref name="nowMs"/> from its start,
    /// with these effecticons.2da rows standing in for the table picks (each sorts by its own id).</summary>
    internal static bool EffectsTestPreview(ReadOnlySpan<uint> icons, ulong nowMs)
    {
        fixed (uint* p = icons)
            return cxrs_effects_test_preview(p, (uint)icons.Length, nowMs) != 0;
    }

    internal static bool EffectsTestText(uint ns, uint id, ReadOnlySpan<byte> text)
    {
        fixed (byte* p = text)
            return cxrs_effects_test_text(ns, id, p, (uint)text.Length) != 0;
    }
}
