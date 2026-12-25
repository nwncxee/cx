using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary><see cref="Kept{T}"/> and <see cref="KeptBlock"/>: who holds what, and that a block goes once, on the caller's word and
/// not on the collector's. Oracle: the bytes of the block itself, and Rust's count of the blocks that are out.</summary>
internal static unsafe class KeptSelfCheck
{
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    private static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "KeptBlock.SelfCheck");
        KeptBlock.SettleForCheck();
        MadeHere(check);
        LentParts(check);
        FreedOnce(check);
        Told(check);
        if (check.Ok) log.Info("KeptBlock.SelfCheck: passed");
    }

    private static void MadeHere(Checker check)
    {
        int[] from = [1, 2, 3];
        Kept<int> made = from;
        from[0] = 9;
        check.Expect(made[0] == 1 && made.Length == 3 && made.ToArray() is [1, 2, 3], "what is made of an array is a copy of it");
        made.Own[2] = 7;
        check.Expect(made[2] == 7, "the one that makes values may write them");
        check.Expect(Throws<IndexOutOfRangeException>(() => made[3]) && Throws<IndexOutOfRangeException>(() => made[-1]) && Throws<IndexOutOfRangeException>(() => Kept<int>.Empty[0]),
            "an index outside throws");
        check.Expect(((ReadOnlySpan<int>)(Kept<int>?)null).IsEmpty && Kept<int>.Empty.Span.IsEmpty && Kept<int>.Empty.Own.IsEmpty && ReferenceEquals(Kept.Of<int>([]), Kept<int>.Empty),
            "nothing is empty and one object");
    }

    private static void LentParts(Checker check)
    {
        long before = RustHost.MdlBlocksLive;
        KeptIn<int> held = default;
        RustHost.MdlParse(Nothing, null, null, block =>
        {
            int size = block.Bytes.Length;
            int Word(int at) => MemoryMarshal.Read<int>(block.Bytes[at..]);
            check.Expect(!block.Lent && block.Part<int>(4, 0).Length == 0 && !block.Lent, "an empty part holds nothing");
            KeptIn<int> apart = block.Part<int>(5, 2);
            check.Expect(!block.Lent && apart[0] == Word(5) && apart[1] == Word(9), $"what is not aligned is copied, got {apart[0]:x8} {apart[1]:x8}");
            KeptIn<int> lent = block.Part<int>(8, 2);
            fixed (byte* at = block.Bytes)
            fixed (int* p = lent) check.Expect(block.Lent && (byte*)p == at + 8 && lent[1] == Word(12), "what is aligned stays where it is");
            check.Expect(Throws<InvalidOperationException>(() => lent.Own[0]), "nobody writes to memory that is not C#'s");
            check.Expect(Throws<ArgumentOutOfRangeException>(() => block.Part<int>(size - 4, 2).Length) && Throws<ArgumentOutOfRangeException>(() => block.Part<int>(-4, 1).Length)
                         && Throws<OverflowException>(() => block.Part<int>(0, int.MaxValue).Length), "a part outside the block is refused");
            held = lent;
            return 0;
        });
        check.Expect(RustHost.MdlBlocksLive == before + 1 && held.Length == 2, "a part that was lent holds its block");
        GC.KeepAlive(held);
        KeptBlock.SettleForCheck();
        before = RustHost.MdlBlocksLive;
        RustHost.MdlParse(Nothing, null, null, static block => block.Part<int>(5, 2));
        check.Expect(RustHost.MdlBlocksLive == before, "a block nobody has a part of goes at once");
    }

    /// <summary>No model: the block holds the words that say so.</summary>
    private static ReadOnlySpan<byte> Nothing => "no model at all"u8;

    private static void FreedOnce(Checker check)
    {
        KeptBlock.SettleForCheck();
        long before = RustHost.MdlBlocksLive;
        Stays(check, before);
        BothStay(check, before);
        KeptBlock.SettleForCheck();
        Drop();
        GC.Collect();
        GC.WaitForPendingFinalizers();
        check.Expect(RustHost.MdlBlocksLive == before + 1, "the collector frees nothing itself");
        KeptBlock.FrameEdge(quiet: false);
        check.Expect(KeptBlock.Settle() && RustHost.MdlBlocksLive == before + 1, "nor does the game while a thread it waits for is at work");
        KeptBlock.SettleForCheck();
        KeptBlock.SettleForCheck();
        check.Expect(RustHost.MdlBlocksLive == before, $"what nobody holds goes once the game lets go of it, {RustHost.MdlBlocksLive - before} are left");
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static void Stays(Checker check, long before)
    {
        KeptIn<int> held = Lend();
        int was = held[0];
        KeptBlock.SettleForCheck();
        check.Expect(RustHost.MdlBlocksLive == before + 1 && held[0] == was, "a block somebody holds a part of stays");
        GC.KeepAlive(held);
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static void BothStay(Checker check, long before)
    {
        KeptBlock.SettleForCheck();
        KeptTwo<int>[] held = Pairs();
        KeptBlock.SettleForCheck();
        check.Expect(RustHost.MdlBlocksLive == before + 4 && held[3].First.ToArray() is [1, 2] && held[3].Second.ToArray() is [3],
            $"two lists of different holders keep both, {RustHost.MdlBlocksLive - before} blocks of 4 are left");
        GC.KeepAlive(held);
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static KeptTwo<int>[] Pairs() => [new(Lend(), Lend()), new(Lend(), default), new(default, Lend()), new((int[])[1, 2], (int[])[3])];

    /// <summary>The collector hears of every block as it comes and as it goes, and collects for the blocks alone.</summary>
    private static void Told(Checker check)
    {
        KeptBlock.SettleForCheck();
        check.Expect(KeptBlock.ToldForCheck == RustHost.MdlBlocksLiveBytes, $"told of {KeptBlock.ToldForCheck} bytes, and {RustHost.MdlBlocksLiveBytes} are out");
        KeptIn<int> held = Lend();
        check.Expect(KeptBlock.ToldForCheck == RustHost.MdlBlocksLiveBytes, "a block that comes is told");
        GC.KeepAlive(held);
        KeptBlock.SettleForCheck();
        check.Expect(KeptBlock.ToldForCheck == RustHost.MdlBlocksLiveBytes, "a block that goes is told, once it is gone");
        // Blocks of a third of a megabyte and next to no garbage: only the blocks' bytes can make the collector look.
        const int Corners = 20_000, Most = 1000;
        var at = new Vector3[Corners];
        var uv = new Vector2[Corners];
        var corners = new uint[Corners / 3 * 3];
        for (int i = 0; i < corners.Length; i++)
        {
            (at[i], uv[i]) = (new Vector3(i % 3 == 1 ? 1 : 0, i % 3 == 2 ? 1 : 0, i / 3), new Vector2(i % 3 == 1 ? 1 : 0, i % 3 == 2 ? 1 : 0));
            corners[i] = (uint)i;
        }
        int collected = GC.CollectionCount(0), n = 0;
        for (; n < Most && GC.CollectionCount(0) == collected; n++)
        {
            RustHost.MdlTangents(at, at, uv, corners, false, static block => block.Part<int>(12, 4));
            // It does not look again so soon after a long pause, however much there is.
            if (n > 50) BlockingWait.Sleep(5, "self-check only: the collector's own delay");
        }
        check.Expect(n < Most, $"{n} blocks nobody holds, {(RustHost.MdlBlocksLiveBytes >> 20)} MiB, and the collector did not look once");
        KeptBlock.SettleForCheck();
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static KeptIn<int> Lend() => RustHost.MdlParse(Nothing, null, null, static block => block.Part<int>(0, 4));

    /// <summary>A block that nobody holds and the collector did not see yet.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    internal static void Drop() => Lend();

    private static bool Throws<TE>(Func<int> act) where TE : Exception
    {
        try { act(); return false; }
        catch (TE) { return true; }
    }
}
