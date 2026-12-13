using System;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct NullGlManagedCallbacks
{
    public nuint DecideAndPatch;
    public nuint ReadPixelsVk;
    public nuint HasVkScreen;
    public nuint DrawableSizeVk;
    public nuint ForgetEngineTex;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustNullGlTexMeta
{
    public int W, H, MinFilter, MagFilter, WrapS, WrapT;
    public nuint ByteLen;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustNullGlStatus
{
    public byte Decided, Active;
    private byte _p0, _p1;
    public int Patched;
    public nuint Textures, Buffers;
}

public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_nullgl_init(nint hooks, nint frames, NullGlManagedCallbacks* cbs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_nullgl_active();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p16_nullgl_swap_interval();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_nullgl_refusal_code(byte rendererOn, byte alloyArmed, byte guiArmed, byte screenArmed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_p16_nullgl_window_flags(uint flags, byte active);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_p16_nullgl_arm_strings(byte* vendorPtr, nuint vendorLen, byte* devicePtr, nuint deviceLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_nullgl_fresh(long key);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_nullgl_status(RustNullGlStatus* outStatus);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p16_nullgl_proc(byte* namePtr, nuint nameLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p16_nullgl_int_query(uint pname);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_p16_nullgl_next_name();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_nullgl_unpack_rgba8(
        byte* srcPtr, nuint srcLen,
        int x, int y, int w, int h, int dstW, int dstH,
        uint format, int align, int rowLen,
        byte* dstPtr, nuint dstLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_nullgl_snapshot_pack_rgb(
        byte* rgbaPtr, nuint rgbaLen,
        int cw, int ch, int dstW, int dstH, byte bgraSrc,
        byte* dstPtr, nuint dstLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_p16_nullgl_stub_read_tex(uint name, RustNullGlTexMeta* outMeta, byte* outBuf, nuint cap);

    internal static bool P16NullGlInit(HookService hooks, in NullGlManagedCallbacks cbs)
    {
        fixed (NullGlManagedCallbacks* p = &cbs)
            return cxrs_p16_nullgl_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, p) != 0;
    }

    internal static bool P16NullGlActive => cxrs_p16_nullgl_active() != 0;

    internal static int P16NullGlSwapInterval => cxrs_p16_nullgl_swap_interval();

    internal static byte P16NullGlRefusalCode(bool rendererOn, bool alloyArmed, bool guiArmed, bool screenArmed)
        => cxrs_p16_nullgl_refusal_code(
            rendererOn ? (byte)1 : (byte)0,
            alloyArmed ? (byte)1 : (byte)0,
            guiArmed ? (byte)1 : (byte)0,
            screenArmed ? (byte)1 : (byte)0);

    internal static uint P16NullGlWindowFlags(uint flags, bool active)
        => cxrs_p16_nullgl_window_flags(flags, active ? (byte)1 : (byte)0);

    internal static void P16NullGlArmStrings(string vendor, string device)
    {
        byte[] vb = string.IsNullOrEmpty(vendor) ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(vendor);
        byte[] db = string.IsNullOrEmpty(device) ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(device);
        fixed (byte* vp = vb, dp = db)
            cxrs_p16_nullgl_arm_strings(vp, (nuint)vb.Length, dp, (nuint)db.Length);
    }

    internal static bool P16NullGlFresh(long key) => cxrs_p16_nullgl_fresh(key) != 0;

    internal static RustNullGlStatus P16NullGlStatus()
    {
        RustNullGlStatus s = default;
        _ = cxrs_p16_nullgl_status(&s);
        return s;
    }

    internal static IntPtr P16NullGlProc(string name)
    {
        if (string.IsNullOrEmpty(name))
            return (IntPtr)cxrs_p16_nullgl_proc(null, 0);
        int maxBytes = Encoding.UTF8.GetMaxByteCount(name.Length);
        if (maxBytes <= 128)
        {
            byte* buf = stackalloc byte[128];
            int n = Encoding.UTF8.GetBytes(name, new Span<byte>(buf, 128));
            return (IntPtr)cxrs_p16_nullgl_proc(buf, (nuint)n);
        }
        byte[] heap = Encoding.UTF8.GetBytes(name);
        fixed (byte* p = heap)
            return (IntPtr)cxrs_p16_nullgl_proc(p, (nuint)heap.Length);
    }

    internal static int P16NullGlIntQuery(uint pname) => cxrs_p16_nullgl_int_query(pname);

    internal static uint P16NullGlNextName() => cxrs_p16_nullgl_next_name();

    internal static bool P16NullGlUnpackRgba8(
        ReadOnlySpan<byte> src, int x, int y, int w, int h, int dstW,
        uint format, int align, int rowLen, Span<byte> dst)
    {
        if (y < 0 || h < 0 || y > int.MaxValue - h) return false;
        return P16NullGlUnpackRgba8(src, x, y, w, h, dstW, y + h, format, align, rowLen, dst);
    }

    internal static bool P16NullGlUnpackRgba8(
        ReadOnlySpan<byte> src, int x, int y, int w, int h, int dstW, int dstH,
        uint format, int align, int rowLen, Span<byte> dst)
    {
        fixed (byte* sp = src, dp = dst)
            return cxrs_p16_nullgl_unpack_rgba8(
                sp, (nuint)src.Length,
                x, y, w, h, dstW, dstH,
                format, align, rowLen,
                dp, (nuint)dst.Length) != 0;
    }

    internal static bool P16NullGlSnapshotPackRgb(
        ReadOnlySpan<byte> rgba, int cw, int ch, int dstW, int dstH, bool bgraSrc, byte* dst)
    {
        if (dst == null || dstW < 0 || dstH < 0) return false;
        long stride = ((long)dstW * 3 + 3) & ~3L;
        long dstBytes = stride * dstH;
        if (dstBytes < 0 || dstBytes > int.MaxValue) return false;
        fixed (byte* rp = rgba)
            return cxrs_p16_nullgl_snapshot_pack_rgb(
                rp, (nuint)rgba.Length,
                cw, ch, dstW, dstH, bgraSrc ? (byte)1 : (byte)0,
                dst, (nuint)dstBytes) != 0;
    }

    internal static byte[]? P16NullGlReadTexture(
        uint name, out int w, out int h, out int min, out int mag, out int wrapS, out int wrapT)
    {
        w = h = min = mag = wrapS = wrapT = 0;
        RustNullGlTexMeta meta = default;
        nint need = cxrs_p16_nullgl_stub_read_tex(name, &meta, null, 0);
        if (need < 0) return null;
        if (need == 0)
        {
            w = meta.W; h = meta.H; min = meta.MinFilter; mag = meta.MagFilter; wrapS = meta.WrapS; wrapT = meta.WrapT;
            return Array.Empty<byte>();
        }
        int cap = checked((int)need);
        while (true)
        {
            byte[] buf = new byte[cap];
            fixed (byte* p = buf)
            {
                nint actual = cxrs_p16_nullgl_stub_read_tex(name, &meta, p, (nuint)buf.Length);
                if (actual < 0) return null;
                if (actual <= buf.Length)
                {
                    w = meta.W; h = meta.H; min = meta.MinFilter; mag = meta.MagFilter; wrapS = meta.WrapS; wrapT = meta.WrapT;
                    return actual == buf.Length ? buf : buf[..(int)actual];
                }
                cap = checked((int)actual);
            }
        }
    }
}
