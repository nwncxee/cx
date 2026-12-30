using System;
using System.Linq;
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
        DetailIsForWhereThePlayerIs(check, vk);
        OneThingMoreTakesNoDetail(check, vk);
        FewBakedAnewKeepTheirLight(check, vk);
        HalfABaselineIsKept(check, vk);
        NewLightTakesThePlaceOfTheOld(check, vk);
        FullPageTakesTheLightOnce(check, vk);
        RoomForOnePlaceIsNotEnough(check, vk);
        ClosePlaceBeforeTheFarOne(check, vk);
        PackingGoesOnWhereThePlayerIs(check, vk);
        WalkThroughATown(check, vk, spareMib: 500, CrowdedArea.Lamps);
        WalkThroughATown(check, vk, spareMib: 250, lamps: 0);
        WalkAmongThousands(check, vk, spareMib: 60, lamps: 0);
        WalkAmongThousands(check, vk, spareMib: 100, CrowdedArea.Lamps);
        WalkAmongThousands(check, vk, spareMib: 60, lamps: 0, packPerFrame: 8);
        WalkAmongThousands(check, vk, spareMib: 100, CrowdedArea.Lamps, packPerFrame: 8);
        LampsStayOutOnTheNextVisit(check, vk);
        LampsStayOutInTheNextSession(check, vk);
        PlanOutlivesANewLight(check, vk, spareMib: 300, side: 1750);
        PlanOutlivesANewLight(check, vk, spareMib: 150, side: 1980);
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
        check.Expect(_toPack.Count == 40, $"{_toPack.Count} rects wait to be packed for forty surfaces");
        area.Run(600);
        check.Expect(area is { Turns: 1, Baked: true, Detailed: CrowdedArea.Near } && _landed == 40 + CrowdedArea.Near, $"{_landed} rects were baked for forty surfaces, ten of them in detail: {area}");
    }

    // Given an area that still comes in, in a pool that the detail round the player has filled
    // When as many surfaces more come, whose baseline would take most of a page
    // Then the detail makes room, and nobody's density drops
    private static void LateSurfacesTakeNoDensity(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 150, lamps: 0, wide: 1980, high: 1980);
        area.Run(120);
        check.Expect(area is { Turns: 0, Detailed: 9 } && PagesUsed == 3, $"precondition: the baseline and nine rects of detail fill three pages before the change, {PagesUsed} in all: {area}");
        for (int k = 0; k < 40; k++) area.Put(new Vector3(500f + 5f * k, 0f, 0f));
        area.Run(600);
        check.Expect(area is { Turns: 1, Foreign: 0, Baked: true, Detailed: >= 4 and < 9 } && _areaHalve == 0 && area.Lit(79), $"surfaces that came late halved the density {_areaHalve} times, or the detail did not make room: {area}");
    }

    // Given a pool of three pages, full of the half density of a hamlet 45 m off, which it does not hold all of
    // When the player walks nine metres the other way, up to four houses
    // Then the area was shown without waiting for the rest, and the four have the detail that the hamlet's gives way to
    private static void ClosePlaceBeforeTheFarOne(Checker check, VkBackend vk)
    {
        const int hamlet = 44, houses = 4;
        using var area = new CrowdedArea(vk, spareMib: 150, lamps: 0, surfaces: hamlet + houses, wide: 1980, high: 1980,
                                         place: static k => k < hamlet ? new Vector3(60f + 0.1f * k, 0f, 0f) : new Vector3(-31f, k - hamlet, 0f));
        area.Player = new Vector3(15f, 0f, 0f);
        area.Run(600);
        check.Expect(_turn.TurnedAway > 0 && area.Round(40f).All == 0, $"precondition: nothing stands close to the player, and some of what stands farther off found no place ({_turn.TurnedAway})");
        check.Expect(area is { Turns: 1, Baked: true }, $"an area waits for half density that its pool has no room for: {area}");
        area.Walk(new Vector3(6f, 0f, 0f));
        area.Run(100);
        check.Expect(area.Round(39f) == (houses, houses) && area is { Turns: 1, Torn: 0, Foreign: 0 }, $"{area.Round(39f)} of the houses the player walked up to have their detail: {area}");
    }

    // Given a pool full of the detail of a hamlet, and four houses 79 m from it that ask for theirs where the player stands close to
    // both, in a bake that packs one rect a frame
    // When the first of them has found no room, and the player walks on from the hamlet before the others are looked at
    // Then the other three have the room that is there now, and do not go without because there was none a frame before
    private static void PackingGoesOnWhereThePlayerIs(Checker check, VkBackend vk)
    {
        const int hamlet = 12, houses = 4;
        using var area = new CrowdedArea(vk, spareMib: 150, lamps: 0, surfaces: hamlet + houses, wide: 1980, high: 1980,
                                         place: static k => k < hamlet ? new Vector3(0f, 0.1f * k, 0f) : new Vector3(79f, 0.1f * (k - hamlet), 0f));
        area.Player = new Vector3(33f, 0f, 0f);
        area.Run(400);
        area.PackPerFrame = 1;
        area.Walk(new Vector3(39.7f, 0f, 0f));
        for (int f = 0; f < 20 && !_round.Passing; f++) area.Run(1);
        int turn = _turn.N;
        check.Expect(area is { Turns: 1, Baked: true } && _round.Passing && !PoolFull && area.Round(39.5f) == (0, houses), $"precondition: the houses are being packed, and the first found no room: {area}");
        area.Walk(new Vector3(42f, 0f, 0f), stride: 1.3f);
        area.Run(60);
        check.Expect(_turn.N == turn, "precondition: what found no room is not asked for again yet");
        check.Expect(area.Round(38f) == (houses - 1, houses) && area is { Turns: 1, Torn: 0, Foreign: 0 }, $"{area.Round(38f)} of the houses the player walks up to have their detail: {area}");
        check.Expect(area.Round(38f, tier: 1) == (houses, houses), $"...and {area.Round(38f, tier: 1)} have half of it");
    }

    // Given a pool full of the baseline and of the detail closest to the player, in which the rest of it finds no room
    // When that is asked for again, ten seconds later and ten seconds after that, and no more often
    // Then the area keeps its light and its density, the rest half of it, and nothing is baked again
    private static void AskingAgainChangesNothing(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 150, lamps: 0, wide: 1980, high: 1980);
        area.Run(400);
        int asks = 0;
        for (int f = 0, seen = _newAt; f < 1600; f++)
        {
            area.Run(1);
            if (_newAt != seen) (asks, seen) = (asks + 1, _newAt);
        }
        check.Expect(area is { Turns: 1, Torn: 0, Foreign: 0, Baked: true, Detailed: 9 } && _areaHalve == 0, $"a pool full of detail took the area's light back, or its density (halved {_areaHalve} times): {area}");
        check.Expect(area.Round(30f, tier: 1) == (CrowdedArea.Near, CrowdedArea.Near), $"what has no room in full is not in half its density: {area.Round(30f, tier: 1)}");
        check.Expect(asks is 2 or 3 && _landed == 40 + CrowdedArea.Near, $"detail that has no room was asked for {asks} times in {1600 / 60} s, and {_landed} rects were baked");
    }

    // Given detail that has been asked for where the player stands, and is not packed yet
    // When the player is somewhere else in the area
    // Then none of it is baked
    private static void DetailIsForWhereThePlayerIs(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 300, lamps: 0);
        static bool Asked() => _toPack.Exists(static ri => _rects[ri].Tier < Baseline);
        for (int f = 0; f < 200 && !Asked(); f++) area.Run(1);
        check.Expect(Asked() && area.Detailed == 0, $"precondition: the detail is asked for and not packed: {area}");
        area.Player = new Vector3(2000f, 0f, 0f);
        area.Run(200);
        check.Expect(area.Detailed == 0 && _landed == 40, $"the detail of a place the player has left was baked: {_landed} rects are, for forty surfaces: {area}");
    }

    // Given the same pool, shown, with a baseline that fills its page
    // When one more thing is put down, and later the player walks a few metres on
    // Then it is lit in real time, and nothing close to the player loses its detail for it while they stand there; and it has its
    // baked light once they have walked on
    private static void OneThingMoreTakesNoDetail(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 150, lamps: 0, surfaces: 64, wide: 1980, high: 1980);
        area.Run(400);
        check.Expect(area is { Turns: 1, Baked: true, Detailed: 8 }, $"precondition: two pages of detail beside a full one of baseline: {area}");
        area.Put(new Vector3(30f, 5f, 0f));
        area.Run(800);
        check.Expect(area is { Turns: 1, Torn: 0, Foreign: 0, Detailed: 8 } && !area.Lit(64), $"one thing put down in a full pool took the detail from what the player stands by (it has baked light: {area.Lit(64)}): {area}");
        area.Walk(new Vector3(12f, 0f, 0f));
        area.Run(100);
        check.Expect(area is { Turns: 1, Torn: 0, Foreign: 0 } && area.Lit(64) && _pastCap == 0, $"what had no room still waits for it once the player has walked on: {area}");
    }

    // Given an area in baked light, and a light in it that reaches two surfaces close to the player
    // When that goes out, so that those two alone are baked anew, at the density they have; and the player walks on to where the
    // detail needs all the pages
    // Then theirs goes too, and they are in baked light all the way
    private static void FewBakedAnewKeepTheirLight(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 200, lamps: 0, wide: 1980, high: 1980);
        area.Light(CrowdedArea.Glow, new Vector3(3f, 0.5f, 0.5f), 1f);
        area.Run(400);
        check.Expect(area is { Turns: 1, Baked: true, Detailed: CrowdedArea.Near, NoFallback: 0 }, $"precondition: what is close is in detail, over its baseline: {area}");
        area.Dark(CrowdedArea.Glow);
        area.Run(300);
        check.Expect(area is { Turns: 1, Detailed: CrowdedArea.Near, NoFallback: 2 }, $"precondition: two surfaces are in detail with no baseline ({area.NoFallback}): {area}");
        area.Walk(new Vector3(200f, 0f, 0f));
        area.Run(100);
        check.Expect(area is { Turns: 1, Torn: 0, Foreign: 0, Baked: true, NoFallback: 0, Detailed: < CrowdedArea.Near }, $"a surface that was baked anew by itself lost its light when the player walked on ({area.NoFallback} have nothing to fall back on): {area}");
    }

    // Given a pool full of detail, and of a baseline that leaves room for one rect; and a thing put down whose rect is a little higher,
    // so that it goes there at half its density
    // When the area is re-keyed, and nothing about that thing has changed
    // Then it keeps its light: it is not asked for in full, turned away and baked again
    private static void HalfABaselineIsKept(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 100, lamps: 0, surfaces: 63, chart: static k => k < 63 ? (1980, 1980) : (2000, 2040));
        area.Run(400);
        area.Put(new Vector3(60f, 5f, 0f));
        area.Run(100);
        check.Expect(area is { Turns: 1, Baked: true } && area.Lit(63) && _rects[_slotRect[FixtureSlot + 63]].Halved == Baseline + 1, $"precondition: the last thing is in half the density of the others: {area}");
        int landed = _landed;
        RekeyAll();
        area.Run(100);
        check.Expect(_landed == landed && area is { Turns: 1, Torn: 0, Foreign: 0 } && area.Lit(63), $"a re-key that changed nothing had {_landed - landed} rects baked anew: {area}");
    }

    // Given an area whose baseline fills four fifths of the one page there is room for
    // When a light goes out that reached every surface
    // Then the light without it takes the place of the one before, at the same density
    private static void NewLightTakesThePlaceOfTheOld(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 60, lamps: 0, surfaces: 52, wide: 1980, high: 1980);
        area.Run(400);
        check.Expect(area is { Turns: 1, Baked: true } && Layers == 1, $"precondition: the area is in baked light on one page: {area}");
        area.Dark(CrowdedArea.Lamps);
        area.Run(800);
        check.Expect(area is { Turns: 3, Torn: 0, Foreign: 0, Stale: 0, Baked: true } && _setN == CrowdedArea.Tiles - 1 && _areaHalve == 0, $"the light before kept its place, and the new one has half the density or none ({_areaHalve}): {area}");
    }

    // Given a pool of one page, four fifths of it full of the baseline and the rest of detail
    // When two things more are put down, and later twenty
    // Then two are lit in real time and change nothing; twenty have the area change to real-time light and back, once, for half
    // the density
    private static void FullPageTakesTheLightOnce(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 60, lamps: 0, surfaces: 52, wide: 1980, high: 1980);
        area.Run(400);
        check.Expect(area is { Turns: 1, Baked: true } && Layers == 1 && _areaHalve == 0, $"precondition: the baseline is in on one page, halved {_areaHalve} times: {area}");
        for (int k = 0; k < 2; k++) area.Put(new Vector3(30f, 5f * k, 0f));
        area.Run(300);
        check.Expect(area is { Turns: 1, Torn: 0, Foreign: 0 } && _areaHalve == 0, $"two things put down took the light of the whole area back: {area}");
        for (int k = 0; k < 20; k++) area.Put(new Vector3(60f, 5f * k, 0f));
        area.Run(1500);
        check.Expect(area is { Turns: 3, Torn: 0, Foreign: 0, Baked: true } && _areaHalve == 1 && area.Lit(73), $"a crowd of things past the page's room, and the area changed {area.Turns} times and was halved {_areaHalve} times: {area}");
        check.Expect(area.DetailShown > 0, $"...and it was shown without the detail there is room for now: {area}");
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
        check.Expect(lamps > 0 || _turn.TurnedAway > 0, "precondition: half a pool turned detail away on the walk");
    }

    // Given a town of five thousand surfaces, most of a metre or less and some of a house front's size, on a card with one page to
    // spare or, for its lamps, with two
    // When the player runs through it for two minutes, and the bake packs all that waits in a frame or two, or eight rects a frame
    // Then it changes to baked light once, at its density, the lamps in it; what they come close to has half its density within a
    // second, all the way, and on two pages the whole of it; and no surface is in another's light
    private static void WalkAmongThousands(Checker check, VkBackend vk, long spareMib, int lamps, int packPerFrame = CrowdedArea.PackOfAFrame)
    {
        const float side = 300f, run = 0.1f;   // m, and m a frame
        const int surfaces = 5000;
        var rnd = new Random(5);
        // the sum of six even draws is close to a bell curve
        float Bell() { float sum = -3f; for (int k = 0; k < 6; k++) sum += rnd.NextSingle(); return sum / 0.707f; }
        var sizes = new (int, int)[surfaces];
        var places = new Vector3[surfaces];
        for (int k = 0; k < surfaces; k++)
        {
            float size = 68f * MathF.Exp(0.75f * Bell() - 0.28f), slim = MathF.Exp(0.3f * Bell());
            sizes[k] = (Math.Clamp((int)(size * slim), 4, 2000), Math.Clamp((int)(size / slim), 4, 2000));
            places[k] = new Vector3(side * rnd.NextSingle(), side * rnd.NextSingle(), 0f);
        }
        using var town = new CrowdedArea(vk, spareMib, lamps, surfaces, place: k => places[k], chart: k => sizes[k]) { Pace = 40f, Window = true };
        town.Run(1200);
        check.Expect(town is { Turns: 1, Baked: true } && town.LampsInSet == lamps, $"precondition: the town is shown in baked light, its lamps in it: {town}");
        (int evicted, int cut) = (_evicted, town.Cut);
        town.PackPerFrame = packPerFrame;
        for (int k = 0; k < 6; k++) town.Walk(new Vector3(side * rnd.NextSingle(), side * rnd.NextSingle(), 0f), run);
        check.Expect(town is { Turns: 1, Torn: 0, Foreign: 0, Baked: true } && town.LampsInSet == lamps && _areaHalve == 0, $"a run through a town changed its light, or showed a surface in another's: {town}");
        check.Expect(town.Coarse <= 60, $"what the player ran up to had less than half its density for {town.Coarse} frames in a row: {town}");
        check.Expect(town.Blurred <= 60 || PoolLimit == 1, $"what the player ran up to went without its full density for {town.Blurred} frames in a row on {PoolLimit} pages: {town}");
        check.Expect(_evicted > evicted, "precondition: the pool is too small for the detail of all the places they came by");
        check.Expect(packPerFrame == CrowdedArea.PackOfAFrame || town.Cut - cut > 500, $"precondition: {town.Cut - cut} frames ended before the pass that they packed did");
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

    // Given an area whose lamps went for want of room, and what was kept of its light
    // When the player comes to it in another session, which knows no more of it; and in one more, when the card has room
    // Then the kept light is the area's, and nothing is baked for the lamps in vain; and they are baked again
    private static void LampsStayOutInTheNextSession(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 100);
        area.ComeBack();
        area.Run(600);
        LightmapAreaPlan? plan = area.Plan();
        check.Expect(area is { Turns: 1, Baked: true, LampsInSet: 0 } && plan is { Asks: > 0 }, $"precondition: the lamps went, and what was kept says for how much: {area}");
        area.LampDetail = 0;
        area.ComeBack(plan, session: true);
        area.Run(600);
        check.Expect(area is { Turns: 3, Torn: 0, Foreign: 0, Baked: true, LampsInSet: 0, LampDetail: 0 } && _areaAdopted && _landed == plan!.Rects.Length, $"{_landed} rects were baked or taken over in the next session, not the {plan!.Rects.Length} that were kept, or some with the lamps: {area}");
        area.Spare = 300;
        area.Run(60);
        area.ComeBack(plan, session: true);
        area.Run(600);
        check.Expect(area is { Turns: 5, Torn: 0, Foreign: 0, Baked: true, LampsInSet: CrowdedArea.Lamps }, $"a session with room for the lamps keeps them out: {area}");
    }

    // Given an area that was baked and kept, on pages with room to spare or on full ones, to which the player comes back, and a glow
    // that is there since
    // When that joins the set, and the surface it reaches is packed, before any other has loaded and taken its light off the kept pages
    // Then the pages stay, and all but the surface that the glow reaches takes its light from them: that one gets its own, and in
    // full pages half the density until the place of the light before is free
    private static void PlanOutlivesANewLight(Checker check, VkBackend vk, long spareMib, int side)
    {
        using var area = new CrowdedArea(vk, spareMib, lamps: 0, wide: side, high: side);
        area.Run(400);
        int pages = PagesUsed;
        LightmapAreaPlan? plan = area.Plan();
        check.Expect(area is { Turns: 1, Baked: true } && plan?.Layers == pages, $"precondition: the area is baked, and its plan was built: {area}");
        if (plan == null) return;
        const int lit = CrowdedArea.Near - 1;   // the closest
        area.Light(CrowdedArea.Glow, new Vector3(2.5f, 0.5f, 0.5f), 0.6f);
        for (int k = 0; k < area.Surfaces; k++) if (k != lit) area.Loaded(k, false);
        area.ComeBack(plan);
        static bool Packed() => _slotRect[FixtureSlot + lit] is >= 0 and int ri && _rects[ri].Page >= 0;
        for (int f = 0; f < 200 && !Packed(); f++) area.Run(1);
        check.Expect(Packed() && !area.Baked, $"precondition: the surface that the glow reaches is packed, and the area not shown: {area}");
        for (int k = 0; k < area.Surfaces; k++) if (k != lit) area.Loaded(k, true);
        area.Run(1200);
        check.Expect(_areaDrift == 1, $"precondition: the set closed on another light than the plan's: {_areaDrift}");
        check.Expect(area is { Turns: 3, Torn: 0, Foreign: 0, Baked: true } && PagesUsed == pages, $"the area is not in the light that was kept, on {PagesUsed} pages: {area}");
        check.Expect(area.Detailed == plan.Rects.Count(static r => r.Tier == 0), $"the surfaces that are in detail are not as many as were: {area}");
        check.Expect(_landed - plan.Rects.Length is 2 or 3, $"one more light, and {_landed - plan.Rects.Length} rects were baked anew instead of those of the surface it reaches");
    }

    // Given a street far longer than the window the bake keeps to, on a card with one page to spare, which has no room for all of it
    // When the player walks to its end, back, and there again
    // Then what is left behind makes room for what they come to, and the light stays, at its density
    private static void WalkPastTheWindow(Checker check, VkBackend vk)
    {
        using var street = new CrowdedArea(vk, spareMib: 60, lamps: 0, surfaces: 80, wide: 1980, high: 1980, place: static k => new Vector3(10f * k, 0f, 0f)) { Window = true };
        street.Run(400);
        check.Expect(street is { Turns: 1, Baked: true } && !street.Lit(79) && _areaHalve == 0, $"precondition: what is in the window is baked, and the end of the street is not in it: {street}");
        foreach (float end in (float[])[790f, 0f, 790f])
        {
            street.Walk(new Vector3(end, 0f, 0f));
            street.Run(100);
            int near = Enumerable.Range(0, street.Surfaces).Count(k => MathF.Abs(10f * k - end) < Lightmap.Window.V), lit = Enumerable.Range(0, street.Surfaces).Count(k => MathF.Abs(10f * k - end) < Lightmap.Window.V && street.Lit(k));
            check.Expect(near == 16 && lit == near, $"{lit} of the {near} houses in the window at {end} m have their light: {street}");
        }
        check.Expect(street is { Turns: 1, Foreign: 0, Baked: true } && _areaHalve == 0, $"a walk along the street changed its light {street.Turns} times and halved its density {_areaHalve} times: {street}");
    }

    // Given an area that is shown in the light of its lamps, on a card with room for the detail of two such places
    // When a fair of forty stalls is put up two hundred metres off, and the player goes there: the pool has no room for the detail
    // of them all, at half its density either
    // Then the light stays as it is for as long as the player may be passing through; and when they stay, the lamps go, in one change
    private static void LampsGoWhenRoomIsShortForLong(Checker check, VkBackend vk)
    {
        const int stalls = 40;
        using var area = new CrowdedArea(vk, spareMib: 100, surfaces: 4, place: static k => new Vector3(2f * k, 0f, 0f));
        area.Run(400);
        check.Expect(area is { Turns: 1, Baked: true, LampsInSet: CrowdedArea.Lamps }, $"precondition: the area is shown in the light of its lamps: {area}");
        for (int k = 0; k < stalls; k++) area.Put(new Vector3(200f + 0.5f * k, 0f, 0f));
        area.Walk(new Vector3(210f, 0f, 0f));
        area.Run(1000);
        (int half, int all) = area.Round(30f, tier: 1);
        check.Expect(half is > 0 and < stalls * 3 / 4 && all == stalls, $"precondition: the pool holds half the density of a part of the fair: {half} of {all}");
        check.Expect(area is { Turns: 1, Torn: 0, Foreign: 0, LampsInSet: CrowdedArea.Lamps }, $"the light of an area was taken back for a place the player may be passing through: {area}");
        area.Run(1500);
        check.Expect(area is { Turns: 3, Torn: 0, Foreign: 0, Baked: true, LampsInSet: 0 }, $"the lamps are a blur where the player stays, or the light changed more than once: {area}");
    }
}
