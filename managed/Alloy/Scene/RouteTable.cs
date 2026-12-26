using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;
using static CX.Framework.StructPlace;

namespace CX.Alloy;

/// <summary><b>The route of a pass</b>: which seats it draws, in which order, and what each is drawn as. It is Rust's
/// (<c>cx_core::alloy::db::route</c>), a call a pass, with the visible set the pass walks; both are read in place.</summary>
internal static unsafe class RouteTable
{
    /// <summary>What a pass is.</summary>
    [Flags]
    internal enum Ask : uint
    {
        /// <summary>It has a frustum. Without one every slot is in view.</summary>
        Perspective = 1 << 0,
        /// <summary>Every slot is asked everything (<c>/alloy poll 1</c>).</summary>
        Poll = 1 << 1,
        /// <summary>It may walk a visible set, not every slot.</summary>
        Listed = 1 << 2,
        /// <summary>The visible set is brought up to date first.</summary>
        Prepare = 1 << 3,
        /// <summary>A texture retired under a slot nobody has looked at since.</summary>
        Stale = 1 << 4,
        /// <summary>Blended parts are resolved without an order of their own, and an object that fades as a whole once.</summary>
        Free = 1 << 5, Dedupes = 1 << 6,
        /// <summary>The unlit sample by handle, as the lit do.</summary>
        ByHandle = 1 << 7,
        GpuCull = 1 << 8, AnyWet = 1 << 9, AnyBobs = 1 << 10,
        /// <summary>Somebody unseen is a silhouette that gives off light.</summary>
        UnseenGlows = 1 << 11,
        /// <summary><see cref="Pass.PartClock"/> and <see cref="Pass.ObjectClock"/> are of this scene.</summary>
        Tracked = 1 << 12,
        /// <summary>What stands still is taken down for the cached buckets, wherever the camera looks with <see cref="Area"/>.</summary>
        Take = 1 << 13, Area = 1 << 14,
        /// <summary>It was taken down, and only the rest is routed: the movers and those that wait by name with <see cref="Named"/>.</summary>
        Kept = 1 << 15, Named = 1 << 16,
        KeptBlended = 1 << 17, NamedBlended = 1 << 18,
    }

    /// <summary>What a content pair's shaders make of a part, a byte to a feature.</summary>
    [Flags]
    internal enum Traits : byte
    {
        None = 0,
        /// <summary>It does not dissolve before the camera.</summary>
        Whole = 1,
        /// <summary>Its own body makes the alpha, so it sits out of the order-free resolve.</summary>
        Alpha = 2,
    }

    /// <summary>A slot that was taken down and moved after all is kept out for a while, or for the rest of the area.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Cooling
    {
        public int* Enroll;
        public byte* Strikes;
        /// <summary>The frame it is let in again.</summary>
        public int* Until;
    }

    /// <summary>What C# has for a pass: lists by rank that Rust writes, and columns by slot and by object. All of it is pinned.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Pass
    {
        public int* Slot;
        public byte* Cls;
        public float* Alpha;
        public bool* Dissolves;
        public StageTable.Columns* Columns;
        public IntPtr* Held;
        public bool* Lit;
        public int* Bone;
        /// <summary>A cut-out that is drawn to coverage.</summary>
        public bool* Coverage;
        public Sphere* Sphere;
        public DrawRecordBlock* Record;
        public uint* Wet;
        public byte* Bobs;
        public Traits* Traits;
        /// <summary>A bit for each slot whose water the fluid draws, null for none; and one for each that is taken down.</summary>
        public ulong* Falls, Kept;
        /// <summary>The still ones that wait to be taken down, as they stand in the order.</summary>
        public int* Waiting, WaitingBlended;
        public Cooling Cooling;
        /// <summary>The scene database's mark clocks when something was last taken down.</summary>
        public long PartClock, ObjectClock;
        public Ask Flags;
        public uint Scene;
        public int Frame, Epoch;
        /// <summary>Moves whenever a tenancy does.</summary>
        public int Enroll;
        public int DanglyFrame, Features, FallWords, WaitingCount, WaitingBlendedCount, KeptCount;
        public float UnseenOpacity;
        public Vector3 Eye;
        public CullPlanes Planes;
    }

    /// <summary>What a pass came to. Its lists are there until the next call.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Routed
    {
        public int Count;
        /// <summary>Where the solid that were not taken down end, and where the decals do that open the blended.</summary>
        public int Solid, Decals;
        /// <summary>Where each run starts and ends, of what is to be taken down and of the rest (<see cref="AlloyRenderer.StaticOcBuckets"/>).</summary>
        public Runs StillFrom, StillTo;
        public SolidRuns From, To;
        /// <summary>Still slots that wait; the count is past <see cref="Waits"/> when there were more.</summary>
        public int* Waiting, WaitingBlended;
        public int WaitingCount, WaitingBlendedCount;
        /// <summary>Slots that cast and do not any more, and content features somebody asked for.</summary>
        public int* Uncast, Asked;
        public int UncastCount, AskedCount;
        public int InView, Out, Stale, Foreign, Level, Unexplored;
        /// <summary>Drawn blended for their alpha, and those of them that are to be taken down.</summary>
        public int Fading, FadingStill;
        /// <summary>Asked whether they dissolve, and refused for their shader or for being unlit.</summary>
        public int Keyhole, Whole, Unlit;
        /// <summary>The visible set was built.</summary>
        public bool Built;
        public Audit Audit;
    }

    [InlineArray(6)] internal struct Runs { private int _first; }
    [InlineArray(5)] internal struct SolidRuns { private int _first; }

    /// <summary>What the audit of a pass found: slots in view that the visible set does not have, and the first of them.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Audit
    {
        public int Missed, First;
        /// <summary>What of the order was looked through, and how many solid parts were routed.</summary>
        public int From, To, Routed;
        public bool Collapsed;
    }

    /// <summary>The visible set's own numbers. The totals are C#'s to clear.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Books
    {
        /// <summary>The last pass walked the whole order.</summary>
        public bool Whole;
        /// <summary>How the set in hand was got: <c>VisWhyReused</c>, <c>VisWhyIndexed</c> or <c>VisWhyFull</c>.</summary>
        public int Why;
        public int Built, Count;
        public OrderTable.Runs From, To;
        /// <summary>The running mean of the solid parts routed, and where the audit goes on in the order.</summary>
        public int Mean, AuditAt;
        /// <summary>Slots the builds from the index had, what they trimmed of their cells, and what they took whole.</summary>
        public long Builds, Indexed, Trimmed, Enclosed;
        public long Slices, BoxOnly, Collapses, Misses;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct View
    {
        public Books* Books;
        public int* Slots;
        public CullPlane* Planes;
        public int Count;
    }

    /// <summary>Still slots that may wait by name. Past it a pass walks its visible set.</summary>
    internal const int Waits = 2048;

    [DllImport("cxrs")] private static extern IntPtr cxrs_route_new(IntPtr seats, View* view, int* layout, int n);
    [DllImport("cxrs")] private static extern void cxrs_route_pass(IntPtr t, IntPtr order, IntPtr grid, Pass* pass, Routed* did);
    [DllImport("cxrs")] private static extern int cxrs_route_prepare(IntPtr t, IntPtr order, IntPtr grid, Pass* pass);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_route_forget(IntPtr t);

    private static readonly IntPtr _table = Open(out _view);
    private static readonly View _view;

    private static IntPtr Open(out View view)
    {
        Pass p; Cooling c; Routed r; Audit a; Books b; View v; PartMaterial m;
        ReadOnlySpan<int> layout =
        [
            sizeof(Pass), At(&p, &p.Slot), At(&p, &p.Cls), At(&p, &p.Alpha), At(&p, &p.Dissolves), At(&p, &p.Columns), At(&p, &p.Held),
            At(&p, &p.Lit), At(&p, &p.Bone), At(&p, &p.Coverage), At(&p, &p.Sphere), At(&p, &p.Record), At(&p, &p.Wet), At(&p, &p.Bobs),
            At(&p, &p.Traits), At(&p, &p.Falls), At(&p, &p.Kept), At(&p, &p.Waiting), At(&p, &p.WaitingBlended), At(&p, &p.Cooling),
            At(&p, &p.PartClock), At(&p, &p.ObjectClock), At(&p, &p.Flags), At(&p, &p.Scene), At(&p, &p.Frame), At(&p, &p.Epoch),
            At(&p, &p.Enroll), At(&p, &p.DanglyFrame), At(&p, &p.Features), At(&p, &p.FallWords), At(&p, &p.WaitingCount),
            At(&p, &p.WaitingBlendedCount), At(&p, &p.KeptCount), At(&p, &p.UnseenOpacity), At(&p, &p.Eye), At(&p, &p.Planes),
            sizeof(Cooling), At(&c, &c.Enroll), At(&c, &c.Strikes), At(&c, &c.Until),
            sizeof(Routed), At(&r, &r.Count), At(&r, &r.Solid), At(&r, &r.Decals), At(&r, &r.StillFrom), At(&r, &r.StillTo), At(&r, &r.From),
            At(&r, &r.To), At(&r, &r.Waiting), At(&r, &r.WaitingBlended), At(&r, &r.WaitingCount), At(&r, &r.WaitingBlendedCount),
            At(&r, &r.Uncast), At(&r, &r.Asked), At(&r, &r.UncastCount), At(&r, &r.AskedCount), At(&r, &r.InView), At(&r, &r.Out),
            At(&r, &r.Stale), At(&r, &r.Foreign), At(&r, &r.Level), At(&r, &r.Unexplored), At(&r, &r.Fading), At(&r, &r.FadingStill),
            At(&r, &r.Keyhole), At(&r, &r.Whole), At(&r, &r.Unlit), At(&r, &r.Built), At(&r, &r.Audit),
            sizeof(Audit), At(&a, &a.Missed), At(&a, &a.First), At(&a, &a.From), At(&a, &a.To), At(&a, &a.Routed), At(&a, &a.Collapsed),
            sizeof(Books), At(&b, &b.Whole), At(&b, &b.Why), At(&b, &b.Built), At(&b, &b.Count), At(&b, &b.From), At(&b, &b.To), At(&b, &b.Mean),
            At(&b, &b.AuditAt), At(&b, &b.Builds), At(&b, &b.Indexed), At(&b, &b.Trimmed), At(&b, &b.Enclosed), At(&b, &b.Slices),
            At(&b, &b.BoxOnly), At(&b, &b.Collapses), At(&b, &b.Misses),
            sizeof(View), At(&v, &v.Books), At(&v, &v.Slots), At(&v, &v.Planes), At(&v, &v.Count),
            sizeof(PartMaterial), At(&m, &m.TransparencyHint), sizeof(CullPlane),
        ];
        IntPtr t;
        fixed (View* to = &view) fixed (int* at = layout)
            t = cxrs_route_new(SeatTable.Table, to, at, layout.Length);
        if (t == IntPtr.Zero) throw new InvalidOperationException("the route's structs are not Rust's");
        return t;
    }

    internal static ref Books Now => ref *_view.Books;
    /// <summary>The visible set: a class's slots are from <see cref="Books.From"/> to <see cref="Books.To"/>, as they stand in the order.</summary>
    internal static readonly Lent<int> Slots = new(_view.Slots, _view.Count);
    /// <summary>The planes it was built for.</summary>
    internal static readonly Lent<CullPlane> Planes = new(_view.Planes, 6);

    /// <summary>Routes a pass over the draw order.</summary>
    internal static void Route(UniformGrid grid, in Pass pass, out Routed did)
    {
        fixed (Pass* p = &pass) fixed (Routed* to = &did) cxrs_route_pass(_table, OrderTable.Table, grid.Handle, p, to);
    }

    /// <summary>Brings the visible set up to date alone, for a caller that has to know first whether it stands. True when it was built.</summary>
    internal static bool Prepare(UniformGrid grid, in Pass pass)
    {
        fixed (Pass* p = &pass) return cxrs_route_prepare(_table, OrderTable.Table, grid.Handle, p) != 0;
    }

    /// <summary>The visible set is built anew before it is walked again.</summary>
    internal static void Forget() => cxrs_route_forget(_table);
}
