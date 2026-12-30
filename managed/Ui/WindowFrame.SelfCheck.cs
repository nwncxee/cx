using System;
using CX.Framework;

namespace CX.Ui;

/// <summary>Off-device self-checks for the framework window mover: the <see cref="WindowSnap"/> arithmetic at the
/// values the chat window's statics gave (the same numbers <c>cx_core::ui::window_frame</c>'s tests pin), the per-frame
/// knob sync, the open fade, and a <see cref="WindowFrame"/> driven through a move, a resize, a click, a lock and a
/// cancel; then the round-2 options at the numbers of the windows they were built for (the quickcast bar, the full
/// map, the dialog, the minimap, the chat grip, Workshop), the snap sources and the grid's placing sources. Oracle:
/// hand-worked pixel values.</summary>
internal static class WindowFrameSelfCheck
{
    private static RustUiSnapSettings Screen(float gridPx, float edgeThresh) => new()
    {
        GridPx = gridPx, CentreX = 960f, CentreY = 540f, EdgeThresh = edgeThresh, VpW = 1920f, VpH = 1080f,
    };

    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "WindowFrame.SelfCheck");
        RustUiSnapSettings saved = WindowSnap.Settings;
        float savedScale = Metrics.Scale;
        try
        {
            Snap(check);
            Sync(check);
            Fade(check);
            Metrics.Scale = 1f;
            WindowSnap.Settings = Screen(0f, 0f);
            UiHost.Alone(() =>
            {
                Frame(check);
                Round2(check);
            });
        }
        finally
        {
            WindowSnap.Settings = saved;
            Metrics.Scale = savedScale;
        }
        log.Info(check.Ok ? "WindowFrame.SelfCheck: passed" : "WindowFrame.SelfCheck: FAILED");
    }

    private static void Snap(Checker check)
    {
        // Given edge snap on a 1920x1080 screen, a window 5 px off the left and 10 px short of the bottom edge
        // Then both edges pull flush; 12 px away (the magnet's reach) does not
        WindowSnap.Settings = Screen(0f, 12f);
        float x = 5f, y = 1000f;
        WindowSnap.SnapRect(ref x, ref y, 100f, 70f);
        check.Expect(x == 0f && y == 1010f, $"edge snap pulls flush ({x},{y}), want (0,1010)");
        x = 12f; y = 300f;
        WindowSnap.SnapRect(ref x, ref y, 100f, 70f);
        check.Expect(x == 12f && y == 300f, $"edge snap leaves 12 px alone ({x},{y})");
        check.Expect(WindowSnap.EdgeThresh == 12f && WindowSnap.VpW == 1920f, "the settings read back what was set");

        // Given a 16 px grid anchored at the screen centre, edge snap off
        // Then the top-left lands on the nearest line, a tie going to the even step
        WindowSnap.Settings = Screen(16f, 0f);
        x = 103f; y = 545f;
        WindowSnap.SnapRect(ref x, ref y, 100f, 70f);
        check.Expect(x == 96f && y == 540f, $"grid snap ({x},{y}), want (96,540)");
        float a = WindowSnap.GridLine(968f, 960f), b = WindowSnap.GridLine(984f, 960f), c = WindowSnap.GridLine(936f, 960f);
        check.Expect(a == 960f && b == 992f && c == 928f, $"grid ties go to the even step ({a},{b},{c}), want (960,992,928)");

        // Given a neighbour at (0,90,200,80) and a window dragged to (205,100)
        // Then it sits flush to the neighbour's right with the tops aligned; a diagonal one does not pull
        WindowSnap.Settings = Screen(0f, 12f);
        x = 205f; y = 100f;
        WindowSnap.SnapToRects(ref x, ref y, 100f, 50f, new NuiSnapRect[] { new() { X = 0f, Y = 90f, W = 200f, H = 80f } });
        check.Expect(x == 200f && y == 90f, $"neighbour snap ({x},{y}), want (200,90)");
        x = 400f; y = 400f;
        WindowSnap.SnapToRects(ref x, ref y, 100f, 50f, new NuiSnapRect[] { new() { X = 0f, Y = 0f, W = 200f, H = 80f } });
        check.Expect(x == 400f && y == 400f, $"a far, diagonal neighbour does not pull ({x},{y})");

        // Given the chat window's resize: grid 16, a right edge dragged to 403.5 from a window at x 100
        // Then the far edge lands on the grid line, floored at the minimum width
        WindowSnap.Settings = Screen(16f, 0f);
        float wGrid = WindowSnap.SnapFar(0, 100f, 300f, 3.5f, 50f);
        float wFloor = WindowSnap.SnapFar(0, 100f, 300f, -400f, 50f);
        check.Expect(wGrid == 300f && wFloor == 50f, $"far-edge resize ({wGrid},{wFloor}), want (300,50)");

        // Given FrameResizeSnap.Far with edge snap on and neighbours injected
        // Then diagonal right+bottom and left+top resizes snap flush, bounds hold, and SnapNeighbours/EdgeThresh gate it
        WindowSnap.Settings = Screen(0f, 12f);
        var lower = new NuiSnapRect[]
        {
            new() { X = 0f, Y = 780f, W = 520f, H = 300f },
            new() { X = 200f, Y = 100f, W = 50f, H = 400f },
            new() { X = 200f, Y = 100f, W = 400f, H = 50f },
        };
        WindowSnap.Inject(lower, (1920f, 1080f));
        try
        {
            float sx = 0f, sy = 400f, sw = 514f, sh = 375f;
            WindowSnap.SnapResizeToRects(RustHost.FrameEdgeRight | RustHost.FrameEdgeBottom,
                ref sx, ref sy, ref sw, ref sh, 200f, float.PositiveInfinity, 120f, float.PositiveInfinity, lower);
            check.Expect(sx == 0f && sy == 400f && sw == 520f && sh == 380f,
                $"SnapResizeToRects diagonal far ({sx},{sy},{sw},{sh}), want (0,400,520,380)");

            var rbWin = new Window(0f, 400f, 400f, 300f);
            var rbFrame = new WindowFrame(rbWin)
            {
                Clamp = false, ResizeSnap = FrameResizeSnap.Far, MinW = 200f, MinH = 120f,
                ResizeEdges = RustHost.FrameEdgeLeft | RustHost.FrameEdgeTop | RustHost.FrameEdgeRight | RustHost.FrameEdgeBottom,
            };
            rbFrame.Grab(398f, 698f, RustHost.FrameEdgeRight | RustHost.FrameEdgeBottom);
            rbFrame.Motion(398f + 114f, 698f + 75f);
            rbFrame.Release();
            check.Expect(rbWin.W == 520f && rbWin.H == 380f,
                $"WindowFrame Far resize snaps right+bottom to neighbour ({rbWin.W},{rbWin.H}), want (520,380)");

            rbWin.X = 256f; rbWin.Y = 155f; rbWin.W = 344f; rbWin.H = 345f;
            rbFrame.Grab(256f, 155f, RustHost.FrameEdgeLeft | RustHost.FrameEdgeTop);
            rbFrame.Motion(256f, 155f);
            rbFrame.Release();
            check.Expect(rbWin.X == 250f && rbWin.Y == 150f && rbWin.W == 350f && rbWin.H == 350f,
                $"WindowFrame Far resize snaps left+top to neighbours ({rbWin.X},{rbWin.Y},{rbWin.W},{rbWin.H}), want (250,150,350,350)");

            // Min cap prevents snapping below minimum; SnapNeighbours=false disables snap.
            rbWin.X = 0f; rbWin.Y = 400f; rbWin.W = 400f; rbWin.H = 385f;
            rbFrame.MinH = 385f;
            rbFrame.Grab(398f, 783f, RustHost.FrameEdgeBottom);
            rbFrame.Motion(398f, 783f);
            rbFrame.Release();
            check.Expect(rbWin.H == 385f, $"WindowFrame resize respects MinH over neighbour ({rbWin.H})");

            rbFrame.MinH = 120f;
            rbFrame.SnapNeighbours = false;
            rbWin.X = 0f; rbWin.Y = 400f; rbWin.W = 400f; rbWin.H = 300f;
            rbFrame.Grab(398f, 698f, RustHost.FrameEdgeRight | RustHost.FrameEdgeBottom);
            rbFrame.Motion(398f + 114f, 698f + 75f);
            rbFrame.Release();
            check.Expect(rbWin.W == 514f && rbWin.H == 375f,
                $"SnapNeighbours=false leaves resized edges free ({rbWin.W},{rbWin.H})");

            rbFrame.SnapNeighbours = true;
            WindowSnap.Settings = Screen(0f, 0f);
            rbWin.X = 0f; rbWin.Y = 400f; rbWin.W = 400f; rbWin.H = 300f;
            rbFrame.Grab(398f, 698f, RustHost.FrameEdgeRight | RustHost.FrameEdgeBottom);
            rbFrame.Motion(398f + 114f, 698f + 75f);
            rbFrame.Release();
            check.Expect(rbWin.W == 514f && rbWin.H == 375f,
                $"EdgeThresh=0 leaves resized edges free ({rbWin.W},{rbWin.H})");
            rbFrame.Detach();
        }
        finally
        {
            WindowSnap.EndInject();
        }
    }

    private static void Sync(Checker check)
    {
        // Given the knobs on at a 1920x1080 viewport, then off
        // Then grid and magnet follow; off zeroes them and keeps the anchors (as the quickbar tick did)
        var s = Screen(0f, 0f);
        RustHost.UiFrameSyncSnap(ref s, true, 25, true, 1920, 1080);
        check.Expect(s.GridPx == 25f && s.CentreX == 960f && s.CentreY == 540f && s.EdgeThresh == WindowSnap.EdgeMagnet
            && s.VpW == 1920f && s.VpH == 1080f, $"sync on ({s.GridPx},{s.CentreX},{s.CentreY},{s.EdgeThresh},{s.VpW},{s.VpH})");
        RustHost.UiFrameSyncSnap(ref s, false, 25, false, 1280, 720);
        check.Expect(s.GridPx == 0f && s.CentreX == 960f && s.EdgeThresh == 0f && s.VpW == 1920f,
            $"sync off keeps the anchors ({s.GridPx},{s.CentreX},{s.EdgeThresh},{s.VpW})");
    }

    private static void Fade(Checker check)
    {
        // Given the spellbook's 0.12 s fade
        // Then halfway is the eased 0.875, its end and a zero-length fade are fully open
        bool mid = RustHost.UiFrameOpenFade(0.06, 0.12f, out float aMid);
        bool end = RustHost.UiFrameOpenFade(0.12, 0.12f, out float aEnd);
        bool none = RustHost.UiFrameOpenFade(0.0, 0f, out float aNone);
        check.Expect(mid && Math.Abs(aMid - 0.875f) < 1e-6f, $"fade halfway ({mid},{aMid}), want (True,0.875)");
        check.Expect(!end && aEnd == 1f && !none && aNone == 1f, $"fade end ({end},{aEnd}) none ({none},{aNone})");
        var fade = new WindowOpenFade();
        long now = System.Diagnostics.Stopwatch.GetTimestamp();
        fade.Start(now);
        float off = fade.Tick(now, 0.12f, anim: false);
        check.Expect(off == 1f && fade.Alpha == 1f, $"motion off is fully open ({off})");
    }

    private static void Frame(Checker check)
    {
        bool locked = false;
        int moved = 0, resized = 0, clicks = 0;
        var w = new Window(100f, 100f, 200f, 150f);
        var f = new WindowFrame(w)
        {
            Locked = () => locked, Clamp = false, Snap = false, MinW = 50f, MinH = 40f,
            ResizeEdges = RustHost.FrameEdgeRight | RustHost.FrameEdgeBottom,
            OnPlaced = r => { if (r) resized++; else moved++; },
            OnClick = () => clicks++,
        };
        try
        {
            // Then the cursor shows Move over the title strip, Resize over the corner grip, nothing elsewhere
            check.Expect(ReferenceEquals(w.Frame, f), "the frame attaches to its window");
            check.Expect(f.CursorAt(150f, 110f) == CursorKind.Move && f.CursorAt(295f, 245f) == CursorKind.Resize
                && f.CursorAt(150f, 200f) == CursorKind.None, "move strip, resize grip, body");

            // When the title is dragged by (20,20) Then the window follows and the release saves a move
            bool took = f.Press(150f, 110f);
            bool placing = f.Placing && WindowFrame.AnyPlacing;
            f.Motion(170f, 130f);
            f.Release();
            check.Expect(took && placing && w.X == 120f && w.Y == 120f && moved == 1 && !f.Active,
                $"move ({w.X},{w.Y}) took={took} placing={placing} moved={moved}");

            // When the grip is dragged by (10,10), then far past the top-left Then it grows, then stops at the minimum
            f.Press(315f, 265f);
            f.Motion(325f, 275f);
            float grownW = w.W, grownH = w.H;
            f.Motion(0f, 0f);
            f.Release();
            check.Expect(grownW == 210f && grownH == 160f && w.W == 50f && w.H == 40f && resized == 1,
                $"resize ({grownW},{grownH}) then floor ({w.W},{w.H}) resized={resized}");
            w.W = 200f; w.H = 150f;

            // Given the window locked Then a press does not grab and the cursor says nothing
            locked = true;
            check.Expect(!f.Press(150f, 130f) && !f.Active && f.CursorAt(150f, 130f) == CursorKind.None, "a lock stops the grab");
            locked = false;

            // Given a 4 px threshold When the pointer moves 1 px and lets go Then it is a click and nothing moves
            f.DragThreshold = 4f;
            f.Press(150f, 125f);
            f.Motion(151f, 126f);
            f.Release();
            check.Expect(clicks == 1 && w.X == 120f && w.Y == 120f && moved == 1, $"click under the threshold ({w.X},{w.Y}) clicks={clicks}");

            // When it travels 10 px Then it moves
            f.Press(150f, 125f);
            f.Motion(160f, 125f);
            f.Release();
            check.Expect(w.X == 130f && moved == 2, $"drag past the threshold ({w.X}) moved={moved}");

            // Given a lock arriving mid-drag with CancelOnLock Then the grab drops and the release saves nothing
            f.DragThreshold = 0f;
            f.CancelOnLock = true;
            f.Press(150f, 125f);
            f.Motion(155f, 125f);
            locked = true;
            f.Motion(165f, 125f);
            bool released = f.Release();
            locked = false;
            check.Expect(w.X == 135f && !released && moved == 2 && !f.Active, $"lock mid-drag cancels ({w.X}) moved={moved}");
        }
        finally
        {
            f.Detach();
        }
        check.Expect(w.Frame == null && !WindowFrame.AnyPlacing, "detach forgets the frame");
    }
    /// <summary>A rect an owner keeps, for frames built over a get/set pair.</summary>
    private sealed class Box
    {
        public float X, Y, W, H;
        public Box(float x, float y, float w, float h) { X = x; Y = y; W = w; H = h; }
    }

    private static WindowFrame Over(Box b)
        => new(() => (b.X, b.Y, b.W, b.H), (x, y, w, h) => { b.X = x; b.Y = y; b.W = w; b.H = h; });

    private const byte L = RustHost.FrameEdgeLeft, R = RustHost.FrameEdgeRight, B = RustHost.FrameEdgeBottom;

    /// <summary>The round-2 options, each at numbers taken from the window it was built for.</summary>
    private static void Round2(Checker check)
    {
        check.Expect(WindowSnap.Order.Workshop == 20 && WindowSnap.Order.Settings == 24, "Workshop and Settings keep slots 20 and 24");
        var frames = new System.Collections.Generic.List<WindowFrame>();
        WindowFrame Make(Box b) { var f = Over(b); frames.Add(f); return f; }
        try
        {
            WindowSnap.Inject(Array.Empty<NuiSnapRect>());
            Zones(check, Make);
            LockAll(check, Make);
            Resize(check, Make);
            Square(check, Make);
            Move(check, Make);
            Grabs(check, Make);
            Sources(check);
            ShiftUnsnap(check, Make);
        }
        finally
        {
            foreach (WindowFrame f in frames) f.Detach();
            WindowSnap.EndInject();
            WindowSnap.Settings = Screen(0f, 0f);
            Metrics.Scale = 1f;
        }
        check.Expect(!WindowFrame.AnyPlacing, "round-2 frames forgotten");
    }

    private static void Zones(Checker check, Func<Box, WindowFrame> make)
    {
        // Given the quickcast bar at (100,100,300,200): a 12 px corner and 8 px right/bottom bands, unscaled, at GUI scale 2
        // Then the bands and the corner sit at their pixel sizes, and the scaled default would reach further
        Metrics.Scale = 2f;
        var qc = make(new Box(100f, 100f, 300f, 200f));
        qc.ResizeEdges = R | B; qc.EdgePx = 8f; qc.ZoneScale = static () => 1f;
        byte a = qc.EdgesAt(395f, 150f), b = qc.EdgesAt(391.9f, 150f), c = qc.EdgesAt(390f, 290f), d = qc.EdgesAt(200f, 292f), e = qc.EdgesAt(380f, 280f);
        qc.ZoneScale = null;
        byte scaled = qc.EdgesAt(380f, 280f);
        check.Expect(a == R && b == 0 && c == (R | B) && d == B && e == 0 && scaled == (R | B),
            $"quickcast zones ({a},{b},{c},{d},{e}) scaled {scaled}, want (4,0,12,8,0) scaled 12");
        Metrics.Scale = 1f;

        // Given the dialog body (100,200)-(500,500): grips bottom-right then bottom-left at 16, bands 6, inclusive and
        // bounded, the right band giving way to a scrollbar above y 400
        // Then grips win over the band filter, the left band counts its boundary, the scrollbar vetoes the right band
        var dlg = make(new Box(100f, 160f, 400f, 340f));
        dlg.ResizeEdges = L | R | B; dlg.GripPx = 16f; dlg.EdgePx = 6f; dlg.ZoneScale = static () => 1f;
        dlg.GripCorners = RustHost.FrameGripBottomRight | RustHost.FrameGripBottomLeft;
        dlg.InclusiveZones = true; dlg.ZonesInside = true;
        dlg.ZoneRect = static () => (100f, 200f, 400f, 300f);
        dlg.BandFilter = static (x, y, bands) => y < 400f ? (byte)(bands & ~R) : bands;
        byte rb = dlg.EdgesAt(490f, 495f), lb = dlg.EdgesAt(116f, 484f), left = dlg.EdgesAt(106f, 300f);
        byte vetoed = dlg.EdgesAt(494f, 300f), right = dlg.EdgesAt(494f, 450f), title = dlg.EdgesAt(300f, 180f), outside = dlg.EdgesAt(500.5f, 300f);
        check.Expect(rb == (R | B) && lb == (L | B) && left == L && vetoed == 0 && right == R && title == 0 && outside == 0,
            $"dialog zones ({rb},{lb},{left},{vetoed},{right},{title},{outside}), want (12,9,1,0,4,0,0)");

        // Given the chat grip: 14 px, inclusive, bounded Then its corner point grips and one past it does not
        var chat = make(new Box(100f, 100f, 300f, 200f));
        chat.ResizeEdges = R | B; chat.GripPx = 14f; chat.ZoneScale = static () => 1f; chat.InclusiveZones = true; chat.ZonesInside = true;
        check.Expect(chat.EdgesAt(400f, 300f) == (R | B) && chat.EdgesAt(401f, 300f) == 0 && chat.EdgesAt(386f, 286f) == (R | B),
            "chat grip bounded at the window's corner");

        // Given the full map's 30 px header, inclusive Then its bottom line still moves; the strict strip stops short
        var map = make(new Box(1700f, 100f, 400f, 300f));
        map.TitlePx = 30f; map.ZoneScale = static () => 1f;
        bool strict = map.MoveAt(500f, 130f);
        map.TitleInclusive = true;
        check.Expect(!strict && map.MoveAt(500f, 130f) && !map.MoveAt(500f, 130.5f), $"map header inclusive (strict {strict})");

        // Given no cursor zones, or a veto over a close button Then the frame asks for no cursor there
        var cur = make(new Box(100f, 100f, 200f, 150f));
        cur.CursorVeto = static (x, y) => x > 280f;
        CursorKind open = cur.CursorAt(150f, 105f), veto = cur.CursorAt(290f, 105f);
        cur.Cursor = FrameCursor.None;
        check.Expect(open == CursorKind.Move && veto == CursorKind.None && cur.CursorAt(150f, 105f) == CursorKind.None,
            $"cursor veto ({open},{veto}) and none");
    }

    private static void LockAll(Checker check, Func<Box, WindowFrame> make)
    {
        // Given a movable, resizable window with no lock of its own, and every window locked
        // Then a move does not start and asks for no cursor, a resize still works, and a move works again once unlocked
        bool saved = UiKnobs.LockWindows.V;
        try
        {
            var b = new Box(100f, 100f, 300f, 200f);
            var f = make(b);
            f.ResizeEdges = R | B; f.Snap = false; f.MoveAnywhere = true; f.MinW = f.MinH = 50f;
            UiKnobs.LockWindows.V = true;
            f.Grab(150f, 150f, 0); f.Motion(250f, 250f); f.Release();
            float lockedX = b.X, lockedY = b.Y;
            CursorKind cursor = f.CursorAt(150f, 150f);
            f.Grab(400f, 200f, R); f.Motion(450f, 200f); f.Release();
            float wide = b.W;
            UiKnobs.LockWindows.V = false;
            f.Grab(150f, 150f, 0); f.Motion(170f, 160f); f.Release();
            check.Expect(lockedX == 100f && lockedY == 100f && cursor == CursorKind.None && wide == 350f && b.X == 120f && b.Y == 110f,
                $"lock all ({lockedX},{lockedY},{cursor}), resized {wide}, unlocked ({b.X},{b.Y}), want (100,100,None), 350, (120,110)");
        }
        finally { UiKnobs.LockWindows.V = saved; }
    }

    private static void Resize(Checker check, Func<Box, WindowFrame> make)
    {
        // Given the quickcast bar at x 100, 300 wide, floor 150, cap Max(80, Min(vw - 16, vw - X))
        // When the right edge is dragged 1000 px on a 1000 px screen Then it stops at 900; on a 200 px screen the floor
        // gives way to the 100 px cap
        float vw = 1000f;
        var qb = new Box(100f, 100f, 300f, 200f);
        var qc = make(qb);
        qc.ResizeEdges = R | B; qc.Snap = false; qc.MinW = 150f; qc.MinH = 60f; qc.MinBoundedByMax = true;
        qc.MaxSize = () => (Math.Max(80f, Math.Min(vw - 16f, vw - qb.X)), float.PositiveInfinity);
        qc.Grab(395f, 295f, R);
        qc.Motion(1395f, 295f);
        float wide = qb.W, high = qb.H;
        vw = 200f;
        qc.Motion(1395f, 295f);
        qc.Release();
        check.Expect(wide == 900f && high == 200f && qb.W == 100f, $"quickcast cap ({wide},{high}) then ({qb.W}), want (900,200) then 100");

        // Given the full map at (1700,100,400,300) on 1920: floor 380x300, cap the room to the right (220)
        // When its 16 px grip is dragged by (50,50) Then the cap gives way to the floor: 380 wide, 350 tall
        var mb = new Box(1700f, 100f, 400f, 300f);
        var map = make(mb);
        map.ResizeEdges = R | B; map.GripPx = 16f; map.ZoneScale = static () => 1f; map.Snap = false; map.MinW = 380f; map.MinH = 300f;
        map.MaxSize = () => (1920f - mb.X, float.PositiveInfinity);
        bool took = map.Press(2095f, 395f);
        map.Motion(2145f, 445f);
        map.Release();
        check.Expect(took && mb.X == 1700f && mb.W == 380f && mb.H == 350f, $"map resize ({mb.X},{mb.W},{mb.H}), want (1700,380,350)");

        // Given the dialog on a 16 px grid anchored at (960,540): x 100, 400 wide, 280 tall, floor 300x120
        // Then the right edge lands on a line (528), the left edge on a line (144) with the right still, the bottom on
        // a line (476), and with Snap off the width is free
        WindowSnap.Settings = Screen(16f, 0f);
        var db = new Box(100f, 200f, 400f, 280f);
        var dlg = make(db);
        dlg.ResizeEdges = L | R | B; dlg.ResizeSnap = FrameResizeSnap.Grid; dlg.MinSize = static () => (300f, 120f);
        dlg.Grab(500f, 300f, R); dlg.Motion(523.5f, 300f); dlg.Release();
        float rW = db.W;
        db.W = 400f;
        dlg.Grab(100f, 300f, L); dlg.Motion(137f, 300f); dlg.Release();
        float lX = db.X, lW = db.W;
        db.X = 100f; db.W = 400f;
        dlg.Grab(300f, 480f, B); dlg.Motion(300f, 483f); dlg.Release();
        float bH = db.H;
        db.H = 280f;
        dlg.Snap = false;
        dlg.Grab(500f, 300f, R); dlg.Motion(523.5f, 300f); dlg.Release();
        check.Expect(rW == 428f && lX == 144f && lW == 356f && bH == 276f && db.W == 423.5f,
            $"dialog grid resize (W {rW}, left {lX}/{lW}, H {bH}, free {db.W}), want (428, 144/356, 276, 423.5)");
        WindowSnap.Settings = Screen(0f, 0f);
    }

    private static void Square(Checker check, Func<Box, WindowFrame> make)
    {
        // Given the minimap at (1700,40), side 200 under a 20 px pill row, 4 px ring, side 100..400, its grip at the
        // bottom-left on a 1920x1080 screen, edge magnet 12
        // When the grip is dragged by (-50,10) Then the side grows by the larger travel to 250 and the top-right stays
        WindowSnap.Settings = Screen(0f, 12f);
        var mb = new Box(1700f, 40f, 200f, 220f);
        var mm = make(mb);
        mm.ResizeEdges = L | B; mm.GripCorners = RustHost.FrameGripBottomLeft; mm.Square = true;
        mm.SquareExtraH = static () => 20f; mm.Margins = static _ => new FrameMargins(4f, 4f, 4f, 4f);
        mm.MinW = 100f; mm.MaxSize = static () => (400f, 400f); mm.Viewport = static () => (1920f, 1080f);
        mm.Grab(1700f, 260f, L | B);
        mm.Motion(1650f, 270f);
        mm.Release();
        check.Expect(mb.X == 1650f && mb.Y == 40f && mb.W == 250f && mb.H == 270f, $"minimap square ({mb.X},{mb.Y},{mb.W},{mb.H}), want (1650,40,250,270)");
        WindowSnap.Settings = Screen(0f, 0f);
    }

    private static void Move(Checker check, Func<Box, WindowFrame> make)
    {
        // Given the minimap's ring of 4 px on a 1920x1080 screen When it is dragged far right Then the ring stays on
        // screen (x 1716); with the magnet on, 11 px short of the edge pulls the ring flush (x 1716 again)
        var mb = new Box(1700f, 40f, 200f, 220f);
        var mm = make(mb);
        mm.MoveAnywhere = true; mm.Margins = static _ => new FrameMargins(4f, 4f, 4f, 4f); mm.Viewport = static () => (1920f, 1080f);
        mm.Press(1750f, 100f); mm.Motion(1900f, 100f); mm.Release();
        float clamped = mb.X;
        mb.X = 1700f;
        WindowSnap.Settings = Screen(0f, 12f);
        mm.Press(1750f, 100f); mm.Motion(1755f, 100f); mm.Release();
        check.Expect(clamped == 1716f && mb.X == 1716f && mb.Y == 40f, $"minimap ring clamp ({clamped}) and edge pull ({mb.X},{mb.Y}), want 1716");
        WindowSnap.Settings = Screen(0f, 0f);

        // Given an owner's rect and an 800x600 viewport When it is dragged past the right Then it clamps to 600; a frame
        // with no viewport yet leaves it, unless it clamps always (to 0)
        var ob = new Box(100f, 100f, 200f, 150f);
        var own = make(ob);
        own.MoveAnywhere = true; own.Viewport = static () => (800f, 600f);
        own.Press(150f, 110f); own.Motion(900f, 110f); own.Release();
        float vpX = ob.X;
        ob.X = 100f;
        own.Viewport = static () => (0f, 0f);
        own.Press(150f, 110f); own.Motion(900f, 110f); own.Release();
        float noVp = ob.X;
        ob.X = 100f;
        own.ClampAlways = true;
        own.Press(150f, 110f); own.Motion(900f, 110f); own.Release();
        check.Expect(vpX == 600f && noVp == 850f && ob.X == 0f, $"owner rect clamp ({vpX},{noVp},{ob.X}), want (600,850,0)");

        // Given a 50 px rect drawn 300 px tall (the dialog's panel) When it is dragged to the bottom Then the drawn panel
        // stays on a 600 px screen (y 300)
        var pb = new Box(100f, 100f, 200f, 50f);
        var panel = make(pb);
        panel.MoveAnywhere = true; panel.Viewport = static () => (800f, 600f); panel.MoveSize = static () => (200f, 300f);
        panel.Press(150f, 110f); panel.Motion(150f, 600f); panel.Release();
        check.Expect(pb.Y == 300f && pb.H == 50f, $"derived size clamp ({pb.Y},{pb.H}), want (300,50)");
    }

    private static void Grabs(Checker check, Func<Box, WindowFrame> make)
    {
        // Given Workshop's rule: the grid only once the window moved Then a fresh press shows none, a motion shows it,
        // and a release without motion still saves
        int saved = 0;
        var wb = new Box(100f, 100f, 300f, 200f);
        var ws = make(wb);
        ws.MoveAnywhere = true; ws.Clamp = false; ws.Snap = false; ws.GridAfterMotion = true; ws.OnPlaced = _ => saved++;
        ws.Press(150f, 110f);
        bool before = WindowFrame.AnyPlacing;
        ws.Motion(160f, 110f);
        bool after = WindowFrame.AnyPlacing;
        ws.Release();
        ws.Press(150f, 110f); ws.Release();
        check.Expect(!before && after && saved == 2 && !WindowFrame.AnyPlacing, $"grid after motion ({before},{after}) saved={saved}");

        // Given the minimap's 4 px threshold on its body but not its grip Then the grip resizes at once
        var mb = new Box(100f, 100f, 200f, 150f);
        var mm = make(mb);
        mm.MoveAnywhere = true; mm.ResizeEdges = R | B; mm.DragThreshold = 4f; mm.ThresholdResizes = false;
        mm.Press(295f, 245f);
        bool gripNow = mm.Placing && mm.Resizing;
        mm.Release();
        mm.Press(150f, 150f);
        bool bodyWaits = mm.Active && !mm.Placing;
        mm.Cancel();

        // Given its lock, which pins only the position Then a locked grip still resizes and a locked body does not move
        bool locked = true;
        mm.Locked = () => locked; mm.LockStopsResize = false; mm.DragThreshold = 0f;
        bool gripTook = mm.Press(295f, 245f) && mm.Resizing;
        mm.Cancel();
        bool bodyTook = mm.Press(150f, 150f);
        check.Expect(gripNow && bodyWaits && gripTook && !bodyTook, $"grip at once ({gripNow},{bodyWaits}), lock pins position ({gripTook},{bodyTook})");

        // Given the chat grip's lock Then a locked press on it is the frame's, with no grab
        var cb = new Box(100f, 100f, 300f, 200f);
        var chat = make(cb);
        chat.ResizeEdges = R | B; chat.Locked = () => locked; chat.SwallowLockedZones = true;
        bool swallowed = chat.Press(395f, 295f) && !chat.Active;
        locked = false;

        // Given a click Then the release's point is kept for the click handler
        float clickX = 0f;
        var kb = new Box(100f, 100f, 200f, 150f);
        var click = make(kb);
        click.MoveAnywhere = true; click.DragThreshold = 4f;
        click.OnClick = () => clickX = click.LastX;
        click.Press(150f, 125f); click.Release(152f, 126f);
        check.Expect(swallowed && clickX == 152f && kb.X == 100f, $"locked grip swallowed ({swallowed}), click at {clickX}");
    }

    private static void Sources(Checker check)
    {
        // Given a several-rect source at slot 30 When a gather leaves out one of its items by identity Then only the
        // other comes back; a second registration at the slot is ignored; unregistering empties it
        const int slot = 30;
        if (WindowSnap.HasSource(slot)) { check.Expect(false, "snap slot 30 is free for the self-check"); return; }
        object me = new(), other = new();
        WindowSnap.EndInject();
        try
        {
            WindowSnap.Register(slot, (ref SnapRectSink sink) =>
            {
                if (!ReferenceEquals(sink.Exclude, me)) sink.Add(1f, 2f, 3f, 4f);
                if (!ReferenceEquals(sink.Exclude, other)) sink.Add(5f, 6f, 7f, 8f);
            });
            WindowSnap.Register(slot, (ref SnapRectSink sink) => sink.Add(9f, 9f, 9f, 9f));
            uint skip = ~WindowSnap.Skip(slot);
            NuiSnapRect[] got = WindowSnap.Gather(skip, me, includeNui: false);
            NuiSnapRect[] all = WindowSnap.Gather(skip, includeNui: false);
            check.Expect(got.Length == 1 && got[0].X == 5f && got[0].H == 8f && all.Length == 2,
                $"exclusion by identity ({got.Length} of {all.Length})");
        }
        finally
        {
            WindowSnap.Unregister(slot);
        }
        check.Expect(!WindowSnap.HasSource(slot), "unregister frees the slot");

        // Given injected neighbours Then a gather answers them and nothing live
        var fake = new[] { new NuiSnapRect { X = 10f, Y = 20f, W = 30f, H = 40f } };
        WindowSnap.Inject(fake, (640f, 480f));
        NuiSnapRect[] injected = WindowSnap.Gather(0u);
        (float W, float H) vp = WindowSnap.Viewport;
        WindowSnap.EndInject();
        check.Expect(ReferenceEquals(injected, fake) && vp.W == 640f && vp.H == 480f, $"injected neighbours and viewport ({vp.W}x{vp.H})");

        // Given a placing source outside the frames Then the grid's placing state follows it, registered once
        bool placing = false;
        Func<bool> src = () => placing;
        WindowSnap.RegisterPlacing(src);
        WindowSnap.RegisterPlacing(src);
        try
        {
            bool idle = WindowSnap.AnyPlacing;
            placing = true;
            bool busy = WindowSnap.AnyPlacing;
            WindowSnap.UnregisterPlacing(src);
            bool gone = WindowSnap.AnyPlacing;
            check.Expect(!idle && busy && !gone, $"placing source ({idle},{busy},{gone}), want (False,True,False)");
        }
        finally
        {
            WindowSnap.UnregisterPlacing(src);
        }
    }

    private static void ShiftUnsnap(Checker check, Func<Box, WindowFrame> make)
    {
        bool? savedSuppressed = WindowSnap.SetSuppressedForCheck(null);
        try
        {
            // Move: grid + edge + neighbour all suppressed by Shift while viewport clamp stays active,
            // and starting a drag with Shift held still gathers neighbours so releasing Shift mid-drag snaps.
            WindowSnap.Settings = Screen(16f, WindowSnap.EdgeMagnet);
            WindowSnap.Inject(new[] { new NuiSnapRect { X = 0f, Y = 90f, W = 200f, H = 80f } }, (1920f, 1080f));
            var mb = new Box(210f, 100f, 100f, 50f);
            var mf = make(mb);
            mf.MoveAnywhere = true;

            WindowSnap.SetSuppressedForCheck(true);
            mf.Press(220f, 110f);
            bool movedBeforeMotion = WindowFrame.AnyMovedPlacing;
            mf.Motion(215f, 110f); // raw (205, 100) near neighbour (200, 90)
            bool movedAfterMotion = WindowFrame.AnyMovedPlacing;
            float sx = mb.X, sy = mb.Y;
            // Release Shift mid-drag -> immediately snaps to neighbour (200, 90)
            WindowSnap.SetSuppressedForCheck(false);
            mf.Motion(215f, 110f);
            float nx = mb.X, ny = mb.Y;
            // Hold Shift again mid-drag -> returns to raw (205, 100)
            WindowSnap.SetSuppressedForCheck(true);
            mf.Motion(215f, 110f);
            float ux = mb.X, uy = mb.Y;
            // Drag past left edge -> viewport clamp still applies
            mf.Motion(-100f, 110f);
            float clampedX = mb.X;
            mf.Release();
            bool movedAfterRelease = WindowFrame.AnyMovedPlacing;
            check.Expect(!movedBeforeMotion && movedAfterMotion && !movedAfterRelease,
                $"AnyMovedPlacing lifecycle ({movedBeforeMotion},{movedAfterMotion},{movedAfterRelease}), want (False,True,False)");
            check.Expect(sx == 205f && sy == 100f && nx == 200f && ny == 90f && ux == 205f && uy == 100f && clampedX == 0f,
                $"Shift move unsnap/resnap/clamp (start {sx},{sy}, snap {nx},{ny}, unsnap {ux},{uy}, clamp {clampedX})");

            // Far-edge resize: skips grid and screen-edge magnet while respecting MinW.
            var fb = new Box(1500f, 100f, 400f, 200f);
            var ff = make(fb);
            ff.ResizeEdges = R | B; ff.ResizeSnap = FrameResizeSnap.Far; ff.MinW = 200f; ff.MinH = 100f;
            ff.Grab(1900f, 200f, R); ff.Motion(1915f, 200f); ff.Release();
            float farUnsnapped = fb.W;
            fb.W = 400f;
            ff.Grab(1900f, 200f, R); ff.Motion(1500f, 200f); ff.Release();
            float farFloored = fb.W;
            check.Expect(farUnsnapped == 415f && farFloored == 200f,
                $"Shift far resize ({farUnsnapped},{farFloored}), want (415,200)");

            // Neighbour-window resize snap: Shift held on press suppresses SnapResizeToRects while still gathering
            // neighbours, releasing Shift mid-resize snaps immediately, holding Shift again restores raw size.
            WindowSnap.Settings = Screen(0f, WindowSnap.EdgeMagnet);
            WindowSnap.Inject(new[] { new NuiSnapRect { X = 0f, Y = 780f, W = 520f, H = 300f } }, (1920f, 1080f));
            var nb = new Box(0f, 400f, 400f, 300f);
            var nf = make(nb);
            nf.ResizeEdges = R | B; nf.ResizeSnap = FrameResizeSnap.Far; nf.MinW = 200f; nf.MinH = 120f;
            WindowSnap.SetSuppressedForCheck(true);
            nf.Grab(398f, 698f, R | B);
            nf.Motion(398f + 114f, 698f + 75f);
            float nStartW = nb.W, nStartH = nb.H;
            WindowSnap.SetSuppressedForCheck(false);
            nf.Motion(398f + 114f, 698f + 75f);
            float nSnapW = nb.W, nSnapH = nb.H;
            WindowSnap.SetSuppressedForCheck(true);
            nf.Motion(398f + 114f, 698f + 75f);
            float nUnsnapW = nb.W, nUnsnapH = nb.H;
            nf.Release();
            check.Expect(nStartW == 514f && nStartH == 375f && nSnapW == 520f && nSnapH == 380f
                         && nUnsnapW == 514f && nUnsnapH == 375f,
                $"Shift neighbour resize unsnap/resnap ({nStartW},{nStartH} -> {nSnapW},{nSnapH} -> {nUnsnapW},{nUnsnapH})");

            // Grid resize (right + left edges): exact pointer delta, left edge still >= 0.
            WindowSnap.Settings = Screen(16f, 0f);
            var db = new Box(100f, 200f, 400f, 280f);
            var df = make(db);
            df.ResizeEdges = L | R | B; df.ResizeSnap = FrameResizeSnap.Grid; df.MinSize = static () => (300f, 120f);
            df.Grab(500f, 300f, R); df.Motion(523.5f, 300f); df.Release();
            float grW = db.W;
            db.W = 400f;
            df.Grab(100f, 300f, L); df.Motion(137f, 300f); df.Release();
            float glX = db.X, glW = db.W;
            db.X = 100f; db.W = 400f;
            df.Grab(100f, 300f, L); df.Motion(-50f, 300f); df.Release();
            float glClampX = db.X, glClampW = db.W;
            check.Expect(grW == 423.5f && glX == 137f && glW == 363f && glClampX == 0f && glClampW == 500f,
                $"Shift grid resize (R {grW}, L {glX}/{glW}, clamp {glClampX}/{glClampW})");

            // Square resize: skips edge magnet while preserving viewport fit cap.
            WindowSnap.Settings = Screen(0f, WindowSnap.EdgeMagnet);
            var sb = new Box(100f, 40f, 200f, 220f);
            var sf = make(sb);
            sf.ResizeEdges = R | B; sf.GripCorners = RustHost.FrameGripBottomRight; sf.Square = true;
            sf.SquareExtraH = static () => 20f; sf.Margins = static _ => new FrameMargins(4f, 4f, 4f, 4f);
            sf.MinW = 100f; sf.MaxSize = static () => (2000f, 2000f); sf.Viewport = static () => (2000f, 2000f);
            sf.Grab(300f, 260f, R | B); sf.Motion(1910f, 260f); sf.Release();
            float sqUnsnapped = sb.W;
            sb.W = 200f; sb.H = 220f;
            sf.Grab(300f, 260f, R | B); sf.Motion(2050f, 260f); sf.Release();
            float sqCapped = sb.W;
            check.Expect(sqUnsnapped == 1810f && sqCapped == 1896f,
                $"Shift square resize ({sqUnsnapped},{sqCapped}), want (1810,1896)");
        }
        finally
        {
            WindowSnap.EndInject();
            WindowSnap.SetSuppressedForCheck(savedSuppressed);
        }
    }
}
