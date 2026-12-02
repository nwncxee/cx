using System;
using CX.Framework;

namespace CX.Services.Camera;

/// <summary>The cursor capture mouse-look and the free camera turn by: one owner for hiding the cursor, grabbing the
/// pointer and measuring its motion, now backed by <c>cx_host::services::pointer_capture</c>.</summary>
internal static class PointerCapture
{
    internal static void Init(ExtenderLog log, HookService hooks)
    {
        _ = log;
        RustHost.PointerCaptureInit(hooks);
    }

    internal static void Begin(int x, int y, bool warped) => RustHost.PointerCaptureBegin(x, y, warped);

    internal static void End() => RustHost.PointerCaptureEnd();

    internal static bool Delta(IntPtr ev, out int dx, out int dy) => RustHost.PointerCaptureDelta(ev, out dx, out dy);

    internal static string Report()
    {
        RustPointerCaptureStats s = RustHost.PointerCaptureStats();
        return s.OwnTrack != 0
            ? $"own pointer track ({s.Warps} warp(s), {s.Dropped} stale, {s.LostTotal} lost)"
            : "SDL relative mode";
    }
}

/// <summary>The engine's cursor wish while a capture hides the cursor (backed by <c>cx_core::pointer_track</c>).</summary>
internal sealed class CursorHold
{
    private RustCursorHold _s;

    internal CursorHold() => RustHost.CursorHoldInit(ref _s);

    internal bool Held => _s.Held != 0;

    internal void Begin(int shown) => RustHost.CursorHoldBegin(ref _s, shown);

    internal int Ask(int toggle) => RustHost.CursorHoldAsk(ref _s, toggle);

    internal int End() => RustHost.CursorHoldEnd(ref _s);
}
