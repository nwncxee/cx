using System;
using CX.Framework;

namespace CX.Services.Camera;

/// <summary>The cursor capture mouse-look and photo mode's camera turn by: one owner for hiding the cursor, grabbing the
/// pointer and measuring its motion, now backed by <c>cx_host::services::ui::pointer_capture</c>.</summary>
internal static class PointerCapture
{
    internal static string Report()
    {
        RustPointerCaptureStats s = RustHost.PointerCaptureStats();
        if (s.OwnTrack == 0)
            return "SDL relative mode";
        if (s.RawReady != 0)
            return $"XI2 raw ({s.RawEvents} ev, fallback {s.Warps} warp(s), {s.Dropped} stale, {s.LostTotal} lost, {s.Snapbacks} snapback(s))";
        return $"own pointer track ({s.Warps} warp(s), {s.Dropped} stale, {s.LostTotal} lost, {s.Snapbacks} snapback(s))";
    }
}

/// <summary>The engine's cursor wish while a capture hides the cursor (backed by <c>cx_core::ui::pointer_track</c>).</summary>
internal sealed class CursorHold
{
    private RustCursorHold _s;

    internal CursorHold() => RustHost.CursorHoldInit(ref _s);

    internal bool Held => _s.Held != 0;

    internal void Begin(int shown) => RustHost.CursorHoldBegin(ref _s, shown);

    internal int Ask(int toggle) => RustHost.CursorHoldAsk(ref _s, toggle);

    internal int End() => RustHost.CursorHoldEnd(ref _s);
}
