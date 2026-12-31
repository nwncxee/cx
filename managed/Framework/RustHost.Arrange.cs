using System;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>One backpack item of a sort (<c>cx_core::services::arrange::SortItem</c>): where it is and where it belongs, as
/// display rows counted through the pages. <see cref="Flags"/> go with the item into the next plan of the same sort.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSortItem
{
    /// <summary>The name as <see cref="RustHost.InvSortName"/> folds it.</summary>
    public ulong Name;
    public uint Oid, Base, NameHash;
    public int Stack, X, Y, W, H, ToX, ToY;
    public byte Kind, Flags;
    private byte _state, _p0, _p1, _p2, _p3, _p4;
}

/// <summary>A place the player locked, and the base item and name it is kept for. <see cref="Oid"/>: that item in this
/// session, 0 until a sort has met it.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustHome
{
    public int X, Y, W, H;
    public uint Base, NameHash, Oid;
}

/// <summary>A sort under way (<c>cx_core::services::arrange::SortRun</c>). <see cref="Far"/>: items the plan moves;
/// <see cref="Left"/>: those not in place yet; <see cref="Stuck"/>: those with no room where they belong.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSortRun
{
    /// <summary>0 none under way, 1 its pages are being read, <see cref="RustHost.InvSortRuns"/>.</summary>
    public byte Phase;
    public byte Halted, End;
    private byte _replans, _only, _pages, _homesOnly, _unread;
    private ulong _roles;
    public int Current, AtX, AtY, Sends, Budget, Far, Left, Stuck, Refused;
    private int _p0;
    private long _sentAtMs, _nextAtMs, _pageAtMs;
}

public static unsafe partial class RustHost
{
    /// <summary>The most items a sort takes, and places a player can lock: every cell of the backpack.</summary>
    internal const int InvSortMax = 360;
    /// <summary>A sort step's own requests beside <see cref="InvStepSend"/> and <see cref="InvStepDone"/>: the page in
    /// <c>y</c> has to be streamed; the items as they are now and a call of <see cref="InvSortPlan"/>.</summary>
    internal const byte InvStepPage = 6, InvStepPlan = 7;
    /// <summary><see cref="RustSortRun.Phase"/>: items are being moved.</summary>
    internal const byte InvSortRuns = 2;
    /// <summary><see cref="RustSortRun.End"/>.</summary>
    internal const byte InvSortDone = 0, InvSortNoRoom = 1, InvSortChanged = 2, InvSortSilent = 3, InvSortNoPage = 4, InvSortHalted = 5;
    /// <summary>What a page is for: 0 anything, else a bit for each of the <see cref="InvKinds"/> kinds, or left alone.</summary>
    internal const byte InvRoleLeave = 128;
    internal const int InvKinds = 5;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_inv_sort_name(byte* text, nuint len, uint* outHash);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_sort_kinds(uint* bases, nuint count, byte* kinds);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_sort_start(RustSortRun* run, int only, int pages, byte* roles, byte homesOnly);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_sort_halt(RustSortRun* run);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_inv_sort_plan(RustSortRun* run, RustSortItem* items, nuint count, RustHome* homes, nuint homeCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_sort_step(
        RustSortRun* run, RustSortItem* items, nuint count, RustInvRect* rects, nuint rectCount,
        int streamed, byte seen, byte answer, long nowMs, long paceMs, int* outMove);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_inv_homes_lock(RustHome* homes, nuint count, RustSortItem* items, nuint itemCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_inv_homes_toggle(RustHome* homes, nuint count, RustSortItem* item);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_inv_homes_unlock_at(RustHome* homes, nuint count, int x, int y);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_homes_meet(RustHome* homes, nuint count, RustSortItem* items, nuint itemCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_inv_homes_unlock(RustHome* homes, nuint count, int page);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_role_toggle(byte role, byte kind);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_inv_homes_encode(RustHome* homes, nuint count, byte* dst, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_inv_homes_decode(byte* text, nuint len, RustHome* homes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_inv_roles_encode(byte* roles, byte* dst, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_roles_decode(byte* text, nuint len, byte* roles);

    /// <summary>A name as a sort orders by it, and as a locked place knows its item again.</summary>
    internal static ulong InvSortName(string name, out uint hash)
    {
        byte[] text = Encoding.UTF8.GetBytes(name);
        uint h;
        ulong key;
        fixed (byte* t = text) key = cxrs_inv_sort_name(t, (nuint)text.Length, &h);
        hash = h;
        return key;
    }

    /// <summary>The kind of each base item, as <c>baseitems.2da</c> has it. Cold: asks the engine for each.</summary>
    internal static void InvSortKinds(ReadOnlySpan<uint> bases, Span<byte> kinds)
    {
        fixed (uint* b = bases)
        fixed (byte* k = kinds)
            cxrs_inv_sort_kinds(b, (nuint)Math.Min(bases.Length, kinds.Length), k);
    }

    /// <summary>Start a sort of page <paramref name="only"/>, or of the first <paramref name="pages"/> when it is negative;
    /// <paramref name="homesOnly"/>: put nothing but the locked places right.</summary>
    internal static void InvSortStart(ref RustSortRun run, int only, int pages, ReadOnlySpan<byte> roles, bool homesOnly)
    {
        fixed (RustSortRun* r = &run)
        fixed (byte* p = roles)
            cxrs_inv_sort_start(r, only, pages, p, homesOnly ? (byte)1 : (byte)0);
    }

    /// <summary>Send no further item; the run ends once the one in flight is answered.</summary>
    internal static void InvSortHalt(ref RustSortRun run)
    {
        fixed (RustSortRun* r = &run) cxrs_inv_sort_halt(r);
    }

    /// <summary>Work out where each item belongs; returns how many are elsewhere, 0 ending the run. A place whose item was
    /// renamed takes the new name.</summary>
    internal static int InvSortPlan(ref RustSortRun run, Span<RustSortItem> items, Span<RustHome> homes)
    {
        fixed (RustSortRun* r = &run)
        fixed (RustSortItem* i = items)
        fixed (RustHome* h = homes)
            return cxrs_inv_sort_plan(r, i, (nuint)items.Length, h, (nuint)homes.Length);
    }

    /// <summary>Advance a sort once a frame over the backpack as it is. <paramref name="streamed"/>: the page the server
    /// streams, negative while another is on its way; <paramref name="seen"/>: the pages, a bit each, whose contents are
    /// known.</summary>
    internal static byte InvSortStep(
        ref RustSortRun run, Span<RustSortItem> items, ReadOnlySpan<RustInvRect> now, int streamed, byte seen, byte answer,
        long nowMs, long paceMs, out int index, out int x, out int y)
    {
        int* move = stackalloc int[3];
        fixed (RustSortRun* r = &run)
        fixed (RustSortItem* i = items)
        fixed (RustInvRect* n = now)
        {
            byte act = cxrs_inv_sort_step(r, i, (nuint)items.Length, n, (nuint)now.Length, streamed, seen, answer, nowMs, paceMs, move);
            index = move[0]; x = move[1]; y = move[2];
            return act;
        }
    }

    /// <summary>What a page is for once the player ticks or unticks <paramref name="kind"/>.</summary>
    internal static byte InvRoleToggle(byte role, int kind) => cxrs_inv_role_toggle(role, (byte)kind);

    /// <summary>Lock <paramref name="items"/> to the places they are in, into <paramref name="homes"/> (room for
    /// <see cref="InvSortMax"/>); returns how many places there are then.</summary>
    internal static int InvHomesLock(Span<RustHome> homes, int count, Span<RustSortItem> items)
    {
        fixed (RustHome* h = homes)
        fixed (RustSortItem* i = items)
            return (int)cxrs_inv_homes_lock(h, (nuint)count, i, (nuint)items.Length);
    }

    /// <summary>Lock <paramref name="item"/> to the place it is in, or give that place up when it is locked there already.
    /// <paramref name="homes"/> has room for <see cref="InvSortMax"/>; returns how many there are then.</summary>
    internal static int InvHomesToggle(Span<RustHome> homes, int count, in RustSortItem item)
    {
        fixed (RustHome* h = homes)
        fixed (RustSortItem* i = &item)
            return (int)cxrs_inv_homes_toggle(h, (nuint)count, i);
    }

    /// <summary>Give up the place that covers the cell (<paramref name="x"/>, global <paramref name="y"/>); returns how many are
    /// left.</summary>
    internal static int InvHomesUnlockAt(Span<RustHome> homes, int x, int y)
    {
        fixed (RustHome* h = homes) return (int)cxrs_inv_homes_unlock_at(h, (nuint)homes.Length, x, y);
    }

    /// <summary>Know the items that are in their places by their ids from now on, so that each is still the one once it is
    /// renamed.</summary>
    internal static void InvHomesMeet(Span<RustHome> homes, Span<RustSortItem> items)
    {
        fixed (RustHome* h = homes)
        fixed (RustSortItem* i = items)
            cxrs_inv_homes_meet(h, (nuint)homes.Length, i, (nuint)items.Length);
    }

    /// <summary>Give up the places on page <paramref name="page"/>, or all when it is negative; returns how many are left.</summary>
    internal static int InvHomesUnlock(Span<RustHome> homes, int page)
    {
        fixed (RustHome* h = homes) return (int)cxrs_inv_homes_unlock(h, (nuint)homes.Length, page);
    }

    internal static string InvHomesText(ReadOnlySpan<RustHome> homes)
    {
        fixed (RustHome* h = homes)
        {
            byte[] text = new byte[(int)cxrs_inv_homes_encode(h, (nuint)homes.Length, null, 0)];
            fixed (byte* t = text) cxrs_inv_homes_encode(h, (nuint)homes.Length, t, (nuint)text.Length);
            return Encoding.UTF8.GetString(text);
        }
    }

    internal static int InvHomesRead(string text, Span<RustHome> homes)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(text);
        fixed (byte* t = bytes)
        fixed (RustHome* h = homes)
            return (int)cxrs_inv_homes_decode(t, (nuint)bytes.Length, h);
    }

    internal static string InvRolesText(ReadOnlySpan<byte> roles)
    {
        Span<byte> text = stackalloc byte[64];
        fixed (byte* r = roles)
        fixed (byte* t = text)
            return Encoding.UTF8.GetString(text[..(int)cxrs_inv_roles_encode(r, t, (nuint)text.Length)]);
    }

    internal static void InvRolesRead(string text, Span<byte> roles)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(text);
        fixed (byte* t = bytes)
        fixed (byte* r = roles)
            cxrs_inv_roles_decode(t, (nuint)bytes.Length, r);
    }
}
