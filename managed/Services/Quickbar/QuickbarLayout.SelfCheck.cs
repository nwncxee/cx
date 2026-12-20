using CX.Framework;

namespace CX.Services.Quickbar;

internal sealed partial class QuickbarLayout
{
    /// <summary>Off-device: the bar's size and slot rects stacked and side by side, the slot and grip hit-test, which set
    /// each strip shows (the plain one taking an unshown held set), the button gaps, and the keys' parse, bind, read-back, match, labels and refusals.
    /// Oracle: hand-written literals for the geometry (worked by hand from the design px) and the vanilla F1..F12 sets.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        var l = new QuickbarLayout();
        l.Layout(1f, 1, false);
        check.Expect(l.W == 587.5f && l.H == 52.5f, $"one set at Size 1 is 587.5x52.5, 1.25x the design px ({l.W}x{l.H})");
        l.Layout(2f, 3, false);
        check.Expect(l.W == 1175f && l.H == 295f, $"three stacked at Size 2 is 1175x295 ({l.W}x{l.H})");
        l.Layout(1f, 3, true);
        check.Expect(l.W == 1742.5f && l.H == 52.5f, $"three side by side at Size 1 is 1742.5x52.5 ({l.W}x{l.H})");
        l.Layout(1f, 2, false, grip: false);
        check.Expect(l.W == 575f && !l.GripAt(1f, 1f), $"locked: no grip, 12.5 px narrower ({l.W})");

        l.Layout(1f, 3, false);
        l.X = 100f; l.Y = 200f;
        l.SlotRect(0, out float x0, out float y0, out float x1, out float y1);
        check.Expect(x0 == 116.25f && y0 == 203.75f && x1 == 161.25f && y1 == 248.75f, $"stacked slot 0 sits past the grip ({x0},{y0})-({x1},{y1})");
        l.SlotRect(35, out x0, out y0, out _, out _);
        check.Expect(x0 == 638.75f && y0 == 298.75f, $"stacked slot 35 ({x0},{y0})");
        check.Expect(l.ButtonOf(0, 0) == 24 && l.ButtonOf(35, 0) == 11 && l.ButtonOf(17, 1) == 17, "stacked: top strip Ctrl, bottom plain, held ignored");

        check.Expect(l.SlotAt(118f, 206f, 0) == 24, "top row of three is Ctrl's set: button 24");
        check.Expect(l.SlotAt(118f, 301f, 0) == 0, "bottom row is the plain set: button 0");
        check.Expect(l.SlotAt(355.5f, 253.5f, 0) == 17, "middle row col 5 is Shift's button 17");
        check.Expect(l.SlotAt(162f, 210f, 0) == 24, "the gap after a slot still lands on it");
        check.Expect(l.SlotAt(105f, 210f, 0) == 24 && l.GripAt(105f, 210f), "the grip lands on the row's first button, and is the grip");
        check.Expect(!l.GripAt(99f, 210f) && l.SlotAt(99f, 210f, 0) == -1, "left of the bar hits nothing");

        l.Layout(1f, 3, true);
        l.X = 100f; l.Y = 200f;
        l.SlotRect(12, out x0, out y0, out _, out _);
        check.Expect(x0 == 693.75f && y0 == 203.75f, $"side by side: slot 12 opens the second strip ({x0},{y0})");
        l.SlotRect(35, out x0, out _, out _, out _);
        check.Expect(x0 == 1793.75f, $"side by side slot 35 ({x0})");
        check.Expect(l.SlotAt(700f, 210f, 0) == 12 && l.SlotAt(688f, 210f, 0) == 11, "side by side: Shift's first button, and the strip gap lands on plain's last");

        l.Layout(1f, 1, false);
        l.X = 100f; l.Y = 200f;
        check.Expect(l.SlotAt(118f, 206f, 1) == 12 && l.SlotAt(118f, 206f, 2) == 24 && l.SlotAt(118f, 206f, 0) == 0, "one set shows the held set, as vanilla");
        l.Layout(1f, 2, false);
        check.Expect(l.ButtonOf(0, 2) == 12 && l.ButtonOf(12, 1) == 0, "two stacked: Shift above plain, Shift held changes nothing");
        check.Expect(l.ButtonOf(12, 2) == 24 && l.ButtonOf(0, 2) == 12, "two stacked: Ctrl held turns the plain row into Ctrl's, as vanilla's one row");
        l.Layout(1f, 2, false, gapX: 6f, gapY: 10f);
        l.X = 100f; l.Y = 200f;
        l.SlotRect(13, out x0, out y0, out _, out _);
        check.Expect(l.W == 642.5f && l.H == 110f && x0 == 168.75f && y0 == 261.25f, $"6 px across, 10 down: 642.5x110, slot 13 at ({x0},{y0})");
        check.Expect(l.SlotAt(118f, 252f, 0) == 12 && l.SlotAt(118f, 258f, 0) == 0, "a wide row gap splits at its middle");

        for (int strips = 1; strips <= 3; strips++)
        {
            l.Layout(3f, strips, sideBySide: true, maxW: 1912f, maxH: 1072f);
            check.Expect(l.W <= 1912.01f && l.H <= 1072.01f, $"3x side-by-side {strips} strip(s) fits 1080p cap ({l.W}x{l.H})");
        }

        l.Layout(1f, 1, false, cellWidth: 2f);
        l.X = 100f; l.Y = 200f;
        l.SlotRect(0, out x0, out y0, out x1, out y1);
        check.Expect(l.W == 1127.5f && l.H == 52.5f && x0 == 116.25f && x1 == 206.25f && y0 == 203.75f && y1 == 248.75f,
                     $"2x wide slots match vanilla 2:1 proportions ({l.W}x{l.H}, slot 0 ({x0},{y0})-({x1},{y1}))");
        check.Expect(l.SlotAt(200f, 220f, 0) == 0 && l.SlotAt(215f, 220f, 0) == 1,
                     $"2x wide slot hit-test uses widened step ({l.SlotAt(200f, 220f, 0)}, {l.SlotAt(215f, 220f, 0)})");
        l.Layout(3f, 3, sideBySide: true, maxW: 1912f, maxH: 1072f, cellWidth: 2f);
        check.Expect(l.W <= 1912.01f && l.H <= 1072.01f, $"3x side-by-side 2x-wide fits 1080p cap ({l.W}x{l.H})");

        var keys = new QuickbarKeys();
        static int Fake(string n) => n switch { "F1" => 1001, "F2" => 1002, "F12" => 1012, "1" => 49, "q" => 113, "Keypad +" => 1100, "-" => 45, _ => 0 };
        int bad = keys.Parse(0, "F1 F2 - - - - - - - - - F12", Fake);
        bad += keys.Parse(1, "Shift+F1 1 q", Fake);
        bad += keys.Parse(2, "Ctrl+F1 Ctrl+Shift+F2 Bogus Alt+", Fake);
        check.Expect(bad == 2, $"Bogus and a bare 'Alt+' are refused ({bad})");
        int minus = KeyNames.Code("-");
        check.Expect(minus > 0 && !QuickbarKeys.Holds("1 - 3", minus, KeyNames.Code) && QuickbarKeys.Holds("1 Minus 3", minus, KeyNames.Code),
                     "a row's '-' is an empty button, not the minus key, which 'Minus' binds");
        check.Expect(keys.Match(1001, 0) == 0 && keys.Match(1012, 0) == 11, "plain F1 / F12 are buttons 0 / 11");
        check.Expect(keys.Match(1001, QuickbarKeys.Shift) == 12 && keys.Match(1001, QuickbarKeys.Ctrl) == 24, "Shift+F1 is 12, Ctrl+F1 is 24");
        check.Expect(keys.Match(1002, QuickbarKeys.Ctrl | QuickbarKeys.Shift) == 25, "Ctrl+Shift+F2 is 25");
        check.Expect(keys.Match(1002, QuickbarKeys.Ctrl) == -1 && keys.Match(1002, QuickbarKeys.Alt) == -1, "a modifier is matched exactly");
        check.Expect(keys.Match(49, 0) == 13 && keys.Match(113, 0) == 14, "row 2 binds 1 and q to 13 and 14");
        check.Expect(keys.Wants(1012) && keys.Wants(49) && !keys.Wants(1003), "Wants answers the base key of any binding");
        check.Expect(keys.Label(12) == "S-F1" && keys.Label(25) == "CS-F2" && keys.Label(13) == "1" && keys.Label(14) == "Q" && keys.Label(2) == "",
                     $"labels ({keys.Label(12)} {keys.Label(25)} {keys.Label(13)} {keys.Label(14)} '{keys.Label(2)}')");
        keys.Parse(0, "", Fake);
        check.Expect(keys.Match(1001, 0) == -1 && keys.Match(1001, QuickbarKeys.Shift) == 12, "an empty row unbinds only that row");
        keys.Bind(30, 1001, QuickbarKeys.Shift, "Keypad 1");
        check.Expect(keys.Match(1001, QuickbarKeys.Shift) == 30 && keys.Label(12) == "" && keys.Label(30) == "S-KP1", $"a bind takes the chord off its old button ({keys.Label(30)})");
        check.Expect(keys.Row(2) == "Ctrl+F1 Ctrl+Shift+F2 - - - - Shift+Keypad_1 - - - - -", $"the Ctrl row reads back ({keys.Row(2)})");

        check.Expect(keys.Parse(0, "Keypad_+ Minus", Fake) == 0 && keys.Match(1100, 0) == 0 && keys.Match(45, 0) == 1, "Keypad_+ keeps its plus, Minus is the - key");
        check.Expect(keys.Row(0) == "Keypad_+ Minus - - - - - - - - - -", $"and both read back ({keys.Row(0)})");

        // Loose bar helpers (independent sets, z-order, default stack, hit/slot/overlap, bind banner).
        check.Expect(RustHost.QuickbarLooseBarSet(0, 1, 0) == 0 && RustHost.QuickbarLooseBarSet(0, 1, 2) == 2,
                     "loose 1 bar follows held modifier");
        check.Expect(RustHost.QuickbarLooseBarSet(0, 2, 2) == 2 && RustHost.QuickbarLooseBarSet(1, 2, 2) == 1
                     && RustHost.QuickbarLooseBarSet(0, 2, 1) == 0,
                     "loose 2 bars: bar 0 takes unshown Ctrl while bar 1 stays Shift");
        check.Expect(RustHost.QuickbarLooseBarSet(0, 3, 2) == 0 && RustHost.QuickbarLooseBarSet(1, 3, 2) == 1
                     && RustHost.QuickbarLooseBarSet(2, 3, 0) == 2,
                     "loose 3 bars each show their fixed set");

        RustHost.QuickbarLooseOrderRaise(0, 1, 2, 0, out int oa, out int ob, out int oc);
        check.Expect(oa == 1 && ob == 2 && oc == 0, $"raising bar 0 moves it to top ({oa},{ob},{oc})");
        RustHost.QuickbarLooseOrderRaise(1, 2, 0, 2, out oa, out ob, out oc);
        check.Expect(oa == 1 && ob == 0 && oc == 2, $"raising middle bar 2 moves it to top ({oa},{ob},{oc})");

        RustHost.QuickbarLooseDefaultPos(0, false, 1920f, 1080f, 587.5f, 52.5f, 2f, 1.25f, out float d0x, out float d0y);
        RustHost.QuickbarLooseDefaultPos(1, false, 1920f, 1080f, 587.5f, 52.5f, 2f, 1.25f, out float d1x, out float d1y);
        RustHost.QuickbarLooseDefaultPos(2, false, 1920f, 1080f, 587.5f, 52.5f, 2f, 1.25f, out float d2x, out float d2y);
        check.Expect(d0x == 666.25f && d0y == 1027.5f && d1x == 666.25f && d1y == 972.5f && d2x == 666.25f && d2y == 917.5f,
                     $"loose default stack ({d0x},{d0y}) ({d1x},{d1y}) ({d2x},{d2y})");

        RustHost.QuickbarLooseDefaultPos(0, true, 1920f, 1080f, 52.5f, 587.5f, 2f, 1.25f, out float v0x, out float v0y);
        RustHost.QuickbarLooseDefaultPos(1, true, 1920f, 1080f, 52.5f, 587.5f, 2f, 1.25f, out float v1x, out float v1y);
        RustHost.QuickbarLooseDefaultPos(2, true, 1920f, 1080f, 52.5f, 587.5f, 2f, 1.25f, out float v2x, out float v2y);
        check.Expect(v0x == 1867.5f && v0y == 246.25f && v1x == 1812.5f && v1y == 246.25f && v2x == 1757.5f && v2y == 246.25f,
                     $"loose vertical default right-edge stack ({v0x},{v0y}) ({v1x},{v1y}) ({v2x},{v2y})");

        var vb = new QuickbarLayout();
        vb.Layout(1f, 1, false, vertical: true);
        vb.X = 100f; vb.Y = 200f;
        vb.SlotRect(0, out x0, out y0, out x1, out y1);
        check.Expect(vb.Vertical && vb.W == 52.5f && vb.H == 587.5f && x0 == 103.75f && y0 == 216.25f && x1 == 148.75f && y1 == 261.25f,
                     $"vertical bar at Size 1 is 52.5x587.5, slot 0 below top grip ({vb.W}x{vb.H}, {x0},{y0}-{x1},{y1})");
        vb.SlotRect(11, out x0, out y0, out x1, out y1);
        check.Expect(x0 == 103.75f && y0 == 738.75f && x1 == 148.75f && y1 == 783.75f,
                     $"vertical slot 11 sits at bottom ({x0},{y0})-({x1},{y1})");
        check.Expect(vb.GripAt(120f, 205f) && !vb.GripAt(120f, 220f), "vertical grip is along the top edge");
        check.Expect(vb.SlotAt(120f, 205f, 0) == 0 && vb.SlotAt(120f, 230f, 0) == 0
                     && vb.SlotAt(120f, 750f, 1) == 23 && vb.SlotAt(120f, 262f, 0) == 0 && vb.SlotAt(120f, 263f, 0) == 1,
                     "vertical hit-test runs top-to-bottom, top grip -> 0, gap splits at middle");
        vb.Layout(1f, 1, false, grip: false, vertical: true);
        check.Expect(vb.W == 52.5f && vb.H == 575f && !vb.GripAt(10f, 5f), $"locked vertical bar drops top grip ({vb.W}x{vb.H})");
        vb.Layout(1f, 1, false, cellWidth: 2f, vertical: true);
        check.Expect(vb.W == 97.5f && vb.H == 587.5f, $"2x wide vertical bar widens width only ({vb.W}x{vb.H})");
        vb.Layout(3f, 1, false, maxH: 1072f, vertical: true);
        check.Expect(vb.H <= 1072.01f, $"3x vertical bar fits 1080p height cap ({vb.W}x{vb.H})");

        // Multi-strip vertical stacked (columns left-to-right: Ctrl, Shift, Plain; full-width top grip).
        var vs = new QuickbarLayout();
        vs.Layout(1f, 3, false, vertical: true);
        vs.X = 100f; vs.Y = 200f;
        vs.SlotRect(0, out x0, out y0, out x1, out y1);
        check.Expect(vs.Vertical && vs.W == 147.5f && vs.H == 587.5f && x0 == 103.75f && y0 == 216.25f && x1 == 148.75f && y1 == 261.25f,
                     $"vertical 3-column stacked is 147.5x587.5 ({vs.W}x{vs.H}, {x0},{y0}-{x1},{y1})");
        vs.SlotRect(12, out x0, out y0, out _, out _);
        check.Expect(x0 == 151.25f && y0 == 216.25f, $"vertical stacked slot 12 opens middle column ({x0},{y0})");
        vs.SlotRect(35, out x0, out y0, out x1, out y1);
        check.Expect(x0 == 198.75f && y0 == 738.75f && x1 == 243.75f && y1 == 783.75f, $"vertical stacked slot 35 sits bottom-right ({x0},{y0})-({x1},{y1})");
        check.Expect(vs.GripAt(170f, 205f) && vs.GripAt(240f, 205f) && vs.SlotAt(170f, 205f, 0) == 12,
                     "vertical stacked top grip spans all columns and lands on the column's first button");
        check.Expect(vs.SlotAt(120f, 230f, 0) == 24 && vs.SlotAt(170f, 230f, 0) == 12 && vs.SlotAt(220f, 230f, 0) == 0
                     && vs.SlotAt(149.5f, 230f, 0) == 24 && vs.SlotAt(150.5f, 230f, 0) == 12,
                     "vertical stacked maps left=Ctrl, mid=Shift, right=Plain and splits column gaps");
        vs.Layout(1f, 3, false, grip: false, vertical: true);
        check.Expect(vs.W == 147.5f && vs.H == 575f, $"locked vertical 3-column stacked drops top grip ({vs.W}x{vs.H})");
        vs.Layout(1f, 2, false, vertical: true);
        vs.X = 100f; vs.Y = 200f;
        check.Expect(vs.SlotAt(120f, 230f, 2) == 12 && vs.SlotAt(170f, 230f, 2) == 24,
                     "vertical 2-column stacked: Ctrl held turns Plain column into Ctrl");

        // Multi-strip vertical side-by-side (strips end-to-end top-to-bottom: Plain, Shift, Ctrl).
        var ve = new QuickbarLayout();
        ve.Layout(1f, 3, true, vertical: true);
        ve.X = 100f; ve.Y = 200f;
        ve.SlotRect(12, out x0, out y0, out _, out _);
        check.Expect(ve.Vertical && ve.SideBySide && ve.W == 52.5f && ve.H == 1742.5f && x0 == 103.75f && y0 == 793.75f,
                     $"vertical 3-strip side-by-side is 52.5x1742.5, slot 12 at ({x0},{y0})");
        check.Expect(ve.SlotAt(120f, 788f, 0) == 11 && ve.SlotAt(120f, 800f, 0) == 12,
                     "vertical side-by-side splits strip gap between Plain's last and Shift's first");
        for (int strips = 1; strips <= 3; strips++)
        {
            ve.Layout(3f, strips, sideBySide: true, maxW: 1912f, maxH: 1072f, vertical: true);
            check.Expect(ve.W <= 1912.01f && ve.H <= 1072.01f, $"3x vertical side-by-side {strips} strip(s) fits 1080p cap ({ve.W}x{ve.H})");
            ve.Layout(3f, strips, sideBySide: true, maxW: 1912f, maxH: 1072f, cellWidth: 2f, vertical: true);
            check.Expect(ve.W <= 1912.01f && ve.H <= 1072.01f, $"3x vertical side-by-side 2x-wide {strips} strip(s) fits 1080p cap ({ve.W}x{ve.H})");
        }

        var lb = new QuickbarLayout();
        lb.Layout(1f, 1, false);
        RustQuickbarLayoutState b0 = lb.ToRust(); b0.X = 100f; b0.Y = 300f;
        RustQuickbarLayoutState b1 = b0; b1.Y = 200f;
        RustQuickbarLayoutState b2 = b0; b2.Y = 100f;
        System.ReadOnlySpan<RustQuickbarLayoutState> looseBars = stackalloc[] { b0, b1, b2 };
        System.ReadOnlySpan<int> ord = stackalloc[] { 0, 1, 2 };
        check.Expect(RustHost.QuickbarLooseHitBar(looseBars, ord, 3, 120f, 220f) == 1
                     && RustHost.QuickbarLooseHitBar(looseBars, ord, 2, 120f, 120f) == -1,
                     "loose hit-bar respects visible bar count");
        check.Expect(RustHost.QuickbarLooseSlotAt(looseBars, ord, 3, 120f, 320f, 0) == 0
                     && RustHost.QuickbarLooseSlotAt(looseBars, ord, 3, 120f, 220f, 0) == 12
                     && RustHost.QuickbarLooseSlotAt(looseBars, ord, 3, 120f, 120f, 0) == 24
                     && RustHost.QuickbarLooseSlotAt(looseBars, ord, 2, 120f, 320f, 2) == 24
                     && RustHost.QuickbarLooseSlotAt(looseBars, ord, 2, 120f, 220f, 2) == 12,
                     "loose slot-at maps Plain/Shift/Ctrl and held overflow");

        var vl = new QuickbarLayout();
        vl.Layout(1f, 1, false, vertical: true);
        vl.X = 1000f; vl.Y = 100f;
        RustQuickbarLayoutState mv = vl.ToRust();
        System.ReadOnlySpan<RustQuickbarLayoutState> mixedBars = stackalloc[] { b0, mv, b2 };
        check.Expect(RustHost.QuickbarLooseHitBar(mixedBars, ord, 2, 120f, 320f) == 0
                     && RustHost.QuickbarLooseHitBar(mixedBars, ord, 2, 1020f, 650f) == 1
                     && RustHost.QuickbarLooseSlotAt(mixedBars, ord, 2, 120f, 320f, 0) == 0
                     && RustHost.QuickbarLooseSlotAt(mixedBars, ord, 2, 1020f, 120f, 0) == 12
                     && RustHost.QuickbarLooseSlotAt(mixedBars, ord, 2, 1020f, 650f, 0) == 23,
                     "mixed horizontal and vertical loose bars resolve hits and slots independently");

        System.ReadOnlySpan<RustQuickbarLayoutState> overlapBars = stackalloc[] { b0, b0, b2 };
        System.ReadOnlySpan<int> ordRaised = stackalloc[] { 1, 2, 0 };
        check.Expect(RustHost.QuickbarLooseHitBar(overlapBars, ord, 3, 120f, 320f) == 1
                     && RustHost.QuickbarLooseHitBar(overlapBars, ordRaised, 3, 120f, 320f) == 0,
                     "overlapping loose bars hit topmost order");
        check.Expect(RustHost.QuickbarLooseOverlapsRect(looseBars, 2, 90f, 190f, 110f, 210f)
                     && !RustHost.QuickbarLooseOverlapsRect(looseBars, 2, 90f, 90f, 110f, 110f)
                     && RustHost.QuickbarLooseOverlapsRect(looseBars, 3, 90f, 90f, 110f, 110f),
                     "loose overlap check ignores hidden bars");

        RustHost.QuickbarBindBannerPos(500f, 400f, 200f, 50f, 300f, 30f, 4f, 1280f, 720f, out float bx, out float by);
        check.Expect(bx == 450f && by == 366f, $"bind banner above ({bx},{by})");
        RustHost.QuickbarBindBannerPos(500f, 10f, 200f, 50f, 300f, 30f, 4f, 1280f, 720f, out bx, out by);
        check.Expect(bx == 450f && by == 64f, $"bind banner below near top edge ({bx},{by})");

        log.Info(check.Ok ? "QuickbarLayout.SelfCheck: passed" : "QuickbarLayout.SelfCheck: FAILED");
    }
}
