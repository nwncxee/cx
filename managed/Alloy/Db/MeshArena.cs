using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>
/// <b>Alloy's one model-space vertex arena.</b> A distinct mesh is uploaded ONCE and every part that
/// instances it draws that one range, placed by the matrix <c>GobXform</c> composes. Range ids are refcounted
/// and identity is CONTENT; a range's place comes from a virtual block (<see cref="Place"/>), and
/// <see cref="Pump"/> is the one place a device buffer is touched.
/// </summary>
public static unsafe partial class MeshArena
{
    /// <summary>Which vertex layout a range lives in. One VBO and one VAO each. The two <c>Uv</c> formats also
    /// carry the MDL's UV sets 1..3, and only a mesh that has one lives there, so no other mesh pays the stride.</summary>
    public enum Fmt : byte { Static = 0, Skinned = 1, StaticUv = 2, SkinnedUv = 3 }

    internal const int Formats = 4;
    /// <summary>Floats per vertex, per format: pos3 nrm3 uv2 chart2, plus a packed bone-index word and four
    /// weights for the skinned pair, then UV sets 1..3 (2 floats each) for the <c>Uv</c> pair, and LAST in all of
    /// them a packed tangent word and a packed vertex-paint word -- two words rather than five floats.</summary>
    private static readonly int[] StrideOf = { 12, 17, 18, 23 };

    /// <summary>Is <paramref name="f"/> one of the two skinned layouts?</summary>
    internal static bool IsSkinned(Fmt f) => f is Fmt.Skinned or Fmt.SkinnedUv;
    /// <summary>Does <paramref name="f"/> carry UV sets 1..3?</summary>
    internal static bool CarriesUvSets(Fmt f) => f >= Fmt.StaticUv;
    /// <summary>The layout a mesh lives in: skinned or not, with UV sets 1..3 or not.</summary>
    internal static Fmt FormatFor(bool skinned, bool uvSets) => (Fmt)((skinned ? 1 : 0) + (uvSets ? 2 : 0));
    /// <summary>Float index of UV set 1 in a <c>Uv</c> format; sets 2 and 3 follow it, right before the packed words.</summary>
    internal static int UvSetWord(Fmt f) => StrideOf[(int)f] - 8;
    /// <summary>Does <paramref name="m"/> carry any of UV sets 1..3? Vanilla uploads each one whose pool exists
    /// (<c>VertexPrimitiveFlat::SetupArrays</c> @0x458920) at <c>vTcIn1..3</c>, for a content shader to read.</summary>
    internal static bool HasUvSets(MeshDef m) => m.Uv[1].Length != 0 || m.Uv[2].Length != 0 || m.Uv[3].Length != 0;
    /// <summary>Four empty sections, each over <see cref="VertCap"/> vertices once its block is made.</summary>
    private static Section[] NewSections()
    {
        int cap = VertCap;
        var s = new Section[Formats];
        for (int f = 0; f < Formats; f++) s[f] = new Section(StrideOf[f]) { Cap = cap };
        return s;
    }

    private static int VertCap => _live.VertCapOverride ?? MaxVerts;

    /// <summary>Float index of the packed tangent word, which is the second-to-last of either format: the
    /// two packed words sit after the format's own streams, so <see cref="Fmt.Skinned"/>'s bone slots and
    /// weights keep the offsets they have always had.</summary>
    internal static int TanWord(Fmt f) => StrideOf[(int)f] - 2;
    /// <inheritdoc cref="TanWord"/>
    internal static int PaintWord(Fmt f) => StrideOf[(int)f] - 1;
    /// <summary>Bytes one vertex of <paramref name="f"/> occupies -- the stride every attribute is bound at.</summary>
    internal static int StrideBytes(Fmt f) => StrideOf[(int)f] * 4;

    /// <summary>Hard ceiling on vertices one format's section may hold (32M x 48 B = 1.5 GiB static virtual space,
    /// grown on demand in capped steps). Sized so heavy 8M-triangle city areas with tiles, placeables, and charted copies
    /// never exhaust the arena or starve GUI quads. <see cref="SoftVerts"/> still drives idle-model eviction.</summary>
    private const int MaxVerts = 1 << 25;
    /// <summary>Soft vertex watermark (8M verts = 384 MiB static) used by <see cref="Short"/> and <see cref="AboveShare"/>
    /// to evict idle models from previous areas without capping a single massive area.</summary>
    private const int SoftVerts = 1 << 23;
    /// <summary>Maximum vertex growth increment once a mirror passes this size (2M verts = 96 MiB static), avoiding
    /// multi-hundred-MiB 2x jumps in RAM and VRAM on 8 GiB GPUs.</summary>
    private const int MaxVertStep = 1 << 21;
    /// <summary>Hard ceiling on indices the shared element arena may hold (128M x 2 B = 256 MiB, grown on demand).</summary>
    private const int MaxIndices = 128 << 20;
    /// <summary>Soft index watermark (64M indices = 128 MiB) used for idle-model eviction.</summary>
    private const int SoftIndices = 64 << 20;
    /// <summary>Maximum index growth increment once the element mirror passes this size (16M indices = 32 MiB).</summary>
    private const int MaxIdxStep = 16 << 20;
    /// <summary>A mesh past this cannot be addressed by a 16-bit index. The engine's own vertex count is a
    /// <c>ushort</c> (<c>MdlNodeTriMesh+0x284</c>), so no model file reaches it.</summary>
    private const int MaxMeshVerts = 65536;
    private const int LogCap = 8;

    /// <summary>Smaller per-section vertex ceiling for self-checks only, applied on the next <see cref="ResetForCheck"/>.</summary>
    internal static int? VertCapOverrideForCheck { get => _live.VertCapOverride; set => _live.VertCapOverride = value; }

    /// <summary>The same for the element store and for the range table.</summary>
    internal static int? IdxCapOverrideForCheck { get => _live.IdxCapOverride; set => _live.IdxCapOverride = value; }
    /// <inheritdoc cref="IdxCapOverrideForCheck"/>
    internal static int? RangeCapOverrideForCheck { get => _live.RangeCapOverride; set => _live.RangeCapOverride = value; }

    private static ExtenderLog? _log;
    private static readonly object _gate = new();

    /// <summary>Why a mesh has no range. Counted and named on the period line, never a quiet hole.</summary>
    internal enum Refusal : byte { None, Empty, TooManyVerts, Section, Elements, Table, Again, NoBlock }
    private static readonly string[] RefusalName = { "none", "empty", "verts-over-64k", "section-full", "element-full", "table-full", "again-unchanged", "no-virtual-block" };

    private const byte ReleaseZero = 2, ReleaseOver = 3;

    /// <summary>Live (refcount &gt; 0) vertex and index element counts across the arena, updated synchronously on
    /// 0↔1 refcount transitions so <see cref="Short"/> and <see cref="AboveShare"/> react immediately when
    /// <see cref="DrawRecipe"/> evicts idle models before GPU flight finishes, plus the reclaim epoch and check cap.</summary>
    private sealed class LiveUsageState
    {
        public long Indices;
        public readonly long[] Verts = new long[Formats];
        /// <summary>Bumped ONLY when placements are returned to a virtual block (<see cref="GiveBack"/>) or the arena
        /// resets: retrying a space-refused mesh before this moves cannot fit and would only re-hash.</summary>
        public int ReclaimEpoch = 1;
        public int? VertCapOverride, IdxCapOverride, RangeCapOverride;
    }

    private static readonly LiveUsageState _live = new();

    private static void LiveDelta(in Range rr, int sign)
    {
        _live.Verts[(int)rr.Format] += (long)sign * rr.NV;
        _live.Indices += (long)sign * ((long)rr.Cnt0 + rr.Cnt1 + rr.Cnt2);
    }

    /// <summary>True when the shared element arena or any vertex section has less than a <paramref name="share"/>-th
    /// of its soft watermark free across live (refcount &gt; 0) ranges.</summary>
    internal static bool Short(int share)
    {
        if (share <= 0) return false;
        lock (_gate)
        {
            long idxLim = Math.Min(_idx.Cap, SoftIndices);
            if (_live.Indices > idxLim - idxLim / share) return true;
            for (int f = 0; f < Formats; f++)
            {
                long vLim = Math.Min(_sect[f].Cap, SoftVerts);
                if (_live.Verts[f] > vLim - vLim / share) return true;
            }
            return false;
        }
    }

    /// <summary>True when live element or vertex occupancy exceeds <c>soft / keepShare</c>, used at area edges to
    /// trim idle models behind the loading screen.</summary>
    internal static bool AboveShare(int keepShare)
    {
        if (keepShare <= 0) return false;
        lock (_gate)
        {
            long idxLim = Math.Min(_idx.Cap, SoftIndices);
            if (_live.Indices > idxLim / keepShare) return true;
            for (int f = 0; f < Formats; f++)
            {
                long vLim = Math.Min(_sect[f].Cap, SoftVerts);
                if (_live.Verts[f] > vLim / keepShare) return true;
            }
            return false;
        }
    }

    internal static int HeldPastEvictionForCheck => _heldPastEviction;

    internal static (long Indices, long Verts) LiveUsageForCheck(Fmt f)
    {
        lock (_gate) return (_live.Indices, _live.Verts[(int)f]);
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeParked
    {
        public long Stamp;
        public ulong Va, Ia0, Ia1, Ia2;
        public byte Fmt;
        private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeParkOutcome
    {
        public byte Immediate, NeedAsk;
        private byte _p0, _p1;
        public int AskGen;
    }

    [DllImport("cxrs")] private static extern IntPtr cxrs_arena_book_new();
    [DllImport("cxrs")] private static extern void cxrs_arena_book_reset(IntPtr b);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_arena_book_high(IntPtr b);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_arena_book_live_count(IntPtr b);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_arena_book_holders(IntPtr b);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_arena_book_over_released(IntPtr b);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_arena_book_collisions(IntPtr b);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_arena_book_dyn_overflow(IntPtr b);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_arena_book_reset_dyn_overflow(IntPtr b);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_arena_book_is_live(IntPtr b, int id);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_arena_book_refs(IntPtr b, int id);
    [DllImport("cxrs"), SuppressGCTransition] private static extern uint cxrs_arena_book_gen(IntPtr b, int id);
    [DllImport("cxrs"), SuppressGCTransition] private static extern ulong cxrs_arena_book_content(IntPtr b, int id);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_arena_book_lookup_content(IntPtr b, ulong c1, ulong c2, int nVerts, int nIndices);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_arena_book_lookup_key(IntPtr b, ulong c1);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_arena_book_add_ref(IntPtr b, int id);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_arena_book_alloc_slot(IntPtr b, uint* genOut);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_arena_book_abort_slot(IntPtr b, int id);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_arena_book_commit_content(IntPtr b, int id, ulong c1, ulong c2, int nVerts, int nIndices);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_arena_book_release(IntPtr b, int id);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_arena_book_pending_free_len(IntPtr b);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_arena_book_drain_frees(IntPtr b, uint* dst, int cap);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_arena_book_enqueue_dyn_dirty(IntPtr b, int id);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_arena_book_dyn_dirty_len(IntPtr b);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_arena_book_drain_dyn_dirty(IntPtr b, uint* dst, int cap);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_arena_book_flight_parked_len(IntPtr b);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_arena_book_flight_by_hand(IntPtr b);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_arena_book_flight_now(IntPtr b);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_arena_book_flight_set_hand(IntPtr b, long now, long done);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_arena_book_flight_clear_asks(IntPtr b);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_arena_book_flight_park(
        IntPtr b, long stamp, byte fmt, ulong va, ulong ia0, ulong ia1, ulong ia2, NativeParkOutcome* res);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_arena_book_flight_resolve_ask(IntPtr b, int gen, int ran, long* stampOut);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_arena_book_flight_reclaim(IntPtr b, long done, NativeParked* dst, int cap);

    /// <summary>One distinct mesh in the arena: its geometry layout, LOD index runs, own-space bounds,
    /// <see cref="MeshDef"/> key shortcuts, and VMA placements. Liveness, refcounts, content index,
    /// dynamic dirty queue, and in-flight retirement live in Verus-verified <see cref="_book"/>.</summary>
    private struct Range
    {
        internal Fmt Format;
        internal int Base, NV;
        internal nint Off0, Off1, Off2;
        internal int Cnt0, Cnt1, Cnt2;
        /// <summary>Non-zero for a leaf-card level (<see cref="MeshSimplify.LeafGain"/>): a share of the mesh's
        /// cards, which only a draw that can pay the gain back in opacity may take.</summary>
        internal byte Gain1, Gain2;
        internal Vector3 BMin, BMax, Center;
        internal float Radius;
        internal bool Charted;
        /// <summary>This range has been handed to the charter already -- the offer is once per mesh, not once
        /// per frame per instance that draws it.</summary>
        internal bool Offered;
        /// <summary>A seated part the bake may take (<c>AlloyRenderer.DbBakeable</c>) draws this range, so
        /// it is worth charting. Only these are offered: a creature's rigid parts never bake.</summary>
        internal bool Bake;
        /// <summary>At least one static batch-cache entry draws this range, so background LOD arrivals on it
        /// must bump <see cref="StaticLodEpoch"/> while dynamic-only LOD arrivals leave static batches intact.</summary>
        internal bool StaticUsed;
        /// <summary>The <see cref="MeshDef"/> keys that resolve to this range, so the free can take them out
        /// of <see cref="_byMesh"/>, which would otherwise grow for the session and pin every merged mesh's
        /// CPU arrays.</summary>
        internal List<MeshDef>? Keys;
        /// <summary>The placements this range holds: its vertices in its section's block, and one per index
        /// run in the shared element arena's. Given back at the free, which is what reopens the gap.</summary>
        internal ArenaPlace VA, IA0, IA1, IA2;
    }

    private static readonly IntPtr _book = cxrs_arena_book_new();
    private static Range[] _ranges = new Range[1 << 12];
    /// <summary>Reference identity of a <see cref="MeshDef"/> to its range and that range's generation: a
    /// model's mesh is acquired once per instance, and this spares the content hash on every one after the
    /// first. The generation is what makes a recycled range id safe to cache.</summary>
    private static readonly Dictionary<MeshDef, (int Range, uint Gen)> _byMesh = new(ReferenceEqualityComparer.Instance);

    /// <summary>One store the arena places in: the CPU mirror every reader and every upload reads, the
    /// virtual block that places elements in it, how far the placements reach, and the spans the next pump
    /// sends.</summary>
    private abstract class Store<T>(int stride, int pageShift) where T : unmanaged
    {
        internal readonly MirrorPages<T> Mirror = new(stride, pageShift);
        /// <summary>Elements the block holds, which is what it is made over on first use.</summary>
        internal long Cap;
        internal ArenaBlock Block;
        /// <summary>VMA would not give this store a block, which stood Alloy down: asked once, never again.</summary>
        internal bool BlockRefused;
        /// <summary>One past the highest element any placement has reached: how far the mirror and the device
        /// buffer must cover. Only a drained area edge can lower this mark.</summary>
        internal int High;
        internal readonly Spans Dirty = new();

        /// <summary><paramref name="n"/> elements placed at <paramref name="at"/>: the store reaches that far
        /// and the next pump sends exactly those.</summary>
        internal void Placed(int at, int n)
        {
            if (at + n > High) High = at + n;
            Dirty.Add(at, at + n);
        }
    }

    /// <summary>One vertex format's store. <c>Resident</c>: both this format's vertex buffer and the shared
    /// element buffer are uploaded, so the section's geometry is on the device and a range in it can draw.</summary>
    private sealed class Section(int stride) : Store<float>(stride, 19)
    {
        internal bool Resident;
    }

    /// <summary>The shared element store, which every format's ranges index out of.</summary>
    private sealed class ElementState() : Store<ushort>(1, 22)
    {
    }

    private static Section[] _sect = NewSections();
    private static ElementState _idx = new() { Cap = MaxIndices };

    private static int _acquired, _freed, _refused, _logLeft = LogCap;
    private static readonly int[] _refusedBy = new int[RefusalName.Length];
    private static int _heldPastEviction;
    /// <summary>Meshes whose normals came from the parse (<see cref="MeshDef.Normals"/>, already welded and
    /// smoothing-group aware) and meshes that had none -- the arena's half of finding 11: the weld runs once
    /// per distinct mesh at the parse, never once per part at enrolment.</summary>
    private static int _weldedFromParse, _noNormals;
    /// <summary>Bytes the per-part (engine-VDO) path would have held for the same geometry: one copy per
    /// HOLDER rather than one per distinct mesh. The difference is the saving the ticket asks for.</summary>
    private static long _unsharedBytes;
    private static int _epoch = 1;

    // ---------------------------------------------------------------- the published snapshot

    /// <summary>What a draw reads, published as ONE immutable array at every edge that can change an answer (a
    /// new range, a free, an upload, a device loss). The render thread reads this without a
    /// lock while the game thread acquires and releases under <see cref="_gate"/>; nothing a reader holds is
    /// ever written in place (finding 8).</summary>
    private sealed class Pub
    {
        /// <summary>The section this range lives in has its geometry on the device.</summary>
        internal readonly bool Resident;
        internal readonly int Base, Cnt0, Cnt1, Cnt2;
        internal readonly byte Gain1, Gain2;
        internal readonly nint Off0, Off1, Off2;
        internal readonly Vector3 BMin, BMax, Center;
        internal readonly float Radius;
        internal readonly bool Live;
        internal readonly bool StaticUsed;
        /// <summary>The tenant's identity: <see cref="Sig"/> of its content and hand-out generation.</summary>
        internal readonly ulong Sig;
        /// <summary>The vertex layout the range lives in, which is what a caller binds buffers by.</summary>
        internal readonly Fmt Format;

        internal Pub(in Range r, ulong content, uint gen, bool resident)
        {
            Resident = resident; Base = r.Base; Sig = MeshArena.Sig(content, gen); Format = r.Format;
            Cnt0 = r.Cnt0; Cnt1 = r.Cnt1; Cnt2 = r.Cnt2;
            Gain1 = r.Cnt1 > 0 ? r.Gain1 : (byte)0; Gain2 = r.Cnt2 > 0 ? r.Gain2 : (byte)0;
            Off0 = r.Off0; Off1 = r.Off1; Off2 = r.Off2;
            BMin = r.BMin; BMax = r.BMax; Center = r.Center; Radius = r.Radius;
            Live = true;
            StaticUsed = r.StaticUsed;
        }
    }

    /// <summary>One box per range. A box is never mutated, so publishing ONE range is a single reference
    /// store and costs no array copy -- which matters: a full rewrite per acquired mesh would be quadratic in
    /// the area's mesh count.</summary>
    private static volatile Pub?[] _pub = Array.Empty<Pub?>();

    /// <summary>Publish one range's answer. Under <see cref="_gate"/>.</summary>
    private static void PublishOne(int id)
    {
        if (id >= _pub.Length)
        {
            int cap = _pub.Length == 0 ? 1 << 10 : _pub.Length;
            while (cap <= id) cap *= 2;
            var grown = new Pub?[cap];
            Array.Copy(_pub, grown, _pub.Length);
            _pub = grown;
        }
        _pub[id] = Alive(id)
            ? new Pub(in _ranges[id], cxrs_arena_book_content(_book, id), cxrs_arena_book_gen(_book, id), _sect[(int)_ranges[id].Format].Resident)
            : null;
        _epoch++;
    }

    /// <summary>Republish every range: the edges that change every answer at once (an upload, a device
    /// loss). Under <see cref="_gate"/>.</summary>
    private static void Publish()
    {
        int high = cxrs_arena_book_high(_book);
        Pub?[] dst = _pub;
        if (high > dst.Length)
        {
            int cap = dst.Length == 0 ? 1 << 10 : dst.Length;
            while (cap < high) cap *= 2;
            dst = new Pub?[cap];
        }
        for (int i = 1; i < dst.Length; i++)
            dst[i] = i < high && Alive(i)
                ? new Pub(in _ranges[i], cxrs_arena_book_content(_book, i), cxrs_arena_book_gen(_book, i), _sect[(int)_ranges[i].Format].Resident)
                : null;
        _pub = dst;
        _epoch++;
    }

    internal static void Attach(ExtenderLog log) => _log = log;

    /// <summary>The log this arena names its refusals on. Settable so the off-device suite can silence the
    /// per-mesh lines its fixtures would otherwise fill <c>cx.log</c> with.</summary>
    internal static ExtenderLog? Log { get => _log; set => _log = value; }

    /// <summary>Bumped by anything that can change a <see cref="Draw"/> answer (a new range, a free, a
    /// context loss): a cached answer stamped with an older one must re-probe.</summary>
    internal static int Epoch => _epoch;

    /// <summary>Bumped only when freed ranges are actually returned to a virtual block (or the arena resets),
    /// gating retries of refused meshes so unrelated acquires never trigger a retry storm.</summary>
    internal static int ReclaimEpoch => Volatile.Read(ref _live.ReclaimEpoch);

    /// <summary>Distinct meshes RESIDENT right now, tracked with Verus-verified conservation.</summary>
    internal static int MeshCount { get { lock (_gate) return cxrs_arena_book_live_count(_book); } }

    /// <summary>Live holders summed over every range, tracked with Verus-verified refcount conservation.</summary>
    internal static long Holders { get { lock (_gate) return cxrs_arena_book_holders(_book); } }

    /// <summary>Arena bytes the placements occupy -- every vertex section's plus the shared element arena's,
    /// a place PARKED on a submit included, because nothing else may have it yet. A place given back is not,
    /// so an area hop reads as one area once its frees land; the device holds <see cref="HeldBytes"/>.</summary>
    internal static long PlacedBytes
    {
        get
        {
            // the blocks are not thread-safe, and an acquire on the game thread is in one while this reads
            lock (_gate)
            {
                long b = Occupied(_idx.Block) * 2;
                for (int f = 0; f < Formats; f++) b += Occupied(_sect[f].Block) * StrideOf[f] * 4;
                return b;
            }
        }
    }

    /// <summary>Arena bytes the DEVICE holds: both mirrors' reserved length, which is the size each arena buffer is
    /// created at, so a mirror grown since the last pump reads high by the growth. Grow-only, and at or above
    /// <see cref="PlacedBytes"/> by whatever the freed gaps and the untouched tail come to.</summary>
    internal static long HeldBytes
    {
        get
        {
            lock (_gate)
            {
                long b = (long)_idx.Mirror.Reserved * 2;
                for (int f = 0; f < Formats; f++) b += (long)_sect[f].Mirror.Reserved * 4;
                return b;
            }
        }
    }

    /// <summary>Is <paramref name="f"/>'s section on the device? False until the first mesh in that format
    /// has been uploaded.</summary>
    internal static bool Resident(Fmt f) => _sect[(int)f].Resident;

    // ---------------------------------------------------------------- acquire

    /// <summary>The arena range for <paramref name="mesh"/>, uploading it on first use; -1 when it cannot be
    /// held (counted, the first few named in the log). Game thread, cold; a caller for content already held
    /// gets that range with one more reference. <paramref name="skin"/> non-null puts the mesh in
    /// <see cref="Fmt.Skinned"/>, with the bone slots and weights the pose stage pulls at locations 8 and 9.</summary>
    public static int Acquire(MeshDef mesh, SkinDef? skin = null)
    {
        if (mesh == null) return -1;
        bool skinned = skin != null && skin.Bones.Length >= mesh.Positions.Length
                                    && skin.Weights.Length >= mesh.Positions.Length;
        lock (_gate)
        {
            if (_byMesh.TryGetValue(mesh, out (int Range, uint Gen) have))
            {
                if (Alive(have.Range) && cxrs_arena_book_gen(_book, have.Range) == have.Gen)
                {
                    if (IsSkinned(_ranges[have.Range].Format) == skinned)
                    {
                        Take(have.Range, mesh);
                        return have.Range;
                    }
                }
                else _byMesh.Remove(mesh);
            }
            if (mesh.Indices.Length < 3 || mesh.Positions.Length == 0) return Refuse(Refusal.Empty);
            if (mesh.Positions.Length > MaxMeshVerts) return Refuse(Refusal.TooManyVerts);
            // skip the allocating hash + LOD cut until space is actually reclaimed back into a virtual block
            if (mesh.ArenaRefused == _live.ReclaimEpoch) return Refuse(Refusal.Again);
        }

        // The content hash and the LOD cut are the expensive half and touch nothing shared, so they run OFF
        // the lock -- the render thread takes the same one every frame in Pump (finding 7).
        ulong c1 = ContentKey(mesh, skinned ? skin : null, out ulong c2);
        lock (_gate)
        {
            int r = cxrs_arena_book_lookup_content(_book, c1, c2, mesh.Positions.Length, mesh.Indices.Length);
            if (r > 0) { Take(r, mesh); return r; }
        }
        ushort[] i0 = Indices16(mesh);
        MeshOpt.OptimizeIndices(i0, mesh.Positions);
        ushort[]? i1 = null, i2 = null;
        int n1 = 0, n2 = 0;
        bool asyncLod = (_lod.ByHand || !SelfCheckGuard.Enabled) && i0.Length / 3 >= MeshLod.MinTris && MeshLod.On;
        byte g1 = 0, g2 = 0;
        if (!asyncLod)
        {
            CutLods(i0, mesh.Positions, mesh.Uv[0], out i1, out n1, out i2, out n2);
            LeafGains(i0, mesh.Positions, i1, n1, i2, n2, out g1, out g2);
        }
        int id;
        uint gen = 0;
        lock (_gate)
        {
            // a second thread may have filed the same content while this one was simplifying
            int r = cxrs_arena_book_lookup_content(_book, c1, c2, mesh.Positions.Length, mesh.Indices.Length);
            if (r > 0)
            {
                Take(r, mesh);
                return r;
            }
            id = Build(mesh, skinned ? skin : null, c1, c2, i0, i1, n1, i2, n2, g1, g2);
            if (id >= 0)
            {
                gen = cxrs_arena_book_gen(_book, id);
                _byMesh[mesh] = (id, gen);
            }
            else mesh.ArenaRefused = _live.ReclaimEpoch;
        }
        if (asyncLod && id >= 0) QueueLodCut(id, gen, i0, mesh.Positions, mesh.Uv[0]);
        return id;
    }

    /// <summary>Does <paramref name="range"/> live in one of the skinned layouts -- the bone slots and weights
    /// a palette draw reads at locations 8 and 9? False for a range that is gone.</summary>
    internal static bool SkinnedRange(int range)
    {
        if (range < 0) return false;
        Pub?[] pub = _pub;
        if (range < pub.Length)
        {
            Pub? r = pub[range];
            return r != null && r.Live && IsSkinned(r.Format);
        }
        lock (_gate) return Alive(range) && IsSkinned(_ranges[range].Format);
    }

    /// <summary>One more holder, and <paramref name="mesh"/> becomes one of the keys the free takes back.</summary>
    private static void Take(int range, MeshDef mesh)
    {
        bool wasZero = cxrs_arena_book_refs(_book, range) == 0;
        if (cxrs_arena_book_add_ref(_book, range) == 0) return;
        if (wasZero) LiveDelta(in _ranges[range], +1);
        _unsharedBytes += (long)_ranges[range].NV * StrideOf[(int)_ranges[range].Format] * 4;
        ref List<MeshDef>? keys = ref _ranges[range].Keys;
        keys ??= new List<MeshDef>(1);
        if (!keys.Contains(mesh)) keys.Add(mesh);
        _byMesh[mesh] = (range, cxrs_arena_book_gen(_book, range));
    }

    /// <summary>One more holder of <paramref name="range"/> (another object instanced from a placed model).</summary>
    internal static void AddRef(int range)
    {
        lock (_gate)
        {
            bool wasZero = cxrs_arena_book_refs(_book, range) == 0;
            if (cxrs_arena_book_add_ref(_book, range) == 0) return;
            if (wasZero) LiveDelta(in _ranges[range], +1);
            _unsharedBytes += (long)_ranges[range].NV * StrideOf[(int)_ranges[range].Format] * 4;
        }
    }

    /// <summary>Drop one reference; the last one frees the range at the next <see cref="Pump"/>, and its
    /// place goes back to its block only once the submits that could still draw it have passed.</summary>
    public static void Release(int range)
    {
        lock (_gate)
        {
            byte res = cxrs_arena_book_release(_book, range);
            if (res == 0) return;
            if (res == ReleaseOver)
            {
                if (_logLeft-- > 0) _log?.Info($"MeshArena: range {range} released more times than it was taken");
                return;
            }
            if (res == ReleaseZero) LiveDelta(in _ranges[range], -1);
            _unsharedBytes -= (long)_ranges[range].NV * StrideOf[(int)_ranges[range].Format] * 4;
        }
    }

    private static bool Alive(int r) => cxrs_arena_book_is_live(_book, r) != 0;

    /// <summary>The model-cache post-eviction edge (<c>ModelCache.EvictingAfter</c>): runs after <c>TileBuild</c>
    /// and <c>DrawRecipe</c> have released their arena refs for <paramref name="model"/>. Drops the leaving model's
    /// reference-identity shortcuts and counts a leak only when no other live model shares the range yet refs remain.</summary>
    internal static void Forget(ModelDef model)
    {
        lock (_gate)
            foreach (NodeDef n in model.Nodes)
            {
                if (n.Mesh == null || !_byMesh.Remove(n.Mesh, out (int Range, uint Gen) at)) continue;
                if (!Alive(at.Range) || cxrs_arena_book_gen(_book, at.Range) != at.Gen) continue;
                List<MeshDef>? keys = _ranges[at.Range].Keys;
                keys?.Remove(n.Mesh);
                // Another live model's MeshDef still shares this content-deduplicated range.
                if (keys is { Count: > 0 }) continue;
                int refs = cxrs_arena_book_refs(_book, at.Range);
                if (refs <= 0) continue;
                _heldPastEviction++;
                if (_logLeft-- > 0)
                    _log?.Info($"MeshArena: model '{model.Name}' was evicted while {refs} part(s) still draw its mesh");
            }
    }

    /// <summary>Drop reference-identity shortcuts for synthesized merged meshes (e.g. <c>TileBuild</c> plans)
    /// once their ranges have been released, preventing stale <c>MeshDef</c> references from lingering in
    /// <see cref="_byMesh"/> or <see cref="Range.Keys"/>.</summary>
    internal static void ForgetMeshes(ReadOnlySpan<MeshDef> meshes)
    {
        lock (_gate)
            for (int i = 0; i < meshes.Length; i++)
            {
                MeshDef m = meshes[i];
                if (m == null || !_byMesh.Remove(m, out (int Range, uint Gen) at)) continue;
                if (Alive(at.Range) && cxrs_arena_book_gen(_book, at.Range) == at.Gen)
                    _ranges[at.Range].Keys?.Remove(m);
            }
    }

    private static int Refuse(Refusal why)
    {
        _refused++;
        _refusedBy[(int)why]++;
        if (_logLeft-- > 0) _log?.Info($"MeshArena: REFUSED {RefusalName[(int)why]} -- this mesh draws nothing");
        return -1;
    }

    /// <summary>FNV-1a over the mesh's GPU content: counts, positions, normals, all four UV sets, the two
    /// packed words, the indices and, for a skinned mesh, its bone slots and weights. <paramref name="second"/>
    /// is an independent FNV over the same bytes in the other direction, so a hit is verified rather than
    /// assumed.</summary>
    internal static ulong ContentKey(MeshDef m, SkinDef? skin, out ulong second)
    {
        ulong h = 14695981039346656037UL, g = 1469598103934665603UL;
        void MixU(uint v)
        {
            for (int k = 0; k < 4; k++)
            {
                byte b = (byte)(v >> (k * 8));
                h ^= b; h *= 1099511628211UL;
                g = (g + b) * 0x100000001B3UL ^ (g >> 23);
            }
        }
        void MixF(float v) => MixU(BitConverter.SingleToUInt32Bits(v));
        MixU((uint)m.Positions.Length);
        MixU((uint)m.Indices.Length);
        MixU((uint)(m.Normals.Length != 0 ? 1 : 0) | (uint)(m.Uv[0].Length != 0 ? 2 : 0) | (skin != null ? 4u : 0u)
           | (uint)(m.Tangents.Length != 0 ? 8 : 0) | (uint)(m.Colors.Length != 0 ? 16 : 0) | (HasUvSets(m) ? 32u : 0u));
        for (int i = 0; i < m.Positions.Length; i++) { MixF(m.Positions[i].X); MixF(m.Positions[i].Y); MixF(m.Positions[i].Z); }
        for (int i = 0; i < m.Normals.Length; i++) { MixF(m.Normals[i].X); MixF(m.Normals[i].Y); MixF(m.Normals[i].Z); }
        for (int k = 0; k < m.Uv.Length; k++)
        {
            Vector2[] uv = m.Uv[k];
            MixU((uint)uv.Length);
            for (int i = 0; i < uv.Length; i++) { MixF(uv[i].X); MixF(uv[i].Y); }
        }
        // The two packed words AS UPLOADED: two meshes that differ only in their tangent frame or their paint
        // are different GPU content, so they must not share a range.
        for (int i = 0; i < m.Tangents.Length; i++) MixU(PackTangent(m.Tangents[i]));
        for (int i = 0; i < m.Colors.Length; i++) MixU(m.Colors[i]);
        for (int i = 0; i < m.Indices.Length; i++) MixU(m.Indices[i]);
        if (skin != null)
        {
            int n = Math.Min(m.Positions.Length, Math.Min(skin.Bones.Length, skin.Weights.Length));
            for (int i = 0; i < n; i++)
            {
                MixU(skin.Bones[i]);
                MixF(skin.Weights[i].X); MixF(skin.Weights[i].Y); MixF(skin.Weights[i].Z); MixF(skin.Weights[i].W);
            }
        }
        second = g;
        return h;
    }

    private static ushort[] Indices16(MeshDef mesh)
    {
        var i0 = new ushort[mesh.Indices.Length];
        for (int i = 0; i < i0.Length; i++) i0[i] = (ushort)mesh.Indices[i];
        return i0;
    }

    /// <summary>Interleave one mesh into its section and file the range. Under <see cref="_gate"/>; the index
    /// runs were cut by the caller, off the lock.</summary>
    private static int Build(MeshDef mesh, SkinDef? skin, ulong content, ulong content2,
                            ushort[] i0, ushort[]? i1, int n1, ushort[]? i2, int n2, byte g1, byte g2)
    {
        int nv = mesh.Positions.Length;
        Fmt fmt = FormatFor(skin != null, HasUvSets(mesh));
        int stride = StrideOf[(int)fmt];
        Section s = _sect[(int)fmt];
        if (!Place(s, nv, out ArenaPlace va, out int at))
            return Refuse(s.Block.IsNull ? Refusal.NoBlock : Refusal.Section);

        int id = NewRange();
        if (id < 0) { Unplace(s.Block, ref va); return Refuse(Refusal.Table); }

        GrowMirror(s, (at + nv) * stride, stride);
        int tanWord = TanWord(fmt), paintWord = PaintWord(fmt), setWord = CarriesUvSets(fmt) ? UvSetWord(fmt) : -1;
        Vector2[] uv = mesh.Uv[0];
        var bmin = new Vector3(float.MaxValue);
        var bmax = new Vector3(float.MinValue);
        bool haveNormals = mesh.Normals.Length >= nv;
        if (haveNormals) _weldedFromParse++; else _noNormals++;
        for (int i = 0; i < nv; i++)
        {
            float[] page = s.Mirror.At(at + i, out int o);
            Vector3 p = mesh.Positions[i];
            page[o] = p.X; page[o + 1] = p.Y; page[o + 2] = p.Z;
            bmin = Vector3.Min(bmin, p);
            bmax = Vector3.Max(bmax, p);
            // finding 11: the normals are the PARSE's, welded and smoothing-group aware once per distinct
            // mesh -- there is no per-part weld on this path at all.
            if (i < mesh.Normals.Length)
            {
                Vector3 n = mesh.Normals[i];
                page[o + 3] = n.X; page[o + 4] = n.Y; page[o + 5] = n.Z;
            }
            else { page[o + 3] = page[o + 4] = page[o + 5] = 0f; }
            if (i < uv.Length) { page[o + 6] = uv[i].X; page[o + 7] = uv[i].Y; }
            else { page[o + 6] = page[o + 7] = 0f; }
            page[o + 8] = page[o + 9] = 0f;
            // The two packed words. A mesh with no tangent pool uploads the zero word, which is what tells
            // the lit stage to build its frame off derivatives instead.
            page[o + tanWord] = BitConverter.UInt32BitsToSingle(
                i < mesh.Tangents.Length ? PackTangent(mesh.Tangents[i]) : 0u);
            page[o + paintWord] = BitConverter.UInt32BitsToSingle(
                i < mesh.Colors.Length ? mesh.Colors[i] : PaintDefault);
            for (int k = 1; setWord >= 0 && k <= 3; k++)
            {
                Vector2 t = i < mesh.Uv[k].Length ? mesh.Uv[k][i] : default;
                page[o + setWord + 2 * k - 2] = t.X; page[o + setWord + 2 * k - 1] = t.Y;
            }
            if (skin == null) continue;
            // four bone SLOTS packed one per byte, pulled as a vec4 of 0..255 at location 8 (UNSIGNED_BYTE,
            // not normalized), and four weights at location 9
            page[o + 10] = BitConverter.UInt32BitsToSingle(i < skin.Bones.Length ? skin.Bones[i] : 0u);
            Vector4 w = i < skin.Weights.Length ? skin.Weights[i] : Vector4.Zero;
            page[o + 11] = w.X; page[o + 12] = w.Y; page[o + 13] = w.Z; page[o + 14] = w.W;
        }

        ref Range rr = ref _ranges[id];
        rr.Format = fmt; rr.Base = at; rr.NV = nv; rr.VA = va;
        rr.BMin = bmin; rr.BMax = bmax;
        rr.Center = (bmin + bmax) * 0.5f;
        rr.Radius = Radius(mesh.Positions, rr.Center);
        rr.Charted = false; rr.Offered = false; rr.Bake = false; rr.StaticUsed = false;
        rr.Keys = new List<MeshDef>(1) { mesh };

        if (!PlaceRun(i0, i0.Length, out rr.Off0, out rr.Cnt0, out rr.IA0))
        {
            Unplace(s.Block, ref rr.VA);
            rr.Keys = null;
            cxrs_arena_book_abort_slot(_book, id);
            return Refuse(_idx.Block.IsNull ? Refusal.NoBlock : Refusal.Elements);
        }
        // only now that the range is really filed: an upload of a gap nothing owns is state for no mesh
        s.Placed(at, nv);
        rr.Off1 = rr.Off2 = 0; rr.Cnt1 = rr.Cnt2 = 0;
        rr.Gain1 = g1; rr.Gain2 = g2;
        if (n1 > 0 && i1 != null) PlaceRun(i1, n1, out rr.Off1, out rr.Cnt1, out rr.IA1);
        if (n2 > 0 && i2 != null) PlaceRun(i2, n2, out rr.Off2, out rr.Cnt2, out rr.IA2);

        cxrs_arena_book_commit_content(_book, id, content, content2, nv, mesh.Indices.Length);
        LiveDelta(in rr, +1);
        _acquired++;
        _unsharedBytes += (long)nv * stride * 4;
        if (_logLeft-- > 0)
            _log?.Info($"MeshArena: mesh {i0.Length / 3} tris {nv} verts -> range {id} {(IsSkinned(fmt) ? "(skinned) " : "")}{(CarriesUvSets(fmt) ? "(uv sets 1-3) " : "")}"
                       + $"(lod {rr.Cnt1 / 3}/{rr.Cnt2 / 3})"
                       + (mesh.Tangents.Length != 0 ? " +tangents" : " NO tangents")
                       + (mesh.Colors.Length != 0 ? " +paint" : "") + $", arena {Size()}");
        PublishOne(id);
        return id;
    }

    private static float Radius(Vector3[] pos, Vector3 c)
    {
        float r2 = 0f;
        for (int i = 0; i < pos.Length; i++)
        {
            float d = (pos[i] - c).LengthSquared();
            if (d > r2) r2 = d;
        }
        return MathF.Sqrt(r2);
    }

    private sealed class LodJob(int id, uint gen, ushort[] i0, Vector3[] pos, Vector2[] uv)
    {
        public readonly int Id = id;
        public readonly uint Gen = gen;
        public readonly ushort[] I0 = i0;
        public readonly Vector3[] Pos = pos;
        public readonly Vector2[] Uv = uv;
        public ushort[]? I1, I2;
        public int N1, N2;
        public byte G1, G2;
    }

    private sealed class LodState
    {
        public readonly object Gate = new();
        public readonly Queue<LodJob> Pending = new();
        public readonly ConcurrentQueue<LodJob> Done = new();
        public bool Started;
        /// <summary>A self-check cuts the queued jobs itself (<see cref="CutLodForCheck"/>): no thread starts.</summary>
        public bool ByHand;
        public int Epoch;
        public int StaticEpoch;
    }

    /// <summary>Monotonic stamp bumped whenever off-thread LOD simplification installs new LOD1/LOD2 runs
    /// (or on check reset), so settled rows never stay pinned to LOD0.</summary>
    public static int LodEpoch => Volatile.Read(ref _lod.Epoch);

    /// <summary>Monotonic stamp bumped only when off-thread LOD simplification installs new LOD1/LOD2 runs on a
    /// range marked via <see cref="MarkStaticRange"/> (or on check reset), so creature/door LOD arrivals do not
    /// invalidate the static world batch cache.</summary>
    public static int StaticLodEpoch => Volatile.Read(ref _lod.StaticEpoch);

    /// <summary>Mark <paramref name="range"/> as used by a cached static batch so future background LOD arrivals
    /// on it bump <see cref="StaticLodEpoch"/>. Lock-free once marked.</summary>
    internal static void MarkStaticRange(int range)
    {
        if (range <= 0) return;
        Pub?[] pub = _pub;
        Pub? p = (uint)range < (uint)pub.Length ? pub[range] : null;
        if (p != null && p.Live && p.StaticUsed) return;
        lock (_gate)
        {
            if (range <= 0 || range >= _ranges.Length || !Alive(range)) return;
            ref Range rr = ref _ranges[range];
            if (rr.StaticUsed) return;
            rr.StaticUsed = true;
            PublishOne(range);
        }
    }

    private static readonly LodState _lod = new();

    private static void QueueLodCut(int id, uint gen, ushort[] i0, Vector3[] pos, Vector2[] uv)
    {
        var job = new LodJob(id, gen, i0, pos, uv);
        lock (_lod.Gate)
        {
            if (!_lod.Started && !_lod.ByHand)
            {
                _lod.Started = true;
                int workers = Math.Clamp(Environment.ProcessorCount / 4, 2, 4);
                for (int w = 0; w < workers; w++)
                {
                    new Thread(static () =>
                    {
                        while (true)
                        {
                            LodJob j;
                            lock (_lod.Gate)
                            {
                                while (_lod.Pending.Count == 0) Monitor.Wait(_lod.Gate);
                                j = _lod.Pending.Dequeue();
                            }
                            Cut(j);
                        }
                    })
                    { Name = $"cx-lod-{w}", IsBackground = true }.Start();
                }
            }
            _lod.Pending.Enqueue(job);
            Monitor.Pulse(_lod.Gate);
        }
    }

    private static void Cut(LodJob j)
    {
        CutLods(j.I0, j.Pos, j.Uv, out j.I1, out j.N1, out j.I2, out j.N2);
        LeafGains(j.I0, j.Pos, j.I1, j.N1, j.I2, j.N2, out j.G1, out j.G2);
        if (j.N1 > 0 || j.N2 > 0) _lod.Done.Enqueue(j);
    }

    /// <summary>From here a mesh's levels wait to be cut by hand, or, with false, are cut as in any self-check.</summary>
    internal static void LodByHandForCheck(bool on) { lock (_lod.Gate) { _lod.ByHand = on; _lod.Pending.Clear(); } }

    /// <summary>Cuts the <paramref name="at"/>th waiting job on this thread; false when there is none.</summary>
    internal static bool CutLodForCheck(int at)
    {
        LodJob j;
        lock (_lod.Gate)
        {
            var waiting = new List<LodJob>(_lod.Pending);
            if ((uint)at >= (uint)waiting.Count) return false;
            j = waiting[at];
            waiting.RemoveAt(at);
            _lod.Pending.Clear();
            foreach (LodJob w in waiting) _lod.Pending.Enqueue(w);
        }
        Cut(j);
        return true;
    }

    /// <summary>Installs finished off-thread LOD1/LOD2 index runs under <see cref="_gate"/>.</summary>
    private static void DrainLodsLocked()
    {
        while (_lod.Done.TryDequeue(out LodJob? j))
        {
            if (!Alive(j.Id) || cxrs_arena_book_gen(_book, j.Id) != j.Gen) continue;
            ref Range rr = ref _ranges[j.Id];
            if (rr.Cnt1 != 0 || rr.Cnt2 != 0) continue;
            bool any = false;
            int added = 0;
            rr.Gain1 = j.G1; rr.Gain2 = j.G2;
            if (j.N1 > 0 && j.I1 != null && PlaceRun(j.I1, j.N1, out rr.Off1, out rr.Cnt1, out rr.IA1)) { any = true; added += rr.Cnt1; }
            if (j.N2 > 0 && j.I2 != null && PlaceRun(j.I2, j.N2, out rr.Off2, out rr.Cnt2, out rr.IA2)) { any = true; added += rr.Cnt2; }
            if (added > 0 && cxrs_arena_book_refs(_book, j.Id) > 0) _live.Indices += added;
            if (any)
            {
                PublishOne(j.Id);
                Interlocked.Increment(ref _lod.Epoch);
                if (rr.StaticUsed) Interlocked.Increment(ref _lod.StaticEpoch);
            }
        }
    }

    /// <summary><see cref="MeshLod"/>'s two levels, cut ONCE per distinct mesh instead of once per part: the
    /// same targets, the same error budgets, the same "kept only if it saves enough" rule, and the same master
    /// knob (finding 23). Runs OFF <see cref="_gate"/>, on the acquiring thread.</summary>
    private static void CutLods(ushort[] i0, Vector3[] pos, Vector2[] uv, out ushort[]? o1, out int c1, out ushort[]? o2, out int c2)
    {
        o1 = null; o2 = null; c1 = 0; c2 = 0;
        int n0 = i0.Length, tris = n0 / 3;
        if (tris < MeshLod.MinTris || !MeshLod.On) return;
        var a = new ushort[n0];
        var b = new ushort[n0];
        MeshSimplify.CutLodPair(i0, pos, uv, a, out int ca, b, out int cb);
        if (ca > 0) { o1 = a; c1 = ca; }
        if (cb > 0) { o2 = b; c2 = cb; }
    }

    /// <summary>The two levels' opacity gains (<see cref="MeshSimplify.LeafGain"/>), off the lock like the cut.</summary>
    private static void LeafGains(ushort[] i0, Vector3[] pos, ushort[]? i1, int n1, ushort[]? i2, int n2, out byte g1, out byte g2)
    {
        g1 = n1 > 0 && i1 != null ? MeshSimplify.LeafGain(i0, i1.AsSpan(0, n1), pos) : (byte)0;
        g2 = n2 > 0 && i2 != null ? MeshSimplify.LeafGain(i0, i2.AsSpan(0, n2), pos) : (byte)0;
    }

    // ---------------------------------------------------------------- the charted path (MeshChart's)

    /// <summary>A range from vertices the caller has already interleaved in <paramref name="fmt"/>'s layout --
    /// <see cref="MeshChart"/>'s charted meshes, whose chart UVs split vertices and so cannot be derived from
    /// a <see cref="MeshDef"/>. Content-keyed and refcounted like <see cref="Acquire(MeshDef, SkinDef)"/>, but
    /// on a SEPARATE salted key space: the two hashes are computed differently and must never collide.</summary>
    internal static int AcquireRaw(ulong content, Fmt fmt, int nv, ReadOnlySpan<float> interleaved,
                                  ushort[] i0, int n0, ushort[]? i1, int n1, ushort[]? i2, int n2,
                                  Vector3 bmin, Vector3 bmax, byte gain1 = 0, byte gain2 = 0)
    {
        ulong key = content ^ 0x6368_6172_7465_6400UL;   // not-an-offset: "charted" -- the charted key namespace
        lock (_gate)
        {
            int have = cxrs_arena_book_lookup_content(_book, key, content, nv, n0);
            if (have > 0)
            {
                bool wasZero = cxrs_arena_book_refs(_book, have) == 0;
                if (cxrs_arena_book_add_ref(_book, have) != 0)
                {
                    if (wasZero) LiveDelta(in _ranges[have], +1);
                    _unsharedBytes += (long)_ranges[have].NV * StrideOf[(int)_ranges[have].Format] * 4;
                }
                return have;
            }
            int stride = StrideOf[(int)fmt];
            if (nv <= 0 || n0 < 3 || interleaved.Length < nv * stride) return Refuse(Refusal.Empty);
            if (nv > MaxMeshVerts) return Refuse(Refusal.TooManyVerts);
            Section s = _sect[(int)fmt];
            if (!Place(s, nv, out ArenaPlace va, out int at))
                return Refuse(s.Block.IsNull ? Refusal.NoBlock : Refusal.Section);
            int id = NewRange();
            if (id < 0) { Unplace(s.Block, ref va); return Refuse(Refusal.Table); }

            GrowMirror(s, (at + nv) * stride, stride);
            ushort[] r0 = i0;
            ushort[]? r1 = i1, r2 = i2;
            var opt0 = new ushort[n0];
            i0.AsSpan(0, n0).CopyTo(opt0);
            ushort[]? opt1 = n1 > 0 && i1 != null ? new ushort[n1] : null;
            if (opt1 != null) i1!.AsSpan(0, n1).CopyTo(opt1);
            ushort[]? opt2 = n2 > 0 && i2 != null ? new ushort[n2] : null;
            if (opt2 != null) i2!.AsSpan(0, n2).CopyTo(opt2);
            int vertFloats = nv * stride;
            Span<float> direct = s.Mirror.Segment(at, vertFloats);
            if (direct.Length == vertFloats)
            {
                if (MeshOpt.OptimizeVertexFetch(direct, interleaved[..vertFloats], nv, stride,
                                                opt0,
                                                opt1 != null ? opt1.AsSpan() : Span<ushort>.Empty,
                                                opt2 != null ? opt2.AsSpan() : Span<ushort>.Empty))
                {
                    r0 = opt0; r1 = opt1; r2 = opt2;
                }
                else
                {
                    interleaved[..vertFloats].CopyTo(direct);
                }
            }
            else
            {
                float[] tmp = System.Buffers.ArrayPool<float>.Shared.Rent(vertFloats);
                try
                {
                    Span<float> dst = tmp.AsSpan(0, vertFloats);
                    if (MeshOpt.OptimizeVertexFetch(dst, interleaved[..vertFloats], nv, stride,
                                                    opt0,
                                                    opt1 != null ? opt1.AsSpan() : Span<ushort>.Empty,
                                                    opt2 != null ? opt2.AsSpan() : Span<ushort>.Empty))
                    {
                        s.Mirror.Write(at, dst);
                        r0 = opt0; r1 = opt1; r2 = opt2;
                    }
                    else
                    {
                        s.Mirror.Write(at, interleaved[..vertFloats]);
                    }
                }
                finally
                {
                    System.Buffers.ArrayPool<float>.Shared.Return(tmp);
                }
            }

            ref Range rr = ref _ranges[id];
            rr.Format = fmt; rr.Base = at; rr.NV = nv; rr.VA = va;
            rr.BMin = bmin; rr.BMax = bmax; rr.Center = (bmin + bmax) * 0.5f;
            rr.Radius = Radius2(bmin, bmax);
            rr.Charted = true; rr.Offered = true; rr.Bake = false; rr.StaticUsed = false; rr.Keys = null;

            if (!PlaceRun(r0, n0, out rr.Off0, out rr.Cnt0, out rr.IA0))
            {
                Unplace(s.Block, ref rr.VA);
                cxrs_arena_book_abort_slot(_book, id);
                return Refuse(_idx.Block.IsNull ? Refusal.NoBlock : Refusal.Elements);
            }
            // only now that the range is really filed: an upload of a gap nothing owns is state for no mesh
            s.Placed(at, nv);
            rr.Off1 = rr.Off2 = 0; rr.Cnt1 = rr.Cnt2 = 0;
            rr.Gain1 = gain1; rr.Gain2 = gain2;
            if (n1 > 0 && r1 != null) PlaceRun(r1, n1, out rr.Off1, out rr.Cnt1, out rr.IA1);
            if (n2 > 0 && r2 != null) PlaceRun(r2, n2, out rr.Off2, out rr.Cnt2, out rr.IA2);

            cxrs_arena_book_commit_content(_book, id, key, content, nv, n0);
            LiveDelta(in rr, +1);
            _acquired++;
            _unsharedBytes += (long)nv * stride * 4;
            PublishOne(id);
            return id;
        }
    }

    /// <summary>A box's bounding-sphere radius about its centre: the same answer
    /// <see cref="Radius(Vector3[], Vector3)"/> gives for a mesh that fills its box, and never a smaller
    /// one (finding 30 -- the two now agree in the only sense they can, an upper bound).</summary>
    private static float Radius2(Vector3 bmin, Vector3 bmax) => (bmax - bmin).Length() * 0.5f;

    // ---------------------------------------------------------------- read (lock-free, off the snapshot)

    /// <summary>Which mesh a range holds: content hash and hand-out generation, so a recycled range index is a
    /// different signature. What <see cref="MeshChart"/> keys its charted copy on.</summary>
    internal static ulong Sig(ulong content, uint gen) => content ^ ((ulong)gen << 48);

    /// <summary>The published tenant signature of <paramref name="range"/>, 0 for none. Lock-free.</summary>
    internal static ulong SigOf(int range)
    {
        Pub?[] pub = _pub;
        Pub? r = (uint)range < (uint)pub.Length ? pub[range] : null;
        return r != null && r.Live ? r.Sig : 0;
    }

    /// <summary>What one draw needs: the range's base vertex, and the index BYTE offset and count at
    /// <paramref name="lod"/>, falling back to the finest level that exists. False means the range is gone,
    /// empty, or its section has not been uploaded to the device yet.</summary>
    internal static bool Draw(int range, int lod, out int baseVertex, out nint off, out int count, out int level)
    {
        baseVertex = 0; off = 0; count = 0; level = 0;
        Pub?[] pub = _pub;
        Pub? r = (uint)range < (uint)pub.Length ? pub[range] : null;
        if (r == null || !r.Resident) return false;
        baseVertex = r.Base;
        if (lod >= 2 && r.Cnt2 > 0 && r.Gain2 == 0) { off = r.Off2; count = r.Cnt2; level = 2; return true; }
        if (lod >= 1 && r.Cnt1 > 0 && r.Gain1 == 0) { off = r.Off1; count = r.Cnt1; level = 1; return true; }
        off = r.Off0; count = r.Cnt0;
        return r.Cnt0 > 0;
    }

    /// <summary>The index runs alone, for a caller that has already bound its buffers. Same LOD fallback as
    /// <see cref="Draw"/>, and the same lock-free snapshot read.</summary>
    internal static bool Runs(int range, int lod, out int baseVertex, out nint off, out int count, out int level)
    {
        baseVertex = 0; off = 0; count = 0; level = 0;
        Pub?[] pub = _pub;
        Pub? r = (uint)range < (uint)pub.Length ? pub[range] : null;
        if (r == null) return false;
        baseVertex = r.Base;
        if (lod >= 2 && r.Cnt2 > 0 && r.Gain2 == 0) { off = r.Off2; count = r.Cnt2; level = 2; return true; }
        if (lod >= 1 && r.Cnt1 > 0 && r.Gain1 == 0) { off = r.Off1; count = r.Cnt1; level = 1; return true; }
        off = r.Off0; count = r.Cnt0;
        return r.Cnt0 > 0;
    }

    /// <summary>The range's two GENERATED runs, raw and with no fallback: byte offset and count at level 1
    /// and at level 2, both 0 for a level the simplifier declined. What a caller picking a level per VIEW
    /// needs -- it has to know which levels exist. <see cref="Runs"/>'s own snapshot read.</summary>
    internal static bool Levels(int range, out nint off1, out int cnt1, out nint off2, out int cnt2)
    {
        off1 = 0; cnt1 = 0; off2 = 0; cnt2 = 0;
        Pub?[] pub = _pub;
        Pub? r = (uint)range < (uint)pub.Length ? pub[range] : null;
        if (r == null) return false;
        if (r.Gain1 == 0) { off1 = r.Off1; cnt1 = r.Cnt1; }
        if (r.Gain2 == 0) { off2 = r.Off2; cnt2 = r.Cnt2; }
        return true;
    }

    /// <summary><see cref="Levels"/> with the leaf-card levels it leaves out, each with its gain: for the colour
    /// draw of a part whose shader pays the gain back in opacity, and for nothing else -- a caster, a CPU-picked
    /// level or an opaque part drawing a share of a mesh's cards just draws a thinner mesh.</summary>
    internal static bool LeafLevels(int range, out nint off1, out int cnt1, out byte gain1, out nint off2, out int cnt2, out byte gain2)
    {
        off1 = 0; cnt1 = 0; off2 = 0; cnt2 = 0; gain1 = 0; gain2 = 0;
        Pub?[] pub = _pub;
        Pub? r = (uint)range < (uint)pub.Length ? pub[range] : null;
        if (r == null) return false;
        off1 = r.Off1; cnt1 = r.Cnt1; gain1 = r.Gain1; off2 = r.Off2; cnt2 = r.Cnt2; gain2 = r.Gain2;
        return true;
    }

    /// <summary>The mesh's own-space box and bounding sphere. False = no such range.</summary>
    internal static bool Bounds(int range, out Vector3 bmin, out Vector3 bmax, out Vector3 center, out float radius)
    {
        bmin = bmax = center = default; radius = 0f;
        Pub?[] pub = _pub;
        Pub? r = (uint)range < (uint)pub.Length ? pub[range] : null;
        if (r == null) return false;
        bmin = r.BMin; bmax = r.BMax; center = r.Center; radius = r.Radius;
        return true;
    }

    /// <summary>Holders of <paramref name="range"/>: the dedup proof. Cold -- the self-checks and the report
    /// only -- so it reads the live table under the lock rather than the snapshot.</summary>
    internal static int RefsOf(int range) { lock (_gate) return cxrs_arena_book_refs(_book, range); }

    /// <summary>Which vertex format <paramref name="range"/> lives in, for the draw that has to pick a VAO.</summary>
    internal static Fmt FormatOf(int range)
    {
        if (range < 0) return Fmt.Static;
        Pub?[] pub = _pub;
        if (range < pub.Length)
        {
            Pub? r = pub[range];
            return r != null && r.Live ? r.Format : Fmt.Static;
        }
        lock (_gate) return Alive(range) ? _ranges[range].Format : Fmt.Static;
    }

    // ---------------------------------------------------------------- the frame edge

    /// <summary>Collect the frame's frees and push both mirrors' dirty spans to the GPU. Inside Alloy's
    /// frame, once a frame before the batches are built.</summary>
    internal static void Pump()
    {
        // The CPU half runs wherever the caller is: frees and the readers' snapshot touch no GPU object.
        // DrainFrees already calls PublishOne for every freed range.
        lock (_gate) DrainFrees();
        lock (_gate)
        {
            bool changed = false;
            DrainLodsLocked();
            // CX-120 seam-anim: the dangly and animmesh ranges whose vertices moved on the game thread
            // (MeshArena.Dyn.cs). Inside the same bracket and under the same lock as every other upload.
            PumpVk();
            DynUpload();
            for (int f = 0; f < Formats; f++)
            {
                Section s = _sect[f];
                bool t = VkResident((Fmt)f);
                if (s.Resident != t) { s.Resident = t; changed = true; }
            }
            if (changed) Publish();
        }
    }

    private static bool DrainFrees()
    {
        if (cxrs_arena_book_pending_free_len(_book) == 0) return false;
        uint* batch = stackalloc uint[256];
        bool any = false;
        while (true)
        {
            int n = cxrs_arena_book_drain_frees(_book, batch, 256);
            if (n == 0) break;
            any = true;
            for (int k = 0; k < n; k++)
            {
                int id = (int)batch[k];
                ref Range r = ref _ranges[id];
                if (IsOfferable(in r)) System.Threading.Volatile.Write(ref _offer.UnofferedCount, _offer.UnofferedCount - 1);
                r.Bake = false; r.Offered = false; r.Charted = false; r.StaticUsed = false;
                Retire(ref r);
                if (r.Keys != null)
                {
                    foreach (MeshDef m in r.Keys)
                        if (_byMesh.TryGetValue(m, out (int Range, uint Gen) e) && e.Range == id) _byMesh.Remove(m);
                    r.Keys.Clear();
                    r.Keys = null;
                }
                PublishOne(id);
                _freed++;
            }
        }
        return any;
    }

    /// <summary>Hold <paramref name="r"/>'s places until the submit that may still draw them has finished: a
    /// command buffer recorded a frame ago still names those bytes, and the next mesh placed there uploads
    /// over them with no barrier between. With nothing in flight they go back now.</summary>
    private static void Retire(ref Range r)
    {
        long stamp = FlightStamp();
        NativeParkOutcome res;
        cxrs_arena_book_flight_park(
            _book, stamp, (byte)r.Format,
            r.VA.Handle,
            r.IA0.Handle,
            r.IA1.Handle,
            r.IA2.Handle,
            &res);
        if (res.Immediate != 0)
        {
            GiveBack(r.Format, ref r.VA, ref r.IA0, ref r.IA1, ref r.IA2);
            return;
        }
        r.VA = r.IA0 = r.IA1 = r.IA2 = ArenaPlace.Null;
        if (res.NeedAsk != 0) VkAskPassed(stamp, res.AskGen);
    }

    /// <summary>The backend's answer to ask <paramref name="gen"/>: its stamp has passed, so every place parked at or
    /// below it goes back; told it never ran, the device went first and took the command buffers with it. An ask
    /// a reset replaced is dropped. On the device's thread, after a submit.</summary>
    private static void OnFlightPassed(int gen, bool ran)
    {
        lock (_gate)
        {
            long stamp;
            if (cxrs_arena_book_flight_resolve_ask(_book, gen, ran ? 1 : 0, &stamp) == 0) return;
            GiveBackUpTo(stamp);
        }
    }

    /// <summary>Every place parked at or below <paramref name="done"/> goes back to its block, for the next mesh
    /// that fits it. Under <see cref="_gate"/>.</summary>
    private static void GiveBackUpTo(long done)
    {
        NativeParked* batch = stackalloc NativeParked[64];
        while (true)
        {
            int n = cxrs_arena_book_flight_reclaim(_book, done, batch, 64);
            if (n == 0) break;
            for (int i = 0; i < n; i++)
            {
                var va = new ArenaPlace(batch[i].Va);
                var ia0 = new ArenaPlace(batch[i].Ia0);
                var ia1 = new ArenaPlace(batch[i].Ia1);
                var ia2 = new ArenaPlace(batch[i].Ia2);
                GiveBack((Fmt)batch[i].Fmt, ref va, ref ia0, ref ia1, ref ia2);
            }
        }
    }

    /// <summary>Area/module transition edge: drain pending frees and, when retired ranges are parked on an
    /// active Vulkan submit, finish the GPU flight so departed meshes return to their virtual blocks BEFORE
    /// the next area's tiles or main-menu panels begin acquiring ranges.</summary>
    internal static void ReclaimAtEdge()
    {
        bool needWait;
        lock (_gate)
        {
            DrainFrees();
            needWait = cxrs_arena_book_flight_parked_len(_book) > 0;
            if (!needWait) TrimMirrorsAtEdge();
        }
        if (!needWait) return;
        if (!VkFinishInFlight()) return;
        lock (_gate)
        {
            DrainFrees();
            GiveBackUpTo(long.MaxValue);
            cxrs_arena_book_flight_clear_asks(_book);
            TrimMirrorsAtEdge();
        }
    }

    /// <summary>Under the arena lock after retirements. Enumerate live ranges, including all
    /// available index LODs. A store with outstanding writes keeps its complete retry image.</summary>
    private static void TrimMirrorsAtEdge()
    {
        Span<int> ends = stackalloc int[Formats];
        ends.Clear();
        int last = 0, high = cxrs_arena_book_high(_book);
        for (int i = 0; i < high; i++)
        {
            if (!Alive(i)) continue;
            ref readonly Range r = ref _ranges[i];
            int format = (int)r.Format;
            ends[format] = Math.Max(ends[format], r.Base + r.NV);
            last = Math.Max(last, IndexEnd(r.Off0, r.Cnt0));
            last = Math.Max(last, IndexEnd(r.Off1, r.Cnt1));
            last = Math.Max(last, IndexEnd(r.Off2, r.Cnt2));
        }
        long released = TrimClean(_idx, last);
        for (int f = 0; f < Formats; f++) released += TrimClean(_sect[f], ends[f]);
        if (released > 0) _log?.Info($"MeshArena: [mirror-trim] released_bytes={released}");

        static int IndexEnd(nint offset, int count) => count <= 0 ? 0 : checked((int)(offset / sizeof(ushort)) + count);
        static long TrimClean<T>(Store<T> store, int used) where T : unmanaged
        {
            if (store.Dirty.Count != 0 || used > store.High) return 0;
            int elements = store.Mirror.TrimTail(used);
            if (elements > 0) store.High = used;
            return (long)elements * sizeof(T);
        }
    }

    /// <summary>One range's vertex block and its three index runs back to their blocks.</summary>
    private static void GiveBack(Fmt fmt, ref ArenaPlace va, ref ArenaPlace ia0,
                                ref ArenaPlace ia1, ref ArenaPlace ia2)
    {
        bool any = !va.IsNull || !ia0.IsNull || !ia1.IsNull || !ia2.IsNull;
        Unplace(_sect[(int)fmt].Block, ref va);
        Unplace(_idx.Block, ref ia0);
        Unplace(_idx.Block, ref ia1);
        Unplace(_idx.Block, ref ia2);
        if (any) Interlocked.Increment(ref _live.ReclaimEpoch);
    }

    /// <summary>The submit a place given back now must outlive, -1 when nothing can be drawing from it.</summary>
    private static long FlightStamp()
        => cxrs_arena_book_flight_by_hand(_book) != 0 ? cxrs_arena_book_flight_now(_book) : VkFlightStamp();

    /// <summary>The context is gone: forget every device name, never delete. The CPU bookkeeping stands --
    /// the virtual blocks still hold every placement and both mirrors still hold the bytes -- so everything
    /// goes back up at the next <see cref="Pump"/>, which is terminal-safe: nothing here is rebuilt from
    /// engine memory.</summary>
    internal static void ContextLost()
    {
        lock (_gate)
        {
            VkForget();
            GiveBackUpTo(long.MaxValue);   // the command buffers that held the retired places died with the device
            cxrs_arena_book_flight_clear_asks(_book);
            for (int f = 0; f < Formats; f++)
            {
                Section s = _sect[f];
                s.Resident = false;
                s.Dirty.All(s.High);
            }
            _idx.Dirty.All(_idx.High);
            Publish();
        }
    }

    private static int NewRange()
    {
        uint gen;
        if (_live.RangeCapOverride is int most && cxrs_arena_book_high(_book) > most
            && cxrs_arena_book_live_count(_book) >= most) return -1;
        int id = cxrs_arena_book_alloc_slot(_book, &gen);
        if (id <= 0) return -1;
        if (id >= _ranges.Length)
        {
            int cap = _ranges.Length;
            while (cap <= id) cap *= 2;
            Array.Resize(ref _ranges, cap);
        }
        _ranges[id] = default;
        return id;
    }

    private static void GrowMirror(Section s, int floats, int stride)
    {
        if (s.Mirror.Length >= floats) return;
        long cap = s.Mirror.Reserved == 0 ? (1L << 17) * stride : s.Mirror.Reserved;
        long step = (long)MaxVertStep * stride;
        long limit = s.Cap * stride;
        while (cap < floats) cap = cap < step ? cap * 2 : cap + step;
        if (cap > limit) cap = limit;
        s.Mirror.Ensure(floats / stride, (int)(cap / stride));
    }

    /// <summary>Place one index run in the shared element arena and copy it into the mirror; <paramref name="at"/>
    /// is the placement the free gives back. False = it does not fit (the element-full refusal), nothing
    /// placed.</summary>
    private static bool PlaceRun(ushort[] run, int n, out nint off, out int count, out ArenaPlace at)
    {
        off = 0; count = 0; at = ArenaPlace.Null;
        if (n <= 0) return false;
        if (!Place(_idx, n, out at, out int first)) return false;
        if (_idx.Mirror.Length < first + n)
        {
            long cap = _idx.Mirror.Reserved == 0 ? 1L << 19 : _idx.Mirror.Reserved;
            while (cap < (long)first + n) cap = cap < MaxIdxStep ? cap * 2 : cap + MaxIdxStep;
            if (cap > _idx.Cap) cap = _idx.Cap;
            _idx.Mirror.Ensure(first + n, (int)cap);
        }
        _idx.Mirror.Write(first, run.AsSpan(0, n));
        _idx.Placed(first, n);
        off = (nint)((long)first * 2);
        count = n;
        return true;
    }

    // ---------------------------------------------------------------- report

    /// <summary>One clause of the <c>[alloy]</c> period line: the distinct meshes held, the parts they serve,
    /// what the placements come to against what the buffers hold, the bytes the per-part path would have held
    /// for the same geometry and the DIFFERENCE -- the saving the ticket asks for -- any refusal, and the
    /// places still parked on a submit.</summary>
    internal static string Stats(int frames)
    {
        if (_acquired == 0 && _refused == 0) return "";
        string why = "";
        for (int k = 1; k < RefusalName.Length; k++) if (_refusedBy[k] > 0) why += $" {RefusalName[k]} {_refusedBy[k]}";
        long holders = Holders;
        long placed = PlacedBytes, held = HeldBytes, unshared = _unsharedBytes;
        int meshes = MeshCount;
        float share = meshes > 0 ? (float)holders / meshes : 0f;
        int overReleased, collisions, parked;
        long host;
        lock (_gate)
        {
            host = (long)_idx.Mirror.Length * 2;
            for (int f = 0; f < Formats; f++) host += (long)_sect[f].Mirror.Length * 4;
            overReleased = cxrs_arena_book_over_released(_book);
            collisions = cxrs_arena_book_collisions(_book);
            parked = cxrs_arena_book_flight_parked_len(_book);
        }
        return $"arena {meshes} meshes / {holders} holders ({share:0.0}x shared), placed {Bytes(placed)} of {Bytes(held)} held"
               + (unshared > placed ? $" against {Bytes(unshared)} one-copy-per-holder -- {Bytes(unshared - placed)} saved" : "")
               + $", normals {_weldedFromParse} from the parse" + (_noNormals > 0 ? $" / {_noNormals} WITHOUT" : "")
               + (_freed > 0 ? $", {_freed} freed" : "")
               + (_refused > 0 ? $", REFUSED{why}" : "")
               + (overReleased > 0 ? $", {overReleased} OVER-RELEASED" : "")
               + (_heldPastEviction > 0 ? $", {_heldPastEviction} HELD PAST EVICTION" : "")
               + (collisions > 0 ? $", {collisions} content collisions" : "")
               + (parked > 0 ? $", {parked} place(s) waiting on a submit" : "")
               + $", host mirror {Bytes(host)}"
               + DynStats();
    }


    /// <summary>The arena's GPU bytes -- what the placements come to and what the buffers hold -- in the
    /// biggest unit that still reads as a number.</summary>
    private static string Size() => $"{Bytes(PlacedBytes)} of {Bytes(HeldBytes)} held";

    private static string Bytes(long b)
        => b >= 1 << 20 ? $"{b >> 20} MiB" : b >= 1 << 10 ? $"{b >> 10} KiB" : $"{b} B";

    internal static string Describe()
        => _acquired == 0 ? "no meshes held"
         : $"{MeshCount} distinct meshes serving {Holders} holders, {Size()}"
           + (_refusedBy[(int)Refusal.Section] > 0 ? "; a vertex section has refused a mesh" : "")
           + (_refusedBy[(int)Refusal.Elements] > 0 ? "; the element arena has refused a run" : "")
           + (_refusedBy[(int)Refusal.NoBlock] > 0 ? "; VMA gave it no virtual block" : "");

    /// <summary>Reset the arena to an empty session. The off-device suite's precondition, ENFORCED: it refuses
    /// (loudly) while anything is held, because this does run on a live client -- the self-check walk is part
    /// of boot -- and wiping an arena with live holders would hand them freed ranges (finding 20).</summary>
    internal static bool ResetForCheck()
    {
        lock (_gate)
        {
            long held = cxrs_arena_book_holders(_book);
            if (held > 0)
            {
                _log?.Info($"MeshArena: a check asked for a reset while {held} reference(s) are held -- REFUSED");
                return false;
            }
            _ranges = new Range[1 << 12];
            _pub = Array.Empty<Pub?>();
            _byMesh.Clear();
            // the parked places go with their blocks: freeing one into a destroyed block is a native fault
            cxrs_arena_book_reset(_book);
            System.Threading.Volatile.Write(ref _offer.UnofferedCount, 0);
            DestroyBlocks();
            _sect = NewSections();
            _idx = new ElementState { Cap = _live.IdxCapOverride ?? MaxIndices };
            _live.Indices = 0;
            Array.Clear(_live.Verts);
            _acquired = _freed = _refused = _heldPastEviction = 0;
            _weldedFromParse = _noNormals = 0;
            _unsharedBytes = 0;
            _logLeft = LogCap;
            Array.Clear(_refusedBy);
            Interlocked.Increment(ref _live.ReclaimEpoch);
            Interlocked.Increment(ref _lod.Epoch);
            Interlocked.Increment(ref _lod.StaticEpoch);
            Publish();
            return true;
        }
    }

    /// <summary>The frame edge, driven off-device: frees land and give their places back, with no device.</summary>
    internal static void FrameEdgeForCheck()
    {
        lock (_gate) DrainFrees();
    }

    /// <summary>Pretend a format's section is on the device, for an off-device check of a caller whose gate
    /// is residency. No device is involved and nothing draws.</summary>
    internal static void FakeResidentForCheck(Fmt f)
    {
        lock (_gate) { _sect[(int)f].Resident = true; Publish(); }
    }

    /// <summary>Drive the arena's in-flight clock by hand: a place freed from now on is stamped
    /// <paramref name="now"/> and waits until the stamp is at or below <paramref name="done"/>. The
    /// off-device check's only way to hold a submit, since no device is there to count one.</summary>
    internal static void FlightForCheck(long now, long done)
    {
        // the clock moves, the places waiting on it stay: a new owner would drop them on the floor
        lock (_gate) { cxrs_arena_book_flight_set_hand(_book, now, done); GiveBackUpTo(done); }
    }

    /// <summary>What the next pump would send of <paramref name="f"/>'s section: how many spans are pending
    /// and the first one's BYTE range. The upload seam, off the device.</summary>
    internal static (int Spans, long From, long To) PendingVertexBytesForCheck(Fmt f)
    {
        lock (_gate)
        {
            Section s = _sect[(int)f];
            (int from, int to) = s.Dirty.Count > 0 ? s.Dirty.At(0) : (0, 0);
            long w = StrideBytes(f);
            return (s.Dirty.Count, from * w, to * w);
        }
    }

    /// <summary>What the next pump would send of the shared element arena: how many spans are pending and the
    /// first one's BYTE range.</summary>
    internal static (int Spans, long From, long To) PendingIndexBytesForCheck()
    {
        lock (_gate)
        {
            (int from, int to) = _idx.Dirty.Count > 0 ? _idx.Dirty.At(0) : (0, 0);
            return (_idx.Dirty.Count, from * 2L, to * 2L);
        }
    }

    /// <summary>Forget both mirrors' dirty spans, as the pump that sent them would.</summary>
    internal static void SentForCheck()
    {
        lock (_gate)
        {
            foreach (Section s in _sect) s.Dirty.Clear();
            _idx.Dirty.Clear();
        }
    }

    /// <summary>Where <paramref name="range"/> sits, for the self-check's placement assertions.</summary>
    internal static (int Base, nint Off0, int Cnt0) PlaceForCheck(int range)
    {
        lock (_gate) return Alive(range) ? (_ranges[range].Base, _ranges[range].Off0, _ranges[range].Cnt0) : (-1, 0, 0);
    }

    /// <summary>Copy one live range's CPU vertex mirror and index run (LOD-0, or coarsest available LOD when
    /// <paramref name="coarsestLod"/> is true) into caller-owned scratch arrays for geometry subdivision or slicing.
    /// When <paramref name="positionsOnly"/> is true, packs only XYZ positions (stride 3 floats) instead of full vertices.
    /// Returns false if the range is dead or empty.</summary>
    internal static bool CopyRangeMirror(int range, ref float[] verts, out int strideFloats, out int vertCount,
                                         ref ushort[] indices, out int idxCount, bool coarsestLod = false,
                                         bool positionsOnly = false)
    {
        strideFloats = 0;
        vertCount = 0;
        idxCount = 0;
        lock (_gate)
        {
            if (range <= 0 || range >= _ranges.Length || !Alive(range)) return false;
            ref Range rr = ref _ranges[range];
            if (rr.NV <= 0 || rr.Cnt0 <= 0) return false;
            Section sec = _sect[(int)rr.Format];
            int stride = StrideOf[(int)rr.Format];
            int nv = rr.NV;
            long floatCountL = (long)nv * stride;
            long vStartL = (long)rr.Base * stride;
            nint idxOff = rr.Off0;
            int ic = rr.Cnt0;
            if (coarsestLod)
            {
                if (rr.Cnt2 > 0 && rr.Gain2 == 0) { idxOff = rr.Off2; ic = rr.Cnt2; }
                else if (rr.Cnt1 > 0 && rr.Gain1 == 0) { idxOff = rr.Off1; ic = rr.Cnt1; }
            }
            long iStartL = (long)idxOff / sizeof(ushort);
            if (floatCountL <= 0 || vStartL < 0 || vStartL + floatCountL > sec.Mirror.Length
                || iStartL < 0 || iStartL + ic > _idx.Mirror.Length)
                return false;
            int floatCount = (int)floatCountL;
            int iStart = (int)iStartL;
            if (indices.Length < ic) indices = new ushort[Math.Max(ic, indices.Length * 2)];
            if (positionsOnly)
            {
                int posFloats = nv * 3;
                if (verts.Length < posFloats) verts = new float[Math.Max(posFloats, verts.Length * 2)];
                Span<float> dst = verts.AsSpan(0, posFloats);
                fixed (float* dp = dst)
                {
                    int rec = rr.Base, left = nv, dAt = 0;
                    while (left > 0)
                    {
                        ReadOnlySpan<float> seg = sec.Mirror.Segment(rec, left * stride);
                        int segVerts = seg.Length / stride;
                        if (segVerts <= 0) break;
                        fixed (float* sp = seg)
                        {
                            for (int v = 0, sAt = 0; v < segVerts; v++, sAt += stride, dAt += 3)
                            {
                                dp[dAt] = sp[sAt];
                                dp[dAt + 1] = sp[sAt + 1];
                                dp[dAt + 2] = sp[sAt + 2];
                            }
                        }
                        rec += segVerts;
                        left -= segVerts;
                    }
                }
                strideFloats = 3;
            }
            else
            {
                if (verts.Length < floatCount) verts = new float[Math.Max(floatCount, verts.Length * 2)];
                sec.Mirror.Read(rr.Base, verts.AsSpan(0, floatCount));
                strideFloats = stride;
            }
            _idx.Mirror.Read(iStart, indices.AsSpan(0, ic));
            vertCount = nv;
            idxCount = ic;
            return true;
        }
    }

    /// <summary>The interleaved vertex this range uploaded, for a bring-up dump: position, normal and the UV
    /// lane the lit stage samples. Reading the MIRROR, which is byte-for-byte what went to the GPU.</summary>
    internal static bool VertexProbe(int range, int v, out Vector3 pos, out Vector3 nrm, out Vector2 uv, out Vector2 chart)
    {
        pos = default; nrm = default; uv = default; chart = default;
        lock (_gate)
        {
            if (!Alive(range)) return false;
            ref Range r = ref _ranges[range];
            if ((uint)v >= (uint)r.NV) return false;
            Section s = _sect[(int)r.Format];
            if ((long)(r.Base + v + 1) * StrideOf[(int)r.Format] > s.Mirror.Length) return false;
            float[] page = s.Mirror.At(r.Base + v, out int o);
            pos = new Vector3(page[o], page[o + 1], page[o + 2]);
            nrm = new Vector3(page[o + 3], page[o + 4], page[o + 5]);
            uv = new Vector2(page[o + 6], page[o + 7]);
            chart = new Vector2(page[o + 8], page[o + 9]);
            return true;
        }
    }

    /// <summary>Does <paramref name="mesh"/> still have a shortcut into the arena? The leak check.</summary>
    internal static bool MappedForCheck(MeshDef mesh) { lock (_gate) return _byMesh.ContainsKey(mesh); }

    internal static bool Has(MeshDef mesh) => MappedForCheck(mesh);
}

internal static class MeshArenaDraw
{
    /// <summary>Range <paramref name="range"/>'s draw arguments at LOD <paramref name="lod"/>: the index
    /// count, the byte offset into the shared element buffer and the base vertex. False when the range is not
    /// resident or has no geometry -- a counted refusal the feed re-asks next frame, never a silent hole.</summary>
    internal static bool Draw(int range, int lod, out int indexCount, out nint indexOffset, out int baseVertex)
        => MeshArena.Runs(range, lod, out baseVertex, out indexOffset, out indexCount, out _);
}
