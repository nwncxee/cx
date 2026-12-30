using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using static CX.Framework.StructPlace;

namespace CX.Alloy;

/// <summary><b>The list of casters</b>: who casts a shadow, in batches for the GPU to cull. It is Rust's
/// (<c>cx_core::alloy::db::casters</c>), brought up to date and staged in one call each a frame, and read in place.
/// <para>The game thread makes every call. The stage's workers read <see cref="Seats"/> and <see cref="Rows"/> while no call is made, and
/// count and write the slots they admit (<see cref="CasterPass.NoteSlotAdmit"/>).</para></summary>
internal static unsafe class CasterTable
{
    /// <summary>How a frame came by its list: it stood or took who came, or it was collected, for the reason.</summary>
    internal enum How { Refreshed, Admitted, World, Epoch, Late, Posed }

    /// <summary>What the shaders of a content pair make of a caster (<c>casters::traits</c>).</summary>
    [Flags]
    internal enum Traits : byte { None = 0, Casts = 1 << 0, CastsBlended = 1 << 1, Cuts = 1 << 2, Alpha = 1 << 3 }

    /// <summary><c>casters::flags</c>.</summary>
    [Flags]
    internal enum Flag : uint
    {
        None = 0, FlipsCollect = 1 << 0, RefreshAll = 1 << 1, TouchedMore = 1 << 2, Masks = 1 << 3, Characters = 1 << 4, PlayerWhole = 1 << 5,
        MovingSource = 1 << 6,
    }

    /// <summary>What a frame has: columns by slot and by object, which are pinned, and numbers.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Pass
    {
        public StageTable.Columns* Columns;
        public IntPtr* Held;
        public int* Bone, Slots;
        public bool* Coverage, Cloth;
        public int* ClothMoved;
        public nint* Authored, EnvMap;
        public Traits* Traits;
        public int* Touched;
        public int TouchedCount, Features, Frame, Turn, Generation, Epoch, Hold;
        public float Least;
        public int Mask;
        public float MaskHoles, MaskGraded;
        public int MaskDither, Player;
        public Flag Flags;
    }

    /// <summary>A row of the list, one cache line.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Row
    {
        public Vector3 C;
        public float R;
        public int Slot, Enroll, Object, Texture, Count;
        public uint First, Base;
        public int Staged, Seen;
        public ushort Content;
        public byte Format;
        public CasterPass.CasterCut Cut;
        public byte ClsByte;
        public bool Faded, Off, Moves, Skinned, Creature, Noted;

        public readonly AlloyClass Cls => (AlloyClass)ClsByte;
    }

    /// <summary>What is known of a slot, whether it is listed or not: its row in collect <see cref="Of"/>, the frames it was last cast in and last
    /// moved, and how many frames in a row.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Seat
    {
        public int Row, Of, CastAt, MovedAt, Enroll;
        public byte Moves;
    }

    /// <summary>Records that one draw takes, <see cref="Moving"/> of which move.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Batch
    {
        public long Key;
        public int Start, Len, Moving, Vao, Content;
        public byte Stage;
        public CasterPass.CasterCut Cut;
        /// <summary>A bit per <c>CasterGather.Set*</c> whose views may draw somebody of it.</summary>
        public byte Sets;
    }

    /// <summary>The numbers of the list and the staging (<c>cx_core::alloy::db::casters::Head</c>). C# writes <see cref="Invalidate"/>,
    /// <see cref="Drawn"/>, <see cref="List"/>, the lengths of the queues and, once a period, the counts.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Head
    {
        public int Count, Movers, Moving, Events, Ghosts, StillEvents, Held, MovingSpheres, EventSpheres, Collect, Generation;
        public int Epoch, FreshAt, CollectedAt, List, Before, Staged, Batches, Masked, Creatures, StagedRows, Tombstones;
        public int Tails, StagedCollect, StagedList, Drawn, Offs;
        public bool OffsMore, Invalidate;
        public Counts Counts;
    }

    /// <summary>How many slots were admitted since the last refresh. Workers count, past what the queue has room for too.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Admitted
    {
        public int Count;
        public bool More;
    }

    /// <summary>Since the last period line.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Counts
    {
        public long Listed, Movers, Ghosts, Visited, Touched, Collects, Posed, Came, Turned, Cloths, Degenerate, NoRecord;
        public long NotFinite, Masked, NoTexture, NoProgram, Textures, TexturesCut, Audits, Stale, DynamicOnly, Sourced;
        public long SourcedRecords, Over, Half, SourceAudits, SourceMissed, SourceExtra;
        public float TurnedRadius, TurnedMost;
        public int TurnedMostSlot;
    }

    /// <summary>How a frame came by its list, and of this frame the casters that came, those that changed between the still and the moving,
    /// and those that moved.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Did
    {
        public How How;
        public int Came, Flips, Movers;
    }

    /// <summary>What the list makes of one slot: whether there is anything to cast, by whose program, and the indices of the two coarser
    /// runs of its mesh, 0 for none.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Says
    {
        public uint Count1, Count2;
        public ushort Content;
        public bool Casts, Blended, Skinned;
    }

    /// <summary>What a frame's staging came to: <see cref="Changed"/> are the records that changed when it is neither <see cref="Whole"/> nor
    /// <see cref="More"/>, <see cref="From"/> the first that was put behind the others, below 0 for none, and <see cref="Moving"/> the
    /// records of the source for the moving ones.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Staged
    {
        public int* Changed;
        public int ChangedCount, Count, From, Moving;
        public bool Whole, More, Over, Half, Audited;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct View
    {
        public Head* Head;
        public Row* Rows;
        public Seat* Seats;
        public int* Movers, Moving, Events;
        public CasterPass.MoverSphere* Ghosts;
        public bool* GhostMoved;
        public int* Offs, Admits;
        public Admitted* Admitted;
        public CasterSrcRec* Source, MovingSource;
        public long* Key;
        public int* RowOf;
        public Batch* Batches;
        public CasterPass.MoverSphere* MovingSpheres, EventSpheres;
        public int Slots, GhostsMost, QueuedMost, MovingMost;
    }

    [DllImport("cxrs")] private static extern IntPtr cxrs_casters_new(IntPtr seats, IntPtr recipes, IntPtr arena, View* view, int* layout, int n);
    [DllImport("cxrs")] private static extern void cxrs_casters_refresh(IntPtr t, Pass* pass, int* order, int n, Did* did);
    [DllImport("cxrs")] private static extern void cxrs_casters_stage(IntPtr t, Pass* pass, Staged* did);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_casters_says(IntPtr t, Pass* pass, int slot, Says* says);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_casters_arrived(IntPtr t, uint id);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_casters_awaits(IntPtr t, uint id, byte forget);
    [DllImport("cxrs")] private static extern byte cxrs_casters_uncut(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_casters_drop(IntPtr t, byte how);
    [DllImport("cxrs")] private static extern void cxrs_casters_audit(IntPtr t, Pass* pass);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_casters_audited(IntPtr t, int k, byte** name, int* len);

    private static readonly IntPtr _table = Open(out _view);
    private static readonly View _view;
    /// <summary>For <see cref="CasterBakes"/>.</summary>
    internal static IntPtr Table => _table;

    private static IntPtr Open(out View view)
    {
        Pass p; Row r; Seat s; Batch b; Head h; Admitted a; Counts c; Did d; Staged g; CasterPass.MoverSphere m; CasterSrcRec e; Says y; View v;
        ReadOnlySpan<int> layout =
        [
            sizeof(Pass), At(&p, &p.Columns), At(&p, &p.Held), At(&p, &p.Bone), At(&p, &p.Slots), At(&p, &p.Coverage), At(&p, &p.Cloth),
            At(&p, &p.ClothMoved), At(&p, &p.Authored), At(&p, &p.EnvMap), At(&p, &p.Traits), At(&p, &p.Touched), At(&p, &p.TouchedCount),
            At(&p, &p.Features), At(&p, &p.Frame), At(&p, &p.Turn), At(&p, &p.Generation), At(&p, &p.Epoch), At(&p, &p.Hold), At(&p, &p.Least),
            At(&p, &p.Mask), At(&p, &p.MaskHoles), At(&p, &p.MaskGraded), At(&p, &p.MaskDither), At(&p, &p.Player), At(&p, &p.Flags),
            sizeof(Row), At(&r, &r.C), At(&r, &r.Slot), At(&r, &r.Enroll), At(&r, &r.Object), At(&r, &r.Texture), At(&r, &r.Count), At(&r, &r.First),
            At(&r, &r.Base), At(&r, &r.Staged), At(&r, &r.Seen), At(&r, &r.Content), At(&r, &r.Format), At(&r, &r.Cut), At(&r, &r.ClsByte),
            At(&r, &r.Faded), At(&r, &r.Off), At(&r, &r.Moves), At(&r, &r.Skinned), At(&r, &r.Creature), At(&r, &r.Noted),
            sizeof(Seat), At(&s, &s.Row), At(&s, &s.Of), At(&s, &s.CastAt), At(&s, &s.MovedAt), At(&s, &s.Enroll), At(&s, &s.Moves),
            sizeof(Batch), At(&b, &b.Key), At(&b, &b.Start), At(&b, &b.Len), At(&b, &b.Moving), At(&b, &b.Vao), At(&b, &b.Content), At(&b, &b.Stage),
            At(&b, &b.Cut), At(&b, &b.Sets),
            sizeof(Head), At(&h, &h.Count), At(&h, &h.Movers), At(&h, &h.Moving), At(&h, &h.Events), At(&h, &h.Ghosts), At(&h, &h.StillEvents),
            At(&h, &h.Held), At(&h, &h.MovingSpheres), At(&h, &h.EventSpheres), At(&h, &h.Collect), At(&h, &h.Generation), At(&h, &h.Epoch),
            At(&h, &h.FreshAt), At(&h, &h.CollectedAt), At(&h, &h.List), At(&h, &h.Before), At(&h, &h.Staged), At(&h, &h.Batches), At(&h, &h.Masked),
            At(&h, &h.Creatures), At(&h, &h.StagedRows), At(&h, &h.Tombstones), At(&h, &h.Tails), At(&h, &h.StagedCollect), At(&h, &h.StagedList),
            At(&h, &h.Drawn), At(&h, &h.Offs), At(&h, &h.OffsMore), At(&h, &h.Invalidate), At(&h, &h.Counts),
            sizeof(Admitted), At(&a, &a.Count), At(&a, &a.More),
            sizeof(Counts), At(&c, &c.Listed), At(&c, &c.Movers), At(&c, &c.Ghosts), At(&c, &c.Visited), At(&c, &c.Touched), At(&c, &c.Collects),
            At(&c, &c.Posed), At(&c, &c.Came), At(&c, &c.Turned), At(&c, &c.Cloths), At(&c, &c.Degenerate), At(&c, &c.NoRecord), At(&c, &c.NotFinite),
            At(&c, &c.Masked), At(&c, &c.NoTexture), At(&c, &c.NoProgram), At(&c, &c.Textures), At(&c, &c.TexturesCut), At(&c, &c.Audits),
            At(&c, &c.Stale), At(&c, &c.DynamicOnly), At(&c, &c.Sourced), At(&c, &c.SourcedRecords), At(&c, &c.Over), At(&c, &c.Half),
            At(&c, &c.SourceAudits), At(&c, &c.SourceMissed), At(&c, &c.SourceExtra), At(&c, &c.TurnedRadius), At(&c, &c.TurnedMost),
            At(&c, &c.TurnedMostSlot),
            sizeof(Did), At(&d, &d.How), At(&d, &d.Came), At(&d, &d.Flips), At(&d, &d.Movers),
            sizeof(Staged), At(&g, &g.Changed), At(&g, &g.ChangedCount), At(&g, &g.Count), At(&g, &g.From), At(&g, &g.Moving), At(&g, &g.Whole),
            At(&g, &g.More), At(&g, &g.Over), At(&g, &g.Half), At(&g, &g.Audited),
            sizeof(CasterPass.MoverSphere), At(&m, &m.Center.X), At(&m, &m.Center.Y), At(&m, &m.Center.Z), At(&m, &m.Radius),
            sizeof(CasterSrcRec), At(&e, &e.IndexCount), At(&e, &e.FirstIndex), At(&e, &e.BaseVertex), At(&e, &e.Slot), At(&e, &e.Batch),
            At(&e, &e.OutBase), At(&e, &e.SetFlag), At(&e, &e.Count1), At(&e, &e.First1), At(&e, &e.Count2), At(&e, &e.First2),
            sizeof(Says), At(&y, &y.Count1), At(&y, &y.Count2), At(&y, &y.Content), At(&y, &y.Casts), At(&y, &y.Blended), At(&y, &y.Skinned),
            sizeof(View), At(&v, &v.Head), At(&v, &v.Rows), At(&v, &v.Seats), At(&v, &v.Movers), At(&v, &v.Moving), At(&v, &v.Events),
            At(&v, &v.Ghosts), At(&v, &v.GhostMoved), At(&v, &v.Offs), At(&v, &v.Admits), At(&v, &v.Admitted), At(&v, &v.Source),
            At(&v, &v.MovingSource), At(&v, &v.Key), At(&v, &v.RowOf), At(&v, &v.Batches), At(&v, &v.MovingSpheres), At(&v, &v.EventSpheres),
            At(&v, &v.Slots), At(&v, &v.GhostsMost), At(&v, &v.QueuedMost), At(&v, &v.MovingMost),
        ];
        IntPtr t;
        fixed (View* to = &view) fixed (int* at = layout)
            t = cxrs_casters_new(SeatTable.Table, DrawRecipe.Table, MeshArena.Lent, to, at, layout.Length);
        if (t == IntPtr.Zero) throw new InvalidOperationException("the caster list's structs are not Rust's");
        return t;
    }

    private static readonly Head* _head = _view.Head;
    internal static ref Head Now => ref *_head;
    private static readonly Admitted* _admitted = _view.Admitted;
    internal static ref Admitted Admits => ref *_admitted;

    internal static readonly Col<Row> Rows = new(_view.Rows, _view.Slots);
    internal static readonly Col<Seat> Seats = new(_view.Seats, _view.Slots);
    /// <summary>Rows of this frame: who moved or came, who is of the moving ones, and who came or changed between the two, of which the
    /// views of the still ones have to know the first <see cref="Head.StillEvents"/>.</summary>
    internal static readonly Lent<int> Movers = new(_view.Movers, _view.Slots), Moving = new(_view.Moving, _view.Slots), Events = new(_view.Events, _view.Slots);
    /// <summary>The last sphere of each caster that went, and whether it was of the moving ones alone.</summary>
    internal static readonly Lent<CasterPass.MoverSphere> Ghosts = new(_view.Ghosts, _view.GhostsMost);
    internal static readonly Lent<bool> GhostMoved = new(_view.GhostMoved, _view.GhostsMost);
    /// <summary>Rows that were turned off, and slots that were admitted, outside the shadow slot.</summary>
    internal static readonly Col<int> Offs = new(_view.Offs, _view.QueuedMost), AdmittedSlots = new(_view.Admits, _view.QueuedMost);
    /// <summary>The records of the staging, and those of the moving ones once more.</summary>
    internal static readonly Lent<CasterSrcRec> Source = new(_view.Source, _view.Slots), MovingSource = new(_view.MovingSource, _view.MovingMost);
    internal static CasterSrcRec* SourceAt => _view.Source;
    internal static CasterSrcRec* MovingSourceAt => _view.MovingSource;
    /// <summary>By record: its batch's key, and its row, below 0 for one that draws nothing any more.</summary>
    internal static readonly Lent<long> Key = new(_view.Key, _view.Slots);
    internal static readonly Lent<int> RowOf = new(_view.RowOf, _view.Slots);
    /// <summary>C# writes one only in a check.</summary>
    internal static readonly Col<Batch> Batches = new(_view.Batches, _view.Slots);
    /// <summary>The moving ones, and who moved or came, by whom they belong to.</summary>
    internal static readonly Lent<CasterPass.MoverSphere> MovingSpheres = new(_view.MovingSpheres, _view.Slots), EventSpheres = new(_view.EventSpheres, _view.Slots);


    internal static Did Refresh(Pass* pass, ReadOnlySpan<int> order)
    {
        Did did;
        fixed (int* at = order) cxrs_casters_refresh(_table, pass, at, order.Length, &did);
        return did;
    }

    internal static Staged Stage(Pass* pass)
    {
        Staged did;
        cxrs_casters_stage(_table, pass, &did);
        return did;
    }

    /// <summary>For a check: what the list makes of <paramref name="slot"/>, whether or not it may cast.</summary>
    internal static Says SaysForCheck(Pass* pass, int slot)
    {
        Says says;
        cxrs_casters_says(_table, pass, slot, &says);
        return says;
    }

    /// <summary>A texture arrived, and may cut its casters otherwise than while it was on its way.</summary>
    internal static void Arrived(TexId id) => cxrs_casters_arrived(_table, id.Value);
    /// <summary>For a check: whether the next refresh looks for <paramref name="id"/>'s casters, which it does not once it was made to forget it.</summary>
    internal static bool AwaitsForCheck(TexId id, bool forget) => cxrs_casters_awaits(_table, id.Value, forget ? (byte)1 : (byte)0) != 0;
    /// <summary>Whether one that stands still waits for the first image of its texture, and casts solid, or nothing, until then.</summary>
    internal static bool Uncut => cxrs_casters_uncut(_table) != 0;
    /// <summary>Nobody is listed any more, and the next frame collects.</summary>
    internal static void Drop() => cxrs_casters_drop(_table, 0);
    /// <summary>For a check: as before the first frame.</summary>
    internal static void NewForCheck() => cxrs_casters_drop(_table, 2);
    /// <summary>...because the world went: every view is baked again, and nobody who was there is a ghost.</summary>
    internal static void Release() => cxrs_casters_drop(_table, 1);

    /// <summary>What the last whole walk through the list and the maps found that speaks of a part, an object, a mesh, a texture or a light that
    /// is gone, by kind; the kinds it found none of are left out. The refresh walks a share of them a frame, and all of it in 1024.</summary>
    internal static string Audited()
    {
        var said = new System.Text.StringBuilder();
        byte* name;
        int len;
        for (int k = 0, found; (found = cxrs_casters_audited(_table, k, &name, &len)) >= 0; k++)
            if (found != 0) said.Append(said.Length == 0 ? " " : ", ").Append(System.Text.Encoding.UTF8.GetString(name, len)).Append(' ').Append(found);
        return said.ToString();
    }

    /// <summary>As <see cref="Audited"/>, of all of it as it is now, for a check. The list was brought up to date with <paramref name="pass"/>.</summary>
    internal static string AuditedNow(Pass* pass) { cxrs_casters_audit(_table, pass); return Audited(); }

}
