using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;
using static CX.Framework.StructPlace;

namespace CX.Alloy;

/// <summary>What an order was built for, from the least to the most.</summary>
internal enum OrderBuilt
{
    /// <summary>Nothing moved.</summary>
    Stands,
    /// <summary>A class did, and every slot is where it was.</summary>
    Classes,
    /// <summary>A part that moves came or went.</summary>
    Movers,
    /// <summary>A still one did, and the area index was built again.</summary>
    Whole,
}

/// <summary><b>The draw order</b>: every seated slot once, by the key its batches are cut on, a class one run of it. It is Rust's
/// (<c>cx_core::alloy::db::order</c>), built in one call when the seats' clocks moved, and read in place.</summary>
internal static unsafe class OrderTable
{
    /// <summary>What a slot draws, a row for each: C# writes it, and the order reads it.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Slots
    {
        public IntPtr* Held;
        public byte* Cls, Wash;
        public bool* TwoSided, Lit;
        public int* Texture;
        public Vector4* Feat;
        public int* Bone;
        public Box* Bounds;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct Books
    {
        /// <summary>C# moves it whenever a still part's key may have, or it left its slot; its sorted keys are kept until then.</summary>
        public int StillKeys;
        /// <summary>Slots in the order, and how many of them move, wear a skeleton and are lit.</summary>
        public int Count, Moving, Skinned, Lit;
        /// <summary>Still ones whose box was never filled, at the last <see cref="OrderBuilt.Whole"/>.</summary>
        public int Boxless;
        /// <summary>Orders for which only the movers were sorted.</summary>
        public int Merged;
        /// <summary>How often it was built for each of <see cref="OrderBuilt"/>, but for none.</summary>
        public int Whole, Movers, Classes;
        public Runs From, To;
    }

    /// <summary>A number for each <see cref="AlloyClass"/>.</summary>
    [System.Runtime.CompilerServices.InlineArray(AlloyClasses.Count)]
    internal struct Runs { private int _first; }

    [StructLayout(LayoutKind.Sequential)]
    private struct View
    {
        public Books* Books;
        public int* Order, Rank, Moving, Skinned, Seated, SeatedCount;
        public int Slots;
    }

    [DllImport("cxrs")] private static extern IntPtr cxrs_order_new(IntPtr seats, IntPtr recipes, IntPtr arena, View* view, int* layout, int n);
    [DllImport("cxrs")] private static extern int cxrs_order_step(IntPtr t, IntPtr seats, IntPtr grid, Slots* slots, int features);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_order_put(IntPtr t, int rank, int slot);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_order_put_class(IntPtr t, int cls, int from, int to);

    private static readonly IntPtr _table = Open(out _view);
    private static readonly View _view;
    /// <summary>For the calls of Rust's that read the order.</summary>
    internal static IntPtr Table => _table;

    private static IntPtr Open(out View view)
    {
        Slots s; Books b; View v;
        ReadOnlySpan<int> layout =
        [
            sizeof(Slots), At(&s, &s.Held), At(&s, &s.Cls), At(&s, &s.Wash), At(&s, &s.TwoSided), At(&s, &s.Lit), At(&s, &s.Texture),
            At(&s, &s.Feat), At(&s, &s.Bone), At(&s, &s.Bounds),
            sizeof(Books), At(&b, &b.StillKeys), At(&b, &b.Count), At(&b, &b.Moving), At(&b, &b.Skinned), At(&b, &b.Lit), At(&b, &b.Boxless),
            At(&b, &b.Merged), At(&b, &b.Whole), At(&b, &b.Movers), At(&b, &b.Classes), At(&b, &b.From), At(&b, &b.To),
            sizeof(View), At(&v, &v.Books), At(&v, &v.Order), At(&v, &v.Rank), At(&v, &v.Moving), At(&v, &v.Skinned), At(&v, &v.Seated),
            At(&v, &v.SeatedCount), At(&v, &v.Slots),
        ];
        IntPtr t;
        fixed (View* to = &view) fixed (int* at = layout)
            t = cxrs_order_new(SeatTable.Table, DrawRecipe.Table, MeshArena.Lent, to, at, layout.Length);
        if (t == IntPtr.Zero) throw new InvalidOperationException("the draw order's structs are not Rust's");
        return t;
    }

    private static readonly Books* _books = _view.Books;
    internal static ref readonly Books Now => ref *_books;
    /// <inheritdoc cref="Books.StillKeys"/>
    internal static ref int StillKeys => ref _books->StillKeys;

    /// <summary>The slots in their order, and where each stands in it.</summary>
    internal static readonly Lent<int> Order = new(_view.Order, _view.Slots), Rank = new(_view.Rank, _view.Slots);
    /// <summary>Who moves, as they stand in the order; and who wears a skeleton, the still ones first.</summary>
    internal static readonly Lent<int> Moving = new(_view.Moving, _view.Slots), Skinned = new(_view.Skinned, _view.Slots);
    private static readonly Lent<int> _seated = new(_view.Seated, _view.Slots);
    /// <summary>The slots of the movers with a seat.</summary>
    internal static ReadOnlySpan<int> Seated => _seated.Slice(0, *_view.SeatedCount);
    /// <summary>Where each class starts and ends.</summary>
    internal static readonly Lent<int> From = new((int*)&_view.Books->From, AlloyClasses.Count), To = new((int*)&_view.Books->To, AlloyClasses.Count);

    /// <summary>Brings the order up to date with the seats, and files the still ones in <paramref name="grid"/> anew where one of them
    /// came or went. <paramref name="features"/> is how many the shaders have.</summary>
    internal static OrderBuilt Step(UniformGrid grid, Slots slots, int features) => (OrderBuilt)cxrs_order_step(_table, SeatTable.Table, grid.Handle, &slots, features);

    // ---- for checks that have no seats ----

    internal static void PutForCheck(int rank, int slot) => cxrs_order_put(_table, rank, slot);
    internal static void RunForCheck(int cls, int from, int to) => cxrs_order_put_class(_table, cls, from, to);
}
