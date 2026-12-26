using System;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>A NUI window's keys and the key press an element asks for: bridge to <c>cx_ffi::nui::window_keys</c>.</summary>
public static unsafe partial class RustHost
{
    /// <summary>Room for any capture's answer: a window id, an element id, a chord and its code.</summary>
    internal const int NuiCaptureCap = 192;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_window_key(uint sym, int mods, byte inField);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nui_capture_set(byte* key, nuint keyLen, byte* val, nuint valLen, byte* reason, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_capture_release(byte* prefix, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nui_capture_count();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nui_capture_click(byte onNui, byte* dst, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nui_capture_cancel(byte* dst, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nui_capture_key(uint sym, int mods, byte* dst, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nui_capture_button(byte button, int mods, byte* dst, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_capture_box(float* dst);

    /// <summary>Offers an SDL key press to the topmost NUI window that declares its chord; true when it is that window's.</summary>
    internal static bool NuiWindowKey(uint sym, int mods, bool inField)
        => cxrs_nui_window_key(sym, mods, inField ? (byte)1 : (byte)0) != 0;

    /// <summary>Sets a <c>capture.</c> key (its prefix left out), or releases it with an empty value; null when it was taken,
    /// else why not.</summary>
    internal static string? NuiCaptureSet(string key, string value)
    {
        byte[] k = Encoding.UTF8.GetBytes(key), v = Encoding.UTF8.GetBytes(value);
        Span<byte> why = stackalloc byte[128];
        fixed (byte* kp = k)
        fixed (byte* vp = v)
        fixed (byte* wp = why)
        {
            int n = cxrs_nui_capture_set(kp, (nuint)k.Length, vp, (nuint)v.Length, wp, (nuint)why.Length);
            return n == 0 ? null : Encoding.UTF8.GetString(why[..n]);
        }
    }

    internal static void NuiCaptureRelease(string prefix)
    {
        byte[] p = Encoding.UTF8.GetBytes(prefix);
        fixed (byte* pp = p) cxrs_nui_capture_release(pp, (nuint)p.Length);
    }

    internal static int NuiCaptureCount() => cxrs_nui_capture_count();

    /// <summary>A mouse button went down; the length of the answer to send for a wait it ended, or 0.</summary>
    internal static int NuiCaptureClick(bool onNui, Span<byte> dst)
    {
        fixed (byte* p = dst) return cxrs_nui_capture_click(onNui ? (byte)1 : (byte)0, p, (nuint)dst.Length);
    }

    /// <summary>Ends a wait; the length of the answer to send, or 0.</summary>
    internal static int NuiCaptureCancel(Span<byte> dst)
    {
        fixed (byte* p = dst) return cxrs_nui_capture_cancel(p, (nuint)dst.Length);
    }

    /// <summary>Offers a key press to the element waiting for one: -1 when it is not its, 0 when it is swallowed, else swallowed
    /// and the length of the answer to send.</summary>
    internal static int NuiCaptureKey(uint sym, int mods, Span<byte> dst)
    {
        fixed (byte* p = dst) return cxrs_nui_capture_key(sym, mods, p, (nuint)dst.Length);
    }

    /// <summary>Offers a mouse button's press to the element waiting for a key, answered as <see cref="NuiCaptureKey"/> does.</summary>
    internal static int NuiCaptureButton(byte button, int mods, Span<byte> dst)
    {
        fixed (byte* p = dst) return cxrs_nui_capture_button(button, mods, p, (nuint)dst.Length);
    }

    /// <summary>The box of the element waiting for a key, in screen pixels.</summary>
    internal static bool NuiCaptureBox(out float x, out float y, out float w, out float h)
    {
        float* b = stackalloc float[4];
        bool waits = cxrs_nui_capture_box(b) != 0;
        (x, y, w, h) = (b[0], b[1], b[2], b[3]);
        return waits;
    }
}
