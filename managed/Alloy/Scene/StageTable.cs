using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;
using static CX.Framework.StructPlace;

namespace CX.Alloy;

/// <summary>Everything the serial batch-cut walk needs about ONE staged draw, in rank order: the stage already visits the
/// slot (and in parallel), so it writes the row and the cut streams it rather than gathering ~20 columns at a scattered
/// index. Rust writes it for a settled slot, <see cref="AlloyRenderer.StageRange"/> for the others.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct BatchRow
{
    public int Slot, Entry, IdxCount, BaseVertex, Vao, Item, Tid, Slots, Feat, Blend, Lvl;
    public int Range, IdxCount1, IdxCount2;
    public byte Gain1, Gain2;
    public nint IdxOff, IdxOff1, IdxOff2;
    public uint Mode;
    public IntPtr GobKey;
    public byte Cls, Src, Dst, Wash;
    public bool Lit, Dis, NoCull, HasGob, Moved, Posed, Dangly, Decal;
    public bool Precomputed, BaseRunOnly, Bakeable, MoverJoin, MoverCuts;
}

/// <summary>What a part's last stage that rewrote nothing produced: the row it wrote and what it was asked with, in a cache line
/// of its own. A slot whose marks, record epoch and texture memo still agree would write this row again.</summary>
[StructLayout(LayoutKind.Explicit, Size = 192)]
internal struct SettledStage
{
    [FieldOffset(0)] public long PartClock;
    [FieldOffset(8)] public long ObjClock;
    [FieldOffset(16)] public int RecGen;
    [FieldOffset(20)] public int Enroll;
    [FieldOffset(24)] public int Part;
    [FieldOffset(28)] public int ComposeGen;
    [FieldOffset(32)] public int LodEpoch;
    [FieldOffset(36)] public bool Valid;
    [FieldOffset(37)] public byte Cls;
    [FieldOffset(38)] public bool Dis;
    /// <summary>It is ground a decal sheet lies on (<see cref="AlloyRenderer.DbDecalGround"/>).</summary>
    [FieldOffset(39)] public bool Ground;
    [FieldOffset(64)] public BatchRow Row;
}

/// <summary><b>The stage of a pass over the draw seats</b>: Rust (<c>cx_core::alloy::db::stage</c>) takes a worker's share of the
/// ranks in one call, gives every settled slot its row again and names the ranks that need the full stage.
/// <para>The game thread fills a <see cref="Pass"/> and waits; each worker calls <see cref="Share"/> for a share of its own, and
/// writes only what its ranks have. What a pass points to is pinned.</para></summary>
internal static unsafe class StageTable
{
    /// <summary>How far a mesh level reaches.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Levels
    {
        public Vector3 Eye;
        public float Scale, Px1, Px2, CharPx1, CharPx2, Bias;
        public int Player;
        public bool On, Chars, PlayerFull;
    }

    /// <summary>What a pass has, the same for all its workers: lists by rank, columns by slot and by object, and what does not
    /// change before the last worker is done.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Pass
    {
        public int* Slot;
        public byte* Cls;
        public bool* Dis;
        public byte* Verdict, Dissolving;
        public BatchRow* Row;
        /// <summary>From the start of a share on, its ranks left to the full stage: twice the rank, one more for a settled slot
        /// whose turn it is to be audited.</summary>
        public int* Left;
        public int* Bone;
        public bool* Lit;
        public int* TexStamp;
        public DrawRecordBlock* Record;
        public ParamRow* Params;
        public Sphere* Sphere;
        public long* Entered;
        public int* Composed;
        public uint* Wet;
        public byte* Bobs;
        /// <summary>By object, a reference to the first detail model it ships, of which only null or not is read.</summary>
        public nint* Authored;
        public int Routed, Slots, Objects, Epoch, Frame, TexSerial, LodEpoch;
        public bool AnyWet, AnyBob, Lighting;
        public Levels Lod;
    }

    /// <summary>Where a share's names start in <see cref="Pass.Left"/>, how many there are, and how many ranks it settled.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Shared { public int From, Left, Settled; }

    [DllImport("cxrs")] private static extern IntPtr cxrs_stage_new(IntPtr seats, SettledStage** settled, int* layout, int n);
    [DllImport("cxrs")] private static extern void cxrs_stage_share(IntPtr t, Pass* pass, int w, int chunks, Shared* did);

    private static readonly IntPtr _table = Open(out Settled);
    /// <summary>One per slot, which the full stage of that slot writes.</summary>
    internal static readonly Col<SettledStage> Settled;

    private static IntPtr Open(out Col<SettledStage> settled)
    {
        Pass p; Levels v; BatchRow r; SettledStage s; Shared d; Unseen.Dim u; DrawRecordBlock b; ParamRow m;
        ReadOnlySpan<int> layout =
        [
            sizeof(Pass), At(&p, &p.Slot), At(&p, &p.Cls), At(&p, &p.Dis), At(&p, &p.Verdict), At(&p, &p.Dissolving), At(&p, &p.Row),
            At(&p, &p.Left), At(&p, &p.Bone), At(&p, &p.Lit), At(&p, &p.TexStamp), At(&p, &p.Record), At(&p, &p.Params), At(&p, &p.Sphere),
            At(&p, &p.Entered), At(&p, &p.Composed), At(&p, &p.Wet), At(&p, &p.Bobs), At(&p, &p.Authored), At(&p, &p.Routed), At(&p, &p.Slots),
            At(&p, &p.Objects), At(&p, &p.Epoch), At(&p, &p.Frame), At(&p, &p.TexSerial), At(&p, &p.LodEpoch),
            At(&p, &p.AnyWet), At(&p, &p.AnyBob), At(&p, &p.Lighting), At(&p, &p.Lod),
            sizeof(Levels), At(&v, &v.Eye), At(&v, &v.Scale), At(&v, &v.Px1), At(&v, &v.Px2), At(&v, &v.CharPx1), At(&v, &v.CharPx2),
            At(&v, &v.Bias), At(&v, &v.Player), At(&v, &v.On), At(&v, &v.Chars), At(&v, &v.PlayerFull),
            sizeof(BatchRow), At(&r, &r.Slot), At(&r, &r.Entry), At(&r, &r.IdxCount), At(&r, &r.BaseVertex), At(&r, &r.Vao), At(&r, &r.Item),
            At(&r, &r.Tid), At(&r, &r.Slots), At(&r, &r.Feat), At(&r, &r.Blend), At(&r, &r.Lvl), At(&r, &r.Range), At(&r, &r.IdxCount1),
            At(&r, &r.IdxCount2), At(&r, &r.Gain1), At(&r, &r.Gain2), At(&r, &r.IdxOff), At(&r, &r.IdxOff1), At(&r, &r.IdxOff2),
            At(&r, &r.Mode), At(&r, &r.GobKey), At(&r, &r.Cls), At(&r, &r.Src), At(&r, &r.Dst), At(&r, &r.Wash), At(&r, &r.Lit),
            At(&r, &r.Dis), At(&r, &r.NoCull), At(&r, &r.HasGob), At(&r, &r.Moved), At(&r, &r.Posed), At(&r, &r.Dangly), At(&r, &r.Decal),
            At(&r, &r.Precomputed), At(&r, &r.BaseRunOnly), At(&r, &r.Bakeable), At(&r, &r.MoverJoin), At(&r, &r.MoverCuts),
            sizeof(SettledStage), At(&s, &s.PartClock), At(&s, &s.ObjClock), At(&s, &s.RecGen), At(&s, &s.Enroll), At(&s, &s.Part),
            At(&s, &s.ComposeGen), At(&s, &s.LodEpoch), At(&s, &s.Valid), At(&s, &s.Cls), At(&s, &s.Dis), At(&s, &s.Ground), At(&s, &s.Row),
            sizeof(Shared), At(&d, &d.From), At(&d, &d.Left), At(&d, &d.Settled),
            sizeof(Unseen.Dim), At(&u, &u.Amount), At(&u, &u.In),
            sizeof(DrawRecordBlock), At(&b, &b.Ext.Ext2.Y),
            sizeof(ParamRow), At(&m, &m.Ext.Ext2.Y),
        ];
        SettledStage* at;
        IntPtr t;
        fixed (int* l = layout) t = cxrs_stage_new(SeatTable.Table, &at, l, layout.Length);
        if (t == IntPtr.Zero) throw new InvalidOperationException("the stage's structs are not Rust's");
        settled = new(at, SeatTable.Part.Length);
        return t;
    }

    /// <summary>Stages worker <paramref name="w"/>'s share of the pass, cut in <paramref name="chunks"/>.</summary>
    internal static Shared Share(Pass* pass, int w, int chunks)
    {
        Shared did;
        cxrs_stage_share(_table, pass, w, chunks, &did);
        return did;
    }

    /// <summary>An array that stays where it is, for a <see cref="Pass"/> to point to.</summary>
    internal static T[] Pinned<T>(int n) where T : unmanaged => GC.AllocateArray<T>(n, pinned: true);

    /// <summary>Where a <see cref="Pinned"/> array is.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static T* Place<T>(T[] pinned) where T : unmanaged => (T*)Unsafe.AsPointer(ref MemoryMarshal.GetArrayDataReference(pinned));
}
