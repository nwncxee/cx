using System;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>One item of a held or moving group (<c>cx_core::services::transfer::GroupItem</c>): its cell where it was picked
/// up and the one it goes to, both as display rows counted through the pages of their grid.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustGroupItem
{
    public const byte FlagBag = 1;
    /// <summary><see cref="State"/>: it lands; its place is taken; it hangs off the page; a bag, over a bag; the rest are
    /// the queue's.</summary>
    public const byte Lands = 0, Taken = 1, Outside = 2, BagInBag = 3, Moved = 5, Refused = 6, Silent = 7, NoRoom = 9;

    public uint Oid;
    public int X, Y, W, H, ToX, ToY;
    public byte Flags, State;
    private byte _p0, _p1;
}

/// <summary>How a group is held: the page it came from, and the page cell the pointer holds it by.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustGroupHold
{
    public int FromPage, FromCols, FromRows, GrabX, GrabY;
    public byte WholePage;
    private byte _p0, _p1, _p2;
}

/// <summary>The queue that moves a group, one move in flight. <see cref="Hop"/>: each item goes by way of the backpack.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustGroupRun
{
    /// <summary><see cref="Note"/> bits: it left the grid it came from; it is back there; it is in the one it goes to; the
    /// server never answered, so it may be in either.</summary>
    public const byte NoteLeft = 1, NoteBack = 2, NoteEntered = 4, NoteUnsure = 8;

    public byte Running, Hop, Leg, Halted;
    public int Current, Moved;
    /// <summary>What the last step learned of the item that was current before it.</summary>
    public byte Note;
    private byte _rested, _p0, _p1;
    public long SentAtMs, NextAtMs;
}

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustGridArg
{
    public RustInvRect* Rects;
    public nuint Count;
    public int Cols, Rows, Pages;
    public byte Seen, IsBag;
    private byte _p0, _p1;
}

/// <summary>A grid as the group moves see it. <see cref="Seen"/> is false for a closed bag, whose items are the ones it held
/// when last open.</summary>
internal readonly ref struct GroupGrid
{
    public readonly ReadOnlySpan<RustInvRect> Rects;
    public readonly int Cols, Rows, Pages;
    public readonly bool Seen, IsBag;

    public GroupGrid(ReadOnlySpan<RustInvRect> rects, int cols, int rows, int pages, bool seen, bool isBag)
    {
        Rects = rects; Cols = cols; Rows = rows; Pages = pages; Seen = seen; IsBag = isBag;
    }
}

public static unsafe partial class RustHost
{
    /// <summary>The most items a group holds (<c>GROUP_MAX</c>).</summary>
    internal const int InvGroupMax = 64;
    /// <summary>What a queue step asks for, 0 for nothing: an item sent to its place; the end; the end, the server not answering; an
    /// item put anywhere in the backpack; an item put back where it was in its bag.</summary>
    internal const byte InvStepSend = 1, InvStepDone = 2, InvStepStopped = 3, InvStepLift = 4, InvStepBack = 5;
    /// <summary>The server's answer to the move in flight.</summary>
    internal const byte InvAnswerNone = 0, InvAnswerMoved = 1, InvAnswerRefused = 2;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_inv_group_place(
        RustGroupItem* items, nuint count, RustGroupHold* hold, int overX, int overY, RustGridArg* dest, int page, byte same);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_group_start(RustGroupRun* run, byte hop);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_group_halt(RustGroupRun* run, RustGroupItem* items, nuint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_group_step(
        RustGroupRun* run, RustGroupItem* items, nuint count, RustGridArg* src, RustGridArg* dst,
        byte same, byte answer, long nowMs, long paceMs, int* outIndex);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_move_watch(uint oid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_move_answer();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_inv_move_pace_ms(long askedMs);

    private static RustGridArg Arg(in GroupGrid g, RustInvRect* rects) => new()
    {
        Rects = rects, Count = (nuint)g.Rects.Length, Cols = g.Cols, Rows = g.Rows, Pages = g.Pages,
        Seen = g.Seen ? (byte)1 : (byte)0, IsBag = g.IsBag ? (byte)1 : (byte)0,
    };

    /// <summary>Work out where each held item lands on page <paramref name="page"/> of <paramref name="dest"/>, into its
    /// <c>ToX</c> / <c>ToY</c> / <c>State</c>; returns how many land. <paramref name="overX"/> is negative when the drop names
    /// no cell; <paramref name="same"/> when the group stays in its grid.</summary>
    internal static int InvGroupPlace(Span<RustGroupItem> items, in RustGroupHold hold, int overX, int overY, in GroupGrid dest, int page, bool same)
    {
        fixed (RustGroupItem* ip = items)
        fixed (RustGroupHold* hp = &hold)
        fixed (RustInvRect* rp = dest.Rects)
        {
            RustGridArg d = Arg(dest, rp);
            return cxrs_inv_group_place(ip, (nuint)items.Length, hp, overX, overY, &d, page, same ? (byte)1 : (byte)0);
        }
    }

    /// <summary><paramref name="hop"/>: from a bag into a placeable, which the server only lets pass by way of the backpack.</summary>
    internal static void InvGroupStart(ref RustGroupRun run, bool hop)
    {
        fixed (RustGroupRun* rp = &run) cxrs_inv_group_start(rp, hop ? (byte)1 : (byte)0);
    }

    /// <summary>Send no further item; the steps go on until the current one is where it belongs.</summary>
    internal static void InvGroupHalt(ref RustGroupRun run, Span<RustGroupItem> items)
    {
        fixed (RustGroupRun* rp = &run)
        fixed (RustGroupItem* ip = items)
            cxrs_inv_group_halt(rp, ip, (nuint)items.Length);
    }

    /// <summary>Advance the queue once a frame; the answer says what to do with item <paramref name="index"/>.</summary>
    internal static byte InvGroupStep(
        ref RustGroupRun run, Span<RustGroupItem> items, in GroupGrid src, in GroupGrid dst, bool same, byte answer,
        long nowMs, long paceMs, out int index)
    {
        int i = -1;
        fixed (RustGroupRun* rp = &run)
        fixed (RustGroupItem* ip = items)
        fixed (RustInvRect* sp = src.Rects)
        fixed (RustInvRect* dp = dst.Rects)
        {
            RustGridArg s = Arg(src, sp), d = Arg(dst, dp);
            byte act = cxrs_inv_group_step(rp, ip, (nuint)items.Length, &s, &d, same ? (byte)1 : (byte)0, answer, nowMs, paceMs, &i);
            index = i;
            return act;
        }
    }

    /// <summary>Listen for the server's answer to a move of <paramref name="oid"/>, before it is sent.</summary>
    internal static void InvMoveWatch(uint oid) => cxrs_inv_move_watch(oid);
    internal static byte InvMoveAnswer() => cxrs_inv_move_answer();
    /// <summary>The least time between two moves when <paramref name="askedMs"/> is asked for: half a second or more against a
    /// remote server, none in single player.</summary>
    internal static long InvMovePaceMs(long askedMs) => cxrs_inv_move_pace_ms(askedMs);
}
