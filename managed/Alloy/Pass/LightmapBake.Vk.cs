using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The bake on Vulkan: the same flow as GL's -- the cache, the pack, page-major and light-major steps, the
/// finish and the readback -- over Vulkan images, which <c>cx_alloy::lightmap</c> makes, holds and records into
/// (<see cref="BakeVkState.View"/> is its answer to every call). A light step's static cube is queued in the shadow bracket and
/// baked with the frame's own views, so the steps run one frame behind the queue that names them.</summary>
internal static unsafe partial class LightmapBake
{
    /// <summary>Light steps one Vulkan frame takes at most: the scratch cubes the shadow bracket bakes them into.
    /// Halved to 8 for non-hold incremental bakes, under <see cref="VramLadder.HalfScratch"/>, or on tight VRAM budgets.</summary>
    private const int VkCubes = 16;
    private const int VkCubesHalf = 8;
    /// <summary>Minimum free device-local VRAM headroom (MiB) required to allocate the full-width 4096-column hold
    /// scratch; below this headroom (or under <see cref="VramLadder.HalfScratch"/>), hold bakes use half-width scratch.</summary>
    private const long FullScratchHeadroomMib = 900;

    private static bool UseHalfScratch(VkBackend? vk)
    {
        if (VramLadder.HalfScratch || !Hold) return true;
        if (vk != null)
        {
            vk.DeviceLocalBytes(out long usage, out long budget, out _, out _);
            if (budget > 0 && ((budget - usage) >> 20) < FullScratchHeadroomMib)
                return true;
        }
        return false;
    }

    private static int ActiveCubes => UseHalfScratch(_vkb.Dev) ? VkCubesHalf : VkCubes;
    /// <summary>Encode bands per frame under the loading hold: one full page encodes in a single frame.</summary>
    private const int HoldEncodeBands = PageSize / EncodeRows;

    /// <summary>Frames outside load-hold with no bake, pending queue, or readback before scratch, bake cubes, and
    /// readback memory are released (~8-15 s of true idle so streaming props never thrash allocations).</summary>
    private const int ScratchIdleFrames = 900;

    /// <summary>Columns the half scratch holds: half the page and the gutters of the largest rect's cell, so every
    /// rect fits one band. Columns, not rows: a device pads an image's height to its tiles, its row pitch far less.</summary>
    internal const int HalfCols = PageSize / 2 + 4 * Block;

    private sealed class BakeVkState
    {
        public VkBackend? Dev;
        public bool Built, Failed, Live;
        /// <summary>Rust's pages, scratch, sampler and buffers on <see cref="Dev"/>, as its last call left them.</summary>
        public RustAlloyLightmapView View;
        /// <summary>The resident layers: <see cref="View"/>'s after each call, set by hand only by a self-check with no device.</summary>
        public int Layers, PoolLimit, PoolMib;
        /// <summary>Resident pool MiB snapshot taken across <see cref="Revoke"/> during an area edge so
        /// <see cref="VramLadder.AreaChanged"/> still accounts for deferred-free page memory.</summary>
        public long AreaEdgeHeldMib;
        /// <summary>The device frame the bake last destroyed pages, scratch or cubes in.</summary>
        public long LetGoFrame = -ReleaseFrames;
        /// <summary>The ladder's page cap the pool was sized under; -1 for none.</summary>
        public int PoolCap = -1;
        /// <summary>The page arrays' move-back count the pool last saw: a move starts their contents over.</summary>
        public int PoolMoves;
        /// <summary>The pages were re-packed from zero: plane C's layers clear at the next frame.</summary>
        public bool ClearDue;
        /// <summary>True on a frame whose command list recorded a clear of plane C, so host staging uploads defer by
        /// one frame instead of running ahead of the clear at submit head.</summary>
        public bool PagesClearFrame;
        public bool ChartFilled;
        /// <summary>The generation of the readback copy last queued, and whether one is in flight (fenced) or being
        /// copied out (draining).</summary>
        public int ReadGen;
        public bool ReadQueued, Draining;
        /// <summary>Every readback is refused: a golden's stand-in for a device with no room for its buffer.</summary>
        public bool ReadsRefused;
        /// <summary>The frames since anything last needed the scratch.</summary>
        public int ScratchIdle;
        /// <summary>The device bytes the last scratch made took, as the allocator counted them.</summary>
        public long ScratchTook;
        /// <summary>The page column the scratch's column 0 holds for the page open now, and whether a page waits for
        /// room for it.</summary>
        public int BandX;
        public bool Waits;
        /// <summary>While a page waits: the ladder's eased periods and the device frame its last try saw.</summary>
        public int WaitEased;
        public long WaitFrame;
        /// <summary>The page pool waits for room to grow and keeps the pages it has, with what its last try saw, as above.</summary>
        public bool PoolWaits;
        public int PoolWaitEased;
        public long PoolWaitFrame;
        /// <summary>The most pages there are, by count alone: a self-check's stand-in for the device; -1 = the device makes them.</summary>
        public int PagesForCheck = -1;
        /// <summary>The rects that a frame of <see cref="Pack"/> goes through, by count alone: a self-check's stand-in for the clock;
        /// 0 = <see cref="PackBudgetMs"/>.</summary>
        public int PackForCheck;
        /// <summary>The light steps the shadow bracket queued cubes for: page, first light, static set, and each
        /// step's light index into the set.</summary>
        public readonly int[] QLight = new int[VkCubes];
        public int QN, QPage = -1, QFrom, CubeSize;
        public ulong QSet;
        /// <summary>This frame's list while <see cref="VkRun"/> records.</summary>
        public CommandList? Cl;
        /// <summary>A step's draws and a finish's cells, the first <see cref="DrawN"/> and <see cref="CellN"/> live;
        /// grown only past their high water.</summary>
        public RustAlloyLightmapDraw[] Draws = new RustAlloyLightmapDraw[64];
        public RustAlloyLightmapCell[] Cells = new RustAlloyLightmapCell[16];
        public int DrawN, CellN;
        /// <summary>The scratch's columns, 0 with none (a self-check with no device sets them by hand).</summary>
        public int Cols
        {
            get => View.Cols;
            set => View.Cols = value;
        }
        /// <summary>The bake's scratch planes and blocks exist.</summary>
        public bool Scratched => View.Cols != 0;
    }

    private static BakeVkState _vkb = new();

    /// <summary>Resident page layers on the backend that bakes them.</summary>
    private static int Layers
    {
        get => _vkb.Layers;
        set { _vkb.Layers = value; _vkb.PoolLimit = value; }
    }

    /// <summary>Logical page ceiling for packing and area-cache adoption; resident <see cref="Layers"/> grows lazily up to this.</summary>
    private static int PoolLimit => _vkb.PoolLimit > 0 ? _vkb.PoolLimit : _vkb.Layers;

    /// <summary>Verus-verified target resident layer count for <paramref name="need"/> pages.</summary>
    internal static int PoolAllocLayers(int need, int held, int cap, bool exact)
        => need <= 0 || cap <= 0 ? 0 : (int)cxrs_lm_pool_alloc_layers((uint)need, (uint)Math.Max(held, 0), (uint)cap, exact ? (byte)1 : (byte)0);

    /// <summary>A readback's copy is queued and its submit not yet known done.</summary>
    private static bool Fenced => _vkb.ReadQueued;

    /// <summary>A finished readback is still being copied out, a slice a frame.</summary>
    private static bool Draining => _vkb.Draining;

    /// <summary>The record buffer the Vulkan lit and deferred stages read on <see cref="BindChart"/>; null before the
    /// first upload, and in the A/B's frames, whose GL half has no records to read.</summary>
    internal static BufferId VkChart => _vkb.ChartFilled ? _vkb.View.Chart : default;

    /// <summary><c>uLmPages</c> for a Vulkan lit bind: the resident layers when the lightmap reads this frame, else 0,
    /// which lights every surface in real time. An area not in yet (<see cref="Shown"/>) reads none, and neither do the
    /// A/B's frames, as GL's half does.</summary>
    internal static int VkLivePages
        => Enabled && !FrameInputs.Blind && Shown && _vkb.Layers > 0 && _vkb.ChartFilled ? _vkb.Layers : 0;

    /// <summary>The page array a lit stage's sampler <paramref name="name"/> reads, and its sampler; null for any other name.</summary>
    internal static ImageId VkPage(string name, out SamplerId sampler)
    {
        ref RustAlloyLightmapView v = ref _vkb.View;
        sampler = v.Clamp;
        return _vkb.Layers == 0 ? default : name switch { "uLmA" => v.PageA, "uLmB" => v.PageB, "uLmC" => v.PageC, _ => default };
    }

    /// <summary>From the shadow bracket, after its own views: queue the static cubes of the page's next light steps,
    /// baked with the frame's flush. Nothing when no page is open -- the colour frame opens one, and the next bracket
    /// queues its lights.</summary>
    internal static void VkQueueCubes()
    {
        BakeVkState q = _vkb;
        q.QN = 0;
        if (!Enabled || _bakePage < 0 || q.Layers == 0 || !q.Built || !CastersIn) return;
        int size = BakeCubeSize;
        int cubes = ActiveCubes;
        int steps = Math.Min(Hold ? HoldLightsPerFrame : BackgroundLightsPerFrame, cubes);
        for (int k = 0; k < steps && _bakeLight + k < _bakeLights.Count; k++)
        {
            int l = _bakeLights[_bakeLight + k];
            Vector4 pr = _setPosR[l];
            if (!CasterPass.VkBakeCube(k, cubes, size, new Vector3(pr.X, pr.Y, pr.Z), BakeNear, pr.W)) { _bakeSkips++; break; }
            q.QLight[k] = l;
            q.QN = k + 1;
        }
        q.QPage = _bakePage; q.QFrom = _bakeLight; q.QSet = SetHash; q.CubeSize = size;
    }

    /// <summary>The Vulkan frame's bake slot, after the shadow flush: <see cref="Run"/>'s work recorded into
    /// <paramref name="cl"/>.</summary>
    internal static void VkRun(VkBackend vk, CommandList cl, bool capturing, int frame)
    {
        if (_vkb.Dev != vk) _vkb = new BakeVkState { Dev = vk };
        BakeVkState st = _vkb;
        st.PagesClearFrame = false;
        RustAlloyLightmapOut o;
        fixed (RustAlloyLightmapView* v = &st.View) RustHost.cxrs_alloy_lightmap_frame(vk.Handle, v, &o);
        st.Layers = st.View.Layers;
        if (!Enabled) { AbortReadback(); return; }
        if (capturing) return;
        long a0 = AllocMark.TelemetryBytes();
        _vkb.Cl = cl;
        try
        {
            RunInner(frame);
            if (ScratchDone()) VkFreeScratch();
            // the pages leave this slot readable: a lit bind inside the colour pass cannot place their barrier
            BakeVkState s = _vkb;
            if (s.Layers > 0) cl.ReadImages([s.View.PageA, s.View.PageB, s.View.PageC]);
        }
        finally { _vkb.Cl = null; _allocRun += AllocMark.TelemetryBytes() - a0; }
    }

    /// <summary>Once a frame: nothing has needed the scratch for <see cref="ScratchIdleFrames"/>, or all that is left to
    /// bake waits for a page, and the scratch is room the page pool could grow into. Never in the frame that landed a
    /// page: its list, not yet submitted, names the scratch.</summary>
    private static bool ScratchDone()
    {
        BakeVkState s = _vkb;
        bool waits = WaitingRects > 0 && AllBaked && !_rekeyPending;
        bool bakes = !waits && (Hold || _bakePage >= 0 || _pending > 0 || _toPack.Count > 0 || _rekeyPending);
        if (bakes || s.ReadQueued || s.Draining)
        {
            s.ScratchIdle = 0;
            return false;
        }
        return ++s.ScratchIdle >= ScratchIdleFrames || waits && s.Scratched && s.ScratchIdle > 1;
    }

    /// <summary><see cref="VkLmReadyCheck"/>, made once: checking lightmap programs allocates no delegate.</summary>
    private static readonly Func<bool> VkLmReadyLive = VkLmReadyCheck;

    private static bool VkLmReadyCheck() => _vkb.Dev is VkBackend vk && _log != null && AlloyRenderer.VkLmReady(vk, _log);

    /// <summary>The sampler, the record buffer and the programs, once per device. Any refusal latches the bake
    /// off for the session with its reason; a cached bake is not read either, the pool being part of the build.</summary>
    private static bool VkEnsure() => VkEnsure(VkLmReadyLive);

    private static bool VkEnsure(Func<bool> lmReady)
    {
        BakeVkState s = _vkb;
        if (_down.Failed || s.Failed) return false;
        // Check programs before s.Built: shader hot-reload (e.g. module/content switch) drops _vkLm programs
        // while keeping the bake's sampler, chart buffer, and resident page arrays alive.
        if (!lmReady()) { s.Failed = true; return _down.Fail(_log, "the Vulkan bake or encoder program was refused", "every surface keeps the real-time loop"); }
        if (s.Built) return true;
        if (s.Dev is not VkBackend vk) return false;
        long chart = (long)_rec.Length * 4;
        RustAlloyLightmapOut o;
        byte st;
        int ev = 0;
        bool last = false;
        fixed (RustAlloyLightmapView* v = &s.View)
            do st = RustHost.cxrs_alloy_lightmap_ensure(vk.Handle, chart, last ? (byte)1 : (byte)0, v, &o);
            while (st == RustHost.PassNeedRoom && vk.MakeRoom(chart, ref ev, ref last));
        if (st != RustHost.PassReady)
        {
            s.Failed = true;
            return _down.Fail(_log, "the Vulkan record buffer could not be allocated (out of video memory?)", "every surface keeps the real-time loop");
        }
        s.Built = true;
        _log?.Info($"LightmapBake: armed on Vulkan -- page pool up to lightmap.vram {Lightmap.Vram.V} MiB, {VkCubes} scratch cubes, "
                 + $"{Math.Min(Hold ? HoldLightsPerFrame : BackgroundLightsPerFrame, VkCubes)} light steps per frame");
        return true;
    }

    /// <summary>The face size the bake renders its static cubes at: the one <c>shadow.cubesize</c> names, lowered or not.</summary>
    internal static int BakeCubeSize => Math.Max(VramLadder.CubeNamed, 64);

    /// <summary>The ladder's scratch rung: the scratch goes now if no page is open and no readback is in flight.</summary>
    internal static void FreeIdleScratch() => VkFreeScratch();

    /// <summary>A page is waiting for room for its scratch, and the area draws with the lightmaps it has.</summary>
    internal static bool ScratchWaits => _vkb.Waits;

    /// <summary>A page is opening: the scratch planes and block images at <see cref="HalfCols"/> columns when
    /// <see cref="VramLadder.HalfScratch"/> is set, else <see cref="PageSize"/>, made if the last ones were let go
    /// or were another size. No room for them: the page waits, nothing stands down, and it tries again after a
    /// period not past 90%, or a move-back period on.</summary>
    private static bool VkScratch()
    {
        BakeVkState s = _vkb;
        s.ScratchIdle = 0;
        int cols = UseHalfScratch(s.Dev) ? HalfCols : PageSize;
        if (s.Scratched && s.Cols != cols) VkFreeScratch();
        if (s.Scratched) return true;
        VkBackend vk = s.Dev!;
        if (s.Waits && VramLadder.Eased == s.WaitEased && vk.Frame < s.WaitFrame + VkBackend.MoveBackPeriod) return false;
        long before = vk.Allocations.Bytes, bytes = ScratchBytes(cols);
        RustAlloyLightmapOut o;
        byte st;
        int ev = 0;
        bool last = false;
        fixed (RustAlloyLightmapView* v = &s.View)
            do st = RustHost.cxrs_alloy_lightmap_scratch(vk.Handle, cols, last ? (byte)1 : (byte)0, v, &o);
            while (st == RustHost.PassNeedRoom && vk.MakeRoom(bytes, ref ev, ref last));
        if (st == RustHost.PassReady)
        {
            s.ScratchTook = vk.Allocations.Bytes - before;
            if (s.Waits) _log?.Always($"LightmapBake: {ScratchRoomTag} -- the waiting bake goes on with its {cols}-column scratch");
            s.Waits = false;
            return true;
        }
        // Rust made none of it; the room flag is its first refusal's
        if (o.Room != 0)
        {
            if (!s.Waits) _log?.Always($"LightmapBake: {ScratchWaitTag} -- no room for the bake's {ScratchBytes(cols) >> 20} MiB scratch; "
                                     + "the area draws with the lightmaps it has until the budget holds it");
            s.Waits = true; s.WaitEased = VramLadder.Eased; s.WaitFrame = vk.Frame;
            return false;
        }
        s.Failed = true;
        return _down.Fail(_log, "the Vulkan scratch pages or blocks could not be allocated (out of video memory?)", "every surface keeps the real-time loop");
    }

    /// <summary>The marker of the line that says a page waits for room for the bake's scratch.</summary>
    internal const string ScratchWaitTag = "[vram] bake waits";

    /// <summary>The marker of the line that says a waiting page found room and goes on.</summary>
    internal const string ScratchRoomTag = "[vram] bake goes on";

    /// <summary>The markers of the lines that say the page pool waits for room to grow, and that it found it.</summary>
    internal const string PoolWaitTag = "[vram] page pool waits", PoolRoomTag = "[vram] page pool goes on";

    /// <summary>Bytes the scratch of <paramref name="cols"/> holds: three RGBA16F planes, a D16 depth and two RGBA32UI block images.</summary>
    private static long ScratchBytes(int cols) => (long)cols * PageSize * (3 * 8 + 2) + 2L * (cols / Block) * (PageSize / Block) * 16;

    /// <summary>What only a bake uses goes back: the scratch, the bake's cubes and the readback buffer. A page in
    /// progress or a readback in flight keeps them.</summary>
    private static void VkFreeScratch()
    {
        BakeVkState s = _vkb;
        if (s.Dev == null || _bakePage >= 0 || s.ReadQueued || s.Draining) return;
        s.ScratchIdle = 0;
        bool had = s.Scratched;
        RustAlloyLightmapOut o;
        fixed (RustAlloyLightmapView* v = &s.View) RustHost.cxrs_alloy_lightmap_free_scratch(s.Dev.Handle, v, &o);
        if (!had) return;
        CasterPass.VkDropBakeCubes();
        s.LetGoFrame = s.Dev.Frame;
        _log?.Info("LightmapBake: the bake's scratch, cubes and readback buffer freed until the next bake");
    }

    /// <summary>Pages the pool takes for <c>lightmap.vram</c> on the device as last probed, under the ladder's cap.</summary>
    internal static int PoolPagesNow() => VramLadder.PoolPages(Lightmap.Vram.V);

    /// <summary>MiB of video memory the bake holds now: its pages and, while it works, its scratch and its cubes.</summary>
    internal static long HeldMib
        => (long)_vkb.Layers * PageMiB + ((_vkb.Cols > 0 ? ScratchBytes(_vkb.Cols) : 0) + CasterPass.VkBakeCubeBytes >> 20);

    /// <summary>Frames after a destroy in which the device may still count the memory: the frames in flight that read it,
    /// with room to spare.</summary>
    private const int ReleaseFrames = 8;

    /// <summary>The device still counts memory the bake has let go, so its free figure does not match <see cref="HeldMib"/>.</summary>
    internal static bool LettingGo(VkBackend vk) => _vkb.Dev == vk && vk.Frame - _vkb.LetGoFrame < ReleaseFrames;

    /// <summary>MiB the resident page pool holds (preserving the pre-revoke figure across an area edge).</summary>
    internal static long PoolHeldMib => _areaEdge ? Math.Max((long)_vkb.Layers * PageMiB, _vkb.AreaEdgeHeldMib) : (long)_vkb.Layers * PageMiB;

    /// <summary>Updates the logical pool ceiling from <c>lightmap.vram</c>, <see cref="VramLadder.PoolCap"/> and the free
    /// memory, and handles device move-backs. Resident pages go only when the knob or the ladder's cap changed: less
    /// free memory stops the pool from growing and takes nothing back (<c>cx_core</c>'s <c>pool_limit</c>).
    /// Vulkan page arrays allocate lazily in <see cref="VkEnsurePages"/> when pages are first needed.</summary>
    private static bool VkPool()
    {
        BakeVkState s = _vkb;
        VkBackend vk = s.Dev!;
        if (!_areaEdge) s.AreaEdgeHeldMib = 0;
        if (s.Layers > 0)
        {
            int moves = VkPoolMoves(vk, s);
            if (moves != s.PoolMoves)
            {
                s.PoolMoves = moves;
                s.ClearDue = true;
                Revoke();
                _log?.Info("LightmapBake: the page pool moved back to device memory -- its pages reland from the disk cache");
            }
        }
        if ((s.Layers > 0 || PagesUsed > 0) && (s.PoolMib != Lightmap.Vram.V || s.PoolCap != VramLadder.PoolCap))
        {
            VkFreePages();
            Revoke();
        }
        s.PoolLimit = cxrs_lm_pool_limit(PoolPagesNow(), s.Layers, PagesUsed);
        s.PoolMib = Lightmap.Vram.V;
        s.PoolCap = VramLadder.PoolCap;
        VkClearPages();
        return true;
    }

    /// <summary>A pool that waits for room is to ask the device again.</summary>
    private static bool PoolAsksAgain
        => _vkb is not { PoolWaits: true, Dev: VkBackend vk } s || VramLadder.Eased != s.PoolWaitEased || vk.Frame >= s.PoolWaitFrame + VkBackend.MoveBackPeriod;

    /// <summary>Ensure resident Vulkan page arrays hold at least <paramref name="need"/> layers (clamped to
    /// <see cref="PoolLimit"/>), allocating lazily on first demand; Rust copies layers <c>0..oldLayers</c> over on
    /// step-2 growth and clears plane C's new ones. False when it could not: refused for room, the pool keeps its pages
    /// and is asked to grow again as <see cref="VkScratch"/> is.</summary>
    private static bool VkEnsurePages(int need, bool exact)
    {
        BakeVkState s = _vkb;
        if (need <= 0) return true;
        if (s.Dev is not VkBackend vk) return true;
        int cap = s.PoolLimit > 0 ? s.PoolLimit : PoolPagesNow();
        if (s.PoolLimit <= 0)
        {
            s.PoolLimit = cap;
            s.PoolMib = Lightmap.Vram.V;
            s.PoolCap = VramLadder.PoolCap;
        }
        int target = PoolAllocLayers(need, s.Layers, cap, exact);
        if (target <= 0) return false;
        if (target <= s.Layers) { VkClearPages(); return true; }
        if (!PoolAsksAgain) return false;
        if (s.PagesForCheck >= 0)
        {
            (s.PoolWaits, s.PoolWaitEased, s.PoolWaitFrame) = (target > s.PagesForCheck, VramLadder.Eased, vk.Frame);
            if (!s.PoolWaits) s.Layers = target;
            return !s.PoolWaits;
        }
        bool record = s.Cl != null, carry = record && !s.ClearDue && s.Layers > 0;
        long bytes = (long)target * PageMiB << 20;
        RustAlloyLightmapOut o;
        byte st;
        int ev = 0;
        bool last = false;
        fixed (RustAlloyLightmapView* v = &s.View)
            do st = RustHost.cxrs_alloy_lightmap_grow(vk.Handle, target, record ? (byte)1 : (byte)0, s.ClearDue ? (byte)1 : (byte)0,
                                                      last ? (byte)1 : (byte)0, v, &o);
            while (st == RustHost.PassNeedRoom && vk.MakeRoom(bytes, ref ev, ref last));
        if (st != RustHost.PassRecorded && st != RustHost.PassReady)
        {
            // a refused pool keeps the old one
            if (o.Room != 0)
            {
                if (!s.PoolWaits) _log?.Always($"LightmapBake: {PoolWaitTag} -- no room for a {target}-page pool ({target * PageMiB} MiB, {AlloyRenderer.VramFreeMib} MiB free); "
                                             + $"it stays at {s.Layers} page(s), and surfaces on none keep the real-time loop until the budget holds more");
                s.PoolWaits = true; s.PoolWaitEased = VramLadder.Eased; s.PoolWaitFrame = vk.Frame;
                return false;
            }
            _log?.Always($"LightmapBake: a {target}-page pool ({target * PageMiB} MiB) was refused by the Vulkan device ({AlloyRenderer.VramFreeMib} MiB free)");
            return _down.Fail(_log, "the page pool could not be allocated (out of video memory?)", "every surface keeps the real-time loop");
        }
        if (st == RustHost.PassRecorded) s.Cl!.AppendRust(o.Bytes);
        if (s.Layers > 0) s.LetGoFrame = vk.Frame;   // the smaller arrays
        s.Layers = s.View.Layers;
        if (s.PoolWaits) _log?.Always($"LightmapBake: {PoolRoomTag} -- the waiting page pool grows to {target} pages");
        s.PoolWaits = false;
        if (o.Cleared != 0) s.PagesClearFrame = true;
        s.ClearDue = o.Cleared == 0;
        // a carry-over the list could not take lost the old layers: the next pool check revokes and relands them
        s.PoolMoves = carry && o.Kept == 0 ? -1 : VkPoolMoves(vk, s);
        _log?.Info($"LightmapBake: page pool {o.Kept} -> {target}/{cap} x {PageMiB} MiB = {target * PageMiB} MiB resident on Vulkan ({(exact ? "exact" : "lazy")}, lightmap.vram {Lightmap.Vram.V})");
        return true;
    }

    /// <summary><paramref name="s"/>'s view and resident layers read back from Rust, which holds one bake state per
    /// device: a state made fresh or put back over a device (a self-check's) starts from what Rust holds there.</summary>
    private static void VkSync(BakeVkState s)
    {
        if (s.Dev == null) return;
        RustAlloyLightmapOut o;
        // growing to no layers changes nothing and writes the view back
        fixed (RustAlloyLightmapView* v = &s.View) RustHost.cxrs_alloy_lightmap_grow(s.Dev.Handle, 0, 0, 0, 0, v, &o);
        s.Layers = s.View.Layers;
    }

    /// <summary>The device moves of the three page arrays, which a pool check compares against the last one.</summary>
    private static int VkPoolMoves(VkBackend vk, BakeVkState s)
        => vk.MovesOf(s.View.PageA) + vk.MovesOf(s.View.PageB) + vk.MovesOf(s.View.PageC);

    /// <summary>Plane C's layers to no mover share, once the pages are re-packed. ponytail: A and B are not zeroed --
    /// no record points outside a landed cell and every cell is encoded whole, so only a readback's gaps see them.</summary>
    private static void VkClearPages()
    {
        BakeVkState s = _vkb;
        if (!s.ClearDue || s.Cl == null || s.Layers <= 0 || s.Dev == null) return;
        RustAlloyLightmapOut o;
        byte st;
        fixed (RustAlloyLightmapView* v = &s.View) st = RustHost.cxrs_alloy_lightmap_clear(s.Dev.Handle, v, &o);
        if (st != RustHost.PassRecorded) return;
        s.Cl.AppendRust(o.Bytes);
        s.ClearDue = false;
        s.PagesClearFrame = true;
    }

    private static void VkFreePages()
    {
        BakeVkState s = _vkb;
        if (s.Dev != null)
        {
            int had = s.View.Layers;
            RustAlloyLightmapOut o;
            fixed (RustAlloyLightmapView* v = &s.View)
                RustHost.cxrs_alloy_lightmap_free_pages(s.Dev.Handle, s.Cl != null ? (byte)1 : (byte)0, v, &o);
            if (had > 0)
            {
                s.LetGoFrame = s.Dev.Frame;
                _log?.Info($"LightmapBake: {had} Vulkan pages freed ({had * PageMiB} MiB)");
            }
        }
        s.Layers = 0; s.ClearDue = false; s.PoolWaits = false;
    }

    /// <summary>The cubes this frame's flush drew are those of the open page's next lights, with every caster in them. When not,
    /// they are queued again.</summary>
    private static bool CubesDrawn
        => _vkb is { QN: > 0 } q && q.QPage == _bakePage && q.QFrom == _bakeLight && q.QSet == SetHash
           && !CasterPass.VkBakeCubes.IsNull && CastersIn;

    /// <summary>The page's light steps whose cubes this frame's flush baked, then its finish bands, then the next
    /// page's coverage: <see cref="Step"/>'s loop with the cube already rendered.</summary>
    private static void VkSteps()
    {
        BakeVkState q = _vkb;
        int bands = Hold ? HoldEncodeBands : 1;
        if (_bakePage < 0) { if (!BeginPage()) return; }
        else if (CubesDrawn)
            for (int k = 0; k < q.QN && _bakeLight < _bakeLights.Count; k++)
            {
                if (!VkBakeLight(q.QLight[k], k)) break;
                _bakeLight++; _bakeSteps++;
            }
        q.QN = 0;
        for (int k = 0; k < bands && _bakePage >= 0 && _bakeLight >= _bakeLights.Count; k++)
            if (!FinishPage()) break;
    }

    /// <summary>The page's coverage on Vulkan: the scratch planes cleared and every rect drawn at coverage. False when
    /// the uniform arena or Rust refused it, and the page reopens next frame.</summary>
    private static bool VkCoverage()
    {
        BakeVkState s = _vkb;
        s.DrawN = 0;
        for (int k = 0; k < _bakeRects.Count; k++) VkDraw(_bakeRects[k], Channels);
        return AlloyRenderer.VkLmBake(s.Cl!, ref s.View, 0, default, default, 0, default, s.CubeSize, s.BandX, s.Draws.AsSpan(0, s.DrawN));
    }

    /// <summary>Light <paramref name="l"/> over the page against slot <paramref name="cube"/> of the bake's cubes.</summary>
    private static bool VkBakeLight(int l, int cube)
    {
        BakeVkState s = _vkb;
        Vector4 pr = _setPosR[l];
        s.DrawN = 0;
        for (int k = 0; k < _bakeRects.Count; k++)
        {
            ref Rect r = ref _rects[_bakeRects[k]];
            if (Touches(l, r.C, r.R)) VkDraw(_bakeRects[k], _bakePicks[k].ChannelOf(l));
        }
        return AlloyRenderer.VkLmBake(s.Cl!, ref s.View, _bakeLight + 1, pr, _setCol[l], cube, CasterPass.VkBakeCubes, s.CubeSize,
                                      s.BandX, s.Draws.AsSpan(0, s.DrawN));
    }

    /// <summary><see cref="DrawRect"/>'s draw on Vulkan, appended to the state's draws.</summary>
    private static void VkDraw(int ri, int chan)
    {
        ref Rect r = ref _rects[ri];
        if (r.Slot < 0 || !MeshChart.Range(r.Vao, r.Item, 0, out int baseVertex, out nint off, out int count, out _)) return;
        int range = MeshChart.RangeOf(r.Vao, r.Item);
        if (range < 0) return;
        BakeVkState s = _vkb;
        if (s.DrawN == s.Draws.Length) Array.Resize(ref s.Draws, s.Draws.Length * 2);
        s.Draws[s.DrawN++] = new RustAlloyLightmapDraw
        {
            Slot = r.Slot, X = r.X, Y = r.Y, W = r.W, H = r.H, S = r.S, SoftWorld = 1f / (MeshChart.AtlasTexelsPerUnit * r.S), Chan = chan,
            Fmt = (int)Db.MeshArena.PubFormat(range), BaseVertex = baseVertex, FirstIndex = (int)(off / sizeof(ushort)), Count = count,
        };
    }

    /// <summary>One encode band of the finish on Vulkan, page block column <paramref name="bx"/> read from the scratch's
    /// own columns; false when the uniform arena or Rust refused it.</summary>
    private static bool VkEncode(int page, int bx, int by, int bw, int bh)
    {
        BakeVkState s = _vkb;
        return AlloyRenderer.VkLmEncode(s.Cl!, ref s.View, page, bx - s.BandX / Block, by, bw, bh, s.BandX);
    }

    /// <summary>A baked rect's cell, gathered for <see cref="VkCopyCells"/>.</summary>
    private static void VkCopyCell(int page, int cx, int cy, int cw, int ch)
    {
        BakeVkState s = _vkb;
        if (s.CellN == s.Cells.Length) Array.Resize(ref s.Cells, s.Cells.Length * 2);
        s.Cells[s.CellN++] = new RustAlloyLightmapCell { Page = page, X = cx, Y = cy, W = cw, H = ch };
    }

    /// <summary>The gathered cells from the block images (whose column 0 is the band's) into the pages, block for
    /// texel-block, in one call.</summary>
    private static void VkCopyCells()
    {
        BakeVkState s = _vkb;
        int n = s.CellN;
        s.CellN = 0;
        if (n == 0 || s.Cl == null || s.Dev == null) return;
        RustAlloyLightmapOut o;
        byte st;
        fixed (RustAlloyLightmapCell* c = s.Cells)
        fixed (RustAlloyLightmapView* v = &s.View)
            st = RustHost.cxrs_alloy_lightmap_cells(s.Dev.Handle, c, n, s.BandX, v, &o);
        if (st == RustHost.PassRecorded) s.Cl.AppendRust(o.Bytes);
        if (o.Skipped > 0) _log?.Always($"LightmapBake: {o.Skipped} cells lay outside the scratch band and were not copied");
    }

    /// <summary>The page region's three planes into the readback buffer, A and B as raw blocks and C as half-res texels:
    /// the blob layout the cache files. Collected once a later frame finds its submit done.</summary>
    private static void VkQueueReadback(int page, int x0, int y0, int w, int h)
    {
        BakeVkState s = _vkb;
        if (s.ReadsRefused || s.Cl == null || s.Dev is not VkBackend vk) return;
        long bytes = Math.Max((long)w * h * TexelBytes, 16L << 20);
        var region = new RustAlloyLightmapCell { Page = page, X = x0, Y = y0, W = w, H = h };
        RustAlloyLightmapOut o;
        byte st;
        int ev = 0;
        bool last = false;
        fixed (RustAlloyLightmapView* v = &s.View)
            do st = RustHost.cxrs_alloy_lightmap_readback(vk.Handle, &region, last ? (byte)1 : (byte)0, v, &o);
            while (st == RustHost.PassNeedRoom && vk.MakeRoom(bytes, ref ev, ref last));
        if (st != RustHost.PassRecorded) return;
        s.Cl.AppendRust(o.Bytes);
        s.ReadQueued = true;
        s.Cl.WhenDone(ReadLanded, ++s.ReadGen);
    }

    /// <summary><see cref="OnReadLanded"/>, made once: queuing a readback allocates no delegate.</summary>
    private static readonly Action<int, bool> ReadLanded = OnReadLanded;

    /// <summary>The frame list carrying the readback's copy finished on the GPU (or never ran): the copy-out starts,
    /// a slice a frame from the next. A readback aborted or replaced since is dropped.</summary>
    private static void OnReadLanded(int gen, bool ran)
    {
        BakeVkState s = _vkb;
        if (gen != s.ReadGen || !s.ReadQueued) return;
        if (ran) { StartCopyOut(); return; }
        s.ReadQueued = false;
        _uncached += _pendingRead.Count; _pendingRead.Clear(); _uSnap = false;
    }

    /// <summary>One slice of the finished readback out of the buffer into the ring slot; false = refused (logged).</summary>
    private static bool VkReadSlice(long from, long end)
        => _vkb.Dev!.ReadMapped(_vkb.View.Read, from, _readBufs[_uBuf].AsSpan((int)from, (int)(end - from)));

    /// <summary>A cache hit's cell (or an adopted union's band) into the pages: A and B as block rows, C as half-res texels,
    /// each read out of a union <paramref name="uw"/> full-res texels wide from (<paramref name="ux"/>, <paramref name="uy"/>).</summary>
    private static void VkUpload(ReadOnlySpan<byte> data, int page, int x, int y, int w, int h, int ux, int uy, int uw, int uh)
    {
        BakeVkState s = _vkb;
        VkBackend vk = s.Dev!;
        long a = UnionOffset(0, ux, uy, uw, uh), b = UnionOffset(1, ux, uy, uw, uh), c = UnionOffset(2, ux, uy, uw, uh);
        // a block row is uw * Block bytes apart; C is half-res (uw / 2 texels per row, 4 bytes per texel)
        int cw = w >> 1, ch = h >> 1, cuw = uw >> 1;
        int blk = (h / Block - 1) * uw * Block + w * Block, tex = ((ch - 1) * cuw + cw) * 4;
        vk.UploadRegion(s.View.PageA, page, x, y, w, h, uw, data.Slice((int)a, blk));
        vk.UploadRegion(s.View.PageB, page, x, y, w, h, uw, data.Slice((int)b, blk));
        vk.UploadRegion(s.View.PageC, page, x >> 1, y >> 1, cw, ch, cuw, data.Slice((int)c, tex));
    }

    /// <summary><see cref="UploadRecords"/> on Vulkan: the whole table staged once, then the dirty range -- staged
    /// when it is large, inline in the frame's list when not.</summary>
    private static void VkUploadRecords()
    {
        BakeVkState s = _vkb;
        BufferId chart = s.View.Chart;
        if (chart.IsNull || s.Cl == null) return;
        ReadOnlySpan<byte> all = System.Runtime.InteropServices.MemoryMarshal.AsBytes(_rec.AsSpan());
        if (!s.ChartFilled) s.ChartFilled = s.Dev!.Upload(chart, 0, all);
        else if (_dirtyHi >= _dirtyLo)
        {
            int at = _dirtyLo * RecFloats * 4, n = (_dirtyHi - _dirtyLo + 1) * RecFloats * 4;
            if (n > InlineRecordBytes) s.Dev!.Upload(chart, at, all.Slice(at, n));
            else s.Cl.UpdateBuffer(chart, at, all.Slice(at, n));
        }
        _dirtyLo = int.MaxValue; _dirtyHi = -1;
        if (!s.Live && s.ChartFilled && Shown)
        {
            s.Live = true;
            _log?.Always($"LightmapBake: the Vulkan lightmap is LIVE -- {_landed} rects landed ({_landedHits} from the cache) on {s.Layers} pages, "
                       + "read by the lit and deferred stages");
        }
    }

    /// <summary>A dirty record range past this goes through the staged upload rather than the frame's own list.</summary>
    private const int InlineRecordBytes = 64 << 10;
}
