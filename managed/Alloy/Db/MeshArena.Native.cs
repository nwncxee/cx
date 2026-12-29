using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Threading;

namespace CX.Alloy.Db;

/// <summary>The arena as Rust keeps it (<c>cx_core::alloy::db::arena</c>, its owner <c>cx_alloy::arena</c>): the calls,
/// each under its lock for as long as it lasts, and the memory it lends, which any thread reads without one.</summary>
public static unsafe partial class MeshArena
{
    /// <summary>The arena's own numbers (<c>Head</c> in <c>arena/shared.rs</c>), then the pages of its rows.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct Head
    {
        public int Epoch, ReclaimEpoch, LodEpoch, StaticLodEpoch;
        /// <summary>Ranges the charter may still be offered, and ranges let go and not collected yet.</summary>
        public int Unoffered, Pending;
        public fixed uint Resident[Formats];
        public uint Device;
        /// <summary>The vertex buffers by format, then the index buffer; 0 for none.</summary>
        public fixed uint Buffers[Formats + 1];
        public fixed ulong Pages[1024];
    }

    /// <summary>What a draw is told of a range: the first cache line of a <c>Row</c>.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct Hot
    {
        public uint Seq, Id;
        public int Base, Cnt0, Cnt1, Cnt2, First0, First1, First2;
        public byte Gain1, Gain2;
        public Fmt Format;
        public byte Static;
        public ulong Sig;
        private ulong _p0, _p1;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Bound { public Vector3 Min, Max, Center; public float Radius; }

    [StructLayout(LayoutKind.Sequential, Size = 128)]
    private struct Row { public Hot Hot; public Bound Bound; }

    [StructLayout(LayoutKind.Sequential)]
    private struct Sums
    {
        public long Unshared, DynUploads, DynBytes, Rebuilt;
        public int Acquired, Freed, HeldPastEviction, Welded, NoNormals;
        public fixed int Refused[Refusals];
        public int Stale;
        public long Holders, Placed, Held, Host, LiveIndices;
        public fixed long LiveVerts[Formats];
        public int Meshes, High, Parked, OverReleased, Collisions, DynDropped, Retired;
        private int _p0;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Shape { public int Verts, Stride, Indices; public Fmt Format; private byte _p0, _p1, _p2; }

    [StructLayout(LayoutKind.Sequential)]
    private struct Words
    {
        public ulong Sig, Content;
        public int Refs;
        public uint Gen;
        public int Base, Verts, First0, First1, First2, Cnt0, Cnt1, Cnt2, Keys;
        public Bound Bound;
        public byte Gain1, Gain2;
        public Fmt Format;
        public bool Charted, Offered, Bake, Static;
        private byte _p0;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct MeshIn
    {
        public Vector3* Positions, Normals;
        public Vector4* Tangents;
        public Vector2* Uv0, Uv1, Uv2, Uv3;
        public uint* Colors;
        public float* Room;
        public uint* Indices, Bones;
        public Vector4* Weights;
        public int Verts, NormalCount, TangentCount, UvCount0, UvCount1, UvCount2, UvCount3, ColorCount, RoomCount, IndexCount, Skinned;
    }

    /// <summary>A mesh's index runs, full detail first; an empty one is a level that does not exist.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct RunsIn
    {
        public ushort* I0, I1, I2;
        public int N0, N1, N2;
        public byte Gain0, Gain1, Gain2;
        private byte _p0;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Grown { public uint Gone, Say; }

    [StructLayout(LayoutKind.Sequential)]
    private struct CutSizes { public int N1, N2; public byte G1, G2; }

    [StructLayout(LayoutKind.Sequential)]
    private struct PartsOut
    {
        public float* Positions, Normals, Uv;
        public uint* Tangents, Paint;
        public float* Sets, Room;
        public ushort* Indices;
        public int Verts, SetVerts, RoomVerts, IndexCount;
    }

    // Each takes the arena's lock and may wait for it, so none holds the garbage collector off.
    [DllImport("cxrs")] private static extern Head* cxrs_arena_view(int* sizes, int n);
    [DllImport("cxrs")] private static extern int cxrs_arena_again(ulong* key, int skinned);
    [DllImport("cxrs")] private static extern int cxrs_arena_find(MeshIn* m, int refusedAt, ulong* key, ulong* content);
    [DllImport("cxrs")] private static extern void cxrs_arena_content(MeshIn* m, ulong* content);
    [DllImport("cxrs")] private static extern int cxrs_arena_file(MeshIn* m, ulong* content, RunsIn* runs, int later, ulong* key, int* refusedAt);
    [DllImport("cxrs")] private static extern int cxrs_arena_moving(MeshIn* m, ulong unique, ulong* key);
    [DllImport("cxrs")] private static extern int cxrs_arena_same_raw(ulong content, int verts, int indices);
    [DllImport("cxrs")] private static extern int cxrs_arena_file_raw(ulong content, Fmt fmt, float* vertices, int floats, RunsIn* runs, Vector3* box);
    [DllImport("cxrs")] private static extern void cxrs_arena_add_ref(int range);
    [DllImport("cxrs")] private static extern int cxrs_arena_release(int range);
    [DllImport("cxrs")] private static extern int cxrs_arena_forget(ulong key);
    [DllImport("cxrs")] private static extern void cxrs_arena_forget_mesh(ulong key);
    [DllImport("cxrs")] private static extern int cxrs_arena_leads(ulong key);
    [DllImport("cxrs")] private static extern int cxrs_arena_drain(long stamp);
    [DllImport("cxrs")] private static extern void cxrs_arena_passed(int ask, int ran);
    [DllImport("cxrs")] private static extern long cxrs_arena_edge(long done);
    [DllImport("cxrs")] private static extern void cxrs_arena_lost();
    [DllImport("cxrs")] private static extern long cxrs_arena_reset();
    [DllImport("cxrs")] private static extern uint cxrs_arena_pump(uint device);
    [DllImport("cxrs")] private static extern long cxrs_arena_grow(int store, uint device, long frame);
    [DllImport("cxrs")] private static extern uint cxrs_arena_growing(int store);
    [DllImport("cxrs")] private static extern long cxrs_arena_reserve(int store);
    [DllImport("cxrs")] private static extern long cxrs_arena_reach(int store);
    [DllImport("cxrs")] private static extern int cxrs_arena_backed(int store, uint device, uint id, long bytes, long retryAt);
    [DllImport("cxrs")] private static extern void cxrs_arena_grew(int store, uint device, uint id, long bytes, long retryAt, Grown* o);
    [DllImport("cxrs")] private static extern void cxrs_arena_send(int store, uint device, delegate* unmanaged[Cdecl]<uint, long, byte*, long, int> up);
    [DllImport("cxrs")] private static extern void cxrs_arena_send_moved(uint device, delegate* unmanaged[Cdecl]<uint, long, byte*, long, int> up);
    [DllImport("cxrs")] private static extern void cxrs_arena_settle();
    [DllImport("cxrs")] private static extern int cxrs_arena_write_moving(int range, float* positions, float* uv, int n);
    [DllImport("cxrs")] private static extern void cxrs_arena_want_bake(int range);
    [DllImport("cxrs")] private static extern void cxrs_arena_mark_offered(int range);
    [DllImport("cxrs")] private static extern void cxrs_arena_return_offer(int range, ulong sig);
    [DllImport("cxrs")] private static extern void cxrs_arena_clear_offers();
    [DllImport("cxrs")] private static extern int cxrs_arena_next_offer(int* cursor);
    [DllImport("cxrs")] private static extern void cxrs_arena_mark_static(int range);
    [DllImport("cxrs")] private static extern int cxrs_arena_short(int share);
    [DllImport("cxrs")] private static extern int cxrs_arena_above_share(int share);
    [DllImport("cxrs")] private static extern void cxrs_arena_sums(Sums* o);
    [DllImport("cxrs")] private static extern void cxrs_arena_clear_moving_counts();
    [DllImport("cxrs")] private static extern int cxrs_arena_words(int range, Words* o);
    [DllImport("cxrs")] private static extern int cxrs_arena_at_seat(int seat);
    [DllImport("cxrs")] private static extern int cxrs_arena_read(int range, int coarsest, int bare, float* vertices, int floats, ushort* indices, int len, Shape* o);
    [DllImport("cxrs")] private static extern int cxrs_arena_vertex(int range, int v, float* o);
    [DllImport("cxrs")] private static extern int cxrs_arena_chartable(int range, Shape* o);
    [DllImport("cxrs")] private static extern int cxrs_arena_take_apart(int range, PartsOut* to);
    [DllImport("cxrs")] private static extern void cxrs_arena_cut_with(
        delegate* unmanaged[Cdecl]<ushort*, int, Vector3*, int, Vector2*, int, float*, int, ushort*, ushort*, CutSizes*, void> cut, int workers);
    [DllImport("cxrs")] private static extern int cxrs_arena_cut_one(int at);
    [DllImport("cxrs")] private static extern void cxrs_arena_caps(int verts, int indices, int ranges);
    [DllImport("cxrs")] private static extern void cxrs_arena_forget_device();
    [DllImport("cxrs")] private static extern void cxrs_arena_fake_resident(Fmt f);
    [DllImport("cxrs")] private static extern void cxrs_arena_flight(long now, long done);
    [DllImport("cxrs")] private static extern int cxrs_arena_unsent(int store, long* fromTo);
    [DllImport("cxrs")] private static extern void cxrs_arena_all_sent();
    [DllImport("cxrs")] private static extern void cxrs_arena_clear_cuts();

    private static readonly Head* _head = View();
    /// <summary>What the arena lends a reader, for one of Rust's.</summary>
    internal static IntPtr Lent => (IntPtr)_head;

    /// <summary>A range's id is its seat, then the seat's generation from bit 20 on.</summary>
    private const uint SeatMask = (1u << 20) - 1;

    /// <summary>The seat of <paramref name="range"/>, which the next mesh in it shares: for a table by seat, whose entries
    /// know their tenant by <see cref="SigOf"/>. Below 0 for none.</summary>
    internal static int SeatOf(int range) => range < 0 ? range : (int)((uint)range & SeatMask);

    /// <summary><paramref name="range"/> for a line of the log: seat 5's third mesh is <c>5.2</c>.</summary>
    private static string NameOf(int range) => $"{SeatOf(range)}.{range >> 20}";

    private static Head* View()
    {
        int* sizes = stackalloc int[]
        {
            sizeof(Row), sizeof(Sums), sizeof(Words), sizeof(MeshIn), sizeof(RunsIn),
            StrideOf(Fmt.Static), StrideOf(Fmt.Skinned), StrideOf(Fmt.StaticUv), StrideOf(Fmt.SkinnedUv),
        };
        Head* h = cxrs_arena_view(sizes, 9);
        return h != null ? h : throw new InvalidOperationException("the mesh arena is laid out otherwise in Rust");
    }

    /// <summary>The row of <paramref name="range"/>'s seat; one that says nobody when none was ever seated near it.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static Row* RowOf(int range)
    {
        uint seat = (uint)range & SeatMask;
        return (Row*)Volatile.Read(ref _head->Pages[seat >> 10]) + (seat & 1023);
    }

    /// <summary>The number to read <paramref name="r"/> under, before its id and then whatever is asked. All of it counts
    /// once <see cref="Whole"/> says so of the same number, and <c>arena/shared.rs</c> has the rule. Each reader takes
    /// only the words it is asked for, into locals, and goes round again rather than call itself: a copy of the line, or
    /// an <c>out</c> handed on, cost a draw twice as much.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static uint Begin(Row* r) => Volatile.Read(ref r->Hot.Seq);

    /// <summary>Whether all that was read since <see cref="Begin"/> gave <paramref name="seq"/> is of one write.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static bool Whole(Row* r, uint seq)
    {
        Volatile.ReadBarrier();
        return r->Hot.Seq == seq && (seq & 1) == 0;
    }

    /// <summary>Whether <paramref name="range"/> has no row any more, once no write is on: false says read it again.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    private static bool Gone(int range)
    {
        for (Row* r = RowOf(range); ; LetWrite())
        {
            uint seq = Begin(r), id = r->Hot.Id;
            if (Whole(r, seq)) return id != (uint)range;
        }
    }

    /// <summary>A write was on: it is a few stores long, unless its thread was taken off its core in it.</summary>
    private static void LetWrite()
    {
        Thread.SpinWait(16);
        Thread.Yield();
    }

    private static Sums Now { get { Sums s; cxrs_arena_sums(&s); return s; } }
}
