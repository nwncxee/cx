using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>A column's name as Rust hands it over, zero-padded.</summary>
[InlineArray(32)]
internal struct RustSceneColumnName { private byte _first; }

/// <summary>One column Rust lends (<c>SceneColumnDesc</c> in <c>cx_ffi/src/alloy/scene.rs</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneColumn
{
    public RustSceneColumnName Name;
    public nint At;
    public int Length, Bytes;
}

/// <summary>The six record tables as Rust numbers them (<c>SceneTable</c> in <c>scene_columns.rs</c>).</summary>
internal enum SceneTable { Scenes, Objects, Parts, Cameras, Tiles, Lights }

/// <summary>What a record table says of itself (<c>TableHead</c> in <c>record_table.rs</c>, where each field is explained;
/// 88 bytes). Rust rewrites it inside its calls and C# reads it in place.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustTableHead
{
    public long Mark, StaticMark, ReMark, PoseSeq, TakeMark, RefusedFrees, RefusedMarks;
    public int Cap, High, Live, Held, DirtyCount, Takes, Retired;
}

/// <summary>Where a record table is read in place (<c>TableView</c>; 56 bytes). The arrays stay put while the table lives.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustTableView
{
    public RustTableHead* Head;
    public uint* Gen;
    public long* MarkAt;
    public uint* Dirty;
    public nint* DirtyList;
    public long* Pose;
    public int* Ring;
}

/// <summary>What the piece links refused or survived (<c>PieceCounts</c> in <c>piece_links.rs</c>; 64 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustPieceCounts
{
    public long Capped, Rings, Dead, Itself, Owned, Cycle, Index, Unlink;
}

/// <summary>Why a piece was not linked (<c>LinkRefusal</c>).</summary>
internal enum LinkRefusal { None, Dead, Itself, Owned, Cycle, Index }

public static unsafe partial class RustHost
{
    // The game thread makes every call on a table. None waits, none but the audit calls back, and all but the check's two are short.
    [DllImport(Lib)]
    internal static extern nint cxrs_scene_table(SceneTable k, RustTableView* view);
    [DllImport(Lib)]
    internal static extern nint cxrs_scene_table_loose(int cap, RustTableView* view);
    [DllImport(Lib)]
    internal static extern void cxrs_scene_table_drop(nint t);
    [DllImport(Lib), SuppressGCTransition]
    internal static extern uint cxrs_scene_alloc(nint t);
    [DllImport(Lib), SuppressGCTransition]
    internal static extern int cxrs_scene_free(nint t, uint id);
    [DllImport(Lib), SuppressGCTransition]
    internal static extern int cxrs_scene_alloc_run(nint t, int count);
    [DllImport(Lib), SuppressGCTransition]
    internal static extern int cxrs_scene_free_run(nint t, int first);
    [DllImport(Lib), SuppressGCTransition]
    internal static extern void cxrs_scene_mark(nint t, int i, uint bits);
    [DllImport(Lib), SuppressGCTransition]
    internal static extern void cxrs_scene_take_dirty(nint t);
    [DllImport(Lib), SuppressGCTransition]
    internal static extern void cxrs_scene_trim(nint t);
    [DllImport(Lib), SuppressGCTransition]
    internal static extern void cxrs_scene_seed(nint t, int i);
    [DllImport(Lib), SuppressGCTransition]
    internal static extern void cxrs_scene_empty(nint t, int i);
    [DllImport(Lib)]
    internal static extern nint cxrs_scene_set_aside(nint t);
    [DllImport(Lib)]
    internal static extern void cxrs_scene_put_back(nint t, nint had);

    [DllImport(Lib)]
    internal static extern RustPieceCounts* cxrs_scene_piece_counts();
    [DllImport(Lib), SuppressGCTransition]
    internal static extern LinkRefusal cxrs_scene_piece_link(uint parent, uint piece);
    [DllImport(Lib), SuppressGCTransition]
    internal static extern int cxrs_scene_piece_unlink(uint parent, uint piece);
    [DllImport(Lib), SuppressGCTransition]
    internal static extern void cxrs_scene_piece_drop_all(uint parent);
    [DllImport(Lib), SuppressGCTransition]
    internal static extern void cxrs_scene_piece_forget(int index);
    [DllImport(Lib), SuppressGCTransition]
    internal static extern void cxrs_scene_piece_walk_cut(int ring);

    /// <summary>Alone of the short calls it goes through a transition: it may write a line to the log, which calls back.</summary>
    [DllImport(Lib)]
    internal static extern long cxrs_scene_audit();
    [DllImport(Lib)]
    private static extern int cxrs_scene_audited(int k, int* column);

    /// <summary>The dead ids the last whole audit found, by column; the columns that held none are left out.</summary>
    internal static string SceneAudited()
    {
        var all = new StringBuilder();
        RustSceneColumn[]? columns = null;
        int at;
        for (int k = 0, found; (found = cxrs_scene_audited(k, &at)) >= 0; k++)
            if (found != 0) all.Append(' ').Append(SceneColumnBook.NameOf((columns ??= SceneColumns())[at])).Append(' ').Append(found);
        return all.ToString();
    }

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_scene_columns(RustSceneColumn* into, int cap);

    /// <summary>Every column of the scene database, made by the first call from whatever thread it is on.</summary>
    internal static RustSceneColumn[] SceneColumns()
    {
        var all = new RustSceneColumn[cxrs_scene_columns(null, 0)];
        fixed (RustSceneColumn* p = all) _ = cxrs_scene_columns(p, all.Length);
        return all;
    }
}

/// <summary>Hands the fields of <c>SceneDb</c> their columns. A field is bound by the type initializer that every read of
/// it runs first, so none is seen unbound on any thread; one Rust does not know, or shapes otherwise, throws there.</summary>
internal static unsafe class SceneColumnBook
{
    private static readonly Dictionary<string, RustSceneColumn> _lent = RustHost.SceneColumns().ToDictionary(NameOf);
    private static readonly HashSet<string> _taken = new(StringComparer.Ordinal);

    internal static string NameOf(RustSceneColumn c)
    {
        ReadOnlySpan<byte> raw = c.Name;
        return Encoding.UTF8.GetString(raw.TrimEnd((byte)0));
    }

    /// <summary>The column <paramref name="name"/>, which both sides must give <paramref name="length"/> elements of <typeparamref name="T"/>'s size.</summary>
    internal static Col<T> Bind<T>(string name, int length) where T : unmanaged
    {
        if (!_lent.TryGetValue(name, out RustSceneColumn c))
            throw new InvalidOperationException($"scene column {name}: Rust declares none of that name");
        if (c.Length != length || c.Bytes != sizeof(T))
            throw new InvalidOperationException($"scene column {name}: {length} elements of {sizeof(T)} bytes here, {c.Length} of {c.Bytes} in Rust");
        if (!_taken.Add(name)) throw new InvalidOperationException($"scene column {name}: bound twice");
        return new Col<T>((void*)c.At, length);
    }

    /// <summary>Columns Rust makes and no field took.</summary>
    internal static IEnumerable<string> Untaken() => _lent.Keys.Where(n => !_taken.Contains(n));
}
