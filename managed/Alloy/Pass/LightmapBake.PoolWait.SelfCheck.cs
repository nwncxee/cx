using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>Found tests of a page pool that waits for room, on a bake state with no device behind it. Oracle: rects,
/// pages and counts written by hand.</summary>
internal static unsafe partial class LightmapBake
{
    /// <summary>What a waiting pool holds up, and what it does not.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void PoolWaitSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "LightmapBake.PoolWaitSelfCheck");
        BakeVkState was = _vkb;
        bool hold = Hold, edge = _edgePending, armed = _noLoadEdge, master = Lightmap.G.Master!.V;
        int waited = _held.Frames;
        VkBackend vk = VkBackend.Headless(log, 64);
        try
        {
            Waiting(check, vk);
            NoScanWhileWaiting(check);
            Waiting(check, vk);
            WaitHoldsNothingUp(check);
            Waiting(check, vk);
            PlanWithoutTheWaiting(check);
            Waiting(check, vk);
            WaitFreesTheScratch(check);
            Waiting(check, vk);
            RevokeEndsTheWait(check);
        }
        finally
        {
            _vkb = was;
            Revoke();
            (Hold, _held.Frames, _edgePending, _noLoadEdge, Lightmap.G.Master!.V) = (hold, waited, edge, armed, master);
        }
        log.Info(check.Ok ? "LightmapBake.PoolWaitSelfCheck: passed" : "LightmapBake.PoolWaitSelfCheck: FAILED");
    }

    /// <summary>A pool of one page that waits for a second: a rect landed on the first, one queued on the second.</summary>
    private static void Waiting(Checker check, VkBackend vk)
    {
        Revoke();
        // neither the newcomers' settle nor the casters' is waited for
        (Hold, _held.Frames) = (true, int.MaxValue);
        // an area whose set has closed on one light, with nothing left on the way
        (_edgePending, _noLoadEdge, Lightmap.G.Master!.V) = (false, false, true);
        (SetHash, _setN, _closed, _areaKey) = (1, 0, true, WaitAreaKey);
        _vkb = new BakeVkState { Dev = vk, Layers = 1, PoolLimit = 8, PoolWaits = true, PoolWaitEased = VramLadder.Eased };
        for (int page = 0; page < 2; page++)
        {
            int ri = NewRect();
            _rects[ri] = new Rect { Key = (ulong)page + 1, Slot = -1, W = WaitSide, H = WaitSide, S = 1f };
            check.Expect(Place(ref _rects[ri]) && _rects[ri].Page == page, $"precondition: rect {page} was packed on page {_rects[ri].Page}");
            _placedArea += Area(_rects[ri]);
            if (page == 0) { _rects[ri].State = RState.Landed; _landed = 1; } else { Queue(ri); _pending++; }
        }
    }

    /// <summary>A rect too large for two to share a page: its cell is 4004 texels a side.</summary>
    private const int WaitSide = 4000;
    private const ulong WaitAreaKey = 0xA5EA;   // not-an-offset: an area key of the check's own

    // Given an area whose every rect has landed but the one on a page the pool has no room for
    // When the loading cover and the area's plan ask whether the bake is in
    // Then it is, until a rect queues on a page that is there
    private static void WaitHoldsNothingUp(Checker check)
    {
        (_frame, _quietFrom) = (1000, 0);
        check.Expect(AllBaked && BaselineIn, $"a rect with no page to go to holds the loading cover (baked {AllBaked}, baseline in {BaselineIn})");
        check.Expect(AreaWriteReady, "a rect with no page to go to keeps the area's plan from being written");
        _vkb.PoolWaits = false;
        check.Expect(!BaselineIn && !AreaWriteReady, "a queued rect of a pool that does not wait counts as baked");
        _vkb.PoolWaits = true;
        _landed = 0; _rects[0].State = RState.Probing; _pending++;
        check.Expect(!BaselineIn && !AreaWriteReady, "a rect still probed on a resident page counts as baked");
        Queue(0);
        check.Expect(!BaselineIn && !AreaWriteReady, "a rect queued on a resident page counts as baked");
        _quietFrom = int.MinValue;
    }

    // Given the same area
    // When its plan is built, and built again once the pool has grown and the last rect landed
    // Then the first holds the landed rect alone and leaves its neighbour's page free, and the second holds both
    private static void PlanWithoutTheWaiting(Checker check)
    {
        const long cell = 4004L * 4004;
        AreaWrite(true);
        LightmapAreaPlan? plan = _areaPlanOut;
        check.Expect(plan != null, "no plan was built while a rect waits");
        if (plan == null) return;
        check.Expect(plan.Layers == 1 && plan.Rects.Length == 1 && plan.Rects[0].Key == 1 && plan.PlacedArea == cell,
                     $"the plan written during the wait has {plan.Rects.Length} rects on {plan.Layers} pages and {plan.PlacedArea} texels placed, not the landed one's {cell} on 1");
        check.Expect(PagesUsed == 2 && !AreaWriteReady, $"building it changed the live packing ({PagesUsed} pages, not 2), or it is to be written every frame");
        NativePacker live = SnapshotPacker();
        var next = new Rect { W = WaitSide, H = WaitSide };
        bool placed = TryRestorePacker(plan.PageClass, plan.ShelfX, plan.ShelfY, plan.ShelfH, plan.PackPage, plan.FinePage) && Place(ref next);
        check.Expect(placed && next.Page == 1, $"the next visit packs the rect it lacks on page {next.Page}, not on the free page 1");
        RestorePacker(live);
        _areaPlanOut = null;
        (_vkb.PoolWaits, _vkb.Layers) = (false, 2);
        _pending = 0; Land(1, false);
        check.Expect(AreaWriteReady, "the plan written short is not written again once the pool has grown");
        AreaWrite(true);
        check.Expect(_areaPlanOut is { Layers: 2, Rects.Length: 2, PlacedArea: 2 * cell }, "the plan written after the wait does not hold both rects");
        _areaPlanOut = null;
    }

    // Given a waiting pool and nothing left to bake but the rect on the page it has no room for
    // When the bake looks for a page to open, frame after frame
    // Then the rects are scanned once, and again only once another one queued
    private static void NoScanWhileWaiting(Checker check)
    {
        int before = _queue.Scans;
        bool opened = BeginPage() | BeginPage() | BeginPage();
        check.Expect(!opened && _queue.Scans == before + 1, $"three frames of the wait scanned the rects {_queue.Scans - before} times, not once (a page opened: {opened})");
        Queue(0); _pending++;
        check.Expect(Queued().Lowest == 0, $"a rect queued on a resident page is not the next one baked: page {Queued().Lowest} is");
    }

    // Given a bake with its scratch made and nothing left to bake but the rect that waits for a page
    // When the frame that landed the last page ends, its readback refused, and then the next
    // Then the scratch outlives the first, whose list names it, and goes with the second, under the loading cover too;
    // and it stays while a readback or a resident rect needs it
    private static void WaitFreesTheScratch(Checker check)
    {
        _vkb.Cols = HalfCols;
        _bakePage = 0;
        check.Expect(!ScratchDone(), "the scratch goes with a page open on it");
        _bakePage = -1;
        check.Expect(!ScratchDone(), "the scratch goes in the frame that landed a page from it");
        check.Expect(ScratchDone(), "the scratch is kept while the pool waits for room");
        _vkb.ReadQueued = true;
        check.Expect(!ScratchDone(), "the scratch goes with a readback in flight");
        _vkb.ReadQueued = false;
        Queue(0); _pending++;
        check.Expect(!ScratchDone(), "the scratch goes with a rect queued on a resident page");
        _vkb.Cols = 0;
    }

    // Given a pool that waits and never got a page
    // When the area ends
    // Then the next area's first page is asked for at once
    private static void RevokeEndsTheWait(Checker check)
    {
        _vkb.Layers = 0;
        Revoke();
        check.Expect(!_vkb.PoolWaits, "a pool with no page still waits after the area that was refused it ended");
    }
}
