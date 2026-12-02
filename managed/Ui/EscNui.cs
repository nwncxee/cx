using System;
using CX.Framework;

namespace CX.Ui;

/// <summary>Esc's reach into NUI: the topmost server NUI window with a close button drawn over a CX window's Esc rect
/// is closed via <see cref="RustHost.UiEscNuiCloseOver"/> so the client's next NUI update runs that window's own close
/// and tells the server. Stateless; read and written on the input thread, which is the thread nuklear runs on.</summary>
internal static class EscNui
{
    /// <summary>Closes the topmost shown, closable server NUI window in <paramref name="ctx"/> whose bounds overlap the
    /// rect; true when one closed. The window nuklear is inside a begin for is never touched.</summary>
    internal static bool CloseOver(IntPtr ctx, float x, float y, float w, float h)
        => RustHost.UiEscNuiCloseOver(ctx, x, y, w, h);
}
