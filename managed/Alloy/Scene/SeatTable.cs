using System;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;
using static CX.Framework.StructPlace;

namespace CX.Alloy;

/// <summary>Every per-slot record stamp the route gate reads, in ONE row -- the gate IS what the walk
/// costs (the live median visits 23,063 candidates to route 5,650), and the whole question fits in one
/// cache line, two rows to each. Every writer keeps the row whole.</summary>
[StructLayout(LayoutKind.Sequential, Size = 32)]
internal struct RouteGate
{
    /// <summary>The epoch this slot's record was built under, and the frame it was last verified on. A
    /// slot whose epoch is stale rebuilds unconditionally; one already verified this frame is free for
    /// every pass after the first. Epoch 0 is "never built", so the row needs no initialisation.</summary>
    public int RecGen, RecFrame;
    /// <summary>The slot TENANCY generation -- which enrollment owns this slot (<see cref="EnrollGen"/>, which the
    /// seat table writes) and which one the record in it was built for (<see cref="RecEnroll"/>). NOT the record epoch: that
    /// is bumped by every wholesale invalidation, some landing AFTER the frame's record build, while what a
    /// bake must not trust is a record built for a DIFFERENT PART. The first tenancy is 2, so 0 and 1 are nobody's.</summary>
    public int RecEnroll, EnrollGen;
    /// <summary>The record's owned texture name RETIRED under it (the transcode drip swapping a raw upload
    /// for its compressed copy): the engine pointer is unchanged, so a pointer compare alone would keep the
    /// record sampling a dropped handle. Routed and re-resolved regardless of the frustum, then cleared
    /// where the three memos it invalidates are rewritten -- <c>StageDbPart</c>'s tail. Per slot, not global.</summary>
    public bool TexStale;
    /// <summary>Who was taken down and moved after all is kept out of the kept passes: how often, under which tenancy, and until
    /// which frame, 0 for one that is in. Rust writes these.</summary>
    public byte OutStrikes;
    public int OutTenancy, OutUntil;
}

/// <summary>What a line of the seat table or of the frame's fold asks for. The first four are the renderer's
/// (<see cref="AlloyRenderer.DbSeatDo"/>), the others the feed's.</summary>
internal enum SeatDo : byte
{
    Nothing,
    /// <summary>Forget what stands in the slot, which part <see cref="SeatLine.Row"/> left.</summary>
    Vacate,
    /// <summary>Write what the slot draws for a part that just sat down, by recipe <see cref="SeatLine.With"/>.</summary>
    Seat,
    /// <summary>The same for a part that sat there and drew recipe <see cref="SeatLine.With"/>.</summary>
    Change,
    /// <summary>Stage the slot's record, after what <see cref="SeatLine.How"/> says is asked again.</summary>
    Stage,
    /// <summary>Part <see cref="SeatLine.Row"/> died, or came to life.</summary>
    Died, Born,
    /// <summary>Part <see cref="SeatLine.Row"/>, marked <see cref="SeatLine.With"/>, has no recipe: offer it one.</summary>
    Unmade,
    /// <summary>Object <see cref="SeatLine.Row"/> left scene <see cref="SeatLine.With"/>, or joined it.</summary>
    Left, Joined,
    /// <summary>The <see cref="SeatLine.With"/> parts from <see cref="SeatLine.Row"/> on cast otherwise now.</summary>
    Recast,
}

/// <summary>One line of the seat table's. It names its slot and its part, because the table may be ahead of it: only between
/// a <see cref="SeatDo.Seat"/> and the next <see cref="SeatDo.Vacate"/> do the slot's columns speak of that part.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct SeatLine
{
    public SeatDo What;
    public byte How;
    /// <summary>Of a still object, or of none that can be named: the world's shadows are stale.</summary>
    public bool Still;
    /// <summary>The answer: the part could not be staged yet.</summary>
    public bool Waits;
    public int Slot, Row, With;

    /// <summary>Of <see cref="How"/>: the slot's textures are resolved again; its object's material values are asked again.</summary>
    internal const byte Textures = 1, Values = 2;
}

/// <summary><b>The draw seats</b>: which part of the scene database sits in which slot, under which tenancy, the recipe each
/// draws, and the clocks that say the set moved. They are Rust's (<c>cx_core::alloy::db::seats</c>) and are read in place; what
/// a slot draws is C#'s, and is written when a <see cref="SeatLine"/> says so.
/// <para>The game thread seats and releases. A route or stage worker reads the columns while that thread waits for it, and writes a
/// <see cref="Gate"/> row of its own walk's, never the tenancy.</para></summary>
internal static unsafe class SeatTable
{
    /// <summary>What a reader sees and only Rust writes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Books { public int High, Live, Free, Avail, Tenancy, Seated, Released, Refused, Still, Movers; }

    /// <summary>Clocks a reader compares; C# moves them too, for what it changes itself.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Clocks { public int Set, Still, Movers, Scenery, Tiles; }

    /// <summary>The objects whose parts came and went most, -1 for none, and how often each.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Churn { public Three Object, Times; }

    [System.Runtime.CompilerServices.InlineArray(3)]
    internal struct Three { private int _first; }

    /// <summary>The table's counts, for a check that puts them back.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Counts { public int High, Live, Free, Avail; }

    /// <summary>What the last fold did, and what the session's folds have met.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Tally
    {
        /// <summary>Of the last frame: parts seated, released and written again, and those of static objects among them.</summary>
        public int Seated, Released, Rewritten, StillLast;
        /// <summary>Of the session: rows freed and made again within a frame, part ranges past the table, parts that came to wait past <see cref="DbFeed.MaxRetry"/>.</summary>
        public int Recycled, BadRanges, Overflow;
        /// <summary>Parts that wait for their geometry now.</summary>
        public int Waiting;
        /// <summary>Parts a frame to come asks for though nobody marks them: those that wait and those with no seat.</summary>
        public int Owed;
        /// <summary>Static objects and their parts folded after their first frame, and the marks that did it.</summary>
        public long StillObjects, StillParts;
        public Dirty StillObjectMarks, StillPartMarks;
    }

    /// <summary>The lines of one piece of a fold, good until the next piece.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Lines { public SeatLine* At; public int N; }

    [StructLayout(LayoutKind.Sequential)]
    private struct View
    {
        public Books* Books;
        public Clocks* Clocks;
        public int* Part, Recipe;
        public RouteGate* Gate;
        public int* Free, First, Next;
        public int Slots, Recipes;
    }

    [DllImport("cxrs")] private static extern IntPtr cxrs_seats_new(View* view, int* layout, int n);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_seats_seat(IntPtr t, int part, int recipe, SeatLine* line);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_seats_release(IntPtr t, int part, SeatLine* line);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_seats_retold(IntPtr t, int part, int recipe);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_seats_stand_in(IntPtr t, int part, int does);
    [DllImport("cxrs")] private static extern void cxrs_seats_churn(IntPtr t, Churn* into);
    [DllImport("cxrs")] private static extern void cxrs_seats_count(IntPtr t, Counts n, int back);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_seats_name(IntPtr t, int slot, int part, int recipe);

    [DllImport("cxrs")] private static extern int cxrs_fold_step(IntPtr t, IntPtr grid, int begin, Lines* lines, Tally* did);
    [DllImport("cxrs")] private static extern void cxrs_fold_made(IntPtr t, IntPtr grid, int part, uint marks, SeatLine* two, Tally* did);
    [DllImport("cxrs")] private static extern void cxrs_fold_forget(IntPtr t, Tally* did);

    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_seats_audit(IntPtr t, IntPtr grid);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_seats_audited(IntPtr t, int k, byte** name, int* len);

    private static readonly IntPtr _table = Open(out _view);
    private static readonly View _view;
    /// <summary>The table, for the stage of the parts in it.</summary>
    internal static IntPtr Table => _table;

    private static IntPtr Open(out View view)
    {
        View v; Books b; Clocks c; RouteGate g; SeatLine l; Tally y; Churn u; Counts n; Lines s;
        ReadOnlySpan<int> layout =
        [
            sizeof(View), At(&v, &v.Books), At(&v, &v.Clocks), At(&v, &v.Part), At(&v, &v.Recipe), At(&v, &v.Gate), At(&v, &v.Free),
            At(&v, &v.First), At(&v, &v.Next), At(&v, &v.Slots), At(&v, &v.Recipes),
            sizeof(Books), At(&b, &b.High), At(&b, &b.Live), At(&b, &b.Free), At(&b, &b.Avail), At(&b, &b.Tenancy), At(&b, &b.Seated),
            At(&b, &b.Released), At(&b, &b.Refused), At(&b, &b.Still), At(&b, &b.Movers),
            sizeof(Clocks), At(&c, &c.Set), At(&c, &c.Still), At(&c, &c.Movers), At(&c, &c.Scenery), At(&c, &c.Tiles),
            sizeof(RouteGate), At(&g, &g.RecGen), At(&g, &g.RecFrame), At(&g, &g.RecEnroll), At(&g, &g.EnrollGen), At(&g, &g.TexStale),
            At(&g, &g.OutStrikes), At(&g, &g.OutTenancy), At(&g, &g.OutUntil),
            sizeof(SeatLine), At(&l, &l.What), At(&l, &l.How), At(&l, &l.Still), At(&l, &l.Waits), At(&l, &l.Slot), At(&l, &l.Row), At(&l, &l.With),
            sizeof(Tally), At(&y, &y.Seated), At(&y, &y.Released), At(&y, &y.Rewritten), At(&y, &y.StillLast), At(&y, &y.Recycled),
            At(&y, &y.BadRanges), At(&y, &y.Overflow), At(&y, &y.Waiting), At(&y, &y.Owed), At(&y, &y.StillObjects), At(&y, &y.StillParts),
            At(&y, &y.StillObjectMarks), At(&y, &y.StillPartMarks),
            sizeof(Churn), At(&u, &u.Object), At(&u, &u.Times),
            sizeof(Counts), At(&n, &n.High), At(&n, &n.Live), At(&n, &n.Free), At(&n, &n.Avail),
            sizeof(Lines), At(&s, &s.At), At(&s, &s.N),
        ];
        IntPtr t;
        fixed (View* to = &view) fixed (int* at = layout) t = cxrs_seats_new(to, at, layout.Length);
        if (t == IntPtr.Zero) throw new InvalidOperationException("the seat table's structs are not Rust's");
        if (view.Slots != AlloyRenderer.MaxOwned || view.Recipes != DrawRecipe.Max)
            throw new InvalidOperationException($"the seat table holds {view.Slots} slots of {view.Recipes} recipes, the renderer {AlloyRenderer.MaxOwned} of {DrawRecipe.Max}");
        return t;
    }

    /// <summary>The part in each slot and the recipe it draws, -1 for none.</summary>
    internal static readonly Lent<int> Part = new(_view.Part, _view.Slots), Recipe = new(_view.Recipe, _view.Slots);
    internal static readonly Col<RouteGate> Gate = new(_view.Gate, _view.Slots);
    /// <summary>The free slots, the next to go last.</summary>
    internal static readonly Lent<int> Free = new(_view.Free, _view.Slots);
    /// <summary>The slots of a recipe, the last seated first: its first one, and the one behind each; -1 ends it.</summary>
    internal static readonly Lent<int> First = new(_view.First, _view.Recipes), Next = new(_view.Next, _view.Slots);

    private static readonly Books* _books = _view.Books;
    private static readonly Clocks* _clocks = _view.Clocks;
    internal static ref readonly Books Now => ref *_books;
    internal static ref Clocks Clock => ref *_clocks;

    /// <summary>The slot <paramref name="part"/> draws <paramref name="recipe"/> in, -1 when the table is full, and what is to be
    /// written there.</summary>
    internal static int Seat(int part, int recipe, out SeatLine line)
    {
        fixed (SeatLine* l = &line) return cxrs_seats_seat(_table, part, recipe, l);
    }

    /// <summary>Takes <paramref name="part"/> out of its slot, if it has one.</summary>
    internal static SeatLine Release(int part) { SeatLine l; cxrs_seats_release(_table, part, &l); return l; }

    /// <summary>What <paramref name="part"/> draws by <paramref name="recipe"/> changed in place: the clocks that watch it move.
    /// Whether it is a still one.</summary>
    internal static bool Retold(int part, int recipe) => cxrs_seats_retold(_table, part, recipe) != 0;

    /// <summary><paramref name="part"/> stands in for a chunk of tiles, or no longer: <see cref="Clocks.Tiles"/> does not move for it.</summary>
    internal static void StandIn(int part, bool does) => cxrs_seats_stand_in(_table, part, does ? 1 : 0);

    /// <summary>Folds what was marked in the scene database since the last frame into the seats and <paramref name="grid"/>:
    /// <paramref name="begin"/> 0 starts a frame, 1 one of a check's own scenes, -1 goes on with it,
    /// -2 does in a later frame than the last call's, which broke off. True when it goes on after
    /// these lines; it has to as well when one of them <see cref="SeatLine.Waits"/>.</summary>
    internal static bool Fold(UniformGrid grid, int begin, out Lines lines, out Tally did)
    {
        fixed (Lines* l = &lines) fixed (Tally* d = &did) return cxrs_fold_step(_table, grid.Handle, begin, l, d) != 0;
    }

    /// <summary>What is left to do for a part that a fold said is <see cref="SeatDo.Unmade"/>, now that a recipe was asked for.</summary>
    internal static Two Made(UniformGrid grid, int part, uint marks, out Tally did)
    {
        Two two;
        fixed (Tally* d = &did) cxrs_fold_made(_table, grid.Handle, part, marks, (SeatLine*)&two, d);
        return two;
    }

    /// <summary>What the session's folds met starts from zero.</summary>
    internal static void ForgetTally(out Tally did) { fixed (Tally* d = &did) cxrs_fold_forget(_table, d); }

    [System.Runtime.CompilerServices.InlineArray(2)]
    internal struct Two { private SeatLine _first; }

    /// <summary>Who came and went most since the last call; that count and <see cref="Books.Still"/> and
    /// <see cref="Books.Movers"/> start again.</summary>
    internal static Churn TakeChurn() { Churn c; cxrs_seats_churn(_table, &c); return c; }

    /// <summary>Looks through a 64th of the seats, the parts and the objects of <paramref name="grid"/> for what the others do not
    /// know of, for <see cref="Audited"/>. It changes nothing, and comes after the fold, as <see cref="SceneDb.Audit"/>. Answers the
    /// whole passes made so far.</summary>
    internal static long Audit(UniformGrid grid) => cxrs_seats_audit(_table, grid.Handle);

    /// <summary>What the last whole pass found, by kind; the kinds it found none of are left out.</summary>
    internal static string Audited()
    {
        var all = new System.Text.StringBuilder();
        byte* name;
        int len;
        for (int k = 0, found; (found = cxrs_seats_audited(_table, k, &name, &len)) >= 0; k++)
            if (found != 0) all.Append(all.Length == 0 ? " " : ", ").Append(System.Text.Encoding.UTF8.GetString(name, len)).Append(' ').Append(found);
        return all.ToString();
    }

    // ---- for checks, on a table nobody else is in ----

    internal static Counts CountsNow => new() { High = _books->High, Live = _books->Live, Free = _books->Free, Avail = _books->Avail };

    /// <summary>Says how many slots there are of each kind.</summary>
    internal static void CountForCheck(Counts n) => cxrs_seats_count(_table, n, 0);

    /// <summary>The same, with every slot taken since then emptied.</summary>
    internal static void PutBackForCheck(Counts n) => cxrs_seats_count(_table, n, 1);

    /// <summary>Writes a slot's part and recipe and nothing else.</summary>
    internal static void NameForCheck(int slot, int part, int recipe) => cxrs_seats_name(_table, slot, part, recipe);
}
