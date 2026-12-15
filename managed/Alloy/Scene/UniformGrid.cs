using CX.Engine;
using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Alloy;

/// <summary>P/Invoke bindings for the Verus-verified uniform grid index in <c>cxrs</c>.</summary>
internal static unsafe class UniformGridNative
{
    [DllImport("cxrs")] internal static extern IntPtr cxrs_ugrid_new(nuint capacity, byte withMovers);
    [DllImport("cxrs")] internal static extern void cxrs_ugrid_free(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] internal static extern void cxrs_ugrid_begin(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] internal static extern byte cxrs_ugrid_link(IntPtr g, int id, int cell);
    [DllImport("cxrs"), SuppressGCTransition] internal static extern byte cxrs_ugrid_add_unboxed(IntPtr g, int id);
    [DllImport("cxrs"), SuppressGCTransition] internal static extern byte cxrs_ugrid_file_mover(IntPtr g, int id);
    [DllImport("cxrs"), SuppressGCTransition] internal static extern void cxrs_ugrid_remove(IntPtr g, int id);
    [DllImport("cxrs"), SuppressGCTransition] internal static extern int cxrs_ugrid_cell_of(IntPtr g, int id);
    [DllImport("cxrs"), SuppressGCTransition] internal static extern int cxrs_ugrid_head_of(IntPtr g, int cell);
    [DllImport("cxrs"), SuppressGCTransition] internal static extern void cxrs_ugrid_counts(IntPtr g, out int filed, out int unboxed, out int movers, out int occupied);
    [DllImport("cxrs"), SuppressGCTransition] internal static extern nuint cxrs_ugrid_collect_always(IntPtr g, int* into, nuint cap, nuint startN);
    [DllImport("cxrs"), SuppressGCTransition] internal static extern nuint cxrs_ugrid_collect_cell(IntPtr g, int cell, int* into, nuint cap, nuint startN);
}

/// <summary><b>One wrapping, tile-aligned uniform grid</b> over the world XY plane: an id per entry, a cell
/// carrying the REAL AABB of everything filed in it, queried against a frustum. Cell chains and mover/unboxed
/// lists live in the Verus-verified Rust grid state. Allocation-free after construction.</summary>
internal sealed unsafe class UniformGrid : IDisposable
{
    /// <summary>One NWN tile per cell, and a 64 x 64 grid -- 640 units, comfortably past the largest shipped
    /// area (32 x 32 tiles) and past any camera far plane. The grid WRAPS, so any coordinate is a valid cell.</summary>
    internal const float CellSize = 10f;
    /// <inheritdoc cref="CellSize"/>
    internal const int Bits = 6, Dim = 1 << Bits, Mask = Dim - 1, Cells = Dim * Dim;

    private IntPtr _rs;
    private readonly Box[] _box = new Box[Cells];
    private readonly int _capacity, _moverCap;
    private int _refused, _mutGen;
    private readonly string _owner;

    /// <summary><paramref name="movers"/> sizes the mover list, which only a grid whose entries can MOVE needs.</summary>
    internal UniformGrid(string owner, int capacity, bool movers = false)
    {
        _owner = owner;
        _capacity = capacity;
        _moverCap = movers ? capacity : 0;
        _rs = UniformGridNative.cxrs_ugrid_new((nuint)Math.Max(0, capacity), movers ? (byte)1 : (byte)0);
    }

    ~UniformGrid() => ReleaseNative();

    public void Dispose()
    {
        ReleaseNative();
        GC.SuppressFinalize(this);
    }

    private void ReleaseNative()
    {
        IntPtr p = _rs;
        if (p == IntPtr.Zero) return;
        _rs = IntPtr.Zero;
        UniformGridNative.cxrs_ugrid_free(p);
    }

    internal int Filed { get { UniformGridNative.cxrs_ugrid_counts(_rs, out int f, out _, out _, out _); return f; } }
    internal int Unboxed { get { UniformGridNative.cxrs_ugrid_counts(_rs, out _, out int u, out _, out _); return u; } }
    internal int Movers { get { UniformGridNative.cxrs_ugrid_counts(_rs, out _, out _, out int m, out _); return m; } }
    internal int Occupied { get { UniformGridNative.cxrs_ugrid_counts(_rs, out _, out _, out _, out int o); return o; } }

    /// <summary>Empty the index: a fresh enrolment, a scene destroy, a session edge, or a self-check.</summary>
    internal void Begin() { _mutGen++; UniformGridNative.cxrs_ugrid_begin(_rs); }

    /// <summary>File <paramref name="id"/> under its world AABB, at the cell its MIN corner falls in.</summary>
    internal void Add(int id, in Box box) => Link(id, Cell(box.Min.X, box.Min.Y), in box);

    /// <summary>File <paramref name="id"/> as unboundable: no world box, so every query yields it.</summary>
    internal void AddUnboxed(int id)
    {
        _mutGen++;
        if (UniformGridNative.cxrs_ugrid_add_unboxed(_rs, id) == 1)
            Refuse($"id {id} is past the {_capacity} it was sized for");
    }

    /// <summary>File <paramref name="id"/> by its world SPHERE, at the cell its centre falls in, or re-file it
    /// when its placement changed. A non-static entry goes on the mover list and a radius-less one on the
    /// unbounded list; both are in every query. Idempotent: the same placement twice is one filing.</summary>
    internal void File(int id, float cx, float cy, float cz, float r, bool stat)
    {
        if (!stat)
        {
            _mutGen++;
            byte st = UniformGridNative.cxrs_ugrid_file_mover(_rs, id);
            if (st == 1) Refuse($"id {id} is past the {_capacity} it was sized for");
            else if (st == 2) Refuse($"mover {id} has no slot ({_moverCap} mover slots)");
            return;
        }
        if (!(r > 0f)) { AddUnboxed(id); return; }
        var box = new Box { Min = new Vector3(cx - r, cy - r, cz - r), Max = new Vector3(cx + r, cy + r, cz + r) };
        Link(id, Cell(cx, cy), in box);
    }

    /// <summary>Unfile <paramref name="id"/>: its record was destroyed, or it stopped being static.</summary>
    internal void Remove(int id) { _mutGen++; UniformGridNative.cxrs_ugrid_remove(_rs, id); }

    /// <summary>The cell a world XY falls in. Wraps, so any coordinate is a valid cell.</summary>
    internal static int Cell(float x, float y)
    {
        int ix = (int)MathF.Floor(x / CellSize) & Mask;
        int iy = (int)MathF.Floor(y / CellSize) & Mask;
        return (iy << Bits) | ix;
    }

    /// <summary>Append every entry whose cell survives <paramref name="planes"/>, plus every mover and
    /// every unbounded entry, into <paramref name="into"/> from <paramref name="n"/>; <paramref name="slack"/>
    /// grows each cell box so a cell about to enter view is yielded a frame early. Returns the new count.</summary>
    internal int Query(ReadOnlySpan<CullPlane> planes, float slack, int[] into, int n)
    {
        fixed (int* dst = into)
        {
            nuint cur = UniformGridNative.cxrs_ugrid_collect_always(_rs, dst, (nuint)into.Length, (nuint)n);
            for (int c = 0; c < Cells && (int)cur < into.Length; c++)
            {
                if (UniformGridNative.cxrs_ugrid_head_of(_rs, c) < 0) continue;
                if (!BoxInFrustum(planes, in _box[c], slack)) continue;
                cur = UniformGridNative.cxrs_ugrid_collect_cell(_rs, c, dst, (nuint)into.Length, cur);
            }
            return (int)cur;
        }
    }

    /// <summary>Owned by the static area index. Any filing or reset invalidates the snapshot via <see cref="_mutGen"/>.</summary>
    internal sealed class PackedCells(int capacity)
    {
        internal readonly record struct Run(int Cell, int Start, int Count);
        internal readonly int[] Slots = new int[capacity], Edge = new int[Cells];
        internal readonly Run[] Runs = new Run[Cells];
        internal int Count;
        internal int Gen = -1;
    }

    private bool Pack(PackedCells packed, int filed)
    {
        packed.Count = 0;
        nuint cur = 0;
        fixed (int* dst = packed.Slots)
        {
            for (int c = 0; c < Cells; c++)
            {
                if (UniformGridNative.cxrs_ugrid_head_of(_rs, c) < 0) continue;
                int start = (int)cur;
                cur = UniformGridNative.cxrs_ugrid_collect_cell(_rs, c, dst, (nuint)packed.Slots.Length, cur);
                packed.Runs[packed.Count++] = new(c, start, (int)cur - start);
            }
        }
        if ((int)cur != filed) { packed.Gen = -1; return false; }
        packed.Gen = _mutGen;
        return true;
    }

    private static bool Enclosed(ReadOnlySpan<CullPlane> planes, in Box b, float slack)
    {
        for (int f = 0; f < 6; f++)
        {
            CullPlane p = planes[f];
            float x = p.Normal.X >= 0f ? b.Min.X : b.Max.X;
            float y = p.Normal.Y >= 0f ? b.Min.Y : b.Max.Y;
            float z = p.Normal.Z >= 0f ? b.Min.Z : b.Max.Z;
            if (!(p.SignedDistance(new Vector3(x, y, z)) >= 0f)) return false;
        }
        return slack >= 0f;
    }

    // Only the static renderer uses this order. The regular query remains authoritative
    // for movers, small areas and capped buffers, where order decides who fits.
    internal int QueryPacked(PackedCells packed, ReadOnlySpan<CullPlane> planes, float slack,
                             int[] into, ref int trimFrom)
    {
        UniformGridNative.cxrs_ugrid_counts(_rs, out int filed, out int unboxed, out int movers, out _);
        if (filed < 2048 || movers != 0 || filed > packed.Slots.Length
            || filed > into.Length - trimFrom - unboxed || (packed.Gen != _mutGen && !Pack(packed, filed)))
            return Query(planes, slack, into, trimFrom);
        int n = trimFrom, edge = 0;
        for (int j = 0; j < packed.Count; j++)
        {
            ref readonly var run = ref packed.Runs[j];
            ref readonly Box b = ref _box[run.Cell];
            if (!BoxInFrustum(planes, in b, slack)) continue;
            if (run.Count < 4 || !Enclosed(planes, in b, slack)) { packed.Edge[edge++] = j; continue; }
            Array.Copy(packed.Slots, run.Start, into, n, run.Count);
            n += run.Count;
        }
        trimFrom = n;
        fixed (int* dst = into)
            n = (int)UniformGridNative.cxrs_ugrid_collect_always(_rs, dst, (nuint)into.Length, (nuint)n);
        for (int k = 0; k < edge; k++)
        {
            ref readonly var run = ref packed.Runs[packed.Edge[k]];
            Array.Copy(packed.Slots, run.Start, into, n, run.Count);
            n += run.Count;
        }
        return n;
    }

    /// <summary>Diagnostic: does the grid still describe where <paramref name="id"/>'s box is?</summary>
    internal bool StillFiled(int id, in Box box, out int filed, out int now, out bool covered)
    {
        filed = UniformGridNative.cxrs_ugrid_cell_of(_rs, id);
        now = Cell(box.Min.X, box.Min.Y);
        covered = false;
        if (filed < 0) return false;
        ref Box u = ref _box[filed];
        covered = box.Min.X >= u.Min.X && box.Min.Y >= u.Min.Y && box.Min.Z >= u.Min.Z
               && box.Max.X <= u.Max.X && box.Max.Y <= u.Max.Y && box.Max.Z <= u.Max.Z;
        return filed == now && covered;
    }

    /// <summary>The standard n-vertex box test: for each plane, the box corner FARTHEST along the plane normal.</summary>
    internal static bool BoxInFrustum(ReadOnlySpan<CullPlane> planes, in Box box, float slack)
    {
        for (int f = 0; f < 6; f++)
        {
            CullPlane p = planes[f];
            float x = p.Normal.X >= 0f ? box.Max.X + slack : box.Min.X - slack;
            float y = p.Normal.Y >= 0f ? box.Max.Y + slack : box.Min.Y - slack;
            float z = p.Normal.Z >= 0f ? box.Max.Z + slack : box.Min.Z - slack;
            if (p.SignedDistance(new Vector3(x, y, z)) < 0f) return false;
        }
        return true;
    }

    /// <summary>Entries refused, for the owner's period line.</summary>
    internal int Refused => _refused;

    private void Refuse(string why)
    {
        _refused++;
        if (_refused <= RefusalLines)
            KnobGroup.Log?.Always($"{_owner}: REFUSED a filing -- {why}. It is in NO query, so what it holds "
                                + $"draws nothing ({_refused} so far)");
    }

    private const int RefusalLines = 4;

    private void Link(int id, int cell, in Box box)
    {
        _mutGen++;
        byte st = UniformGridNative.cxrs_ugrid_link(_rs, id, cell);
        if (st == 0) { Refuse($"id {id} is past the {_capacity} it was sized for"); return; }
        if (st == 2) { _box[cell] = box; return; }
        ref Box u = ref _box[cell];
        if (box.Min.X < u.Min.X) u.Min.X = box.Min.X;
        if (box.Min.Y < u.Min.Y) u.Min.Y = box.Min.Y;
        if (box.Min.Z < u.Min.Z) u.Min.Z = box.Min.Z;
        if (box.Max.X > u.Max.X) u.Max.X = box.Max.X;
        if (box.Max.Y > u.Max.Y) u.Max.Y = box.Max.Y;
        if (box.Max.Z > u.Max.Z) u.Max.Z = box.Max.Z;
    }
}
