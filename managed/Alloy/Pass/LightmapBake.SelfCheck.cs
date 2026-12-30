using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Numerics;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>Headless checks of the packer and the bake key: rects stay apart and inside the page, the tiers double
/// out to the baseline, and a key moves with the placement, the density and a touching light and with nothing
/// else.</summary>
internal static unsafe partial class LightmapBake
{
    /// <summary>Headless: the packer keeps rects apart by the gutter and inside the page, refuses past the
    /// cap, and the bake key moves with what it must (placement, density, a touching light) and only that.
    /// The tiers double out to the baseline, the two classes never share a page, an evicted fine page is the
    /// next fine rect's, and a re-halved key is the key a fresh enrol computes.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        check.Expect(ChartBufDecl.Contains($"binding = {BindChart})") && ChartBufDecl.Contains($"binding = {UnitA})") && ChartBufDecl.Contains($"binding = {UnitB})")
                     && ChartBufDecl.Contains($"binding = {UnitC})"),
          "the GLSL bindings drifted from BindChart/UnitA/UnitB/UnitC");
        check.Expect(ChartBufDecl.Contains($"CX_LM_PAGE = {PageSize}.0") && BakeVs.Contains($"CX_LM_PAGE = {PageSize}.0") && BakeGs.Contains($"CX_LM_PAGE = {PageSize}.0"), "the GLSL page size drifted from PageSize");
        check.Expect(BakeFs.Contains("CxPointLight(") && BakeFs.Contains("CxPointDiffuse(") && BakeFs.Contains("CxLocalShadow("),
          "the bake stage does not run the lit stage's own per-light body");
        check.Expect(SlotPrograms.Gl(ProgEffect.LightmapBake, null, embeddedOnly: true).Cs.Contains($"#define uBakeDepth (float(uSsaoOn) / {BakeDepthSteps}.0)"),
          "the bake's pushed depth step drifted from BakeDepthSteps");
        // CX-54 step 0: the key sample must be the area's lowest key whatever order the rects arrive in
        check.Expect(KeySampleBeats(false, 0ul, ulong.MaxValue), "the first rect offered is not taken as the sample");
        check.Expect(KeySampleBeats(true, 9ul, 8ul) && !KeySampleBeats(true, 8ul, 9ul) && !KeySampleBeats(true, 8ul, 8ul),
          "the key sample is not the lowest key of the area, so two runs can sample different rects");
        // the packer, on a scratch page state
        int layers = Layers;
        long placedWas = _placedArea;
        WindowState winWas = _win;
        _win = new WindowState();
        NativePacker packerWas = SnapshotPacker();
        Layers = 1; cxrs_lm_packer_clear(_packer);
        var a = new Rect { W = 100, H = 50 }; var b = new Rect { W = 100, H = 40 }; var c = new Rect { W = 4000, H = 60 };
        // oracle: hand-worked cells -- a side plus two gutters of 2, up to a multiple of 4
        check.Expect(Cell(1) == 8 && Cell(4) == 8 && Cell(5) == 12 && Cell(100) == 104 && Cell(50) == 56, "a cell is the rect and its gutters in whole blocks");
        check.Expect(Place(ref a) && Place(ref b), "two rects fit an empty page");
        check.Expect(a.Page == 0 && b.Page == 0 && a.X == 2 && a.Y == 2 && b.X == 106 && b.Y == 2, $"the second rect sits one cell past the first, on the first shelf (a {a.X},{a.Y} b {b.X},{b.Y})");
        check.Expect(Place(ref c) && c.X == 2 && c.Y == 58, $"a rect too wide for the shelf opens a new shelf one cell below (c {c.X},{c.Y})");
        var big = new Rect { W = 4000, H = 4000 };
        check.Expect(!Place(ref big), "a rect past the last page under the cap is refused, not placed");
        float near = Lightmap.Near.V;
        check.Expect(DesiredTier(0f) == 0 && DesiredTier(near * 100f) == Baseline && (Baseline < 1 || DesiredTier(near * 1.5f) == 1), "the tier doubles out from lightmap.near to the baseline");
        if (Baseline > 0 && _rectN == 0)
        {
            Layers = 2; cxrs_lm_packer_clear(_packer);
            int rb = NewRect(), rf = NewRect();
            _rects[rb] = new Rect { Key = 1, W = 100, H = 50, Tier = Baseline, Page = -1 }; _rects[rf] = new Rect { Key = 2, W = 100, H = 50, Tier = 0, Page = -1, C = new Vector3(near * 1.5f, 0f, 0f) };
            _byKey[1] = rb; _byKey[2] = rf;
            check.Expect(Place(ref _rects[rb]) && Place(ref _rects[rf]) && _rects[rb].Page != _rects[rf].Page, "a baseline rect and a fine rect open pages of their own");
            _rects[rf].State = RState.Landed;
            var fill = new Rect { W = 4000, H = 4080, Tier = 0 };
            check.Expect(!Place(ref fill), "a fine rect past the cap is refused before eviction");
            int fp = _rects[rf].Page;
            check.Expect(EvictPage(1f) < 0, "a page inside the next tier's radius is never evicted (the hysteresis)");
            _rects[rf].C = new Vector3(near * 8f, 0f, 0f);
            check.Expect(EvictPage(1f) == fp && Place(ref fill) && fill.Page == fp, "the fine page past its tier is evicted and re-opened for the next fine rect");
            check.Expect(_rects[rf].State == RState.PastCap && !_byKey.ContainsKey(2) && _free.Count == 1, "the evicted rect is dead, unkeyed and its entry free for reuse");
            check.Expect(Halve(Halve(7, 0), 2) == Halve(7, 2) && Halve(7, 2) != Halve(7, 3) && Halve(7, 0) == 7, "a re-halved key is the key a fresh enrol computes");
            _rectN = 0; _byKey.Clear(); _free.Clear(); cxrs_lm_packer_clear(_packer);
        }
        // the camera window. Oracle: hand-worked distances
        check.Expect(InWindow(new Vector3(100f, 0f, 0f), 0f, Vector3.Zero, 100f) && !InWindow(new Vector3(100.5f, 0f, 0f), 0f, Vector3.Zero, 100f)
                     && InWindow(new Vector3(0f, 105f, 0f), 5f, Vector3.Zero, 100f), "a rect is in the window when its sphere reaches the radius");
        check.Expect(RectDensity(8, false, true) == 4 && RectDensity(2, false, true) == 2 && RectDensity(8, true, true) == 8 && RectDensity(8, false, false) == 8,
                     "exterior ground bakes at 4 texels a metre at most; interiors and placeables at the knob");
        if (_rectN == 0)
        {
            float w = Lightmap.Window.V;
            var unionsWas = _areaUnions.ToArray();
            Layers = 2; cxrs_lm_packer_clear(_packer);
            int rb = NewRect();
            (_owners[rb] ??= new List<int>(2)).Clear();
            _rects[rb] = new Rect { Key = 3, W = 100, H = 50, Tier = Baseline, Page = -1, State = RState.Landed, C = new Vector3(w * 1.3f, 0f, 0f), R = w * 0.1f };
            _byKey[3] = rb;
            check.Expect(Place(ref _rects[rb]) && _rects[rb].Page == 0, "a baseline rect opens the first page");
            check.Expect(EvictPage(0f) < 0, "with no window a baseline page is never evicted");
            _win = new WindowState { On = true, C = Vector3.Zero };
            check.Expect(EvictPage(0f) < 0, "a baseline page whose rect's sphere is inside the window's 1.25 margin is never evicted, even for a baseline newcomer");
            _rects[rb].R = 0f;
            check.Expect(EvictPage(0f) == 0 && _rects[rb].State == RState.PastCap && cxrs_lm_packer_page_class(_packer, 0) == 0 && cxrs_lm_packer_pack_page(_packer) == 0,
                         "a baseline page past the window's margin is evicted and re-opened");
            _rectN = 0; _byKey.Clear(); _free.Clear(); cxrs_lm_packer_clear(_packer);
            _areaUnions.Clear(); _areaUnions.AddRange(unionsWas);
        }
        if (Baseline > 0 && _rectN == 0)
        {
            var unionsWas = _areaUnions.ToArray();
            Layers = 2; cxrs_lm_packer_clear(_packer);
            _win = new WindowState { On = true, C = Vector3.Zero };
            int rb = NewRect(), rf = NewRect();
            (_owners[rb] ??= new List<int>(2)).Clear();
            (_owners[rf] ??= new List<int>(2)).Clear();
            _rects[rb] = new Rect { Key = 10, W = 4000, H = 4080, Tier = Baseline, Page = -1, State = RState.Landed, C = Vector3.Zero, R = Lightmap.Window.V * 2f };
            _rects[rf] = new Rect { Key = 11, W = 4000, H = 4080, Tier = 0, Page = -1, State = RState.Landed, C = new Vector3(near * 1.5f, 0f, 0f) };
            _byKey[10] = rb; _byKey[11] = rf;
            check.Expect(Place(ref _rects[rb]) && Place(ref _rects[rf]), "both classes fill the 2-page latch fixture");
            bool noFine = false, noBase = false;
            check.Expect(!PackTryEvict(true, ref noFine, ref noBase) && noFine && !noBase,
                         "a failed fine eviction latches fine-only refusal");
            _rects[rf].C = new Vector3(near * 8f, 0f, 0f);
            check.Expect(!PackTryEvict(true, ref noFine, ref noBase) && _rects[rf].State == RState.Landed,
                         "once fine eviction latches, subsequent fine rects do not re-scan or evict pages in the same Pack()");
            _rectN = 0; _byKey.Clear(); _free.Clear(); cxrs_lm_packer_clear(_packer);
            _areaUnions.Clear(); _areaUnions.AddRange(unionsWas);
        }
        if (_rectN == 0)
        {
            var unionsWas = _areaUnions.ToArray();
            var planWas2 = _areaPlan; var upWas2 = _areaUp;
            bool repackedWas = _repacked, holdWas2 = Hold;
            int pastCapWas = _pastCap, frameWas = _frame, newAtWas = _newAt, areaHalveWas = _areaHalve;
            Layers = 1; cxrs_lm_packer_clear(_packer);
            _areaPlan = null; _win = new WindowState { On = true, C = Vector3.Zero };
            Hold = false; _repacked = true; _areaHalve = 0;
            int rb = NewRect();
            (_owners[rb] ??= new List<int>(2)).Clear();
            _rects[rb] = new Rect { Key = 20, W = 4000, H = 4080, Tier = Baseline, Page = -1, State = RState.Landed, C = Vector3.Zero, R = Lightmap.Window.V * 2f };
            _byKey[20] = rb;
            bool placedFull = Place(ref _rects[rb]);
            bool noFine = false, noBase = false;
            check.Expect(placedFull && !PackTryEvict(false, ref noFine, ref noBase) && noBase && noFine,
                         "a failed baseline eviction latches both baseline and fine refusals");
            for (int m = 0; m < 4; m++)
            {
                int rm = NewRect();
                (_owners[rm] ??= new List<int>(2)).Clear();
                _rects[rm] = new Rect { Key = (ulong)(30 + m), W = 100, H = 100, Tier = Baseline, Page = -1, State = RState.Packing, S = 0f };
                _byKey[_rects[rm].Key] = rm;
                _toPack.Add(rm);
            }
            _newAt = 0; _frame = SettleFrames + 1;
            Pack();
            check.Expect(_toPack.Count == 0 && _rects[rb].State == RState.Landed && _pastCap == pastCapWas + 4,
                         "Pack on a full un-evictable page settles queued rects to PastCap without probing or evicting live baseline pages");
            long hz = Stopwatch.Frequency;
            check.Expect(!PackOverBudget(0, hz, false) && !PackOverBudget(hz / 1000, hz, false)
                         && PackOverBudget(hz * 3 / 1000, hz, false) && !PackOverBudget(hz * 3 / 1000, hz, true),
                         "Pack enforces the 2 ms frame budget outside the loading hold and ignores it during the hold");
            _rectN = 0; _byKey.Clear(); _free.Clear(); _toPack.Clear(); cxrs_lm_packer_clear(_packer);
            _areaPlan = planWas2; _areaUp = upWas2; _areaUnions.Clear(); _areaUnions.AddRange(unionsWas);
            _repacked = repackedWas; Hold = holdWas2; _pastCap = pastCapWas; _frame = frameWas; _newAt = newAtWas; _areaHalve = areaHalveWas;
        }
        _win = winWas; _placedArea = placedWas;
        Layers = layers; RestorePacker(packerWas);
        // the key
        int setN = _setN;
        if (_setPosR.Length < 1) { _setPosR = new Vector4[1]; _setCol = new Vector3[1]; }
        _setPosR[0] = new Vector4(0f, 0f, 0f, 10f); _setCol[0] = Vector3.One; _setN = 1;
        ulong k0 = BakeKey(1, Matrix4x4.Identity, new Vector3(5f, 0f, 0f), 1f, 8);
        check.Expect(k0 == BakeKey(1, Matrix4x4.Identity, new Vector3(5f, 0f, 0f), 1f, 8), "the key is deterministic");
        check.Expect(k0 != BakeKey(2, Matrix4x4.Identity, new Vector3(5f, 0f, 0f), 1f, 8), "a different chart is a different key");
        check.Expect(k0 != BakeKey(1, Matrix4x4.CreateTranslation(0.5f, 0f, 0f), new Vector3(5f, 0f, 0f), 1f, 8), "a moved placement is a different key");
        check.Expect(k0 == BakeKey(1, Matrix4x4.CreateTranslation(0.001f, 0f, 0f), new Vector3(5f, 0f, 0f), 1f, 8), "a millimetre of placement is the same key (1 cm quantum)");
        check.Expect(k0 != BakeKey(1, Matrix4x4.Identity, new Vector3(5f, 0f, 0f), 1f, 4), "the rect's own density is in the key");
        check.Expect(k0 != BakeKey(1, Matrix4x4.Identity, new Vector3(50f, 0f, 0f), 1f, 8), "out of the light's reach is a different key");
        _setCol[0] = new Vector3(0.5f, 1f, 1f);
        check.Expect(k0 != BakeKey(1, Matrix4x4.Identity, new Vector3(5f, 0f, 0f), 1f, 8), "a touching light's colour is in the key");
        _setN = setN;
        // CX-56: a surface's pick -- the strongest four touching lights, strongest first, ties on position and
        // never on the order the set lists them in
        Vector4[] savedP = _setPosR; Vector3[] savedC = _setCol; int savedN = _setN;
        _setPosR = [new(0f, 0f, 0f, 10f), new(4f, 0f, 0f, 10f), new(1f, 0f, 0f, 10f), new(3f, 0f, 0f, 10f), new(2f, 0f, 0f, 10f), new(50f, 0f, 0f, 10f)];
        _setCol = [Vector3.One, Vector3.One, Vector3.One, Vector3.One, Vector3.One, Vector3.One]; _setN = 6;
        Pick pk = PickOf(Vector3.Zero, 0.1f);
        check.Expect(pk.L0 == 0 && pk.L1 == 2 && pk.L2 == 4 && pk.L3 == 3 && pk.ChannelOf(1) == Channels && pk.ChannelOf(5) == Channels,
          "the pick is the four nearest touching lights, strongest first; the fifth and an out-of-reach light hold no channel");
        _setPosR = [new(2f, 0f, 0f, 10f), new(-2f, 0f, 0f, 10f)]; _setN = 2;
        Pick tie = PickOf(Vector3.Zero, 0.1f);
        _setPosR = [new(-2f, 0f, 0f, 10f), new(2f, 0f, 0f, 10f)];
        Pick tieRev = PickOf(Vector3.Zero, 0.1f);
        check.Expect(tie.L0 == 1 && tieRev.L0 == 0, "an equal-weight tie breaks on position, not on the set's order");
        _setPosR = savedP; _setCol = savedC; _setN = savedN;
        // CX-102: the frame accounting. Every phase has a name, and the worst-frame clause names the phase
        // that dominated -- a mis-sized table would name the wrong one, or throw inside the period line.
        check.Expect(PhName.Length == (int)Ph.Count, "the phase names drifted from the Ph enum, so the worst-frame clause names the wrong phase");
        check.Expect(Dominant([1L, 5L, 3L]) == 1 && Dominant([5L, 1L, 3L]) == 0 && Dominant([0L, 0L, 0L]) == 0,
          "the worst frame's phase is not its largest slice");
        // oracle: hand-placed slices -- 10 ms of steps under the hold, then 6 ms of adopt in play
        bool holdWas = Hold;
        PhaseReset();
        Hold = true; _phFrame[(int)Ph.Steps] = Stopwatch.Frequency / 100; PhaseFrameEnd();
        Hold = false; _phFrame[(int)Ph.Adopt] = Stopwatch.Frequency * 6 / 1000; PhaseFrameEnd();
        check.Expect(_worstHeld.Ph == (int)Ph.Steps && Math.Abs(_worstHeld.Ms - 10.0) < 0.01 && _worstHeld.Frames == 1
                     && _worstSeen.Ph == (int)Ph.Adopt && Math.Abs(_worstSeen.Ms - 6.0) < 0.01 && _worstSeen.Frames == 1,
          "a frame under the hold is booked as a visible hitch, or the other way round");
        Hold = holdWas; PhaseReset();
        check.Expect(Halves(100, 12, 107, 0) == 1 && Halves(0, 112, 107, 0) == 1 && Halves(0, 50, 107, 0) == 0 && Halves(0, 1L << 40, 107, 2) == 2,
                     "a 5% overflow halves the area once, not to the floor");
        // oracle: hand-worked -- 480 / 48 = 10; a 1 GiB card caps at 256 MiB = 5 pages; 1264 MiB free less the
        // 1024 reserve is 240 = 5 pages; 1260 free on an unknown card is 236 = 4; 40 MiB still holds one page, and so
        // does a full card (0 free); a bake that took 240 MiB of those 1264 has the same 5 pages as before it did
        check.Expect(PoolPages(480, 8192, -1, 0) == 10 && PoolPages(480, 1024, -1, 0) == 5 && PoolPages(480, 0, -1, 0) == 10
                     && PoolPages(480, 8192, 1264, 0) == 5 && PoolPages(480, 0, 1260, 0) == 4
                     && PoolPages(1536, 0, -1, 0) == 32 && PoolPages(9999, 0, -1, 0) == 32 && PoolPages(40, 0, -1, 0) == 1
                     && PoolPages(480, 8192, 0, 0) == 1 && PoolPages(480, 8192, 1024, 240) == 5,
          "the page pool is not lightmap.vram in 48 MiB pages under a quarter of the card and its free memory");
        // CX-102: the whole-page readback copies out of the open map in slices and stops at the total
        check.Expect(SliceEnd(0, 100, 30) == 30 && SliceEnd(90, 100, 30) == 100 && SliceEnd(100, 100, 30) == 100 && SliceEnd(0, 10, 30) == 10,
          "a readback slice runs past the bytes it has");
        // a host read of write-combined memory runs at an order of 1 MiB/ms, so the slice in MiB is its
        // milliseconds: keep it inside the floor the worst-frame clause counts against (the hold's is exempt --
        // the loading backdrop is what hides it)
        check.Expect(CopyPer(false) <= (long)WorstFloorMs << 20, "the readback's slice is big enough to BE the frame it is sliced to avoid");
        // CX-102: a stash and an open map both count as a readback in flight -- AreaSnapStep's cursor consumes a
        // page the moment it thinks one is idle, and consuming it drops that page's union for good
        int dw = _defW, dh = _defH, dx = _defX0, dy = _defY0, dp = _defPage, un = _uncached;
        var defWas = _defRects.ToArray();
        _defW = 0; _defRects.Clear();
        check.Expect(!_vkb.ReadQueued && ReadbackIdle, "nothing in flight is idle");
        var two = new List<int> { 0, 1 };
        StashReadback(3, 0, 0, 8, 8, two);
        check.Expect(!ReadbackIdle, "a landing stashed behind a draining copy still counts as a readback in flight");
        StashReadback(4, 0, 0, 8, 8, two);
        check.Expect(_uncached == un + 2 && _defPage == 4, "a stash replaced inside one window counts the rects it dropped and keeps the newer landing");
        AbortReadback();
        check.Expect(ReadbackIdle && _uncached == un + 4, "abandoning a readback drops the stash and counts its rects");
        // CX-102: and the pack may reuse a stashed rect's entry or its page space between the stash and the
        // issue (EvictPage Kills landed rects and re-opens the page), which would put the new tenant's key over
        // the old tenant's pixels in the blob the NEXT session adopts
        if (_rectN == 0)
        {
            int un2 = _uncached;
            int r0 = NewRect(), r1 = NewRect();
            _rects[r0] = new Rect { Page = 2, State = RState.Landed };
            _rects[r1] = new Rect { Page = 2, State = RState.Landed };
            _defPage = 2; _defW = 8; _defH = 8; _defRects.Clear(); _defRects.Add(r0); _defRects.Add(r1);
            check.Expect(StashValid() == 2 && _uncached == un2, "a stash whose rects all still hold their page is issued whole");
            _free.Clear(); _free.Push(r1);
            check.Expect(NewRect() != r1, "a rect entry a stashed landing still names was recycled under it");
            _rects[r1].State = RState.PastCap;
            check.Expect(StashValid() == 1 && _uncached == un2 + 1, "a stashed rect the pack killed stays in the blob");
            _rects[r0].Page = 3;
            check.Expect(StashValid() == 0 && _uncached == un2 + 2, "a stashed rect that moved page stays in the blob");
            _rectN = 0; _free.Clear();
        }
        _defW = dw; _defH = dh; _defX0 = dx; _defY0 = dy; _defPage = dp; _defRects.Clear(); _defRects.AddRange(defWas); _uncached = un;
        // Both arms of the pack's gate: off-device no plan is ever adopted, so the first one alone always
        // holds however the gate is spelled.
        var planWas = _areaPlan; var upWas = _areaUp;
        _areaPlan = null;
        check.Expect(AreaUploadsIn, "with no area plan adopted the pack must not be gated on one");
        _areaPlan = new LightmapAreaPlan(); _areaUp = new();
        check.Expect(!AreaUploadsIn, "...but with one adopted the pack waits for its upload");
        _areaUp.Done = true;
        check.Expect(AreaUploadsIn, "...and goes on once the upload is in");
        _areaPlan = planWas; _areaUp = upWas;
        // oracle: hand-worked -- 4 MiB / (4096 texels * 3 B) = 341 rows, down to whole blocks = 340, so a full
        // page is 12 bands of 340 and one of 16
        check.Expect(BandRows(4096, 4096, 0) == 340 && BandRows(4096, 4096, 4080) == 16 && BandRows(16, 16, 0) == 16,
                     "a union band is 4 MiB of whole block rows, clipped to the union");
        int bands = 0;
        for (int row = 0; row < 4096; row += BandRows(4096, 4096, row)) bands++;
        check.Expect(bands == 13, $"a full page went up in {bands} bands, not 13");
        // Shader hot-reload drops _vkLm programs while keeping BakeVkState.Built true (sampler/chart/pages survive):
        // VkEnsure must still re-verify lightmap programs before short-circuiting on Built, and VkLmBake/VkLmEncode
        // must return false rather than dereferencing null if called with dropped programs.
        BakeVkState vkbWas = _vkb;
        try
        {
            _vkb = new BakeVkState { Built = true };
            int readyCalls = 0;
            bool ensured = VkEnsure(() => { readyCalls++; return true; });
            check.Expect(ensured && readyCalls == 1,
                "VkEnsure must verify lightmap programs even when BakeVkState.Built is already true (shader hot-reload)");
            // the programs really dropped: a GPU golden earlier in the run may have built them, and the calls below pass no list
            AlloyRenderer.VkLmDroppedForCheck(() =>
            {
                RustAlloyLightmapView none = default;
                check.Expect(!AlloyRenderer.VkLmBake(null!, ref none, 0, default, default, 0, default, 0, 0, default),
                    "VkLmBake must return false rather than throw when bake programs are dropped");
                check.Expect(!AlloyRenderer.VkLmEncode(null!, ref none, 0, 0, 0, 0, 0, 0),
                    "VkLmEncode must return false rather than throw when encoder program is dropped");
            });
        }
        finally { _vkb = vkbWas; }
        // oracle: the Rust side's own sizes, which its tests hold to the hand-counted fields
        nuint[] here = [(nuint)sizeof(RustAlloyLightmapView), (nuint)sizeof(RustAlloyLightmapOut), (nuint)sizeof(RustAlloyLightmapDraw),
                        (nuint)sizeof(RustAlloyLightmapBakeFrame), (nuint)sizeof(RustAlloyLightmapEncodeFrame),
                        (nuint)sizeof(RustAlloyLightmapCell), (nuint)sizeof(RustAlloyLightmapLists)];
        for (byte w = 0; w < here.Length; w++)
            check.Expect(RustHost.cxrs_alloy_lightmap_abi_size(w) == here[w],
                         $"the lightmap mirror {w} is {here[w]} bytes here and {RustHost.cxrs_alloy_lightmap_abi_size(w)} in Rust");
        log.Info(check.Ok ? "LightmapBake.SelfCheck: passed" : "LightmapBake.SelfCheck: FAILED -- see above");
        return check.Ok;
    }
}
