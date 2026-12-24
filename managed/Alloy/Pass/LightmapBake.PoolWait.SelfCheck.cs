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
        bool hold = Hold;
        int waited = _held.Frames;
        VkBackend vk = VkBackend.Headless(log, 64);
        try
        {
            Waiting(vk);
            NoScanWhileWaiting(check);
            Waiting(vk);
            RevokeEndsTheWait(check);
        }
        finally
        {
            _vkb = was;
            Revoke();
            (Hold, _held.Frames) = (hold, waited);
        }
        log.Info(check.Ok ? "LightmapBake.PoolWaitSelfCheck: passed" : "LightmapBake.PoolWaitSelfCheck: FAILED");
    }

    /// <summary>A pool of one page that waits for a second: a rect landed on the first, one queued on the second.</summary>
    private static void Waiting(VkBackend vk)
    {
        Revoke();
        // neither the newcomers' settle nor the casters' is waited for
        (Hold, _held.Frames) = (true, int.MaxValue);
        _vkb = new BakeVkState { Dev = vk, Layers = 1, PoolLimit = 8, PoolWaits = true, PoolWaitEased = VramLadder.Eased };
        for (int page = 0; page < 2; page++)
        {
            int ri = NewRect();
            _rects[ri] = new Rect { Key = (ulong)page + 1, Slot = -1, Page = page, W = 64, H = 32, S = 1f };
            if (page == 0) _rects[ri].State = RState.Landed; else { Queue(ri); _pending++; }
        }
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
