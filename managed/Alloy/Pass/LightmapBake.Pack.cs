using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The atlas packing: one rect per charted instance in a block-aligned cell, placed by a shelf packer
/// that never mixes the two page classes, at the texel density its tier asks for and halved down until it
/// fits.</summary>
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

    [InlineArray(MaxPages)]
    private struct Int32x32 { private int _e0; }
    [InlineArray(MaxPages)]
    private struct Byte32 { private byte _e0; }

    [StructLayout(LayoutKind.Sequential)]
    private struct PlaceOutcome { public byte Placed; public int Page, X, Y; }

    /// <summary>A surface as <see cref="RoomToWalk"/> asks about it, matching `cx_core::alloy::pass::lightmap_pack::LitSurface`.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct LitSurface { public float X, Y; public int W, H, Tier; }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativePacker
    {
        public Int32x32 ShelfX, ShelfY, ShelfH;
        public Byte32 PageClass;
        public int PackPage, FinePage;
    }

    [DllImport("cxrs")] private static extern int cxrs_lm_cell(int n);
    [DllImport("cxrs")] private static extern int cxrs_lm_pool_pages(int vramMib, long totalMib, long freeMib, long ownMib);
    [DllImport("cxrs")] private static extern int cxrs_lm_pool_limit(int pages, int held, int used);
    [DllImport("cxrs")] private static extern uint cxrs_lm_pool_alloc_layers(uint need, uint held, uint cap, byte exact);
    [DllImport("cxrs")] private static extern int cxrs_lm_halves(long placed, long demand, long cap, int areaHalve);
    [DllImport("cxrs")] private static extern long cxrs_lm_walk_texels(LitSurface* surfaces, nuint n, float near, int baseline);
    [DllImport("cxrs")] private static extern IntPtr cxrs_lm_packer_new();
    [DllImport("cxrs")] private static extern void cxrs_lm_packer_clear(IntPtr p);
    [DllImport("cxrs")] private static extern void cxrs_lm_packer_place(IntPtr p, int w, int h, byte cls, int layers, PlaceOutcome* outRes);
    [DllImport("cxrs")] private static extern void cxrs_lm_packer_evict_page(IntPtr p, int page);
    [DllImport("cxrs")] private static extern int cxrs_lm_packer_pages_used(IntPtr p);
    [DllImport("cxrs")] private static extern byte cxrs_lm_packer_page_class(IntPtr p, int page);
    [DllImport("cxrs")] private static extern int cxrs_lm_packer_pack_page(IntPtr p);
    [DllImport("cxrs")] private static extern void cxrs_lm_packer_snapshot(IntPtr p, NativePacker* outSnap);
    [DllImport("cxrs")] private static extern int cxrs_lm_packer_restore(IntPtr p, NativePacker* src);

    /// <summary>Verus-verified 2D shelf packer with strict baseline/fine class separation and 4x4 alignment.</summary>
    private static readonly IntPtr _packer = cxrs_lm_packer_new();
    private const byte ClassBase = 1, ClassFine = 2;

    private static NativePacker SnapshotPacker()
    {
        NativePacker snap;
        cxrs_lm_packer_snapshot(_packer, &snap);
        return snap;
    }

    private static bool RestorePacker(NativePacker snap) => cxrs_lm_packer_restore(_packer, &snap) != 0;

    /// <summary>The packing as a plan keeps it: its first <paramref name="pages"/> pages, any after them empty.</summary>
    private static void ExportPacker(int pages, out byte[] pageClass, out int[] shelfX, out int[] shelfY, out int[] shelfH, out int packPage, out int finePage)
    {
        NativePacker live = SnapshotPacker();
        for (int p = Math.Max(pages, 0); p < MaxPages; p++) if (live.PageClass[p] != 0) cxrs_lm_packer_evict_page(_packer, p);
        NativePacker snap = SnapshotPacker();
        RestorePacker(live);
        pageClass = new byte[MaxPages];
        shelfX = new int[MaxPages];
        shelfY = new int[MaxPages];
        shelfH = new int[MaxPages];
        for (int i = 0; i < MaxPages; i++)
        {
            pageClass[i] = snap.PageClass[i];
            shelfX[i] = snap.ShelfX[i];
            shelfY[i] = snap.ShelfY[i];
            shelfH[i] = snap.ShelfH[i];
        }
        packPage = snap.PackPage;
        finePage = snap.FinePage;
    }

    private static bool TryRestorePacker(byte[] pageClass, int[] shelfX, int[] shelfY, int[] shelfH, int packPage, int finePage)
    {
        if (pageClass.Length < MaxPages || shelfX.Length < MaxPages || shelfY.Length < MaxPages || shelfH.Length < MaxPages)
            return false;
        NativePacker snap = default;
        for (int i = 0; i < MaxPages; i++)
        {
            snap.PageClass[i] = pageClass[i];
            snap.ShelfX[i] = shelfX[i];
            snap.ShelfY[i] = shelfY[i];
            snap.ShelfH[i] = shelfH[i];
        }
        snap.PackPage = packPage;
        snap.FinePage = finePage;
        return cxrs_lm_packer_restore(_packer, &snap) != 0;
    }
    /// <summary>The refine sweep's cursor over the rects, and the frame from which it asks for more than what the player stands
    /// close to.</summary>
    private static int _refineAt, _refineCursor;
    /// <summary>What they stand close to found no page either, at that place: nothing is asked for until then, or until they have
    /// walked on.</summary>
    private sealed class FullPoolState { public int Until; public Vector3 At; }
    private static readonly FullPoolState _fullPool = new();
    private const float WalkedOn = 10f;
    private static bool PoolFull => _frame < _fullPool.Until && (AlloyRenderer.PlayerPos - _fullPool.At).LengthSquared() <= WalkedOn * WalkedOn;
    /// <summary>The pages were packed anew: whatever found no room may ask at once.</summary>
    private static void AskForDetail() => _refineAt = _fullPool.Until = 0;
    /// <summary>Fine rects evicted this period.</summary>
    private static int _evicted;
    /// <summary>Rects the refine sweep examines per frame (a distance each: a 26k table is one wave in 13 frames --
    /// at 256 a wave was one slice's finds, 84-249 rects, each paying the settle and the page bake), and the frames
    /// it does not ask again for what found no page (<see cref="TurnAway"/>): with every fine page inside its margin nothing
    /// frees until the player moves on.</summary>
    private const int RefinePerFrame = 2048, RefuseBackoffFrames = 600;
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
    /// <summary>A baseline page is evicted only once every rect on it is this far past <c>lightmap.window</c>:
    /// the hysteresis that keeps a page at the window's edge from baking and evicting as the player paces.</summary>
    private const float WindowMargin = 1.25f;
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

    /// <summary>How far past its reach a rect is, 1 = at the edge: a fine rect against the next tier's radius, or for what the
    /// player stands <paramref name="close"/> to against that of the finest, whatever density it has;
    /// a baseline one against the window and its margin (0 with no window: never past it).</summary>
    private static float PastReach(in Rect r, Vector3 p, bool close)
        => r.Tier < Baseline ? (r.C - p).Length() / Radius(close ? 1 : r.Tier + 1)
         : _win.On ? MathF.Max((r.C - p).Length() - r.R, 0f) / (Lightmap.Window.V * WindowMargin) : 0f;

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
    /// tier -- a new rect (cache hit or bake) while the baseline record stays live. Round-robin over the rects
    /// while nothing is pending, so one wave of fine rects lands before the next is asked, and never inside a
    /// refusal's back-off: one of the detail farther off leaves what the player walks up to its turn. The loading hold is for the
    /// baseline, and the player may not be placed yet: under it only while the
    /// load's wait keeps the picture up for something else (<see cref="LoadProgress.WaitStep"/>).</summary>
    private static void RefineSweep()
    {
        if (Hold && !_hold.Wait.Stays || Baseline == 0 || _rectN == 0 || _pending > 0 || SetHash == 0 || PoolFull) return;
        Vector3 p = AlloyRenderer.PlayerPos;
        float reach = Radius(_frame < _refineAt ? 0 : Baseline - 1);
        for (int k = 0; k < RefinePerFrame; k++)
        {
            int ri = _refineCursor; if (++_refineCursor >= _rectN) _refineCursor = 0;
            ref Rect r = ref _rects[ri];
            if (r.State != RState.Landed || r.Tier == 0 || (r.C - p).LengthSquared() > reach * reach) continue;
            var o = _owners[ri];
            if (o == null || o.Count == 0) continue;
            int want = DesiredTier((r.C - p).Length());
            if (want >= r.Tier) continue;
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
            TouchEnrolEpoch();
        }
    }

    /// <summary>Drop the page farthest past its reach (<see cref="PastReach"/> of its nearest rect) -- a fine page
    /// past <paramref name="margin"/>, a baseline page past the window's margin whatever is asked -- and re-open
    /// it. Detail that no surface reads any more (<see cref="Unread"/>) holds its page only against what is farther off: a
    /// surface may show it still, until its finer light is in. A fine page's readers take their baseline rect at once (landed, keyed, its page space kept), or
    /// re-enrol; a baseline page's are outside the window and read the live loop. -1 = nothing to drop.</summary>
    private static int EvictPage(float margin, bool close = false)
    {
        Vector3 p = _win.On ? _win.C : AlloyRenderer.PlayerPos;
        float* score = stackalloc float[MaxPages];
        for (int i = 0; i < MaxPages; i++) score[i] = cxrs_lm_packer_page_class(_packer, i) != 0 && i != _bakePage ? float.MaxValue : -1f;
        for (int ri = 0; ri < _rectN; ri++)
        {
            ref Rect r = ref _rects[ri];
            if (r.Page < 0 || r.State == RState.PastCap || score[r.Page] < 0f) continue;
            float rel = PastReach(r, p, close);
            if (r.Tier < Baseline && Unread(r)) rel = MathF.Max(rel, Unwanted);
            if (rel < score[r.Page]) score[r.Page] = rel;
        }
        int best = -1; float bs = 0f;
        for (int i = 0; i < MaxPages; i++)
            if (score[i] >= (cxrs_lm_packer_page_class(_packer, i) == ClassBase ? MathF.Max(margin, 1f) : margin) && (best < 0 || score[i] > bs)) { bs = score[i]; best = i; }
        if (best < 0) return -1;
        int n = ClearPage(best);
        _evicted += n;
        if (_logLeft > 0) _log?.Info($"LightmapBake: page {best} evicted -- {n} rects, {(bs < float.MaxValue ? $"{bs:F1}x past their reach" : "none of them read")}");
        return best;
    }

    /// <summary>No surface reads <paramref name="r"/>: detail that is no one's now, or a baseline rect that is no one's fallback
    /// either. One off the area's plan may still be claimed until the area is shown.</summary>
    private static bool Unread(in Rect r)
        => r.Slot < 0 && (Shown || !r.Adopted || r.Claimed) && (r.Tier < Baseline || !r.Refined);

    /// <summary>Re-opens every page none of whose rects a surface reads any more. A re-key of the whole area leaves the old
    /// light on all of them, and the new light would ask for as many pages again.</summary>
    private static void DropUnreadPages()
    {
        uint read = _bakePage >= 0 ? 1u << _bakePage : 0u;
        for (int ri = 0; ri < _rectN; ri++)
        {
            ref Rect r = ref _rects[ri];
            if (r.Page >= 0 && r.State != RState.PastCap && !Unread(r)) read |= 1u << r.Page;
        }
        int pages = 0, n = 0;
        for (int i = 0; i < MaxPages; i++)
            if (cxrs_lm_packer_page_class(_packer, i) != 0 && (read & (1u << i)) == 0) { n += ClearPage(i); pages++; }
        if (pages > 0 && _logLeft > 0) _log?.Info($"LightmapBake: {pages} page(s) of the light before are free again -- {n} rects");
    }

    /// <summary>The finest light that is in for the surfaces of <paramref name="r"/>, coarser than its own; -1 = none.</summary>
    private static int InFor(in Rect r)
    {
        for (int h = r.Halved + 1; h <= Baseline + Math.Max(_areaHalve, MostHalved); h++)
            if (_byKey.TryGetValue(Halve(r.Key0, h), out int ri) && _rects[ri].State == RState.Landed) return ri;
        return -1;
    }

    /// <summary>Forget the rects of <paramref name="page"/> and open it for new ones: how many there were. No record names it
    /// after: a surface whose newer rect has not landed yet was still showing what it had here.</summary>
    private static int ClearPage(int page)
    {
        int n = 0;
        for (int ri = 0; ri < _rectN; ri++)
        {
            ref Rect r = ref _rects[ri];
            if (r.Page != page || r.State == RState.PastCap) continue;
            if (r.State != RState.Landed) _pending--;
            _placedArea -= Area(r); r.Page = -1;
            var o = _owners[ri];
            if (o != null)
            {
                for (int k = 0; k < o.Count; k++)
                {
                    int i = o[k];
                    _slotRect[i] = -1;
                    if (AlloyRenderer.SlotPlacement(i, out int vao, out int item, out _)) Enrol(i, vao, item, Baseline);
                }
                o.Clear();
            }
            Kill(ri); n++;
        }
        for (int i = 0; i < _slotRect.Length; i++)
        {
            if (RecordOf(i)[0] != page) continue;
            int had = _slotRect[i] >= 0 ? InFor(_rects[_slotRect[i]]) : -1;
            if (had >= 0) WriteRecord(i, had); else SetRecord(i, -1f, 0f, 0f, 0f, Pick.None);
        }
        TouchEnrolEpoch();
        // CX-102: the page's shelves re-open, so its texels are the next rect's -- a landing stashed off this
        // page would read someone else's pixels into its own keys' blob
        if (_defW > 0 && _defPage == page) { _uncached += _defRects.Count; _defW = 0; _defRects.Clear(); }
        // and the plan's unions on it describe texels the next tenants overwrite
        for (int u = _areaUnions.Count - 1; u >= 0; u--) if (_areaUnions[u].Page == page) _areaUnions.RemoveAt(u);
        for (int u = _areaSnapUnions.Count - 1; u >= 0; u--) if (_areaSnapUnions[u].Page == page) _areaSnapUnions.RemoveAt(u);
        cxrs_lm_packer_evict_page(_packer, page);
        return n;
    }

    /// <summary>The one re-key edge: the static-set fingerprint moved, or the density knob. Every seen slot
    /// forgets its rect and enrols again; a key that comes out the same keeps its rect, page and record, and one that
    /// changed its old record until the new rect lands. When that is more than a few of them, the area is lit in real
    /// time meanwhile (<see cref="ShowOver"/>) and the pages of the old light are free at once. The orphans a smaller
    /// re-key leaves are reclaimed by a <see cref="Repack"/> when the baseline finds no page.</summary>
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
            // new rect lands (the old rect sits where the new one does, inside the window, so no window eviction takes its page) -- clearing it flashed every
            // touched surface through the live loop, the "rebuild" of run 21 as the camera zoomed out
            if (_slotRect[i] != ri) changed++;
            else if (_byKey.TryGetValue(Halve(_rects[ri].Key0, Baseline + _areaHalve), out int own) && own != ri) _rects[own].Refined = true;   // its fallback still
        }
        bool whole = Shown && !Few(changed, seen);
        _log?.Info($"LightmapBake: re-keyed (static set {SetHash:x16}) -- {changed} of {seen} instances re-bake{(whole ? ", and the area is lit in real time until they have" : "")}");
        if (whole) ShowOver();
        if (!Shown) BaselineFirst();
        // still to be packed for the light before: whoever asked has asked anew
        _toPack.RemoveAll(static ri => { bool gone = _rects[ri].Slot < 0; if (gone) Kill(ri); return gone; });
        if (!Shown) DropUnreadPages();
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
        AskForDetail();
    }

    /// <summary>Forget every rect and the packing; the pool stays, cleared, so no gap a later readback files
    /// still holds a texel of the packing before.</summary>
    private static void Repack()
    {
        Array.Fill(_slotRect, -1);
        for (int i = 0; i < _rec.Length; i += RecFloats) if (_rec[i] >= 0f) { _rec[i] = -1f; _dirtyLo = 0; _dirtyHi = _slotRect.Length - 1; }
        _rectN = 0; _byKey.Clear(); _toPack.Clear(); _free.Clear(); _pending = 0; _placedArea = 0;
        cxrs_lm_packer_clear(_packer); _refineCursor = 0;
        AskForDetail();
        ShowOver();
        TouchEnrolEpoch();
        AbortBake();
        AreaSnapAbandon();   // the packing goes here: a plan waiting on one more readback is written as it stands
        if (_vkb.Layers > 0) _vkb.ClearDue = true;
        AbortReadback();
        if (_vkb.ReadQueued) { _uncached += _pendingRead.Count; _vkb.ReadQueued = false; }
        _pendingRead.Clear();
        _cache.Drain();
    }

    /// <summary>A different size is a different file: the halvings mixed into the key, none at zero.</summary>
    private static ulong Halve(ulong key0, int halved) => RustHost.P18PassLightLmHalveKey(key0, halved);
    /// <summary>Texel area a rect takes on a page: its cell.</summary>
    private static long Area(in Rect r) => (long)Cell(r.W) * Cell(r.H);

    /// <summary>Maximum milliseconds a settled <see cref="Pack"/> pass spends per frame outside the loading hold,
    /// so a dense arrival spreads smoothly across frames instead of hitching one.</summary>
    private const double PackBudgetMs = 2.0;

    /// <summary>How far past its reach (<see cref="PastReach"/>) a fine page is when none of its rects is to have its density any
    /// more, and a fifth over that, so that a step back does not ask for it again.</summary>
    private const float Unwanted = 0.6f;

    /// <summary>Evicts one page for a newcomer, a fine one only when it is <paramref name="least"/> past its reach, latching
    /// per-class failure so a full pool does not rescan every
    /// remaining rect in <see cref="_toPack"/>. What the player stands <paramref name="close"/> to takes the page of anything
    /// they do not. A failed baseline eviction covers fine rects too, because
    /// baseline eviction already inspects every page.</summary>
    internal static bool PackTryEvict(bool fine, bool close, float least, ref bool noEvictFine, ref bool noEvictBase)
    {
        if (fine)
        {
            if (noEvictFine) return false;
            if (EvictPage(least, close) >= 0) return true;
            noEvictFine = true;
            return false;
        }
        if (noEvictBase) return false;
        if (EvictPage(least) >= 0) return true;
        noEvictBase = true;
        noEvictFine = true;
        return false;
    }

    /// <summary>The detail of rect <paramref name="ri"/> finds no page: detail that the player stands <paramref name="near"/>, or
    /// farther off. Its surfaces keep the finest light that is in for them, and with none they ask for the baseline.</summary>
    private static void TurnAway(int ri, bool near)
    {
        if (near) (_fullPool.Until, _fullPool.At) = (_frame + RefuseBackoffFrames, AlloyRenderer.PlayerPos);
        else _refineAt = _frame + RefuseBackoffFrames;
        int had = InFor(_rects[ri]);
        _readers.Clear(); _readers.AddRange(_owners[ri]!);
        Drop(ri, queued: false);
        for (int k = 0; k < _readers.Count; k++)
        {
            int i = _readers[k];
            if (had >= 0) AttachSlot(i, had);
            else if (AlloyRenderer.SlotPlacement(i, out int vao, out int item, out _)) Enrol(i, vao, item, Baseline);
        }
    }

    /// <summary>The halvings of its density that a rect of the baseline takes rather than no bake, the area's among them.</summary>
    private const int MostHalved = 2;

    /// <summary>Whether <paramref name="elapsedTicks"/> at <paramref name="frequency"/> has reached
    /// <see cref="PackBudgetMs"/> while not in the loading hold.</summary>
    internal static bool PackOverBudget(long elapsedTicks, long frequency, bool hold)
        => RustHost.P18PassLightLmPackOverBudget(elapsedTicks, frequency, hold);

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

    /// <summary>Shelf-pack the new rects (<see cref="SortToPack"/>), once no newcomer has arrived for the settle window: an
    /// enrolment drains over many frames, and a shelf opened per frame's trickle packed an area's 3.7 pages of rects
    /// into 8.</summary>
    private static void Pack()
    {
        // CX-102: a union uploads as ONE rectangle -- the bbox of the plan's rects on that page -- and Place
        // continues the plan's own shelves, so a newcomer can land inside a bbox that has not gone up yet and
        // be blanked by it (and, with a stash, read back blank under its key). A plan can hold 1152 MiB of
        // unions at 256 MiB a frame, which is five frames against a settle window of four. Nothing is placed
        // until every union is in; adopting needs _rectN == 0, so no OTHER rect can be inside one.
        if (!AreaUploadsIn) return;
        if (_toPack.Count == 0 || _frame - _newAt < (Hold ? HoldSettleFrames : SettleFrames)) return;
        // Under the hold, wait for charts still in flight (up to SettleFrames) so FitDensity sees the full
        // baseline demand at once instead of committing early and triggering a full Repack() on late arrivals.
        if (Hold && MeshChart.InFlight > 0 && _frame - _newAt < SettleFrames) return;
        if (!FitDensity()) return;
        SortToPack();
        bool keeps = KeepsLight;
        bool? helps = null;
        int placedN = 0;
        bool noEvictFine = false, noEvictBase = false;
        _probes.Pending.Clear();
        long t0 = Stopwatch.GetTimestamp();
        for (int k = 0; k < _toPack.Count; k++)
        {
            if ((k & 31) == 0 && k > 0 && PackOverBudget(Stopwatch.GetTimestamp() - t0, Stopwatch.Frequency, Hold))
            {
                if (placedN > 0 && !PackPagesUp()) return;
                FlushProbeBatch();
                StampPack(placedN);
                _toPack.RemoveRange(0, k);
                return;
            }
            int ri = _toPack[k];
            ref Rect r = ref _rects[ri];
            if (!Place(ref r))
            {
                bool fine = r.Tier < Baseline, near = fine && Close(r);
                if (PackTryEvict(fine, near, near || !fine && keeps ? Unwanted : fine ? 1f : 0f, ref noEvictFine, ref noEvictBase) && Place(ref r)) goto placed;
                if (fine) { TurnAway(ri, near); continue; }
                // the pages are full of re-key orphans (a shelf cannot free): repack everything from nothing
                // when that makes room, and else refuse. The slots re-enrol next frame and adopt their files from the cache.
                if (helps ??= !keeps && RepackHelps(Area(r))) { _probes.Pending.Clear(); Repack(); return; }
                // past the cap: half the density rather than no bake, down to a quarter (its own key: the file
                // is a different size). ponytail: the LAST rects packed halve, not the largest
                if (r.S > 0f && r.W > 4 && r.H > 4 && r.Halved - r.Tier < MostHalved)
                {
                    _byKey.Remove(r.Key);
                    r.Halved++; r.S *= 0.5f; r.W = (r.W + 1) / 2; r.H = (r.H + 1) / 2; r.Key = Halve(r.Key0, r.Halved);
                    _byKey[r.Key] = ri;
                    if (Place(ref r)) goto placed;
                }
                var pastOwners = _owners[ri];
                if (pastOwners != null) for (int m = 0; m < pastOwners.Count; m++) SetRecord(pastOwners[m], -1f, 0f, 0f, 0f, Pick.None);
                r.State = RState.PastCap; _pastCap++;
                continue;
            }
            placed:
            _placedArea += Area(r);
            r.State = RState.Probing; _pending++; placedN++;
            _probes.Pending.Add(new BakeCache.ProbeReq(ri, r.Key, r.W, r.H));
        }
        if (placedN > 0 && !PackPagesUp()) return;
        FlushProbeBatch();
        StampPack(placedN);
        _toPack.Clear();
    }

    /// <summary>The pages the packed rects sit on are resident, or wait for room: a rect past the resident ones stays
    /// queued until its page is (<see cref="BeginPage"/>). False = the bake stood down, and nothing packed is probed.</summary>
    private static bool PackPagesUp()
    {
        if (VkEnsurePages(PagesUsed, exact: false) || _vkb.PoolWaits) return true;
        _probes.Pending.Clear();
        _toPack.Clear();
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

    /// <summary>Texel area the baseline has on the pages.</summary>
    private static long BasePlaced()
    {
        long d = 0;
        for (int ri = 0; ri < _rectN; ri++) if (_rects[ri].Page >= 0 && _rects[ri].Tier >= Baseline) d += Area(_rects[ri]);
        return d;
    }

    /// <summary>Does a <see cref="Repack"/> make room for <paramref name="need"/> texels of the baseline? It takes the rects off
    /// the pages that no surface reads, now or as its fallback, and those of surfaces the window has left behind. An area that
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
    /// it fits (to <see cref="MaxAreaHalve"/>). The baseline alone counts, what is placed of it and what asks: the detail
    /// gives way to it, evicts or drops. Nothing placed yet = the
    /// newcomers shrink in place; else everything repacks at the new size. False = this Pack is over.</summary>
    private static bool FitDensity()
    {
        long cap = PoolTexels, demand = BaseDemand();
        if (demand == 0 || _placedArea + demand <= cap) return true;
        // the pages the player has walked away from make room before anyone's density drops; an evicted fine
        // page's readers may mint baseline rects, so the demand is summed again after each
        long placed = BasePlaced();
        while (placed + demand > cap && EvictPage(1f) >= 0) (demand, placed) = (BaseDemand(), BasePlaced());
        if (placed + demand <= cap || KeepsLight) return true;
        // the pages hold the last area's orphans (an in-module area change is no world edge, so nothing
        // rewound them): repack the live rects before shrinking anyone's texels, if that is room enough
        if (RepackHelps(placed + demand - cap)) { Repack(); return false; }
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

    private static bool Place(ref Rect r)
    {
        byte cls = r.Tier < Baseline ? ClassFine : ClassBase;
        PlaceOutcome res;
        cxrs_lm_packer_place(_packer, r.W, r.H, cls, PoolLimit, &res);
        if (res.Placed == 0) return false;
        r.Page = res.Page; r.X = res.X; r.Y = res.Y;
        return true;
    }

    /// <summary>Pure: the side of a rect's cell -- the rect and a gutter each side, rounded up to whole
    /// blocks, so no compressed block of a page ever holds two rects.</summary>
    internal static int Cell(int n) => cxrs_lm_cell(n);

    /// <summary>A rect's cell on its page: block-aligned, the rect <see cref="Gutter"/> texels in.</summary>
    private static void CellOf(in Rect r, out int x, out int y, out int w, out int h)
    {
        x = r.X - Gutter; y = r.Y - Gutter; w = Cell(r.W); h = Cell(r.H);
    }
}
