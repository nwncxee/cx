using System;
using System.Runtime.CompilerServices;
using System.Text;
using CX.Framework;
using CX.Ui;

namespace CX.Services.ActionQueue;

/// <summary>Self-check for the action queue bridge: the FFI structs match cx_core byte for byte, the knobs match the
/// Rust enums and clamps, and a hand-fed queue comes back with the rows, flags, text spans, mode layouts, overflow
/// windows (count, grow, fade and scroll, pages), hit test and learned durations written out below by hand. The scripted
/// preview runs on its own model from made-up table rows.</summary>
internal static class ActionQueueSelfCheck
{
    private const ushort KindCast = 3, KindAttack = 15;

    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "ActionQueue.SelfCheck");
        Layouts(check);
        Knobs(check);
        Anchoring(check);
        Helpers(check);
        try
        {
            RustHost.ActionQueueResetForTest();
            Modes(check);
            RustHost.ActionQueueResetForTest();
            Overflows(check);
            RustHost.ActionQueueResetForTest();
            Preview(check);
            RustHost.ActionQueueResetForTest();
            Learning(check);
            RustHost.ActionQueueResetForTest();
            Text(check);
        }
        finally
        {
            RustHost.ActionQueueTestRelease();
            RustHost.ActionQueueResetForTest();
        }
        log.Info(check.Ok ? "ActionQueue.SelfCheck: passed" : "ActionQueue.SelfCheck: FAILED");
    }

    private static int Off<TS, TF>(ref TS s, ref TF f) where TS : struct where TF : struct
        => (int)Unsafe.ByteOffset(ref Unsafe.As<TS, byte>(ref s), ref Unsafe.As<TF, byte>(ref f));

    /// <summary>Sizes and offsets as cx_core lays them out (repr(C)).</summary>
    private static void Layouts(Checker check)
    {
        check.Expect(Unsafe.SizeOf<RustHudTextSpan>() == 8, "TextSpan is 8 bytes");
        check.Expect(Unsafe.SizeOf<RustHudDurationStats>() == 24, "DurationStats is 24 bytes");
        check.Expect(Unsafe.SizeOf<RustAqSample>() == 24, "AqSample is 24 bytes");
        check.Expect(Unsafe.SizeOf<RustAqLayout>() == 80, "AqLayout is 80 bytes");
        check.Expect(Unsafe.SizeOf<RustAqRow>() == 128, "AqRow is 128 bytes");
        check.Expect(Unsafe.SizeOf<RustAqFrame>() == 96, "AqFrame is 96 bytes");
        check.Expect(Unsafe.SizeOf<RustAqDetail>() == 160, "AqDetail is 160 bytes");
        RustAqSample s = default;
        check.Expect(Off(ref s, ref s.Target) == 4 && Off(ref s, ref s.PosX) == 8 && Off(ref s, ref s.Special) == 20
                     && Off(ref s, ref s.Current) == 21, "AqSample offsets: target 4, pos 8, special 20, current 21");
        RustAqLayout l = default;
        check.Expect(Off(ref l, ref l.CellPx) == 8 && Off(ref l, ref l.Width) == 20 && Off(ref l, ref l.History) == 28
                     && Off(ref l, ref l.Wrap) == 32 && Off(ref l, ref l.Overflow) == 36 && Off(ref l, ref l.AnimStyle) == 40
                     && Off(ref l, ref l.EnterMs) == 44 && Off(ref l, ref l.SlideMs) == 52 && Off(ref l, ref l.TextPx) == 56
                     && Off(ref l, ref l.RoomX0) == 60 && Off(ref l, ref l.RoomY1) == 72,
                     "AqLayout offsets: cell 8, width 20, history 28, wrap 32, overflow 36, anim 40, enter 44, slide 52, text 56, room 60..72");
        RustAqRow r = default;
        check.Expect(Off(ref r, ref r.Kind) == 4 && Off(ref r, ref r.Target) == 8 && Off(ref r, ref r.Spell) == 12
                     && Off(ref r, ref r.PosX) == 16 && Off(ref r, ref r.Flags) == 28 && Off(ref r, ref r.Exit) == 32
                     && Off(ref r, ref r.QueuedForMs) == 36 && Off(ref r, ref r.ExpectedMs) == 44 && Off(ref r, ref r.Progress) == 52
                     && Off(ref r, ref r.RectX) == 56 && Off(ref r, ref r.Alpha) == 72 && Off(ref r, ref r.Press) == 88
                     && Off(ref r, ref r.DistanceM) == 92 && Off(ref r, ref r.Name) == 96 && Off(ref r, ref r.Icon) == 104
                     && Off(ref r, ref r.SpellName) == 112 && Off(ref r, ref r.TargetName) == 120,
                     "AqRow offsets match cx_core");
        RustAqFrame f = default;
        check.Expect(Off(ref f, ref f.History) == 12 && Off(ref f, ref f.MinX) == 16 && Off(ref f, ref f.MoreX) == 32
                     && Off(ref f, ref f.Page) == 48 && Off(ref f, ref f.Pages) == 52 && Off(ref f, ref f.Scroll) == 56
                     && Off(ref f, ref f.ScrollMax) == 60 && Off(ref f, ref f.PagerX) == 64 && Off(ref f, ref f.PagerH) == 76,
                     "AqFrame offsets: history 12, bounds 16, more 32, page 48, pages 52, scroll 56, scroll max 60, pager 64..76");
        RustAqDetail d = default;
        check.Expect(Off(ref d, ref d.Stats) == 128 && Off(ref d, ref d.AgeMs) == 152, "AqDetail offsets: stats 128, age 152");
        RustHudDurationStats st = default;
        check.Expect(Off(ref st, ref st.MaxMs) == 12 && Off(ref st, ref st.TotalMs) == 16, "DurationStats offsets: max 12, total 16");
    }

    /// <summary>The knobs Rust reads by name hold the values and ranges its enums and clamps expect.</summary>
    private static void Knobs(Checker check)
    {
        check.Expect(ActionQueueKnobs.Mode.Values.AsSpan().SequenceEqual(new[] { RustHost.AqModeStrip, RustHost.AqModeList, RustHost.AqModeFocus, RustHost.AqModeTicker }),
                     "mode values are AqMode Strip, List, Focus, Ticker");
        check.Expect(ActionQueueService.ModeNames.Length == 4 && ActionQueueKnobs.Mode.Choices.Length == 4, "four mode names");
        check.Expect(ActionQueueKnobs.Direction.Values.AsSpan().SequenceEqual(new[] { RustHost.HudDirRight, RustHost.HudDirLeft, RustHost.HudDirDown, RustHost.HudDirUp }),
                     "direction values are Right, Left, Down, Up");
        check.Expect(ActionQueueKnobs.Direction.Default == RustHost.HudDirDefault && RustHost.HudDefaultDirection() == RustHost.HudDirDefault
                     && RustHost.HudDirDefault == RustHost.HudDirRight, "both panels grow right by default, as Rust has it");
        check.Expect(ActionQueueKnobs.IconPx.Min == RustHost.HudIconPxMin && ActionQueueKnobs.IconPx.Max == RustHost.HudIconPxMax
                     && ActionQueueKnobs.IconPx.Default == RustHost.HudIconPx && RustHost.HudIconPxMin == 16 && RustHost.HudIconPxMax == 128
                     && RustHost.HudIconPx == 40, "size slider is 16..128 (the Rust clamp), 40 by default");
        check.Expect(ActionQueueKnobs.Overflow.Values.AsSpan().SequenceEqual(new[] { 0, 1, 2, 3 }) && ActionQueueKnobs.Overflow.Default == RustHost.HudOverflowCount,
                     "overflow values are Overflow Grow, FadeScroll, Pages, Count; the queue counts by default");
        check.Expect(ActionQueueKnobs.Motion.AnimStyle.Values.AsSpan().SequenceEqual(new[] { 0, 1, 2, 3, 4 }) && ActionQueueKnobs.Motion.AnimStyle.Default == RustHost.HudAnimPop,
                     "anim values are AnimStyle None, Fade, Slide, Pop, SlideFade; Pop by default");
        check.Expect(ActionQueueKnobs.Wrap.Min == 0 && ActionQueueKnobs.Wrap.Default == 0, "wrap from 0 (one line), one line by default");
        check.Expect(ActionQueueKnobs.Preview.SessionOnly && !ActionQueueKnobs.Preview.Default && !ServerPolicy.Holdable(ActionQueueKnobs.Preview),
                     "preview starts off, is never saved and no server may hold it");
        check.Expect(ActionQueueKnobs.Max.Min == 0 && ActionQueueKnobs.History.Min == 0 && ActionQueueKnobs.History.Max == 32,
                     "max from 0, history 0..32 (HISTORY_CAP)");
        check.Expect(ActionQueueKnobs.Backdrop.Values.Length == 3, "backdrop: None, Subtle, Panel");
        check.Expect(!ActionQueueKnobs.Enabled.Default && ActionQueueKnobs.HideStock.Default, "master off by default, hidestock on");
        RustAqLayout l = RustHost.ActionQueueDefaultLayout(2f, 10f);
        check.Expect(l.Mode == (uint)ActionQueueKnobs.Mode.V && l.Direction == (uint)ActionQueueKnobs.Direction.V,
                     "default layout reads mode and direction");
        check.Expect(l.CellPx == Math.Clamp(ActionQueueKnobs.IconPx.V, 16, 128) * 2f && l.RowH == l.CellPx * 0.8f && l.Width == 480f,
                     "default layout: cell = size x scale, row = 0.8 cell, width 240 x scale");
        check.Expect(l.MaxVisible == (uint)ActionQueueKnobs.Max.V && l.History == (uint)ActionQueueKnobs.History.V,
                     "default layout reads max and history");
        check.Expect(l.Wrap == (uint)ActionQueueKnobs.Wrap.V && l.Overflow == (uint)ActionQueueKnobs.Overflow.V
                     && l.AnimStyle == (uint)ActionQueueKnobs.Motion.AnimStyle.V && l.EnterMs == ActionQueueKnobs.Motion.EnterMs.V
                     && l.ExitMs == ActionQueueKnobs.Motion.ExitMs.V && l.SlideMs == ActionQueueKnobs.Motion.SlideMs.V && l.TextPx == 10f,
                     "default layout reads wrap, overflow, animation and the text size");
        RustAqLayout big = RustHost.ActionQueueDefaultLayout(2f, 400f);
        check.Expect(big.RowH == 640f && big.Width == 5600f, "rows grow with the text: 1.6 lines tall, 14 ems wide");
    }

    /// <summary>The panel anchors the corner it grows from, a point with no size, so Auto takes the nearest of the nine
    /// points by thirds of the screen; an unplaced panel keeps its home and a picked point pins it where it stands.</summary>
    private static void Anchoring(Checker check)
    {
        check.Expect(ActionQueueKnobs.Anchor.Key == "actionqueue.anchor" && ActionQueueKnobs.Anchor.Default == UiAnchor.ModeAuto
                     && ActionQueueKnobs.Anchor.Tier == Tier.Advanced && ServerPolicy.Holdable(ActionQueueKnobs.Anchor)
                     && ReferenceEquals(ActionQueueKnobs.Placement.AnchorMode, ActionQueueKnobs.Anchor),
                     "anchor is actionqueue.anchor, Auto, Advanced, server-holdable, and the placement's own mode");
        var g = new KnobGroup("cx-aqanchor", "Interface", "Anchor check", null, null, true, Effect.Live, null, null, "", register: false);
        var place = new WindowPlacement(g, anchor: HudPanelKnobs.Anchor(g, static () => { }));

        // Given a panel never moved, when the screen grows, then it stays at the home it is handed.
        place.EnsureAnchored(1280, 720, 0f, 0f);
        place.ResolvePosition(1920, 1080, 0f, 0f, 960f, 480f, out float hx, out float hy);
        check.Expect(!place.IsPlaced && !place.HasAnchor && hx == 960f && hy == 480f, $"unplaced: no anchor, the home stands ({hx},{hy})");

        // Given the growth corner dropped at (1180, 650) in 1280 x 720 (last thirds both ways), when the screen
        // becomes 1920 x 1080, then it keeps 100 px from the right and 70 px from the bottom.
        place.SavePosition(1180f, 650f, 0f, 0f, 1280, 720);
        place.ResolvePosition(1920, 1080, 0f, 0f, 0f, 0f, out float bx, out float by);
        check.Expect(place.AnchorPoint.V == "br" && place.OffX.V == -100f && place.OffY.V == -70f && bx == 1820f && by == 1010f,
                     $"bottom right: {place.AnchorPoint.V} {place.OffX.V},{place.OffY.V} resolves at ({bx},{by})");

        // Given it dropped at (640, 300), the middle thirds, then it keeps to the centre: 0 across, 60 px above it.
        place.SavePosition(640f, 300f, 0f, 0f, 1280, 720);
        place.ResolvePosition(1920, 1080, 0f, 0f, 0f, 0f, out float cx, out float cy);
        check.Expect(place.AnchorPoint.V == "c" && place.OffX.V == 0f && place.OffY.V == -60f && cx == 960f && cy == 480f,
                     $"centre: {place.AnchorPoint.V} {place.OffX.V},{place.OffY.V} resolves at ({cx},{cy})");

        // Given the top left picked while it stands there, then it does not move, and holds that spot on any screen.
        place.AnchorMode.Set("tl");
        place.Reanchor(640f, 300f, 0f, 0f, 1280, 720);
        place.ResolvePosition(1920, 1080, 0f, 0f, 0f, 0f, out float tx, out float ty);
        check.Expect(place.AnchorPoint.V == "tl" && place.OffX.V == 640f && place.OffY.V == 300f && tx == 640f && ty == 300f,
                     $"picked top left pins the spot: {place.AnchorPoint.V} {place.OffX.V},{place.OffY.V} resolves at ({tx},{ty})");

        place.Reset();
        check.Expect(!place.IsPlaced && place.AnchorMode.V == UiAnchor.ModeAuto && !place.HasAnchor, "reset returns to the home and Auto");
    }

    private static void Helpers(Checker check)
    {
        Span<char> buf = stackalloc char[16];
        check.Expect(buf[..HudPanelDraw.Duration(buf, 0, 4200)].SequenceEqual("4.2s"), "4200 ms reads 4.2s");
        check.Expect(buf[..HudPanelDraw.Duration(buf, 0, 42_000)].SequenceEqual("42s"), "42000 ms reads 42s");
        check.Expect(buf[..HudPanelDraw.Duration(buf, 0, 185_000)].SequenceEqual("3:05"), "185000 ms reads 3:05");
        check.Expect(buf[..HudPanelDraw.Duration(buf, 0, 3_900_000)].SequenceEqual("1h05m"), "3900000 ms reads 1h05m");
        byte[] small = new byte[4];
        check.Expect(ReferenceEquals(HudPanelDraw.Grown(small, 4), small), "a buffer that held everything stays");
        check.Expect(HudPanelDraw.Grown(small, 5).Length == 8 && HudPanelDraw.Grown(small, 100).Length == 100,
                     "a short buffer grows to max(need, twice)");
        float grip = HudPanelDraw.HeadH(0f, locked: false);
        PanelHead mid = HudPanelDraw.PlaceHead(300f, 40f, 20f, false, 720, null), top = HudPanelDraw.PlaceHead(grip, 40f, 0f, false, 720, null);
        check.Expect(!mid.Below && mid.BodyY == 300f && mid.WindowY == 280f - grip && mid.TagY == mid.WindowY && mid.GripY == 280f + 20f - grip
                     && mid.WindowH == 60f + grip && mid.Holds(299f) && !mid.Holds(300f), "a panel's tag and grip sit above it where there is room");
        check.Expect(top.Below && top.BodyY == 0f && top.WindowY == 0f && top.GripY == 40f && top.WindowH == 40f + grip && top.Holds(40f) && !top.Holds(39f),
                     "a panel whose grip met the top edge sits flush with it, the grip underneath");
        PanelHead locked = HudPanelDraw.PlaceHead(grip, 40f, 0f, true, 720, null);
        check.Expect(locked.BodyY == top.BodyY && locked.H == 0f, "locking a panel at the top does not move it");
        PanelHead drag = HudPanelDraw.PlaceHead(1f, 40f, 0f, false, 720, mid);
        check.Expect(!drag.Below && drag.BodyY == 0f && drag.DragMargins.T == -grip && drag.DragMargins.B == 0f, "a dragged panel keeps its grip on the side it was taken by");
        check.Expect(ActionQueueService.ExitWord(RustHost.AqExitCompleted) == "done" && ActionQueueService.ExitWord(RustHost.AqExitCancelled) == "cancelled"
                     && ActionQueueService.ExitWord(RustHost.AqExitCleared) == "cleared" && ActionQueueService.ExitWord(RustHost.AqExitDropped) == "dropped",
                     "exit words");
        CascadeItem[] c = ActionQueueService.Choices(ActionQueueService.ModeNames, 2, 100);
        check.Expect(c.Length == 4 && c[2].Label == "• Focus" && c[0].Label == "Icon strip" && c[3].Tag is 103,
                     "a choice submenu marks the current one and tags base + index");
        var icons = new HudPanelDraw.ResrefCache(2);
        string? a = icons.Get("ir_cast"u8);
        check.Expect(a == "ir_cast" && ReferenceEquals(icons.Get("ir_cast"u8), a) && icons.Get(default) == null,
                     "the resref cache hands back the same string and null for no icon");
    }

    private static RustAqSample S(ushort kind, ushort group, bool current, bool special = false)
        => new() { Kind = kind, Group = group, Target = 0x7f000000, Current = (byte)(current ? 1 : 0), Special = (byte)(special ? 1 : 0) };

    private static RustAqLayout L(int mode, int dir, uint max = 0, uint history = 5, int overflow = RustHost.HudOverflowCount)
        => new() { Mode = (uint)mode, Direction = (uint)dir, CellPx = 40f, RowH = 32f, Gap = 4f, Width = 200f, MaxVisible = max, History = history,
                   Overflow = (uint)overflow, AnimStyle = RustHost.HudAnimPop, EnterMs = 220f, ExitMs = 320f, SlideMs = 300f, TextPx = 14f };

    private static readonly byte[] Buf = new byte[1024];

    private static int Snap(in RustAqLayout l, RustAqRow[] rows, out RustAqFrame f)
        => RustHost.ActionQueueSnapshot(in l, 0f, rows, Buf, out f, out _);

    private static bool Rect(in RustAqRow r, float x, float y, float w, float h)
        => r.RectX == x && r.RectY == y && r.RectW == w && r.RectH == h;

    /// <summary>Three queued actions (cast, attack, special attack) through every mode and two directions.</summary>
    private static void Modes(Checker check)
    {
        var rows = new RustAqRow[16];
        check.Expect(RustHost.ActionQueueTestInject(new[] { S(KindCast, 1, true), S(KindAttack, 2, false), S(KindAttack, 3, false, special: true) }, 1000),
                     "inject three samples");
        int n = Snap(L(RustHost.AqModeStrip, RustHost.HudDirRight), rows, out RustAqFrame f);
        check.Expect(n == 3 && f.Rows == 3 && f.Live == 3 && f.Overflow == 0 && f.History == 0, "strip: three live rows");
        uint a = rows[0].Id, b = rows[1].Id, c = rows[2].Id;
        check.Expect(a != 0 && b != 0 && c != 0 && a != b && b != c, "rows carry distinct ids");
        const uint started = RustHost.AqCurrent | RustHost.AqStarted | RustHost.AqVisible;
        check.Expect((rows[0].Flags & started) == started && (rows[1].Flags & (RustHost.AqCurrent | RustHost.AqStarted)) == 0,
                     "the first row is current and started, the second waits");
        check.Expect((rows[2].Flags & RustHost.AqSpecial) != 0 && (rows[1].Flags & RustHost.AqSpecial) == 0, "the special attack is flagged");
        check.Expect((rows[0].Flags & (RustHost.AqHasTarget | RustHost.AqHasEstimate | RustHost.AqHasSpell)) == 0,
                     "no target, estimate or spell on a fresh queue with OBJECT_INVALID targets");
        check.Expect(Rect(rows[0], 0, 0, 40, 40) && Rect(rows[1], 44, 0, 40, 40) && Rect(rows[2], 88, 0, 40, 40),
                     "strip right: cells at 0, 44, 88");
        check.Expect(MathF.Abs(rows[0].Scale - 1f) < 1e-4f && MathF.Abs(rows[1].Scale - 1f) < 1e-4f, "queued icons are as big as the current one");
        check.Expect(f.MinX == 0 && f.MinY == 0 && f.MaxX == 128 && f.MaxY == 40, "strip bounds 0,0..128,40");
        check.Expect(RustHost.ActionQueueHitTest(50, 10) == b && RustHost.ActionQueueHitTest(130, 10) == 0
                     && RustHost.ActionQueueHitTest(-1, 5) == 0 && RustHost.ActionQueueHitTest(42, 10) == 0,
                     "hit test: the second cell at 50, nothing past the end, before the start or in the gap");

        RustHost.ActionQueueHover(a);
        Snap(L(RustHost.AqModeStrip, RustHost.HudDirRight), rows, out _);
        check.Expect(rows[0].Hover == 1f && MathF.Abs(rows[0].Scale - 1.06f) < 1e-4f, "hover (no motion) is full at once and grows the cell 6%");
        RustHost.ActionQueueHover(0);
        RustHost.ActionQueuePress(b);
        check.Expect(RustHost.ActionQueueDetail(b, out RustAqDetail d) && d.Row.Press == 1f && d.Row.Id == b, "press marks the row");
        check.Expect(!RustHost.ActionQueueDetail(0xdead_beef, out _), "no detail for an unknown id");

        Snap(L(RustHost.AqModeStrip, RustHost.HudDirLeft), rows, out f);
        check.Expect(Rect(rows[0], -40, 0, 40, 40) && Rect(rows[1], -84, 0, 40, 40) && f.MinX == -128 && f.MaxX == 0,
                     "strip left grows to negative x");
        check.Expect(RustHost.ActionQueueHitTest(-50, 10) == b, "hit test follows the left layout");

        Snap(L(RustHost.AqModeFocus, RustHost.HudDirRight), rows, out f);
        check.Expect(Rect(rows[0], 0, 0, 70, 70) && Rect(rows[1], 74, 0, 28, 28) && Rect(rows[2], 106, 0, 28, 28),
                     "focus: current 1.75x, the rest 0.7x");

        Snap(L(RustHost.AqModeList, RustHost.HudDirDown), rows, out f);
        check.Expect(Rect(rows[0], 0, 0, 200, 32) && Rect(rows[1], 0, 36, 200, 32) && Rect(rows[2], 0, 72, 200, 32),
                     "list down: rows at 0, 36, 72");
        Snap(L(RustHost.AqModeList, RustHost.HudDirUp), rows, out f);
        check.Expect(Rect(rows[0], 0, -32, 200, 32) && Rect(rows[1], 0, -68, 200, 32) && f.MinY == -104 && f.MaxY == 0,
                     "list up: rows above the anchor");

        n = Snap(L(RustHost.AqModeTicker, RustHost.HudDirDown), rows, out f);
        check.Expect(f.Overflow == 2 && (rows[0].Flags & RustHost.AqVisible) != 0 && (rows[1].Flags & RustHost.AqVisible) == 0
                     && rows[1].Alpha == 0f, "ticker shows one row, the rest count as overflow");
        check.Expect(f.MoreX == 0 && f.MoreY == 36 && f.MoreW == 42 && f.MoreH == 19.6f && f.MaxX == 200, "ticker: +N in the strip under the row");
        check.Expect(RustHost.ActionQueueHitTest(10, 40) == 0, "hidden rows take no clicks");

        Snap(L(RustHost.AqModeStrip, RustHost.HudDirRight, max: 2), rows, out f);
        check.Expect(f.Overflow == 1 && f.MoreX == 0 && f.MoreY == 44 && f.MoreW == 48 && f.MaxX == 84 && f.MaxY == 68,
                     "strip max 2: two cells, +1 in the strip under them");

        RustHost.ActionQueueCancel(c);
        Snap(L(RustHost.AqModeStrip, RustHost.HudDirRight), rows, out _);
        check.Expect((rows[2].Flags & RustHost.AqPendingCancel) != 0 && (rows[1].Flags & RustHost.AqPendingCancel) == 0,
                     "a cancel marks only its row pending");
    }

    /// <summary>Three actions in a strip limited to two, through each overflow mode: count, grow, fade and scroll, pages.</summary>
    private static void Overflows(Checker check)
    {
        var rows = new RustAqRow[16];
        RustHost.ActionQueueTestInject(new[] { S(KindCast, 1, true), S(KindAttack, 2, false), S(KindAttack, 3, false) }, 1000);
        int n = Snap(L(RustHost.AqModeStrip, RustHost.HudDirRight, max: 2, overflow: RustHost.HudOverflowGrow), rows, out RustAqFrame f);
        check.Expect(n == 3 && f.Overflow == 0 && f.MaxX == 128 && f.Pages == 1 && f.PagerW == 0 && !RustHost.ActionQueueWheel(1f),
                     "grow: all three laid out past max 2, no pager, the wheel is not taken");
        uint b = rows[1].Id;

        Snap(L(RustHost.AqModeStrip, RustHost.HudDirRight, max: 2, overflow: RustHost.HudOverflowFadeScroll), rows, out f);
        check.Expect(f.Overflow == 0 && f.ScrollMax == 1f && f.Scroll == 0f && f.Pages == 1, "fade and scroll: a two-wide window over three, one step to scroll");
        check.Expect(rows[2].Alpha < 1f, "the row past the window's edge fades");
        check.Expect(RustHost.ActionQueueWheel(1f), "the wheel scrolls a window with more beyond it");
        Snap(L(RustHost.AqModeStrip, RustHost.HudDirRight, max: 2, overflow: RustHost.HudOverflowFadeScroll), rows, out f);
        check.Expect(f.Scroll == 1f && RustHost.ActionQueueHitTest(10, 10) == b, "without motion the scroll lands at once: the second action sits first");
        RustHost.ActionQueueWheel(5f);
        Snap(L(RustHost.AqModeStrip, RustHost.HudDirRight, max: 2, overflow: RustHost.HudOverflowFadeScroll), rows, out f);
        check.Expect(f.Scroll == 1f, "the scroll stops at the last row");
        RustHost.ActionQueueWheel(-9f);
        Snap(L(RustHost.AqModeStrip, RustHost.HudDirRight, max: 2, overflow: RustHost.HudOverflowFadeScroll), rows, out f);
        check.Expect(f.Scroll == 0f, "and at the first");

        Snap(L(RustHost.AqModeStrip, RustHost.HudDirRight, max: 2, overflow: RustHost.HudOverflowPages), rows, out f);
        check.Expect(f.Pages == 2 && f.Page == 0 && f.PagerW > 0f && f.PagerH > 0f && f.PagerX == 0f && f.PagerY == 44f && f.PagerW == 84f
                     && f.MaxY >= f.PagerY + f.PagerH,
                     "pages: two pages, the pager under the window, as wide, and inside the bounds");
        check.Expect(RustHost.ActionQueueHitTest(f.PagerX + 1f, f.PagerY + 1f) == RustHost.HudHitPagePrev
                     && RustHost.ActionQueueHitTest(f.PagerX + f.PagerW - 1f, f.PagerY + 1f) == RustHost.HudHitPageNext,
                     "the pager's halves hit back and forward");
        check.Expect(RustHost.ActionQueuePage(1), "a page turns");
        Snap(L(RustHost.AqModeStrip, RustHost.HudDirRight, max: 2, overflow: RustHost.HudOverflowPages), rows, out f);
        check.Expect(f.Page == 1, "on page 2");
        RustHost.ActionQueuePage(1);
        Snap(L(RustHost.AqModeStrip, RustHost.HudDirRight, max: 2, overflow: RustHost.HudOverflowPages), rows, out f);
        check.Expect(f.Page == 1, "no page past the last");
        RustHost.ActionQueueWheel(-1f);
        Snap(L(RustHost.AqModeStrip, RustHost.HudDirRight, max: 2, overflow: RustHost.HudOverflowPages), rows, out f);
        check.Expect(f.Page == 0, "the wheel turns pages back");
        Snap(L(RustHost.AqModeStrip, RustHost.HudDirRight, max: 2, overflow: RustHost.HudOverflowGrow), rows, out _);
        check.Expect(!RustHost.ActionQueuePage(1), "a growing panel has no pages to turn");
    }

    /// <summary>The scripted preview from made-up actions.2da rows and spells: it fills past the limit, a cancel animates
    /// on the preview model and sends nothing, and stopping it leaves the (empty) live queue.</summary>
    private static void Preview(Checker check)
    {
        var rows = new RustAqRow[32];
        check.Expect(!RustHost.ActionQueueTestPreview(ReadOnlySpan<ushort>.Empty, ReadOnlySpan<uint>.Empty, 0), "no table rows, no preview");
        ushort[] actions = { 0, 3, 12, 19 };
        uint[] spells = { 100, 101, 102, 103 };
        check.Expect(RustHost.ActionQueueTestPreview(actions, spells, 300) && RustHost.ActionQueueTestPreview(actions, spells, 3600),
                     "drive the preview to 3.6 s");
        int n = Snap(L(RustHost.AqModeStrip, RustHost.HudDirRight, max: 10), rows, out RustAqFrame f);
        check.Expect(f.Live == 13 && f.Overflow == 3 && n > 0, "3.6 s in: thirteen queued, three past the ten shown");
        bool special = false;
        for (int i = 0; i < n; i++) special |= (rows[i].Flags & RustHost.AqSpecial) != 0;
        check.Expect(special, "a special attack is among them");
        uint id = rows[1].Id;
        check.Expect(RustHost.ActionQueueCancel(id) == 0, "a cancel in the preview sends nothing");
        Snap(L(RustHost.AqModeStrip, RustHost.HudDirRight, max: 10), rows, out _);
        check.Expect((rows[1].Flags & RustHost.AqPendingCancel) != 0, "but marks the preview row");
        check.Expect(RustHost.ActionQueueSetPreview(false), "stop the preview");
        Snap(L(RustHost.AqModeStrip, RustHost.HudDirRight, max: 10), rows, out f);
        check.Expect(f.Live == 0, "the live queue was never touched");
    }

    /// <summary>One cast runs 2.5 s and finishes; the next one shows the estimate, its progress and then runs over.</summary>
    private static void Learning(Checker check)
    {
        var rows = new RustAqRow[16];
        RustHost.ActionQueueTestInject(new[] { S(KindCast, 1, true) }, 1000);
        RustHost.ActionQueueTestInject(Array.Empty<RustAqSample>(), 3500);
        RustHost.ActionQueueTestInject(new[] { S(KindCast, 2, true) }, 4000);
        RustHost.ActionQueueTestInject(new[] { S(KindCast, 2, true) }, 5000);
        int n = Snap(L(RustHost.AqModeList, RustHost.HudDirDown), rows, out RustAqFrame f);
        check.Expect(n == 2 && f.Live == 1 && f.History == 1, "list: one live row and the finished one under it");
        ref RustAqRow r = ref rows[0];
        check.Expect((r.Flags & RustHost.AqHasEstimate) != 0 && r.ExpectedMs == 2500 && r.Samples == 1 && r.ActiveMs == 1000
                     && MathF.Abs(r.Progress - 0.4f) < 1e-4f && (r.Flags & RustHost.AqOverdue) == 0,
                     "learned 2.5 s: 1 s in is 40%");
        ref RustAqRow h = ref rows[1];
        check.Expect((h.Flags & RustHost.AqHistory) != 0 && h.Exit == RustHost.AqExitCompleted && h.ActiveMs == 2500
                     && h.RectY == 32 + 4 * 3, "history row: completed after 2.5 s, three gaps below the queue");
        check.Expect(RustHost.ActionQueueHitTest(10, h.RectY + 5) == 0, "history rows take no clicks");
        check.Expect(RustHost.ActionQueueDetail(r.Id, out RustAqDetail d) && d.Stats.Count == 1 && d.Stats.MinMs == 2500
                     && d.Stats.MaxMs == 2500 && d.AgeMs == 1000, "detail: one 2.5 s run, queued 1 s ago");
        RustHost.ActionQueueTestInject(new[] { S(KindCast, 2, true) }, 8000);
        Snap(L(RustHost.AqModeList, RustHost.HudDirDown), rows, out _);
        check.Expect((rows[0].Flags & RustHost.AqOverdue) != 0 && rows[0].Progress == 1f, "4 s into a 2.5 s action is overdue");
        RustHost.ActionQueueForgetLearned();
        Snap(L(RustHost.AqModeList, RustHost.HudDirDown), rows, out _);
        check.Expect((rows[0].Flags & RustHost.AqHasEstimate) == 0 && rows[0].ExpectedMs == 0, "forget drops the estimate");
    }

    /// <summary>Seeded names reach the caller's buffer as spans; a short buffer reports the bytes it needed.</summary>
    private static void Text(Checker check)
    {
        var rows = new RustAqRow[4];
        check.Expect(RustHost.ActionQueueTestText(RustHost.AqTextAction, KindCast, "Cast Spell"u8)
                     && RustHost.ActionQueueTestText(RustHost.AqTextActionIcon, KindCast, "ir_cast"u8), "seed the name and icon");
        check.Expect(!RustHost.ActionQueueTestText(0, KindCast, "x"u8) && !RustHost.ActionQueueTestText(6, KindCast, "x"u8),
                     "unknown text namespaces are refused");
        RustHost.ActionQueueTestInject(new[] { S(KindCast, 1, true) }, 1000);
        RustAqLayout l = L(RustHost.AqModeList, RustHost.HudDirDown);
        byte[] small = new byte[4];
        RustHost.ActionQueueSnapshot(in l, 0f, rows, small, out _, out uint need);
        check.Expect(need == 17 && rows[0].Name.Len == 0, "a 4-byte buffer: 17 bytes needed, the name left empty");
        small = HudPanelDraw.Grown(small, need);
        RustHost.ActionQueueSnapshot(in l, 0f, rows, small, out _, out need);
        Span<char> name = stackalloc char[32];
        int nl = HudPanelDraw.Decode(small, rows[0].Name.Off, rows[0].Name.Len, name);
        check.Expect(small.Length == 17 && need == 17 && name[..nl].SequenceEqual("Cast Spell"), "after the regrow the name decodes");
        check.Expect(HudPanelDraw.Bytes(small, rows[0].Icon.Off, rows[0].Icon.Len).SequenceEqual("ir_cast"u8), "the icon resref span");
        check.Expect(rows[0].SpellName.Len == 0 && rows[0].TargetName.Len == 0, "no spell or target text");
        check.Expect(HudPanelDraw.Decode(small, 16, 5, name) == 0, "a span past the buffer decodes to nothing");
    }
}
