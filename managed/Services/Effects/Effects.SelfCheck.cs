using System;
using System.Runtime.CompilerServices;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Effects;

/// <summary>Self-check for the effects bridge: the FFI structs match cx_core byte for byte, the knobs match the Rust
/// enums and clamps, and hand-fed effect buttons come back with the rows, flags, sort orders, layouts, hidden set, hit
/// test, overflow windows (count, grow, fade and scroll, pages), learned lifetimes and warning leads, and text spans
/// written out below by hand. The scripted preview runs on its own model from made-up effecticons.2da rows.</summary>
internal static class EffectsSelfCheck
{
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "Effects.SelfCheck");
        Layouts(check);
        Knobs(check);
        Anchoring(check);
        try
        {
            RustHost.EffectsResetForTest();
            Modes(check);
            RustHost.EffectsResetForTest();
            Overflows(check);
            RustHost.EffectsResetForTest();
            Preview(check);
            RustHost.EffectsResetForTest();
            Learning(check);
            RustHost.EffectsResetForTest();
            Text(check);
        }
        finally
        {
            RustHost.EffectsTestRelease();
            RustHost.EffectsResetForTest();
            EffectsService.HiddenChanged();
        }
        log.Info(check.Ok ? "Effects.SelfCheck: passed" : "Effects.SelfCheck: FAILED");
    }

    private static int Off<TS, TF>(ref TS s, ref TF f) where TS : struct where TF : struct
        => (int)Unsafe.ByteOffset(ref Unsafe.As<TS, byte>(ref s), ref Unsafe.As<TF, byte>(ref f));

    private static void Layouts(Checker check)
    {
        check.Expect(Unsafe.SizeOf<RustEfSample>() == 12, "EfSample is 12 bytes");
        check.Expect(Unsafe.SizeOf<RustEfLayout>() == 88, "EfLayout is 88 bytes");
        check.Expect(Unsafe.SizeOf<RustEfRow>() == 104, "EfRow is 104 bytes");
        check.Expect(Unsafe.SizeOf<RustEfFrame>() == 104, "EfFrame is 104 bytes");
        check.Expect(Unsafe.SizeOf<RustEfDetail>() == 152, "EfDetail is 152 bytes");
        RustEfSample s = default;
        check.Expect(Off(ref s, ref s.Flashing) == 4 && Off(ref s, ref s.SortKey) == 8, "EfSample offsets: flashing 4, sort key 8");
        RustEfLayout l = default;
        check.Expect(Off(ref l, ref l.CellPx) == 12 && Off(ref l, ref l.Wrap) == 28 && Off(ref l, ref l.LingerMs) == 36
                     && Off(ref l, ref l.Overflow) == 40 && Off(ref l, ref l.AnimStyle) == 44 && Off(ref l, ref l.EnterMs) == 48
                     && Off(ref l, ref l.PulseMs) == 60 && Off(ref l, ref l.TextPx) == 64 && Off(ref l, ref l.RoomX0) == 68
                     && Off(ref l, ref l.RoomY1) == 80,
                     "EfLayout offsets: cell 12, wrap 28, linger 36, overflow 40, anim 44, enter 48, pulse 60, text 64, room 68..80");
        RustEfRow r = default;
        check.Expect(Off(ref r, ref r.IconId) == 4 && Off(ref r, ref r.Flags) == 8 && Off(ref r, ref r.AgeMs) == 16
                     && Off(ref r, ref r.Refreshes) == 28 && Off(ref r, ref r.RemainingMs) == 32 && Off(ref r, ref r.Progress) == 44
                     && Off(ref r, ref r.RectX) == 48 && Off(ref r, ref r.Alpha) == 64 && Off(ref r, ref r.Pulse) == 76
                     && Off(ref r, ref r.Press) == 84 && Off(ref r, ref r.Name) == 88 && Off(ref r, ref r.Icon) == 96,
                     "EfRow offsets match cx_core");
        RustEfFrame f = default;
        check.Expect(Off(ref f, ref f.Dropped) == 20 && Off(ref f, ref f.MinX) == 24 && Off(ref f, ref f.MoreX) == 40
                     && Off(ref f, ref f.Page) == 56 && Off(ref f, ref f.Scroll) == 64 && Off(ref f, ref f.PagerX) == 72 && Off(ref f, ref f.PagerH) == 84,
                     "EfFrame offsets: dropped 20, bounds 24, more 40, page 56, scroll 64, pager 72..84");
        RustEfDetail d = default;
        check.Expect(Off(ref d, ref d.Lifetime) == 104 && Off(ref d, ref d.FlashLead) == 128, "EfDetail offsets: lifetime 104, lead 128");
    }

    private static void Knobs(Checker check)
    {
        check.Expect(EffectsKnobs.Mode.Values.AsSpan().SequenceEqual(new[] { RustHost.EfModeIcons, RustHost.EfModeList, RustHost.EfModeBars, RustHost.EfModeText }),
                     "mode values are EfMode Icons, List, Bars, Text");
        check.Expect(EffectsKnobs.Sort.Values.AsSpan().SequenceEqual(new[] { RustHost.EfSortArrival, RustHost.EfSortNewest, RustHost.EfSortName, RustHost.EfSortExpiring }),
                     "sort values are EfSort Arrival, Newest, Name, Expiring");
        check.Expect(EffectsService.ModeNames.Length == 4 && EffectsService.SortNames.Length == 4 && EffectsKnobs.Sort.Choices.Length == 4,
                     "four mode and sort names");
        check.Expect(EffectsKnobs.Direction.Values.AsSpan().SequenceEqual(new[] { RustHost.HudDirRight, RustHost.HudDirLeft, RustHost.HudDirDown, RustHost.HudDirUp })
                     && EffectsKnobs.Direction.Default == RustHost.HudDirDefault, "direction values; the shared default");
        check.Expect(EffectsKnobs.IconPx.Min == RustHost.HudIconPxMin && EffectsKnobs.IconPx.Max == RustHost.HudIconPxMax
                     && EffectsKnobs.IconPx.Default == RustHost.HudIconPx && EffectsKnobs.IconPx.Step == ActionQueue.ActionQueueKnobs.IconPx.Step,
                     "size slider is the action queue's: 16..128 (the Rust clamp), 40 by default, the same step");
        check.Expect(EffectsKnobs.Wrap.Min == 0 && EffectsKnobs.Linger.Min == 0 && EffectsKnobs.PulseMs.Min == 0, "wrap, linger and pulse start at 0");
        check.Expect(EffectsKnobs.Overflow.Default == RustHost.HudOverflowGrow && EffectsKnobs.Motion.AnimStyle.Default == RustHost.HudAnimPop,
                     "effects grow by default and pop in");
        check.Expect(EffectsKnobs.Preview.SessionOnly && !EffectsKnobs.Preview.Default && !ServerPolicy.Holdable(EffectsKnobs.Preview),
                     "preview starts off, is never saved and no server may hold it");
        check.Expect(!EffectsKnobs.Enabled.Default && EffectsKnobs.HideStock.Default, "master off by default, hidestock on");
        RustEfLayout l = RustHost.EffectsDefaultLayout(2f, 10f);
        check.Expect(l.Mode == (uint)EffectsKnobs.Mode.V && l.Sort == (uint)EffectsKnobs.Sort.V && l.Direction == (uint)EffectsKnobs.Direction.V,
                     "default layout reads mode, sort and direction");
        check.Expect(l.CellPx == Math.Clamp(EffectsKnobs.IconPx.V, 12, 128) * 2f && l.RowH == l.CellPx * 0.875f && l.Width == 440f,
                     "default layout: cell = size x scale, row = 0.875 cell, width 220 x scale");
        check.Expect(l.Wrap == (uint)EffectsKnobs.Wrap.V && l.LingerMs == (uint)EffectsKnobs.Linger.V, "default layout reads wrap and linger");
        check.Expect(l.Overflow == (uint)EffectsKnobs.Overflow.V && l.AnimStyle == (uint)EffectsKnobs.Motion.AnimStyle.V
                     && l.EnterMs == EffectsKnobs.Motion.EnterMs.V && l.ExitMs == EffectsKnobs.Motion.ExitMs.V
                     && l.SlideMs == EffectsKnobs.Motion.SlideMs.V && l.PulseMs == EffectsKnobs.PulseMs.V && l.TextPx == 10f,
                     "default layout reads overflow, animation, pulse and the text size");
        RustEfLayout big = RustHost.EffectsDefaultLayout(2f, 400f);
        check.Expect(big.RowH == 640f && big.Width == 5200f, "rows grow with the text: 1.6 lines tall, 13 ems wide");
    }

    /// <summary>The effects panel shares the action queue's anchor knob: Auto takes the point nearest the corner it
    /// grows from, and a picked point re-references the spot it stands on.</summary>
    private static void Anchoring(Checker check)
    {
        check.Expect(EffectsKnobs.Anchor.Key == "activeeffects.anchor" && EffectsKnobs.Anchor.Default == UiAnchor.ModeAuto
                     && EffectsKnobs.Anchor.Tier == Tier.Advanced && ServerPolicy.Holdable(EffectsKnobs.Anchor)
                     && ReferenceEquals(EffectsKnobs.Placement.AnchorMode, EffectsKnobs.Anchor),
                     "anchor is activeeffects.anchor, Auto, Advanced, server-holdable, and the placement's own mode");
        var g = new KnobGroup("cx-efanchor", "Interface", "Anchor check", null, null, true, Effect.Live, null, null, "", register: false);
        var place = new WindowPlacement(g, anchor: HudPanelKnobs.Anchor(g, static () => { }));

        // Given the growth corner dropped at (1200, 40) in 1280 x 720, when the screen grows to 1920 x 1080 or shrinks
        // to 800 x 600, then it keeps 80 px from the right and 40 px from the top.
        place.SavePosition(1200f, 40f, 0f, 0f, 1280, 720);
        place.ResolvePosition(1920, 1080, 0f, 0f, 0f, 0f, out float gx, out float gy);
        place.ResolvePosition(800, 600, 0f, 0f, 0f, 0f, out float sx, out float sy);
        check.Expect(place.AnchorPoint.V == "tr" && place.OffX.V == -80f && place.OffY.V == 40f && gx == 1840f && gy == 40f && sx == 720f && sy == 40f,
                     $"top right: {place.AnchorPoint.V} {place.OffX.V},{place.OffY.V} resolves at ({gx},{gy}) and ({sx},{sy})");

        // Given the bottom centre picked there, then the spot reads 560 px right of the middle and 680 px above the
        // bottom, so 1920 x 1080 puts it at (1520, 400).
        place.AnchorMode.Set("bc");
        place.Reanchor(1200f, 40f, 0f, 0f, 1280, 720);
        place.ResolvePosition(1920, 1080, 0f, 0f, 0f, 0f, out float px, out float py);
        check.Expect(place.AnchorPoint.V == "bc" && place.OffX.V == 560f && place.OffY.V == -680f && px == 1520f && py == 400f,
                     $"picked bottom centre: {place.AnchorPoint.V} {place.OffX.V},{place.OffY.V} resolves at ({px},{py})");
        place.Reset();
    }

    private static RustEfSample S(uint icon, uint sortKey = 0, bool flashing = false)
        => new() { IconId = icon, SortKey = sortKey, Flashing = (byte)(flashing ? 1 : 0) };

    private static RustEfLayout L(int mode, int sort = RustHost.EfSortArrival, int dir = RustHost.HudDirRight, uint wrap = 2, uint max = 0,
                                  int overflow = RustHost.HudOverflowCount)
        => new() { Mode = (uint)mode, Sort = (uint)sort, Direction = (uint)dir, CellPx = 32f, RowH = 28f, Gap = 3f, Width = 220f,
                   Wrap = wrap, MaxVisible = max, LingerMs = 2000, Overflow = (uint)overflow, AnimStyle = RustHost.HudAnimPop,
                   EnterMs = 260f, ExitMs = 300f, SlideMs = 350f, PulseMs = 900f, TextPx = 14f };

    private static readonly byte[] Buf = new byte[1024];

    private static int Snap(in RustEfLayout l, RustEfRow[] rows, out RustEfFrame f)
        => RustHost.EffectsSnapshot(in l, 0f, rows, Buf, out f, out _);

    private static bool Rect(in RustEfRow r, float x, float y, float w, float h)
        => MathF.Abs(r.RectX - x) < 1e-3f && MathF.Abs(r.RectY - y) < 1e-3f && MathF.Abs(r.RectW - w) < 1e-3f && MathF.Abs(r.RectH - h) < 1e-3f;

    private static int Find(RustEfRow[] rows, int n, uint icon, bool ghost = false)
    {
        for (int i = 0; i < n; i++)
            if (rows[i].IconId == icon && ((rows[i].Flags & RustHost.EfExpired) != 0) == ghost) return i;
        return -1;
    }

    private static bool Order(RustEfRow[] rows, params uint[] icons)
    {
        for (int i = 0; i < icons.Length; i++)
            if (rows[i].IconId != icons[i]) return false;
        return true;
    }

    /// <summary>Three effects already on at the first poll, then a fourth that arrives: grid, lists, sorts, hiding.</summary>
    private static void Modes(Checker check)
    {
        var rows = new RustEfRow[16];
        check.Expect(RustHost.EffectsTestInject(new[] { S(10, 3), S(20, 1), S(30, 4) }, 1000), "inject three buttons (newest first)");
        int n = Snap(L(RustHost.EfModeIcons), rows, out RustEfFrame f);
        check.Expect(n == 3 && f.Live == 3 && f.Hidden == 0 && f.Overflow == 0, "three live rows");
        check.Expect(Order(rows, 30, 20, 10), "arrival order is oldest first: the engine lists newest first");
        check.Expect((rows[0].Flags & RustHost.EfSinceKnown) == 0 && (rows[0].Flags & RustHost.EfVisible) != 0,
                     "effects on at the first poll have an unknown start");
        RustHost.EffectsTestInject(new[] { S(40, 2), S(10, 3), S(20, 1), S(30, 4) }, 2000);
        n = Snap(L(RustHost.EfModeIcons), rows, out f);
        check.Expect(n == 4 && Order(rows, 30, 20, 10, 40), "the newcomer sorts last by arrival");
        check.Expect((rows[3].Flags & RustHost.EfSinceKnown) != 0 && rows[3].AgeMs == 0 && rows[0].AgeMs == 1000,
                     "a newcomer's start is known; ages run from the first sight");
        check.Expect(Rect(rows[0], 0, 0, 32, 32) && Rect(rows[1], 35, 0, 32, 32) && Rect(rows[2], 0, 35, 32, 32) && Rect(rows[3], 35, 35, 32, 32),
                     "icons, two per line, growing right: a 2x2 grid");
        check.Expect(f.MinX == 0 && f.MinY == 0 && f.MaxX == 67 && f.MaxY == 67, "grid bounds 0,0..67,67");
        uint id40 = rows[3].Id;
        check.Expect(RustHost.EffectsHitTest(36, 36) == id40 && RustHost.EffectsHitTest(33, 5) == 0 && RustHost.EffectsHitTest(70, 5) == 0,
                     "hit test: the fourth cell, nothing in the gap or past the end");

        Snap(L(RustHost.EfModeIcons, dir: RustHost.HudDirLeft), rows, out f);
        check.Expect(Rect(rows[0], -32, 0, 32, 32) && Rect(rows[1], -67, 0, 32, 32) && f.MinX == -67 && f.MaxX == 0,
                     "growing left mirrors the grid");
        Snap(L(RustHost.EfModeList, dir: RustHost.HudDirDown, wrap: 0), rows, out f);
        check.Expect(Rect(rows[0], 0, 0, 220, 28) && Rect(rows[1], 0, 31, 220, 28) && Rect(rows[3], 0, 93, 220, 28), "list rows 31 apart");
        Snap(L(RustHost.EfModeList, dir: RustHost.HudDirDown), rows, out f);
        check.Expect(Rect(rows[1], 0, 31, 220, 28) && Rect(rows[2], 223, 0, 220, 28) && Rect(rows[3], 223, 31, 220, 28),
                     "a list wrapped at two starts a second column of two");
        Snap(L(RustHost.EfModeText, dir: RustHost.HudDirUp), rows, out f);
        check.Expect(Rect(rows[0], 0, -19.6f, 220, 19.6f) && Rect(rows[1], 0, -42.2f, 220, 19.6f), "text rows are 0.7 tall and grow up");

        Snap(L(RustHost.EfModeIcons, RustHost.EfSortNewest), rows, out _);
        check.Expect(Order(rows, 40, 10, 20, 30), "newest first");
        Snap(L(RustHost.EfModeIcons, RustHost.EfSortName), rows, out _);
        check.Expect(Order(rows, 20, 40, 10, 30), "by name follows the sort key");

        n = Snap(L(RustHost.EfModeIcons, max: 2), rows, out f);
        check.Expect(f.Overflow == 2 && f.MoreX == 0 && f.MoreY == 35 && f.MoreW == 42 && f.MaxY >= f.MoreY + f.MoreH
                     && (rows[2].Flags & RustHost.EfVisible) == 0,
                     "max 2: two shown, +2 in the strip under them");

        RustHost.EffectsHover(id40);
        Snap(L(RustHost.EfModeIcons), rows, out _);
        check.Expect(rows[3].Hover == 1f && MathF.Abs(rows[3].Scale - 1.06f) < 1e-4f, "hover (no motion) is full at once and grows 6%");
        RustHost.EffectsHover(0);
        check.Expect(RustHost.EffectsPress(id40) == 40 && RustHost.EffectsPress(0) == 0, "press answers the icon id a click sends");
        check.Expect(RustHost.EffectsDetail(id40, out RustEfDetail d) && d.Row.Press == 1f && d.Lifetime.Count == 0, "press marks the row");

        check.Expect(RustHost.EffectsSetHidden("20; 999 x 30"u8) == 3, "hidden list: 20, 999, 30 kept, the word skipped");
        n = Snap(L(RustHost.EfModeIcons), rows, out f);
        check.Expect(n == 2 && f.Hidden == 2 && f.Live == 4 && Order(rows, 10, 40), "hidden effects leave the panel and are counted");
        check.Expect(RustHost.EffectsSetHidden(""u8) == 0, "an empty list hides nothing");
        n = Snap(L(RustHost.EfModeIcons), rows, out f);
        check.Expect(n == 4 && f.Hidden == 0, "all four back");
    }

    /// <summary>Four icons on one line limited to two, through each overflow mode.</summary>
    private static void Overflows(Checker check)
    {
        var rows = new RustEfRow[16];
        RustHost.EffectsTestInject(new[] { S(40), S(30), S(20), S(10) }, 1000);
        int n = Snap(L(RustHost.EfModeIcons, wrap: 0, max: 2, overflow: RustHost.HudOverflowGrow), rows, out RustEfFrame f);
        check.Expect(n == 4 && f.Overflow == 0 && f.Pages == 1 && f.PagerW == 0 && !RustHost.EffectsWheel(1f),
                     "grow: all four past max 2, no pager, the wheel is not taken");
        n = Snap(L(RustHost.EfModeIcons, wrap: 0, max: 2), rows, out f);
        check.Expect(f.Overflow == 2 && f.MoreW > 0f, "count: two shown and +2");
        uint second = rows[1].Id;

        Snap(L(RustHost.EfModeIcons, wrap: 0, max: 2, overflow: RustHost.HudOverflowFadeScroll), rows, out f);
        check.Expect(f.Overflow == 0 && f.ScrollMax == 2f && f.Scroll == 0f && f.Pages == 1, "fade and scroll: a two-wide window over four");
        check.Expect(RustHost.EffectsWheel(1f), "the wheel scrolls");
        Snap(L(RustHost.EfModeIcons, wrap: 0, max: 2, overflow: RustHost.HudOverflowFadeScroll), rows, out f);
        check.Expect(f.Scroll == 1f && RustHost.EffectsHitTest(5, 5) == second, "scrolled one: the second icon sits first");
        RustHost.EffectsWheel(9f);
        Snap(L(RustHost.EfModeIcons, wrap: 0, max: 2, overflow: RustHost.HudOverflowFadeScroll), rows, out f);
        check.Expect(f.Scroll == 2f, "the scroll stops at the end");

        Snap(L(RustHost.EfModeIcons, wrap: 0, max: 2, overflow: RustHost.HudOverflowPages), rows, out f);
        check.Expect(f.Pages == 2 && f.Page == 0 && f.PagerW > 0f && f.MaxX >= f.PagerX + f.PagerW, "pages: two of them, the pager inside the bounds");
        check.Expect(RustHost.EffectsHitTest(f.PagerX + 1f, f.PagerY + 1f) == RustHost.HudHitPagePrev
                     && RustHost.EffectsHitTest(f.PagerX + f.PagerW - 1f, f.PagerY + 1f) == RustHost.HudHitPageNext,
                     "the pager's halves hit back and forward");
        RustHost.EffectsPage(1);
        Snap(L(RustHost.EfModeIcons, wrap: 0, max: 2, overflow: RustHost.HudOverflowPages), rows, out f);
        check.Expect(f.Page == 1, "on page 2");
        RustHost.EffectsWheel(-1f);
        Snap(L(RustHost.EfModeIcons, wrap: 0, max: 2, overflow: RustHost.HudOverflowPages), rows, out f);
        check.Expect(f.Page == 0, "the wheel turns pages back");
    }

    /// <summary>The scripted preview from made-up effecticons.2da rows: eleven icons past the wrap, a press answers its icon
    /// without sending it, and stopping it leaves the (empty) live panel.</summary>
    private static void Preview(Checker check)
    {
        var rows = new RustEfRow[32];
        check.Expect(!RustHost.EffectsTestPreview(ReadOnlySpan<uint>.Empty, 0), "no table rows, no preview");
        uint[] icons = { 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20 };
        check.Expect(RustHost.EffectsTestPreview(icons, 300) && RustHost.EffectsTestPreview(icons, 3000), "drive the preview to 3 s");
        int n = Snap(L(RustHost.EfModeIcons, wrap: 8, overflow: RustHost.HudOverflowGrow), rows, out RustEfFrame f);
        check.Expect(f.Live == 11 && n == 11 && f.Pages == 1, "3 s in: all eleven icons, past the wrap of eight");
        check.Expect(RustHost.EffectsPress(rows[0].Id) == rows[0].IconId, "a press answers the icon (and the host sends nothing)");
        check.Expect(RustHost.EffectsSetPreview(false), "stop the preview");
        Snap(L(RustHost.EfModeIcons), rows, out f);
        check.Expect(f.Live == 0, "the live panel was never touched");
    }

    /// <summary>An effect lasting 3 s teaches a lifetime; one that flashed 1 s before ending teaches a warning lead.</summary>
    private static void Learning(Checker check)
    {
        var rows = new RustEfRow[16];
        RustHost.EffectsTestInject(new[] { S(50) }, 1000);
        RustHost.EffectsTestInject(new[] { S(60), S(50) }, 2000);
        RustHost.EffectsTestInject(new[] { S(50) }, 5000);
        int n = Snap(L(RustHost.EfModeList), rows, out _);
        int at = Find(rows, n, 60);
        check.Expect(at >= 0 && (rows[at].Flags & RustHost.EfGrace) != 0, "a missing effect waits out a grace period");
        RustHost.EffectsTestInject(new[] { S(50) }, 5500);
        RustHost.EffectsTestInject(new[] { S(60), S(50) }, 6000);
        RustHost.EffectsTestInject(new[] { S(60), S(50) }, 7000);
        n = Snap(L(RustHost.EfModeList), rows, out _);
        at = Find(rows, n, 60);
        check.Expect(at >= 0, "the new 60 is live");
        if (at < 0) return;
        ref RustEfRow r = ref rows[at];
        check.Expect((r.Flags & RustHost.EfHasEstimate) != 0 && r.ExpectedMs == 3000 && r.RemainingMs == 2000 && r.Samples == 1
                     && MathF.Abs(r.Progress - 2f / 3f) < 1e-4f && (r.Flags & RustHost.EfEstFromFlash) == 0,
                     "learned 3 s: 1 s in leaves ~2 s");
        int old = Find(rows, n, 50);
        check.Expect(old >= 0 && (rows[old].Flags & (RustHost.EfSinceKnown | RustHost.EfHasEstimate)) == 0 && rows[old].AgeMs == 6000,
                     "an effect with an unknown start learns nothing and shows its age as a lower bound");
        uint id = r.Id;
        check.Expect(RustHost.EffectsDetail(id, out RustEfDetail d) && d.Lifetime.Count == 1 && d.Lifetime.MinMs == 3000 && d.FlashLead.Count == 0,
                     "detail: one 3 s lifetime, no lead");

        RustHost.EffectsTestInject(new[] { S(60, flashing: true), S(50) }, 8000);
        RustHost.EffectsTestInject(new[] { S(60, flashing: true), S(50) }, 8500);
        n = Snap(L(RustHost.EfModeList), rows, out _);
        at = Find(rows, n, 60);
        check.Expect(at >= 0 && (rows[at].Flags & (RustHost.EfFlashing | RustHost.EfFlashStartSeen)) == (RustHost.EfFlashing | RustHost.EfFlashStartSeen)
                     && rows[at].FlashMs == 500 && rows[at].RemainingMs == 500, "flashing for 0.5 s, ~0.5 s left by lifetime");
        RustHost.EffectsTestInject(new[] { S(50) }, 9000);
        RustHost.EffectsTestInject(new[] { S(50) }, 9500);
        RustHost.EffectsTestInject(new[] { S(60), S(50) }, 10000);
        RustHost.EffectsTestInject(new[] { S(60, flashing: true), S(50) }, 11000);
        RustHost.EffectsTestInject(new[] { S(60, flashing: true), S(50) }, 11400);
        n = Snap(L(RustHost.EfModeList), rows, out _);
        at = Find(rows, n, 60);
        check.Expect(at >= 0 && (rows[at].Flags & RustHost.EfEstFromFlash) != 0 && rows[at].ExpectedMs == 1000 && rows[at].RemainingMs == 600,
                     "a learned 1 s warning lead: 0.4 s into the flash leaves ~0.6 s");
        if (at >= 0 && RustHost.EffectsDetail(rows[at].Id, out d))
            check.Expect(d.Lifetime.Count == 2 && d.FlashLead.Count == 1 && d.FlashLead.MaxMs == 1000, "two lifetimes and one lead learned");
        RustHost.EffectsTestInject(new[] { S(60), S(50) }, 12000);
        n = Snap(L(RustHost.EfModeList), rows, out _);
        at = Find(rows, n, 60);
        check.Expect(at >= 0 && rows[at].Refreshes == 1 && (rows[at].Flags & RustHost.EfRefreshed) != 0 && rows[at].AgeMs == 0
                     && (rows[at].Flags & RustHost.EfFlashing) == 0, "a flashing icon that stops flashing was refreshed");
        RustHost.EffectsForgetLearned();
        n = Snap(L(RustHost.EfModeList), rows, out _);
        at = Find(rows, n, 60);
        check.Expect(at >= 0 && (rows[at].Flags & RustHost.EfHasEstimate) == 0, "forget drops the estimate");
    }

    private static void Text(Checker check)
    {
        var rows = new RustEfRow[4];
        check.Expect(RustHost.EffectsTestText(RustHost.EfTextName, 10, "Haste"u8) && RustHost.EffectsTestText(RustHost.EfTextIcon, 10, "ife_haste"u8),
                     "seed a name and icon");
        check.Expect(!RustHost.EffectsTestText(0, 10, "x"u8) && !RustHost.EffectsTestText(3, 10, "x"u8), "unknown namespaces are refused");
        RustHost.EffectsTestInject(new[] { S(10) }, 1000);
        RustEfLayout l = L(RustHost.EfModeList);
        byte[] small = new byte[4];
        RustHost.EffectsSnapshot(in l, 0f, rows, small, out _, out uint need);
        check.Expect(need == 14 && rows[0].Name.Len == 0, "a 4-byte buffer: 14 bytes needed, the name left empty");
        small = HudPanelDraw.Grown(small, need);
        RustHost.EffectsSnapshot(in l, 0f, rows, small, out _, out need);
        Span<char> name = stackalloc char[16];
        int nl = HudPanelDraw.Decode(small, rows[0].Name.Off, rows[0].Name.Len, name);
        check.Expect(need == 14 && name[..nl].SequenceEqual("Haste"), "after the regrow the name decodes");
        check.Expect(HudPanelDraw.Bytes(small, rows[0].Icon.Off, rows[0].Icon.Len).SequenceEqual("ife_haste"u8), "the icon resref span");
    }
}
