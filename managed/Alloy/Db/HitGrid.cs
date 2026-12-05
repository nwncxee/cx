using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary><b>The hit test's spatial index over the scene database</b>: a uniform hash grid in XY over each
/// object's world BOUNDS, backed by a Verus-verified Rust index in <c>cxrs</c>. Change-driven and
/// allocation-free after startup: <see cref="File"/> runs at creation and on a bounds move.</summary>
public static unsafe class HitGrid
{
    /// <summary>Cell edge, metres. 10 m is the engine's own tile-cell size (the float <c>LoadArea</c> hands
    /// <c>Scene::InitBSP</c>), which makes a CX cell exactly one vanilla BSP cell -- so the index's
    /// granularity is not a new tuning parameter.</summary>
    public const float CellSize = 10f;
    /// <summary>Cells one object may be filed into before it goes on the oversize list, which every query
    /// visits: filing a cathedral into hundreds of cells costs more than visiting the handful of them.</summary>
    public const int MaxCellsPerObject = 32;
    /// <summary>Cells one query may walk, and the ceiling on the candidate span a caller must provide.</summary>
    public const int MaxQuery = 4096;

    private const byte FileStarved = 4;

    [DllImport("cxrs")] private static extern IntPtr cxrs_hit_grid_new(int maxObjects);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_hit_grid_entry_cap(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_hit_grid_entries(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_hit_grid_oversize(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_hit_grid_filed(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_hit_grid_refiles(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_hit_grid_refiles_skipped(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_hit_grid_truncated(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] private static extern long cxrs_hit_grid_starved(IntPtr g);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_hit_grid_file_rect(IntPtr g, int o, int x0, int y0, int x1, int y1);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_hit_grid_remove(IntPtr g, int o);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_hit_grid_describe(
        IntPtr g, int o, int* filedOut, int* oversizeOut, int* x0Out, int* y0Out, int* x1Out, int* y1Out);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_hit_grid_query(
        IntPtr g, float fromX, float fromY, float toX, float toY, int cx, int cy, int ex, int ey, int* dst, int cap);

    private static readonly IntPtr _grid = cxrs_hit_grid_new(SceneDb.MaxObjects);
    private static bool _starvedLogged;
    private static ExtenderLog? _log;

    /// <summary>File operations that actually re-filed, entries live, and the oversize list's length -- the
    /// census a status line prints.</summary>
    public static int Filed => cxrs_hit_grid_filed(_grid);
    /// <inheritdoc cref="Filed"/>
    public static int Entries => cxrs_hit_grid_entries(_grid);
    /// <inheritdoc cref="Filed"/>
    public static int Oversize => cxrs_hit_grid_oversize(_grid);
    /// <summary>Re-files that moved an object's cell rectangle, and the ones that did not (the cheap case).</summary>
    public static long Refiles => cxrs_hit_grid_refiles(_grid);
    /// <inheritdoc cref="Refiles"/>
    public static long RefilesSkipped => cxrs_hit_grid_refiles_skipped(_grid);
    /// <summary>Queries that filled their candidate span and stopped early -- a loud count, never a quiet
    /// hole: a non-zero rate here means a cast answered against part of the world.</summary>
    public static long Truncated => cxrs_hit_grid_truncated(_grid);
    /// <summary>Objects the entry pool could not hold.</summary>
    public static long StarvedObjects => cxrs_hit_grid_starved(_grid);

    /// <summary>Set once at service start so a refusal can be loud.</summary>
    public static void Logger(ExtenderLog log) => _log = log;

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static int Cell(float v) => (int)MathF.Floor(v / CellSize);

    /// <summary>File or re-file object index <paramref name="o"/> from <c>SceneDb.HitObjBMin/BMax</c>.
    /// Cheap when its cell rectangle is unchanged, which is the common case for a mover.</summary>
    public static void File(int o)
    {
        Vector3 lo = SceneDb.HitObjBMin[o], hi = SceneDb.HitObjBMax[o];
        if (lo.X > hi.X) { Remove(o); return; }
        int x0 = Cell(lo.X), y0 = Cell(lo.Y), x1 = Cell(hi.X), y1 = Cell(hi.Y);
        byte res = cxrs_hit_grid_file_rect(_grid, o, x0, y0, x1, y1);
        if (res == FileStarved && !_starvedLogged)
        {
            _starvedLogged = true;
            _log?.Always($"HitGrid: the cell-entry pool ({cxrs_hit_grid_entry_cap(_grid)} entries) is full -- object {o} and "
                       + "any after it are tested by EVERY cast instead of being indexed. Picks stay correct "
                       + "and get slower; raise the pool if this rate is not zero.");
        }
    }

    /// <summary>Unfile object index <paramref name="o"/>: the object destroy edge, and the first half of a
    /// re-file.</summary>
    public static void Remove(int o) => cxrs_hit_grid_remove(_grid, o);

    /// <summary>Candidate object indices whose bounds could touch the segment
    /// <paramref name="from"/>-&gt;<paramref name="to"/>, deduplicated, into <paramref name="candidates"/>.
    /// Walks the cells the segment's XY projection crosses (a 2D DDA) plus the oversize list. Allocation-free.</summary>
    public static int Query(Vector3 from, Vector3 to, Span<int> candidates)
    {
        int cx = Cell(from.X), cy = Cell(from.Y);
        int ex = Cell(to.X), ey = Cell(to.Y);
        fixed (int* dst = candidates)
            return cxrs_hit_grid_query(_grid, from.X, from.Y, to.X, to.Y, cx, cy, ex, ey, dst, candidates.Length);
    }

    /// <summary>The cell index of a world coordinate -- what a query's own cell is, for a diagnostic that has
    /// to say whether a record's filed rectangle covers the point a cast started from.</summary>
    public static int CellOf(float v) => Cell(v);

    /// <summary>How object <paramref name="o"/> sits in the INDEX: whether it has cell entries at all, the
    /// cell rectangle they cover, and whether cell (<paramref name="cx"/>,<paramref name="cy"/>) is inside it.</summary>
    public static string Describe(int o, int cx, int cy)
    {
        int filed, oversize, x0, y0, x1, y1;
        cxrs_hit_grid_describe(_grid, o, &filed, &oversize, &x0, &y0, &x1, &y1);
        return $"ent={(filed != 0 ? "yes" : "NONE")}{(oversize != 0 ? " oversize" : "")}"
             + $" rect=({x0},{y0})..({x1},{y1})"
             + (cx >= x0 && cx <= x1 && cy >= y0 && cy <= y1 ? " covers" : " MISSES");
    }

    /// <summary>One line for a status/period report: what the index holds and how it is being maintained.</summary>
    public static string Stats()
        => $"grid {Entries} cell entries / {Oversize} oversize now, {Filed} filing(s) so far, "
         + $"refile {Refiles} moved + {RefilesSkipped} same-cell"
         + (Truncated > 0 ? $", TRUNCATED {Truncated} queries" : "")
         + (StarvedObjects > 0 ? $", POOL FULL for {StarvedObjects} object(s) (on the oversize list, so slower not wrong)" : "");
}
