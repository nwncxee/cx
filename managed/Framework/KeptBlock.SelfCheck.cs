using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary><see cref="Kept{T}"/> and <see cref="KeptBlock"/>: who holds what, and that a block goes once, on the caller's word and
/// not on the collector's.</summary>
internal static unsafe class KeptSelfCheck
{
    /// <summary>The made blocks freed so far, by address.</summary>
    private sealed class FreedState { public readonly List<nint> At = []; }
    private static readonly FreedState _freed = new();

    [SelfCheckSuite(SuitePhase.BeforeServices)]
    private static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "KeptBlock.SelfCheck");
        MadeHere(check);
        LentParts(check);
        FreedOnce(check);
        _freed.At.Clear();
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
        KeptBlock block = Made(out byte* at);
        check.Expect(!block.Lent && block.Part<int>(4, 0).Length == 0 && !block.Lent, "an empty part holds nothing");
        Kept<int> apart = block.Part<int>(5, 2);
        check.Expect(!block.Lent && apart[0] == 0x08070605 && apart[1] == 0x0C0B0A09, $"what is not aligned is copied, got {apart[0]:x8} {apart[1]:x8}");
        Kept<int> lent = block.Part<int>(8, 2);
        fixed (int* p = lent) check.Expect(block.Lent && (byte*)p == at + 8 && lent[1] == 0x0F0E0D0C, "what is aligned stays where it is");
        check.Expect(Throws<InvalidOperationException>(() => lent.Own[0]), "nobody writes to memory that is not C#'s");
        check.Expect(Throws<ArgumentOutOfRangeException>(() => block.Part<int>(60, 2).Length) && Throws<ArgumentOutOfRangeException>(() => block.Part<int>(-4, 1).Length)
                     && Throws<OverflowException>(() => block.Part<int>(0, int.MaxValue).Length), "a part outside the block is refused");
        block.FreeNow();
        check.Expect(Freed(at) == 1, "the maker frees a block at once");
    }

    private static void FreedOnce(Checker check)
    {
        Kept<int> held = Lend(out byte* at);
        Collect();
        KeptBlock.FreeDead();
        check.Expect(Freed(at) == 0 && held[0] == 0x03020100, "a block somebody holds a part of stays");
        GC.KeepAlive(held);
        byte* gone = Drop();
        Collect();
        check.Expect(Freed(gone) == 0, "the collector frees nothing itself");
        int n = KeptBlock.FreeDead();
        check.Expect(n >= 1 && Freed(gone) == 1, $"the game frees what nobody holds, {n} blocks, this one {Freed(gone)} times");
        Collect();
        KeptBlock.FreeDead();
        check.Expect(Freed(gone) == 1, $"and once, not {Freed(gone)} times");
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static Kept<int> Lend(out byte* at) => Made(out at).Part<int>(0, 4);

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static byte* Drop()
    {
        Lend(out byte* at);
        return at;
    }

    /// <summary>64 bytes that count up from 0. They are not given back to the system, so no two of them have one address.</summary>
    private static KeptBlock Made(out byte* at)
    {
        at = (byte*)NativeMemory.AlignedAlloc(64, 16);
        for (int i = 0; i < 64; i++) at[i] = (byte)i;
        return new KeptBlock(at, 64, &Free);
    }

    private static void Free(byte* at, nuint bytes) => _freed.At.Add((nint)at);

    private static int Freed(byte* at)
    {
        int n = 0;
        foreach (nint one in _freed.At) if (one == (nint)at) n++;
        return n;
    }

    private static void Collect()
    {
        GC.Collect();
        GC.WaitForPendingFinalizers();
    }

    private static bool Throws<TE>(Func<int> act) where TE : Exception
    {
        try { act(); return false; }
        catch (TE) { return true; }
    }
}
