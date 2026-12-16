using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Nui;

/// <summary>Bridge to <c>cx_host::services::nui::window_place</c>, which snaps a dragged or resized server window
/// the way CX's own windows snap and fits one larger than the screen. This side only trades rectangles: CX's
/// windows for a server window's drag, and the server windows for a CX window's.</summary>
internal static unsafe class NuiWindowPlace
{
    /// <summary>The most rectangles one drag trades either way (<c>MAX_SNAP_RECTS</c>).</summary>
    private const int MaxRects = 32;

    internal static void Init(ExtenderLog log, HookService hooks)
    {
        _ = (log, NuiKnobs.Snap, NuiKnobs.FitScreen);
        RustHost.NuiPlaceInit(hooks, (nuint)(delegate* unmanaged[Cdecl]<NuiSnapRect*, nuint, nuint>)&OnSnapRects);
        WindowSnap.RegisterPlacing(static () => RustHost.NuiPlacePlacing);
    }

    /// <summary>CX's window rects for a server window's drag, asked once as the drag starts, inside the NUI render.</summary>
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static nuint OnSnapRects(NuiSnapRect* dst, nuint cap)
        => (nuint)WindowSnap.Fill(RustHost.NuiPlaceBuffer(dst, cap, MaxRects));
}
