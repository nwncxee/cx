using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>NUI window styling (<c>cx_host::services::nui::window_style</c>): opacity, background and fades applied to
/// nuklear's queue round the GUI pass's conversion, and the drop shadow's chrome and alpha.</summary>
public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_windows_apply(nint ctx, int atlas);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_windows_finish(nint ctx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_windows_set_probe(byte* text, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_windows_shadow(nint mem, ulong allocated, nint win, byte capturing, float* bottom, float* alpha);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_nui_windows_hash(byte* name);

    /// <summary>Apply every window's properties to nuklear's queue; <paramref name="atlas"/> is the font atlas texture,
    /// the one image a fade-out ghost keeps. Once per captured frame, before the conversion.</summary>
    internal static void NuiWindowsApply(nint ctx, int atlas) => cxrs_nui_windows_apply(ctx, atlas);

    /// <summary>Unlink the fade-out ghosts: after the conversion, before the clear.</summary>
    internal static void NuiWindowsFinish(nint ctx) => cxrs_nui_windows_finish(ctx);

    /// <summary>The <c>nui.policyprobe</c> text, when it changes. Cold: encodes.</summary>
    internal static void NuiWindowsSetProbe(string text)
    {
        byte[] utf8 = Encoding.UTF8.GetBytes(text);
        fixed (byte* p = utf8) cxrs_nui_windows_set_probe(p, (nuint)utf8.Length);
    }

    /// <summary>Does <paramref name="win"/> draw engine chrome before its first content clip? With it,
    /// <paramref name="chromeBottom"/> (the chrome's lowest bottom edge, NaN without boxes) and <paramref name="alpha"/>
    /// (its drop shadow's alpha; <paramref name="capturing"/>: on a captured frame).</summary>
    internal static bool NuiWindowShadow(byte* mem, ulong allocated, nint win, bool capturing, out float chromeBottom, out float alpha)
    {
        float b, a;
        byte found = cxrs_nui_windows_shadow((nint)mem, allocated, win, capturing ? (byte)1 : (byte)0, &b, &a);
        chromeBottom = b;
        alpha = a;
        return found != 0;
    }

    /// <summary>A window's key: FNV-1a 64 over its 64-byte nuklear name up to the terminator.</summary>
    internal static ulong NuiWindowHash(byte* name) => cxrs_nui_windows_hash(name);
}
