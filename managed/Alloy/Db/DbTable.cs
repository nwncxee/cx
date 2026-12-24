using System;
using System.Runtime.CompilerServices;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>The identity of one <see cref="SceneDb"/> table's rows: which live and under which generation, what was marked,
/// and the clocks that say nothing changed. All of it is Rust's (<c>cx_core::alloy::db::record_table</c>); this holds the
/// handle and reads the arrays in place, so there is no second copy to disagree. Index 0 is reserved so a zero handle is
/// null; generations advance on free and never start over, and single slots share the high-water cursor with power-of-two ranges so neither
/// can overlap the other.
/// <para>The game thread changes a table. A worker reads one while that thread waits for it.</para></summary>
public sealed unsafe class DbTable : IDisposable
{
    /// <summary>Ring capacity for recent static-object / static-part marks; overflow falls back to a full watch scan.</summary>
    public const int StaticDirtyRingCap = 256;
    private const int StaticDirtyRingMask = StaticDirtyRingCap - 1;
    private const uint LiveBit = 1u << 31, GenMask = (1u << (32 - DbId.IndexBits)) - 1;

    // Every read goes through one of these. A disposed table has none: its arrays read as empty and its head faults.
    private RustTableHead* _head;
    private Lent<uint> _gen, _dirty;
    private Lent<long> _markAt, _pose;
    private Lent<nint> _dirtyList;
    private Lent<int> _ring;
    private nint _table;
    private readonly bool _loose;

    /// <summary>One of the scene database's six, which <paramref name="capacity"/> must agree with Rust on.</summary>
    internal DbTable(SceneTable table, int capacity)
    {
        RustTableView v;
        _table = RustHost.cxrs_scene_table(table, &v);
        if (_table == 0 || v.Head->Cap != capacity)
            throw new InvalidOperationException($"scene table {table}: {capacity} rows here, {(_table == 0 ? 0 : v.Head->Cap)} in Rust");
        Read(v);
        GC.SuppressFinalize(this);
    }

    /// <summary>A loose table over no column, for a check to use and dispose.</summary>
    internal DbTable(int capacity)
    {
        RustTableView v;
        _table = RustHost.cxrs_scene_table_loose(capacity, &v);
        _loose = true;
        Read(v);
    }

    private void Read(in RustTableView v)
    {
        int n = v.Head->Cap;
        _head = v.Head;
        (_gen, _dirty, _dirtyList) = (new(v.Gen, n), new(v.Dirty, n), new(v.DirtyList, n));
        (_markAt, _pose, _ring) = (new(v.MarkAt, n), new(v.Pose, n), new(v.Ring, StaticDirtyRingCap));
    }

    ~DbTable() => Dispose();

    /// <summary>Ends a loose table. The scene database's own stay.</summary>
    public void Dispose()
    {
        if (!_loose || _table == 0) return;
        (nint t, _table) = (_table, 0);
        _head = null;
        (_gen, _dirty, _dirtyList, _markAt, _pose, _ring) = (default, default, default, default, default, default);
        RustHost.cxrs_scene_table_drop(t);
        GC.SuppressFinalize(this);
    }

    public int Capacity => _gen.Length;
    /// <summary>One past the highest index ever handed out: a dense walk's bound.</summary>
    public int High => _head->High;
    public int Live => _head->Live;

    /// <summary>Allocate a slot, or null when the table is full (the caller logs and refuses; never a quiet drop).</summary>
    public DbId Alloc() => new(RustHost.cxrs_scene_alloc(_table));

    /// <summary>Free a live slot: the generation moves on now, so every outstanding handle to it is dead. A handle that is
    /// dead already, or was never handed out, frees nothing and is counted (<see cref="RefusedFrees"/>).</summary>
    public void Free(DbId id) => _ = RustHost.cxrs_scene_free(_table, id.Value);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public bool Valid(DbId id)
    {
        int i = id.Index;
        uint g = _gen.Or0(i);
        return i != 0 && (g & LiveBit) != 0 && (g & GenMask) == id.Gen;
    }

    /// <summary>Allocate <paramref name="count"/> contiguous live slots from a power-of-two chunk sharing the
    /// single-slot cursor. False when the table is full or the run is past the biggest size class.</summary>
    public bool AllocRange(int count, out int first) => (first = RustHost.cxrs_scene_alloc_run(_table, count)) != 0;

    /// <summary>Release a run from <see cref="AllocRange"/>: every slot's generation advances now, each is marked
    /// destroyed, and the chunk returns to <see cref="High"/> or its size-class bin. Rust knows how long the run is.</summary>
    public void FreeRange(int first) => _ = RustHost.cxrs_scene_free_run(_table, first);

    /// <summary>Give every free chunk that touches the top back to the cursor, repeatedly. The area edge;
    /// it moves nothing.</summary>
    public void TrimRanges() => RustHost.cxrs_scene_trim(_table);

    /// <summary>Slots held by live chunks, including each chunk's rounding waste.</summary>
    public int RangeHeld => _head->Held;

    /// <summary>True for an allocated slot (a dense walk's test).</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public bool LiveAt(int i) => (_gen[i] & LiveBit) != 0;

    public DbId IdAt(int i) => DbId.Make(i, _gen[i] & GenMask);

    /// <summary>OR <paramref name="d"/> into slot <paramref name="i"/>'s dirty set; the first bit since the last
    /// <see cref="TakeDirty"/> appends it to the dirty list.</summary>
    public void Mark(int i, Dirty d) => RustHost.cxrs_scene_mark(_table, i, (uint)d);

    /// <summary>Monotonic clock bumped whenever a slot is re-marked within the current dirty epoch or freed,
    /// so incremental dirty-tail readers know to revisit earlier dirty-list entries.</summary>
    public long ReMarkClock => _head->ReMark;

    /// <summary>Monotonic clock bumped only on pose/xform/tree marks, on the table that keeps a <see cref="PoseClock"/>.</summary>
    public long PoseSeq => _head->PoseSeq;

    /// <summary>Per-slot stamp updated only on <c>Dirty.Anim | Dirty.Xform | Dirty.Tree</c>; empty on a table that keeps none.</summary>
    internal Lent<long> PoseClock => _pose;

    /// <summary>Give slot <paramref name="i"/>'s columns what a new tenant starts with, its pose stamp included. Which
    /// column gets what, and which are left to their writer, is declared beside the column (<c>scene_columns.rs</c>). Let go
    /// of what the last tenant held through them first.</summary>
    internal void Seed(int i) => RustHost.cxrs_scene_seed(_table, i);

    /// <summary>Clear the rest of slot <paramref name="i"/>: what a builder writes itself, and a freed slot must not keep.</summary>
    internal void Empty(int i) => RustHost.cxrs_scene_empty(_table, i);

    /// <summary>A monotonic stamp per mark on the game thread so readers can test change with one compare.</summary>
    public long MarkClock => _head->Mark;
    /// <summary>Monotonic stamp bumped only when a static (<see cref="ObjFlag.Static"/>) record is marked or freed.</summary>
    public long StaticMarkClock => _head->StaticMark;
    /// <summary>Record index recorded at static-mark sequence <paramref name="seq"/> inside the 256-entry dirty ring.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public int StaticDirtyAt(long seq) => _ring[(int)(seq & StaticDirtyRingMask)];
    /// <inheritdoc cref="MarkClock"/>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public long MarkAt(int i) => _markAt.Or0(i);

    public Dirty DirtyAt(int i) => (Dirty)_dirty.Or0(i);
    public int DirtyCount => _head->DirtyCount;
    public int DirtyIndex(int k) => (uint)k < (uint)_head->DirtyCount ? (int)_dirtyList[k] : 0;
    /// <summary>How many times <see cref="TakeDirty"/> has run: a reader's cursor is valid while unchanged.</summary>
    public int DirtyTakes => _head->Takes;
    /// <summary>The list's position as one value (takes, length): equal means nothing was marked since.</summary>
    public long DirtyMark => ((long)DirtyTakes << 32) | (uint)DirtyCount;

    /// <summary>Close the frame's dirty set: the consumer has visited <see cref="DirtyIndex"/>(0..<see cref="DirtyCount"/>).</summary>
    public void TakeDirty() => RustHost.cxrs_scene_take_dirty(_table);

    /// <summary>Slots that will never be handed out again: a slot freed under its last generation, and the run it is in.</summary>
    internal int Retired => _head->Retired;

    /// <summary>Releases that named no live slot or run, and marks past the end. Each changed nothing.</summary>
    internal long RefusedFrees => _head->RefusedFrees;
    /// <inheritdoc cref="RefusedFrees"/>
    internal long RefusedMarks => _head->RefusedMarks;

    /// <summary>Slot <paramref name="i"/>'s generation word, its live bit included.</summary>
    internal uint GenWordForCheck(int i) => _gen[i];

    /// <summary>Empties the table for a check and hands back what it held: no slot was ever handed out, so what a script
    /// does next does not hang on what earlier suites freed. The clocks run on -- readers elsewhere compare against them.</summary>
    internal nint FreshForCheck() => RustHost.cxrs_scene_set_aside(_table);

    /// <summary>The session's rows back, from <see cref="FreshForCheck"/>. Good once.</summary>
    internal void PutBackForCheck(nint had) => RustHost.cxrs_scene_put_back(_table, had);
}
