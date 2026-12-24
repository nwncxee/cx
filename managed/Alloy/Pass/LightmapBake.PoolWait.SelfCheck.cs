using CX.Framework;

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
        try
        {
            _vkb = new BakeVkState { PoolLimit = 8 };
            RevokeEndsTheWait(check);
        }
        finally
        {
            _vkb = was;
            Revoke();
        }
        log.Info(check.Ok ? "LightmapBake.PoolWaitSelfCheck: passed" : "LightmapBake.PoolWaitSelfCheck: FAILED");
    }

    // Given a pool that waits and never got a page
    // When the area ends
    // Then the next area's first page is asked for at once
    private static void RevokeEndsTheWait(Checker check)
    {
        _vkb.PoolWaits = true;
        Revoke();
        check.Expect(!_vkb.PoolWaits, "a pool with no page still waits after the area that was refused it ended");
    }
}
