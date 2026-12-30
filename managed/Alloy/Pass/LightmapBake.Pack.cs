using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The atlas packing: one rect per charted instance in a block-aligned cell, at the texel density its tier asks for
/// and halved down until it fits. Where on the pages it goes is <c>LightmapBake.Places.cs</c>.</summary>
internal static unsafe partial class LightmapBake
{
    private enum RState : byte { Packing, Probing, Queued, Landed, PastCap }

    /// <summary>One bake key's rectangle: where it sits, whose geometry draws it, what it touches.</summary>
    private struct Rect
    {
        /// <summary>The bake key, and the key before the halvings were mixed in (every re-halving derives from it).</summary>
        internal ulong Key, Key0;
        internal int Slot, Vao, Item;
        internal int Page, X, Y, W, H;
        internal float S;
        internal Vector3 C; internal float R;
        internal RState State;
        internal ulong Content;
        /// <summary>Density halvings baked in: <see cref="Tier"/> + the area-wide halving. Mixed into the key.</summary>
        internal int Halved;
        /// <summary>The distance tier (0 = full density, <see cref="Baseline"/> = the coarsest, area-wide).</summary>
        internal int Tier;
        /// <summary>Its place in the pack order (<see cref="SortToPack"/>), good for the pass that set it.</summary>
        internal int Ring;
        /// <summary>A baseline rect whose readers moved to a finer one; it keeps its page space as their
        /// fallback (an evicted fine rect hands them back) and is no orphan to the repack scans.</summary>
        internal bool Refined;
        /// <summary>This rect came off the area plan, not from an enrolment. It holds its page space
        /// until a slot claims its key; one nobody claims is counted at the release.</summary>
        internal bool Adopted;
        /// <summary>An adopted rect a slot has claimed at least once -- the silent hold's progress.</summary>
        internal bool Claimed;
        /// <summary>Its texels are in a page blob laid out as THIS packing places them -- baked into one this
        /// visit read back, or landed off a union of the adopted plan. A rect that landed from the per-rect
        /// index instead is not: that blob holds another packing, so the area plan cannot upload it whole and
        /// <see cref="AreaSnapRegion"/> re-reads the page it sits on.</summary>
        internal bool Unioned;
        /// <summary>The records that name its place: a surface draws with it until its newer rect is in.</summary>
        internal int Records;
        /// <summary>The turn in which its surfaces are asked no other light for: they got this one because the pool has no room
        /// for a finer (<see cref="TurnAway"/>), or none at all.</summary>
        internal int Turn;
        /// <summary>Detail whose surfaces may have no baseline in: <see cref="StandsAlone"/> looks.</summary>
        internal bool Alone;
    }
    private static Rect[] _rects = new Rect[1024];
    /// <summary>Entries of evicted rects, reused before the table grows (a walk evicts thousands).</summary>
    private static readonly Stack<int> _free = new();
    /// <summary>Per rect, the slots reading it -- what a landing writes records for. Small (a placement is
    /// usually one instance); a vacated slot is removed, so nothing stale is ever walked.</summary>
    private static List<int>?[] _owners = new List<int>?[1024];
    private static int _rectN;
    private static readonly Dictionary<ulong, int> _byKey = new();
    private static readonly List<int> _toPack = new();
    private sealed class ProbeBatchState { public readonly List<BakeCache.ProbeReq> Pending = new(); }
    private static readonly ProbeBatchState _probes = new();

    /// <summary>A surface as <see cref="RoomToWalk"/> asks about it, matching `cx_core::alloy::pass::lightmap_pack::LitSurface`.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct LitSurface { public float X, Y; public int W, H, Tier; }

    [DllImport("cxrs")] private static extern int cxrs_lm_pool_pages(int vramMib, long totalMib, long freeMib, long ownMib);
    [DllImport("cxrs")] private static extern int cxrs_lm_pool_limit(int pages, int held, int used);
    [DllImport("cxrs")] private static extern uint cxrs_lm_pool_alloc_layers(uint need, uint held, uint cap, byte exact);
    [DllImport("cxrs")] private static extern int cxrs_lm_halves(long placed, long demand, long cap, int areaHalve);
    [DllImport("cxrs")] private static extern long cxrs_lm_walk_texels(LitSurface* surfaces, nuint n, float near, int baseline);

    /// <summary>The refine sweep's cursor over the rects.</summary>
    private static int _refineCursor;
    /// <summary>Detail that finds no room is asked for once a turn: until the player has walked on, so that what they leave behind
    /// makes room, or for <see cref="TurnFrames"/>.</summary>
    private sealed class TurnState
    {
        /// <summary>Which turn it is, the frame it ends in at the latest, where the player was when it began, and whether it began
        /// because they had walked on.</summary>
        public int N = 1, Until;
        public Vector3 At;
        public bool Walked;
        /// <summary>The last turn in which what the player stands close to found no room, at half its density either, and the last in
        /// which detail farther off did not.</summary>
        public int Full, FarFull;
        /// <summary>Rects of detail that found no room, this period.</summary>
        public int TurnedAway;
    }
    private static TurnState _turn = new();
    /// <summary>The refine sweep's round over the rects, and the pass that packs what waits.</summary>
    private sealed class RoundState
    {
        /// <summary>The rects the round has still to look at, and whether it has asked for detail.</summary>
        public int Left;
        public bool Asked;
        /// <summary>The frame in which the first rect came that waits to be packed, and whether a pass over them is under way.</summary>
        public int From;
        public bool Passing;
    }
    private static RoundState _round = new();
    private const float WalkedOn = 10f;
    private static bool PoolFull => _turn.Full == _turn.N;
    /// <summary>Whatever found no room may ask from here on.</summary>
    private static void NextTurn(bool walked = false)
        => (_turn.N, _turn.Until, _turn.At, _turn.Walked) = (_turn.N + 1, _frame + TurnFrames, AlloyRenderer.PlayerPos, walked);
    /// <summary>The <c>Turn</c> of a baseline rect that had no room, and has none now that the player has walked on: it goes for any
    /// detail.</summary>
    private const int Pressing = -1;
    /// <summary>Rects that gave their place up while a surface read them, this period.</summary>
    private static int _evicted;
    /// <summary>Rects the refine sweep examines per frame (a distance each: a 26k table is one wave in 13 frames --
    /// at 256 a wave was one slice's finds, 84-249 rects, each paying the settle and the page bake), and the frames of a
    /// turn at most.</summary>
    private const int RefinePerFrame = 2048, TurnFrames = 600;
    /// <summary>The readers of a rect that is refined or turned away, copied out before <see cref="Enrol(int, int, int, int)"/> edits the owner list.</summary>
    private static readonly List<int> _readers = new();
    /// <summary>The coarsest tier: the area-wide baseline the load bakes first. 0 = no tiers (<c>lightmap.tiers</c> 1).</summary>
    private static int Baseline => Lightmap.Tiers.V - 1;
    internal const int MaxTiers = 4;
    /// <summary>Tier t covers <c>lightmap.near</c> x 2^t metres from the player; the baseline covers everything.</summary>
    private static float Radius(int tier) => Lightmap.Near.V * RustHost.P18PassLightLmTierRadiusScale(tier);
    /// <summary>The finest tier whose radius holds a rect at distance <paramref name="d"/>.</summary>
    private static int DesiredTier(float d)
        => RustHost.P18PassLightLmDesiredTier(d, Lightmap.Near.V, Baseline);

    /// <summary>The camera window: the player's position this frame, and whether there is one. With none, every
    /// slot may enrol, as with no window at all.</summary>
    private sealed class WindowState { public Vector3 C; public bool On; }
    private static WindowState _win = new();
    /// <summary>Exterior ground's density ceiling, texels per metre: it is most of an outdoor area's texels
    /// and the farthest-seen surface. Interiors and placeables keep the knob's density.</summary>
    internal const int OutdoorGround = 4;

    /// <summary>The window follows the player creature. Its position is the server's spawn point from the
    /// moment <c>LoadArea</c> returns, so the hold's bake is already the window round where the player lands.</summary>
    private static void TrackWindow()
    {
        IntPtr me = CX.Services.Camera.CameraService.PlayerCreature();
        _win.On = me != IntPtr.Zero;
        if (_win.On) _win.C = new CX.Engine.CNWCObject(me).Position;
        SyncWinEpoch();
    }

    /// <summary>Pure: does a rect's sphere reach into the window of <paramref name="radius"/> round <paramref name="centre"/>?</summary>
    internal static bool InWindow(Vector3 c, float r, Vector3 centre, float radius)
        => RustHost.P18PassLightLmInWindow(c, r, centre, radius);

    /// <summary>Pure: the texels per metre a rect bakes at -- the knob, capped at <see cref="OutdoorGround"/>
    /// for an exterior tile.</summary>
    internal static int RectDensity(int knob, bool interior, bool tile)
        => RustHost.P18PassLightLmRectDensity(knob, interior, tile);

    /// <summary>A rect entry: the last freed one, unless a readback still names it -- the cache file would take
    /// the newcomer's key over the old bits -- then the table grows and the entry waits its turn. BOTH lists:
    /// <c>_pendingRead</c> is the region queued or draining, <c>_defRects</c> a landing stashed behind it.</summary>
    private static int NewRect()
    {
        if (_free.Count > 0 && !_pendingRead.Contains(_free.Peek()) && !_defRects.Contains(_free.Peek())) return _free.Pop();
        if (_rectN == _rects.Length) { Array.Resize(ref _rects, _rectN * 2); Array.Resize(ref _owners, _rectN * 2); }
        return _rectN++;
    }

    /// <summary>The walk. Landed rects coarser than their distance asks re-enrol their readers at the finer
    /// tier -- a new rect (cache hit or bake) while the baseline record stays live. Once round over the rects
    /// while nothing is pending, so one wave of fine rects is packed and lands before the next is asked, and in a turn in which
    /// detail farther off found no room for what the player stands close to alone. A surface that had no room for its baseline
    /// asks for that again. The loading hold is for the
    /// baseline, and the player may not be placed yet: under it only while the
    /// load's wait keeps the picture up for something else (<see cref="LoadProgress.WaitStep"/>).</summary>
    private static void RefineSweep()
    {
        Vector3 p = AlloyRenderer.PlayerPos;
        bool walked = (p - _turn.At).LengthSquared() > WalkedOn * WalkedOn;
        if (walked || _frame >= _turn.Until) NextTurn(walked);
        if (Hold && !_hold.Wait.Stays || Baseline == 0 || _rectN == 0 || _pending > WaitingRects || SetHash == 0 || PoolFull) return;
        if (_round.Left == 0)
        {
            _round.Asked &= _toPack.Count > 0;
            if (_round.Asked) return;
            _round.Left = _rectN;
        }
        float reach = Radius(_turn.FarFull == _turn.N ? 0 : Baseline - 1);
        if (_win.On) reach = MathF.Min(reach, Lightmap.Window.V);   // no surface outside it gets a rect
        for (int k = 0; k < RefinePerFrame && _round.Left > 0; k++)
        {
            _round.Left--;
            int ri = _refineCursor; if (++_refineCursor >= _rectN) _refineCursor = 0;
            ref Rect r = ref _rects[ri];
            int waiting = _toPack.Count;
            if (r is { State: RState.PastCap, Slot: >= 0 } && r.Turn != _turn.N)
            {
                _pastCap--;
                HandOver(ri, Baseline, _turn.Walked ? Pressing : 0);
                _round.Asked |= _toPack.Count > waiting;
                continue;
            }
            if (r.State != RState.Landed) continue;
            var o = _owners[ri];
            if (o == null || o.Count == 0) continue;
            int want = WantedFor(ref r, (r.C - p).Length(), reach);
            if (want < 0) continue;
            r.Refined = true;
            _readers.Clear(); _readers.AddRange(o);
            for (int j = 0; j < _readers.Count; j++)
            {
                int i = _readers[j];
                if (!AlloyRenderer.SlotPlacement(i, out int vao, out int item, out _)) continue;
                _slotRect[i] = -1; Disown(ri, i);
                Enrol(i, vao, item, want);
                if (_slotRect[i] != -1) continue;
                _slotRect[i] = ri; o.Add(i);
                if (_rects[ri].Slot < 0) _rects[ri].Slot = i;   // not through r: an enrolment may have grown the table
            }
            _round.Asked |= _toPack.Count > waiting;
            TouchEnrolEpoch();
        }
    }

    /// <summary>The tier that the surfaces of landed rect <paramref name="r"/>, <paramref name="d"/> metres from the player, are to ask
    /// for: a finer one within <paramref name="reach"/>, or the baseline once the player is past detail that they have nothing under.
    /// -1 = they have what they are to have.</summary>
    private static int WantedFor(ref Rect r, float d, float reach)
    {
        if (d > Radius(r.Tier) * WalkedPast && StandsAlone(ref r)) return Baseline;
        if (r.Tier == 0 || r.Turn == _turn.N || d > reach) return -1;
        int want = DesiredTier(d);
        return want < r.Tier ? want : -1;
    }

    /// <summary>The one re-key edge: the static-set fingerprint moved, or the density knob. Every seen slot
    /// forgets its rect and enrols again; a key that comes out the same keeps its rect, page and record, and one that
    /// changed its old record until the new rect lands. When that is more than a few of them, the area is lit in real
    /// time meanwhile (<see cref="ShowOver"/>), and the new light takes the place of the old (<see cref="Unread"/>).</summary>
    internal static void RekeyAll() => _rekeyPending = true;

    private static void Rekey()
    {
        _rekeyPending = false;
        AbortBake();   // a page in flight is baking rects its readers are about to leave
        for (int ri = 0; ri < _rectN; ri++) _rects[ri].Refined = false;
        int changed = 0, seen = 0;
        for (int i = 0; i < _slotRect.Length; i++)
        {
            if (_slotRect[i] < 0) { if (_slotRect[i] == -2) _slotRect[i] = -1; continue; }
            seen++;
            int ri = _slotRect[i];
            _slotRect[i] = -1;
            Disown(ri, i);
            if (!AlloyRenderer.SlotPlacement(i, out int vao, out int item, out _)) continue;
            Enrol(i, vao, item, Math.Min(_rects[ri].Tier, Baseline), coarsenNew: true);   // unchanged keys keep their tier; far changed keys re-bake at distance tier
            // outside the window or refused: no rect will land to replace the old record, and nothing now evicts it for this slot
            if (_slotRect[i] < 0) { SetRecord(i, -1f, 0f, 0f, 0f, Pick.None); continue; }
            // an unchanged key keeps its page and its record; a changed one keeps the OLD record until the
            // new rect lands -- clearing it flashed every touched surface through the live loop, the "rebuild" of
            // run 21 as the camera zoomed out
            if (_slotRect[i] != ri) changed++;
            else if (_rects[ri].Tier < Baseline && BaseOf(_rects[ri]) is >= 0 and int own) _rects[own].Refined = true;   // its fallback still
        }
        bool whole = Shown && !Few(changed, seen);
        _log?.Info($"LightmapBake: re-keyed (static set {SetHash:x16}) -- {changed} of {seen} instances re-bake{(whole ? ", and the area is lit in real time until they have" : "")}");
        if (whole) ShowOver();
        if (!Shown) BaselineFirst();
        // still to be packed for the light before: whoever asked has asked anew
        _toPack.RemoveAll(static ri => { bool gone = _rects[ri].Slot < 0; if (gone) Kill(ri); return gone; });
        TouchEnrolEpoch();
    }

    /// <summary>A re-key of an area that is not shown: a surface whose rect has not landed gets the baseline first, as it does on
    /// a load, and the detail over it. What it had before is of no use unseen, and by the time the area is shown it may lack a
    /// lamp that has joined the set.</summary>
    private static void BaselineFirst()
    {
        for (int i = 0; i < _slotRect.Length; i++)
        {
            int ri = _slotRect[i];
            if (ri < 0 || _rects[ri].State == RState.Landed) continue;
            if (_rects[ri].Tier < Baseline && AlloyRenderer.SlotPlacement(i, out int vao, out int item, out _))
            {
                _slotRect[i] = -1; Disown(ri, i);
                Enrol(i, vao, item, Baseline);
                if (_slotRect[i] >= 0 && _rects[_slotRect[i]].State == RState.Landed) continue;   // and that is its light now
            }
            if (HasRecord(i)) SetRecord(i, -1f, 0f, 0f, 0f, Pick.None);
        }
        NextTurn();
    }

    /// <summary>Forget every rect and the packing; the pool stays, cleared, so no gap a later readback files
    /// still holds a texel of the packing before.</summary>
    private static void Repack()
    {
        Array.Fill(_slotRect, -1); Array.Fill(_recRect, -1);
        for (int i = 0; i < _rec.Length; i += RecFloats) if (_rec[i] >= 0f) { _rec[i] = -1f; _dirtyLo = 0; _dirtyHi = _slotRect.Length - 1; }
        _rectN = 0; _byKey.Clear(); _toPack.Clear(); _free.Clear(); _pending = 0; _placedArea = 0;
        cxrs_lm_pages_clear(_pages.Native); (_refineCursor, _round) = (0, new());
        NextTurn();
        ShowOver();
        TouchEnrolEpoch();
        AbortBake();
        AreaSnapAbandon();   // the packing goes here: a plan waiting on one more readback is written as it stands
        _areaUnions.Clear();
        if (_vkb.Layers > 0) _vkb.ClearDue = true;
        AbortReadback();
        if (_vkb.ReadQueued) { _uncached += _pendingRead.Count; _vkb.ReadQueued = false; }
        _pendingRead.Clear();
        _cache.Drain();
    }

    /// <summary>A different size is a different file: the halvings mixed into the key, none at zero.</summary>
    private static ulong Halve(ulong key0, int halved) => RustHost.P18PassLightLmHalveKey(key0, halved);

    /// <summary>Maximum milliseconds a settled <see cref="Pack"/> pass spends per frame outside the loading hold,
    /// so a dense arrival spreads smoothly across frames instead of hitching one.</summary>
    private const double PackBudgetMs = 2.0;

    /// <summary>The detail of rect <paramref name="ri"/> finds no room. What the player stands <paramref name="near"/> gets half the
    /// density at once, a quarter of the texels, and the whole of it in a later turn; with no room for that either, and farther
    /// off, its surfaces keep what they have.</summary>
    private static void TurnAway(int ri, bool near)
    {
        int half = _rects[ri].Tier + 1;
        if (near && half < Baseline) { HandOver(ri, half, _turn.N); return; }
        if (near) _turn.Full = _turn.N; else _turn.FarFull = _turn.N;
        _turn.TurnedAway++;
        HandOver(ri, Baseline, 0);
    }

    /// <summary>Rect <paramref name="ri"/>, which is on no page, is not to be baked. Its surfaces ask for the light of
    /// <paramref name="tier"/>, for the baseline only if no light is in for them, and for no finer in this
    /// <paramref name="turn"/>.</summary>
    private static void HandOver(int ri, int tier, int turn)
    {
        int had = tier < Baseline ? -1 : InFor(_rects[ri]);
        _readers.Clear();
        foreach (int i in _owners[ri]!) { _slotRect[i] = -1; _readers.Add(i); }
        _owners[ri]!.Clear();
        Kill(ri);
        foreach (int i in _readers)
        {
            if (had >= 0) { AttachSlot(i, had); continue; }
            if (!AlloyRenderer.SlotPlacement(i, out int vao, out int item, out _)) continue;
            Enrol(i, vao, item, tier);
            if (_slotRect[i] >= 0) _rects[_slotRect[i]].Turn = turn;
        }
    }

    /// <summary>The halvings of its density that a rect of the baseline takes rather than no bake, the area's among them.</summary>
    private const int MostHalved = 2;

    /// <summary>Whether <paramref name="elapsedTicks"/> at <paramref name="frequency"/> has reached
    /// <see cref="PackBudgetMs"/> while not in the loading hold.</summary>
    internal static bool PackOverBudget(long elapsedTicks, long frequency, bool hold)
        => RustHost.P18PassLightLmPackOverBudget(elapsedTicks, frequency, hold);

    /// <summary>Has this frame's part of a pass, which began at <paramref name="t0"/>, gone through its share with <paramref name="rects"/>
    /// of them?</summary>
    private static bool PackOver(int rects, long t0)
        => _vkb.PackForCheck > 0 ? !Hold && rects >= _vkb.PackForCheck : PackOverBudget(Stopwatch.GetTimestamp() - t0, Stopwatch.Frequency, Hold);

    /// <summary>The order the new rects are packed in: the baseline first, then the detail from the player outward, a ring
    /// at a time (<c>cx_core</c>'s <c>lm_pack_ring</c>), and the tallest first within a ring, which fills the shelves. A
    /// pool too small for all of the detail then holds what the player sees closest.</summary>
    private static void SortToPack()
    {
        Vector3 p = AlloyRenderer.PlayerPos;
        for (int k = 0; k < _toPack.Count; k++)
        {
            ref Rect r = ref _rects[_toPack[k]];
            r.Ring = RustHost.P18PassLightLmPackRing((r.C - p).Length(), r.Tier, Baseline);
        }
        _toPack.Sort(static (a, b) => _rects[a].Ring != _rects[b].Ring ? _rects[a].Ring.CompareTo(_rects[b].Ring) : _rects[b].H.CompareTo(_rects[a].H));
    }

    /// <summary>The rects that wait are to be packed now. Not before none has come for the settle window: an
    /// enrolment drains over many frames, and a shelf opened per frame's trickle packed an area's 3.7 pages of rects
    /// into 8. In an area that is shown, the detail is packed as soon as the refine sweep has been once round, and nothing
    /// waits for longer than twice the window: something new comes in all the time while the player walks.</summary>
    private static bool PackDue
    {
        get
        {
            if (_toPack.Count == 0) return false;
            int quiet = _frame - _newAt;
            // Under the hold, wait for charts still in flight (up to SettleFrames) so FitDensity sees the full
            // baseline demand at once instead of committing early and triggering a full Repack() on late arrivals.
            if (Hold) return quiet >= (MeshChart.InFlight > 0 ? SettleFrames : HoldSettleFrames);
            return _round.Passing || quiet >= SettleFrames
                || Shown && (_round is { Asked: true, Left: 0 } || _frame - _round.From >= 2 * SettleFrames);
        }
    }

    /// <summary>Packs the new rects (<see cref="SortToPack"/>), over as many frames as its budget takes.</summary>
    private static void Pack()
    {
        // CX-102: a union uploads as ONE rectangle -- the bbox of the plan's rects on that page -- and the packer
        // knows nothing of it, so a newcomer can land inside a bbox that has not gone up yet and
        // be blanked by it (and, with a stash, read back blank under its key). A plan can hold 1152 MiB of
        // unions at 256 MiB a frame, which is five frames against a settle window of four. Nothing is placed
        // until every union is in; adopting needs _rectN == 0, so no OTHER rect can be inside one.
        if (!AreaUploadsIn || !PackDue || !FitDensity()) return;
        // what had no room a frame ago may have it now: the player has walked on
        cxrs_lm_pages_pass(_pages.Native);
        SortToPack();
        bool keeps = KeepsLight;
        bool? helps = null;
        int placedN = 0;
        _probes.Pending.Clear();
        long t0 = Stopwatch.GetTimestamp();
        // a rect that gets no place may leave its entry to another, and one that gets it may add to the list
        for (int k = 0; k < _toPack.Count; k++)
        {
            if (k > 0 && PackOver(k, t0))
            {
                _toPack.RemoveRange(0, k);
                PackDone(placedN);
                _round.Passing = true;
                return;
            }
            int ri = _toPack[k];
            Ask ask = keeps && _rects[ri].Turn != Pressing ? Ask.Few : Ask.Base;
            if (_rects[ri].Tier < Baseline)
            {
                if (!PlaceDetail(ri)) continue;
            }
            else if (!Place(ri, ask))
            {
                // the light no one reads lies in pieces too small for this: repack everything from nothing
                // when that makes room, and else refuse. The slots re-enrol next frame and adopt their files from the cache.
                if (helps ??= !keeps && RepackHelps(Area(_rects[ri]))) { _probes.Pending.Clear(); Repack(); return; }
                if (!PlaceHalved(ri, ask)) continue;
            }
            ref Rect r = ref _rects[ri];
            r.State = RState.Probing; _pending++; placedN++;
            _probes.Pending.Add(new BakeCache.ProbeReq(ri, r.Key, r.W, r.H));
        }
        _toPack.Clear();
        PackDone(placedN);
        _round.Asked = _round.Passing = false;
    }

    /// <summary>What a frame has packed goes to the cache, once its pages are resident or wait for room: a baseline rect past the
    /// resident ones stays queued until its page is (<see cref="BeginPage"/>).</summary>
    private static void PackDone(int placed)
    {
        if (placed > 0)
        {
            _queue.Gen++;
            if (!VkEnsurePages(PagesUsed, exact: false) && !_vkb.PoolWaits) { _probes.Pending.Clear(); return; }   // the bake stood down
        }
        FlushProbeBatch();
        StampPack(placed);
    }

    /// <summary>How far past the reach of its density the player may have walked from detail that is still packed for them.</summary>
    private const float WalkedPast = 1.2f;

    /// <summary>Puts the detail of rect <paramref name="ri"/> on a page. False = it is not to be had, or not wanted any more, and
    /// its surfaces have asked for something else.</summary>
    private static bool PlaceDetail(int ri)
    {
        float d = (_rects[ri].C - AlloyRenderer.PlayerPos).Length();
        if (d > Radius(_rects[ri].Tier) * WalkedPast) { HandOver(ri, Baseline, 0); return false; }
        bool near = DesiredTier(d) == 0;
        if (Place(ri, near ? Ask.Close : Ask.Far)) return true;
        TurnAway(ri, near);
        return false;
    }

    /// <summary>Puts a rect of the baseline that finds no room on a page at half its density, rather than give it no bake; down
    /// to a quarter (its own key: the file is a different size). False = it is lit in real time, for this turn.
    /// ponytail: the LAST rects packed halve, not the largest.</summary>
    private static bool PlaceHalved(int ri, Ask ask)
    {
        ref Rect r = ref _rects[ri];
        if (r.S > 0f && r.W > 4 && r.H > 4 && r.Halved - r.Tier < MostHalved)
        {
            _byKey.Remove(r.Key);
            r.Halved++; r.S *= 0.5f; r.W = (r.W + 1) / 2; r.H = (r.H + 1) / 2; r.Key = Halve(r.Key0, r.Halved);
            _byKey[r.Key] = ri;
            if (Place(ri, ask)) return true;
        }
        if (_owners[ri] is { } o) foreach (int i in o) SetRecord(i, -1f, 0f, 0f, 0f, Pick.None);
        (_rects[ri].State, _rects[ri].Turn) = (RState.PastCap, _turn.N); _pastCap++;
        return false;
    }

    private static void FlushProbeBatch()
    {
        if (_probes.Pending.Count == 0) return;
        _cache.ProbeBatch(CollectionsMarshal.AsSpan(_probes.Pending));
        _probes.Pending.Clear();
    }

    /// <summary>Texels the pool's pages hold in rects: a shelf wastes some.</summary>
    private static long PoolTexels => (long)(PoolLimit * (long)PageSize * PageSize * PackShare);

    /// <summary>An area that is shown is not taken back for a few surfaces that the pool has no room for: those stay lit in real
    /// time.</summary>
    private static bool KeepsLight => Shown && Few(Queued().Out + Queued().Coming, Queued().In);

    /// <summary>Does a <see cref="Repack"/> make room for <paramref name="need"/> texels of the baseline, when the rows that can be
    /// opened are too few or too narrow for them? It takes the rects off the pages that no surface reads, now or as its fallback,
    /// and those of surfaces the window has left behind. An area that
    /// is shown goes back to real time for it, so there the second kind stays, which a walk would make again and again.</summary>
    private static bool RepackHelps(long need)
    {
        long free = 0;
        for (int ri = 0; ri < _rectN; ri++)
        {
            ref Rect r = ref _rects[ri];
            if (r.Page < 0 || r.Tier < Baseline) continue;
            if (r.Slot < 0 ? !r.Refined : !Shown && _win.On && !InWindow(r.C, r.R, _win.C, Lightmap.Window.V)) free += Area(r);
        }
        return free >= need;
    }

    /// <summary>The newcomers' texel demand against the pages left: over it, the area's density halves until
    /// it fits (to <see cref="MaxAreaHalve"/>). The baseline alone counts, what asks and what stays on the pages: the detail,
    /// the light that no one reads and what the window has left behind make room for it (<see cref="OpenRows"/>). Nothing
    /// placed yet = the newcomers shrink in place; else everything repacks at the new size. False = this Pack is over.</summary>
    private static bool FitDensity()
    {
        long cap = PoolTexels, demand = BaseDemand();
        if (demand == 0 || _placedArea + demand <= cap) return true;
        long placed = KeptTexels();
        if (placed + demand <= cap || KeepsLight) return true;
        int halve = Halves(placed, demand, cap, _areaHalve);
        if (halve == 0) return true;
        _areaHalve += halve;
        _log?.Info($"LightmapBake: {(placed + demand) / 1e6:F1} Mtexels asked of {cap / 1e6:F0} across {PoolLimit} pages -- the area bakes at 1/{1 << _areaHalve} of lightmap.density");
        if (_placedArea > 0) { Repack(); return false; }
        for (int k = 0; k < _toPack.Count; k++)
        {
            ref Rect r = ref _rects[_toPack[k]];
            _byKey.Remove(r.Key);
            r.Halved = r.Tier + _areaHalve; r.S /= 1 << halve; r.W = Math.Max((r.W + (1 << halve) - 1) >> halve, 1); r.H = Math.Max((r.H + (1 << halve) - 1) >> halve, 1);
            r.Key = Halve(r.Key0, r.Halved);
            _byKey[r.Key] = _toPack[k];
        }
        return true;
    }

    /// <summary>Texel area the baseline newcomers ask for.</summary>
    private static long BaseDemand()
    {
        long d = 0;
        for (int k = 0; k < _toPack.Count; k++) if (_rects[_toPack[k]].Tier >= Baseline) d += Area(_rects[_toPack[k]]);
        return d;
    }

    /// <summary>Halvings that fit the area under <paramref name="cap"/> texels. With rects placed, ALL of them
    /// repack at the new density, so the placed area shrinks too -- holding it fixed ran a 5% overflow to the
    /// floor (1/16) and rebaked the whole area at it.</summary>
    internal static int Halves(long placed, long demand, long cap, int areaHalve)
        => cxrs_lm_halves(placed, demand, cap, areaHalve);
}
