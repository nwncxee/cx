using System;
using System.Linq;
using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>What becomes of a rect on a page, and of the surfaces that draw with it, when its place is another's. Oracle: rects and
/// places written by hand.</summary>
internal static unsafe partial class LightmapBake
{
    // Given a page of the check's own
    // When rects of the baseline are put on it until the next has no room
    // Then they lie shelf by shelf, that one changes nothing, and one that goes leaves its texels and its page
    private static void PlacesSelfCheck(Checker check)
    {
        (int layers, int limit, long placed, WindowState win, PagesState pages) = (_vkb.Layers, _vkb.PoolLimit, _placedArea, _win, _pages);
        (Layers, _placedArea, _win, _pages) = (1, 0, new(), new());
        static int Add(int w, int h)
        {
            int ri = NewRect();
            _rects[ri] = new Rect { Key = (ulong)ri + 1, Slot = 0, W = w, H = h, Tier = Baseline, Page = -1 };
            return ri;
        }
        int a = Add(100, 50), b = Add(100, 40), wide = Add(4000, 60), large = Add(4000, 4000);
        check.Expect(Place(a, Ask.Base) && Place(b, Ask.Base) && Place(wide, Ask.Base), "three rects fit an empty page");
        check.Expect(_rects[a] is { Page: 0, X: 2, Y: 2 } && _rects[b] is { Page: 0, X: 106, Y: 2 }, $"the second rect does not sit one cell past the first ({_rects[b].X}, {_rects[b].Y})");
        check.Expect(_rects[wide] is { Page: 0, X: 2, Y: 58 }, $"a rect too wide for the shelf does not sit below it ({_rects[wide].X}, {_rects[wide].Y})");
        check.Expect(!Place(large, Ask.Base) && _rects[large].Page < 0 && _placedArea == 104 * 56 + 104 * 44 + 4004 * 64, $"a rect with no room on the last page changed something: {_placedArea} texels are taken");
        foreach (int ri in (int[])[a, b, wide]) { check.Expect(PagesUsed == 1, "a page with a rect on it counts as empty"); Unplace(ref _rects[ri]); }
        check.Expect(PagesUsed == 0 && _placedArea == 0, $"rects that are gone hold {_placedArea} texels on {PagesUsed} pages");
        _rectN = 0; _free.Clear();

        // a baseline rect of a surface that the window has left behind, then of none, then of one that has its detail
        ShowState show = _show;
        _show = new();
        _win.On = true;
        int left = Add(100, 100);
        (_rects[left].Page, _rects[left].C) = (0, new Vector3(Lightmap.Window.V * 1.1f, 0f, 0f));
        check.Expect(RepackHelps(104 * 104) && !RepackHelps(104 * 104 + 1), "before the area is shown, what the window has left behind is no room for others");
        _show.Step.Open = 1;
        check.Expect(!RepackHelps(1), "a shown area goes back to real-time light for what the window has just left behind, at every turn of a walk");
        _rects[left].Slot = -1;
        check.Expect(RepackHelps(104 * 104), "the light of no surface is no room for others");
        _rects[left].Refined = true;
        check.Expect(!RepackHelps(1), "what a surface falls back to counts as room for others");
        _show = show;
        _rectN = 0;
        (_vkb.Layers, _vkb.PoolLimit, _placedArea, _win, _pages) = (layers, limit, placed, win, pages);
    }

    // Given surfaces that draw at half density while the whole of it is on its way
    // When the place of one's half density goes to another rect, and then that of its whole density too
    // Then it draws with the baseline both times, and in full once that is asked for again; and no record names a place that is gone
    private static void PlaceGoesWhileTheNextIsOnItsWay(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 300, lamps: 0, surfaces: 6, place: static k => new Vector3(60f + k, 0f, 0f));
        area.Run(400);
        area.Pace = 0.0001f;
        area.Player = new Vector3(40f, 0f, 0f);
        area.Run(60);
        int k = Enumerable.Range(0, area.Surfaces).FirstOrDefault(static k => _rects[_slotRect[FixtureSlot + k]] is { State: RState.Probing, Tier: 0 }, -1);
        check.Expect(area is { Turns: 1, Baked: true } && k >= 0, $"precondition: the whole density of a surface is on its way: {area}");
        if (k < 0) return;
        int slot = FixtureSlot + k, half = _recRect[slot], whole = _slotRect[slot], pending = _pending;
        check.Expect(_rects[half] is { Tier: 1, Records: 1 } && !Unread(_rects[half]), "precondition: it draws with the half density meanwhile, whose place is not free");
        GiveUp([half]);
        check.Expect(_rects[_recRect[slot]] is { State: RState.Landed } r && r.Tier == Baseline && _slotRect[slot] == whole && _pending == pending, $"it does not draw with the baseline, or lost the light on its way: {area}");
        GiveUp([whole]);
        check.Expect(_recRect[slot] == _slotRect[slot] && _rects[_recRect[slot]].Tier == Baseline && _pending == pending - 1, $"it does not draw with the baseline once the light on its way is gone too: {area}");
        check.Expect(_free.Contains(half) && _free.Contains(whole) && _rects[half].Page < 0 && _rects[whole].Page < 0, "a rect whose place went to another is still there");
        area.Pace = 6f;
        area.Run(100);
        check.Expect(area is { Turns: 1, Torn: 0, Foreign: 0 } && area.Round(40f) == (6, 6), $"it did not get its full density later, or drew with another's light: {area}");
    }

    // Given a surface in full detail
    // When the place of its baseline goes to another rect
    // Then its detail goes with it, and the surface asks for a baseline again
    private static void DetailGoesWithItsBaseline(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 300, lamps: 0, surfaces: CrowdedArea.Near);
        area.Run(400);
        Rect whole = _rects[_slotRect[FixtureSlot]];
        int under = BaseOf(whole);
        check.Expect(whole is { Tier: 0, State: RState.Landed } && under >= 0 && _rects[under].State == RState.Landed, $"precondition: the surface is in full detail, over its baseline: {area}");
        if (under < 0) return;
        GiveUp([under]);
        check.Expect(!_byKey.ContainsKey(whole.Key) && !HasRecord(FixtureSlot) && _slotRect[FixtureSlot] is >= 0 and int ri && _rects[ri] is { State: RState.Packing } r && r.Tier == Baseline, "detail stays where nothing is left to fall back on");
    }
}
