using System;
using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>The still model views' book (<c>cx_core::nui::stills</c>): which picture each still shows and whose is drawn next.
/// Bridge to <c>cx_ffi::nui::stills</c>.</summary>
public static unsafe partial class RustHost
{
    /// <summary>The most stills open at once (<c>MAX_STILLS</c>), and the first picture number that is the owner's own (<c>FIRST_OWNERS_ID</c>).</summary>
    internal const int NuiStillMax = 32;
    internal const uint NuiStillOwnPicture = 1u << 31;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_nui_still_mix(ulong hash, byte* ptr, nuint len);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nui_still_open();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_still_close(uint still);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_still_want(uint still, ulong key);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nui_still_next(ulong* key);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_nui_still_finished(uint still, nuint bytes, byte whole);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_still_failed(uint still);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_nui_still_shows(uint still);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_still_place(uint still, float x, float y, float w, float h);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_still_take_over();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_nui_still_dropped();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_still_lost();

    /// <summary>Mixes <paramref name="bytes"/> into the wish <paramref name="hash"/>; 0 starts a new one. Never 0.</summary>
    internal static ulong NuiStillMix(ulong hash, ReadOnlySpan<byte> bytes)
    {
        fixed (byte* p = bytes) return cxrs_nui_still_mix(hash, p, (nuint)bytes.Length);
    }

    /// <summary>A new still's place in the book, or -1 when it is full.</summary>
    internal static int NuiStillOpen() => cxrs_nui_still_open();
    /// <summary>The still is gone. What it showed waits a moment for one that opens where it was.</summary>
    internal static void NuiStillClose(int still) => cxrs_nui_still_close((uint)still);
    /// <summary>The picture the still is to show, by its wish; 0 for none. The same wish again changes nothing.</summary>
    internal static void NuiStillWant(int still, ulong key) => cxrs_nui_still_want((uint)still, key);

    /// <summary>The still to draw next, or -1, and its wish.</summary>
    internal static int NuiStillNext(out ulong key)
    {
        ulong k = 0;
        int still = cxrs_nui_still_next(&k);
        key = k;
        return still;
    }

    /// <summary>The number of the picture drawn for the still, or 0 when nothing was being drawn for it. One that is not
    /// <paramref name="whole"/> is shown but drawn again later, and not kept.</summary>
    internal static uint NuiStillFinished(int still, int bytes, bool whole) => cxrs_nui_still_finished((uint)still, (nuint)bytes, whole ? (byte)1 : (byte)0);
    /// <summary>Nothing could be drawn for the still; it is tried again later, a few times.</summary>
    internal static void NuiStillFailed(int still) => cxrs_nui_still_failed((uint)still);
    /// <summary>The number of the picture the still shows, 0 for none.</summary>
    internal static uint NuiStillShows(int still) => cxrs_nui_still_shows((uint)still);
    /// <summary>Where the still was drawn on screen: x, y, width, height.</summary>
    internal static void NuiStillPlace(int still, Vector4 at) => cxrs_nui_still_place((uint)still, at.X, at.Y, at.Z, at.W);
    /// <summary>Stills that show nothing yet take over the pictures of those that closed in their place.</summary>
    internal static void NuiStillTakeOver() => cxrs_nui_still_take_over();
    /// <summary>A picture that is no longer kept, or 0. Asked until it answers 0.</summary>
    internal static uint NuiStillDropped() => cxrs_nui_still_dropped();
    /// <summary>Every picture is gone; each still is drawn again.</summary>
    internal static void NuiStillLost() => cxrs_nui_still_lost();
}
