using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;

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
        Quickbar.QuickbarService.RegisterPlacingSource(static () => RustHost.NuiPlacePlacing);
    }

    /// <summary>Adds the shown server windows' rects to <paramref name="list"/>, at a CX window's drag start.</summary>
    internal static void AddRects(List<(float, float, float, float)> list)
    {
        Span<NuiSnapRect> rects = stackalloc NuiSnapRect[MaxRects];
        int n = RustHost.NuiPlaceRects(rects);
        for (int i = 0; i < n; i++) list.Add((rects[i].X, rects[i].Y, rects[i].W, rects[i].H));
    }

    /// <summary>CX's window rects for a server window's drag, asked once as the drag starts, inside the NUI render.</summary>
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static nuint OnSnapRects(NuiSnapRect* dst, nuint cap)
        => (nuint)Chat.ChatService.FillSnapRects(RustHost.NuiPlaceBuffer(dst, cap, MaxRects));
}
