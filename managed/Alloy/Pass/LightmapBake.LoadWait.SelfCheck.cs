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

    /// <summary>More than are left to land without a cover.</summary>
    private const int Many = 9;

    /// <summary>One present of a frame that shows the area, in which so many draws waited for their shader.</summary>
    private static void Present(int missing)
    {
        for (int i = 0; i < missing; i++) LoadProgress.BuildWaits();
        LoadProgress.FrameEnds();
        _hold.Painted = PostChain.ResolveSeq - 1;
        DrawSurface();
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
    // When the area's first frame misses much
    // Then a cover goes up on that frame, and it goes when nothing is missing
    private static void NeedsNoBake(Checker check)
    {
        AreaLoadedSent(canHold: false, canWait: true);
        check.Expect(!Held, "a cover went up before the area was shown");
        Present(Many);
        check.Expect(Covering, "the area is shown with much of it missing");
        Present(0);
        check.Expect(!Held, "the cover outlived what it was for");

        AreaLoadedSent(canHold: false, canWait: true);
        Present(0);
        check.Expect(!Held && !LoadProgress.WaitOwed, "a cover went up over an area that misses nothing");
    }

    // Given a hold that draws nothing, for an area whose lighting is on file
    // When the area's first frame misses much
    // Then the hold has its cover
    private static void GivesASilentHoldItsCover(Checker check)
    {
        AreaLoadedSent(canHold: true, canWait: true);
        _silentHold = true;
        Present(Many);
        check.Expect(Covering, "a silent hold shows the area with much of it missing");
        Lift("selfcheck");
    }

    // Given a cover that something missing keeps up, or is about to
    // When the player presses a key or clicks
    // Then the cover goes and does not come back, and the input is the engine's or spent as under any cover
    private static void IsOverForAPlayerWhoWillNotWait(Checker check)
    {
        AreaLoadedSent(canHold: false, canWait: true);
        Present(Many);
        check.Expect(!CoverInput(RustHost.LmCoverKey, 0) && !Held, "a key did not lift the cover, or was taken from the engine");
        Present(Many);
        check.Expect(!Held, "the cover the player lifted went up again");

        AreaLoadedSent(canHold: true, canWait: true); _silentHold = false;
        check.Expect(CoverInput(RustHost.LmCoverPress, 1) && CoverInput(RustHost.LmCoverRelease, 1) && !Held, "a click before the area is shown did not lift the cover");
        Present(Many);
        check.Expect(!Held, "the cover the player lifted before the area was shown went up on its first frame");
    }

    // Given the area-change effect in place of the load screen
    // When the area's first frame misses much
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
        Present(Many);
        AreaSwap.Step(true, 0, true, null);
        check.Expect(AreaSwap.Now.Arrive == 0f && Held && !Covering, "the effect let the area in with much of it missing, or a cover went over it");
        check.Expect(CoverInput(RustHost.LmCoverPress, 1) && CoverInput(RustHost.LmCoverRelease, 1), "a click on the effect went on to an area nobody sees");
        AreaSwap.Step(true, 0, true, null);
        check.Expect(AreaSwap.Now.Arrive > 0f && !LoadProgress.WaitOwed && Held, "a click did not bring the area, or it ended the bake's silent hold");
        check.Expect(!CoverInput(RustHost.LmCoverPress, 1), "with the area coming a click is the engine's");
        Release("selfcheck");
    }
}
