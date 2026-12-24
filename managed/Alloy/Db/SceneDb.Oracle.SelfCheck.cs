using System;

namespace CX.Alloy.Db;

public sealed unsafe partial class DbTable
{
    /// <summary>What <see cref="FreshForCheck"/> put aside.</summary>
    internal sealed record Aside(IntPtr Table, uint[] Gen, long[] MarkAt, long[]? PoseClock, long TakeMark);

    /// <summary>A check's own empty table behind this one's name: no slot was ever handed out, so what a script does next does
    /// not hang on what earlier suites freed. The clocks run on -- readers elsewhere compare against them.</summary>
    internal Aside FreshForCheck()
    {
        var had = new Aside(_tbl, (uint[])_gen.Clone(), (long[])_markAt.Clone(), (long[]?)_poseClock?.Clone(), _takeMarkClock);
        Array.Clear(_gen);
        Array.Clear(_markAt);
        if (_poseClock != null) Array.Clear(_poseClock);
        _takeMarkClock = _markClock;
        _tbl = cxrs_db_table_new(Capacity);
        return had;
    }

    /// <summary>The session's table back, and the check's own freed.</summary>
    internal void PutBackForCheck(Aside had)
    {
        cxrs_db_table_free(_tbl);
        _tbl = had.Table;
        had.Gen.CopyTo(_gen, 0);
        had.MarkAt.CopyTo(_markAt, 0);
        if (_poseClock != null) had.PoseClock!.CopyTo(_poseClock, 0);
        _takeMarkClock = had.TakeMark;
    }

    /// <summary>Slot <paramref name="i"/>'s generation word as the readers see it, its live bit included.</summary>
    internal uint GenWordForCheck(int i) => _gen[i];

    /// <summary>Slot <paramref name="i"/>'s generation word as the free list holds it.</summary>
    internal uint GenInRustForCheck(int i) => cxrs_db_table_gen_at(_tbl, i);

    /// <summary>The pose clock of slot <paramref name="i"/>, 0 on a table that keeps none.</summary>
    internal long PoseAtForCheck(int i) => _poseClock?[i] ?? 0;
}

public static partial class SceneDb
{
    /// <summary>Hands a check its own count of what the piece links refused; disposing it puts the session's back.</summary>
    internal static IDisposable OwnPieceCountsForCheck() => new PieceCounts(_pieces);

    private sealed class PieceCounts : IDisposable
    {
        private readonly PieceState _had;

        internal PieceCounts(PieceState had) { _had = had; _pieces = new PieceState(); }

        public void Dispose() => _pieces = _had;
    }
}

public static unsafe partial class DbFeed
{
    /// <summary>The game thread's half of a frame as the publisher runs it, with no renderer behind it: the pumps and the fold.
    /// Returns the records the fold wrote; the caller takes the dirty lists, as the publisher does.</summary>
    internal static int FoldForCheck()
    {
        Pumps();
        return TakeFrame();
    }
}
