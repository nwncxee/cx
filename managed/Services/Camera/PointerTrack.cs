using CX.Framework;

namespace CX.Services.Camera;

/// <summary>Mouse-look's own pointer deltas where SDL's relative mode is warp emulation (SDL 2.0.8 on X11 without
/// XInput2): delegates tracking, stale drop filtering, and edge warps to <c>cx_core::pointer_track</c> via
/// <see cref="RustHost"/>.</summary>
internal sealed class PointerTrack
{
    /// <summary>Events far from a warp's target before that warp is judged lost and counting resumes from them.</summary>
    internal const int StaleLimit = 8;
    /// <summary>Lost warps in one look before warping stops and the look ends at the window edge.</summary>
    internal const int LostLimit = 2;

    private RustPointerTrack _s;

    internal PointerTrack() => RustHost.PointerTrackInit(ref _s);

    /// <summary>Warps asked for, events dropped as queued from before a warp, and warps judged lost.</summary>
    internal int Warps => _s.Warps;
    internal int Dropped => _s.Dropped;
    internal int Lost => _s.LostTotal;

    /// <summary>The once-a-session "warps are ignored" log line has been written.</summary>
    internal bool Reported
    {
        get => _s.Reported != 0;
        set => _s.Reported = value ? (byte)1 : (byte)0;
    }

    /// <summary>A capture begins with the cursor at (<paramref name="x"/>, <paramref name="y"/>) in a
    /// <paramref name="w"/> x <paramref name="h"/> window; <paramref name="warped"/>: the cursor is being warped
    /// there (the action camera's centre), and motion from before that warp is dropped as any warp's is.</summary>
    internal void Begin(int x, int y, int w, int h, bool warped)
        => RustHost.PointerTrackBegin(ref _s, x, y, w, h, warped);

    /// <summary>The window's size now: the edge band and the warp target follow a resize mid-capture.</summary>
    internal void Size(int w, int h) => RustHost.PointerTrackSize(ref _s, w, h);

    /// <summary>One motion at window position (<paramref name="x"/>, <paramref name="y"/>): true with the delta to
    /// turn by when it moved; <paramref name="warp"/> asks the caller to warp the cursor to (wx, wy) now.</summary>
    internal bool Feed(int x, int y, out int dx, out int dy, out bool warp, out int wx, out int wy)
        => RustHost.PointerTrackFeed(ref _s, x, y, out dx, out dy, out warp, out wx, out wy);

    /// <summary>Warping has stopped for this capture: its warps never landed.</summary>
    internal bool WarpsIgnored => _s.Warping == 0;
}
