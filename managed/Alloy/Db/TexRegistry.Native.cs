using System;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>The registry's slots as Rust lends them (<c>cx_core::graphics::tex_slots</c>, which says what each column holds,
/// who writes it and why it may be read without the lock). C# writes the watches, the inbox, and the counts of what it does
/// itself, and nothing else.</summary>
internal static unsafe partial class TexRegistry
{
    /// <summary>The registry's numbers (<c>Head</c> in <c>tex_slots/shared.rs</c>; 256 bytes).</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct SlotsHead
    {
        public int TableSerial, InvalidateSerial, CoverageSerial, High, Live, IdleHead, IdleTail, Graves, Dying, Sampler, Cycling, Emptied,
            CovChanged, StreamChanged, MaskLanded, Inbox;
        public long ResidentBytes, IdleBytes, PeakBytes;
        public long Acquires, Hits, Uploads, Failed, Retired, Reloads, Marks, Full, Mints, Previews, SamplerAsks, SamplerDone, CovUnknown, BumpySeen,
            EnvSeen, DepOverflow, DepRefused, HandlesDropped, Promotions, SyncLoads, Worn;
    }

    /// <summary>A part left for the slot's list of those that wait for it.</summary>
    private readonly record struct WaitingPart(TexId Id, int Part);

    /// <summary>Where each column is (<c>SharedView</c>), in Rust's order.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct SlotsView
    {
        public SlotsHead* Head;
        public uint* Gen, Revision;
        public int* Refs;
        public long* Bytes;
        public uint* Name;
        public ulong* Handle;
        public byte* Pend;
        public TexState* State;
        public bool* Detached, Preview;
        public TexKind* Kind, Asked;
        public bool* Cuts;
        public TexCoverage* Coverage;
        public byte* Holes, Graded;
        public bool* Bumpy, EnvMap;
        public ushort* PltLayers;
        public bool* Clamp, Nearest, Mipmap, Wish;
        public SamplerAxes* Overrides;
        public byte* TxiBlend;
        public bool* TxiDecal, Flipbook, Ripple, Urgent, Busy, BusyUrgent;
        public byte* Attempts;
        public bool* MaskWatch;
        public byte* StreamWatch;
        public bool* ResetSource, MeanOk;
        public float* MeanR, MeanG, MeanB;
        public WaitingPart* Inbox;
    }

    /// <summary>The words of a sampler, a bit each: what is set, or which of them a caller speaks of.</summary>
    [Flags]
    private enum SamplerAxes : byte { None, Clamp = 1, Nearest = 2, Mipmap = 4 }

    [StructLayout(LayoutKind.Sequential)]
    private struct SlotAcquired { public TexId Id; public byte Offer, Refused, Fresh; }

    [StructLayout(LayoutKind.Sequential)]
    private struct SlotImage
    {
        public ulong Handle;
        public long Bytes;
        public uint Name;
        public ushort PltLayers;
        public TexCoverage Cov;
        public byte Holes, Graded;
        public bool Bumpy, EnvMap;
    }

    private enum SlotArrival : byte { Stale, File, FileUrgent }

    private enum SlotReset : byte { Untouched, Retired, Reloads, Queue }

    [StructLayout(LayoutKind.Sequential)]
    private struct SlotBusyDue { public TexId Id; public byte Urgent; }

    [StructLayout(LayoutKind.Sequential)]
    private struct SlotWish { public int Slot; public uint Name; public SamplerAxes Sampler; }

    [StructLayout(LayoutKind.Sequential)]
    private struct FlipbookGrid { public int NumX, NumY; public float Fps; }

    [StructLayout(LayoutKind.Sequential)]
    private struct FlipbookStep { public nint Sheet; public int Slot; public uint Name; public int Frame; }

    [StructLayout(LayoutKind.Sequential)]
    private struct RippleDue { public nint Ripple; public int Slot; public uint Name; public int Wave, Warp; }

    [DllImport("cxrs")] private static extern ulong cxrs_tex_key_of(char* chars, int len, int cell);
    [DllImport("cxrs")] private static extern void cxrs_tex_resref_fold(char* chars, int charLen, byte* dst, int dstLen, int maxBytes);

    // Every call below is made under _lock. None waits or calls back; one that may walk the table lets the GC run beside it.
    [DllImport("cxrs")] private static extern int cxrs_slots_view(SlotsView* view, int viewBytes, int headBytes);
    [DllImport("cxrs")] private static extern void cxrs_slots_acquire(char* name, int len, int cell, TexKind kind, int cuts, long nowMs, SlotAcquired* o);
    [DllImport("cxrs")] private static extern int cxrs_slots_forget(char* name, int len, int cell);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_slots_release(uint id);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_slots_retire(int i);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_slots_detach(int i);
    [DllImport("cxrs")] private static extern int cxrs_slots_module_edge(int* detached);
    [DllImport("cxrs")] private static extern SlotReset cxrs_slots_reset(int i);
    [DllImport("cxrs")] private static extern int cxrs_slots_short(int want);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_slots_located(int i, TexKind kind, int flight);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_slots_set_pend(int i, byte pend);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_slots_txi_words(int i, SamplerAxes sampler);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_slots_txi_material(int i, byte blend, int decal);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_slots_worker_txi(int i, SamplerAxes sampler, byte blend, int decal);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_slots_set_mean(uint id, uint revision, System.Numerics.Vector3* mean);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_slots_retry_failed(uint id, long nowMs);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_slots_promote(uint id, long nowMs);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_slots_urgent_done(int i);
    [DllImport("cxrs"), SuppressGCTransition] private static extern SlotArrival cxrs_slots_arrive(uint id, uint revision, uint name, ulong handle, int failed, int preview);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_slots_arrive_now(uint id, uint revision, uint name, ulong handle, SamplerAxes sampler);
    [DllImport("cxrs")] private static extern void cxrs_slots_land(uint id, SlotImage* image);
    [DllImport("cxrs")] private static extern void cxrs_slots_land_preview(uint id, SlotImage* image);
    [DllImport("cxrs")] private static extern void cxrs_slots_fail(int i, long retryAt);
    [DllImport("cxrs")] private static extern void cxrs_slots_tell(int i);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_slots_drop_handle(int i);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_slots_end_busy(int i);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_slots_wait_busy(uint id, uint revision, int urgent, long nowMs);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_slots_busy_waiting();
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_slots_next_busy(int* at, long nowMs, SlotBusyDue* o);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_slots_request_sampler(uint id, SamplerAxes which, SamplerAxes sampler);
    [DllImport("cxrs")] private static extern int cxrs_slots_next_wish(int* left, SlotWish* o);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_slots_wish_again(int i, uint name);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_slots_take_copy(int i, uint name, uint copy, ulong handle, ulong old);
    [DllImport("cxrs")] private static extern int cxrs_slots_file_flipbook(uint id, uint revision, FlipbookGrid grid, nint sheet);
    [DllImport("cxrs")] private static extern int cxrs_slots_next_flipbook(int* at, float dt, FlipbookStep* o);
    [DllImport("cxrs")] private static extern int cxrs_slots_flipbooks_running();
    [DllImport("cxrs")] private static extern int cxrs_slots_file_ripple(uint id, uint revision, nint ripple);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_slots_rippling();
    [DllImport("cxrs")] private static extern int cxrs_slots_next_ripple(int* at, float dt, RippleDue* o);
    [DllImport("cxrs")] private static extern int cxrs_slots_ripples_running();
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_slots_take_coverage(int* o, int cap);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_slots_take_stream(TexId* o, int cap);
    [DllImport("cxrs"), SuppressGCTransition] private static extern uint cxrs_slots_next_grave();
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_slots_take_dying(ulong* o, int cap);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_slots_next_emptied();
    [DllImport("cxrs")] private static extern void cxrs_slots_take_inbox();
    [DllImport("cxrs")] private static extern void cxrs_slots_trim(long bytes);
    [DllImport("cxrs")] private static extern long cxrs_slots_trim_idle();
    [DllImport("cxrs")] private static extern int cxrs_slots_context_lost(int* reload, int cap);
    [DllImport("cxrs")] private static extern int cxrs_slots_rewind_to(int mark);

    private static readonly SlotsView _view = View();
    /// <summary>The registry's numbers, in place. The serials move with a release after what they speak for, so they are read
    /// with <see cref="System.Threading.Volatile"/>; everything else is read under <see cref="_lock"/> or on the game thread.</summary>
    private static readonly SlotsHead* _h = _view.Head;
    private static readonly Lent<uint> _gen = new(_view.Gen, MaxSlots), _revision = new(_view.Revision, MaxSlots);
    private static readonly Lent<int> _refs = new(_view.Refs, MaxSlots);
    private static readonly Lent<long> _bytes = new(_view.Bytes, MaxSlots);
    private static readonly Lent<TexState> _state = new(_view.State, MaxSlots);
    private static readonly Lent<bool> _detached = new(_view.Detached, MaxSlots);
    /// <summary>One of <see cref="PendNone"/>, <see cref="PendWaiting"/> and <see cref="PendFlight"/>.</summary>
    private static readonly Lent<byte> _pend = new(_view.Pend, MaxSlots);
    /// <summary>What the resource tables resolved the slot to, and the kind it was asked for, from which a reset resolves again.</summary>
    private static readonly Lent<TexKind> _kind = new(_view.Kind, MaxSlots), _requestedKind = new(_view.Asked, MaxSlots);
    /// <summary>The image's name and its resident bindless handle; 0 until the upload lands.</summary>
    private static readonly Lent<uint> _name = new(_view.Name, MaxSlots);
    private static readonly Lent<ulong> _handle = new(_view.Handle, MaxSlots);
    /// <summary>The slot's name and handle are its PREVIEW (the mip tail from 64 px down, <see cref="LandPreview"/>):
    /// drawable, but the slot is still <see cref="TexState.Loading"/> and the full chain replaces it in <see cref="Land"/>.</summary>
    private static readonly Lent<bool> _preview = new(_view.Preview, MaxSlots);
    /// <summary>What the slot's alpha channel MEANS, for the draw classification. Derived from the DECODED
    /// pixels on the worker, once, and kept across a context loss: it is a property of the content, not of
    /// the name it was uploaded under.</summary>
    private static readonly Lent<TexCoverage> _cov = new(_view.Coverage, MaxSlots);
    /// <summary>Quantized alpha hole (<c>a &lt;= 51</c>) and graded (<c>51 &lt; a &lt; 245</c>) fractions in
    /// <c>[0, 255]</c>, kept alongside <see cref="_cov"/> across context loss.</summary>
    private static readonly Lent<byte> _holes = new(_view.Holes, MaxSlots), _graded = new(_view.Graded, MaxSlots);
    /// <summary>The layers a PLT uses (<see cref="PltImage.LayerMask"/>), 0 until it is decoded.</summary>
    private static readonly Lent<ushort> _pltLayers = new(_view.PltLayers, MaxSlots);
    /// <summary>The slot's <c>.txi</c> named a <c>bumpyshinytexture</c> (<c>Material::HasBumpyShinyMap</c>), or an
    /// <c>envmaptexture</c> (<c>Material::HasEnvMap</c> @0x5c6180). Content, like <see cref="_cov"/>.</summary>
    private static readonly Lent<bool> _bumpyShiny = new(_view.Bumpy, MaxSlots), _envMap = new(_view.EnvMap, MaxSlots);
    /// <summary>The slot's sampler words. <see cref="_clamp"/> is staged into the PLT flag word too, because
    /// <c>cx_plt.glsl</c> does its own addressing; <see cref="_mipmap"/> starts true, <c>CAurTextureBasic</c>'s own default
    /// (<c>+0xe4</c>, set in its constructor).</summary>
    private static readonly Lent<bool> _clamp = new(_view.Clamp, MaxSlots), _nearest = new(_view.Nearest, MaxSlots), _mipmap = new(_view.Mipmap, MaxSlots);
    /// <summary>The bracket still owes the slot's image the sampler above, or a handle.</summary>
    private static readonly Lent<bool> _samplerWish = new(_view.Wish, MaxSlots);
    /// <summary>A diffuse of a part whose alpha cuts it, which earns <see cref="MipChain"/>.</summary>
    private static readonly Lent<bool> _cuts = new(_view.Cuts, MaxSlots);
    private static readonly Lent<byte> _txiBlend = new(_view.TxiBlend, MaxSlots);
    private static readonly Lent<bool> _txiDecal = new(_view.TxiDecal, MaxSlots), _flipbook = new(_view.Flipbook, MaxSlots), _ripple = new(_view.Ripple, MaxSlots);
    /// <summary>An urgent job is queued for the slot; a busy retry waits for it, and whether that one goes the urgent way.</summary>
    private static readonly Lent<bool> _urgentQueued = new(_view.Urgent, MaxSlots), _busy = new(_view.Busy, MaxSlots), _busyUrgent = new(_view.BusyUrgent, MaxSlots);
    /// <summary>Slots a reset reloaded whose next located file is still to be named on a <c>texreset:</c> line.</summary>
    private static readonly Col<bool> _resetSource = new(_view.ResetSource, MaxSlots);
    /// <summary>Slots whose next landing or failure changes what a caster masks with: a reset's reloads, and the
    /// diffuse a material reset named afresh. Cleared when it lands, fails or retires.</summary>
    private static readonly Col<bool> _maskWatch = new(_view.MaskWatch, MaxSlots);
    /// <summary>Normal streaming shadow-caster mask watches (separate from explicit runtime override resets):
    /// mode 1 notifies only when the texture brings alpha/coverage changes or replaces a preview; mode 2 notifies
    /// on any arrival (blended, faded, coverage, or content casters).</summary>
    private static readonly Col<byte> _streamWatch = new(_view.StreamWatch, MaxSlots);
    private static readonly Lent<bool> _meanOk = new(_view.MeanOk, MaxSlots);
    private static readonly Lent<float> _meanR = new(_view.MeanR, MaxSlots), _meanG = new(_view.MeanG, MaxSlots), _meanB = new(_view.MeanB, MaxSlots);

    private static SlotsView View()
    {
        SlotsView v;
        if (cxrs_slots_view(&v, sizeof(SlotsView), sizeof(SlotsHead)) == 0)
            throw new InvalidOperationException("the texture registry's columns are laid out otherwise in Rust");
        return v;
    }

    private static SamplerAxes Axes(bool clamp, bool nearest, bool mipmap)
        => (clamp ? SamplerAxes.Clamp : 0) | (nearest ? SamplerAxes.Nearest : 0) | (mipmap ? SamplerAxes.Mipmap : 0);

    private static System.Numerics.Vector3 MeanAt(int i) => new(_meanR[i], _meanG[i], _meanB[i]);

    /// <summary>Lets go of what C# keeps by slot number for each slot whose tenant or image just went. Called before
    /// <see cref="_lock"/> is let go by whoever made a call that may empty a slot.</summary>
    private static void SweepLocked()
    {
        while (_h->Emptied != 0)
        {
            int i = cxrs_slots_next_emptied();
            _src.Loc[i] = default; _src.LooseStamp[i] = 0;
        }
    }
}
