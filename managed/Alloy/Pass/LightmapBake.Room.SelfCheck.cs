using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Ui;

namespace CX.Alloy;

/// <summary>Found tests of an area that is shown in baked light while its pages fill, its lamps go and the player walks. Each time
/// the bake took that light back for more than the few surfaces at issue, or gave it to an area that lacked some. Oracle: areas,
/// cards and walks written by hand.</summary>
internal static unsafe partial class LightmapBake
{
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void RoomSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "LightmapBake.RoomSelfCheck");
        UiCategory.Declare();   // the load's wait asks a setting of the UI's, whose groups declare in their own order first
        VkBackend vk = VkBackend.Headless(log, 64);
        SmallAreaIsBakedAnew(check, vk);
        LampGoesBeforeTheChange(check, vk, lamp: 0, pace: 0.05f);
        LampGoesBeforeTheChange(check, vk, CrowdedArea.Candle, pace: 0.01f);
        DensityMovesBeforeThePacking(check, vk);
        LateSurfacesTakeNoDensity(check, vk);
        AskingAgainChangesNothing(check, vk);
        OneThingMoreTakesNoDetail(check, vk);
        FullPageTakesTheLightOnce(check, vk);
        RoomForOnePlaceIsNotEnough(check, vk);
        ClosePlaceBeforeTheFarOne(check, vk);
        WalkThroughATown(check, vk, spareMib: 500, CrowdedArea.Lamps);
        WalkThroughATown(check, vk, spareMib: 250, lamps: 0);
        LampsStayOutOnTheNextVisit(check, vk);
        PlanOutlivesANewLight(check, vk);
        WalkPastTheWindow(check, vk);
        LampsGoWhenRoomIsShortForLong(check, vk);
        log.Info(check.Ok ? "LightmapBake.RoomSelfCheck: passed" : "LightmapBake.RoomSelfCheck: FAILED");
    }

    // Given an area so small that every surface of it stands close to the player, shown in baked light
    // When a lamp that reaches them all goes out
    // Then it changes to real-time light and back as a whole
    private static void SmallAreaIsBakedAnew(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 300, surfaces: CrowdedArea.Near);
        area.Run(400);
        check.Expect(area is { Turns: 1, Baked: true, Detailed: CrowdedArea.Near }, $"precondition: the area is shown in baked light, all of it in detail: {area}");
        area.Dark(0);
        area.Run(600);
        check.Expect(area is { Turns: 3, Torn: 0, Foreign: 0, Stale: 0, Baked: true, Detailed: CrowdedArea.Near }, $"a small area did not get its baked light back after a lamp went, or in parts: {area}");
        check.Expect(area.NoFallback == 0, $"{area.NoFallback} surfaces of it have the detail alone: they turn to real-time light when the player walks off and it goes");
    }

    // Given an area whose surfaces have baked light, the close ones in detail, and that is not shown so yet
    // When a lamp goes out that lit them all, or one that lit five of the far ones, and what it lit takes its time to be baked anew
    // Then the area changes once, and with the light of every surface in
    private static void LampGoesBeforeTheChange(Checker check, VkBackend vk, int lamp, float pace)
    {
        using var area = new CrowdedArea(vk, spareMib: 300);
        area.Light(CrowdedArea.Candle, new Vector3(300.5f, 0.5f, 0.5f), 22f);
        area.Run(120);
        check.Expect(area is { Turns: 0, Detailed: CrowdedArea.Near }, $"precondition: the detail is in and the area not shown: {area}");
        area.Dark(lamp);
        area.Pace = pace;
        area.Run(1600);
        check.Expect(area is { Turns: 1, Torn: 0, Foreign: 0, Stale: 0, Baked: true }, $"a lamp went before the area was shown, and it was shown with surfaces whose light was not in, or was still the lamp's: {area}");
    }

    // Given an area whose surfaces have asked for their rects, and none is packed yet
    // When the density setting moves twice
    // Then each surface is baked for the last density alone
    private static void DensityMovesBeforeThePacking(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 300);
        for (int f = 0; f < 100 && _toPack.Count < 40; f++) area.Run(1);
        check.Expect(_toPack.Count == 40 && _landed == 0, $"precondition: forty rects wait to be packed ({_toPack.Count}, {_landed} landed)");
        foreach (int density in (int[])[7, 6]) { Lightmap.Density.V = density; RekeyAll(); area.Run(5); }
        area.Run(600);
        check.Expect(area is { Turns: 1, Baked: true, Detailed: CrowdedArea.Near } && _landed == 40 + CrowdedArea.Near, $"{_landed} rects were baked for forty surfaces, ten of them in detail: {area}");
    }

    // Given an area that still comes in, in a pool that the detail round the player has filled
    // When as many surfaces more come, for which the baseline needs a second page
    // Then the detail makes room, and nobody's density drops
    private static void LateSurfacesTakeNoDensity(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 150, lamps: 0, wide: 1980, high: 1980);
        area.Run(120);
        check.Expect(area is { Turns: 0, Detailed: 8 } && PagesUsed == 3, $"precondition: one page of baseline and two of detail before the change, {PagesUsed} in all: {area}");
        for (int k = 0; k < 40; k++) area.Put(new Vector3(500f + 5f * k, 0f, 0f));
        area.Run(600);
        check.Expect(area is { Turns: 1, Foreign: 0, Baked: true, Detailed: 4 } && _areaHalve == 0 && area.Lit(79), $"surfaces that came late halved the density {_areaHalve} times, or the detail did not make room: {area}");
    }

    // Given a pool of three pages, two of them full of the half density of a hamlet 45 m off, which it does not hold all of
    // When the player walks fifteen metres the other way, up to four houses
    // Then the area was shown without waiting for the rest, and the four have the detail that the hamlet's gives way to
    private static void ClosePlaceBeforeTheFarOne(Checker check, VkBackend vk)
    {
        const int hamlet = 36, houses = 4;
        using var area = new CrowdedArea(vk, spareMib: 150, lamps: 0, surfaces: hamlet + houses, wide: 1980, high: 1980,
                                         place: static k => k < hamlet ? new Vector3(60f + 0.1f * k, 0f, 0f) : new Vector3(-31f, k - hamlet, 0f));
        area.Player = new Vector3(15f, 0f, 0f);
        area.Run(600);
        check.Expect(_refused > 0 && area.Round(40f).All == 0, $"precondition: nothing stands close to the player, and some of what stands farther off found no page ({_refused})");
        check.Expect(area is { Turns: 1, Baked: true }, $"an area waits for half density that its pool has no room for: {area}");
        area.Walk(default);
        area.Run(100);
        check.Expect(area.Round(39f) == (houses, houses) && area is { Turns: 1, Torn: 0, Foreign: 0 }, $"{area.Round(39f)} of the houses the player walked up to have their detail: {area}");
    }

    // Given a pool full of the baseline and of the detail closest to the player, on whose pages the rest of it finds no room
    // When that is asked for again, ten seconds later and ten seconds after that
    // Then the area keeps its light and its density
    private static void AskingAgainChangesNothing(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 150, lamps: 0, wide: 1980, high: 1980);
        area.Run(2000);
        check.Expect(area is { Turns: 1, Torn: 0, Foreign: 0, Baked: true, Detailed: 8 } && _areaHalve == 0, $"a pool full of detail took the area's light back, or its density (halved {_areaHalve} times): {area}");
    }

    // Given the same pool, shown, with a baseline that fills its page
    // When one more thing is put down
    // Then it is lit in real time, and nothing close to the player loses its detail for it
    private static void OneThingMoreTakesNoDetail(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 150, lamps: 0, surfaces: 64, wide: 1980, high: 1980);
        area.Run(400);
        check.Expect(area is { Turns: 1, Baked: true, Detailed: 8 }, $"precondition: two pages of detail beside a full one of baseline: {area}");
        area.Put(new Vector3(30f, 5f, 0f));
        area.Run(800);
        check.Expect(area is { Turns: 1, Torn: 0, Foreign: 0, Detailed: 8 } && !area.Lit(64), $"one thing put down in a full pool took the detail from what the player stands by (it has baked light: {area.Lit(64)}): {area}");
    }

    // Given a pool of one page, four fifths of it full of the baseline
    // When two things more are put down, and later twenty
    // Then two change nothing; twenty have the area change to real-time light and back, once, for half the density
    private static void FullPageTakesTheLightOnce(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 60, lamps: 0, surfaces: 52, wide: 1980, high: 1980);
        area.Run(400);
        check.Expect(area is { Turns: 1, Baked: true } && Layers == 1 && _areaHalve == 0, $"precondition: the baseline is in on one page, halved {_areaHalve} times: {area}");
        for (int k = 0; k < 2; k++) area.Put(new Vector3(30f, 5f * k, 0f));
        area.Run(300);
        check.Expect(area is { Turns: 1, Torn: 0, Foreign: 0 } && _areaHalve == 0 && area.Lit(52) && area.Lit(53), $"two things put down took the light of the whole area back, or found no place in what is left of the page: {area}");
        for (int k = 0; k < 20; k++) area.Put(new Vector3(60f, 5f * k, 0f));
        area.Run(1500);
        check.Expect(area is { Turns: 3, Torn: 0, Foreign: 0, Baked: true } && _areaHalve == 1 && area.Lit(73), $"a crowd of things past the page's room, and the area changed {area.Turns} times and was halved {_areaHalve} times: {area}");
    }

    // Given a card with room for the area's light where the player stands, and not for that of the next place as well
    // When the area is baked, and the player walks to its other end
    // Then its lamps are lit in real time before any detail is baked with them, and the walk changes nothing
    private static void RoomForOnePlaceIsNotEnough(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 250);
        area.Run(600);
        check.Expect(area is { Turns: 1, Torn: 0, Foreign: 0, Baked: true, LampsInSet: 0, Detailed: CrowdedArea.Near }, $"an area whose lamps the pool cannot hold on a walk was shown with them: {area}");
        check.Expect(area.LampDetail == 0, $"...and {area.LampDetail} surfaces were baked in detail with the lamps in, for nothing");
        area.Walk(new Vector3(480f, 0f, 0f));
        area.Run(100);
        check.Expect(area is { Turns: 1, Torn: 0, Foreign: 0, Baked: true }, $"a walk took the light of the area back: {area}");
    }

    // Given a town of 144 houses, 25 m apart, on a card that has a whole pool to spare; or one with no lamp, on a card with
    // half a pool, which turns detail away
    // When the player walks across it and back along its side
    // Then it changes to baked light once, its lamps are in that all the way, and what is close is in detail wherever they stop
    private static void WalkThroughATown(Checker check, VkBackend vk, long spareMib, int lamps)
    {
        const int side = 12;
        const float block = 25f, end = block * (side - 1);
        using var town = new CrowdedArea(vk, spareMib, lamps, surfaces: side * side, place: static k => new Vector3(block * (k % side), block * (k / side), 0f));
        town.Run(600);
        check.Expect(town is { Turns: 1, Torn: 0, Foreign: 0, Baked: true } && town.LampsInSet == lamps, $"precondition: the town is shown in baked light, its lamps in it: {town}");
        foreach (Vector3 stop in (Vector3[])[new(end / 2f, end / 2f, 0f), new(end, end, 0f), new(end, 0f, 0f), new(0f, 0f, 0f)])
        {
            town.Walk(stop);
            town.Run(100);
            (int full, int all) = town.Round(Lightmap.Near.V - 1f);
            check.Expect(full == all && all > 0, $"{full} of {all} houses round the player at {stop} have their detail: {town}");
        }
        check.Expect(town is { Turns: 1, Torn: 0, Foreign: 0, Baked: true } && town.LampsInSet == lamps, $"a walk through the town took its light back, or its lamps out of it: {town}");
        check.Expect(lamps > 0 || _refused > 0, "precondition: half a pool turned detail away on the walk");
    }

    // Given an area whose lamps went for want of room
    // When the game says once more that it is loaded, for another creature of the player's; when the player comes back to it;
    // and when they come back once the card has room
    // Then the first is no load of another area; the lamps stay out from the start; and they are baked again
    private static void LampsStayOutOnTheNextVisit(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 100);
        area.ComeBack();
        ulong key = _areaKey;
        area.Run(600);
        check.Expect(area is { Turns: 1, Baked: true, LampsInSet: 0 }, $"precondition: the lamps went: {area}");
        check.Expect(_areaKey == key && key != 0, $"the area is nameless once its lamps are out ({_areaKey:x}): the next send for it is a new load");
        area.ComeBack();
        area.Run(3);
        check.Expect(_closed && _setN == CrowdedArea.Tiles && area.LampsInSet == 0, $"the lamps are baked again on the next visit, and are to go again: {area}");
        area.Run(600);
        check.Expect(area is { Turns: 3, Torn: 0, Foreign: 0, Baked: true }, $"...and its light changed more than once: {area}");
        area.Spare = 300;
        area.Run(60);
        area.ComeBack();
        area.Run(600);
        check.Expect(area is { Turns: 5, Torn: 0, Foreign: 0, Baked: true, LampsInSet: CrowdedArea.Lamps }, $"a card with room for them again keeps the lamps out: {area}");
    }

    // Given an area that was baked and kept, to which the player comes back, and a candle that has been lit there meanwhile
    // When the candle joins the set before any surface has taken its light off the kept pages
    // Then the pages stay, and all but the surface that the candle reaches takes its light from them
    private static void PlanOutlivesANewLight(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 300);
        area.Run(400);
        check.Expect(area is { Turns: 1, Baked: true } && PagesUsed == 4, $"precondition: the area is baked on {PagesUsed} pages: {area}");
        LightmapAreaPlan? plan = area.Plan();
        check.Expect(plan is { Layers: 4 }, "precondition: the area's plan was built");
        area.Light(CrowdedArea.Candle, new Vector3(2.5f, 0.5f, 0.5f), 0.6f);
        area.ComeBack(plan);
        area.Run(400);
        check.Expect(_areaDrift == 1, $"precondition: the set closed on another light than the plan's: {_areaDrift}");
        check.Expect(area is { Turns: 3, Torn: 0, Foreign: 0, Baked: true, Detailed: CrowdedArea.Near } && PagesUsed == 4, $"the area is not in the light that was kept, on {PagesUsed} pages: {area}");
        check.Expect(_areaNew is > 0 and <= 2, $"one candle more, and {_areaNew} rects were baked anew instead of the two of the surface it reaches");
    }

    // Given a street far longer than the window the bake keeps to, on a card with one page to spare
    // When the player walks to its end, back, and there again, and the page fills with what they pass
    // Then the area changes to real-time light and back once, for half the density, which the whole street has room at
    private static void WalkPastTheWindow(Checker check, VkBackend vk)
    {
        using var street = new CrowdedArea(vk, spareMib: 60, lamps: 0, surfaces: 80, wide: 1980, high: 1980, place: static k => new Vector3(10f * k, 0f, 0f)) { Window = true };
        street.Run(400);
        check.Expect(street is { Turns: 1, Baked: true } && !street.Lit(79) && _areaHalve == 0, $"precondition: what is in the window is baked, and the end of the street is not in it: {street}");
        foreach (float end in (float[])[790f, 0f, 790f]) { street.Walk(new Vector3(end, 0f, 0f)); street.Run(300); }
        check.Expect(street is { Turns: 3, Foreign: 0, Baked: true } && _areaHalve == 1, $"a walk along the street changed its light {street.Turns} times and halved its density {_areaHalve} times: {street}");
    }

    // Given two hamlets, the farther one with more to light, and a card that had room for both when their light was shown
    // When the card has no more to spare and the player goes to the farther one, for all of whose detail the pool has no room
    // Then the light stays as it is for as long as the player may be passing through; and when they stay, the lamps go, in one change
    private static void LampsGoWhenRoomIsShortForLong(Checker check, VkBackend vk)
    {
        const int hither = 10, yonder = 16;
        using var area = new CrowdedArea(vk, spareMib: 390, surfaces: hither + yonder, place: static k => k < hither ? new Vector3(2f * k, 0f, 0f) : new Vector3(200f + k - hither, 0f, 0f));
        area.Run(600);
        check.Expect(area is { Turns: 1, Baked: true, LampsInSet: CrowdedArea.Lamps } && Layers == 4, $"precondition: both hamlets are shown in baked light, one in detail: {area}");
        area.Spare = 0;
        area.Walk(new Vector3(207f, 0f, 0f));
        area.Run(1000);
        (int full, int all) = area.Round(30f);
        check.Expect(full is >= 8 and < yonder && all == yonder, $"precondition: the pool holds the detail of a part of the farther hamlet: {full} of {all}");
        check.Expect(area is { Turns: 1, Torn: 0, Foreign: 0, LampsInSet: CrowdedArea.Lamps }, $"the light of an area was taken back for a place the player may be passing through: {area}");
        area.Run(1500);
        check.Expect(area is { Turns: 3, Torn: 0, Foreign: 0, Baked: true, LampsInSet: 0 }, $"the lamps are a blur where the player stays, or the light changed more than once: {area}");
    }
}
