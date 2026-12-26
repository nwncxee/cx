using System;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>One thing to draw over a NUI element: <c>cx_host::services::nui::overlay::OverlayOp</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustNuiOverlayOp
{
    internal const uint Fill = 0, Fan = 1, Image = 2, Text = 3;

    public uint Kind, Color, Role;
    public float Alpha;
    public uint Place;
    public float Size;
    public uint Shadow, Count;
    public float X0, Y0, X1, Y1, ClipX0, ClipY0, ClipX1, ClipY1;
    private fixed float _points[14];
    private fixed byte _text[96];

    /// <summary>Point <paramref name="i"/> of a fan, its centre first.</summary>
    internal readonly (float X, float Y) Point(int i) => (_points[i * 2], _points[i * 2 + 1]);

    /// <summary>The text, or the texture's name, as characters in <paramref name="dst"/> (96 hold any).</summary>
    internal readonly ReadOnlySpan<char> Chars(Span<char> dst)
    {
        fixed (byte* p = _text)
        fixed (char* d = dst)
            return dst[..Encoding.UTF8.GetChars(p, (int)Count, d, dst.Length)];
    }
}

/// <summary>NUI elements by their JSON id: bridge to <c>cx_ffi::nui::overlay</c>.</summary>
public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_nui_keys_new();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_keys_add(nint h, byte* key, nuint len, uint slot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nui_keys_find(nint h, byte* window, nuint windowLen, byte* id, nuint idLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_keys_free(nint h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nui_hit_window_id(nint window, byte* dst, nuint cap);

    internal static nint NuiKeysNew() => cxrs_nui_keys_new();

    internal static void NuiKeysAdd(nint h, string key, uint slot)
    {
        byte[] utf8 = Encoding.UTF8.GetBytes(key);
        fixed (byte* p = utf8) cxrs_nui_keys_add(h, p, (nuint)utf8.Length, slot);
    }

    /// <summary>The slot whose key names the element, or -1. Allocation-free.</summary>
    internal static int NuiKeysFind(nint h, ReadOnlySpan<byte> window, ReadOnlySpan<byte> id)
    {
        fixed (byte* w = window)
        fixed (byte* i = id)
            return cxrs_nui_keys_find(h, w, (nuint)window.Length, i, (nuint)id.Length);
    }

    internal static void NuiKeysFree(nint h) => cxrs_nui_keys_free(h);

    /// <summary>Writes the id of a hit's window into <paramref name="dst"/>; its length, or 0 when it has none.</summary>
    internal static int NuiHitWindowId(nint window, Span<byte> dst)
    {
        fixed (byte* p = dst) return cxrs_nui_hit_window_id(window, p, (nuint)dst.Length);
    }

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nui_overlay_set(uint family, byte* key, nuint keyLen, byte* val, nuint valLen, byte* reason, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_overlay_release(uint family, byte* name, nuint nameLen, byte* prefix, nuint prefixLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nui_overlay_count(uint family);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_nui_overlay_ops(RustNuiOverlayOp* dst, nuint cap, byte flashes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_nui_overlay_op_size();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nui_overlay_press(byte* window, nuint windowLen, byte* id, nuint idLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_overlay_faded(nint element);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_text_wrap_armed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nui_timer_text(byte* key, nuint keyLen, byte* dst, nuint cap);

    /// <summary>Sets a key of an overlay family (its prefix left out), or releases it with an empty value; null when it was
    /// taken, else why not.</summary>
    internal static string? NuiOverlaySet(uint family, string key, string value)
    {
        byte[] k = Encoding.UTF8.GetBytes(key), v = Encoding.UTF8.GetBytes(value);
        Span<byte> why = stackalloc byte[256];
        fixed (byte* kp = k)
        fixed (byte* vp = v)
        fixed (byte* wp = why)
        {
            int n = cxrs_nui_overlay_set(family, kp, (nuint)k.Length, vp, (nuint)v.Length, wp, (nuint)why.Length);
            return n == 0 ? null : Encoding.UTF8.GetString(why[..n]);
        }
    }

    internal static void NuiOverlayRelease(uint family, string name, string prefix)
    {
        byte[] n = Encoding.UTF8.GetBytes(name), p = Encoding.UTF8.GetBytes(prefix);
        fixed (byte* np = n)
        fixed (byte* pp = p)
            cxrs_nui_overlay_release(family, np, (nuint)n.Length, pp, (nuint)p.Length);
    }

    internal static int NuiOverlayCount(uint family) => cxrs_nui_overlay_count(family);

    /// <summary>What to draw now over the elements of the last whole frame; how many were written. Allocation-free.</summary>
    internal static int NuiOverlayOps(RustNuiOverlayOp[] dst, bool flashes)
    {
        fixed (RustNuiOverlayOp* p = dst) return (int)cxrs_nui_overlay_ops(p, (nuint)dst.Length, flashes ? (byte)1 : (byte)0);
    }

    internal static bool NuiOverlayAbiOk() => cxrs_nui_overlay_op_size() == (nuint)sizeof(RustNuiOverlayOp);

    /// <summary><c>press.&lt;id&gt;</c> for an element: 1, 0, or -1 when no key names it.</summary>
    internal static int NuiOverlayPress(ReadOnlySpan<byte> window, ReadOnlySpan<byte> id)
    {
        fixed (byte* w = window)
        fixed (byte* i = id)
            return cxrs_nui_overlay_press(w, (nuint)window.Length, i, (nuint)id.Length);
    }

    internal static bool NuiOverlayFaded(nint element) => cxrs_nui_overlay_faded(element) != 0;

    /// <summary>Did the hook go in that lets a text field wrap by CX's rows?</summary>
    internal static bool NuiTextWrapArmed() => cxrs_nui_text_wrap_armed() != 0;

    /// <summary>The text a timer shows now, in UTF-8; its length, or -1 when there is no such timer.</summary>
    internal static int NuiTimerText(ReadOnlySpan<byte> key, Span<byte> dst)
    {
        fixed (byte* k = key)
        fixed (byte* d = dst)
            return cxrs_nui_timer_text(k, (nuint)key.Length, d, (nuint)dst.Length);
    }
}
