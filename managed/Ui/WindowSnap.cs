using System;
using CX.Framework;

namespace CX.Ui;

/// <summary>Where a placed CX window snaps: the alignment grid and the screen edges, from the <c>ui.snap</c>,
/// <c>ui.gridpx</c> and <c>ui.edgesnap</c> knobs, and the other windows' rects, from the snap sources windows register
/// here. The arithmetic is <c>cx_core::ui::window_frame</c>'s; this owns the live settings (refreshed once a frame by
/// <see cref="Sync"/>) and the ordered source list.</summary>
internal static class WindowSnap
{
    /// <summary>How near, in pixels, a screen edge or a neighbour's edge pulls.</summary>
    internal const float EdgeMagnet = 12f;

    /// <summary>Most rects one gather or fill holds; server NUI windows and open native game panels come on top,
    /// at most <see cref="NuiCap"/> and <see cref="NativeCap"/> of each.</summary>
    internal const int GatherCap = 128, NuiCap = 64, NativeCap = 64;

    /// <summary>The order a source's rects are offered in, which settles a tie between equally near edges. The first
    /// eight keep the order the chat service's snap gather listed them in; Workshop and the settings panel
    /// keep the slots they took; a new source takes a free slot up to 31. A slot is also the source's bit in a gather's
    /// skip mask (<see cref="Skip"/>).</summary>
    internal static class Order
    {
        internal const int Chat = 0, Quickbar = 1, Inventory = 2, Dialog = 3, Minimap = 4, FullMap = 5,
            Spellbook = 6, Quickcast = 7, ActionQueue = 8, Effects = 9, Examine = 10, Workshop = 20, Settings = 24, Max = 31;
    }

    /// <summary>A window's rect for snapping, or false while it is hidden (or has no rect).</summary>
    internal delegate bool SnapRectProvider(out (float X, float Y, float W, float H) r);

    /// <summary>A source with several rects (the chat windows) writes each into the sink, leaving out
    /// <see cref="SnapRectSink.Exclude"/>.</summary>
    internal delegate void SnapRectsWriter(ref SnapRectSink sink);

    private sealed class Source
    {
        public int Order;
        public SnapRectProvider? One;
        public SnapRectsWriter? Many;
    }

    private sealed class SnapState
    {
        /// <summary>Written once a frame on the render thread, read by the pointer handlers on the input thread (as the
        /// <c>ChatWindow</c> statics it replaces were).</summary>
        public RustUiSnapSettings Settings;
        /// <summary>Set when the quickbar service comes up: the knobs were only ever applied by its tick, so a build
        /// where it stands down keeps snapping off, as it always has.</summary>
        public volatile bool Armed;
        /// <summary>Sorted by <see cref="Source.Order"/>; replaced whole on a registration, so a reader on another
        /// thread walks a stable array without a lock.</summary>
        public volatile Source[] Sources = Array.Empty<Source>();
        /// <summary>The windows outside <see cref="WindowFrame"/> that say they are being placed (the grid shows);
        /// replaced whole on a registration, as <see cref="Sources"/>.</summary>
        public volatile Func<bool>[] Placing = Array.Empty<Func<bool>>();
        /// <summary>A self-check's stand-ins for the neighbours (<see cref="Inject"/>), or null for the live ones.</summary>
        public NuiSnapRect[]? InjectedRects;
        public (float W, float H)? InjectedViewport;
        public bool Injecting;
        public readonly object Gate = new();
    }

    private static readonly SnapState _s = new();

    // ---- Settings ----

    /// <summary>Grid pitch in px, 0 = off.</summary>
    internal static float GridPx { get => _s.Settings.GridPx; set => _s.Settings.GridPx = value; }
    /// <summary>The grid's anchor on x.</summary>
    internal static float CentreX { get => _s.Settings.CentreX; set => _s.Settings.CentreX = value; }
    /// <summary>The grid's anchor on y.</summary>
    internal static float CentreY { get => _s.Settings.CentreY; set => _s.Settings.CentreY = value; }
    /// <summary>Edge magnet in px, 0 = off.</summary>
    internal static float EdgeThresh { get => _s.Settings.EdgeThresh; set => _s.Settings.EdgeThresh = value; }
    /// <summary>The screen the edges are on.</summary>
    internal static float VpW { get => _s.Settings.VpW; set => _s.Settings.VpW = value; }
    internal static float VpH { get => _s.Settings.VpH; set => _s.Settings.VpH = value; }

    /// <summary>The whole settings block, for a self-check to set and restore.</summary>
    internal static RustUiSnapSettings Settings { get => _s.Settings; set => _s.Settings = value; }

    /// <summary>True while snapping is temporarily disabled (holding Shift while dragging).</summary>
    internal static bool Suppressed => RustHost.UiSnapSuppressed();

    /// <summary>The live snap settings, or grid and edge snapping zeroed while <see cref="Suppressed"/> holds.</summary>
    internal static RustUiSnapSettings EffectiveSettings
        => Suppressed
            ? new RustUiSnapSettings { CentreX = _s.Settings.CentreX, CentreY = _s.Settings.CentreY, VpW = _s.Settings.VpW, VpH = _s.Settings.VpH }
            : _s.Settings;

    /// <summary>Self-check hook: forces <see cref="Suppressed"/> to <paramref name="suppressed"/>, or null to read
    /// live SDL Shift state; returns the prior override.</summary>
    internal static bool? SetSuppressedForCheck(bool? suppressed)
    {
        sbyte prev = RustHost.UiSetSnapSuppressedOverride(suppressed is null ? (sbyte)-1 : suppressed.Value ? (sbyte)1 : (sbyte)0);
        return prev < 0 ? null : prev != 0;
    }

    /// <summary>The screen a frame clamps to: <see cref="TextRig.ViewportW"/>/<see cref="TextRig.ViewportH"/>, or a
    /// self-check's (<see cref="Inject"/>).</summary>
    internal static (float W, float H) Viewport
        => _s.InjectedViewport ?? ((float)TextRig.ViewportW, (float)TextRig.ViewportH);

    /// <summary>Lets <see cref="Sync"/> apply the knobs; called once by the quickbar service when it comes up.</summary>
    internal static void Arm() => _s.Armed = true;

    /// <summary>The per-frame refresh (render thread, hot, allocation-free; <c>UiHostService</c> calls it once a frame
    /// before the windows draw): off outside a game, else the knobs at the current viewport. The values are the ones
    /// <c>QuickbarService.Tick</c> and <c>Sleep</c> wrote.</summary>
    internal static void Sync()
    {
        SnapState s = _s;
        if (!s.Armed) return;
        if (!GameGate.InGame)
        {
            s.Settings.GridPx = 0f;
            s.Settings.EdgeThresh = 0f;
            return;
        }
        RustHost.QuickbarRefreshViewport(out int vpW, out int vpH);
        RustHost.UiFrameSyncSnap(ref s.Settings, UiKnobs.Snap.V, UiKnobs.GridPx.V, UiKnobs.EdgeSnap.V, vpW, vpH);
    }

    // ---- Snapping ----

    /// <summary>The grid line nearest <paramref name="v"/>, the lines counted from <paramref name="centre"/>; only
    /// meaningful while <see cref="GridPx"/> is above 0.</summary>
    internal static float GridLine(float v, float centre) => RustHost.UiFrameGridLine(v, centre, _s.Settings.GridPx);

    /// <summary>The grid and screen-edge snap of a window's top-left.</summary>
    internal static void SnapRect(ref float x, ref float y, float w, float h)
        => RustHost.UiFrameSnapRect(in _s.Settings, ref x, ref y, w, h);

    /// <summary>The pull toward neighbouring windows' edges; the caller gates it on
    /// <see cref="EdgeThresh"/>.</summary>
    internal static void SnapToRects(ref float x, ref float y, float w, float h, ReadOnlySpan<NuiSnapRect> rects)
        => RustHost.UiFrameSnapToRects(ref x, ref y, w, h, rects);

    /// <summary>The pull of resized edges (<c>FrameEdge*</c>) toward neighbouring windows' edges, respecting size bounds;
    /// the caller gates it on <see cref="EdgeThresh"/>.</summary>
    internal static void SnapResizeToRects(byte edges, ref float x, ref float y, ref float w, ref float h,
                                           float minW, float maxW, float minH, float maxH, ReadOnlySpan<NuiSnapRect> rects)
        => RustHost.UiFrameSnapResizeToRects(edges, ref x, ref y, ref w, ref h, minW, maxW, minH, maxH, rects);

    /// <summary>A moved window's top-left: the grid, the screen edges, then (edge snap on) a neighbour's edge.</summary>
    internal static void SnapMove(ref float x, ref float y, float w, float h, ReadOnlySpan<NuiSnapRect> rects)
    {
        RustUiSnapSettings eff = EffectiveSettings;
        RustHost.UiFrameSnapMove(in eff, ref x, ref y, w, h, rects);
    }

    /// <summary>One side of a window resized by its far edge (<paramref name="axis"/> 0 = width, else height): the length
    /// the press began with plus the pointer's travel, its far edge on the grid, at least <paramref name="minLen"/>, and
    /// flush with the screen edge within the magnet -- the chat window's resize.</summary>
    internal static float SnapFar(byte axis, float origin, float startLen, float delta, float minLen)
        => RustHost.UiFrameSnapFar(in _s.Settings, axis, origin, startLen, delta, minLen);

    // ---- Sources ----

    /// <summary>The skip-mask bit of the source at <paramref name="order"/>.</summary>
    internal static uint Skip(int order) => order is >= 0 and <= Order.Max ? 1u << order : 0u;

    /// <summary>Whether a source holds slot <paramref name="order"/>.</summary>
    internal static bool HasSource(int order)
    {
        Source[] all = _s.Sources;
        for (int i = 0; i < all.Length; i++)
            if (all[i].Order == order) return true;
        return false;
    }

    /// <summary>Registers a window's rect as a snap target at slot <paramref name="order"/> (cold). A slot already
    /// held keeps its source, so registering twice is harmless.</summary>
    internal static void Register(int order, SnapRectProvider provider) => Add(new Source { Order = order, One = provider });

    /// <summary>Registers a source of several rects at slot <paramref name="order"/> (cold).</summary>
    internal static void Register(int order, SnapRectsWriter writer) => Add(new Source { Order = order, Many = writer });

    private static void Add(Source src)
    {
        if (src.Order is < 0 or > Order.Max) throw new ArgumentOutOfRangeException(nameof(src), src.Order, "snap source slot is 0..31");
        lock (_s.Gate)
        {
            Source[] old = _s.Sources;
            for (int i = 0; i < old.Length; i++)
                if (old[i].Order == src.Order) return;
            var next = new Source[old.Length + 1];
            int at = 0;
            while (at < old.Length && old[at].Order < src.Order) { next[at] = old[at]; at++; }
            next[at] = src;
            for (int i = at; i < old.Length; i++) next[i + 1] = old[i];
            _s.Sources = next;
        }
    }

    /// <summary>Drops the source at slot <paramref name="order"/> (cold; a self-check's cleanup).</summary>
    internal static void Unregister(int order)
    {
        lock (_s.Gate)
        {
            Source[] old = _s.Sources;
            int at = -1;
            for (int i = 0; i < old.Length; i++)
                if (old[i].Order == order) { at = i; break; }
            if (at < 0) return;
            var next = new Source[old.Length - 1];
            for (int i = 0, j = 0; i < old.Length; i++)
                if (i != at) next[j++] = old[i];
            _s.Sources = next;
        }
    }

    /// <summary>Writes every registered window's rect into <paramref name="dst"/> in slot order, past the slots in
    /// <paramref name="skip"/> and the item <paramref name="exclude"/>; answers how many. Allocates nothing: a server NUI
    /// window's drag asks inside the NUI render.</summary>
    internal static int Fill(Span<NuiSnapRect> dst, object? exclude = null, uint skip = 0)
    {
        var sink = new SnapRectSink(dst, exclude);
        Source[] all = _s.Sources;
        for (int i = 0; i < all.Length; i++)
        {
            Source src = all[i];
            if ((skip & (1u << src.Order)) != 0) continue;
            if (src.Many != null) src.Many(ref sink);
            else if (src.One != null && src.One(out var r)) sink.Add(r);
        }
        return sink.Count;
    }

    /// <summary>The rects a CX window's drag snaps against, asked once as the drag starts (cold): every registered
    /// window but the skipped slots, then any open server NUI window's.</summary>
    internal static NuiSnapRect[] Gather(uint skip, bool includeNui = true) => Gather(skip, null, includeNui);

    /// <summary><see cref="Gather(uint, bool)"/> leaving out the item <paramref name="exclude"/> of a several-rect source
    /// (the chat window being dragged). While a self-check injects neighbours (<see cref="Inject"/>) it answers those.</summary>
    internal static NuiSnapRect[] Gather(uint skip, object? exclude, bool includeNui = true)
    {
        SnapState s = _s;
        if (s.Injecting) return s.InjectedRects ?? Array.Empty<NuiSnapRect>();
        Span<NuiSnapRect> buf = stackalloc NuiSnapRect[GatherCap + NuiCap + NativeCap];
        int n = Fill(buf[..GatherCap], exclude, skip);
        if (includeNui) n += RustHost.NuiPlaceRects(buf.Slice(n, NuiCap));
        n += RustHost.NativePanelsRects(buf.Slice(n, NativeCap));
        return n == 0 ? Array.Empty<NuiSnapRect>() : buf[..n].ToArray();
    }

    /// <summary>Stands <paramref name="rects"/> in for every neighbour a gather finds, and <paramref name="viewport"/>
    /// (when given) for <see cref="Viewport"/>, until <see cref="EndInject"/> (a self-check, so a drag's numbers do
    /// not depend on what else is open).</summary>
    internal static void Inject(NuiSnapRect[]? rects, (float W, float H)? viewport = null)
    {
        lock (_s.Gate)
        {
            _s.InjectedRects = rects;
            _s.InjectedViewport = viewport;
            _s.Injecting = true;
        }
    }

    internal static void EndInject()
    {
        lock (_s.Gate)
        {
            _s.Injecting = false;
            _s.InjectedRects = null;
            _s.InjectedViewport = null;
        }
    }

    // ---- The grid's placing sources ----

    /// <summary>Registers a window that is placed without a <see cref="WindowFrame"/> (a server NUI window, a hand-rolled
    /// drag): while <paramref name="placing"/> answers true the alignment grid shows (cold; the predicate must allocate
    /// nothing). The same delegate twice is one source.</summary>
    internal static void RegisterPlacing(Func<bool> placing)
    {
        if (placing == null) return;
        lock (_s.Gate)
        {
            Func<bool>[] old = _s.Placing;
            if (Array.IndexOf(old, placing) >= 0) return;
            var next = new Func<bool>[old.Length + 1];
            Array.Copy(old, next, old.Length);
            next[old.Length] = placing;
            _s.Placing = next;
        }
    }

    /// <summary>Drops a placing source (cold; a self-check's cleanup).</summary>
    internal static void UnregisterPlacing(Func<bool> placing)
    {
        lock (_s.Gate)
        {
            Func<bool>[] old = _s.Placing;
            int at = Array.IndexOf(old, placing);
            if (at < 0) return;
            var next = new Func<bool>[old.Length - 1];
            for (int i = 0, j = 0; i < old.Length; i++)
                if (i != at) next[j++] = old[i];
            _s.Placing = next;
        }
    }

    /// <summary>True while a framed window that shows the grid, or a registered placing source, is being placed (hot,
    /// allocation-free).</summary>
    internal static bool AnyPlacing
    {
        get
        {
            if (WindowFrame.AnyPlacing) return true;
            Func<bool>[] all = _s.Placing;
            for (int i = 0; i < all.Length; i++)
                if (all[i]()) return true;
            return false;
        }
    }

    /// <summary>True when the alignment grid draws: <c>ui.snap</c> on, a grid pitch, and a window being placed.</summary>
    internal static bool GridShown => UiKnobs.Snap.V && UiKnobs.GridPx.V > 0 && AnyPlacing && !Suppressed;
}

/// <summary>Where a <see cref="WindowSnap.SnapRectsWriter"/> writes: a fixed buffer, filled until it is full, and the
/// item the gather leaves out.</summary>
internal ref struct SnapRectSink
{
    private readonly Span<NuiSnapRect> _dst;
    private int _n;

    /// <summary>The item (a chat window, say) the gather leaves out, or null.</summary>
    public readonly object? Exclude;

    internal SnapRectSink(Span<NuiSnapRect> dst, object? exclude)
    {
        _dst = dst;
        _n = 0;
        Exclude = exclude;
    }

    public readonly int Count => _n;

    /// <summary>Adds a rect, dropped once the buffer is full.</summary>
    public void Add(float x, float y, float w, float h)
    {
        if (_n < _dst.Length) _dst[_n++] = new NuiSnapRect { X = x, Y = y, W = w, H = h };
    }

    public void Add((float X, float Y, float W, float H) r) => Add(r.X, r.Y, r.W, r.H);
}
