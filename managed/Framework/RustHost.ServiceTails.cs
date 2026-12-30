using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustP14ByteBuf
{
    public byte* Ptr;
    public nuint Len;
    public nuint Cap;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustHeldModelState
{
    public int GraceMs;
    public byte Kind;
    public byte Pending;
    public byte Carried;
    public byte Enabled;
    public uint Oid;
    public int Epoch;
    public int PickStamp;
    private int _pad0;
    public long Drawn;
    public long DrawnAt;
    public long PickAt;
    public long ConfirmMs;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustVfxRow
{
    public ulong Transform;
    public ushort Row;
    public byte Part;
    private byte _p0, _p1, _p2, _p3, _p4;
}

[InlineArray(19)]
internal struct RustLookModels19
{
    private ushort _e0;
}

[InlineArray(6)]
internal struct RustLookColors6
{
    private byte _e0;
}

[InlineArray(114)]
internal struct RustLookPartColors114
{
    private byte _e0;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustLookData
{
    public uint BaseItem;
    public byte Gender;
    public byte VisualEffect;
    public RustLookModels19 Models;
    public RustLookColors6 Colors;
    public RustLookPartColors114 PartColors;

    internal void CopyArraysTo(Span<ushort> models, Span<byte> colors, Span<byte> partColors)
    {
        ((ReadOnlySpan<ushort>)Models).CopyTo(models);
        ((ReadOnlySpan<byte>)Colors).CopyTo(colors);
        ((ReadOnlySpan<byte>)PartColors).CopyTo(partColors);
    }
}

public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_p14_buf_free(byte* ptr, nuint len, nuint cap);

    private static byte[] TakeP14Bytes(RustP14ByteBuf buf)
    {
        try
        {
            if (buf.Ptr == null || buf.Len == 0) return [];
            var dst = new byte[(int)buf.Len];
            new ReadOnlySpan<byte>(buf.Ptr, (int)buf.Len).CopyTo(dst);
            return dst;
        }
        finally
        {
            cxrs_p14_buf_free(buf.Ptr, buf.Len, buf.Cap);
        }
    }

    private static string TakeP14String(RustP14ByteBuf buf)
    {
        try
        {
            if (buf.Ptr == null || buf.Len == 0) return "";
            return Encoding.UTF8.GetString(buf.Ptr, (int)buf.Len);
        }
        finally
        {
            cxrs_p14_buf_free(buf.Ptr, buf.Len, buf.Cap);
        }
    }

    internal static string DecodeUtf8(byte* ptr, nuint len)
        => ptr == null || len == 0 ? "" : Encoding.UTF8.GetString(ptr, (int)len);

    // ---- 1. KiwiOptimizeHook ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_nui_kiwi_optimize_add(nint hooks, nint frames, nint thunk);

    internal static nint NuiKiwiOptimizeAdd(HookService hooks, nint thunk)
        => cxrs_nui_kiwi_optimize_add(hooks.RustHandle, FrameRegistry.Global.RustHandle, thunk);

    // ---- 2. NuiItemIcons ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_item_icons_init(nint hooks, nint frames, nuint prepareCb, nuint modelLoadedCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_item_icons_set_pending(byte* refPtr, nuint refLen, byte* b64Ptr, nuint b64Len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_item_icons_parse_look(byte* ptr, nuint len, RustLookData* outLook);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_nui_item_icons_stand_in(byte* ptr, nuint len, byte* outPtr, nuint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_item_icons_blend(uint* src, uint* dst, nuint n);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_nui_item_icons_emit_tga(
        uint* canvas, nuint canvasLen, nuint w, nuint h, nuint cw, nuint ch, byte* outPtr, nuint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_nui_item_icons_fnv1a(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_nui_item_icons_model_ref_hash(uint tgaHash, ushort* keyU16, nuint keyLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_nui_item_icons_plt_texel(
        uint* pal, nuint rows, ushort* scheme, nuint first, nuint count, byte index, byte layer);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_item_icons_decode_plt_layer(
        uint* pal, nuint rows, ushort* scheme, nuint first, nuint count, byte* px, uint* dst, nuint n);

    internal static bool NuiItemIconsInit(HookService hooks, nuint prepareCb, nuint modelLoadedCb)
        => cxrs_nui_item_icons_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, prepareCb, modelLoadedCb) != 0;

    internal static void NuiItemIconsSetPending(byte* refPtr, int refLen, byte[]? b64, int b64Len)
    {
        if (b64 == null || b64Len <= 0)
        {
            cxrs_nui_item_icons_set_pending(refPtr, (nuint)Math.Max(0, refLen), null, 0);
            return;
        }
        fixed (byte* bp = b64)
            cxrs_nui_item_icons_set_pending(refPtr, (nuint)Math.Max(0, refLen), bp, (nuint)b64Len);
    }

    internal static bool NuiItemIconsParseLook(ReadOnlySpan<byte> text, out RustLookData look)
    {
        RustLookData tmp = default;
        fixed (byte* p = text)
        {
            byte ok = cxrs_nui_item_icons_parse_look(p, (nuint)text.Length, &tmp);
            look = tmp;
            return ok != 0;
        }
    }

    internal static bool NuiItemIconsStandIn(string? cell, out string resref)
    {
        resref = "";
        if (string.IsNullOrEmpty(cell)) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(cell);
        byte* outBuf = stackalloc byte[16];
        fixed (byte* p = bytes)
        {
            nuint n = cxrs_nui_item_icons_stand_in(p, (nuint)bytes.Length, outBuf, 16);
            if (n == 0) return false;
            resref = Encoding.ASCII.GetString(outBuf, (int)n);
            return true;
        }
    }

    internal static void NuiItemIconsBlend(uint[] src, uint[] dst, int n)
    {
        if (n <= 0 || n > src.Length || n > dst.Length || ReferenceEquals(src, dst)) return;
        fixed (uint* sp = src)
        fixed (uint* dp = dst)
            cxrs_nui_item_icons_blend(sp, dp, (nuint)n);
    }

    internal static int NuiItemIconsEmitTga(uint[] canvas, int w, int h, int cw, int ch, byte[] dst)
    {
        if (w <= 0 || h <= 0 || cw <= 0 || ch <= 0) return 0;
        fixed (uint* cp = canvas)
        fixed (byte* dp = dst)
            return (int)cxrs_nui_item_icons_emit_tga(
                cp, (nuint)canvas.Length, (nuint)w, (nuint)h, (nuint)cw, (nuint)ch, dp, (nuint)dst.Length);
    }

    internal static uint NuiItemIconsFnv1a(ReadOnlySpan<byte> bytes)
    {
        fixed (byte* p = bytes)
            return cxrs_nui_item_icons_fnv1a(p, (nuint)bytes.Length);
    }

    internal static uint NuiItemIconsModelRefHash(uint tgaHash, string key)
    {
        fixed (char* cp = key)
            return cxrs_nui_item_icons_model_ref_hash(tgaHash, (ushort*)cp, (nuint)key.Length);
    }

    internal static uint NuiItemIconsPltTexel(
        uint* pal, int rows, ushort* scheme, int first, int count, byte index, byte layer)
    {
        if (pal == null || scheme == null || rows <= 0 || first < 0 || count <= 0) return 0;
        return cxrs_nui_item_icons_plt_texel(pal, (nuint)rows, scheme, (nuint)first, (nuint)count, index, layer);
    }

    internal static void NuiItemIconsDecodePltLayer(
        uint* pal, int rows, ushort* scheme, int first, int count, byte* px, uint[] dst, int n)
    {
        if (n <= 0 || n > dst.Length) return;
        if (pal == null || scheme == null || px == null || rows <= 0 || first < 0 || count <= 0)
        {
            Array.Clear(dst, 0, n);
            return;
        }
        fixed (uint* dp = dst)
            cxrs_nui_item_icons_decode_plt_layer(
                pal, (nuint)rows, scheme, (nuint)first, (nuint)count, px, dp, (nuint)n);
    }

    // ---- 3. NuiModelVfx ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_vfx_sound_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_vfx_set_mute(byte mute);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_vfx_is_all(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_vfx_part_of_node(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_vfx_plan(RustVfxRow* worn, nuint wornCount, RustVfxRow* seen, nuint seenCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_nui_vfx_parse(byte* ptr, nuint len, RustVfxRow* outRows, nuint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_vfx_problem(
        byte* ptr, nuint len, int tableRows, RustP14ByteBuf* outPart, RustP14ByteBuf* outWhy);

    internal static bool NuiVfxSoundInit(HookService hooks)
        => cxrs_nui_vfx_sound_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;

    internal static void NuiVfxSetMute(bool mute) => cxrs_nui_vfx_set_mute(mute ? (byte)1 : (byte)0);

    internal static bool NuiVfxIsAll(string value)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(value);
        fixed (byte* p = bytes)
            return cxrs_nui_vfx_is_all(p, (nuint)bytes.Length) != 0;
    }

    internal static byte NuiVfxPartOfNode(ReadOnlySpan<byte> name)
    {
        fixed (byte* p = name)
            return cxrs_nui_vfx_part_of_node(p, (nuint)name.Length);
    }

    internal static byte NuiVfxPlan(ReadOnlySpan<RustVfxRow> worn, ReadOnlySpan<RustVfxRow> seen)
    {
        fixed (RustVfxRow* wp = worn)
        fixed (RustVfxRow* sp = seen)
            return cxrs_nui_vfx_plan(wp, (nuint)worn.Length, sp, (nuint)seen.Length);
    }

    internal static int NuiVfxParse(string value, Span<RustVfxRow> into)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(value);
        fixed (byte* bp = bytes)
        fixed (RustVfxRow* op = into)
            return (int)cxrs_nui_vfx_parse(bp, (nuint)bytes.Length, op, (nuint)into.Length);
    }

    internal static bool NuiVfxProblem(string value, int tableRows, out string part, out string why)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(value);
        RustP14ByteBuf pb = default, wb = default;
        byte bad;
        fixed (byte* p = bytes)
            bad = cxrs_nui_vfx_problem(p, (nuint)bytes.Length, tableRows, &pb, &wb);
        bool wbTaken = false;
        try
        {
            part = TakeP14String(pb);
            wbTaken = true;
            why = TakeP14String(wb);
            return bad != 0;
        }
        finally
        {
            if (!wbTaken)
                cxrs_p14_buf_free(wb.Ptr, wb.Len, wb.Cap);
        }
    }

    // ---- 4. HeldImageModel + HeldPicks ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_held_model_init(RustHeldModelState* st);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_held_model_stale(RustHeldModelState* st, int epoch, byte enabled);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_held_model_why_other(byte* ptr, nuint len, byte* outPtr, nuint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_held_model_update(
        RustHeldModelState* st, int epoch, byte enabled, byte hasValue,
        byte* curPtr, nuint curLen, byte* valPtr, nuint valLen,
        long drawn, byte counting, long nowMs, int stamp);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_held_model_pick(
        RustHeldModelState* st, byte* curPtr, nuint curLen, byte* imgPtr, nuint imgLen,
        long nowMs, int confirmMs, int stamp, long drawn);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_held_model_carry(
        RustHeldModelState* st, byte* curPtr, nuint curLen, byte* imgPtr, nuint imgLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_held_model_release(RustHeldModelState* st);

    internal static void HeldModelInit(ref RustHeldModelState st)
    {
        fixed (RustHeldModelState* p = &st)
            cxrs_held_model_init(p);
    }

    internal static bool HeldModelStale(in RustHeldModelState st, int epoch, bool enabled)
    {
        fixed (RustHeldModelState* p = &st)
            return cxrs_held_model_stale(p, epoch, enabled ? (byte)1 : (byte)0) != 0;
    }

    internal static string HeldModelWhyOther(string value)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(value);
        byte* dst = stackalloc byte[128];
        fixed (byte* p = bytes)
        {
            nuint n = cxrs_held_model_why_other(p, (nuint)bytes.Length, dst, 128);
            int take = (int)Math.Min(n, 128);
            return Encoding.UTF8.GetString(dst, take);
        }
    }

    internal static bool HeldModelUpdate(
        ref RustHeldModelState st, int epoch, bool enabled, string curName, string? value,
        long drawn, bool counting, long nowMs, int stamp)
    {
        if (value == null)
        {
            fixed (RustHeldModelState* sp = &st)
                return cxrs_held_model_update(
                    sp, epoch, enabled ? (byte)1 : (byte)0, 0,
                    null, 0, null, 0,
                    drawn, counting ? (byte)1 : (byte)0, nowMs, stamp) != 0;
        }
        int maxCur = Encoding.UTF8.GetMaxByteCount(curName.Length);
        Span<byte> curBuf = maxCur <= 256 ? stackalloc byte[256] : new byte[maxCur];
        int curLen = Encoding.UTF8.GetBytes(curName, curBuf);

        int maxVal = Encoding.UTF8.GetMaxByteCount(value.Length);
        Span<byte> valBuf = maxVal <= 256 ? stackalloc byte[256] : new byte[maxVal];
        int valLen = Encoding.UTF8.GetBytes(value, valBuf);

        fixed (RustHeldModelState* sp = &st)
        fixed (byte* cp = curBuf)
        fixed (byte* vp = valBuf)
            return cxrs_held_model_update(
                sp, epoch, enabled ? (byte)1 : (byte)0, 1,
                cp, (nuint)curLen, vp, (nuint)valLen,
                drawn, counting ? (byte)1 : (byte)0, nowMs, stamp) != 0;
    }

    internal static bool HeldModelPick(
        ref RustHeldModelState st, string curName, string image, long nowMs, int confirmMs, int stamp, long drawn)
    {
        byte[] curB = Encoding.UTF8.GetBytes(curName);
        byte[] imgB = Encoding.UTF8.GetBytes(image);
        fixed (RustHeldModelState* sp = &st)
        fixed (byte* cp = curB)
        fixed (byte* ip = imgB)
            return cxrs_held_model_pick(sp, cp, (nuint)curB.Length, ip, (nuint)imgB.Length, nowMs, confirmMs, stamp, drawn) != 0;
    }

    internal static bool HeldModelCarry(ref RustHeldModelState st, string curName, string image)
    {
        byte[] curB = Encoding.UTF8.GetBytes(curName);
        byte[] imgB = Encoding.UTF8.GetBytes(image);
        fixed (RustHeldModelState* sp = &st)
        fixed (byte* cp = curB)
        fixed (byte* ip = imgB)
            return cxrs_held_model_carry(sp, cp, (nuint)curB.Length, ip, (nuint)imgB.Length) != 0;
    }

    internal static bool HeldModelRelease(ref RustHeldModelState st)
    {
        fixed (RustHeldModelState* sp = &st)
            return cxrs_held_model_release(sp) != 0;
    }

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_held_picks_count();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_held_picks_set(byte* keyPtr, nuint keyLen, byte* valPtr, nuint valLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_held_picks_release(byte* famPtr, nuint famLen, byte* pfxPtr, nuint pfxLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_held_picks_find(byte* winPtr, nuint winLen, byte* idPtr, nuint idLen, byte* outPtr, nuint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_held_picks_reset();

    internal static int HeldPicksCount() => cxrs_held_picks_count();

    internal static byte HeldPicksSet(string key, string value)
    {
        byte[] kb = Encoding.UTF8.GetBytes(key);
        byte[] vb = Encoding.UTF8.GetBytes(value);
        fixed (byte* kp = kb)
        fixed (byte* vp = vb)
            return cxrs_held_picks_set(kp, (nuint)kb.Length, vp, (nuint)vb.Length);
    }

    internal static void HeldPicksRelease(string family, string prefix)
    {
        byte[] fb = Encoding.UTF8.GetBytes(family);
        byte[] pb = Encoding.UTF8.GetBytes(prefix);
        fixed (byte* fp = fb)
        fixed (byte* pp = pb)
            cxrs_held_picks_release(fp, (nuint)fb.Length, pp, (nuint)pb.Length);
    }

    /// <summary>The pick image for the element <paramref name="id"/> of <paramref name="window"/> (empty when unknown), or null.</summary>
    internal static string? HeldPicksFind(ReadOnlySpan<char> window, ReadOnlySpan<char> id)
    {
        if (id.IsEmpty) return null;
        int maxId = Encoding.UTF8.GetMaxByteCount(id.Length);
        Span<byte> idBuf = maxId <= 256 ? stackalloc byte[256] : new byte[maxId];
        int idLen = Encoding.UTF8.GetBytes(id, idBuf);
        int maxWin = Encoding.UTF8.GetMaxByteCount(window.Length);
        Span<byte> winBuf = maxWin <= 256 ? stackalloc byte[256] : new byte[maxWin];
        int winLen = Encoding.UTF8.GetBytes(window, winBuf);
        Span<byte> outBuf = stackalloc byte[256];
        fixed (byte* wp = winBuf)
        fixed (byte* ip = idBuf)
        fixed (byte* op = outBuf)
        {
            int n = cxrs_held_picks_find(wp, (nuint)winLen, ip, (nuint)idLen, op, (nuint)outBuf.Length);
            if (n < 0) return null;
            if (n <= outBuf.Length) return Encoding.UTF8.GetString(outBuf[..n]);
            byte[] big = new byte[n];
            fixed (byte* bp = big)
            {
                int n2 = cxrs_held_picks_find(wp, (nuint)winLen, ip, (nuint)idLen, bp, (nuint)big.Length);
                return n2 < 0 ? null : Encoding.UTF8.GetString(big, 0, Math.Min(n2, big.Length));
            }
        }
    }

    internal static void HeldPicksReset() => cxrs_held_picks_reset();

    // ---- Fetched cards ----

    /// <summary>The slots of the fetched cards' pool (<c>cx_core::nui::card_fetch::MAX_FETCHED</c>).</summary>
    internal const int CardFetchSlots = 256;

    /// <summary>What <see cref="CardsFetch"/> answers: an ordinary card line, a stand-in to fetch for, or a <c>fetch</c> that is wrong.</summary>
    internal const byte FetchNo = 0, FetchYes = 1, FetchBad = 2;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_card_fetch_ask(
        byte* winPtr, nuint winLen, byte* idPtr, nuint idLen, int row, byte* imgPtr, nuint imgLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_card_fetch_answers(byte* keyPtr, nuint keyLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_card_fetch_covers(byte* standPtr, nuint standLen, byte* keyPtr, nuint keyLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_card_fetch_put(byte* keyPtr, nuint keyLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_card_fetch_find(byte* keyPtr, nuint keyLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_card_fetch_evict(byte* keepPtr, nuint keepLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_card_fetch_drop(byte* keyPtr, nuint keyLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_card_fetch_release(
        byte* famPtr, nuint famLen, byte* keyPtr, nuint keyLen, byte* heldPtr, nuint heldLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_cards_fetch(byte* jsonPtr, nuint jsonLen);

    /// <summary>True the first time the element is asked for, until it is forgotten. <paramref name="image"/> is the card key of the image it drew.</summary>
    internal static bool CardFetchAsk(ReadOnlySpan<byte> window, ReadOnlySpan<byte> id, int row, ReadOnlySpan<byte> image)
    {
        fixed (byte* w = window)
        fixed (byte* i = id)
        fixed (byte* m = image)
            return cxrs_card_fetch_ask(w, (nuint)window.Length, i, (nuint)id.Length, row, m, (nuint)image.Length) != 0;
    }

    /// <summary>True when a card line for <paramref name="key"/> belongs in the pool: it answers an element asked for.</summary>
    internal static bool CardFetchAnswers(string key)
    {
        byte[] kb = Encoding.UTF8.GetBytes(key);
        fixed (byte* k = kb) return cxrs_card_fetch_answers(k, (nuint)kb.Length) != 0;
    }

    /// <summary>True when the stand-in under <paramref name="stand"/> stands in for the card of <paramref name="key"/>.</summary>
    internal static bool CardFetchCovers(string stand, string key)
    {
        byte[] sb = Encoding.UTF8.GetBytes(stand);
        byte[] kb = Encoding.UTF8.GetBytes(key);
        fixed (byte* s = sb)
        fixed (byte* k = kb)
            return cxrs_card_fetch_covers(s, (nuint)sb.Length, k, (nuint)kb.Length) != 0;
    }

    /// <summary>The slot to file the card of <paramref name="key"/> under, or -1 when there is none.</summary>
    internal static int CardFetchPut(string key)
    {
        byte[] kb = Encoding.UTF8.GetBytes(key);
        fixed (byte* k = kb) return cxrs_card_fetch_put(k, (nuint)kb.Length);
    }

    /// <summary>The slot of the card fetched for <paramref name="key"/>, or -1; counts as a use of it. Allocation-free.</summary>
    internal static int CardFetchFind(ReadOnlySpan<char> key)
    {
        Span<byte> buf = stackalloc byte[512];
        if (!Encoding.UTF8.TryGetBytes(key, buf, out int n)) return -1;
        fixed (byte* k = buf) return cxrs_card_fetch_find(k, (nuint)n);
    }

    /// <summary>Drops the fetched card unused the longest other than <paramref name="keep"/>'s: its slot, or -1.</summary>
    internal static int CardFetchEvict(string keep)
    {
        byte[] kb = Encoding.UTF8.GetBytes(keep);
        fixed (byte* k = kb) return cxrs_card_fetch_evict(k, (nuint)kb.Length);
    }

    /// <summary>Drops the fetched card of <paramref name="key"/> alone, its element still counted as asked: its slot, or -1.</summary>
    internal static int CardFetchDrop(string key)
    {
        byte[] kb = Encoding.UTF8.GetBytes(key);
        fixed (byte* k = kb) return cxrs_card_fetch_drop(k, (nuint)kb.Length);
    }

    /// <summary>The server released <paramref name="key"/>, or with a <paramref name="family"/> every key of it that starts so.
    /// Zeroes <paramref name="held"/> at the slot of each fetched card that goes with it, and returns how many went.</summary>
    internal static int CardFetchRelease(string family, string key, Span<byte> held)
    {
        byte[] fb = Encoding.UTF8.GetBytes(family);
        byte[] kb = Encoding.UTF8.GetBytes(key);
        fixed (byte* f = fb)
        fixed (byte* k = kb)
        fixed (byte* h = held)
            return cxrs_card_fetch_release(f, (nuint)fb.Length, k, (nuint)kb.Length, h, (nuint)held.Length);
    }

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_card_next_timer(byte* textPtr, nuint textLen, nuint from, uint* start, uint* end);

    /// <summary>The first <c>{timer.&lt;id&gt;}</c> in UTF-8 <paramref name="text"/> at or after <paramref name="from"/>: where its id starts and ends.</summary>
    internal static bool CardNextTimer(ReadOnlySpan<byte> text, int from, out int start, out int end)
    {
        uint s = 0, e = 0;
        bool found;
        fixed (byte* t = text) found = cxrs_card_next_timer(t, (nuint)text.Length, (nuint)from, &s, &e) != 0;
        start = (int)s; end = (int)e;
        return found;
    }

    /// <summary><see cref="FetchNo"/>, <see cref="FetchYes"/> or <see cref="FetchBad"/> for one card line.</summary>
    internal static byte CardsFetch(string json)
    {
        byte[] jb = Encoding.UTF8.GetBytes(json);
        fixed (byte* j = jb) return cxrs_cards_fetch(j, (nuint)jb.Length);
    }

    // ---- 5. Spellbook hooks ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_spellbook_hooks_attach(
        nint hooks, nint frames, nuint onToggle, nuint onCloseModals, nuint onAreaTransition);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_spellbook_call_orig_toggle(nint gui);

    internal static bool SpellbookHooksAttach(
        HookService hooks, nuint onToggle, nuint onCloseModals, nuint onAreaTransition)
        => cxrs_spellbook_hooks_attach(hooks.RustHandle, FrameRegistry.Global.RustHandle, onToggle, onCloseModals, onAreaTransition) != 0;

    internal static void SpellbookCallOrigToggle(nint gui) => cxrs_spellbook_call_orig_toggle(gui);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_class_feats_init(nint hooks, nint frames);

    /// <summary>Hooks <c>cx_host::services::world::class_feats</c>.</summary>
    internal static bool ClassFeatsInit(HookService hooks)
        => cxrs_class_feats_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;

    // ---- 6. TilesetGuard hooks & formatter ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_tileset_guard_init(nint hooks, nint frames, nuint presentCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_tileset_guard_format_source(
        byte* rawPtr, nuint rawLen, byte* tsvPtr, nuint tsvLen, byte* tsPtr, nuint tsLen, RustP14ByteBuf* outBuf);

    internal static bool TilesetGuardInit(HookService hooks, nuint presentCb)
        => cxrs_tileset_guard_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, presentCb) != 0;

    internal static string TilesetGuardFormatSource(string rawKeyTable, string culpritsTsv, string tileset)
    {
        byte[] rb = Encoding.UTF8.GetBytes(rawKeyTable ?? "");
        byte[] tb = Encoding.UTF8.GetBytes(culpritsTsv ?? "");
        byte[] sb = Encoding.UTF8.GetBytes(tileset ?? "");
        RustP14ByteBuf outBuf = default;
        fixed (byte* rp = rb)
        fixed (byte* tp = tb)
        fixed (byte* sp = sb)
        {
            cxrs_tileset_guard_format_source(rp, (nuint)rb.Length, tp, (nuint)tb.Length, sp, (nuint)sb.Length, &outBuf);
            return TakeP14String(outBuf);
        }
    }

    // ---- 7. Panels pure cores ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_panel_pulse_alpha(long ms, float min, float periodMs, byte shape);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_panel_style_wants_native(byte look, byte playerNative);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_panel_style_snap(float* sizes, nuint len, float v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_panel_limits_name_ok(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_panel_markup_is_weight(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_panel_markup_parse(
        byte* textPtr, nuint textLen, float* sizes, nuint sizesLen, RustP14ByteBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_panel_parse_style(byte* jsonPtr, nuint jsonLen, RustP14ByteBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_panel_parse_cards(
        byte* jsonPtr, nuint jsonLen, byte* styleWirePtr, nuint styleWireLen, RustP14ByteBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_panel_layout_mix(uint a, uint b, float t);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_panel_layout_anchor_pos(
        float pw, float ph, float iw, float ih, byte at, float* outX, float* outY);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_panel_layout_glow_steps(float spread, float scale, float step);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_panel_layout_glow_alpha(uint a0, int n, int steps, float falloff, float glowAlpha);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_panel_layout_align_shift(int align, float w, float width);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_panel_layout_frame_rects(
        float x0, float y0, float x1, float y1, float width, float scale,
        byte* sidesPtr, nuint sidesLen, float* outRects, nuint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_panel_layout_classify_icon(byte* srcPtr, nuint srcLen, uint* outOid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_panel_layout_expand(
        byte* textPtr, nuint textLen, byte* namePtr, nuint nameLen, byte* stackPtr, nuint stackLen, RustP14ByteBuf* outBuf);

    internal static float PanelPulseAlpha(long ms, float min, float periodMs, byte shape)
        => cxrs_panel_pulse_alpha(ms, min, periodMs, shape);

    internal static bool PanelStyleWantsNative(byte look, bool playerNative)
        => cxrs_panel_style_wants_native(look, playerNative ? (byte)1 : (byte)0) != 0;

    internal static float PanelStyleSnap(float[] sizes, float v)
    {
        if (sizes == null || sizes.Length == 0) return v;
        fixed (float* p = sizes)
            return cxrs_panel_style_snap(p, (nuint)sizes.Length, v);
    }

    internal static bool PanelLimitsNameOk(string name)
    {
        byte[] b = Encoding.UTF8.GetBytes(name);
        fixed (byte* p = b)
            return cxrs_panel_limits_name_ok(p, (nuint)b.Length) != 0;
    }

    internal static bool PanelMarkupIsWeight(string s)
    {
        byte[] b = Encoding.UTF8.GetBytes(s);
        fixed (byte* p = b)
            return cxrs_panel_markup_is_weight(p, (nuint)b.Length) != 0;
    }

    internal static bool PanelMarkupParse(string text, float[] sizes, out byte[] wire, out string error)
    {
        byte[] tb = Encoding.UTF8.GetBytes(text);
        RustP14ByteBuf buf = default;
        fixed (byte* tp = tb)
        fixed (float* sp = sizes)
        {
            byte ok = cxrs_panel_markup_parse(tp, (nuint)tb.Length, sp, (nuint)(sizes?.Length ?? 0), &buf);
            if (ok != 0) { wire = TakeP14Bytes(buf); error = ""; return true; }
            wire = []; error = TakeP14String(buf); return false;
        }
    }

    internal static bool PanelParseStyle(string json, out byte[] wire, out string error)
    {
        byte[] jb = Encoding.UTF8.GetBytes(json ?? "");
        RustP14ByteBuf buf = default;
        fixed (byte* jp = jb)
        {
            byte ok = cxrs_panel_parse_style(jp, (nuint)jb.Length, &buf);
            if (ok != 0) { wire = TakeP14Bytes(buf); error = ""; return true; }
            wire = []; error = TakeP14String(buf); return false;
        }
    }

    internal static bool PanelParseCards(string json, byte[]? styleWire, out byte[] wire, out string error)
    {
        byte[] jb = Encoding.UTF8.GetBytes(json ?? "");
        RustP14ByteBuf buf = default;
        fixed (byte* jp = jb)
        fixed (byte* sp = styleWire)
        {
            byte ok = cxrs_panel_parse_cards(jp, (nuint)jb.Length, sp, (nuint)(styleWire?.Length ?? 0), &buf);
            if (ok != 0) { wire = TakeP14Bytes(buf); error = ""; return true; }
            wire = []; error = TakeP14String(buf); return false;
        }
    }

    internal static uint PanelLayoutMix(uint a, uint b, float t) => cxrs_panel_layout_mix(a, b, t);

    internal static void PanelLayoutAnchorPos(float pw, float ph, float iw, float ih, byte at, out float x, out float y)
    {
        float lx = 0, ly = 0;
        cxrs_panel_layout_anchor_pos(pw, ph, iw, ih, at, &lx, &ly);
        x = lx; y = ly;
    }

    internal static int PanelLayoutGlowSteps(float spread, float scale, float step)
        => cxrs_panel_layout_glow_steps(spread, scale, step);

    internal static uint PanelLayoutGlowAlpha(uint a0, int n, int steps, float falloff, float glowAlpha)
        => cxrs_panel_layout_glow_alpha(a0, n, steps, falloff, glowAlpha);

    internal static float PanelLayoutAlignShift(int align, float w, float width)
        => cxrs_panel_layout_align_shift(align, w, width);

    internal static int PanelLayoutFrameRects(
        float x0, float y0, float x1, float y1, float width, float scale, string sides, Span<float> outRects)
    {
        if (outRects.Length < 16) return 0;
        byte[] sb = Encoding.UTF8.GetBytes(sides ?? "");
        fixed (byte* sp = sb)
        fixed (float* rp = outRects)
            return cxrs_panel_layout_frame_rects(
                x0, y0, x1, y1, width, scale, sp, (nuint)sb.Length, rp, (nuint)outRects.Length);
    }

    internal static byte PanelLayoutClassifyIcon(string src, out uint oid)
    {
        byte[] sb = Encoding.UTF8.GetBytes(src ?? "");
        uint o = 0;
        fixed (byte* sp = sb)
        {
            byte kind = cxrs_panel_layout_classify_icon(sp, (nuint)sb.Length, &o);
            oid = o;
            return kind;
        }
    }

    internal static string PanelLayoutExpand(string? text, string? name, string? stack)
    {
        byte[] tb = Encoding.UTF8.GetBytes(text ?? "");
        byte[] nb = Encoding.UTF8.GetBytes(name ?? "");
        byte[] sb = Encoding.UTF8.GetBytes(stack ?? "");
        RustP14ByteBuf buf = default;
        fixed (byte* tp = tb)
        fixed (byte* np = nb)
        fixed (byte* sp = sb)
        {
            cxrs_panel_layout_expand(tp, (nuint)tb.Length, np, (nuint)nb.Length, sp, (nuint)sb.Length, &buf);
            return TakeP14String(buf);
        }
    }
}
