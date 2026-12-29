using System.Diagnostics;
using CX.Framework;
using CX.Ui;

namespace CX.Alloy;

/// <summary>The load's wait as the player meets it, with no device and no game: each present is <see cref="DrawSurface"/>, what is
/// missing is draws that say they wait for a shader, and the hold's clock is moved by hand. The rule itself has its tests in
/// <c>cx_core::services::load_wait</c>.</summary>
internal static unsafe partial class LightmapBake
{
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void LoadWaitSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "LightmapBake.LoadWaitSelfCheck");
        UiCategory.Declare();   // the wait's setting is one of the UI's, whose groups declare in their own order first
        ExtenderLog? live = _log;
        bool edge = _edgePending, armed = _noLoadEdge, master = Lightmap.G.Master!.V;
        int wait = UiKnobs.LoadWait.V, swap = UiKnobs.AreaSwap.V;
        try
        {
            _log = null;
            (_noLoadEdge, Lightmap.G.Master!.V) = (false, true);
            UiKnobs.LoadWait.SetTransient(UiKnobs.LoadWait.Default);
            check.Expect(LoadProgress.WaitsMatch, "the wait's answer is laid out as Rust lays it out");
            check.Expect(UiKnobs.LoadWait.Default == 20 && UiKnobs.LoadWait.Min == 0 && UiKnobs.LoadWait.Max == 45 && UiKnobs.LoadWait.Max <= CapSeconds,
                "ui.loadwait goes from none to the ceiling of every hold, 20 s unless the player says otherwise");
            OutlastsTheBake(check);
            EndsAtTheCeiling(check);
            NeedsNoBake(check);
            GivesASilentHoldItsCover(check);
            StepsAsideForWhatThePlayerIsToRead(check);
            IsOverForAPlayerWhoWillNotWait(check);
            StaysUnderTheAreaChange(check);
        }
        finally
        {
            AreaSwap.Cancel();
            LoadProgress.WaitEnd();
            Revoke();
            UiKnobs.LoadWait.SetTransient(wait);
            UiKnobs.AreaSwap.SetTransient(swap);
            (_log, _edgePending, _noLoadEdge, Lightmap.G.Master!.V) = (live, edge, armed, master);
        }
        log.Info(check.Ok ? "LightmapBake.LoadWaitSelfCheck: passed" : "LightmapBake.LoadWaitSelfCheck: FAILED");
    }

    /// <summary>A frame that shows the area, in which so many draws wait for their shader, and its present.</summary>
    private static void Present(int missing)
    {
        for (int i = 0; i < missing; i++) LoadProgress.BuildWaits("a shader of the self-check's");
        _hold.Painted = PostChain.ResolveSeq - 1;
        DrawSurface();
        LoadProgress.FrameEnds();
    }

    // Given an area whose cover is up for the bake, and one draw near the player that waits for its shader
    // When the bake's own time is over
    // Then the cover stays, until the shader is built
    private static void OutlastsTheBake(Checker check)
    {
        AreaLoadedSent(canHold: true, canWait: true);
        Present(1);
        _holdT0 -= ((long)Lightmap.HoldSeconds.Max + 1) * Stopwatch.Frequency;
        Present(1);
        check.Expect(Covering, "the cover went with the bake's time, over a draw that is still missing");
        Present(0);
        check.Expect(!Held && !LoadProgress.WaitOwed, "nothing is missing and the bake's time is over, and the cover stays");
    }

    // Given a cover that something missing keeps up
    // When it has been up for as long as any hold may be
    // Then it goes
    private static void EndsAtTheCeiling(Checker check)
    {
        AreaLoadedSent(canHold: true, canWait: true);
        Present(1);
        _holdT0 -= ((long)CapSeconds + 1) * Stopwatch.Frequency;
        Present(1);
        check.Expect(!Held && !LoadProgress.WaitOwed, "a missing draw keeps the cover past the ceiling of every hold");
    }

    // Given a load with no hold for the bake
    // When a draw is missing from the area's first frame
    // Then that frame was drawn as one nobody sees, a cover goes up on it, and it goes when nothing is missing
    private static void NeedsNoBake(Checker check)
    {
        AreaLoadedSent(canHold: false, canWait: true);
        check.Expect(!Held && StageResources.Covered, "a cover went up before the area was shown, or its first frame is drawn as one that is seen");
        Present(1);
        check.Expect(Covering && StageResources.Covered, "the area is shown with a draw missing");
        Present(0);
        check.Expect(!Held && !StageResources.Covered, "the cover outlived what it was for");

        AreaLoadedSent(canHold: false, canWait: true);
        Present(0);
        check.Expect(!Held && !LoadProgress.WaitOwed && !StageResources.Covered, "a cover went up over an area that misses nothing");
    }

    // Given a hold that draws nothing, for an area whose lighting is on file
    // When a draw is missing from the area's first frame
    // Then the hold has its cover
    private static void GivesASilentHoldItsCover(Checker check)
    {
        AreaLoadedSent(canHold: true, canWait: true);
        _silentHold = true;
        Present(1);
        check.Expect(Covering, "a silent hold shows the area with a draw missing");
        Lift("selfcheck");
    }

    // Given a cover that something missing keeps up, or is about to
    // When a conversation opens
    // Then the next present shows it, and the cover does not come back; with no load under way nothing is asked for
    private static void StepsAsideForWhatThePlayerIsToRead(Checker check)
    {
        foreach (bool shown in new[] { true, false })
        {
            AreaLoadedSent(canHold: true, canWait: true);
            if (shown) Present(1);
            StepAside("selfcheck");
            Present(1);
            check.Expect(!Held && !LoadProgress.WaitOwed, "a conversation is behind the cover" + (shown ? "" : ", opened before the area was shown"));
            Present(1);
            check.Expect(!Held, "the cover went up again over a conversation");
        }
        StepAside("selfcheck");
        AreaLoadedSent(canHold: true, canWait: true);
        Present(1);
        check.Expect(Covering, "a conversation in the area before took the cover from this one");
        Lift("selfcheck");
    }

    // Given a cover that something missing keeps up, or is about to
    // When the player presses a key or clicks
    // Then the cover goes and does not come back, and the input is the engine's or spent as under any cover; a modifier on its own,
    // which is the start of Alt+Tab, does nothing to it
    private static void IsOverForAPlayerWhoWillNotWait(Checker check)
    {
        AreaLoadedSent(canHold: false, canWait: true);
        Present(1);
        const uint leftAlt = 0x400000E2;   // not-an-offset: SDLK_LALT
        check.Expect(!CoverKey(leftAlt) && Covering, "Alt on its own lifted the cover, or was taken from the engine");
        check.Expect(!CoverKey('w') && !Held, "a key did not lift the cover, or was taken from the engine");
        Present(1);
        check.Expect(!Held, "the cover the player lifted went up again");

        AreaLoadedSent(canHold: true, canWait: true); _silentHold = false;
        check.Expect(CoverInput(RustHost.LmCoverPress, 1) && CoverInput(RustHost.LmCoverRelease, 1) && !Held, "a click before the area is shown did not lift the cover");
        Present(1);
        check.Expect(!Held, "the cover the player lifted before the area was shown went up on its first frame");
    }

    // Given the area-change effect in place of the load screen
    // When a draw is missing from the area's first frame
    // Then the effect stays, no cover goes over it, and a click is spent on bringing the area
    private static void StaysUnderTheAreaChange(Checker check)
    {
        UiKnobs.AreaSwap.SetTransient(RustHost.AreaSwapStill);
        AreaSwap.Cancel();
        AreaSwap.Step(true, 0, true, null);
        AreaSwap.Step(true, 7, false, null);
        check.Expect(AreaSwap.Covering, "precondition: a load screen after a world frame starts the effect");
        AreaLoadedSent(canHold: true, canWait: true);
        AreaSwap.Step(true, 7, true, null);
        Present(1);
        AreaSwap.Step(true, 0, true, null);
        check.Expect(AreaSwap.Now.Arrive == 0f && Held && !Covering, "the effect let the area in with a draw missing, or a cover went over it");
        check.Expect(CoverInput(RustHost.LmCoverPress, 1) && CoverInput(RustHost.LmCoverRelease, 1), "a click on the effect went on to an area nobody sees");
        AreaSwap.Step(true, 0, true, null);
        check.Expect(AreaSwap.Now.Arrive > 0f && !LoadProgress.WaitOwed && Held, "a click did not bring the area, or it ended the bake's silent hold");
        check.Expect(!CoverInput(RustHost.LmCoverPress, 1), "with the area coming a click is the engine's");
        Release("selfcheck");
    }
}
