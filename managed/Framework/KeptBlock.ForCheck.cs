using System;
using System.Threading;

namespace CX.Framework;

/// <summary>What the self-checks ask of the blocks. The off-device check of models compiles without it.</summary>
public sealed unsafe partial class KeptBlock
{
    /// <summary>Collects, lets go of what nobody holds and returns when all of it is given back.</summary>
    internal static void SettleForCheck()
    {
        GC.Collect();
        GC.WaitForPendingFinalizers();
        FrameEdge(quiet: true);
        SettleHere();
    }

    /// <summary>Gives back here what the game let go of and no worker has in hand. False when one has a block still.</summary>
    internal static bool Settle()
    {
        bool all = RustHost.MdlBlocksSettle();
        FrameEdge(quiet: false);
        return all;
    }

    /// <summary>Returns when all the game let go of is given back.</summary>
    internal static void SettleHere()
    {
        while (!Settle()) BlockingWait.Sleep(1, "self-check only: a model worker gives a block back");
    }

    /// <summary>The bytes the collector was told of and not told are gone.</summary>
    internal static long ToldForCheck => Interlocked.Read(ref _told.Bytes);
}
