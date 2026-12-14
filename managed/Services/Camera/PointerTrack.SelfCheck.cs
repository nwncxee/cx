using CX.Framework;

namespace CX.Services.Camera;

/// <summary>The verified pointer track against warp echoes, XWayland unemulated snapbacks, cross-drag release-warp
/// echoes, capture-end OS ordering, and cursor hold. Oracle: hand-worked pixel deltas for a 1920x1080 window
/// (edge band 240 x 135, warp target tolerance 270) and 1920x1042 maximized KDE window.</summary>
internal static class PointerTrackSelfCheck
{
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "PointerTrack.SelfCheck");
        var t = new PointerTrack();
        int dx, dy, wx, wy;
        bool moved, warp;

        // Given a look begun at (900, 500)
        // When the cursor moves to (910, 497)
        // Then the turn is (10, -3) and no warp is asked for
        t.Begin(900, 500, 1920, 1080, false);
        moved = t.Feed(910, 497, out dx, out dy, out warp, out _, out _);
        check.Expect(moved && dx == 10 && dy == -3 && !warp, $"a small move turns by itself ({dx},{dy} warp {warp})");

        // Given the cursor near the right edge
        // When it reaches the band's first pixel, and before that the pixel inside it
        // Then only the band's pixel asks for a warp to the centre, and both turn by their own size
        t.Begin(1660, 500, 1920, 1080, false);
        moved = t.Feed(1679, 500, out dx, out _, out warp, out _, out _);
        check.Expect(moved && dx == 19 && !warp, $"one pixel short of the band warps nothing ({dx} warp {warp})");
        moved = t.Feed(1680, 500, out dx, out dy, out warp, out wx, out wy);
        check.Expect(moved && dx == 1 && dy == 0 && warp && wx == 960 && wy == 540, $"the edge band warps to the centre ({dx},{dy} warp {warp} to {wx},{wy})");

        // Given that warp's echo is lost
        // When the next real move lands 100 px right of the centre
        // Then the turn is (100, -2), not the distance from the edge and not cut short
        moved = t.Feed(1060, 538, out dx, out dy, out _, out _, out _);
        check.Expect(moved && dx == 100 && dy == -2, $"a lost echo costs nothing ({dx},{dy})");

        // Given a warp from the edge band
        // When one event fewer than the stale limit, queued from before the warp, arrives after it
        // Then each is dropped, the echo turns nothing, and the move after it turns by itself
        t = new PointerTrack();
        t.Begin(1660, 500, 1920, 1080, false);
        t.Feed(1700, 500, out _, out _, out _, out _, out _);
        bool any = false;
        for (int i = 1; i < PointerTrack.StaleLimit; i++) any |= t.Feed(1700 + (i % 40), 502, out _, out _, out _, out _, out _);
        moved = t.Feed(960, 540, out dx, out dy, out _, out _, out _);
        bool next = t.Feed(950, 541, out int ndx, out int ndy, out _, out _, out _);
        check.Expect(!any && t.Dropped == PointerTrack.StaleLimit - 1 && t.Lost == 0, $"stale edge events are dropped (dropped {t.Dropped}, lost {t.Lost})");
        check.Expect(!moved && next && ndx == -10 && ndy == 1, $"the echo turns nothing and the next move turns by itself ({dx},{dy} then {ndx},{ndy})");

        // Given a warp with more queued events behind it than the stale limit (both interior and edge)
        // When those stale events drain
        // Then NO second overlapping warp is ever fired (preventing double-warp snapback), and the late echo turns nothing
        t = new PointerTrack();
        t.Begin(1660, 500, 1920, 1080, false);
        t.Feed(1700, 500, out _, out _, out _, out _, out _);
        bool overlapWarp = false;
        for (int i = 1; i <= PointerTrack.StaleLimit + 8; i++)
        {
            t.Feed(1700 + (i % 40), 500, out _, out _, out warp, out _, out _);
            overlapWarp |= warp;
        }
        moved = t.Feed(960, 540, out dx, out _, out _, out _, out _);
        next = t.Feed(963, 540, out ndx, out _, out _, out _, out _);
        check.Expect(!overlapWarp && t.Warps == 1 && !moved && next && ndx == 3,
            $"late echo behind >StaleLimit edge events never overlaps warps (overlap {overlapWarp}, warps {t.Warps}, echo {dx}, next {ndx})");

        // Given two warps in one look, each with stale events and an echo
        // When the second warp's stale events would reach the limit only counted with the first's
        // Then neither warp is lost
        t = new PointerTrack();
        t.Begin(1660, 500, 1920, 1080, false);
        for (int round = 0; round < 2; round++)
        {
            t.Feed(1700, 500, out _, out _, out _, out _, out _);
            for (int i = 0; i < PointerTrack.StaleLimit / 2 + 1; i++) t.Feed(1701, 500, out _, out _, out _, out _, out _);
            t.Feed(960, 540, out _, out _, out _, out _, out _);
            // Confirm post-warp motion near center before walking back out to the right edge.
            t.Feed(1100, 520, out _, out _, out _, out _, out _);
            t.Feed(1400, 510, out _, out _, out _, out _, out _);
            t.Feed(1660, 500, out _, out _, out _, out _, out _);
        }
        check.Expect(t.Lost == 0 && t.Warps == 2, $"two warps in one look count their stale events apart (lost {t.Lost}, warps {t.Warps})");

        // Given XWayland echoes a warp at centre while KWin leaves the physical pointer at the edge (unemulated snapback)
        // When the next motion arrives back at the pre-warp edge
        // Then only the incremental delta from the edge is emitted (never the jump from centre), cooldown delays retry,
        // and a second snapback disables warping cleanly
        t = new PointerTrack();
        t.Begin(150, 500, 1920, 1042, false);
        t.Feed(155, 500, out _, out _, out warp, out wx, out wy);
        bool echoMoved = t.Feed(wx, wy, out _, out _, out _, out _, out _);
        moved = t.Feed(158, 500, out dx, out dy, out bool snapWarp, out _, out _);
        check.Expect(warp && !echoMoved && moved && dx == 3 && dy == 0 && !snapWarp && t.Snapbacks == 1 && !t.WarpsIgnored,
            $"first XWayland snapback recovers true delta without jumping (dx {dx}, dy {dy}, snapbacks {t.Snapbacks})");
        bool cooledWarp = false;
        for (int i = 1; i <= PointerTrack.SnapbackCooldown; i++)
        {
            t.Feed(158 + i, 500, out _, out _, out warp, out _, out _);
            cooledWarp |= warp;
        }
        t.Feed(158 + PointerTrack.SnapbackCooldown + 1, 500, out _, out _, out bool retryWarp, out wx, out wy);
        t.Feed(wx, wy, out _, out _, out _, out _, out _);
        moved = t.Feed(158 + PointerTrack.SnapbackCooldown + 4, 500, out dx, out _, out bool afterWarp, out _, out _);
        check.Expect(!cooledWarp && retryWarp && moved && dx == 3 && !afterWarp && t.WarpsIgnored && t.Snapbacks == 2,
            $"second XWayland snapback stops warping cleanly (cooled {cooledWarp}, retry {retryWarp}, dx {dx}, ignored {t.WarpsIgnored})");

        // Given a compositor that silently drops warps without ever echoing
        // When the cursor stays at the edge for more events than StaleLimit
        // Then warping pauses after the single drop with zero second warp and zero center-distance jumps
        t = new PointerTrack();
        t.Begin(1660, 500, 1920, 1080, false);
        t.Feed(1700, 500, out _, out _, out _, out _, out _);
        int worst = 0;
        bool extraWarp = false;
        for (int i = 1; i <= PointerTrack.StaleLimit + 12; i++)
        {
            t.Feed(1700 + i * 2, 500, out dx, out _, out warp, out _, out _);
            extraWarp |= warp;
            if (System.Math.Abs(dx) > worst) worst = System.Math.Abs(dx);
        }
        check.Expect(t.WarpsIgnored && !extraWarp && t.Warps == 1 && worst <= 2,
            $"silently dropped warps stop without overlapping or jumping (worst {worst}, warps {t.Warps}, ignored {t.WarpsIgnored})");

        // Given Drag 1 released with a warp back to (150, 500) and Drag 2 began at (960, 521) ahead of that echo
        // When the stale MotionNotify(150, 500) arrives during Drag 2
        // Then it emits zero delta, and the next real motion from either side emits only its own delta
        t = new PointerTrack();
        t.Begin(150, 500, 1920, 1042, false);
        t.ArmReleaseWarp(150, 500);
        t.Begin(960, 521, 1920, 1042, false);
        moved = t.Feed(150, 500, out dx, out dy, out warp, out _, out _);
        next = t.Feed(154, 500, out ndx, out ndy, out _, out _, out _);
        check.Expect(!moved && dx == 0 && dy == 0 && !warp && next && ndx == 4 && ndy == 0,
            $"stale release-warp echo is fenced across drags (echo {dx},{dy}, next {ndx},{ndy})");

        // Given the capture-end planner on Linux vs Windows
        // Then Linux warps BEFORE ungrab/unhide (for XWayland cursor_position_hint) and Windows warps AFTER relative mode exits
        RustCaptureEndPlan lin = RustHost.PointerCapturePlanEnd(true, true, true, false, true, 1);
        RustCaptureEndPlan win = RustHost.PointerCapturePlanEnd(false, true, true, false, false, 1);
        check.Expect(lin.WarpBeforeRelease == 1 && lin.WarpAfterRelease == 0 && lin.RestoreCursor == 1,
            $"Linux capture end warps before release (before {lin.WarpBeforeRelease}, after {lin.WarpAfterRelease})");
        check.Expect(win.WarpBeforeRelease == 0 && win.WarpAfterRelease == 1 && win.RestoreCursor == 0,
            $"Windows capture end warps after release (before {win.WarpBeforeRelease}, after {win.WarpAfterRelease})");

        // Given the action camera begins by warping to the centre
        // When a move from before that warp arrives from where the cursor was
        // Then it is dropped, and the moves after turn by their own size
        t.Begin(960, 540, 1920, 1080, true);
        moved = t.Feed(200, 900, out _, out _, out _, out _, out _);
        next = t.Feed(966, 540, out dx, out dy, out _, out _, out _);
        check.Expect(!moved && next && dx == 6 && dy == 0, $"the action camera's first warp drops the old position ({dx},{dy})");

        // Given a capture begun in a 1920x1080 window
        // When the window shrinks to 1280x720 mid-capture and the cursor reaches the new edge band
        // Then the warp goes to the new centre
        t.Begin(900, 360, 1920, 1080, false);
        t.Size(1280, 720);
        t.Feed(1130, 360, out _, out _, out warp, out wx, out wy);
        check.Expect(warp && wx == 640 && wy == 360, $"a resize moves the edge band and the centre (warp {warp} to {wx},{wy})");

        // Given a capture began with the cursor shown
        // When the engine hides it, shows it and asks its state mid-look
        // Then each call answers hidden, and the release restores the last state asked for
        var h = new CursorHold();
        h.Begin(1);
        int a1 = h.Ask(0), a2 = h.Ask(1), a3 = h.Ask(-1);
        check.Expect(h.Held && a1 == 0 && a2 == 0 && a3 == 0 && h.End() == 1 && !h.Held, $"a mid-look show is held for the release ({a1},{a2},{a3})");
        h.Begin(1);
        h.Ask(0);
        check.Expect(h.End() == 0, "a mid-look hide stays hidden after the release");
        h.Begin(0);
        h.Ask(-1);
        check.Expect(h.End() == 0, "a cursor hidden before the capture stays hidden after it");

        log.Info(check.Ok ? "PointerTrack.SelfCheck: passed" : "PointerTrack.SelfCheck: FAILED");
    }
}
