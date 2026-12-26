using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Alloy.Mdl;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy.Db;

/// <summary>
/// <b>Alloy's one model-space vertex arena.</b> A distinct mesh is uploaded ONCE and every part that
/// instances it draws that one range, placed by the matrix <c>GobXform</c> composes. Rust keeps it
/// (<c>cx_core::alloy::db::arena</c>): who holds what, where it lies, the host's copies and what is still to be sent.
/// Here are the ways in, what a draw reads off the lent rows, and <see cref="Pump"/>, the one place a device buffer is
/// touched.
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
    private static int StrideOf(Fmt f) => f switch { Fmt.Static => 12, Fmt.Skinned => 17, Fmt.StaticUv => 18, _ => 23 };

    /// <summary>Is <paramref name="f"/> one of the two skinned layouts?</summary>
    internal static bool IsSkinned(Fmt f) => f is Fmt.Skinned or Fmt.SkinnedUv;
    /// <summary>Does <paramref name="f"/> carry UV sets 1..3?</summary>
    internal static bool CarriesUvSets(Fmt f) => f >= Fmt.StaticUv;
    /// <summary>Float index of UV set 1 in a <c>Uv</c> format; sets 2 and 3 follow it, right before the packed words.</summary>
    internal static int UvSetWord(Fmt f) => StrideOf(f) - 8;
    /// <summary>Float index of the packed tangent word, which is the second-to-last of either format: the
    /// two packed words sit after the format's own streams, so <see cref="Fmt.Skinned"/>'s bone slots and
    /// weights keep the offsets they have always had.</summary>
    internal static int TanWord(Fmt f) => StrideOf(f) - 2;
    /// <inheritdoc cref="TanWord"/>
    internal static int PaintWord(Fmt f) => StrideOf(f) - 1;
    /// <summary>Bytes one vertex of <paramref name="f"/> occupies -- the stride every attribute is bound at.</summary>
    internal static int StrideBytes(Fmt f) => StrideOf(f) * 4;

    private const int LogCap = 8;

    /// <summary>Why a mesh has no range. Counted and named on the period line, never a quiet hole.</summary>
    internal enum Refusal : byte { None, Empty, TooManyVerts, Section, Elements, Table, Again, NoBlock }
    private const int Refusals = (int)Refusal.NoBlock + 1;
    private static readonly string[] RefusalName = { "none", "empty", "verts-over-64k", "section-full", "element-full", "table-full", "again-unchanged", "no-virtual-block" };

    /// <summary>What a session's arena says and starts on this side.</summary>
    private sealed class SideState
    {
        public ExtenderLog? Log;
        /// <summary>Lines left on single meshes.</summary>
        public int LogLeft = LogCap;
        /// <summary>The library that places meshes was asked for, and that it gave no block was said.</summary>
        public bool PlacerLoaded, NoBlockSaid;
        /// <summary>Levels are cut: by a check itself, or on the arena's threads.</summary>
        public bool ByHand, Cutting;
        /// <summary>A check has them cut as a session does. Any other finds its levels cut when a mesh is loaded.</summary>
        public bool AsInSession;
        public int? Verts, Indices, Ranges;
    }

    private static readonly SideState _side = new();

    internal static void Attach(ExtenderLog log) => _side.Log = log;

    /// <summary>The log this arena names its refusals on. Settable so the off-device suite can silence the
    /// per-mesh lines its fixtures would otherwise fill <c>cx.log</c> with.</summary>
    internal static ExtenderLog? Log { get => _side.Log; set => _side.Log = value; }

    /// <summary>Bumped by anything that can change a <see cref="Draw"/> answer (a new range, a free, a
    /// context loss): a cached answer stamped with an older one must re-probe.</summary>
    internal static int Epoch => Volatile.Read(ref _head->Epoch);

    /// <summary>Bumped only when freed ranges are actually returned to a virtual block (or the arena resets),
    /// gating retries of refused meshes so unrelated acquires never trigger a retry storm.</summary>
    internal static int ReclaimEpoch => Volatile.Read(ref _head->ReclaimEpoch);

    /// <summary>Monotonic stamp bumped whenever off-thread LOD simplification installs new LOD1/LOD2 runs
    /// (or on check reset), so settled rows never stay pinned to LOD0.</summary>
    public static int LodEpoch => Volatile.Read(ref _head->LodEpoch);

    /// <summary>Monotonic stamp bumped only when off-thread LOD simplification installs new LOD1/LOD2 runs on a
    /// range marked via <see cref="MarkStaticRange"/> (or on check reset), so creature/door LOD arrivals do not
    /// invalidate the static world batch cache.</summary>
    public static int StaticLodEpoch => Volatile.Read(ref _head->StaticLodEpoch);

    /// <summary>Is <paramref name="f"/>'s section on the device? False until the first mesh in that format
    /// has been uploaded.</summary>
    internal static bool Resident(Fmt f) => Volatile.Read(ref _head->Resident[(int)f]) != 0;

    /// <summary>True when the live ranges leave less than a <paramref name="share"/>-th of the shared element arena's or
    /// any vertex section's soft watermark free.</summary>
    internal static bool Short(int share) => cxrs_arena_short(share) != 0;

    /// <summary>True when live element or vertex occupancy exceeds <c>soft / keepShare</c>, used at area edges to
    /// trim idle models behind the loading screen.</summary>
    internal static bool AboveShare(int keepShare) => cxrs_arena_above_share(keepShare) != 0;

    /// <summary>Distinct meshes RESIDENT right now.</summary>
    internal static int MeshCount => Now.Meshes;
    /// <summary>Live holders summed over every range.</summary>
    internal static long Holders => Now.Holders;
    /// <summary>Arena bytes the placements occupy, a place PARKED on a submit included, because nothing else may have it
    /// yet; the device holds <see cref="HeldBytes"/>.</summary>
    internal static long PlacedBytes => Now.Placed;
    /// <summary>Arena bytes the DEVICE holds: the size each buffer is created at, so one that is to grow reads high by the
    /// growth. Grow-only.</summary>
    internal static long HeldBytes => Now.Held;

    // ---------------------------------------------------------------- acquire

    /// <summary>The arena range for <paramref name="mesh"/>, uploading it on first use; -1 when it cannot be
    /// held (counted, the first few named in the log). Game thread, cold; a caller for content already held
    /// gets that range with one more reference. <paramref name="skin"/> non-null puts the mesh in
    /// <see cref="Fmt.Skinned"/>, with the bone slots and weights the pose stage pulls at locations 8 and 9.</summary>
    public static int Acquire(MeshDef mesh, SkinDef? skin = null)
    {
        if (mesh == null) return -1;
        if (skin != null && (skin.Bones.Length < mesh.Positions.Length || skin.Weights.Length < mesh.Positions.Length)) skin = null;
        if (mesh.ArenaKey != 0)
            fixed (ulong* key = &mesh.ArenaKey)
                if (cxrs_arena_again(key, skin != null ? 1 : 0) is > 0 and int r)
                    return r;
        return Load(mesh, skin, null);
    }

    /// <summary>A PRIVATE range holding <paramref name="mesh"/>'s rest vertices, keyed on
    /// <paramref name="unique"/> so no other instance can share it. -1 on a refusal (counted by the arena's own
    /// refusal ledger, like every other).</summary>
    internal static int AcquireDynamic(MeshDef mesh, ulong unique) => mesh == null ? -1 : Load(mesh, null, unique);

    /// <summary>The ways in that take a whole mesh, which is pinned once. With <paramref name="hashes"/> it is only hashed.</summary>
    private static int Load(MeshDef mesh, SkinDef? skin, ulong? unique, ulong* hashes = null)
    {
        if (!_side.PlacerLoaded) _side.PlacerLoaded = VulkanToolchain.Load(VulkanToolchain.VmaLibrary);
        Kept<Vector2>[] uv = mesh.Uv;
        fixed (Vector3* pos = mesh.Positions, nrm = mesh.Normals)
        fixed (Vector4* tan = mesh.Tangents, weights = skin?.Weights)
        fixed (Vector2* uv0 = uv[0], uv1 = uv[1], uv2 = uv[2], uv3 = uv[3])
        fixed (float* room = mesh.Room)
        fixed (uint* col = mesh.Colors, idx = mesh.Indices, bones = skin?.Bones)
        fixed (ulong* key = &mesh.ArenaKey)
        fixed (int* refusedAt = &mesh.ArenaRefused)
        {
            var m = new MeshIn
            {
                Positions = pos, Normals = nrm, Tangents = tan, Uv0 = uv0, Uv1 = uv1, Uv2 = uv2, Uv3 = uv3, Colors = col, Room = room, Indices = idx,
                Bones = bones, Weights = weights, Verts = mesh.Positions.Length, NormalCount = mesh.Normals.Length, TangentCount = mesh.Tangents.Length,
                UvCount0 = uv[0].Length, UvCount1 = uv[1].Length, UvCount2 = uv[2].Length, UvCount3 = uv[3].Length,
                ColorCount = mesh.Colors.Length, RoomCount = mesh.Room.Length, IndexCount = mesh.Indices.Length, Skinned = skin != null ? 1 : 0,
            };
            if (hashes != null) { cxrs_arena_content(&m, hashes); return 0; }
            if (unique is ulong own) return Loaded(cxrs_arena_moving(&m, own, key), mesh);
            ulong* content = stackalloc ulong[2];
            int r = cxrs_arena_find(&m, *refusedAt, key, content);
            if (r != 0) return r > 0 ? r : Refused((Refusal)(-r));

            // not here yet: the order of its indices and its levels are cut with no lock held
            var i0 = new ushort[mesh.Indices.Length];
            for (int i = 0; i < i0.Length; i++) i0[i] = (ushort)mesh.Indices[i];
            MeshOpt.OptimizeIndices(i0, mesh.Positions);
            bool later = (_side.ByHand || _side.AsInSession || !SelfCheckGuard.Enabled) && i0.Length / 3 >= MeshLod.MinTris && MeshLod.On;
            ushort[] i1 = [], i2 = [];
            CutSizes cut = default;
            if (later) CutOnThreads();
            else if (i0.Length / 3 >= MeshLod.MinTris && MeshLod.On) cut = Cut(i0, mesh.Positions, mesh.Uv[0], mesh.Room, i1 = new ushort[i0.Length], i2 = new ushort[i0.Length]);
            fixed (ushort* p0 = i0, p1 = i1, p2 = i2)
            {
                var runs = new RunsIn { I0 = p0, I1 = p1, I2 = p2, N0 = i0.Length, N1 = cut.N1, N2 = cut.N2, Gain1 = cut.G1, Gain2 = cut.G2 };
                return Loaded(cxrs_arena_file(&m, content, &runs, later ? 1 : 0, key, refusedAt), mesh);
            }
        }
    }

    /// <summary>A range from vertices the caller has already interleaved in <paramref name="fmt"/>'s layout --
    /// <see cref="MeshChart"/>'s charted meshes, whose chart UVs split vertices and so cannot be derived from
    /// a <see cref="MeshDef"/>. Content-keyed and refcounted like <see cref="Acquire(MeshDef, SkinDef)"/>, but
    /// on a key space of its own: the two hashes are computed differently and must never collide.</summary>
    internal static int AcquireRaw(ulong content, Fmt fmt, int nv, ReadOnlySpan<float> interleaved,
                                  ushort[] i0, int n0, ushort[]? i1, int n1, ushort[]? i2, int n2,
                                  Vector3 bmin, Vector3 bmax, byte gain1 = 0, byte gain2 = 0)
    {
        int have = cxrs_arena_same_raw(content, nv, n0);
        if (have > 0) return have;
        if (!_side.PlacerLoaded) _side.PlacerLoaded = VulkanToolchain.Load(VulkanToolchain.VmaLibrary);
        int stride = StrideOf(fmt), floats = nv > 0 && interleaved.Length >= nv * stride ? nv * stride : 0;
        ReadOnlySpan<float> src = interleaved[..floats];
        float[] room = System.Buffers.ArrayPool<float>.Shared.Rent(floats);
        try
        {
            // vertices in the order the indices first ask for them, for the GPU's fetch
            ushort[] r0 = i0.AsSpan(0, n0).ToArray(), r1 = n1 > 0 && i1 != null ? i1.AsSpan(0, n1).ToArray() : [], r2 = n2 > 0 && i2 != null ? i2.AsSpan(0, n2).ToArray() : [];
            if (MeshOpt.OptimizeVertexFetch(room.AsSpan(0, floats), src, nv, stride, r0, r1, r2)) src = room.AsSpan(0, floats);
            else (r0, r1, r2) = (i0, r1.Length > 0 ? i1! : r1, r2.Length > 0 ? i2! : r2);
            Vector3* box = stackalloc Vector3[] { bmin, bmax };
            fixed (float* v = src)
            fixed (ushort* p0 = r0, p1 = r1, p2 = r2)
            {
                var runs = new RunsIn
                {
                    I0 = p0, I1 = p1, I2 = p2, N0 = n0, N1 = r1.Length > 0 ? n1 : 0, N2 = r2.Length > 0 ? n2 : 0, Gain1 = gain1, Gain2 = gain2,
                };
                int r = cxrs_arena_file_raw(content, fmt, v, floats, &runs, box);
                return r > 0 ? r : Refused((Refusal)(-r));
            }
        }
        finally { System.Buffers.ArrayPool<float>.Shared.Return(room); }
    }

    /// <summary>One more holder of <paramref name="range"/> (another object instanced from a placed model).</summary>
    internal static void AddRef(int range) => cxrs_arena_add_ref(range);

    /// <summary>Drop one reference; the last one frees the range at the next <see cref="Pump"/>, and its
    /// place goes back to its block only once the submits that could still draw it have passed.</summary>
    public static void Release(int range)
    {
        if (cxrs_arena_release(range) == 0 && _side.LogLeft-- > 0) _side.Log?.Info($"MeshArena: range {NameOf(range)} released more times than it was taken");
    }

    /// <summary>The model-cache post-eviction edge (<c>ModelCache.EvictingAfter</c>): runs after <c>TileBuild</c>
    /// and <c>DrawRecipe</c> have released their arena refs for <paramref name="model"/>. Drops the leaving model's
    /// shortcuts and counts a leak only when no other live model shares the range yet refs remain.</summary>
    internal static void Forget(ModelDef model)
    {
        foreach (NodeDef n in model.Nodes)
            if (n.Mesh is { ArenaKey: not 0 } m && cxrs_arena_forget(m.ArenaKey) is > 0 and int refs && _side.LogLeft-- > 0)
                _side.Log?.Info($"MeshArena: model '{model.Name}' was evicted while {refs} part(s) still draw its mesh");
    }

    /// <summary>Drop the shortcuts of synthesized merged meshes (e.g. <c>TileBuild</c> plans) once their ranges have been
    /// released.</summary>
    internal static void ForgetMeshes(ReadOnlySpan<MeshDef> meshes)
    {
        foreach (MeshDef m in meshes)
            if (m is { ArenaKey: not 0 }) cxrs_arena_forget_mesh(m.ArenaKey);
    }

    private static int Refused(Refusal why)
    {
        if (_side.LogLeft-- > 0) _side.Log?.Info($"MeshArena: REFUSED {RefusalName[(int)why]} -- this mesh draws nothing");
        if (why == Refusal.NoBlock && !_side.NoBlockSaid)
        {
            // named on screen and in the log, not an empty world
            _side.NoBlockSaid = true;
            _side.Log?.Always("MeshArena: VMA gave a store no virtual block -- the arena can place NO geometry");
            AlloyGate.Fail("the mesh arena has no VMA virtual block, so no world geometry can be placed");
        }
        return -1;
    }

    private static int Loaded(int range, MeshDef mesh)
    {
        if (range <= 0) return Refused((Refusal)(-range));
        Words w;
        if (_side.LogLeft <= 0 || cxrs_arena_words(range, &w) == 0 || w.Refs != 1) return range;
        _side.LogLeft--;
        Sums s = Now;
        _side.Log?.Info($"MeshArena: mesh {w.Cnt0 / 3} tris {w.Verts} verts -> range {NameOf(range)} {(IsSkinned(w.Format) ? "(skinned) " : "")}{(CarriesUvSets(w.Format) ? "(uv sets 1-3) " : "")}"
                        + $"(lod {w.Cnt1 / 3}/{w.Cnt2 / 3})"
                        + (mesh.Tangents.Length != 0 ? " +tangents" : " NO tangents")
                        + (mesh.Colors.Length != 0 ? " +paint" : "") + $", arena {Bytes(s.Placed)} of {Bytes(s.Held)} held");
        return range;
    }

    // ---------------------------------------------------------------- the coarser levels

    /// <summary><see cref="MeshLod"/>'s two levels, cut ONCE per distinct mesh, each with its opacity gain
    /// (<see cref="MeshSimplify.LeafGain"/>).</summary>
    private static CutSizes Cut(ReadOnlySpan<ushort> i0, ReadOnlySpan<Vector3> pos, ReadOnlySpan<Vector2> uv, ReadOnlySpan<float> room, Span<ushort> o1, Span<ushort> o2)
    {
        MeshSimplify.CutLodPair(i0, pos, uv, room, o1, out int n1, o2, out int n2);
        return new CutSizes
        {
            N1 = n1, N2 = n2,
            G1 = n1 > 0 ? MeshSimplify.LeafGain(i0, o1[..n1], pos) : (byte)0,
            G2 = n2 > 0 ? MeshSimplify.LeafGain(i0, o2[..n2], pos) : (byte)0,
        };
    }

    /// <summary><see cref="Cut"/> as the arena's own threads call it, with no lock held. A mesh it throws on keeps its
    /// full detail.</summary>
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void CutLevels(ushort* idx, int n, Vector3* pos, int verts, Vector2* uv, int uvs, float* room, int rooms, ushort* o1, ushort* o2, CutSizes* o)
    {
        try
        {
            if (n / 3 >= MeshLod.MinTris && MeshLod.On)
                *o = Cut(Native.Lent(idx, n), Native.Lent(pos, verts), Native.Lent(uv, uvs), Native.Lent(room, rooms), Native.Lent(o1, n), Native.Lent(o2, n));
        }
        catch (Exception e)
        {
            *o = default;
            _side.Log?.Info($"MeshArena: a mesh of {verts} vertices keeps its full detail, the cut of its levels failed -- {e.Message}");
        }
    }

    private static void CutOnThreads()
    {
        if (_side.Cutting || _side.ByHand) return;
        _side.Cutting = true;
        cxrs_arena_cut_with(&CutLevels, Math.Clamp(Environment.ProcessorCount / 4, 2, 4));
    }

    /// <summary>Mark <paramref name="range"/> as used by a cached static batch so future background LOD arrivals
    /// on it bump <see cref="StaticLodEpoch"/>. Lock-free once marked.</summary>
    internal static void MarkStaticRange(int range)
    {
        Row* r = RowOf(range);
        // whoever has the id got it after its row was written, and the mark stays for as long as the range: two plain reads do
        if (r->Hot.Id == (uint)range && r->Hot.Static == 0) cxrs_arena_mark_static(range);
    }

    // ---------------------------------------------------------------- read (lock-free, off the lent rows)

    /// <summary>Which mesh a range holds: content hash and hand-out generation, so a recycled range index is a
    /// different signature. What <see cref="MeshChart"/> keys its charted copy on.</summary>
    internal static ulong Sig(ulong content, uint gen) => content ^ ((ulong)gen << 48);

    /// <summary>The published tenant signature of <paramref name="range"/>, 0 for none. Lock-free.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static ulong SigOf(int range)
    {
        Row* r = RowOf(range);
        while (true)
        {
            uint seq = Begin(r);
            if (r->Hot.Id == (uint)range)
            {
                ulong sig = r->Hot.Sig;
                if (Whole(r, seq)) return sig;
            }
            if (Gone(range)) return 0;
        }
    }

    /// <summary>What one draw needs: the range's base vertex, and the index BYTE offset and count at
    /// <paramref name="lod"/>, falling back to the finest level that exists. False means the range is gone,
    /// empty, or its section has not been uploaded to the device yet.</summary>
    internal static bool Draw(int range, int lod, out int baseVertex, out nint off, out int count, out int level)
        => Pick(range, lod, true, out baseVertex, out off, out count, out level);

    /// <summary>The index runs alone, for a caller that has already bound its buffers. Same LOD fallback as
    /// <see cref="Draw"/>, and the same lock-free read.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool Runs(int range, int lod, out int baseVertex, out nint off, out int count, out int level)
        => Pick(range, lod, false, out baseVertex, out off, out count, out level);

    /// <summary>One read of the row for both. <paramref name="resident"/> is a constant at each call, so
    /// <see cref="Runs"/> pays nothing for it.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static bool Pick(int range, int lod, bool resident, out int baseVertex, out nint off, out int count, out int level)
    {
        Row* r = RowOf(range);
        while (true)
        {
            uint seq = Begin(r);
            if (r->Hot.Id == (uint)range)
            {
                int at = r->Hot.Base, first = r->Hot.First0, n = r->Hot.Cnt0, k = 0;
                Fmt fmt = r->Hot.Format;
                if (lod >= 2 && r->Hot.Cnt2 > 0 && r->Hot.Gain2 == 0) { first = r->Hot.First2; n = r->Hot.Cnt2; k = 2; }
                else if (lod >= 1 && r->Hot.Cnt1 > 0 && r->Hot.Gain1 == 0) { first = r->Hot.First1; n = r->Hot.Cnt1; k = 1; }
                if (Whole(r, seq))
                {
                    if (resident && !Resident(fmt)) break;
                    baseVertex = at; off = (nint)first * 2; count = n; level = k;
                    return n > 0;
                }
            }
            if (Gone(range)) break;
        }
        baseVertex = 0; off = 0; count = 0; level = 0;
        return false;
    }

    /// <summary>The range's two GENERATED runs, raw and with no fallback: byte offset and count at level 1
    /// and at level 2, both 0 for a level the simplifier declined. What a caller picking a level per VIEW
    /// needs -- it has to know which levels exist.</summary>
    internal static bool Levels(int range, out nint off1, out int cnt1, out nint off2, out int cnt2)
    {
        bool there = LeafLevels(range, out off1, out cnt1, out byte gain1, out off2, out cnt2, out byte gain2);
        if (gain1 != 0) { off1 = 0; cnt1 = 0; }
        if (gain2 != 0) { off2 = 0; cnt2 = 0; }
        return there;
    }

    /// <summary><see cref="Levels"/> with the leaf-card levels it leaves out, each with its gain: for the colour
    /// draw of a part whose shader pays the gain back in opacity, and for nothing else -- a caster, a CPU-picked
    /// level or an opaque part drawing a share of a mesh's cards just draws a thinner mesh.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool LeafLevels(int range, out nint off1, out int cnt1, out byte gain1, out nint off2, out int cnt2, out byte gain2)
    {
        Row* r = RowOf(range);
        while (true)
        {
            uint seq = Begin(r);
            if (r->Hot.Id == (uint)range)
            {
                int f1 = r->Hot.First1, n1 = r->Hot.Cnt1, f2 = r->Hot.First2, n2 = r->Hot.Cnt2;
                byte g1 = r->Hot.Gain1, g2 = r->Hot.Gain2;
                if (Whole(r, seq))
                {
                    off1 = (nint)f1 * 2; cnt1 = n1; gain1 = g1; off2 = (nint)f2 * 2; cnt2 = n2; gain2 = g2;
                    return range != 0;
                }
            }
            if (!Gone(range)) continue;
            off1 = 0; cnt1 = 0; off2 = 0; cnt2 = 0; gain1 = 0; gain2 = 0;
            return false;
        }
    }

    /// <summary>The mesh's own-space box and bounding sphere. False = no such range.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool Bounds(int range, out Vector3 bmin, out Vector3 bmax, out Vector3 center, out float radius)
    {
        Row* r = RowOf(range);
        while (true)
        {
            uint seq = Begin(r);
            if (r->Hot.Id == (uint)range)
            {
                Vector3 lo = r->Bound.Min, hi = r->Bound.Max, mid = r->Bound.Center;
                float far = r->Bound.Radius;
                if (Whole(r, seq))
                {
                    bmin = lo; bmax = hi; center = mid; radius = far;
                    return range != 0;
                }
            }
            if (!Gone(range)) continue;
            bmin = bmax = center = default; radius = 0f;
            return false;
        }
    }

    /// <summary>Which vertex format <paramref name="range"/> lives in, for the draw that has to pick a VAO;
    /// <see cref="Fmt.Static"/> for no such range.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static Fmt FormatOf(int range)
    {
        Row* r = RowOf(range);
        while (true)
        {
            uint seq = Begin(r);
            if (r->Hot.Id == (uint)range)
            {
                Fmt fmt = r->Hot.Format;
                if (Whole(r, seq)) return fmt;
            }
            if (Gone(range)) return Fmt.Static;
        }
    }

    /// <summary>Does <paramref name="range"/> live in one of the skinned layouts -- the bone slots and weights
    /// a palette draw reads at locations 8 and 9? False for a range that is gone.</summary>
    internal static bool SkinnedRange(int range) => IsSkinned(FormatOf(range));

    // ---------------------------------------------------------------- report

    /// <summary>One clause of the <c>[alloy]</c> period line: the distinct meshes held, the parts they serve,
    /// what the placements come to against what the buffers hold, the bytes the per-part path would have held
    /// for the same geometry and the DIFFERENCE, any refusal, and the places still parked on a submit.</summary>
    internal static string Stats(int frames)
    {
        Sums s = Now;
        string why = "";
        for (int k = 1; k < Refusals; k++) if (s.Refused[k] > 0) why += $" {RefusalName[k]} {s.Refused[k]}";
        if (s.Acquired == 0 && why.Length == 0) return "";
        float share = s.Meshes > 0 ? (float)s.Holders / s.Meshes : 0f;
        return $"arena {s.Meshes} meshes / {s.Holders} holders ({share:0.0}x shared), placed {Bytes(s.Placed)} of {Bytes(s.Held)} held"
               + (s.Unshared > s.Placed ? $" against {Bytes(s.Unshared)} one-copy-per-holder -- {Bytes(s.Unshared - s.Placed)} saved" : "")
               + $", normals {s.Welded} from the parse" + (s.NoNormals > 0 ? $" / {s.NoNormals} WITHOUT" : "")
               + (s.Freed > 0 ? $", {s.Freed} freed" : "")
               + (why.Length > 0 ? $", REFUSED{why}" : "")
               + (s.Stale > 0 ? $", {s.Stale} call(s) with the id of a range long gone REFUSED" : "")
               + (s.Retired > 0 ? $", {s.Retired} seat(s) given up" : "")
               + (s.OverReleased > 0 ? $", {s.OverReleased} OVER-RELEASED" : "")
               + (s.HeldPastEviction > 0 ? $", {s.HeldPastEviction} HELD PAST EVICTION" : "")
               + (s.Collisions > 0 ? $", {s.Collisions} content collisions" : "")
               + (s.Parked > 0 ? $", {s.Parked} place(s) waiting on a submit" : "")
               + $", host mirror {Bytes(s.Host)}"
               + DynStats();
    }

    private static string Bytes(long b)
        => b >= 1 << 20 ? $"{b >> 20} MiB" : b >= 1 << 10 ? $"{b >> 10} KiB" : $"{b} B";

    internal static string Describe()
    {
        Sums s = Now;
        return s.Acquired == 0 ? "no meshes held"
             : $"{s.Meshes} distinct meshes serving {s.Holders} holders, {Bytes(s.Placed)} of {Bytes(s.Held)} held"
               + (s.Refused[(int)Refusal.Section] > 0 ? "; a vertex section has refused a mesh" : "")
               + (s.Refused[(int)Refusal.Elements] > 0 ? "; the element arena has refused a run" : "")
               + (s.Refused[(int)Refusal.NoBlock] > 0 ? "; VMA gave it no virtual block" : "");
    }

    /// <summary>Does <paramref name="mesh"/> have a shortcut into the arena?</summary>
    internal static bool Has(MeshDef mesh) => cxrs_arena_leads(mesh.ArenaKey) != 0;
}

internal static class MeshArenaDraw
{
    /// <summary>Range <paramref name="range"/>'s draw arguments at LOD <paramref name="lod"/>: the index
    /// count, the byte offset into the shared element buffer and the base vertex. False when the range is not
    /// resident or has no geometry -- a counted refusal the feed re-asks next frame, never a silent hole.</summary>
    internal static bool Draw(int range, int lod, out int indexCount, out nint indexOffset, out int baseVertex)
        => MeshArena.Runs(range, lod, out baseVertex, out indexOffset, out indexCount, out _);
}
