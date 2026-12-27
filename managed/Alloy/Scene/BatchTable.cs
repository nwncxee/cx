using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using CX.Rhi;
using static CX.Framework.StructPlace;

namespace CX.Alloy;

/// <summary>One batch of a pass: draws that lie next to each other and are issued as one multidraw. What it is cut on is what a
/// multidraw cannot vary.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct Batch
{
    /// <summary>Its draws, <see cref="Len"/> of them from <see cref="Start"/> on.</summary>
    public int Start, Len;
    /// <summary>The arena format its meshes lie in, with <see cref="AlloyRenderer.DbArenaVaoBit"/>.</summary>
    public int Vao;
    /// <summary>The diffuse of its first draw. Only a batch that is drawn with bound textures is cut on it.</summary>
    public int Tex;
    /// <summary>The <see cref="ShaderFeature"/>. The depth prepass skips a batch whose feature moves vertices.</summary>
    public int Feat;
    /// <summary>The kind of primitive.</summary>
    public uint Mode;
    /// <summary>The <see cref="AlloyClass"/> and the blend, as the engine names it: the state for depth, blending and the alpha cut.</summary>
    public byte Cls, Src, Dst;
    /// <summary>A sheet laid over a surface, see <see cref="AlloyRenderer.DbWashMode"/>.</summary>
    public byte Wash;
    public bool Lit;
    /// <summary>It dissolves before the camera. The stage for that discards, so the prepass leaves the whole batch out: depth of a wall
    /// one sees through would cull the room behind it.</summary>
    public bool Dis;
    /// <summary>Drawn from both sides.</summary>
    public bool NoCull;
    /// <summary>A cut-out drawn to coverage. These close the cut-outs.</summary>
    public bool A2c;
    /// <summary>A ground decal, folded into the surface under it. These open the blended.</summary>
    public bool Decal;
}

/// <summary><b>The batches of a pass</b>: Rust's (<c>cx_core::alloy::db::batches</c>). It routes a pass, cuts what the stage made of
/// it, writes a record for each draw, and keeps what stands still for the next pass of its kind. The lists are read in place.</summary>
internal static unsafe class BatchTable
{
    /// <summary>The passes of a frame that are kept, the first ones, and the runs of each: the solid by kind, then the blended.</summary>
    internal const int Passes = 2, Buckets = 6;

    /// <summary>What a pass is.</summary>
    [Flags]
    internal enum Is : uint
    {
        /// <summary>Nothing is kept and nothing taken down, and what is kept is left as it is.</summary>
        Bare = 1 << 0,
        /// <summary>What stands still may be taken down for the whole area, wherever the camera looks.</summary>
        Area = 1 << 1,
        /// <summary>A worker of the stage hangs.</summary>
        Hung = 1 << 2,
        /// <summary>Every record is sent anew, or there are more seats than records.</summary>
        Unsettled = 1 << 3,
        /// <summary>Meshes are with the charter.</summary>
        Charting = 1 << 4,
        /// <summary>A texture retired under a slot nobody has looked at since.</summary>
        Stale = 1 << 5,
        /// <summary>Somebody is dimmed for not being seen.</summary>
        Unseen = 1 << 6,
        /// <summary>Charted copies are drawn, and one may be asked for.</summary>
        Charts = 1 << 7, Offers = 1 << 8,
        Levels = 1 << 9,
    }

    /// <summary>What a pass is made of that no part says: two passes with the same can share what stands still.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Keys
    {
        public long Handles, WorldTextures;
        public uint Scene;
        /// <summary>The switches it is drawn under, a bit for each.</summary>
        public uint Switches;
        public int Epoch, Still, Falls, Fluid;
        /// <summary>How often the order was built from nothing.</summary>
        public int Order;
        public int Textures, Charts, Levels;
        public float Ghost;
        /// <summary>How high the mirror is, 0 for no mirror.</summary>
        public float Mirror;
        public AreaKeys Area;
        public ViewKeys View;
    }

    /// <summary>The same, for what stands still in the whole area.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct AreaKeys { public int Seats, Order; }

    /// <summary>... and for what stands still where the camera looks.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct ViewKeys
    {
        public int Seats, Tenancy;
        /// <summary>The build of the visible set, which Rust fills in.</summary>
        public int Visible;
        public int Player;
        public float Scale, Px1, Px2, Bias, CharPx1, CharPx2;
        public uint Switches;
    }

    /// <summary>Clocks of what moves parts without marking them, or marks them behind them.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Clocks { public int Dissolve, Shown, Wet, Bobs; }

    /// <summary>What a pass has. It is asked twice: before the route, and behind the stage, when some of it has moved.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Pass
    {
        public RouteTable.Pass* Route;
        public StageTable.Pass* Stage;
        /// <summary><see cref="AlloyRenderer.MapSlots"/> textures to a slot.</summary>
        public int* Maps;
        /// <summary>A bit for each slot whose water the fluid draws, null for none.</summary>
        public ulong* Fluid;
        /// <summary>The last parts that began to dissolve before the camera or ceased to, a ring by <see cref="Clocks.Dissolve"/>.</summary>
        public int* Dissolved;
        public ulong Area;
        public Keys Keys;
        public Clocks Clocks;
        public Is Flags;
        /// <summary>Which of the kept passes it is, below 0 for neither.</summary>
        public int Kept;
        public int FluidWords;
    }

    /// <summary>What a pass leaves for C# to do.</summary>
    internal enum What
    {
        /// <summary><see cref="Task.Slot"/> drew the charted copy of <see cref="Task.Range"/>.</summary>
        Drew = 0,
        /// <summary>Bucket <see cref="Task.Slot"/> of what is kept drew its own once more.</summary>
        Again = 1,
        /// <summary><see cref="Task.Range"/> has no charted copy and could do with one.</summary>
        Offer = 2,
        /// <summary>Somebody blends with the content feature <see cref="Task.Range"/>.</summary>
        Ask = 3,
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct Task { public What What; public int Slot, Range; }

    [InlineArray(AlloyRenderer.Counters.CutTermCount)] internal struct Terms { private long _first; }
    [InlineArray(4)] internal struct Four { private float _first; }
    [InlineArray(3)] internal struct Three { private long _first; }
    [InlineArray(3)] internal struct Place { private float _first; }

    /// <summary>What a pass came to. <see cref="Tasks"/> is there until the next.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Built
    {
        public int Batches, Draws;
        /// <summary>The first batch that is no opaque one, that is blended or behind, that is water, that glows; and among the cut-outs the
        /// first that is drawn to coverage.</summary>
        public int Cutouts, Blended, Water, Glows, Coverage;
        /// <summary>The batches that are resolved without an order.</summary>
        public int FreeFrom, FreeTo;
        public int Movers;
        /// <summary>The first draw whose source is another than in the last pass, below 0 when all stand.</summary>
        public int Moved;
        public int TaskCount;
        public Task* Tasks;
        /// <summary>The build of what is kept that this pass is of, 0 for none; and it is new.</summary>
        public int Kept;
        public bool Taken, Posed, Dangly;
        /// <summary><see cref="Spread"/> says something: how far apart the middles of the solid are, and the largest sphere.</summary>
        public bool Spreads;
        public Four Spread;
        /// <summary>Triangles by level, and those of charted copies.</summary>
        public Three Triangles;
        public long Charted, TwoSided, Gobs, CullCuts, Fading;
        /// <summary>How often each term (<c>CutTerms</c>) cut a solid batch, and one behind those.</summary>
        public Terms By, ByBlended;
    }

    /// <summary>The copy of a mesh for the light that is baked, a row for each seat of the arena.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Chart
    {
        /// <summary>Of the mesh it was made for.</summary>
        public ulong Sig;
        /// <summary>The arena range of the copy, 0 when there is none yet or none could be made.</summary>
        public int Range;
        /// <summary>The mesh was handed to the charter.</summary>
        public int Known;
    }

    /// <summary>A draw that takes baked light.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Charted { public int Slot, Range, Count; }

    [StructLayout(LayoutKind.Sequential)]
    private struct View
    {
        public Batch* Batch;
        public int* Slot;
        public CullSrcRec* Source;
        public MoverDraw* Mover;
        public Chart* Chart;
        public RouteTable.Cooling Cooling;
        public ulong* Mask0, Mask1;
        public int Slots, Charts;
    }

    /// <summary>A part of a kept pass; whether it dissolved then, and could.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Watch { public int Slot, Part; public bool Dissolves, CanCut; private readonly byte _p0, _p1; }

    /// <summary>An object with parts in a kept pass, and whom it rides.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Owner { public int Object, Root; public DbId Id; public byte Shown; }

    /// <summary>What a kept pass holds, for a check.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Holds
    {
        public Watch* Watch;
        public Owner* Owner;
        public int* Waiting, WaitingBlended;
        public ulong* Dissolved;
        public int Watched, Owners, Waits, WaitsBlended, Words, Routed, Build;
        public bool Valid, Area, Named, Blended, NamedBlended;
    }

    /// <summary>... and one of its buckets.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct BucketHolds
    {
        public Batch* Batch;
        public int* Slot;
        public CullSrcRec* Source;
        public byte* Level;
        public Charted* Charted;
        public int Batches, Draws, Charts, FirstBatch, FirstDraw;
        public bool Spreads;
        public Place Lo, Hi;
        public float Radius;
        public Three Triangles;
        public long ChartTriangles, CullCuts, TwoSided, Gobs, Fading;
        public Terms By;
    }

    [DllImport("cxrs")] private static extern IntPtr cxrs_batches_new(IntPtr seats, IntPtr arena, View* view, int* layout, int n);
    [DllImport("cxrs")] private static extern Answer cxrs_batches_again(IntPtr t, IntPtr route, IntPtr order, IntPtr grid, Pass* pass, RouteTable.Routed* did);
    [DllImport("cxrs")] private static extern void cxrs_batches_whole(IntPtr t, int prepared, IntPtr route, IntPtr order, IntPtr grid, Pass* pass, RouteTable.Routed* did);
    [DllImport("cxrs")] private static extern void cxrs_batches_build(IntPtr t, Pass* pass, Built* did);
    [DllImport("cxrs")] private static extern void cxrs_batches_cut(IntPtr t, Pass* pass);
    [DllImport("cxrs")] private static extern void cxrs_batches_draw(IntPtr t, Pass* pass, Built* did);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_batches_charted(IntPtr t, int k, int b, Charted** list);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_batches_let_go(IntPtr t);
    [DllImport("cxrs")] private static extern void cxrs_batches_forget(IntPtr t);
    [DllImport("cxrs")] private static extern int cxrs_batches_holds(IntPtr t, int k, Holds* to);
    [DllImport("cxrs")] private static extern int cxrs_batches_bucket(IntPtr t, int k, int b, BucketHolds* to);

    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_batches_audit(IntPtr t, Pass* pass, IntPtr recipes, int all);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_batches_audited(IntPtr t, int k, byte** name, int* len);

    private static readonly IntPtr _table = Open(out _view);
    private static readonly View _view;

    private static IntPtr Open(out View view)
    {
        Pass p; Keys k; AreaKeys a; ViewKeys e; Clocks c; Built d; Batch b; CullSrcRec s; MoverDraw m; Chart h; Task t; Charted g; View v; Watch w; Owner o; Holds q; BucketHolds u;
        ReadOnlySpan<int> layout =
        [
            sizeof(Pass), At(&p, &p.Route), At(&p, &p.Stage), At(&p, &p.Maps), At(&p, &p.Fluid), At(&p, &p.Dissolved), At(&p, &p.Area), At(&p, &p.Keys),
            At(&p, &p.Clocks), At(&p, &p.Flags), At(&p, &p.Kept), At(&p, &p.FluidWords),
            sizeof(Keys), At(&k, &k.Handles), At(&k, &k.WorldTextures), At(&k, &k.Scene), At(&k, &k.Switches), At(&k, &k.Epoch), At(&k, &k.Still), At(&k, &k.Falls),
            At(&k, &k.Fluid), At(&k, &k.Order), At(&k, &k.Textures), At(&k, &k.Charts), At(&k, &k.Levels), At(&k, &k.Ghost), At(&k, &k.Mirror), At(&k, &k.Area), At(&k, &k.View),
            sizeof(AreaKeys), At(&a, &a.Seats), At(&a, &a.Order),
            sizeof(ViewKeys), At(&e, &e.Seats), At(&e, &e.Tenancy), At(&e, &e.Visible), At(&e, &e.Player), At(&e, &e.Scale), At(&e, &e.Px1), At(&e, &e.Px2),
            At(&e, &e.Bias), At(&e, &e.CharPx1), At(&e, &e.CharPx2), At(&e, &e.Switches),
            sizeof(Clocks), At(&c, &c.Dissolve), At(&c, &c.Shown), At(&c, &c.Wet), At(&c, &c.Bobs),
            sizeof(Built), At(&d, &d.Batches), At(&d, &d.Draws), At(&d, &d.Cutouts), At(&d, &d.Blended), At(&d, &d.Water), At(&d, &d.Glows), At(&d, &d.Coverage),
            At(&d, &d.FreeFrom), At(&d, &d.FreeTo), At(&d, &d.Movers), At(&d, &d.Moved), At(&d, &d.TaskCount), At(&d, &d.Tasks), At(&d, &d.Kept), At(&d, &d.Taken),
            At(&d, &d.Posed), At(&d, &d.Dangly), At(&d, &d.Spreads), At(&d, &d.Spread), At(&d, &d.Triangles), At(&d, &d.Charted), At(&d, &d.TwoSided), At(&d, &d.Gobs),
            At(&d, &d.CullCuts), At(&d, &d.Fading), At(&d, &d.By), At(&d, &d.ByBlended),
            sizeof(Batch), At(&b, &b.Start), At(&b, &b.Len), At(&b, &b.Vao), At(&b, &b.Tex), At(&b, &b.Feat), At(&b, &b.Mode), At(&b, &b.Cls), At(&b, &b.Src),
            At(&b, &b.Dst), At(&b, &b.Wash), At(&b, &b.Lit), At(&b, &b.Dis), At(&b, &b.NoCull), At(&b, &b.A2c), At(&b, &b.Decal),
            sizeof(CullSrcRec), At(&s, &s.IndexCount), At(&s, &s.FirstIndex), At(&s, &s.BaseVertex), At(&s, &s.Slot), At(&s, &s.Batch), At(&s, &s.OutBase),
            At(&s, &s.IndexCount1), At(&s, &s.FirstIndex1), At(&s, &s.IndexCount2), At(&s, &s.FirstIndex2),
            sizeof(MoverDraw), At(&m, &m.Draw), At(&m, &m.Test),
            sizeof(Chart), At(&h, &h.Sig), At(&h, &h.Range), At(&h, &h.Known),
            sizeof(Task), At(&t, &t.What), At(&t, &t.Slot), At(&t, &t.Range),
            sizeof(Charted), At(&g, &g.Slot), At(&g, &g.Range), At(&g, &g.Count),
            sizeof(View), At(&v, &v.Batch), At(&v, &v.Slot), At(&v, &v.Source), At(&v, &v.Mover), At(&v, &v.Chart), At(&v, &v.Cooling), At(&v, &v.Mask0),
            At(&v, &v.Slots), At(&v, &v.Charts),
            sizeof(Watch), At(&w, &w.Slot), At(&w, &w.Part), At(&w, &w.Dissolves), At(&w, &w.CanCut),
            sizeof(Owner), At(&o, &o.Object), At(&o, &o.Root), At(&o, &o.Id), At(&o, &o.Shown),
            sizeof(Holds), At(&q, &q.Watch), At(&q, &q.Owner), At(&q, &q.Waiting), At(&q, &q.WaitingBlended), At(&q, &q.Dissolved), At(&q, &q.Watched), At(&q, &q.Owners),
            At(&q, &q.Waits), At(&q, &q.WaitsBlended), At(&q, &q.Words), At(&q, &q.Routed), At(&q, &q.Build), At(&q, &q.Valid), At(&q, &q.Area), At(&q, &q.Named),
            At(&q, &q.Blended), At(&q, &q.NamedBlended),
            sizeof(BucketHolds), At(&u, &u.Batch), At(&u, &u.Slot), At(&u, &u.Source), At(&u, &u.Level), At(&u, &u.Charted), At(&u, &u.Batches), At(&u, &u.Draws),
            At(&u, &u.Charts), At(&u, &u.FirstBatch), At(&u, &u.FirstDraw), At(&u, &u.Spreads), At(&u, &u.Lo), At(&u, &u.Hi), At(&u, &u.Radius), At(&u, &u.Triangles),
            At(&u, &u.ChartTriangles), At(&u, &u.CullCuts), At(&u, &u.TwoSided), At(&u, &u.Gobs), At(&u, &u.Fading), At(&u, &u.By),
            // the two depth tests of a mover, by their numbers
            (int)CompareOp.Equal, (int)WorldDepth.NearerOrEqual,
            // ... and how many places the ring of the parts that dissolve has
            DbKeyhole.DissolveRingCap,
            sizeof(BatchRow), sizeof(int) * AlloyRenderer.MapSlots,
        ];
        IntPtr all;
        fixed (View* to = &view) fixed (int* at = layout)
            all = cxrs_batches_new(SeatTable.Table, MeshArena.Lent, to, at, layout.Length);
        if (all == IntPtr.Zero) throw new InvalidOperationException("the batches' structs are not Rust's");
        return all;
    }

    /// <summary>The batches of the pass that was built last, and by draw the slot whose record it reads and its source for the cull. Behind
    /// the pass's own draws the sky writes its.</summary>
    internal static readonly Col<Batch> All = new(_view.Batch, _view.Slots);
    internal static readonly Col<int> Slots = new(_view.Slot, _view.Slots);
    internal static readonly Col<CullSrcRec> Sources = new(_view.Source, _view.Slots);
    /// <summary>... where they are, for a call that reads them.</summary>
    internal static CullSrcRec* SourcesAt => _view.Source;
    /// <summary>The draws that moved.</summary>
    internal static readonly Col<MoverDraw> Movers = new(_view.Mover, _view.Slots);
    /// <summary>By seat of the arena; <see cref="MeshChart"/> writes it.</summary>
    internal static readonly Col<Chart> Charts = new(_view.Chart, _view.Charts);
    /// <summary>By slot, until when it is kept out, how often it was, and the tenancy that was of.</summary>
    internal static Lent<int> Until => new(_view.Cooling.Until, _view.Slots);
    internal static Lent<byte> Strikes => new(_view.Cooling.Strikes, _view.Slots);
    internal static Lent<int> OutTenancy => new(_view.Cooling.Enroll, _view.Slots);
    private static readonly Col<ulong> _mask0 = new(_view.Mask0, (_view.Slots + 63) >> 6), _mask1 = new(_view.Mask1, (_view.Slots + 63) >> 6);

    /// <summary>A bit for each slot that kept pass <paramref name="k"/> draws, which only a check may write.</summary>
    internal static Span<ulong> Mask(int k) => (k == 0 ? _mask0 : _mask1).AsSpan();

    /// <summary>Does a kept pass draw slot <paramref name="i"/>?</summary>
    internal static bool Keeps(int i) => ((_mask0[i >> 6] | _mask1[i >> 6]) & 1UL << (i & 63)) != 0;

    /// <summary>What a pass is to what is kept: it does not stand, it does and the rest is routed, or it does not and the visible set is up to date.</summary>
    internal enum Answer { No = 0, Kept = 1, Prepared = 2 }

    /// <summary>Routes what is not kept of a pass, if what is kept stands.</summary>
    internal static Answer Again(UniformGrid grid, Pass* pass, out RouteTable.Routed did)
    {
        fixed (RouteTable.Routed* to = &did) return cxrs_batches_again(_table, RouteTable.Table, OrderTable.Table, grid.Handle, pass, to);
    }

    /// <summary>Routes all of a pass that <see cref="Again"/> <paramref name="said"/> something else than <see cref="Answer.Kept"/> of.</summary>
    internal static void Whole(UniformGrid grid, Answer said, Pass* pass, out RouteTable.Routed did)
    {
        fixed (RouteTable.Routed* to = &did) cxrs_batches_whole(_table, said == Answer.Prepared ? 1 : 0, RouteTable.Table, OrderTable.Table, grid.Handle, pass, to);
    }

    /// <summary>Makes batches of what was staged of the pass. <paramref name="between"/> runs when it is cut and nothing drawn yet.</summary>
    internal static void Build(Pass* pass, Action? between, out Built did)
    {
        fixed (Built* to = &did)
        {
            if (between == null) { cxrs_batches_build(_table, pass, to); return; }
            cxrs_batches_cut(_table, pass);
            between();
            cxrs_batches_draw(_table, pass, to);
        }
    }

    /// <summary>The draws of bucket <paramref name="b"/> of kept pass <paramref name="k"/> that take baked light, there until the next pass.</summary>
    internal static ReadOnlySpan<Charted> ChartedOf(int k, int b)
    {
        Charted* at;
        int n = cxrs_batches_charted(_table, k, b, &at);
        return n == 0 ? default : new(at, n);
    }

    /// <summary>The pass that was taken down last asked for charted copies, which would come to nobody if it were kept.</summary>
    internal static void LetGo() => cxrs_batches_let_go(_table);

    /// <summary>Nothing is kept, and nobody is kept out.</summary>
    internal static void Forget() => cxrs_batches_forget(_table);

    /// <summary>Looks through a 256th of the draws of the frame's first pass, and of what is kept of it, for what speaks of a part, an object
    /// or a mesh that is gone, for <see cref="Audited"/>; with <paramref name="all"/> through all of them, for a check. It changes nothing.</summary>
    internal static void Audit(Pass* pass, bool all = false) => cxrs_batches_audit(_table, pass, DrawRecipe.Table, all ? 1 : 0);

    /// <summary>What the last whole walk found, by kind; the kinds it found none of are left out.</summary>
    internal static string Audited()
    {
        var said = new System.Text.StringBuilder();
        byte* name;
        int len;
        for (int k = 0, found; (found = cxrs_batches_audited(_table, k, &name, &len)) >= 0; k++)
            if (found != 0) said.Append(said.Length == 0 ? " " : ", ").Append(System.Text.Encoding.UTF8.GetString(name, len)).Append(' ').Append(found);
        return said.ToString();
    }

    /// <summary>What kept pass <paramref name="k"/> holds, for a check, there until the next pass.</summary>
    internal static Holds HeldBy(int k) { Holds to = default; cxrs_batches_holds(_table, k, &to); return to; }

    /// <summary>... and its bucket <paramref name="b"/>.</summary>
    internal static BucketHolds BucketOf(int k, int b) { BucketHolds to = default; cxrs_batches_bucket(_table, k, b, &to); return to; }
}

/// <summary>A draw that moved since the last frame, which the sweep for motion vectors draws once more under <see cref="Test"/>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct MoverDraw { public int Draw; public CompareOp Test; }
