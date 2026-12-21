using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>One window's drop-shadow answer (<c>cx_host::services::nui::window_style::Shadow</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustNuiShadow
{
    public float Bottom, Alpha;
    public byte Found, Pad0, Pad1, Pad2;
}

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
    private static extern void cxrs_nui_windows_shadows(nint mem, ulong allocated, nint* wins, RustNuiShadow* answers, nuint n, byte capturing);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern nuint cxrs_nui_windows_shadow_size();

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

    /// <summary>For each of the first <paramref name="n"/> windows: does it draw engine chrome before its first content
    /// clip, the chrome's lowest bottom edge (NaN without boxes) and its drop shadow's alpha (<paramref name="capturing"/>:
    /// on a captured frame). One call and one lock for a frame's windows.</summary>
    internal static void NuiWindowShadows(byte* mem, ulong allocated, nint[] wins, RustNuiShadow[] answers, int n, bool capturing)
    {
        n = System.Math.Min(n, System.Math.Min(wins.Length, answers.Length));
        if (n <= 0) return;
        fixed (nint* w = wins)
        fixed (RustNuiShadow* a = answers)
            cxrs_nui_windows_shadows((nint)mem, allocated, w, a, (nuint)n, capturing ? (byte)1 : (byte)0);
    }

    /// <summary>Does <see cref="RustNuiShadow"/> match the Rust record's size?</summary>
    internal static bool NuiShadowAbiOk() => cxrs_nui_windows_shadow_size() == (nuint)sizeof(RustNuiShadow);

    /// <summary>A window's key: FNV-1a 64 over its 64-byte nuklear name up to the terminator.</summary>
    internal static ulong NuiWindowHash(byte* name) => cxrs_nui_windows_hash(name);
}
