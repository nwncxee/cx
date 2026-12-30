using System;
using System.Runtime.InteropServices;

namespace CX.Framework;

// The CX HUD panels' C ABI (cx_ffi::services::action_queue and ::effects). Each struct mirrors its cx_core
// #[repr(C)] twin field for field; the panels' self-checks hold sizeof and every offset against the Rust side.

/// <summary>A span of UTF-8 bytes in the caller's snapshot string buffer (cx_core::services::hud_panel::TextSpan).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustHudTextSpan
{
    public uint Off;
    public uint Len;
}

/// <summary>Observed durations in ms (cx_core::services::hud_panel::DurationStats); Count 0 means nothing seen.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustHudDurationStats
{
    public uint Count;
    public uint LastMs;
    public uint MinMs;
    public uint MaxMs;
    public ulong TotalMs;
}

/// <summary>One engine queue button fed by hand to the model (cx_core AqSample, 24 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAqSample
{
    public ushort Kind;
    public ushort Group;
    public uint Target;
    public float PosX, PosY, PosZ;
    public byte Special;
    public byte Current;
    private byte _p0, _p1;
}

/// <summary>The action queue layout (cx_core AqLayout, 80 bytes). Overflow and AnimStyle are the shared
/// cx_core::services::hud_panel enums (<see cref="RustHost.HudOverflowGrow"/>, <see cref="RustHost.HudAnimNone"/>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAqLayout
{
    public uint Mode;
    public uint Direction;
    public float CellPx;
    public float RowH;
    public float Gap;
    public float Width;
    public uint MaxVisible;
    public uint History;
    public uint Wrap;
    public uint Overflow;
    public uint AnimStyle;
    public float EnterMs;
    public float ExitMs;
    public float SlideMs;
    public float TextPx;
    /// <summary>Space the rows may fill, relative to the anchor (min x, min y, max x, max y): see
    /// <c>HudPanelDraw.Room</c>. All zero is no limit.</summary>
    public float RoomX0, RoomY0, RoomX1, RoomY1;
    private uint _pad;
}

/// <summary>One action queue snapshot row (cx_core AqRow, 128 bytes). The rect is anchor-relative x, y, w, h.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAqRow
{
    public uint Id;
    public ushort Kind;
    public ushort Group;
    public uint Target;
    public uint Spell;
    public float PosX, PosY, PosZ;
    public uint Flags;
    public byte Exit;
    private byte _p0, _p1, _p2;
    public uint QueuedForMs;
    public uint ActiveMs;
    public uint ExpectedMs;
    public uint Samples;
    public float Progress;
    public float RectX, RectY, RectW, RectH;
    public float Alpha;
    public float Scale;
    public float Glow;
    public float Hover;
    public float Press;
    public float DistanceM;
    public RustHudTextSpan Name;
    public RustHudTextSpan Icon;
    public RustHudTextSpan SpellName;
    public RustHudTextSpan TargetName;
}

/// <summary>An action queue snapshot summary (cx_core AqFrame, 96 bytes). Bounds are min x, min y, max x, max y;
/// the pager and clip rects are anchor-relative x, y, w, h (zero size unless paging, or scrolling for the clip).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAqFrame
{
    public uint Rows;
    public uint Live;
    public uint Overflow;
    public uint History;
    public float MinX, MinY, MaxX, MaxY;
    public float MoreX, MoreY, MoreW, MoreH;
    public uint Page;
    public uint Pages;
    public float Scroll;
    public float ScrollMax;
    public float PagerX, PagerY, PagerW, PagerH;
    public float ClipX, ClipY, ClipW, ClipH;
}

/// <summary>One row with what was learned about its kind (cx_core AqDetail, 160 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAqDetail
{
    public RustAqRow Row;
    public RustHudDurationStats Stats;
    public uint AgeMs;
    private uint _p0;
}

public static unsafe partial class RustHost
{
    // Row flags (cx_core ROW_*).
    internal const uint AqCurrent = 1u << 0, AqSpecial = 1u << 1, AqPendingCancel = 1u << 2, AqHasPos = 1u << 3,
                        AqHasTarget = 1u << 4, AqHasEstimate = 1u << 5, AqStarted = 1u << 6, AqLeaving = 1u << 7,
                        AqHistory = 1u << 8, AqTargetGone = 1u << 9, AqHasDistance = 1u << 10, AqOverdue = 1u << 11,
                        AqHasSpell = 1u << 12, AqVisible = 1u << 13;
    // AqExit.
    internal const byte AqExitNone = 0, AqExitCompleted = 1, AqExitCancelled = 2, AqExitCleared = 3, AqExitDropped = 4;
    // AqMode and the shared Direction.
    internal const int AqModeStrip = 0, AqModeList = 1, AqModeFocus = 2, AqModeTicker = 3;
    internal const int HudDirRight = 0, HudDirLeft = 1, HudDirDown = 2, HudDirUp = 3;
    /// <summary>cx_core hud_panel DEFAULT_DIRECTION: both panels' <c>direction</c> default (a self-check holds it to
    /// <see cref="HudDefaultDirection"/>).</summary>
    internal const int HudDirDefault = HudDirRight;
    // The shared hud_panel AnimStyle and Overflow, and the page indicator's hit-test answers.
    internal const int HudAnimNone = 0, HudAnimFade = 1, HudAnimSlide = 2, HudAnimPop = 3, HudAnimSlideFade = 4;
    internal const int HudOverflowGrow = 0, HudOverflowFadeScroll = 1, HudOverflowPages = 2, HudOverflowCount = 3;
    internal const uint HudHitPagePrev = 0xFFFF_FFFE, HudHitPageNext = 0xFFFF_FFFD; // not-an-offset: hit-test sentinels past every row id
    /// <summary>cx_core HUD icon size: the default and the clamp both panels' <c>size</c> sliders share.</summary>
    internal const int HudIconPx = 40, HudIconPxMin = 16, HudIconPxMax = 128;
    /// <summary>Text cache namespaces the test seam seeds (host: action name, action icon, spell name, spell icon, target).</summary>
    internal const uint AqTextAction = 1, AqTextActionIcon = 2, AqTextSpell = 3, AqTextSpellIcon = 4, AqTextTarget = 5;
    /// <summary>cx_core NO_SPELL.</summary>
    internal const uint AqNoSpell = uint.MaxValue;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_actionqueue_init(nint hooks, nint frames);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_hud_default_direction();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hud_home_anchor(float vw, float vh, float* rows, float spanX, uint direction, float pad, float head,
                                                    float foot, float gap, byte above, float* avoid, float* outXy);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hud_panel_room(float vw, float vh, byte home, float ax, float ay, float pad, float head, float foot,
                                                   float gap, byte above, NuiSnapRect* bars, uint nBars, float spanX0, float spanX1,
                                                   float* outRoom);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hud_place_head(float bodyY, float bodyH, float head, float reach, float vh, byte held, float* outY);

    /// <summary>Where a HUD panel's body and header go (Rust <c>hud_panel::place_head</c>): the body's top, and true when
    /// the header hangs below it. <paramref name="held"/> is the header's side during a drag, null otherwise.</summary>
    internal static bool HudPlaceHead(float bodyY, float bodyH, float head, float reach, float vh, bool? held, out float y)
    {
        float at = bodyY;
        bool below = cxrs_hud_place_head(bodyY, bodyH, head, reach, vh, held is bool b ? (b ? (byte)1 : (byte)0) : byte.MaxValue, &at) != 0;
        y = at;
        return below;
    }

    /// <summary>The way both HUD panels grow until you pick one, as Rust has it.</summary>
    internal static int HudDefaultDirection() => (int)cxrs_hud_default_direction();

    /// <summary>Where an unplaced HUD panel puts its anchor: centred on its rows (or on <paramref name="spanX"/>) just
    /// above or below the middle, stepped sideways clear of the avoid rect (the chat window's first place).</summary>
    internal static void HudHomeAnchor(int vw, int vh, float minX, float minY, float maxX, float maxY, float spanX, int direction,
                                       float pad, float head, float foot, float gap, bool above,
                                       float avoidX, float avoidY, float avoidW, float avoidH, out float ax, out float ay)
    {
        float* rows = stackalloc float[4] { minX, minY, maxX, maxY };
        float* avoid = stackalloc float[4] { avoidX, avoidY, avoidW, avoidH };
        float* xy = stackalloc float[2];
        if (cxrs_hud_home_anchor(vw, vh, rows, spanX, (uint)Math.Max(direction, 0), pad, head, foot, gap, above ? (byte)1 : (byte)0, avoid, xy) == 0)
        {
            ax = vw / 2f; ay = vh / 2f;
            return;
        }
        ax = xy[0]; ay = xy[1];
    }

    /// <summary>The room a HUD panel's rows may fill, relative to its anchor (Rust <c>hud_panel::panel_room</c>): the
    /// screen less the panel's pad, head and foot, short of the nearest of &lt;paramref name="bars"/&gt; (the quickbar, or each
    /// loose row) where it lies past the anchor across the panel's last x span; at home, the band the home anchor keeps. All
    /// zero (no limit) on failure.</summary>
    internal static void HudPanelRoom(int vw, int vh, bool home, float ax, float ay, float pad, float head, float foot, float gap,
                                      bool above, ReadOnlySpan<NuiSnapRect> bars, float spanX0, float spanX1,
                                      out float x0, out float y0, out float x1, out float y1)
    {
        float* room = stackalloc float[4];
        byte ok;
        fixed (NuiSnapRect* pb = bars)
            ok = cxrs_hud_panel_room(vw, vh, home ? (byte)1 : (byte)0, ax, ay, pad, head, foot, gap, above ? (byte)1 : (byte)0, pb,
                                     (uint)bars.Length, spanX0, spanX1, room);
        if (ok == 0)
        {
            x0 = y0 = x1 = y1 = 0f;
            return;
        }
        x0 = room[0]; y0 = room[1]; x1 = room[2]; y1 = room[3];
    }
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_actionqueue_default_layout(float uiScale, float textPx, RustAqLayout* outLayout);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_actionqueue_wheel(float notches);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_actionqueue_page(int delta);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_actionqueue_set_preview(byte on);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_actionqueue_test_preview(ushort* actions, uint nActions, uint* spells, uint nSpells, ulong nowMs);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_actionqueue_snapshot(RustAqLayout* layout, float motion, RustAqRow* rows, uint cap,
                                                         byte* strbuf, uint strCap, RustAqFrame* outFrame, uint* outStrNeed);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_actionqueue_cancel(uint id);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_actionqueue_cancel_after(uint id);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_actionqueue_cancel_all();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_actionqueue_hover(uint id);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_actionqueue_press(uint id);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_actionqueue_hit_test(float x, float y);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_actionqueue_detail(uint id, RustAqDetail* outDetail);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_actionqueue_forget_learned();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_actionqueue_invalidate_text();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_actionqueue_reset_for_test();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_actionqueue_test_inject(RustAqSample* samples, uint n, ulong nowMs);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_actionqueue_test_release();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_actionqueue_test_text(uint ns, uint id, byte* text, uint len);

    /// <summary>Install the queue panel's hooks and frame poll; false when a required symbol is missing.</summary>
    internal static bool ActionQueueInit(HookService hooks)
        => cxrs_actionqueue_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;

    /// <summary>The layout the actionqueue knobs ask for at <paramref name="uiScale"/>, rows sized for text of
    /// <paramref name="textPx"/> (at UI scale; 0 = the 14 px fallback).</summary>
    internal static RustAqLayout ActionQueueDefaultLayout(float uiScale, float textPx)
    {
        RustAqLayout l = default;
        cxrs_actionqueue_default_layout(uiScale, textPx, &l);
        return l;
    }

    /// <summary>Scroll by wheel notches (positive = toward later rows), or turn a page under Pages; false when the
    /// panel does not scroll.</summary>
    internal static bool ActionQueueWheel(float notches) => cxrs_actionqueue_wheel(notches) != 0;
    /// <summary>Turn <paramref name="delta"/> pages; false when nothing pages.</summary>
    internal static bool ActionQueuePage(int delta) => cxrs_actionqueue_page(delta) != 0;
    /// <summary>The scripted preview on or off; false when turning it on found no usable rows in actions.2da.</summary>
    internal static bool ActionQueueSetPreview(bool on) => cxrs_actionqueue_set_preview(on ? (byte)1 : (byte)0) != 0;

    /// <summary>Lay out and animate the queue into <paramref name="rows"/> and their text into <paramref name="strbuf"/>;
    /// returns rows written. <paramref name="strNeed"/> above the buffer's length means the text was cut: grow it.</summary>
    internal static int ActionQueueSnapshot(in RustAqLayout layout, float motion, Span<RustAqRow> rows, Span<byte> strbuf,
                                            out RustAqFrame frame, out uint strNeed)
    {
        RustAqFrame f = default;
        uint need = 0, n;
        RustAqLayout l = layout;
        fixed (RustAqRow* r = rows)
        fixed (byte* s = strbuf)
            n = cxrs_actionqueue_snapshot(&l, motion, r, (uint)rows.Length, s, (uint)strbuf.Length, &f, &need);
        frame = f;
        strNeed = need;
        return (int)n;
    }

    internal static uint ActionQueueCancel(uint id) => cxrs_actionqueue_cancel(id);
    internal static uint ActionQueueCancelAfter(uint id) => cxrs_actionqueue_cancel_after(id);
    internal static uint ActionQueueCancelAll() => cxrs_actionqueue_cancel_all();
    internal static void ActionQueueHover(uint id) => cxrs_actionqueue_hover(id);
    internal static void ActionQueuePress(uint id) => cxrs_actionqueue_press(id);
    /// <summary>The visible row under an anchor-relative point, 0 for none.</summary>
    internal static uint ActionQueueHitTest(float x, float y) => cxrs_actionqueue_hit_test(x, y);

    internal static bool ActionQueueDetail(uint id, out RustAqDetail detail)
    {
        RustAqDetail d = default;
        bool ok = cxrs_actionqueue_detail(id, &d) != 0;
        detail = d;
        return ok;
    }

    internal static void ActionQueueForgetLearned() => cxrs_actionqueue_forget_learned();
    internal static void ActionQueueInvalidateText() => cxrs_actionqueue_invalidate_text();
    internal static void ActionQueueResetForTest() => cxrs_actionqueue_reset_for_test();

    internal static bool ActionQueueTestInject(ReadOnlySpan<RustAqSample> samples, ulong nowMs)
    {
        fixed (RustAqSample* p = samples)
            return cxrs_actionqueue_test_inject(p, (uint)samples.Length, nowMs) != 0;
    }

    internal static void ActionQueueTestRelease() => cxrs_actionqueue_test_release();

    /// <summary>Test seam: hold the panel and drive the preview script at <paramref name="nowMs"/> from its start,
    /// with these actions.2da rows and spell ids standing in for the table picks.</summary>
    internal static bool ActionQueueTestPreview(ReadOnlySpan<ushort> actions, ReadOnlySpan<uint> spells, ulong nowMs)
    {
        fixed (ushort* a = actions)
        fixed (uint* s = spells)
            return cxrs_actionqueue_test_preview(a, (uint)actions.Length, s, (uint)spells.Length, nowMs) != 0;
    }

    internal static bool ActionQueueTestText(uint ns, uint id, ReadOnlySpan<byte> text)
    {
        fixed (byte* p = text)
            return cxrs_actionqueue_test_text(ns, id, p, (uint)text.Length) != 0;
    }
}
