using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using System.Threading;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Ui;

namespace CX.Alloy;

/// <summary>Found tests of an area's change between real-time and baked light. On a card with little memory to spare a
/// crowded area gave its pages back for being short of what they themselves held, took them again and went on like that,
/// and each time its surfaces turned to baked light a few at a time: bright and dark squares, moving. Oracle: surfaces,
/// lamps and memory written by hand. The frames run the bake's own steps; the check lands what they queued.</summary>
internal static unsafe partial class LightmapBake
{
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void ShowSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "LightmapBake.ShowSelfCheck");
        UiCategory.Declare();   // the load's wait asks a setting of the UI's, whose groups declare in their own order first
        VkBackend vk = VkBackend.Headless(log, 64);
        PagesStay(check, vk);
        NoRoomForTheLamps(check, vk);
        NoLampsToGiveUp(check, vk);
        DeviceMakesNoMorePages(check, vk);
        OneSurfaceChanges(check, vk);
        LampsComeAndGo(check, vk);
        BakedUnderThePicture(check, vk);
        NoRoomUnderThePicture(check, vk);
        TheHoldEndsWithTheBake(check, vk);
        PlaceGoesWhileTheNextIsOnItsWay(check, vk);
        DetailGoesWithItsBaseline(check, vk);
        log.Info(check.Ok ? "LightmapBake.ShowSelfCheck: passed" : "LightmapBake.ShowSelfCheck: FAILED");
    }

    // Given an area that needs four pages, on a card with room for six
    // When the pages, and the scratch they are baked in, take that room
    // Then no page goes back, and the whole area changes to its baked light once, with the detail round the player in
    private static void PagesStay(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 300);
        area.Run(1000);
        check.Expect(area is { Lost: 0, Torn: 0, Foreign: 0, Turns: 1, Baked: true }, $"an area with room for its pages did not keep them, or changed to baked light in parts: {area}");
        check.Expect(area is { Detailed: CrowdedArea.Near, DetailShown: CrowdedArea.Near, LampsInSet: CrowdedArea.Lamps }, $"...or it is not the area's lamps in full detail, or was not when it changed ({area.DetailShown} surfaces): {area}");
    }

    // Given the same area on a card with room for two pages: the baseline and less than half of the detail
    // When the detail round the player is turned away
    // Then the lamps are lit in real time and the tiles' lights baked, before any baked light was shown;
    // the detail there is room for is that of the surfaces closest to the player; and asking again later changes nothing
    private static void NoRoomForTheLamps(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 100);
        area.Run(1000);
        check.Expect(area is { Torn: 0, Foreign: 0, Turns: 1, Baked: true }, $"an area with no room for its detail changed to baked light in parts, or more than once: {area}");
        check.Expect(area.LampsInSet == 0 && _setN == CrowdedArea.Tiles, $"...its lamps are baked into light a metre a texel: {area}");
        check.Expect(area is { Lost: 0, Detailed: 5, NearestDetailed: >= 4 }, $"...or the detail it has room for is not the closest: {area}");
    }

    // Given the same card and an area with no lamp, which has nothing to give up, and a bake that takes its time
    // When the detail is turned away
    // Then the area is baked as far as it fits, in one change
    private static void NoLampsToGiveUp(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 100, lamps: 0);
        area.Run(60);
        check.Expect(area.Detailed == 0 && _landed > 0, $"precondition: the baseline is in and the detail is not: {area}");
        area.Pace = 0.01f;   // the detail takes longer than the area waits after its last rect of baseline
        area.Run(1000);
        check.Expect(area is { Lost: 0, Torn: 0, Foreign: 0, Turns: 1, Baked: true, Detailed: 5, DetailShown: 5 }, $"an area with no lamp started over for want of room, or was shown before the detail there is room for ({area.DetailShown} surfaces): {area}");
    }

    // Given an area shown in baked light, and a light that reaches one surface of the forty
    // When that light goes out
    // Then the one surface is baked anew and the area stays in baked light
    private static void OneSurfaceChanges(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 300);
        area.Light(CrowdedArea.Candle, new Vector3(2.5f, 0.5f, 0.5f), 0.6f);
        area.Run(400);
        check.Expect(area is { Turns: 1, Baked: true }, $"precondition: the area is shown in baked light: {area}");
        ulong was = SetHash;
        area.Dark(CrowdedArea.Candle);
        area.Run(200);
        check.Expect(SetHash != was, "precondition: the set re-closed without the light");
        int spare = Enumerable.Range(0, _rectN).Count(static ri => _rects[ri] is { State: RState.Landed } r && r.Tier == Baseline && Unread(r));
        check.Expect(spare == 1, $"{spare} rects of the baseline count as no one's, not the one of the light before: the rest is what the detail falls back to");
        check.Expect(area is { Turns: 1, Torn: 0, Foreign: 0, Baked: true }, $"one surface to bake anew took the whole area out of its baked light: {area}");
    }

    // Given an area shown in baked light
    // When a lamp comes, and later another goes, which the set closes anew without
    // Then the one that came is lit in real time: the light on the surfaces does not hold it;
    // and the area is lit in real time while its every surface is baked without the one that went, on the same pages
    private static void LampsComeAndGo(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 300);
        area.Run(400);
        check.Expect(area is { Turns: 1, Baked: true }, $"precondition: the area is shown in baked light: {area}");
        area.Light(CrowdedArea.Candle, new Vector3(5f, 0f, 2f), CrowdedArea.Reach);
        area.Dark(0);
        area.Run(600);
        check.Expect(area is { Turns: 3, Torn: 0, Foreign: 0, Baked: true }, $"a lamp of every surface went, and the area did not change to real-time light and back as a whole: {area}");
        check.Expect(PagesUsed == 4, $"...the light before kept its pages beside the new: {area}");
        check.Expect(!area.Static(CrowdedArea.Candle) && area.LampsInSet == CrowdedArea.Lamps - 1,
                     $"a lamp that came to an area in baked light counts as baked, and is dark on every surface baked without it: {area}");
    }

    // Given an area whose loading picture stays up for something else that is missing near the player
    // When the bake has had the time that takes
    // Then the picture uncovers the area in its baked light, with the detail round the player in, and the light stays as it is
    private static void BakedUnderThePicture(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 300);
        area.Load(picture: true);
        area.Run(200, missing: 1);
        check.Expect(Covering && area is { Turns: 1, Baked: true } && area.Detailed == CrowdedArea.Near, $"the bake left the time under the loading picture unused: {area}");
        area.Run(200);
        check.Expect(!Held && area is { Turns: 1, Torn: 0, Foreign: 0, Baked: true }, $"the light of an area changed once its picture was gone: {area}");
    }

    // Given the same load on a card with room for less than half of the detail
    // When that is turned away under the picture
    // Then the picture stays for what it is up for, and no light is shown that the lamps are about to go from
    private static void NoRoomUnderThePicture(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 100);
        area.Load(picture: true);
        area.Run(200, missing: 1);
        check.Expect(Covering && area is { Turns: 0, Baked: false }, $"a pool too small for the area took its picture down, or shows baked light it is about to take back: {area}");
        check.Expect(LampsToGo && AllBaked && area.Plan() == null, $"the light with the lamps, which is not to be seen, is kept for the next visit: {area}");
        area.Run(600);
        check.Expect(!Held && area is { Turns: 1, Torn: 0, Foreign: 0, Baked: true, LampsInSet: 0 }, $"...and the area changed more than once: {area}");
    }

    // Given an area with no detail to wait for, whose loading hold is up for the bake alone
    // When the hold ends because the bake is in
    // Then the area is in its baked light already: the hold's sweep has seen every surface, and the player none
    private static void TheHoldEndsWithTheBake(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 300);
        (Lightmap.Tiers.V, Lightmap.Density.V) = (1, 2);
        area.Load(picture: false);
        for (int f = 0; f < 100 && Held; f++) area.Run(1);
        check.Expect(!Held && area is { Turns: 1, Torn: 0, Foreign: 0, Baked: true }, $"an area the hold has baked is not in baked light when the hold ends: {area}");
    }

    // Given a card that says it has room for six pages, and a device that makes two
    // When the detail is packed on pages that never come
    // Then the lamps are lit in real time as on a card that says so, and the area is baked as far as it fits, in one change
    private static void DeviceMakesNoMorePages(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 300) { DevicePages = 2 };
        area.Run(1000);
        check.Expect(area is { Lost: 0, Torn: 0, Foreign: 0, Turns: 1, Baked: true, LampsInSet: 0, Detailed: 5, DetailShown: 5 }, $"a device that refuses pages leaves the area in another light than a card with no room: {area}");
    }

    /// <summary>An area of charted surfaces, lit by lamps and by the lights of its tiles, which all reach every surface. There are
    /// forty of them, ten 2 to 20 m from the player and the farthest of those first in the table; their baseline and the detail of
    /// one take a page, and that of the other nine three more.</summary>
    private sealed class CrowdedArea : IDisposable
    {
        internal const int Near = 10, Lamps = 3, Tiles = 2, Candle = Lamps + Tiles, Glow = Candle + 1;
        internal const float Reach = 5000f;
        private const int SampleFrames = 30;
        /// <summary>About what the bake's two milliseconds are enough for.</summary>
        internal const int PackOfAFrame = 200;
        /// <summary>The card, and what the pool leaves free on it: an eighth.</summary>
        private const long CardMib = 8192, ReserveMib = CardMib / 8;
        private const ulong Key = 0xC0DED;   // not-an-offset: an area key of the check's own

        /// <summary>The frames that drew baked light with a surface lacking it, those that lost a page, the changes
        /// between real-time and baked light, and the most surfaces that had the full density with a lamp in it.</summary>
        internal int Torn, Lost, Turns, LampDetail;
        /// <summary>The surfaces that were still in the light of a set that is no more when the area changed to baked light, and,
        /// over the frames that drew that, those that read a place on a page which holds no light of theirs, or not theirs alone.</summary>
        internal int Stale, Foreign;
        /// <summary>The most frames in a row in which more than a few of the surfaces within thirty metres of the player lacked the
        /// full density, and half of it, once the area was in baked light.</summary>
        internal int Blurred, Coarse;
        /// <summary>The frames that ended before the pass that they packed did.</summary>
        internal int Cut;
        /// <summary>The MiB that the card has to spare for the bake, the rects that land in a frame, and whether the bake keeps to a
        /// window round the player.</summary>
        internal long Spare;
        internal float Pace = 6f;
        internal bool Window;
        /// <summary>The rects that a frame of the packing goes through, on any machine.</summary>
        internal int PackPerFrame { set => _vkb.PackForCheck = value; }
        /// <summary>The pages the device makes, whatever it says it has to spare.</summary>
        internal int DevicePages = MaxPages;
        /// <summary>The surfaces close by that had the full density when the area last changed to baked light.</summary>
        internal int DetailShown;
        /// <summary>The surfaces there are: those the area had at first, and those put down since.</summary>
        internal int Surfaces;

        private readonly int _first;
        private readonly Func<int, (int W, int H)> _chart;
        private long _free, _own;
        private float _landing;
        private int _blurred, _coarse;
        private bool _wasBaked, _loads;
        private readonly (IntPtr Id, Vector3 At, float Reach)[] _lights = new (IntPtr, Vector3, float)[Glow + 1];
        private readonly List<(DbId Obj, DbId Part)> _rows = [];
        private readonly List<string> _heard = [];
        private readonly List<Vector3> _at = [];
        private readonly RecordsForCheck _records = new();
        private readonly LightsForCheck _set;
        private readonly AlloyRenderer.PlayerForCheck _player = new();

        private readonly bool _wasDown = _down.Failed;
        private readonly BakeVkState _wasVk = _vkb;
        private readonly ShowState _wasShow = _show;
        private readonly TurnState _wasTurn = _turn;
        private readonly (int, int, int, int, int, ulong) _wasAt = (_frame, _sweepAt, _newAt, _queuedAt, _bakePage, _areaKey);
        private readonly (bool, bool, bool, bool) _wasOn = (Hold, _noLoadEdge, _win.On, Lightmap.G.Master!.V);
        private readonly (int, int, int, int) _wasKnobs = (Lightmap.Vram.V, Lightmap.Tiers.V, Lightmap.Density.V, Lightmap.Near.V);
        private readonly int _wasWait = UiKnobs.LoadWait.V;

        /// <summary>A surface of <paramref name="wide"/> x <paramref name="high"/> texels in full: at 1800 x 1700 four fill three quarters of
        /// a page, at 1980 x 1980 nearly all of one, and sixty-four at the baseline's density as much. Or of the size that
        /// <paramref name="chart"/> says.</summary>
        internal CrowdedArea(VkBackend vk, long spareMib, int lamps = Lamps, int surfaces = 40, int wide = 1800, int high = 1700, Func<int, Vector3>? place = null,
                             Func<int, (int W, int H)>? chart = null)
        {
            Spare = spareMib;
            _free = ReserveMib + Spare;
            (_first, _chart) = (surfaces, chart ?? (_ => (wide, high)));
            (Hold, _noLoadEdge, _win.On, Lightmap.G.Master!.V) = (false, false, false, true);
            (Lightmap.Vram.V, Lightmap.Tiers.V, Lightmap.Density.V, Lightmap.Near.V) = (480, 3, 8, 40);
            _areaKey = 0;
            Revoke();
            _set = new LightsForCheck(_heard.Add);
            (_vkb, _turn) = (new BakeVkState { Dev = vk, ChartFilled = true, PackForCheck = PackOfAFrame }, new());
            MeshArena.ResetForCheck();
            for (int k = 0; k < surfaces; k++) Put(place?.Invoke(k) ?? new Vector3(k < Near ? 2f * (Near - k) : 100f + 10f * k, 0f, 0f));
            // the player stands at the origin, among the lamps
            for (int l = 0; l < Lamps + Tiles; l++)
                if (l < lamps || l >= Lamps) Light(l, new Vector3(2f * l, 2f, 2f), Reach);
            _clsArea = 1; _loadArmed = true;
            _sweepAt = FixtureSlot;
        }

        /// <summary>One more surface, at <paramref name="at"/>.</summary>
        internal void Put(Vector3 at)
        {
            int k = Surfaces++;
            _at.Add(at);
            (int w, int h) = _chart(k);
            int range = MeshArena.AcquireRaw(FixtureContent + (ulong)k, MeshArena.Fmt.Static, 3, FixtureTri(w, h), FixtureIdx, 3, null, 0, null, 0,
                                             Vector3.Zero, new Vector3(1f, 1f, 0f));
            MeshChart.FileFixture(FixtureVao + k, 0, range, w, h, FixtureContent + (ulong)k, Vector3.Zero, new Vector3(1f, 1f, 0f));
            Loaded(k, true);
            MeshChart.LandedForCheck(1);
        }

        /// <summary>Surface <paramref name="k"/> is in the world, or not yet: its model still loads.</summary>
        internal void Loaded(int k, bool there)
        {
            if (there) AlloyRenderer.PlaceFixture(FixtureSlot + k, FixtureVao + k, 0, Matrix4x4.CreateTranslation(_at[k]));
            else AlloyRenderer.ClearFixture(FixtureSlot + k);
        }

        /// <summary>Is surface <paramref name="k"/> in baked light?</summary>
        internal bool Lit(int k) => Baked && HasRecordForSelfCheck(FixtureSlot + k);

        /// <summary>Is surface <paramref name="k"/> so far from the player that it may just have come into the window?</summary>
        private bool Away(int k) => !AlloyRenderer.SlotPlacement(FixtureSlot + k, out _, out _, out Matrix4x4 at) || (at.Translation - Player).Length() > 100f;

        /// <summary>Is the light on surface <paramref name="k"/> of lights that are no more? It has none of the present set's then,
        /// at any density.</summary>
        private static bool OldLight(int k)
            => HasRecordForSelfCheck(FixtureSlot + k) && _slotRect[FixtureSlot + k] is var ri
               && (ri < 0 || !Enumerable.Range(0, _rectN).Any(o => _rects[o].State == RState.Landed && _rects[o].Key0 == _rects[ri].Key0));

        private readonly HashSet<(int Page, int X, int Y, Vector3 C)> _places = [];

        /// <summary>The surfaces whose record names a place that no landed rect of theirs is at.</summary>
        private int ReadForeign()
        {
            _places.Clear();
            for (int ri = 0; ri < _rectN; ri++) if (_rects[ri] is { State: RState.Landed } r) _places.Add((r.Page, r.X, r.Y, r.C));
            int n = 0;
            for (int k = 0; k < Surfaces; k++)
            {
                ReadOnlySpan<float> at = RecordOf(FixtureSlot + k);
                if (at[0] < 0f || !AlloyRenderer.SlotPlacement(FixtureSlot + k, out _, out _, out Matrix4x4 m)) continue;
                if (!_places.Contains(((int)at[0], (int)at[1], (int)at[2], Vector3.Transform(new Vector3(0.5f, 0.5f, 0f), m)))) n++;
            }
            return n;
        }

        /// <summary>The rects on a place that is another's too, in whole or in part.</summary>
        private static int Crossed()
        {
            const int side = PageSize / Block;
            var taken = new System.Collections.BitArray(side * side * Math.Max(PagesUsed, 1));
            int n = 0;
            for (int ri = 0; ri < _rectN; ri++)
            {
                if (_rects[ri] is not { Page: >= 0 } r) continue;
                CellOf(r, out int x, out int y, out int w, out int h);
                bool crossed = false;
                for (int b = y / Block; b < (y + h) / Block; b++)
                    for (int a = x / Block; a < (x + w) / Block; a++)
                    {
                        int at = (r.Page * side + b) * side + a;
                        crossed |= taken[at];
                        taken[at] = true;
                    }
                if (crossed) n++;
            }
            return n;
        }

        /// <summary>Where the player stands.</summary>
        internal Vector3 Player { get => _player.At; set => _player.At = value; }

        /// <summary>The player walks to <paramref name="to"/>, so many metres a frame.</summary>
        internal void Walk(Vector3 to, float stride = 0.5f)
        {
            for (; (to - Player).Length() > stride; Run(1)) Player += Vector3.Normalize(to - Player) * stride;
            Player = to;
        }

        /// <summary>The surfaces within <paramref name="metres"/> of the player, and those of them with the full density, or that of
        /// another <paramref name="tier"/> at least.</summary>
        internal (int Full, int All) Round(float metres, int tier = 0)
        {
            int full = 0, all = 0;
            for (int k = 0; k < Surfaces; k++)
            {
                if (!AlloyRenderer.SlotPlacement(FixtureSlot + k, out _, out _, out Matrix4x4 at) || (at.Translation - Player).Length() > metres) continue;
                all++;
                if (InFull(k, tier)) full++;
            }
            return (full, all);
        }

        /// <summary>The player leaves, and the area is loaded anew: with the <paramref name="plan"/> that was kept of its bake, which is
        /// there before the walk has seen a light, or none. In a <paramref name="session"/> of its own nothing else is known of the
        /// area, and the plan is read once the walk has seen them all.</summary>
        internal void ComeBack(LightmapAreaPlan? plan = null, bool session = false)
        {
            _areaKey = 0;
            Revoke();
            if (session) _lampless.Areas.Remove(Key);
            OnAreaLoaded();
            Interlocked.Exchange(ref _areaKeyPending, (long)Key);
            // no disk is asked for a plan: this is the answer
            (_areaAsked, _answerIn, _answerKey, _answerPlan) = (true, true, Key, plan);
            TakeAreaKey();
            if (!session) PoolAndPlan();
        }

        /// <summary>The pool follows what the card has to spare, which is looked at every half a second, and a plan that has been read
        /// is the area's.</summary>
        private void PoolAndPlan()
        {
            _vkb.PagesForCheck = DevicePages;
            if (_frame % SampleFrames == 0) (_free, _own) = (Math.Max(ReserveMib + Spare - HeldMib, 0), HeldMib);
            AlloyRenderer.WithVram(CardMib, _free, _own, VkPool);
            LampStep();
            InstallAreaCache();
            if (_areaPlan != null) _areaUp.Done = true;   // no page of it is read from a disk
        }

        /// <summary>The plan of the area as it is baked.</summary>
        internal LightmapAreaPlan? Plan()
        {
            _areaKey = Key;
            AreaWrite(true);
            LightmapAreaPlan? plan = _areaPlanOut;
            (_areaPlanOut, _areaKey) = (null, 0);
            return plan;
        }

        /// <summary>Light <paramref name="l"/> is on: one of the client's own lamps, or for a tile's or the glow a light of no part.</summary>
        internal void Light(int l, Vector3 at, float reach)
        {
            IntPtr id = 0x7000 + l;
            if (l is < Lamps or Candle)
            {
                DbId o = SceneDb.Objects.Alloc(), part = SceneDb.Parts.Alloc();
                DbFeed.InitObject(o.Index);
                DbFeed.InitPart(part.Index);
                SceneDb.ObjModel[o.Index] = new ModelDef { Name = "fx_flame01" };
                SceneDb.PartObj[part.Index] = o;
                _rows.Add((o, part));
                id = part.Index + 1;
            }
            _lights[l] = (id, at, reach);
        }

        internal void Dark(int l) => _lights[l] = default;

        /// <summary>The walk's verdict on light <paramref name="l"/>: is it in the baked light?</summary>
        internal bool Static(int l) => RecordDb(_lights[l].Id, _lights[l].At, _lights[l].Reach, Vector3.One, false, true, out _);

        internal bool Baked => VkLivePages > 0;

        /// <summary>The lamps in the closed set, and the surfaces close by that have the full density.</summary>
        internal int LampsInSet => Enumerable.Range(0, _setN).Count(static i => Db.DbInputs.StandingLamp(Row(_drift.Whose[i])));
        internal int Detailed => Enumerable.Range(0, Near).Count(Full);
        /// <summary>The surfaces with the full density from the closest on, up to the first without.</summary>
        internal int NearestDetailed => Enumerable.Range(0, Near).Reverse().TakeWhile(Full).Count();

        /// <summary>The surfaces in detail that would have no baked light if that were to go.</summary>
        internal int NoFallback => Enumerable.Range(0, Surfaces).Count(static k => Full(k) && InFor(_rects[_slotRect[FixtureSlot + k]]) < 0);

        private static bool Full(int k) => InFull(k, 0);
        private static bool InFull(int k, int tier) => _slotRect[FixtureSlot + k] is >= 0 and int ri && _rects[ri] is { State: RState.Landed } r && r.Tier <= tier;

        /// <summary>The server is told that the area is loaded, and the loading hold is up; with a <paramref name="picture"/> it
        /// stays up for what is missing near the player.</summary>
        internal void Load(bool picture)
        {
            _loads = true;
            UiKnobs.LoadWait.SetTransient(UiKnobs.LoadWait.Default);
            AreaLoadedSent(canHold: true, canWait: picture);
        }

        /// <summary>So many frames, each with its present once the area loads: <paramref name="missing"/> draws near the player wait
        /// for a shader.</summary>
        internal void Run(int frames, int missing = 0)
        {
            for (int f = 0; f < frames; f++)
            {
                Frame();
                if (!_loads) continue;
                ExtenderLog? live = _log;
                _log = null;
                Present(missing);
                _log = live;
            }
        }

        /// <summary>The frame's light walk, then the bake's steps in the order <see cref="RunInner"/> has them.</summary>
        private void Frame()
        {
            _frame++;
            BeginWalkDb(1, 0);
            foreach ((IntPtr id, Vector3 at, float reach) in _lights) if (id != 0) RecordDb(id, at, reach, Vector3.One, false, true, out _);
            EndWalk();

            _win.On = Window; _win.C = Player;
            int had = Layers;
            _vkb.Cols = _pending > 0 ? HalfCols : 0;
            PoolAndPlan();
            if (Layers < had) Lost++;
            if (_rekeyPending) Rekey();
            // a look at a crowd takes longer than its frame
            int every = Surfaces > 500 ? 16 : 1;
            // what is drawn is offered as it is drawn; the sweep offers all there is, and is long about it
            for (int k = 0; k < Surfaces && _frame % every == 0; k++)
                if (_slotRect[FixtureSlot + k] == -1 && AlloyRenderer.SlotPlacement(FixtureSlot + k, out int vao, out int item, out _)) Enrol(FixtureSlot + k, vao, item);
            Sweep();
            RefineSweep();
            // the device's part: what was packed in a frame before lands once its page is there
            _landing = Math.Min(_landing + Pace, Math.Max(Pace, 1f));
            for (int ri = 0; ri < _rectN && _landing >= 1f && _pending > 0; ri++)
            {
                if (_rects[ri].State is not (RState.Probing or RState.Queued)) continue;
                if (_rects[ri].Page >= Layers && !VkEnsurePages(_rects[ri].Page + 1, exact: false)) { if (_rects[ri].State == RState.Probing) Queue(ri); continue; }
                _pending--; Land(ri, false); _landing--;
            }
            Pack();
            if (_round.Passing) Cut++;
            ShowStep();

            if (Baked && !_wasBaked) { Stale += Enumerable.Range(0, Surfaces).Count(OldLight); DetailShown = Detailed; }
            if (Baked != _wasBaked) Turns++;
            _wasBaked = Baked;
            if (Baked && !Enumerable.Range(0, _first).All(k => Lit(k) || Window && Away(k))) Torn++;
            if (_frame % every != 0) return;
            if (LampsInSet > 0) LampDetail = Math.Max(LampDetail, Enumerable.Range(0, Surfaces).Count(Full));
            if (!Baked) return;
            Foreign += ReadForeign();
            if (_frame % 64 == 0) Foreign += Crossed();
            Blurred = Math.Max(Blurred, InARow(ref _blurred, tier: 0));
            Coarse = Math.Max(Coarse, InARow(ref _coarse, tier: 1));
            int InARow(ref int so, int tier)
            {
                (int have, int all) = Round(30f, tier);
                return so = Few(all - have, all) ? 0 : so + every;
            }
        }

        public override string ToString()
            => $"baked light {(Baked ? "on" : "off")} after {Turns} changes, {Torn} frames with squares, {Stale} surfaces in old light, {Foreign} in another's, {Blurred} frames in a row without the full density close by and {Coarse} without half of it, {Lost} with pages lost, {Layers} pages of {PoolLimit}, "
             + $"{_setN} lights baked ({LampsInSet} lamps), {Detailed} of {Near} surfaces in detail ({NearestDetailed} from the closest on)"
             + $"{(_down.Failed ? $", OFF: {_down.Reason}" : "")}; said: {string.Join(" | ", _heard.TakeLast(12))}";

        public void Dispose()
        {
            _areaKey = 0;
            Revoke();
            _lampless.Areas.Remove(Key);
            (_areaWant, _areaAsked, _answerIn, _answerPlan) = (false, false, false, null);
            Interlocked.Exchange(ref _areaKeyPending, 0);
            _player.Dispose();
            for (int k = 0; k < Surfaces; k++)
            {
                AlloyRenderer.ClearFixture(FixtureSlot + k);
                MeshChart.ForgetFixture(FixtureVao + k, 0);
            }
            MeshChart.LandedForCheck(-Surfaces);
            MeshArena.FrameEdgeForCheck();
            MeshArena.ResetForCheck();
            foreach ((DbId o, DbId part) in _rows)
            {
                SceneDb.ObjModel[o.Index] = null;
                SceneDb.Parts.Free(part);
                SceneDb.Objects.Free(o);
            }
            SceneDb.Parts.TakeDirty(); SceneDb.Objects.TakeDirty();
            _set.Dispose();
            _records.Dispose();
            (Lightmap.Vram.V, Lightmap.Tiers.V, Lightmap.Density.V, Lightmap.Near.V) = _wasKnobs;
            UiKnobs.LoadWait.SetTransient(_wasWait);
            (Hold, _noLoadEdge, _win.On, Lightmap.G.Master!.V) = _wasOn;
            (_frame, _sweepAt, _newAt, _queuedAt, _bakePage, _areaKey) = _wasAt;
            (_vkb, _show, _turn) = (_wasVk, _wasShow, _wasTurn);
            if (!_wasDown) _down.Forget();
        }
    }
}
