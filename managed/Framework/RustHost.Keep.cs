using System;
using System.Diagnostics.CodeAnalysis;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>What a locked place remembers of its item (<c>cx_core::services::keep::Ghost</c>): enough to draw it and to know
/// it again. <see cref="CX.Services.Radial.RadialIcons"/> fills in the icon and draws it.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustGhost
{
    /// <summary>The layers an icon can have, the colours of a tinted one, and the bytes of a texture's name and of the item's.</summary>
    internal const int Layers = 6, Dyes = 10, ResLen = 16, NameLen = 80;

    /// <summary>0 until the item was seen in the place.</summary>
    public ulong Print;
    private long _sinceMs;
    public int X, Y;
    private uint _base, _nameHash;
    private byte _tries, _looks, _pages, _due;
    /// <summary>The icon's <see cref="CX.Services.Radial.IconKind"/>, its layers, and the colours each has.</summary>
    public byte Kind, LayerCount, DyeCount, NameCount;
    public fixed byte Res[Layers * ResLen];
    /// <summary>Each colour as its row in the master palette.</summary>
    public fixed ushort Dye[Layers * Dyes];
    public fixed byte Name[NameLen];

    /// <summary>The names of the layers' textures, <see cref="ResLen"/> bytes each.</summary>
    [UnscopedRef]
    public ReadOnlySpan<byte> ResNames => MemoryMarshal.CreateReadOnlySpan(ref Res[0], Layers * ResLen);

    /// <summary>The name as it is shown, cut to what fits.</summary>
    public string NameText
    {
        readonly get { fixed (byte* n = Name) return Encoding.UTF8.GetString(n, Math.Min((int)NameCount, NameLen)); }
        set
        {
            fixed (byte* n = Name)
            {
                var to = new Span<byte>(n, NameLen);
                to.Clear();
                Encoding.UTF8.GetEncoder().Convert(value, to, flush: false, out _, out int used, out _);
                NameCount = (byte)used;
            }
        }
    }
}

/// <summary>The backpack as <see cref="RustHost.InvKeepStep"/> looks at it (<c>cx_ffi::services::keep::KeepView</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustKeepView
{
    internal RustInvRect* Rects;
    internal uint* Worn;
    public long NowMs, PaceMs;
    internal uint RectCount, WornCount;
    /// <summary>The page the server streams, negative while another is on its way.</summary>
    public int Pages, Streamed;
    /// <summary>The pages, a bit each, whose items are known, and are what the server sent last.</summary>
    public byte Known, Fresh, Busy, Answer;
    private uint _p0;
}

/// <summary>What the locked places remember, and the item on its way back to one (<c>cx_core::services::keep::Keep</c>).</summary>
internal sealed unsafe class RustKeep
{
    internal readonly IntPtr Handle = RustHost.InvKeepNew();

    ~RustKeep() => RustHost.InvKeepFree(Handle);
}

public static unsafe partial class RustHost
{
    /// <summary>A step's own requests beside <see cref="InvStepSend"/>, <see cref="InvStepPage"/> and <see cref="InvStepDone"/>:
    /// that item's looks are wanted (<see cref="InvKeepPrint"/>); its place has had it back too often and pauses.</summary>
    internal const byte InvKeepAskPrint = 16, InvKeepPaused = 17;
    /// <summary><see cref="InvKeepInit"/>: sales of locked items are stopped, and gained items are heard of.</summary>
    internal const byte InvKeepSales = 1, InvKeepGains = 2;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_keep_init(nint hooks, nint frames, nuint refusesSale, nuint itemGained);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_trading();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_trading_forget();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_item_facts(uint oid, uint* baseItem, ulong* props);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_kept(RustHome* homes, nuint count, byte* here, uint oid, uint baseItem, uint nameHash);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr cxrs_inv_keep_new();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_keep_free(IntPtr keep);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_keep_forget(IntPtr keep);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_keep_load(IntPtr keep, byte* text, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_inv_keep_save(IntPtr keep, byte* dst, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_keep_align(IntPtr keep, RustHome* homes, nuint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern RustGhost* cxrs_inv_keep_ghost(IntPtr keep, nuint index);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_keep_see(IntPtr keep, nuint index, RustGhost* look, uint baseItem, ulong props);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_keep_print(IntPtr keep, uint oid, RustGhost* look, uint baseItem, ulong props);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_keep_named(IntPtr keep, uint oid, long nowMs, long quietMs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_keep_note(IntPtr keep, RustInvRect* rects, nuint count, byte met, long nowMs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_keep_announce(IntPtr keep, uint nameHash, long nowMs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_inv_keep_moving(IntPtr keep);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_keep_step(IntPtr keep, RustHome* homes, nuint count, RustKeepView* view, int* outMove);

    /// <summary>Install the two hooks: <paramref name="refusesSale"/> (<c>byte(uint oid)</c>) is asked before any sale leaves the
    /// client, <paramref name="itemGained"/> (<c>void(byte* name, nuint len)</c>) hears the name of each item the server says
    /// the player acquired. Returns which are in.</summary>
    internal static byte InvKeepInit(HookService hooks, nuint refusesSale, nuint itemGained)
        => cxrs_inv_keep_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, refusesSale, itemGained);

    /// <summary>A trade with another player is open.</summary>
    internal static bool InvTrading() => cxrs_inv_trading() != 0;

    /// <summary>The module was left, and a trade with it.</summary>
    internal static void InvTradingForget() => cxrs_inv_trading_forget();

    /// <summary>The base item of <paramref name="oid"/> and one number for its properties; false when it is no item.</summary>
    internal static bool InvItemFacts(uint oid, out uint baseItem, out ulong props)
    {
        uint b = 0;
        ulong p = 0;
        bool ok = cxrs_inv_item_facts(oid, &b, &p) != 0;
        baseItem = b; props = p;
        return ok;
    }

    /// <summary>Whether the item is one the player locked: by its id, or as one of the type and name of a place whose own item is
    /// not with the player (<paramref name="here"/>, one for each place).</summary>
    internal static bool InvKept(ReadOnlySpan<RustHome> homes, ReadOnlySpan<byte> here, uint oid, uint baseItem, uint nameHash)
    {
        fixed (RustHome* h = homes)
        fixed (byte* at = here)
            return cxrs_inv_kept(h, (nuint)homes.Length, at, oid, baseItem, nameHash) != 0;
    }

    internal static IntPtr InvKeepNew() => cxrs_inv_keep_new();
    internal static void InvKeepFree(IntPtr keep) => cxrs_inv_keep_free(keep);

    /// <summary>Every item goes by another id from now on, and none is known; what the places remember stays.</summary>
    internal static void InvKeepForget(RustKeep keep) => cxrs_inv_keep_forget(keep.Handle);

    internal static void InvKeepRead(RustKeep keep, string text)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(text);
        fixed (byte* t = bytes) cxrs_inv_keep_load(keep.Handle, t, (nuint)bytes.Length);
    }

    internal static string InvKeepText(RustKeep keep)
    {
        byte[] text = new byte[(int)cxrs_inv_keep_save(keep.Handle, null, 0)];
        fixed (byte* t = text) cxrs_inv_keep_save(keep.Handle, t, (nuint)text.Length);
        return Encoding.UTF8.GetString(text);
    }

    /// <summary>One ghost for each place, in their order; false when they were like that already.</summary>
    internal static bool InvKeepAlign(RustKeep keep, ReadOnlySpan<RustHome> homes)
    {
        fixed (RustHome* h = homes) return cxrs_inv_keep_align(keep.Handle, h, (nuint)homes.Length) != 0;
    }

    /// <summary>What place <paramref name="index"/> remembers, null for none. Good until the next call that changes it.</summary>
    internal static RustGhost* InvKeepGhost(RustKeep keep, int index) => cxrs_inv_keep_ghost(keep.Handle, (nuint)index);

    /// <summary>An item that looks like <paramref name="look"/> is in place <paramref name="index"/>; false when it looked like
    /// that before.</summary>
    internal static bool InvKeepSee(RustKeep keep, int index, in RustGhost look, uint baseItem, ulong props)
    {
        fixed (RustGhost* l = &look) return cxrs_inv_keep_see(keep.Handle, (nuint)index, l, baseItem, props) != 0;
    }

    /// <summary>The answer to <see cref="InvKeepAskPrint"/>.</summary>
    internal static void InvKeepPrint(RustKeep keep, uint oid, in RustGhost look, uint baseItem, ulong props)
    {
        fixed (RustGhost* l = &look) cxrs_inv_keep_print(keep.Handle, oid, l, baseItem, props);
    }

    /// <summary>A request of the player's put <paramref name="oid"/> into a cell of their choice, so it is left there. With
    /// <paramref name="quietMs"/>, items that are new in that time are theirs too.</summary>
    internal static void InvKeepNamed(RustKeep keep, uint oid, long nowMs, long quietMs) => cxrs_inv_keep_named(keep.Handle, oid, nowMs, quietMs);

    /// <summary>The backpack as it is, one on its way at row -1; <paramref name="met"/>: the pages, a bit each, whose items were
    /// known before.</summary>
    internal static void InvKeepNote(RustKeep keep, ReadOnlySpan<RustInvRect> items, byte met, long nowMs)
    {
        fixed (RustInvRect* r = items) cxrs_inv_keep_note(keep.Handle, r, (nuint)items.Length, met, nowMs);
    }

    /// <summary>The server said the player acquired an item of this name (<see cref="InvSortName"/>'s hash).</summary>
    internal static void InvKeepAnnounce(RustKeep keep, uint nameHash, long nowMs) => cxrs_inv_keep_announce(keep.Handle, nameHash, nowMs);

    /// <summary>The item on its way back to its place, 0 for none.</summary>
    internal static uint InvKeepMoving(RustKeep keep) => cxrs_inv_keep_moving(keep.Handle);

    /// <summary>Once a frame: what to do next about gained items and the places that wait for them.</summary>
    internal static byte InvKeepStep(
        RustKeep keep, Span<RustHome> homes, ReadOnlySpan<RustInvRect> items, ReadOnlySpan<uint> worn, RustKeepView view,
        out uint oid, out int x, out int y)
    {
        int* move = stackalloc int[3];
        fixed (RustHome* h = homes)
        fixed (RustInvRect* r = items)
        fixed (uint* w = worn)
        {
            view.Rects = r; view.RectCount = (uint)items.Length;
            view.Worn = w; view.WornCount = (uint)worn.Length;
            byte act = cxrs_inv_keep_step(keep.Handle, h, (nuint)homes.Length, &view, move);
            oid = (uint)move[0]; x = move[1]; y = move[2];
            return act;
        }
    }
}
