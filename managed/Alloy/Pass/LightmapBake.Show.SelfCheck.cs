using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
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
        OneSurfaceChanges(check, vk);
        LampsComeAndGo(check, vk);
        BakedUnderThePicture(check, vk);
        NoRoomUnderThePicture(check, vk);
        TheHoldEndsWithTheBake(check, vk);
        log.Info(check.Ok ? "LightmapBake.ShowSelfCheck: passed" : "LightmapBake.ShowSelfCheck: FAILED");
    }

    // Given an area that needs four pages, on a card with room for six
    // When the pages, and the scratch they are baked in, take that room
    // Then no page goes back, and the whole area changes to its baked light once, with the detail round the player in
    private static void PagesStay(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 300);
        area.Run(1000);
        check.Expect(area is { Lost: 0, Torn: 0, Turns: 1, Baked: true }, $"an area with room for its pages did not keep them, or changed to baked light in parts: {area}");
        check.Expect(area.Detailed == CrowdedArea.Near && area.LampsInSet == CrowdedArea.Lamps, $"...or it is not the area's lamps in full detail: {area}");
    }

    // Given the same area on a card with room for two pages: the baseline and less than half of the detail
    // When the detail round the player is turned away
    // Then the lamps are lit in real time and the tiles' lights baked, before any baked light was shown;
    // the page of detail holds the surfaces closest to the player; and asking again later changes nothing
    private static void NoRoomForTheLamps(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 100);
        area.Run(1000);
        check.Expect(area is { Torn: 0, Turns: 1, Baked: true }, $"an area with no room for its detail changed to baked light in parts, or more than once: {area}");
        check.Expect(area.LampsInSet == 0 && _setN == CrowdedArea.Tiles, $"...its lamps are baked into light a metre a texel: {area}");
        check.Expect(area.Lost <= 1 && area.Detailed == 4 && area.NearestDetailed == 4, $"...or the detail it has room for is not the closest: {area}");
    }

    // Given the same card and an area with no lamp, which has nothing to give up
    // When the detail is turned away
    // Then the area is baked as far as it fits, in one change
    private static void NoLampsToGiveUp(Checker check, VkBackend vk)
    {
        using var area = new CrowdedArea(vk, spareMib: 100, lamps: 0);
        area.Run(1000);
        check.Expect(area is { Lost: 0, Torn: 0, Turns: 1, Baked: true, Detailed: 4 }, $"an area with no lamp started over for want of room: {area}");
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
        check.Expect(area is { Turns: 1, Torn: 0, Baked: true }, $"one surface to bake anew took the whole area out of its baked light: {area}");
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
        check.Expect(area is { Turns: 3, Torn: 0, Baked: true }, $"a lamp of every surface went, and the area did not change to real-time light and back as a whole: {area}");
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
        check.Expect(!Held && area is { Turns: 1, Torn: 0, Baked: true }, $"the light of an area changed once its picture was gone: {area}");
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
        area.Run(600);
        check.Expect(!Held && area is { Turns: 1, Torn: 0, Baked: true, LampsInSet: 0 }, $"...and the area changed more than once: {area}");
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
        check.Expect(!Held && area is { Turns: 1, Torn: 0, Baked: true }, $"an area the hold has baked is not in baked light when the hold ends: {area}");
    }

    /// <summary>An area of forty charted surfaces round the player, ten of them 2 to 20 m away and the farthest of those first in
    /// the table, lit by lamps and by the lights of its tiles, which all reach every surface. Its baseline takes one page and
    /// the detail of the ten three more.</summary>
    private sealed class CrowdedArea : IDisposable
    {
        internal const int Surfaces = 40, Near = 10, Lamps = 3, Tiles = 2, Candle = Lamps + Tiles;
        internal const float Reach = 5000f;
        private const int SampleFrames = 30, LandedAFrame = 6;
        /// <summary>The card, and what the pool leaves free on it: an eighth.</summary>
        private const long CardMib = 8192, ReserveMib = CardMib / 8;

        /// <summary>The frames that drew baked light with a surface lacking it, those that lost a page, and the changes
        /// between real-time and baked light.</summary>
        internal int Torn, Lost, Turns;

        private readonly long _spare;
        private long _free, _own;
        private bool _wasBaked, _loads;
        private readonly (IntPtr Id, Vector3 At, float Reach)[] _lights = new (IntPtr, Vector3, float)[Candle + 1];
        private readonly List<(DbId Obj, DbId Part)> _rows = [];
        private readonly List<string> _heard = [];
        private readonly RecordsForCheck _records = new();
        private readonly LightsForCheck _set;
        private readonly int[] _ranges = new int[Surfaces];

        private readonly bool _wasDown = _down.Failed;
        private readonly BakeVkState _wasVk = _vkb;
        private readonly ShowState _wasShow = _show;
        private readonly (int, int, int, int, int, int, ulong) _wasAt = (_frame, _sweepAt, _refineAt, _newAt, _queuedAt, _bakePage, _areaKey);
        private readonly (bool, bool, bool, bool) _wasOn = (Hold, _noLoadEdge, _win.On, Lightmap.G.Master!.V);
        private readonly (int, int, int, int) _wasKnobs = (Lightmap.Vram.V, Lightmap.Tiers.V, Lightmap.Density.V, Lightmap.Near.V);
        private readonly int _wasWait = UiKnobs.LoadWait.V;

        internal CrowdedArea(VkBackend vk, long spareMib, int lamps = Lamps)
        {
            _spare = spareMib;
            _free = ReserveMib + _spare;
            (Hold, _noLoadEdge, _win.On, Lightmap.G.Master!.V) = (false, false, false, true);
            (Lightmap.Vram.V, Lightmap.Tiers.V, Lightmap.Density.V, Lightmap.Near.V) = (480, 3, 8, 40);
            _areaKey = 0;
            Revoke();
            _set = new LightsForCheck(_heard.Add);
            _vkb = new BakeVkState { Dev = vk, ChartFilled = true };
            MeshArena.ResetForCheck();
            for (int k = 0; k < Surfaces; k++)
            {
                const int w = 1800, h = 1700;   // four to a page in full, sixty-four at the baseline's density
                _ranges[k] = MeshArena.AcquireRaw(FixtureContent + (ulong)k, MeshArena.Fmt.Static, 3, FixtureTri(w, h), FixtureIdx, 3, null, 0, null, 0,
                                                  Vector3.Zero, new Vector3(1f, 1f, 0f));
                MeshChart.FileFixture(FixtureVao + k, 0, _ranges[k], w, h, FixtureContent + (ulong)k, Vector3.Zero, new Vector3(1f, 1f, 0f));
                AlloyRenderer.PlaceFixture(FixtureSlot + k, FixtureVao + k, 0, Matrix4x4.CreateTranslation(k < Near ? 2f * (Near - k) : 100f + 10f * k, 0f, 0f));
            }
            MeshChart.LandedForCheck(Surfaces);
            // the player stands at the origin, among the lamps
            for (int l = 0; l < Lamps + Tiles; l++)
                if (l < lamps || l >= Lamps) Light(l, new Vector3(2f * l, 2f, 2f), Reach);
            _clsArea = 1; _loadArmed = true;
            _sweepAt = FixtureSlot;
        }

        /// <summary>Light <paramref name="l"/> is on: one of the client's own lamps, or for a tile's a light of no part.</summary>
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

        private static bool Full(int k) => _slotRect[FixtureSlot + k] is >= 0 and int ri && _rects[ri] is { State: RState.Landed, Tier: 0 };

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

            int had = Layers;
            _vkb.Cols = _pending > 0 ? HalfCols : 0;
            if (_frame % SampleFrames == 0) (_free, _own) = (Math.Max(ReserveMib + _spare - HeldMib, 0), HeldMib);
            AlloyRenderer.WithVram(CardMib, _free, _own, VkPool);
            LampStep();
            if (Layers < had) Lost++;
            if (_rekeyPending) Rekey();
            Sweep();
            RefineSweep();
            // no device makes the pages: the packer may open any that the pool may have, and those it opened are there
            int held = _vkb.Layers;
            _vkb.Layers = Math.Max(held, _vkb.PoolLimit);
            Pack();
            _vkb.Layers = Math.Max(held, PagesUsed);
            for (int ri = 0, n = 0; ri < _rectN && n < LandedAFrame; ri++)
                if (_rects[ri].State == RState.Probing) { _pending--; Land(ri, false); n++; }
            ShowStep();

            if (Baked && Enumerable.Range(0, Surfaces).Any(static k => !HasRecordForSelfCheck(FixtureSlot + k))) Torn++;
            if (Baked != _wasBaked) Turns++;
            _wasBaked = Baked;
        }

        public override string ToString()
            => $"baked light {(Baked ? "on" : "off")} after {Turns} changes, {Torn} frames with squares, {Lost} with pages lost, {Layers} pages of {PoolLimit}, "
             + $"{_setN} lights baked ({LampsInSet} lamps), {Detailed} of {Near} surfaces in detail ({NearestDetailed} from the closest on)"
             + $"{(_down.Failed ? $", OFF: {_down.Reason}" : "")}; said: {string.Join(" | ", _heard.TakeLast(12))}";

        public void Dispose()
        {
            Revoke();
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
            (_frame, _sweepAt, _refineAt, _newAt, _queuedAt, _bakePage, _areaKey) = _wasAt;
            (_vkb, _show) = (_wasVk, _wasShow);
            if (!_wasDown) _down.Forget();
        }
    }
}
