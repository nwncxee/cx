using CX.Engine;
using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using static CX.Framework.StructPlace;

namespace CX.Alloy;

/// <summary><b>One wrapping, tile-aligned uniform grid</b> over the world XY plane: an id per entry, a cell
/// carrying the REAL AABB of everything filed in it, queried against a frustum. It is Rust's
/// (<c>cx_core::alloy::db::box_grid</c>), and a query is one call. Queries may run side by side while nobody files;
/// filing and <see cref="QueryPacked"/> are the game thread's. Allocation-free once an area was packed.</summary>
internal sealed unsafe class UniformGrid : IDisposable
{
    /// <summary>One NWN tile per cell, and a 64 x 64 grid -- 640 units, comfortably past the largest shipped
    /// area (32 x 32 tiles) and past any camera far plane. The grid WRAPS, so any coordinate is a valid cell.</summary>
    internal const float CellSize = 10f;
    /// <inheritdoc cref="CellSize"/>
    internal const int Bits = 6, Dim = 1 << Bits;

    [StructLayout(LayoutKind.Sequential)]
    private struct Counts { public int Filed, Unboxed, Movers, Occupied, Refused; }

    [StructLayout(LayoutKind.Sequential)]
    private struct Filing { public int Filed, Now; public byte Covered; }

    [DllImport("cxrs")] private static extern IntPtr cxrs_grid_new(int capacity, int movers, int* layout, int n);
    [DllImport("cxrs")] private static extern void cxrs_grid_free(IntPtr g);
    [DllImport("cxrs")] private static extern void cxrs_grid_begin(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_grid_counts(IntPtr g, Counts* into);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_grid_add(IntPtr g, int id, Box* box);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_grid_add_unboxed(IntPtr g, int id);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_grid_file(IntPtr g, int id, float x, float y, float z, float r, int still);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_grid_remove(IntPtr g, int id);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_grid_filing(IntPtr g, int id, Box* box, Filing* into);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_grid_cell(float x, float y);
    [DllImport("cxrs")] private static extern int cxrs_grid_query(IntPtr g, CullPlane* planes, float slack, int* into, int len, int n);
    [DllImport("cxrs")] private static extern int cxrs_grid_query_packed(IntPtr g, CullPlane* planes, float slack, int* into, int len, int* whole);

    private IntPtr _rs;
    private readonly int _capacity, _moverCap;
    private readonly string _owner;

    /// <summary><paramref name="movers"/> sizes the mover list, which only a grid whose entries can MOVE needs.</summary>
    internal UniformGrid(string owner, int capacity, bool movers = false)
    {
        _owner = owner;
        _capacity = capacity;
        _moverCap = movers ? capacity : 0;
        ReadOnlySpan<float> plane = MemoryMarshal.Cast<CullPlane, float>([new CullPlane(new Vector3(1f, 2f, 3f), 4f)]);
        Box b; Counts c; Filing f;
        int* layout = stackalloc int[]
        {
            sizeof(CullPlane), plane.IndexOf(1f) * sizeof(float), plane.IndexOf(4f) * sizeof(float), sizeof(Box), At(&b, &b.Min), At(&b, &b.Max),
            sizeof(Counts), At(&c, &c.Filed), At(&c, &c.Unboxed), At(&c, &c.Movers), At(&c, &c.Occupied), At(&c, &c.Refused),
            sizeof(Filing), At(&f, &f.Filed), At(&f, &f.Now), At(&f, &f.Covered),
        };
        _rs = cxrs_grid_new(capacity, movers ? 1 : 0, layout, 16);
        if (_rs == IntPtr.Zero) throw new InvalidOperationException("a grid is laid out otherwise in Rust");
    }

    /// <summary>The grid as Rust has it, for another call that takes it.</summary>
    internal IntPtr Handle => _rs;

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
        cxrs_grid_free(p);
    }

    private Counts Now { get { Counts c; cxrs_grid_counts(_rs, &c); return c; } }
    internal int Filed => Now.Filed;
    internal int Unboxed => Now.Unboxed;
    internal int Movers => Now.Movers;
    internal int Occupied => Now.Occupied;
    /// <summary>Entries refused, for the owner's period line.</summary>
    internal int Refused => Now.Refused;

    /// <summary>Empty the index: a fresh enrolment, a scene destroy, a session edge, or a self-check.</summary>
    internal void Begin() => cxrs_grid_begin(_rs);

    /// <summary>File <paramref name="id"/> under its world AABB, at the cell its MIN corner falls in.</summary>
    internal void Add(int id, in Box box) { fixed (Box* b = &box) Answer(id, cxrs_grid_add(_rs, id, b)); }

    /// <summary>File <paramref name="id"/> as unboundable: no world box, so every query yields it.</summary>
    internal void AddUnboxed(int id) => Answer(id, cxrs_grid_add_unboxed(_rs, id));

    /// <summary>File <paramref name="id"/> by its world SPHERE, at the cell its centre falls in, or re-file it
    /// when its placement changed. A non-static entry goes on the mover list and a radius-less one on the
    /// unbounded list; both are in every query. Idempotent: the same placement twice is one filing.</summary>
    internal void File(int id, float cx, float cy, float cz, float r, bool stat)
        => Answer(id, cxrs_grid_file(_rs, id, cx, cy, cz, r, stat ? 1 : 0));

    /// <summary>Unfile <paramref name="id"/>: its record was destroyed, or it stopped being static.</summary>
    internal void Remove(int id) => cxrs_grid_remove(_rs, id);

    /// <summary>The cell a world XY falls in. Wraps, so any coordinate is a valid cell.</summary>
    internal static int Cell(float x, float y) => cxrs_grid_cell(x, y);

    /// <summary>Append every entry whose cell survives <paramref name="planes"/>, plus every mover and
    /// every unbounded entry, into <paramref name="into"/> from <paramref name="n"/>; <paramref name="slack"/>
    /// grows each cell box so a cell about to enter view is yielded a frame early. Returns the new count.</summary>
    internal int Query(ReadOnlySpan<CullPlane> planes, float slack, int[] into, int n)
    {
        fixed (CullPlane* p = planes[..6])
        fixed (int* to = into)
            return cxrs_grid_query(_rs, p, slack, to, into.Length, n);
    }

    /// <summary>As <see cref="Query"/> from <paramref name="trimFrom"/> on, with the entries of every cell that lies all inside
    /// first where many are filed and none moves: <paramref name="trimFrom"/> takes where those end, and they need no test of
    /// their own.</summary>
    internal int QueryPacked(ReadOnlySpan<CullPlane> planes, float slack, int[] into, ref int trimFrom)
    {
        fixed (CullPlane* p = planes[..6])
        fixed (int* to = into, whole = &trimFrom)
            return cxrs_grid_query_packed(_rs, p, slack, to, into.Length, whole);
    }

    /// <summary>Diagnostic: does the grid still describe where <paramref name="id"/>'s box is?</summary>
    internal bool StillFiled(int id, in Box box, out int filed, out int now, out bool covered)
    {
        Filing f;
        fixed (Box* b = &box) cxrs_grid_filing(_rs, id, b, &f);
        (filed, now, covered) = (f.Filed, f.Now, f.Covered != 0);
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

    /// <summary>Lines an owner's refusals write, before they are only counted.</summary>
    private const int RefusalLines = 4;

    private void Answer(int id, byte refused)
    {
        if (refused == 0) return;
        int n = Refused;
        if (n > RefusalLines) return;
        string why = refused == 1 ? $"id {id} is past the {_capacity} it was sized for" : $"mover {id} has no slot ({_moverCap} mover slots)";
        KnobGroup.Log?.Always($"{_owner}: REFUSED a filing -- {why}. It is in NO query, so what it holds "
                            + $"draws nothing ({n} so far)");
    }
}
