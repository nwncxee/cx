using System;
using CX.Framework;

namespace CX.Ui;

/// <summary>Off-device self-checks for <see cref="WindowPlacement"/>: verifies default placement, move/size/bounds
/// persistence, viewport clamping, reset, and that resizing before moving never pins a window to <c>(0, 0)</c>.</summary>
internal static class WindowPlacementSelfCheck
{
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "WindowPlacement.SelfCheck");

        // 1. Sized placement: default, resize-before-move keeps unplaced, SaveBounds pins all four, Reset restores defaults
        var g = new KnobGroup("cx-wp-check", "Interface", "Test", null, null, true, Effect.Live, null, null, "", register: false);
        var sized = new WindowPlacement(g, prefix: "qc", sized: true, defaultW: 260f, defaultH: 400f, minW: 50f, minH: 50f);

        sized.ResolveSize(1920, 1080, 140f, 100f, 16f, out float w0, out float h0);
        sized.ResolvePosition(1920, 1080, w0, h0, 1646f, 285f, out float x0, out float y0);
        check.Expect(!sized.IsPlaced && w0 == 260f && h0 == 400f && x0 == 1646f && y0 == 285f,
            $"unplaced sized WindowPlacement uses defaults ({x0},{y0},{w0},{h0})");

        sized.SaveSize(420f, 680f);
        sized.ResolveSize(1920, 1080, 140f, 100f, 16f, out float w1, out float h1);
        sized.ResolvePosition(1920, 1080, w1, h1, 1486f, 168f, out float x1, out float y1);
        check.Expect(!sized.IsPlaced && w1 == 420f && h1 == 680f && x1 == 1486f && y1 == 168f,
            $"SaveSize updates W/H without forcing Placed=true at (0,0) (placed={sized.IsPlaced}, {x1},{y1},{w1},{h1})");

        sized.SaveBounds(1100f, 220f, 500f, 700f);
        sized.ResolveSize(1920, 1080, 140f, 100f, 16f, out float w2, out float h2);
        sized.ResolvePosition(1920, 1080, w2, h2, 0f, 0f, out float x2, out float y2);
        check.Expect(sized.IsPlaced && x2 == 1100f && y2 == 220f && w2 == 500f && h2 == 700f,
            $"SaveBounds persists and restores full rect ({x2},{y2},{w2},{h2})");

        // Clamping when viewport shrinks on a new session
        sized.ResolveSize(800, 600, 140f, 100f, 16f, out float wSmall, out float hSmall);
        sized.ResolvePosition(800, 600, wSmall, hSmall, 0f, 0f, out float xSmall, out float ySmall);
        check.Expect(wSmall == 500f && hSmall == 584f && xSmall == 300f && ySmall == 16f,
            $"Resolve clamps saved bounds to smaller viewport ({xSmall},{ySmall},{wSmall},{hSmall})");

        sized.Reset();
        check.Expect(!sized.IsPlaced && sized.X.V == 0f && sized.Y.V == 0f && sized.W!.V == 260f && sized.H!.V == 400f,
            "Reset clears Placed and returns X/Y/W/H to defaults");

        // 2. Width-only placement
        var widthOnly = new WindowPlacement(g, prefix: "dlg", hasW: true, defaultW: 0f, minW: 0f);
        widthOnly.SaveWidth(540f);
        check.Expect(widthOnly.W != null && widthOnly.H == null && widthOnly.W.V == 540f && !widthOnly.IsPlaced,
            "hasW placement saves width without creating H or setting Placed");

        // 3. Position-only placement
        var posOnly = new WindowPlacement(g, prefix: "mm_");
        posOnly.SavePosition(900f, 50f);
        posOnly.ResolvePosition(1920, 1080, 210f, 235f, 0f, 0f, out float px, out float py);
        check.Expect(posOnly.W == null && posOnly.H == null && posOnly.IsPlaced && px == 900f && py == 50f,
            $"position-only placement saves and restores ({px},{py})");

        // 4. Viewport-aware anchor capture, grow/shrink/restore, explicit reanchor, legacy EnsureAnchored, Reset
        var anchored = new WindowPlacement(g, prefix: "hud_");
        anchored.SavePosition(10f, 770f, 400f, 300f, 1920, 1080); // bottom-left: (10, -10) from bottom-left
        check.Expect(anchored.HasAnchor && anchored.AnchorPoint.V == "bl" && anchored.OffX.V == 10f && anchored.OffY.V == -10f,
            $"bottom-left auto anchor captured ({anchored.AnchorPoint.V},{anchored.OffX.V},{anchored.OffY.V})");
        anchored.ResolvePosition(2560, 1440, 400f, 300f, 0f, 0f, out float axG, out float ayG);
        check.Expect(axG == 10f && ayG == 1130f, $"bottom-left grows with viewport ({axG},{ayG})");
        anchored.ResolvePosition(800, 600, 400f, 300f, 0f, 0f, out float axS, out float ayS);
        check.Expect(axS == 10f && ayS == 290f, $"bottom-left shrinks cleanly ({axS},{ayS})");
        anchored.ResolvePosition(300, 200, 400f, 300f, 0f, 0f, out float axC, out float ayC);
        check.Expect(axC == 0f && ayC == 0f, $"oversized viewport clamps to (0,0) ({axC},{ayC})");
        anchored.ResolvePosition(1920, 1080, 400f, 300f, 0f, 0f, out float axR, out float ayR);
        check.Expect(axR == 10f && ayR == 770f, $"restoring viewport restores exact position ({axR},{ayR})");

        // Explicit anchor change re-references current position without moving it.
        anchored.AnchorMode.Set("br");
        anchored.Reanchor(10f, 770f, 400f, 300f, 1920, 1080);
        check.Expect(anchored.AnchorPoint.V == "br" && anchored.OffX.V == -1510f && anchored.OffY.V == -10f,
            $"explicit reanchor keeps live spot ({anchored.AnchorPoint.V},{anchored.OffX.V},{anchored.OffY.V})");
        anchored.ResolvePosition(2560, 1440, 400f, 300f, 0f, 0f, out float bxG, out float byG);
        check.Expect(bxG == 650f && byG == 1130f, $"explicit bottom-right anchor tracks right+bottom ({bxG},{byG})");

        // SaveBounds captures anchor atomically.
        var sAnchored = new WindowPlacement(g, prefix: "sa_", sized: true, defaultW: 300f, defaultH: 200f);
        sAnchored.SaveBounds(1600f, 860f, 300f, 200f, 1920, 1080);
        check.Expect(sAnchored.AnchorPoint.V == "br" && sAnchored.OffX.V == -20f && sAnchored.OffY.V == -20f,
            $"SaveBounds captures bottom-right anchor ({sAnchored.AnchorPoint.V},{sAnchored.OffX.V},{sAnchored.OffY.V})");

        // Legacy placement without AnchorPoint migrates transiently via EnsureAnchored without arming KnobFile.
        var legacy = new WindowPlacement(g, prefix: "lg_");
        legacy.SavePosition(1680f, 20f);
        int armsBefore = KnobFile.HeldArms;
        legacy.EnsureAnchored(1920, 1080, 200f, 100f);
        int armsAfter = KnobFile.HeldArms;
        legacy.ResolvePosition(2560, 1440, 200f, 100f, 0f, 0f, out float lxG, out float lyG);
        check.Expect(armsAfter == armsBefore && legacy.AnchorPoint.V == "tr" && lxG == 2320f && lyG == 20f,
            $"EnsureAnchored captures transiently without arming KnobFile ({legacy.AnchorPoint.V},{lxG},{lyG}, arms {armsBefore}->{armsAfter})");

        anchored.Reset();
        check.Expect(!anchored.IsPlaced && anchored.AnchorMode.V == UiAnchor.ModeAuto && !anchored.HasAnchor
                     && anchored.OffX.V == 0f && anchored.OffY.V == 0f,
            "Reset clears Anchor, AnchorPoint, OffX, and OffY");

        log.Info(check.Ok ? "WindowPlacement.SelfCheck: passed" : "WindowPlacement.SelfCheck: FAILED");
    }
}
