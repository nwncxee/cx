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
/// index. Rust writes it.</summary>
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
    /// <summary>What its material marks it as, by its number: 0 for nothing, 2 skin, 3 strands (<c>cx_core::alloy::db::kind</c>).</summary>
    public byte Kind;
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
    /// <summary>What the row is cut into batches on (<c>cx_core::alloy::db::cut</c>).</summary>
    [FieldOffset(40)] public ulong Word;
    [FieldOffset(64)] public BatchRow Row;
}

/// <summary><b>The stage of a pass over the draw seats</b>: Rust (<c>cx_core::alloy::db::stage</c>) takes a worker's share of the
/// ranks in one call, gives every settled slot its row again and names the ranks that need the full stage; C# resolves the textures and
/// colours of those, and a second call writes them.
/// <para>The game thread fills a <see cref="Pass"/> and waits; each worker calls <see cref="Share"/> and then <see cref="Write"/>
/// for a share of its own, and writes only what its ranks have. What a pass points to is pinned.</para></summary>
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
        /// <summary>What each row is cut into batches on.</summary>
        public ulong* Word;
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
        public float* BobUp;
        public Matrix4x4* BobBy;
        /// <summary>By object, a reference to the first detail model it ships, of which only null or not is read.</summary>
        public nint* Authored;
        public Columns* Columns;
        /// <summary>From the start of a share on, what C# resolved for the full stage.</summary>
        public Todo* Todo;
        /// <summary>Lists of the whole pass, two entries a rank, of which a share has those of its own: slots whose record is to be
        /// sent, casters that changed (<see cref="Touch"/>), slots whose bounds are to be sent.</summary>
        public int* Dirty, Touched, Bounds;
        public BonePalette* PoseNow, PoseBefore;
        public long PartClock, ObjClock;
        public int Poses, DanglyFrame;
        public float UnseenOpacity;
        public bool UnseenGlow, OutlineOnly, Leaves, Track;
        public int Routed, Slots, Objects, Epoch, Frame, TexSerial, LodEpoch;
        public bool AnyWet, AnyBob, Lighting;
        public Levels Lod;
    }

    /// <summary>Where a share's names start in <see cref="Pass.Left"/>, how many there are, and how many ranks it settled.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Shared { public int From, Left, Settled; }

    /// <summary>The columns of the slots that the full stage has to itself.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Columns
    {
        public byte* Cls, Src, Dst, Wash, Decal;
        public bool* NoCull, Moves;
        public int* Entry;
        public Vector4* Feat;
        public float* Cos, Sin;
        public int* Tid, Slots;
        public nint* IdxOff;
        public int* IdxCount, BaseVertex;
        public float* CentreX, CentreY, CentreZ, Radius, BoxX, BoxY, BoxZ, BoxRadius;
        public Box* WorldBox;
        public CullBox* CullBox;
        public Sphere* CastSphere;
        public float* CastSlack;
        public Matrix4x4* CastModel;
        public int* CastMovedAt;
        public bool* CastOk, CastFaded, Fading;
        public uint* CastKey;
        public int* MovedAt, DanglyAt;
    }

    /// <summary>What only C# knows of a part it resolved.</summary>
    [Flags]
    internal enum Fact : uint
    {
        /// <summary>A handle on its record moved: the record is sent.</summary>
        Renamed = 1 << 0,
        /// <summary>Its class, wash or environment did: the record counts as written.</summary>
        Restated = 1 << 1,
        /// <summary>It is not drawn, and only <see cref="Renamed"/> is asked.</summary>
        NotDrawn = 1 << 2,
        /// <summary>It is settled, and here to be audited.</summary>
        Settled = 1 << 3,
        /// <summary>It dissolves, of a class past the blended.</summary>
        Dissolves = 1 << 4,
        /// <summary>Its model is an effect. Asked only of a record that is written from nothing.</summary>
        Effect = 1 << 5,
        /// <summary><see cref="AlloyRenderer.DbDecalGround"/>.</summary>
        Ground = 1 << 6,
        /// <summary>A blended part without a diffuse.</summary>
        Bare = 1 << 7,
        /// <summary><see cref="TileHlod.IsProxySlot"/>.</summary>
        Proxy = 1 << 8,
        /// <summary><see cref="ContentPrograms.MayMove"/>.</summary>
        Deforms = 1 << 9,
        /// <summary>Were it a mover, it would be in the motion vectors, and with its pair's own cut.</summary>
        Joins = 1 << 10,
        Cuts = 1 << 11,
        /// <summary>Its content pair casts for it though it is blended and posed.</summary>
        Casts = 1 << 12,
        /// <summary>Its part is gone, and only its seat is still there: it casts nothing.</summary>
        Gone = 1 << 13,
        /// <summary>It is leaves or blades low over the ground, which hold next to no snow. Asked when <see cref="Effect"/> is.</summary>
        Plant = 1 << 14,
    }

    /// <summary>One part to stage in full. Rust answers <see cref="Why"/>: a bit per reason its record was written, with
    /// <see cref="Missed"/> when it was settled.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Todo { public int Rank; public Fact Facts; public int Feat; public float Slack; public uint Why; }

    /// <summary>One seat the fold stages ahead of a pass, with what only C# knows of it: <see cref="Fact.Effect"/>, <see cref="Fact.Plant"/>,
    /// <see cref="Fact.Bare"/>, <see cref="Fact.Deforms"/>, <see cref="Fact.Casts"/> and <see cref="Fact.Gone"/>, and the mask of the maps that are bound.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Seated { public int Slot; public Fact Facts; public int Feat; public float Slack; public int Maps; }

    internal const uint Missed = 1u << 31;

    /// <summary>The low bits of an entry of <see cref="Pass.Touched"/>, whose slot is above them: still scenery's box moved; whether it
    /// casts changed, and it does now.</summary>
    internal static class Touch { internal const int StillBox = 1, Flipped = 2, Casts = 4, Shift = 3; }

    /// <summary>The words of a record a sample shows.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Glimpse { public float Alpha; public Vector3 Ambient; public float Diffuse, Emissive, Slots; }

    /// <summary>What a share wrote: how long its pieces of the lists are, and counts.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Wrote
    {
        public int Dirty, Touched, Bounds;
        public int Stable, Dissolve, Moved, Other, Boxes, CastsOn, CastsOff, Tiles, Objects, Creatures;
        /// <summary>Parts whose shadow began or ceased to fade with them.</summary>
        public int Fades;
        /// <summary>Settled parts whose audit wrote.</summary>
        public int Misses;
        /// <summary>A part whose record was written for no move, with its words before and after; none when <see cref="SampleWhy"/> is 0.</summary>
        public int Sample;
        public uint SampleWhy;
        public Glimpse Before, After;
    }

    [DllImport("cxrs")] private static extern IntPtr cxrs_stage_new(IntPtr seats, IntPtr recipes, IntPtr arena, SettledStage** settled, int* layout, int n);
    [DllImport("cxrs")] private static extern void cxrs_stage_share(IntPtr t, Pass* pass, int w, int chunks, Shared* did);
    [DllImport("cxrs")] private static extern void cxrs_stage_write(IntPtr t, Pass* pass, int from, int n, Wrote* did);
    [DllImport("cxrs")] private static extern void cxrs_stage_fold(IntPtr t, Pass* pass, Seated* seats, int n, Wrote* did);

    private static readonly IntPtr _table = Open(out Settled);
    /// <summary>One per slot, which the full stage of that slot writes.</summary>
    internal static readonly Col<SettledStage> Settled;

    private static IntPtr Open(out Col<SettledStage> settled)
    {
        Pass p; Levels v; BatchRow r; SettledStage s; Shared d; Unseen.Dim u; DrawRecordBlock b; ParamRow m; Columns c; Todo o; Glimpse g; Wrote w; Seated f;
        ReadOnlySpan<int> layout =
        [
            sizeof(Pass), At(&p, &p.Slot), At(&p, &p.Cls), At(&p, &p.Dis), At(&p, &p.Verdict), At(&p, &p.Dissolving), At(&p, &p.Row), At(&p, &p.Word),
            At(&p, &p.Left), At(&p, &p.Bone), At(&p, &p.Lit), At(&p, &p.TexStamp), At(&p, &p.Record), At(&p, &p.Params), At(&p, &p.Sphere),
            At(&p, &p.Entered), At(&p, &p.Composed), At(&p, &p.Wet), At(&p, &p.Bobs), At(&p, &p.BobUp), At(&p, &p.BobBy), At(&p, &p.Authored),
            At(&p, &p.Columns), At(&p, &p.Todo), At(&p, &p.Dirty), At(&p, &p.Touched), At(&p, &p.Bounds), At(&p, &p.PoseNow), At(&p, &p.PoseBefore),
            At(&p, &p.PartClock), At(&p, &p.ObjClock), At(&p, &p.Poses), At(&p, &p.DanglyFrame), At(&p, &p.UnseenOpacity), At(&p, &p.UnseenGlow),
            At(&p, &p.OutlineOnly), At(&p, &p.Leaves), At(&p, &p.Track), At(&p, &p.Routed), At(&p, &p.Slots),
            At(&p, &p.Objects), At(&p, &p.Epoch), At(&p, &p.Frame), At(&p, &p.TexSerial), At(&p, &p.LodEpoch),
            At(&p, &p.AnyWet), At(&p, &p.AnyBob), At(&p, &p.Lighting), At(&p, &p.Lod),
            sizeof(Levels), At(&v, &v.Eye), At(&v, &v.Scale), At(&v, &v.Px1), At(&v, &v.Px2), At(&v, &v.CharPx1), At(&v, &v.CharPx2),
            At(&v, &v.Bias), At(&v, &v.Player), At(&v, &v.On), At(&v, &v.Chars), At(&v, &v.PlayerFull),
            sizeof(BatchRow), At(&r, &r.Slot), At(&r, &r.Entry), At(&r, &r.IdxCount), At(&r, &r.BaseVertex), At(&r, &r.Vao), At(&r, &r.Item),
            At(&r, &r.Tid), At(&r, &r.Slots), At(&r, &r.Feat), At(&r, &r.Blend), At(&r, &r.Lvl), At(&r, &r.Range), At(&r, &r.IdxCount1),
            At(&r, &r.IdxCount2), At(&r, &r.Gain1), At(&r, &r.Gain2), At(&r, &r.IdxOff), At(&r, &r.IdxOff1), At(&r, &r.IdxOff2),
            At(&r, &r.Mode), At(&r, &r.GobKey), At(&r, &r.Cls), At(&r, &r.Src), At(&r, &r.Dst), At(&r, &r.Wash), At(&r, &r.Lit),
            At(&r, &r.Dis), At(&r, &r.NoCull), At(&r, &r.HasGob), At(&r, &r.Moved), At(&r, &r.Posed), At(&r, &r.Dangly), At(&r, &r.Decal),
            At(&r, &r.Precomputed), At(&r, &r.BaseRunOnly), At(&r, &r.Bakeable), At(&r, &r.MoverJoin), At(&r, &r.MoverCuts), At(&r, &r.Kind),
            sizeof(SettledStage), At(&s, &s.PartClock), At(&s, &s.ObjClock), At(&s, &s.RecGen), At(&s, &s.Enroll), At(&s, &s.Part),
            At(&s, &s.ComposeGen), At(&s, &s.LodEpoch), At(&s, &s.Valid), At(&s, &s.Cls), At(&s, &s.Dis), At(&s, &s.Ground), At(&s, &s.Word), At(&s, &s.Row),
            sizeof(Shared), At(&d, &d.From), At(&d, &d.Left), At(&d, &d.Settled),
            sizeof(Unseen.Dim), At(&u, &u.Amount), At(&u, &u.In),
            sizeof(DrawRecordBlock), At(&b, &b.Model), At(&b, &b.Cos), At(&b, &b.Sin), At(&b, &b.Dissolve), At(&b, &b.Alpha), At(&b, &b.AmbR),
            At(&b, &b.DifR), At(&b, &b.EmiR), At(&b, &b.PbrR), At(&b, &b.Slots), At(&b, &b.PbrX), At(&b, &b.FeatX), At(&b, &b.Prev), At(&b, &b.Ext),
            sizeof(ParamRow), At(&m, &m.Specularity), At(&m, &m.Roughness), At(&m, &m.Metallicness), At(&m, &m.SlotFlags), At(&m, &m.CustomR),
            At(&m, &m.Ext), At(&m, &m.DisplacementOffset), At(&m, &m.Glass), At(&m, &m.Pane),
            sizeof(Columns), At(&c, &c.Cls), At(&c, &c.Src), At(&c, &c.Dst), At(&c, &c.Wash), At(&c, &c.Decal), At(&c, &c.NoCull), At(&c, &c.Moves),
            At(&c, &c.Entry), At(&c, &c.Feat), At(&c, &c.Cos), At(&c, &c.Sin), At(&c, &c.Tid), At(&c, &c.Slots), At(&c, &c.IdxOff), At(&c, &c.IdxCount),
            At(&c, &c.BaseVertex), At(&c, &c.CentreX), At(&c, &c.CentreY), At(&c, &c.CentreZ), At(&c, &c.Radius), At(&c, &c.BoxX), At(&c, &c.BoxY),
            At(&c, &c.BoxZ), At(&c, &c.BoxRadius), At(&c, &c.WorldBox), At(&c, &c.CullBox), At(&c, &c.CastSphere), At(&c, &c.CastSlack),
            At(&c, &c.CastModel), At(&c, &c.CastMovedAt), At(&c, &c.CastOk), At(&c, &c.CastFaded), At(&c, &c.Fading), At(&c, &c.CastKey),
            At(&c, &c.MovedAt), At(&c, &c.DanglyAt),
            sizeof(Todo), At(&o, &o.Rank), At(&o, &o.Facts), At(&o, &o.Feat), At(&o, &o.Slack), At(&o, &o.Why),
            sizeof(Glimpse), At(&g, &g.Alpha), At(&g, &g.Ambient), At(&g, &g.Diffuse), At(&g, &g.Emissive), At(&g, &g.Slots),
            sizeof(Wrote), At(&w, &w.Dirty), At(&w, &w.Touched), At(&w, &w.Bounds), At(&w, &w.Stable), At(&w, &w.Dissolve), At(&w, &w.Moved),
            At(&w, &w.Other), At(&w, &w.Boxes), At(&w, &w.CastsOn), At(&w, &w.CastsOff), At(&w, &w.Tiles), At(&w, &w.Objects), At(&w, &w.Creatures),
            At(&w, &w.Fades), At(&w, &w.Misses), At(&w, &w.Sample), At(&w, &w.SampleWhy), At(&w, &w.Before), At(&w, &w.After),
            sizeof(Seated), At(&f, &f.Slot), At(&f, &f.Facts), At(&f, &f.Feat), At(&f, &f.Slack), At(&f, &f.Maps),
        ];
        SettledStage* at;
        IntPtr t;
        fixed (int* l = layout) t = cxrs_stage_new(SeatTable.Table, DrawRecipe.Table, MeshArena.Lent, &at, l, layout.Length);
        if (t == IntPtr.Zero) throw new InvalidOperationException("the stage's structs are not Rust's");
        settled = new(at, SeatTable.Part.Length);
        return t;
    }

    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_stage_audit(IntPtr t, Pass* pass, IntPtr poses);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_stage_audited(IntPtr t, int k, byte** name, int* len);

    /// <summary>Of how many frames a settled part is staged in full in one, as Rust has it (<c>AUDIT_EVERY</c>).</summary>
    internal const int AuditEvery = 64;

    /// <summary>Looks through a 64th of the seats for staged words that speak of somebody else, for <see cref="Audited"/>, after the
    /// first pass of a frame. It changes nothing. Answers the whole walks made so far.</summary>
    internal static long Audit(Pass* pass) => cxrs_stage_audit(_table, pass, PoseTable.Handle);

    /// <summary>What the last whole walk found, by kind; the kinds it found none of are left out.</summary>
    internal static string Audited()
    {
        var all = new System.Text.StringBuilder();
        byte* name;
        int len;
        for (int k = 0, found; (found = cxrs_stage_audited(_table, k, &name, &len)) >= 0; k++)
            if (found != 0) all.Append(all.Length == 0 ? " " : ", ").Append(System.Text.Encoding.UTF8.GetString(name, len)).Append(' ').Append(found);
        return all.ToString();
    }

    /// <summary>Stages worker <paramref name="w"/>'s share of the pass, cut in <paramref name="chunks"/>.</summary>
    internal static Shared Share(Pass* pass, int w, int chunks)
    {
        Shared did;
        cxrs_stage_share(_table, pass, w, chunks, &did);
        return did;
    }

    /// <summary>Stages in full the <paramref name="n"/> parts at <paramref name="from"/> on of <see cref="Pass.Todo"/>, where a share starts.</summary>
    internal static Wrote Write(Pass* pass, int from, int n)
    {
        Wrote did;
        cxrs_stage_write(_table, pass, from, n, &did);
        return did;
    }

    /// <summary>Stages <paramref name="n"/> seats ahead of any pass, in their order. Of <paramref name="pass"/> it reads no list by rank, and
    /// writes the records, the bounds and up to two entries a seat on each of the three lists.</summary>
    internal static Wrote Fold(Pass* pass, Seated* seats, int n)
    {
        Wrote did;
        cxrs_stage_fold(_table, pass, seats, n, &did);
        return did;
    }

    /// <summary>An array that stays where it is, for a <see cref="Pass"/> to point to.</summary>
    internal static T[] Pinned<T>(int n) where T : unmanaged => GC.AllocateArray<T>(n, pinned: true);

    /// <summary>Where a <see cref="Pinned"/> array is.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static T* Place<T>(T[] pinned) where T : unmanaged => (T*)Unsafe.AsPointer(ref MemoryMarshal.GetArrayDataReference(pinned));
}
