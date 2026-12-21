using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy.Db;

/// <summary>What a registry texture turned out to be, which decides its decode and its sampling. The kind is
/// a property of the RESREF, not of the asking: a name resolves to exactly one resource in the engine's
/// tables, so it is resolved at the locate step and is not part of the slot key.</summary>
internal enum TexKind : byte
{
    /// <summary>The caller names a texture and does not know what it is -- the usual case, since a model's
    /// <c>bitmap</c> line is just a resref. The locate step tries DDS, then TGA, then PLT, as the engine's loader
    /// and <c>Material::ReplaceTexturePLT</c>'s <c>CExoResMan::Exists(resref, 6)</c> gate do between them, and the
    /// slot takes the kind it found. <see cref="Plain"/>/<see cref="Plt"/> narrow the search, not the slot.</summary>
    Auto,
    /// <summary>A DDS or TGA: decoded to its own GL texture and sampled directly.</summary>
    Plain,
    /// <summary>A PLT: uploaded as RG8 (intensity, layer) and resolved against <see cref="PltPalettes"/> in the
    /// shader, per instance. One copy serves every creature wearing it, whatever colours they chose.</summary>
    Plt,
}

/// <summary>Where a registry slot is in its life. Every state is explicit and counted: a texture that is not
/// <see cref="TexRegistry.Resident"/> draws the white stand-in, and <see cref="Failed"/> says so on the period
/// line rather than leaving a hole nobody can name.</summary>
internal enum TexState : byte { Free, Loading, Resident, Failed, Idle }

/// <summary>A generation-checked handle into <see cref="TexRegistry"/>, the same shape as
/// <see cref="DbId"/>: low 20 bits index, high 12 bits generation, 0 is null. A handle to an evicted slot
/// resolves to nothing, so a material that outlived its texture reads a refusal rather than another
/// texture's image.</summary>
internal readonly record struct TexId(uint Value)
{
    public int Index => (int)(Value & DbId.IndexMask);
    public uint Gen => Value >> DbId.IndexBits;
    public bool IsNull => Value == 0;
    public static TexId Make(int index, uint gen) => new(((gen & 0xFFF) << DbId.IndexBits) | (uint)index);
}

/// <summary>ADR 0028: <b>CX's texture registry</b>, in place of the engine's <c>CAurTexture</c> population; a slot
/// is a resref plus atlas cell (<see cref="KeyOf"/>), refcounted by the materials that name it. The game thread owns
/// acquire/release/swap/dependents/tick and all of <c>CExoResMan</c> and <see cref="SceneDb"/>; <c>cx-tex</c> reads
/// and decodes; the GL bracket uploads, mints and deletes. Per-draw reads are lock-free -- eviction needs 0 refs.</summary>
internal static unsafe partial class TexRegistry
{
    /// <summary>Slots held at once. A heavy persistent-world area measured ~1,200 distinct textures and the resident cache
    /// holds several areas' worth; 16k is past any module's whole texture set.</summary>
    internal const int MaxSlots = 1 << 14;
    /// <summary>Open-address index capacity in <see cref="_tbl"/>: power of two, at least 2x <see cref="MaxSlots"/>.</summary>
    private const int HashBits = 16, HashSize = 1 << HashBits;

    /// <summary>The one lock. Guards every column, the index, the free list and the queues; never held across
    /// a GL call or a resource read.</summary>
    private static readonly object _lock = new();

    private static ExtenderLog? _log;
    private static bool _attached;

    // ---- slot columns (SoA: lock-free draw mirrors + metadata; lifecycle state lives in _tbl) ----
    private static readonly uint[] _gen = new uint[MaxSlots];
    private static readonly TexState[] _state = new TexState[MaxSlots];
    /// <summary>Cached watermark for lock-free <see cref="NeverUsed"/> and <see cref="Watermark"/> reads.</summary>
    private static int _highCache = 1;
    /// <summary>The least time between two tries of a failed upload, in milliseconds.</summary>
    private const long RetryMs = 1000;

    /// <summary>The clock a failed upload's retry waits on: the system's, or a self-check's stepped one.</summary>
    private static readonly ClockSlot _clk = new();

    /// <summary>What cx.log calls the clock the upload retry runs on.</summary>
    internal static string RetryClockName => _clk.Name;

    /// <summary>Runs the retry on <paramref name="clock"/> and returns the clock it ran on.</summary>
    private static Clock UseRetryClock(Clock clock) => _clk.Use(clock);
    private static readonly TexKind[] _kind = new TexKind[MaxSlots];
    /// <summary>The kind the slot was asked for. <see cref="_kind"/> is what the resource tables resolved it to,
    /// and a reset resolves again from this.</summary>
    private static readonly TexKind[] _requestedKind = new TexKind[MaxSlots];
    /// <summary>The GL name and its resident bindless handle; 0 until the upload lands.</summary>
    private static readonly uint[] _name = new uint[MaxSlots];
    private static readonly ulong[] _handle = new ulong[MaxSlots];
    /// <summary>The resref, lower-cased, kept for the log, for the identity compare at a hash hit, and for
    /// the reload after a context loss.</summary>
    private static readonly string?[] _resref = new string?[MaxSlots];
    /// <summary>What the slot's alpha channel MEANS, for the draw classification. Derived from the DECODED
    /// pixels on the worker, once, and kept across a context loss: it is a property of the content, not of
    /// the name it was uploaded under.</summary>
    private static readonly TexCoverage[] _cov = new TexCoverage[MaxSlots];
    /// <summary>Quantized alpha hole (<c>a &lt;= 51</c>) and graded (<c>51 &lt; a &lt; 245</c>) fractions in
    /// <c>[0, 255]</c>, kept alongside <see cref="_cov"/> across context loss.</summary>
    private static readonly byte[] _holes = new byte[MaxSlots], _graded = new byte[MaxSlots];
    /// <summary>The layers a PLT uses (<see cref="PltImage.LayerMask"/>), 0 until it is decoded.</summary>
    private static readonly ushort[] _pltLayers = new ushort[MaxSlots];
    /// <summary>Each slot's mean colour as decoded (its own encoding), and whether one was taken: the sky
    /// texture's average that the sky-matched fog converges on (SceneFog), which is available only here --
    /// no engine upload funnel runs to read it off.</summary>
    private static readonly System.Numerics.Vector3[] _mean = new System.Numerics.Vector3[MaxSlots];
    private static readonly bool[] _meanOk = new bool[MaxSlots];

    /// <summary>The slot's mean colour, 0..1 in the texture's own (display) encoding; false until it landed
    /// with one (a TGA, a BC1/BC3 DDS).</summary>
    internal static bool TryMean(TexId id, out System.Numerics.Vector3 mean)
    {
        lock (_lock)
        {
            if (Valid(id) && _meanOk[id.Index] && _name[id.Index] != 0) { mean = _mean[id.Index]; return true; }
        }
        mean = default;
        return false;
    }
    /// <summary>The slot's <c>.txi</c> named a <c>bumpyshinytexture</c>, which is the engine's own route into
    /// the water class (<c>Material::HasBumpyShinyMap</c>). Content, like <see cref="_cov"/>, so it survives a
    /// context loss.</summary>
    private static readonly bool[] _bumpyShiny = new bool[MaxSlots];
    /// <summary>Per slot: the texture's <c>.txi</c> declared an <c>envmaptexture</c>, which is the engine's
    /// own "this material is environment-mapped" (<c>Material::HasEnvMap</c> @0x5c6180).</summary>
    private static readonly bool[] _envMap = new bool[MaxSlots];
    /// <summary>1 while the slot's sampler CLAMPS rather than repeats (a <c>.txi clamp</c>); staged into the
    /// PLT flag word, because <c>cx_plt.glsl</c> does its own addressing and cannot see a sampler.</summary>
    private static readonly bool[] _clamp = new bool[MaxSlots];
    /// <summary>A diffuse of a part whose alpha cuts it, which earns <see cref="MipChain"/>.</summary>
    private static readonly bool[] _cuts = new bool[MaxSlots];
    /// <summary>The slot's name and handle are its PREVIEW (the mip tail from 64 px down, <see cref="LandPreview"/>):
    /// drawable, but the slot is still <see cref="TexState.Loading"/> and the full chain replaces it in <see cref="Land"/>.</summary>
    private static readonly bool[] _preview = new bool[MaxSlots];
    private const byte PendNone = 0, PendWaiting = 1, PendFlight = 2;

    /// <summary>Head of this slot's dependent-part edge list, -1 for none. Kept only while the slot is
    /// <see cref="TexState.Loading"/>: once it has arrived (or failed) there is nothing left to tell.</summary>
    private static readonly int[] _depHead = new int[MaxSlots];

    // ---- dependents: an intrusive growable edge pool, so arrival is a walk and not a scan of every part ----
    private const int InitialDeps = 1 << 16, MaxDeps = 1 << 20;
    private static long _depOverflow, _depRefused;

    /// <summary>Intrusive dependent-edge pool and deduplication set while a slot is loading or waiting for a remint.</summary>
    private sealed class DepDedupState
    {
        public int[] Part = new int[InitialDeps];
        public int[] Next = new int[InitialDeps];
        public int Free = -1;
        public int Used;
        public readonly HashSet<ulong> Seen = new();
    }
    private static readonly DepDedupState _depDedup = new();
    private static ulong DepKey(int slot, int part) => ((ulong)(uint)slot << 32) | (uint)part;

    // ---- counters: every refusal is a number on the period line ----
    private static long _acquires, _hits, _uploads, _failed, _evicted, _reloads, _marks, _full, _mints;
    private static readonly HashSet<string> _loudOnce = new(StringComparer.Ordinal);

    /// <summary>Wire the log, seed the index and join the frame. Idempotent; no GL and no engine memory, so
    /// run-demo runs it.</summary>
    internal static void Attach(ExtenderLog log)
    {
        _log = log;
        if (_attached) return;
        _attached = true;
        Array.Fill(_depHead, -1);
        _depDedup.Free = -1;
        PltPalettes.Attach(log);
        // The game thread's half of the pipeline: the offers (which read the engine's resource manager) and
        // the filing of what the bracket uploaded (which writes SceneDb's dirty lists). Both are the game
        // thread's by contract, so neither may ride the bracket.
        FrameRegistry.Global.Register(FramePhase.Start, 10, Tick, "TexRegistry.tick", log);
    }

    // ---- identity ----

    /// <summary>The slot key: a 64-bit FNV-1a over the lower-cased resref, with the atlas cell in the low 16 bits.
    /// NOT the engine's <c>AurTextureCalculateHashID</c>, which is blind to anagrams (<c>tex_core_0145_d</c> and
    /// <c>_0154_d</c> collide) and only survives by <c>strcasecmp</c>-ing after the match, which is why
    /// <see cref="Probe"/> compares the resref too. The KIND is not folded in: a resref resolves to one resource.</summary>
    internal static ulong KeyOf(string resref, int cell)
    {
        fixed (char* p = resref) return cxrs_tex_key_of(p, resref.Length, cell);
    }
    private const ulong CellMask = 0xFFFF;   // not-an-offset: key bit field
    internal const int MaxCells = (int)CellMask + 1;

    /// <summary><paramref name="resref"/> as the null-padded, lower-cased ASCII a <c>CResRef</c> is, ready for
    /// <c>CExoResMan::GetKeyEntry</c>. The fold is done in UNSIGNED arithmetic on purpose: <c>c - 'A'</c> on a
    /// signed char is negative for every digit, so a signed test admits '0'..'9' and adds 32 to them --
    /// "pmh0_head005" becomes "pmhP_headPPU" and every numbered resref in the game misses.</summary>
    internal static void ResRef(string resref, Span<byte> name)
    {
        fixed (char* src = resref)
        fixed (byte* dst = name)
            cxrs_tex_resref_fold(src, resref.Length, dst, name.Length, ShaderResource.ResRefBytes);
    }

    /// <summary>Lock-free: a per-draw read. See the class remarks for why that is safe.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool Valid(TexId id)
    {
        int i = id.Index;
        uint g = (uint)i < (uint)MaxSlots ? _gen[i] : 0;
        return i != 0 && _state[i] != TexState.Free && (g & 0xFFF) == id.Gen;
    }

    /// <summary>Walk the open-addressed chain for <paramref name="key"/>: true with <paramref name="hit"/> at
    /// the slot holding it, false with <paramref name="free"/> at the bucket an insert takes. The resref is
    /// compared at the hit as well as the key -- 48 bits of hash is a bucket, not an identity, and the whole
    /// point of this table is that a hash collision must not hand one texture another's image.</summary>
    private static bool Probe(ulong key, string? resref, int cell, out int hit, out int free)
    {
        int step = 0;
        int f = -1;
        while (step < HashSize)
        {
            int nextStep = 0;
            int cand = cxrs_tex_probe_step(_tbl, key, cell, step, f, &f, &nextStep);
            step = nextStep;
            if (cand <= 0) { free = f; hit = -1; return false; }
            if (resref == null || string.Equals(_resref[cand], resref, StringComparison.OrdinalIgnoreCase))
            { free = f; hit = cand; return true; }
        }
        free = f; hit = -1; return false;
    }

    // ---- acquire / release (game thread) ----

    /// <summary>The texture named <paramref name="resref"/>, one reference added, loading if it was not
    /// already here. Game thread. Never null-handled quietly: a slot that cannot be allocated logs once and
    /// answers a null <see cref="TexId"/>, which draws the white stand-in and counts on the period line.</summary>
    internal static TexId Acquire(string resref, TexKind kind = TexKind.Auto, int cell = 0, bool cuts = false, bool priority = true)
    {
        TexId id = Alloc(resref, kind, cell, out bool offer);
        if (cuts && offer) _cuts[id.Index] = true;
        if (offer) Enqueue(id.Index, priority);
        return id;
    }

    /// <summary>The table half of <see cref="Acquire"/>, with no load started: the slot and whether it wants
    /// an offer. Split out so the off-device check drives the real allocator instead of a hand copy of it
    /// that could drift (review r1 finding 19), and so the offer -- which reads the engine's resource
    /// manager -- happens outside the lock.</summary>
    private static TexId Alloc(string resref, TexKind kind, int cell, out bool offer)
    {
        offer = false;
        _acquires++;
        if (string.IsNullOrEmpty(resref) || (uint)cell >= MaxCells)
        {
            if (LoudOnce($"resref:{resref}:{cell}"))
                _log?.Always($"TexRegistry: refuses \"{resref}\" cell {cell} -- "
                    + (string.IsNullOrEmpty(resref) ? "no name" : $"past the {MaxCells}-cell field in the key"));
            return default;
        }
        ulong key = KeyOf(resref, cell);
        lock (_lock)
        {
            if (Probe(key, resref, cell, out int hit, out int free))
            {
                _hits++;
                bool wasIdle = _state[hit] == TexState.Idle;
                NativeAcquireHit ah = default;
                cxrs_tex_acquire_hit(_tbl, hit, _clk.Clock.NowMs, &ah);
                if ((ah.NeedRemint != 0 && !_samplerWish[hit]) || (wasIdle && _samplerWish[hit]))
                { _samplerWish[hit] = true; _samplerQ.Enqueue(hit); }
                if (ah.Offer != 0) offer = true;
                SyncSlotLocked(hit);
                if (ah.SerialBumped != 0) { SyncTableLocked(); BumpInvalidateLocked(); }
                return new TexId(ah.TexId);
            }
            NativeAcquireNew acq = default;
            cxrs_tex_acquire_new(_tbl, key, cell, free, &acq);
            if (acq.EvictedSlot >= 0) CleanupRetiredSlotLocked(acq.EvictedSlot, queueResources: true);
            if (acq.Ok == 0)
            {
                _full++;
                if (LoudOnce("slots"))
                    _log?.Always($"TexRegistry: the {MaxSlots}-slot table is FULL of textures in use -- \"{resref}\" draws the white "
                        + "stand-in. Every texture past this one does too until something is evicted");
                return default;
            }
            int i = acq.Slot;
            _requestedKind[i] = kind;
            _name[i] = 0; _handle[i] = 0; _preview[i] = false;
            _resref[i] = resref; _depHead[i] = -1; _cuts[i] = false;
            _samplerOverrides[i] = default;
            _src.Loc[i] = default; _src.LooseStamp[i] = 0;
            ResetImageProperties(i);
            SyncSlotLocked(i);
            SyncTableLocked();
            offer = true;
            return new TexId(acq.TexId);
        }
    }

    /// <summary>Drop the cached slot for <paramref name="resref"/> so the NEXT acquire reads the file again, and
    /// answer whether one went. Only an unreferenced slot goes: a texture under a draw must not change under it.
    /// Needed because a slot is kept idle rather than destroyed (ADR 0023), so a resref whose FILE was swapped
    /// underneath -- every save's preview is called <c>Screen</c> -- would serve the previous pixels. Game thread.</summary>
    internal static bool Forget(string resref, int cell = 0)
    {
        if (string.IsNullOrEmpty(resref) || (uint)cell >= MaxCells) return false;
        ulong key = KeyOf(resref, cell);
        lock (_lock)
        {
            if (!Probe(key, resref, cell, out int hit, out _) || cxrs_tex_slot_refs(_tbl, hit) > 0) return false;
            Retire(hit);
            return true;
        }
    }

    /// <summary>The names the engine reset since the last tick, resolved together by <see cref="ApplyResets"/>.</summary>
    private static readonly HashSet<string> _resetNames = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>The engine has applied or removed a runtime override. Several resets before a game tick
    /// resolve once against the final resource table, including resets for a texture's atlas cells. Game thread.</summary>
    internal static void QueueReset(string source)
    {
        lock (_lock) _resetNames.Add(source);
    }

    /// <summary>Queue a batch of specific texture/material resrefs for live reload at the next tick. Game thread.</summary>
    internal static void QueueResetMany(IEnumerable<string> resrefs)
    {
        lock (_lock)
        {
            foreach (string r in resrefs)
                if (!string.IsNullOrEmpty(r)) _resetNames.Add(r);
        }
    }

    /// <summary>Queue every non-detached texture currently held in the registry for live reload at the next tick. Game thread.</summary>
    internal static void QueueResetAllLive()
    {
        lock (_lock)
        {
            int high = cxrs_tex_high(_tbl);
            for (int i = 1; i < high; i++)
                if (cxrs_tex_slot_detached(_tbl, i) == 0 && _resref[i] is string name && name.Length > 0)
                    _resetNames.Add(name);
        }
    }

    /// <summary>Synchronously apply queued texture and material resets right now. Game thread.</summary>
    internal static void FlushResets() => ApplyResets();

    /// <summary>Every column that describes the image rather than the request, back to what a fresh slot has; a
    /// sampler axis <see cref="RequestSampler"/> set keeps its value. Caller holds <see cref="_lock"/>.</summary>
    private static void ResetImageProperties(int i)
    {
        _src.Loc[i] = default; _src.LooseStamp[i] = 0;
        _urg.Queued[i] = false;
        _busyRetry.Scheduled[i] = false;
        _busyRetry.Urgent[i] = false;
        _busyRetry.Attempts[i] = 0;
        _kind[i] = _requestedKind[i];
        _meanOk[i] = false; _cov[i] = TexCoverage.Unknown; _holes[i] = 0; _graded[i] = 0; _pltLayers[i] = 0;
        _bumpyShiny[i] = false; _envMap[i] = false; _txiBlend[i] = 0; _txiDecal[i] = false;
        _cycle[i] = null; _artState.Slots[i] = null; _samplerWish[i] = false;
        if ((_samplerOverrides[i] & SamplerOverrides.Clamp) == 0) _clamp[i] = false;
        if ((_samplerOverrides[i] & SamplerOverrides.Nearest) == 0) _nearest[i] = false;
        if ((_samplerOverrides[i] & SamplerOverrides.Mipmap) == 0) _mipmap[i] = true;
    }

    /// <summary>Game thread, before filing any uploads. Recipes and visible parts keep their TexIds.
    /// The normal upload queue resolves the original request again, with its original format rules.</summary>
    private static void ApplyResets()
    {
        bool reloaded = false;
        lock (_lock)
        {
            if (_resetNames.Count == 0) return;
            int high = cxrs_tex_high(_tbl);
            for (int i = 1; i < high; i++)
            {
                if (_resref[i] is not string name || cxrs_tex_slot_detached(_tbl, i) != 0 || !_resetNames.Contains(name)) continue;
                NativeReset o = default;
                cxrs_tex_reset_slot(_tbl, i, &o);
                if (o.Retired != 0) { CleanupRetiredSlotLocked(i, queueResources: true); continue; }
                if (o.Reloaded == 0) continue;
                if (_handle[i] != 0) { _dyingHandles.Enqueue(_handle[i]); _handle[i] = 0; }
                if (_name[i] != 0) { _graveyard.Enqueue(_name[i]); _name[i] = 0; }
                _preview[i] = false;
                _streamMask.Watch[i] = 0;
                ResetImageProperties(i);
                SyncSlotLocked(i);
                if (o.EnqueueWaiting != 0) lock (_gate) _waiting.Enqueue(i);
                NoteCovChangedLocked(i);
                SyncTableLocked();
                BumpInvalidateLocked();
                MarkDependents(i);
                _maskWatch[i] = true;
                _resetSource[i] = true;
                reloaded = true;
            }
            _resetApplied.Clear();
            _resetApplied.UnionWith(_resetNames);
            _resetNames.Clear();
        }
        _cubeCache.ByName.Clear();
        OverrideReset.Apply(_resetApplied, reloaded);
    }

    /// <summary>Slots a reset reloaded whose next located file is still to be named on a <c>texreset:</c> line.
    /// Cleared when the reload is located, fails to locate, or the slot retires.</summary>
    private static readonly bool[] _resetSource = new bool[MaxSlots];

    /// <summary>Slots whose next landing or failure changes what a caster masks with: a reset's reloads, and the
    /// diffuse a material reset named afresh. Cleared when it lands, fails or retires.</summary>
    private static readonly bool[] _maskWatch = new bool[MaxSlots];

    /// <summary>A watched slot has landed or failed since <see cref="TakeMaskLanded"/> last asked.</summary>
    private sealed class MaskWatchState { public bool Landed; }
    private static MaskWatchState _maskLanded = new();

    /// <summary>Watch <paramref name="id"/>'s next landing or failure (<see cref="_maskWatch"/>). Game thread.</summary>
    internal static void WatchMask(TexId id)
    {
        lock (_lock) if (Valid(id)) _maskWatch[id.Index] = true;
    }

    /// <summary>Has a watched slot landed or failed since the last ask? Consumed. Game thread.</summary>
    internal static bool TakeMaskLanded()
    {
        lock (_lock)
        {
            bool landed = _maskLanded.Landed;
            _maskLanded.Landed = false;
            return landed;
        }
    }

    /// <summary>Slot <paramref name="i"/> landed or failed: note it when it was watched. Caller holds <see cref="_lock"/>.</summary>
    private static void MaskSettled(int i)
    {
        if (!_maskWatch[i]) return;
        _maskWatch[i] = false;
        _maskLanded.Landed = true;
    }

    /// <summary>Normal streaming shadow-caster mask watches (separate from explicit runtime override resets):
    /// mode 1 notifies only when the texture brings alpha/coverage changes or replaces a preview; mode 2 notifies
    /// on any arrival (blended, faded, coverage, or content casters).</summary>
    private sealed class StreamMaskState
    {
        public readonly byte[] Watch = new byte[MaxSlots];
        public readonly List<TexId> Changed = new(32);
        public readonly HashSet<uint> Dedup = new();
    }
    private static readonly StreamMaskState _streamMask = new();

    /// <summary>Watch loading slot <paramref name="id"/> for normal streaming shadow mask arrival without forcing
    /// blanket shadow invalidations when an opaque texture lands. No-op once already resident.</summary>
    internal static void WatchStreamMask(TexId id, bool anyArrival = false)
    {
        if (id.IsNull || Resident(id)) return;
        byte mode = anyArrival ? (byte)2 : (byte)1;
        lock (_lock)
        {
            if (!Valid(id)) return;
            int i = id.Index;
            if (_name[i] != 0 && !_preview[i]) return;
            if (_streamMask.Watch[i] < mode) _streamMask.Watch[i] = mode;
        }
    }

    /// <summary>Drain streaming texture arrivals whose shadow mask routing changed into <paramref name="dst"/>.</summary>
    internal static bool TakeStreamMaskChanged(List<TexId> dst)
    {
        dst.Clear();
        lock (_lock)
        {
            List<TexId> src = _streamMask.Changed;
            if (src.Count == 0) return false;
            dst.AddRange(src);
            src.Clear();
            _streamMask.Dedup.Clear();
            return true;
        }
    }

    private static void StreamMaskNoteLocked(TexId id)
    {
        if (id.Value != 0 && _streamMask.Dedup.Add(id.Value))
            _streamMask.Changed.Add(id);
    }

    private static void StreamMaskLandedLocked(int i, TexId id, bool hadPreview, TexCoverage cov, bool envMap)
    {
        byte w = _streamMask.Watch[i];
        if (w == 0) return;
        _streamMask.Watch[i] = 0;
        if (w == 2 || hadPreview || (cov != TexCoverage.Opaque && !envMap))
            StreamMaskNoteLocked(id);
    }

    private static void StreamMaskPreviewLocked(int i, TexId id, TexCoverage cov)
    {
        byte w = _streamMask.Watch[i];
        if (w == 0) return;
        if (w == 2 || cov != TexCoverage.Opaque)
            StreamMaskNoteLocked(id);
    }

    private static void StreamMaskFailedLocked(int i, TexId id, bool hadPreview)
    {
        byte w = _streamMask.Watch[i];
        if (w == 0) return;
        _streamMask.Watch[i] = 0;
        if (hadPreview) StreamMaskNoteLocked(id);
    }

    /// <summary>Per-slot coverage/txi change list drained by <see cref="DrawRecipe.Reclassify"/> so normal streaming
    /// visits only recipes bound to changed diffuse slots instead of scanning the entire recipe table.</summary>
    private sealed class CovChangeState
    {
        public const int Cap = 256;
        public readonly List<int> Slots = new(64);
        public readonly HashSet<int> Dedup = new();
        public bool Full;
    }
    private static readonly CovChangeState _covState = new();

    private static void NoteCovChangedLocked(int slot)
    {
        CoverageSerial++;
        CovChangeState c = _covState;
        if (c.Full) return;
        if (c.Slots.Count >= CovChangeState.Cap) { c.Full = true; c.Slots.Clear(); c.Dedup.Clear(); return; }
        if (c.Dedup.Add(slot)) c.Slots.Add(slot);
    }

    /// <summary>Drain slots whose coverage or txi classification fields moved since the last ask.</summary>
    internal static bool TakeCovChanged(List<int> dst, out bool full)
    {
        dst.Clear();
        lock (_lock)
        {
            CovChangeState c = _covState;
            full = c.Full;
            if (full) { c.Full = false; c.Slots.Clear(); c.Dedup.Clear(); return true; }
            if (c.Slots.Count == 0) return false;
            dst.AddRange(c.Slots);
            c.Slots.Clear();
            c.Dedup.Clear();
            return true;
        }
    }

    /// <summary>Bumped only when an already-settled (Resident/Failed) slot's handle or validity can change globally
    /// (reset, retire, drop handle, clone, context loss, or retry resurrection). New allocations, loading arrivals,
    /// and refcount-0 idle transitions never bump it because waiting records carry stamp 0 and idle slots have zero
    /// live references.</summary>
    private sealed class InvalidateSerialState { public int Value = 1; }
    private static readonly InvalidateSerialState _invalidSerial = new();
    internal static int InvalidateSerial => System.Threading.Volatile.Read(ref _invalidSerial.Value);
    private static void BumpInvalidateLocked() => System.Threading.Interlocked.Increment(ref _invalidSerial.Value);

    /// <summary>Slots no texture has taken yet: what <see cref="SlotsShort"/> answers from without walking the table.</summary>
    internal static int NeverUsed => MaxSlots - System.Threading.Volatile.Read(ref _highCache);

    /// <summary>True when fewer than <paramref name="want"/> slots could take a new name: free, never used, or idle.
    /// Walks the table only once the slots never used run short. Game thread.</summary>
    internal static bool SlotsShort(int want)
    {
        if (NeverUsed >= want) return false;
        lock (_lock) return cxrs_tex_slots_short(_tbl, want) != 0;
    }

    /// <summary>The names <see cref="ApplyResets"/> took this tick, handed on once the registry's lock is let go.</summary>
    private static readonly HashSet<string> _resetApplied = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>Drop one reference. The last one leaves the slot <see cref="TexState.Idle"/> -- resident, GL
    /// name and bytes kept, bindless handle released -- which is ADR 0023's decision, now without an engine
    /// delete funnel to filter. Eviction is <see cref="Tick"/>'s, oldest idle first, only past the budget.
    /// Game thread.</summary>
    internal static void Release(TexId id)
    {
        lock (_lock)
        {
            NativeRelease o = default;
            cxrs_tex_release(_tbl, id.Value, &o);
            if (o.Valid == 0) return;
            if (o.Retired != 0) { CleanupRetiredSlotLocked(o.Slot, queueResources: true); return; }
            if (o.BecameIdle != 0)
            {
                if (_handle[o.Slot] != 0) { _dyingHandles.Enqueue(_handle[o.Slot]); _handle[o.Slot] = 0; }
                SyncSlotLocked(o.Slot);
                SyncTableLocked();
            }
        }
    }

    /// <summary>A material's texture changed (the game's <c>ReplaceTexture</c>, a material slot write, or a
    /// cycle controller stepping to the next cell): acquire the new slot, release the old one. One call, so a
    /// swap cannot leave a reference behind. Game thread.</summary>
    internal static TexId Swap(TexId old, string resref, TexKind kind = TexKind.Auto, int cell = 0)
    {
        TexId now = Acquire(resref, kind, cell);
        Release(old);
        return now;
    }

    /// <summary>Bumped (under the lock) wherever a slot's coverage or bumpy-shiny answer changes: acquire, land,
    /// retire. <see cref="DrawRecipe.Reclassify"/> re-asks its classes only when this moved.</summary>
    internal static int CoverageSerial;

    /// <summary>Moves wherever ANY answer a record feed reads off a slot can change -- GL name, bindless handle,
    /// kind, env-map bit, `.txi` blend/decal word, validity -- and readers memo on it, so a write that forgets to
    /// move it leaves records sampling a dead handle. The value is the Rust table's serial, copied under
    /// <see cref="_lock"/> by <see cref="SyncTableLocked"/>: a change the table does not see itself moves it through
    /// <see cref="BumpSerialLocked"/>, never here, or the table's next transition repeats a serial already shown.</summary>
    internal static int TableSerial => System.Threading.Volatile.Read(ref _tableSerial);
    private static int _tableSerial = 1;

    /// <summary>Unlink a slot from the table: its index entry, its dependents, its generation and its free-list
    /// place. The name goes to the graveyard for the drain, since a delete belongs in the frame and this is the
    /// game thread. The generation moves on here, so every outstanding <see cref="TexId"/> for it is dead and
    /// no holder needs a death notice. Caller holds <see cref="_lock"/>.</summary>
    private static void Retire(int i)
    {
        NativeRetire o = default;
        cxrs_tex_retire(_tbl, i, &o);
        if (o.Retired != 0) CleanupRetiredSlotLocked(i, queueResources: true);
    }

    /// <summary>The module edge (DB mode): the next module resolves every texture through its own haks and NWSync
    /// manifest, so no slot read for the previous one may answer an acquire -- the stock pixels kept idle under
    /// ADR 0023 were what a server's retexture lost to. Idle slots retire; a referenced one leaves the index and
    /// retires at its last release, so nothing changes under a live draw. Game thread. Returns (retired, detached).</summary>
    internal static (int Retired, int Detached) ModuleEdge()
    {
        int retired = 0, detached = 0;
        lock (_lock)
        {
            _resetNames.Clear();
            while (true)
            {
                int head = cxrs_tex_idle_head(_tbl);
                if (head < 0) break;
                Retire(head);
                retired++;
            }
            int high = cxrs_tex_high(_tbl);
            for (int i = 1; i < high; i++)
            {
                if (_state[i] == TexState.Free || cxrs_tex_slot_detached(_tbl, i) != 0) continue;
                Detach(i);
                detached++;
            }
        }
        return (retired, detached);
    }

    /// <summary>One held slot out of the index: retired at its last release. Caller holds <see cref="_lock"/>.</summary>
    private static void Detach(int i) => cxrs_tex_detach(_tbl, i);

    /// <summary>GL names whose slot is gone, waiting for a context to delete them in.</summary>
    private static readonly Queue<uint> _graveyard = new();

    /// <summary>Bindless handle VALUES this registry has stopped keeping resident, waiting for the bracket to
    /// clear them out of the renderer's record blocks (<see cref="AlloyRenderer.ZeroHandle"/>). A record copies its
    /// handles at staging and holds them across frames, so a drop the records never hear about is a non-resident
    /// handle under a live draw -- garbage on NVIDIA, a GPU reset on radeonsi. Sized for an eviction burst.</summary>
    private static readonly Queue<ulong> _dyingHandles = new(256);

    /// <summary>Dying handle values the bracket has handed to <see cref="AlloyRenderer.ZeroHandle"/>. The
    /// entries that answered to them are counted by <see cref="AlloyRenderer.HandlesZeroed"/>; both are on
    /// the <c>[casters]</c> line, because a non-zero drop count with zero entries means the hazard window
    /// closed before any record had staged the handle.</summary>
    internal static long HandlesDropped => _handlesDropped;
    private static long _handlesDropped;

    /// <summary>Reusable batch scratch for <see cref="ZeroDyingHandles"/> so multi-handle drains scan the
    /// ownership record table once instead of once per dying handle.</summary>
    private sealed class DyingBatchState { public readonly List<ulong> Batch = new(64); }
    private static readonly DyingBatchState _dyingBatch = new();

    /// <summary>Make every queued dying handle non-resident and clear it out of the renderer's record blocks.
    /// From <see cref="Drain"/> only, in Alloy's context: the one context the handle is resident in, and
    /// <see cref="AlloyRenderer.ZeroHandles"/> must not run on the game thread beside a staging.</summary>
    private static void ZeroDyingHandles()
    {
        List<ulong> batch = _dyingBatch.Batch;
        batch.Clear();
        lock (_lock)
        {
            while (_dyingHandles.Count > 0) batch.Add(_dyingHandles.Dequeue());
        }
        if (batch.Count == 0) return;
        AlloyRenderer.ZeroHandles(System.Runtime.InteropServices.CollectionsMarshal.AsSpan(batch));
        _handlesDropped += batch.Count;
        batch.Clear();
    }

    // ---- what a draw reads (lock-free; see the class remarks) ----

    /// <summary>The resident bindless handle for <paramref name="id"/>, or 0 -- which the caller draws the
    /// white stand-in for. The one thing the record feed asks per draw; a plain array read.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static ulong Handle(TexId id) => Valid(id) ? _handle[id.Index] : 0UL;

    /// <summary>This slot's GL name and resident bindless handle, or false -- the caller then draws the white
    /// stand-in, which is an explicit, counted state and not a hole. A consumer that binds by NAME as well as
    /// by handle wants both, as the bitmap font atlases do.</summary>
    internal static bool TryResident(TexId id, out uint name, out ulong handle)
    {
        if (Valid(id) && _name[id.Index] != 0 && !_preview[id.Index])
        { name = _name[id.Index]; handle = _handle[id.Index]; return true; }
        name = 0; handle = 0; return false;
    }

    /// <summary>As <see cref="TryResident"/>, and a PREVIEW answers too: for a consumer that re-resolves every
    /// frame or is told on arrival, never for one that KEEPS the name -- a preview's name is deleted when the full
    /// chain lands.</summary>
    internal static bool TryDrawable(TexId id, out uint name, out ulong handle)
    {
        if (Valid(id) && _name[id.Index] != 0)
        { name = _name[id.Index]; handle = _handle[id.Index]; return true; }
        name = 0; handle = 0; return false;
    }

    /// <summary>Has this slot's texture arrived?</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool Resident(TexId id) => Valid(id) && _name[id.Index] != 0 && !_preview[id.Index];

    /// <summary>The slot's uploaded name when it is actively referenced and full-resident (not idle, free, failed,
    /// or preview); 0 otherwise. Caller holds <see cref="_lock"/>.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static uint LiveResidentNameLocked(int i)
        => _state[i] == TexState.Resident && cxrs_tex_slot_refs(_tbl, i) > 0 && !_preview[i] ? _name[i] : 0u;

    /// <summary>What the slot turned out to be. <see cref="TexKind.Plt"/> is what tells a record feed to stage
    /// the per-instance palette rows (<see cref="PltColors.Stage"/>) instead of clearing them.</summary>
    internal static TexKind KindOf(TexId id) => Valid(id) ? _kind[id.Index] : TexKind.Plain;

    /// <summary>The layers a landed PLT uses, one bit each; 0 for one not decoded yet, or not a PLT.</summary>
    internal static int PltLayersOf(TexId id) => Valid(id) ? _pltLayers[id.Index] : 0;

    /// <summary>Is this slot's answer FINAL -- will it stay what it is until something bumps
    /// <see cref="TableSerial"/>? True only for a slot that can never become resident on its own: a null id and a
    /// FAILED load. A slot still LOADING is not final, since its arrival is what a memo keyed on the serial waits
    /// for. Without the null and failed cases a texture-less part would re-resolve every frame for ever.</summary>
    internal static bool Final(TexId id) => id.IsNull || StateOf(id) == TexState.Failed;
    internal static TexState StateOf(TexId id) => Valid(id) ? _state[id.Index] : TexState.Free;
    /// <summary>Does this slot's sampler clamp rather than repeat? Staged into the PLT flag word.</summary>
    internal static bool Clamps(TexId id) => Valid(id) && _clamp[id.Index];

    /// <summary>Change this texture's SAMPLER state -- a <c>.txi</c> <c>clamp</c>/<c>filter</c>/<c>mipmap</c>, or
    /// the nearest-filter flag; a null leaves that axis alone, and true means the caller must mark the records that
    /// read it. It cannot be applied here: a bindless handle freezes its sampler state at the mint, so the wish is
    /// recorded and the BRACKET applies it, then drops and re-mints the handle. Game thread; cold.</summary>
    internal static bool RequestSampler(TexId id, bool? clamp, bool? nearest, bool? mipmap)
    {
        lock (_lock)
        {
            if (!Valid(id)) return false;
            int i = id.Index;
            if (clamp.HasValue) _samplerOverrides[i] |= SamplerOverrides.Clamp;
            if (nearest.HasValue) _samplerOverrides[i] |= SamplerOverrides.Nearest;
            if (mipmap.HasValue) _samplerOverrides[i] |= SamplerOverrides.Mipmap;
            bool changed = false;
            if (clamp != null && _clamp[i] != clamp.Value) { _clamp[i] = clamp.Value; changed = true; }
            if (nearest != null && _nearest[i] != nearest.Value) { _nearest[i] = nearest.Value; changed = true; }
            if (mipmap != null && _mipmap[i] != mipmap.Value) { _mipmap[i] = mipmap.Value; changed = true; }
            if (!changed) return false;
            _samplerWish[i] = true;
            _samplerQ.Enqueue(i);
            _samplerAsks++;
            return true;
        }
    }

    /// <summary>The sampler state a <c>.txi</c> or a filter override asked for, and whether the bracket still
    /// owes it. <see cref="_mipmap"/> starts true because that is <c>CAurTextureBasic</c>'s own default
    /// (<c>+0xe4</c>, set in its constructor).</summary>
    private static readonly bool[] _nearest = new bool[MaxSlots];
    private static readonly bool[] _mipmap = new bool[MaxSlots];
    private static readonly bool[] _samplerWish = new bool[MaxSlots];
    /// <summary>The sampler axes an object set through <see cref="RequestSampler"/>, which the texture's own
    /// <c>.txi</c> does not overwrite when the slot loads again.</summary>
    [Flags]
    private enum SamplerOverrides : byte { Clamp = 1, Nearest = 2, Mipmap = 4 }
    /// <summary>Per slot: which axes <see cref="RequestSampler"/> has set. Cleared when the slot is made.</summary>
    private static readonly SamplerOverrides[] _samplerOverrides = new SamplerOverrides[MaxSlots];
    private static readonly Queue<int> _samplerQ = new();
    private static long _samplerAsks, _samplerDone;

    /// <summary>What this texture's alpha MEANS, so a draw can be classified opaque, alpha-tested or blended
    /// without the engine's memoised <c>GetIsOpaque</c> verdicts or the GL internal format, both of which lie.
    /// <see cref="TexCoverage.Unknown"/> until the decode has run: a caller keeps its conservative guess and is
    /// told again at arrival, when the landing marks every dependent part. Lock-free, like the other draw reads.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static TexCoverage Coverage(TexId id) => Valid(id) ? _cov[id.Index] : TexCoverage.Unknown;

    /// <summary>Decoded alpha hole (<c>a &lt;= 51</c>) and graded (<c>51 &lt; a &lt; 245</c>) fractions in
    /// <c>[0, 1]</c> alongside <see cref="Coverage"/>. Returns <c>false</c> while <see cref="TexCoverage.Unknown"/>
    /// or invalid.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool MaskStats(TexId id, out float holes, out float graded)
    {
        if (!Valid(id) || _cov[id.Index] == TexCoverage.Unknown)
        {
            holes = 0f; graded = 0f;
            return false;
        }
        int i = id.Index;
        holes = _holes[i] * (1f / 255f);
        graded = _graded[i] * (1f / 255f);
        return true;
    }
    /// <summary>Did this texture's <c>.txi</c> name a <c>bumpyshinytexture</c>? False until the decode has run,
    /// re-asked at arrival through the same dependent edge as <see cref="Coverage"/>. This is the engine's own
    /// water term: <c>Scene::AddPartsTreeToDrawBuckets</c> @0x460880 tests <c>Material::HasBumpyShinyMap</c>
    /// (under <c>g_nEnableBumpyWater</c>) before the blend pair, off the diffuse's <c>.txi</c> and nothing else.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool BumpyShiny(TexId id) => Valid(id) && _bumpyShiny[id.Index];

    /// <summary>Does this texture's <c>.txi</c> declare an environment map? The engine's material would
    /// answer <c>HasEnvMap</c> for it, and <c>PartTriMesh::Draw</c> @0x4513d0 would route the part into the
    /// environment-mapped branch, where the diffuse alpha is REFLECTIVITY rather than coverage.</summary>
    internal static bool EnvMapped(TexId id) => Valid(id) && _envMap[id.Index];
    /// <summary>The slot's resref, for a log or a diagnostic line.</summary>
    internal static string ResrefOf(TexId id) => Valid(id) ? _resref[id.Index] ?? "" : "";

    // ---- dependents: arrival dirties the records that drew the stand-in ----

    /// <summary>Note that part record <paramref name="part"/> draws this texture, so its arrival marks the record
    /// <see cref="Dirty.Texture"/>. Only recorded while the slot is still loading -- a resident or failed slot has
    /// nothing left to announce -- which bounds the list to the parts enrolled before the upload landed, and is
    /// what lets the staging walk never re-resolve a texture. Game thread.</summary>
    internal static void AddDependent(TexId id, int part)
    {
        if ((uint)part >= SceneDb.MaxParts)
        {
            _depRefused++;
            if (LoudOnce("deppart"))
                _log?.Always($"TexRegistry: refuses part {part} as a texture dependent -- the part table holds "
                    + $"{SceneDb.MaxParts}. A caller is handing out indices that are not part records");
            return;
        }
        lock (_lock)
        {
            int i = id.Index;
            if (!Valid(id) || (_state[i] != TexState.Loading && !(_state[i] == TexState.Resident && _handle[i] == 0 && _samplerWish[i]))) return;
            DepDedupState d = _depDedup;
            if (!d.Seen.Add(DepKey(i, part))) return;
            int e;
            if (d.Free >= 0) { e = d.Free; d.Free = d.Next[e]; }
            else
            {
                if (d.Used >= d.Part.Length)
                {
                    if (d.Part.Length >= MaxDeps)
                    {
                        d.Seen.Remove(DepKey(i, part));
                        _depOverflow++;
                        if (LoudOnce("deps"))
                            _log?.Always($"TexRegistry: the {MaxDeps}-edge dependent pool is FULL -- part {part} will not "
                                + "be told when its texture arrives and keeps the white stand-in until something else "
                                + "dirties it");
                        return;
                    }
                    int grown = Math.Min(d.Part.Length * 2, MaxDeps);
                    Array.Resize(ref d.Part, grown);
                    Array.Resize(ref d.Next, grown);
                }
                e = d.Used++;
            }
            d.Part[e] = part; d.Next[e] = _depHead[i]; _depHead[i] = e;
        }
    }

    /// <summary>Tell every dependent part and drop the list. Game thread (it writes <see cref="SceneDb"/>);
    /// caller holds <see cref="_lock"/>. Called once per slot, at arrival, remint, or failure.</summary>
    private static void MarkDependents(int i)
    {
        DepDedupState d = _depDedup;
        for (int e = _depHead[i]; e >= 0;)
        {
            int next = d.Next[e];
            int part = d.Part[e];
            d.Seen.Remove(DepKey(i, part));
            if ((uint)part < SceneDb.MaxParts && SceneDb.Parts.LiveAt(part))
            { SceneDb.Parts.Mark(part, Dirty.Texture); _marks++; }
            d.Next[e] = d.Free; d.Free = e;
            e = next;
        }
        _depHead[i] = -1;
    }

    private static void FreeDeps(int i)
    {
        DepDedupState d = _depDedup;
        for (int e = _depHead[i]; e >= 0;)
        {
            int next = d.Next[e];
            d.Seen.Remove(DepKey(i, d.Part[e]));
            d.Next[e] = d.Free; d.Free = e;
            e = next;
        }
        _depHead[i] = -1;
    }

    // ---- loud, once per cause ----

    /// <summary>Is this the first time <paramref name="cause"/> has been seen? A gate rather than a
    /// message-taking helper so the interpolated string is never BUILT for a cause already logged -- which,
    /// on the table-full path, was two allocations per acquire for the rest of the session.</summary>
    private static bool LoudOnce(string cause)
    {
        lock (_loudOnce) return _loudOnce.Add(cause);
    }

    /// <summary>Is this the first "did not load" line for <paramref name="resref"/> this session?</summary>
    private static bool LoadFailedOnce(string resref) => LoudOnce($"tex:{resref}");

    /// <summary>The session says each cause once more, whatever a boot self-check already said.</summary>
    internal static void SessionBegins()
    {
        lock (_loudOnce) _loudOnce.Clear();
        _cubeCache.ByName.Clear();
        _urg.SyncLoads = 0;
        _urg.UrgentPromotions = 0;
    }

    /// <summary>The <c>[alloy]</c> period line.</summary>
    internal static string Note()
    {
        int live;
        long residentBytes, idleBytes, peakBytes;
        lock (_lock)
        {
            live = cxrs_tex_live(_tbl);
            residentBytes = cxrs_tex_resident_bytes(_tbl);
            idleBytes = cxrs_tex_idle_bytes(_tbl);
            peakBytes = cxrs_tex_peak_bytes(_tbl);
        }
        return $"texreg: {live} textures ({residentBytes / (1 << 20)} MiB held, {idleBytes / (1 << 20)} MiB idle"
             + $", {peakBytes / (1 << 20)} MiB peak), {_acquires} acquires ({_hits} shared), {_uploads} uploaded"
             + $", {_mints} handles, {_marks} arrival marks, {_evicted} evicted, {_reloads} reloaded"
             + $", {_previews} previews first ({Workers} decode workers), {CycleNote()}{ArturoNote()}"
             + (_urg.SyncLoads == 0 && _urg.UrgentPromotions == 0 ? "" : $", {_urg.SyncLoads} sync, {_urg.UrgentPromotions} urgent")
             + (_failed == 0 ? "" : $", {_failed} FAILED (white stand-in)")
             + (_full == 0 ? "" : $", {_full} REFUSED (table full)")
             + (_samplerAsks == 0 ? "" : $", {_samplerDone}/{_samplerAsks} sampler change(s) applied")
             + (_covUnknown == 0 ? "" : $", {_covUnknown} landed with coverage UNDECIDED")
             + (_bumpyShinySeen == 0 ? "" : $", {_bumpyShinySeen} name a bumpyshiny map (water)")
             + (_envMapSeen == 0 ? "" : $", {_envMapSeen} name an env map")
             + (_depOverflow + _depRefused == 0 ? "" : $", {_depOverflow} dependents LOST, {_depRefused} REFUSED");
    }

    /// <summary>Resident slots whose coverage the decode could not decide: a draw classified against them
    /// keeps the conservative (blended) guess for ever, so the number has to be visible.</summary>
    private static long _covUnknown;

    /// <summary>Textures whose <c>.txi</c> named a bumpy-shiny map, i.e. the ones that make their parts
    /// water. Visible because "the water shader does not run" is a question about this number first.</summary>
    private static long _bumpyShinySeen, _envMapSeen;
}
