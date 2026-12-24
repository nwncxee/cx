using System;
using CX.Framework;

namespace CX.Alloy.Db;

public static unsafe partial class SceneDb
{
    /// <summary>Hands a check its own count of what the piece links refused; disposing it puts the session's back.</summary>
    internal static IDisposable OwnPieceCountsForCheck() => new PieceCounts();

    private sealed class PieceCounts : IDisposable
    {
        private readonly RustPieceCounts _had = *_pieces;

        internal PieceCounts() => *_pieces = default;

        public void Dispose() => *_pieces = _had;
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
