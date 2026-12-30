using System;
using CX.Framework;

namespace CX.Ui;

/// <summary>A window's outer margins: the frame it draws around its rect (the minimap's ring), which a move snaps and
/// clamps with the rect and a square resize keeps clear of the screen.</summary>
internal readonly record struct FrameMargins(float L, float T, float R, float B);

/// <summary>How a far edge's resize lands when the frame snaps (<see cref="WindowFrame.ResizeSnap"/>).</summary>
internal enum FrameResizeSnap : byte
{
    /// <summary>The floor and the cap only.</summary>
    None = RustHost.FrameResizeFree,
    /// <summary>The chat window's: the far edge on the grid, then flush with the screen edge or a neighbouring
    /// window's edge within the magnet; a near edge moves freely unless snapped to a neighbour.</summary>
    Far = RustHost.FrameResizeFarSnap,
    /// <summary>The dialog's: either edge on the grid, no screen-edge magnet, a near edge kept on screen.</summary>
    Grid = RustHost.FrameResizeGrid,
}

/// <summary>Which cursor a frame asks for over its window (<see cref="WindowFrame.Cursor"/>).</summary>
internal enum FrameCursor : byte
{
    /// <summary>Resize over a resize zone, Move over the move handle, unless <see cref="WindowFrame.CursorVeto"/> says no.</summary>
    Zones,
    /// <summary>None: the window's own regions decide (the quickcast bar, the tab-target frame).</summary>
    None,
}

/// <summary>The framework's mover for one window: press, motion and release drive a move or a resize
/// (<c>cx_core::ui::window_frame::FrameGrab</c>), behind an optional click-vs-drag threshold and lock, with the
/// window's size limits, the screen clamp, and the grid / screen-edge / neighbour snap of <see cref="WindowSnap"/>.
/// The owner wires its window's pointer delegates to <see cref="Press"/>, <see cref="Motion"/> and
/// <see cref="Release()"/>, its focus-lost and close paths to <see cref="Cancel"/>, and saves in
/// <see cref="OnPlaced"/>. A frame moves either a registered <see cref="Window"/> (and becomes its move/resize cursor)
/// or any rect the owner keeps, through a get/set pair. Every option defaults to the round-1 frame's behaviour; the
/// geometry (zones, resize modes, clamp, square resize) is <c>cx_core::ui::window_frame</c>'s.</summary>
internal sealed class WindowFrame
{
    /// <summary>Every frame from a press until its release or cancel, for <see cref="AnyPlacing"/>; replaced whole on a
    /// change (cold: a press or a release), read without a lock.</summary>
    private sealed class FrameListState
    {
        public volatile WindowFrame[] All = Array.Empty<WindowFrame>();
        public readonly object Gate = new();
    }

    private static readonly FrameListState _list = new();

    private readonly Window? _window;
    private readonly Func<(float X, float Y, float W, float H)>? _get;
    private readonly Action<float, float, float, float>? _set;

    // ---- Lock and threshold ----

    /// <summary>True while the window is locked in place: no move or resize starts or continues (a click still lands).</summary>
    public Func<bool>? Locked;
    /// <summary>A lock arriving mid-drag drops the grab (true) or freezes it until the release (false).</summary>
    public bool CancelOnLock;
    /// <summary>The lock stops a resize as well as a move (false: the minimap's lock pins only its position).</summary>
    public bool LockStopsResize = true;
    /// <summary>Edges a lock leaves working (the chat window's grab bar): a resize by these alone goes on while locked.</summary>
    public byte LockFreeEdges;
    /// <summary>A locked press on a resize zone is still the frame's (true, nothing grabbed: the chat window's grip), or
    /// falls through to the move handle and the owner (false).</summary>
    public bool SwallowLockedZones;
    /// <summary>A press waits until the pointer travels this far (px) before it moves or resizes; a release short of it
    /// is a click (<see cref="OnClick"/>). 0 grabs at once.</summary>
    public float DragThreshold;
    /// <summary>The threshold counts at its own distance (the chat tab drag) rather than only beyond it (the minimap).</summary>
    public bool InclusiveThreshold;
    /// <summary>A resize waits for <see cref="DragThreshold"/> too (false: a press on a resize zone grabs at once, as the
    /// minimap's grip does while its body waits).</summary>
    public bool ThresholdResizes = true;

    // ---- Where a press grabs ----

    /// <summary>The smallest size a resize leaves (<see cref="MinSize"/>, when set, replaces them).</summary>
    public float MinW, MinH;
    /// <summary>The edges a resize may move (<c>RustHost.FrameEdge*</c>); 0 = not resizable.</summary>
    public byte ResizeEdges;
    /// <summary>A corner grip's reach and the side bands' depth, in design px scaled by <see cref="ZoneScale"/>; the
    /// defaults are <see cref="Window.Resizable"/>'s corner and no bands.</summary>
    public float GripPx = 12f, EdgePx;
    /// <summary>The corners that grip (<c>RustHost.FrameGrip*</c>), tried bottom-right, bottom-left, top-right, top-left;
    /// a corner grips only when both its edges are in <see cref="ResizeEdges"/>.</summary>
    public byte GripCorners = RustHost.FrameGripBottomRight;
    /// <summary>A near (left or top) zone counts its own boundary, as the dialog's do.</summary>
    public bool InclusiveZones;
    /// <summary>A point outside <see cref="ZoneRect"/> (its boundary inside) takes no zone, as the dialog's and the chat
    /// grip's.</summary>
    public bool ZonesInside;
    /// <summary>The region the zones are measured from (the dialog's body, under its title); null = the rect.</summary>
    public Func<(float X, float Y, float W, float H)>? ZoneRect;
    /// <summary>Vetoes side-band edges at a point (gets the point and the band edges, answers the ones that stand): the
    /// dialog's right band gives way to its scrollbar. Corner grips are not filtered.</summary>
    public Func<float, float, byte, byte>? BandFilter;
    /// <summary>The owner's own resize hit test, in place of the zones (answers <c>FrameEdge*</c>, masked by
    /// <see cref="ResizeEdges"/>).</summary>
    public Func<float, float, byte>? ResizeHandle;
    /// <summary>The scale of <see cref="GripPx"/>, <see cref="EdgePx"/> and <see cref="TitlePx"/>; null =
    /// <see cref="Metrics.Scale"/> (<c>static () => 1f</c> for the quickcast bar's unscaled zones).</summary>
    public Func<float>? ZoneScale;
    /// <summary>The move handle: the top strip this deep in design px (<see cref="Window.Draggable"/>'s), or the whole
    /// window when <see cref="MoveAnywhere"/>, or <see cref="MoveHandle"/>.</summary>
    public float TitlePx = 20f;
    /// <summary>The title strip counts its bottom boundary (the full map's header: <c>my &lt;= Y + 30s</c>).</summary>
    public bool TitleInclusive;
    public bool MoveAnywhere;
    /// <summary>The owner's own move-handle test, in place of the title strip (the chat tab bar, the gold prompt's title).</summary>
    public Func<float, float, bool>? MoveHandle;
    /// <summary>Whether the window can move at all (a resize-only frame sets false).</summary>
    public bool Movable = true;

    // ---- Cursor ----

    /// <summary>The cursor this frame asks for (<see cref="FrameCursor.None"/> leaves it to the window's regions).</summary>
    public FrameCursor Cursor = FrameCursor.Zones;
    /// <summary>Points where the frame asks for no cursor though a press would grab there (a close button).</summary>
    public Func<float, float, bool>? CursorVeto;

    // ---- Move ----

    /// <summary>Keep the window inside the screen as it moves.</summary>
    public bool Clamp = true;
    /// <summary>Clamp even before the viewport is known (a 0 viewport pins the window at 0, as the full map's and
    /// Workshop's clamps always did).</summary>
    public bool ClampAlways;
    /// <summary>The screen a move clamps to, and a square resize fits in; null = <see cref="WindowSnap.Viewport"/>.</summary>
    public Func<(float W, float H)>? Viewport;
    /// <summary>The span a move is clamped into, in place of the viewport.</summary>
    public Func<(float X, float Y, float W, float H)>? ClampRect;
    /// <summary>The size a move snaps and clamps, when the drawn window differs from the rect (the dialog's panel).</summary>
    public Func<(float W, float H)>? MoveSize;
    /// <summary>The outer margins at a width: a move snaps and clamps the rect with them, and a square resize anchors past
    /// them (the minimap's ring).</summary>
    public Func<float, FrameMargins>? Margins;

    // ---- Snap ----

    /// <summary>Snap to the grid, the screen edges and the other windows as it moves or resizes.</summary>
    public bool Snap = true;
    /// <summary>With <see cref="Snap"/>, also pull a move (or <see cref="FrameResizeSnap.Far"/> resize) flush to the
    /// other windows (the FPS readout only takes the grid and the screen edges).</summary>
    public bool SnapNeighbours = true;
    /// <summary>How a resize lands with <see cref="Snap"/> on; without it every resize is
    /// <see cref="FrameResizeSnap.None"/>.</summary>
    public FrameResizeSnap ResizeSnap = FrameResizeSnap.Far;
    /// <summary>The alignment grid shows while this window is placed (when <c>ui.snap</c> is on).</summary>
    public bool ShowsGrid = true;
    /// <summary>The grid shows only once the grab has moved the window (Workshop's).</summary>
    public bool GridAfterMotion;
    /// <summary>This window's own snap slot (<see cref="WindowSnap.Order"/>), left out of its gather; -1 for none.</summary>
    public int SnapOrder = -1;
    /// <summary>The item a several-rect source leaves out of this window's gather (the chat window being dragged).</summary>
    public object? SnapExclude;
    /// <summary>A move press gathers the neighbours itself (false: the owner hands them over with
    /// <see cref="UseSnapRects"/>, as Workshop gathers outside its lock).</summary>
    public bool GatherOnPress = true;

    // ---- Resize ----

    /// <summary>The floor at the time of a resize, in place of <see cref="MinW"/>/<see cref="MinH"/>.</summary>
    public Func<(float W, float H)>? MinSize;
    /// <summary>The cap at the time of a resize (the room to the screen's edge, say); null = none.</summary>
    public Func<(float W, float H)>? MaxSize;
    /// <summary>A floor above the cap gives way to the cap (the quickcast bar) rather than the cap to the floor (the map).</summary>
    public bool MinBoundedByMax;
    /// <summary>The rect a resize starts from, when it is not the drawn one (the dialog's width and height knob).</summary>
    public Func<(float X, float Y, float W, float H)>? SizeRect;
    /// <summary>The resize keeps the window square, anchored at the corner opposite the grip (the minimap): the rect is
    /// the side wide and the side plus <see cref="SquareExtraH"/> tall.</summary>
    public bool Square;
    /// <summary>The strip a square window carries under its side (the minimap's pill row).</summary>
    public Func<float>? SquareExtraH;

    // ---- Outcomes ----

    /// <summary>After a release that moved (false) or resized (true) the window: save its placement here.</summary>
    public Action<bool>? OnPlaced;
    /// <summary>After each motion that moved (false) or resized (true) the window: re-lay it out here.</summary>
    public Action<bool>? OnApplied;
    /// <summary>A release that never passed <see cref="DragThreshold"/>.</summary>
    public Action? OnClick;

    private RustUiFrameGrab _grab;
    private bool _moved;
    private float _pressX, _pressY, _grabX, _grabY, _startX, _startY, _startW, _startH, _anchorX, _anchorY;
    private NuiSnapRect[] _snapRects = Array.Empty<NuiSnapRect>();

    /// <summary>A frame that moves a registered window and gives it its move/resize cursor.</summary>
    public WindowFrame(Window window)
    {
        _window = window ?? throw new ArgumentNullException(nameof(window));
        window.Frame = this;
    }

    /// <summary>A frame that moves a rect the owner keeps (a layout, knobs): <paramref name="get"/> reads it,
    /// <paramref name="set"/> writes a placed one. No window takes its cursor.</summary>
    public WindowFrame(Func<(float X, float Y, float W, float H)> get, Action<float, float, float, float> set)
    {
        _get = get ?? throw new ArgumentNullException(nameof(get));
        _set = set ?? throw new ArgumentNullException(nameof(set));
    }

    /// <summary>Puts the frame on the list once (cold: a press).</summary>
    private void Track()
    {
        lock (_list.Gate)
        {
            WindowFrame[] old = _list.All;
            if (Array.IndexOf(old, this) >= 0) return;
            var next = new WindowFrame[old.Length + 1];
            Array.Copy(old, next, old.Length);
            next[old.Length] = this;
            _list.All = next;
        }
    }

    /// <summary>Takes the frame off the list (cold: a release, a cancel, a detach).</summary>
    private void Untrack()
    {
        lock (_list.Gate)
        {
            WindowFrame[] old = _list.All;
            int at = Array.IndexOf(old, this);
            if (at < 0) return;
            var next = new WindowFrame[old.Length - 1];
            for (int i = 0, j = 0; i < old.Length; i++)
                if (i != at) next[j++] = old[i];
            _list.All = next;
        }
    }

    /// <summary>The window this frame moves; throws for a frame over an owner's rect (<see cref="HasWindow"/>).</summary>
    public Window Window => _window ?? throw new InvalidOperationException("this WindowFrame moves an owner's rect, not a Window");

    public bool HasWindow => _window != null;

    /// <summary>The rect the frame moves: the window's, or the owner's through its get/set pair.</summary>
    public (float X, float Y, float W, float H) Rect
    {
        get
        {
            if (_window is { } w) return (w.X, w.Y, w.W, w.H);
            return _get!();
        }
        set
        {
            if (_window is { } w) { w.X = value.X; w.Y = value.Y; w.W = value.W; w.H = value.H; }
            else _set!(value.X, value.Y, value.W, value.H);
        }
    }

    /// <summary>Forgets the frame (cold): the window's cursor falls back to its own flags.</summary>
    public void Detach()
    {
        Cancel();
        if (_window != null && ReferenceEquals(_window.Frame, this)) _window.Frame = null;
    }

    /// <summary>From a press until its release or cancel.</summary>
    public bool Active => _grab.Kind != RustHost.FrameGrabNone;

    /// <summary>Moving or resizing (past the threshold).</summary>
    public bool Placing => _grab.Kind == RustHost.FrameGrabMove || _grab.Kind == RustHost.FrameGrabResize;

    /// <summary>Resizing (past the threshold): a rect setter tells a resize from a move by this.</summary>
    public bool Resizing => _grab.Kind == RustHost.FrameGrabResize;

    /// <summary>The edges the grab resizes by (<c>FrameEdge*</c>), 0 for a move or no grab.</summary>
    public byte GrabEdges => _grab.Edges;

    /// <summary>A motion has moved or resized the window since the press.</summary>
    public bool Moved => _moved;

    /// <summary>The pointer as the last press, motion or release handed it over.</summary>
    public float LastX { get; private set; }
    public float LastY { get; private set; }

    private bool ShowingGrid => ShowsGrid && Placing && (!GridAfterMotion || _moved);

    /// <summary>True while any framed window that shows the grid is being placed (see <see cref="WindowSnap.GridShown"/>).</summary>
    public static bool AnyPlacing
    {
        get
        {
            WindowFrame[] all = _list.All;
            for (int i = 0; i < all.Length; i++)
                if (all[i].ShowingGrid) return true;
            return false;
        }
    }

    /// <summary>True while any framed window (whether or not it shows the alignment grid) has applied at least one
    /// move or resize step during its current grab.</summary>
    internal static bool AnyMovedPlacing
    {
        get
        {
            WindowFrame[] all = _list.All;
            for (int i = 0; i < all.Length; i++)
                if (all[i].Placing && all[i].Moved) return true;
            return false;
        }
    }

    private bool IsLocked => Locked?.Invoke() ?? false;

    /// <summary>Whether a lock stops a grab by <paramref name="edges"/> (0: a move).</summary>
    private bool LockStops(byte edges) => edges == 0 || (LockStopsResize && (edges & ~LockFreeEdges) != 0);

    /// <summary>Whether a grab by <paramref name="edges"/> is stopped now: by this window's own lock, or, for a move, by
    /// the player's lock on every window (<c>ui.lockwindows</c>), which leaves resizing alone.</summary>
    private bool Stopped(byte edges) => (edges == 0 && UiKnobs.LockWindows.V) || (IsLocked && LockStops(edges));

    private float Scale => ZoneScale?.Invoke() ?? Metrics.Scale;

    /// <summary>The resize edges under a point, 0 for none: <see cref="ResizeHandle"/> when set, else a grip corner first,
    /// then the side bands (<c>cx_core::ui::window_frame::zone_edges</c>).</summary>
    public byte EdgesAt(float px, float py)
    {
        if (ResizeEdges == 0) return 0;
        if (ResizeHandle != null) return (byte)(ResizeHandle(px, py) & ResizeEdges & 15);
        var r = ZoneRect?.Invoke() ?? Rect;
        float s = Scale;
        var z = new RustUiFrameZones
        {
            X = r.X, Y = r.Y, W = r.W, H = r.H,
            Grip = GripPx * s, Edge = EdgePx * s,
            Allowed = ResizeEdges, Grips = GripCorners,
            Inclusive = InclusiveZones ? (byte)1 : (byte)0,
            Bounded = ZonesInside ? (byte)1 : (byte)0,
        };
        if (BandFilter == null) return RustHost.UiFrameZoneEdges(in z, px, py);
        float edge = z.Edge;
        z.Edge = 0f;
        byte corner = RustHost.UiFrameZoneEdges(in z, px, py);
        if (corner != 0 || edge <= 0f) return corner;
        z.Edge = edge;
        byte bands = RustHost.UiFrameZoneEdges(in z, px, py);
        return bands == 0 ? (byte)0 : (byte)(BandFilter(px, py, bands) & bands);
    }

    /// <summary>Whether a press at the point would move the window.</summary>
    public bool MoveAt(float px, float py)
    {
        if (!Movable) return false;
        if (MoveHandle != null) return MoveHandle(px, py);
        if (MoveAnywhere) return true;
        float bottom = Rect.Y + TitlePx * Scale;
        return TitleInclusive ? py <= bottom : py < bottom;
    }

    /// <summary>The cursor this frame asks for at a point inside its window, or <see cref="CursorKind.None"/> to leave it
    /// to the window's regions: nothing while locked, under <see cref="FrameCursor.None"/> or a
    /// <see cref="CursorVeto"/>, else Resize over a resize zone, Move over the handle.</summary>
    public CursorKind CursorAt(float px, float py)
    {
        if (Cursor == FrameCursor.None || IsLocked) return CursorKind.None;
        if (CursorVeto != null && CursorVeto(px, py)) return CursorKind.None;
        if (EdgesAt(px, py) != 0) return CursorKind.Resize;
        return !UiKnobs.LockWindows.V && MoveAt(px, py) ? CursorKind.Move : CursorKind.None;
    }

    /// <summary>A left press at a point the owner found inside its window: true when the frame took it (a grab, with a
    /// threshold a click candidate, which a lock does not stop, or a locked zone under
    /// <see cref="SwallowLockedZones"/>).</summary>
    public bool Press(float mx, float my)
    {
        LastX = mx; LastY = my;
        byte edges = EdgesAt(mx, my);
        if (edges == 0 && !MoveAt(mx, my)) return false;
        if (edges != 0 && SwallowLockedZones && Stopped(edges)) return true;
        return Take(mx, my, edges);
    }

    /// <summary>A grab the owner's own hit test chose: <paramref name="edges"/> 0 moves, else resizes by those edges.
    /// The lock, threshold and snap options apply as for <see cref="Press"/>.</summary>
    public bool Grab(float mx, float my, byte edges)
    {
        LastX = mx; LastY = my;
        return Take(mx, my, (byte)(edges & 15));
    }

    private bool Take(float mx, float my, byte edges)
    {
        bool lockHere = Stopped(edges);
        bool pending = DragThreshold > 0f && (edges == 0 || ThresholdResizes);
        if (!RustHost.UiFrameGrabPress(ref _grab, edges, lockHere, pending))
        {
            Untrack();
            return false;
        }
        Track();
        var r = Rect;
        _moved = false;
        _pressX = mx; _pressY = my;
        _grabX = mx - r.X; _grabY = my - r.Y;
        var s = edges != 0 && SizeRect != null ? SizeRect() : r;
        _startX = s.X; _startY = s.Y; _startW = s.W; _startH = s.H;
        if (edges != 0 && Square)
        {
            bool gl = (edges & RustHost.FrameEdgeLeft) != 0, gt = (edges & RustHost.FrameEdgeTop) != 0;
            FrameMargins m = Margins?.Invoke(s.W) ?? default;
            float extra = SquareExtraH?.Invoke() ?? 0f;
            _anchorX = RustHost.UiFrameAnchorOf(s.X, s.W, m.L, m.R, gl);
            _anchorY = RustHost.UiFrameAnchorOf(s.Y, s.W + extra, m.T, m.B, gt);
        }
        if (GatherOnPress)
            _snapRects = Snap && SnapNeighbours && !lockHere && WindowSnap.EdgeThresh > 0f
                && (edges == 0 || ResizeSnap == FrameResizeSnap.Far)
                ? WindowSnap.Gather(WindowSnap.Skip(SnapOrder), SnapExclude)
                : Array.Empty<NuiSnapRect>();
        return true;
    }

    /// <summary>Hands over the neighbours a move snaps to, gathered by the owner (<see cref="GatherOnPress"/> false); the
    /// release or cancel drops them.</summary>
    public void UseSnapRects(NuiSnapRect[] rects) => _snapRects = rects ?? Array.Empty<NuiSnapRect>();

    /// <summary>The rects a move of this window would snap to now (cold: it allocates the array).</summary>
    public NuiSnapRect[] GatherSnapRects() => WindowSnap.Gather(WindowSnap.Skip(SnapOrder), SnapExclude);

    /// <summary>A pointer motion: places the window when the grab applies. True while there is a grab (the motion is
    /// the frame's).</summary>
    public bool Motion(float mx, float my)
    {
        LastX = mx; LastY = my;
        if (_grab.Kind == RustHost.FrameGrabNone) return false;
        bool passed = _grab.Kind != RustHost.FrameGrabPending
            || RustHost.UiFrameDragPassed(mx - _pressX, my - _pressY, DragThreshold, InclusiveThreshold);
        bool locked = Stopped(_grab.Edges);
        byte step = RustHost.UiFrameGrabMotion(ref _grab, passed, locked, CancelOnLock);
        if (step == RustHost.FrameStepCancelled)
        {
            _snapRects = Array.Empty<NuiSnapRect>();
            Untrack();
        }
        if (step != RustHost.FrameStepApply) return true;
        bool resize = _grab.Kind == RustHost.FrameGrabResize;
        if (!resize) ApplyMove(mx, my);
        else if (Square) ApplySquare(mx, my);
        else ApplyResize(mx, my);
        _moved = true;
        OnApplied?.Invoke(resize);
        return true;
    }

    private (float W, float H) ViewportNow => Viewport?.Invoke() ?? WindowSnap.Viewport;

    private void ApplyMove(float mx, float my)
    {
        var r = Rect;
        float x = mx - _grabX, y = my - _grabY;
        var size = MoveSize?.Invoke() ?? (r.W, r.H);
        FrameMargins m = Margins?.Invoke(size.W) ?? default;
        bool margins = Margins != null;
        if (Snap && !WindowSnap.Suppressed)
        {
            if (!margins) WindowSnap.SnapMove(ref x, ref y, size.W, size.H, _snapRects);
            else
            {
                float ox = x - m.L, oy = y - m.T;
                WindowSnap.SnapMove(ref ox, ref oy, size.W + m.L + m.R, size.H + m.T + m.B, _snapRects);
                x = ox + m.L; y = oy + m.T;
            }
        }
        if (Clamp)
        {
            if (ClampRect != null)
            {
                var c = ClampRect();
                x = RustHost.UiFrameClampSpan(x, size.W, m.L, m.R, c.X, c.W);
                y = RustHost.UiFrameClampSpan(y, size.H, m.T, m.B, c.Y, c.H);
            }
            else
            {
                var (vw, vh) = ViewportNow;
                if (vw > 0f || ClampAlways) x = margins ? RustHost.UiFrameClampSpan(x, size.W, m.L, m.R, 0f, vw) : Window.ClampAxis(x, size.W, vw);
                if (vh > 0f || ClampAlways) y = margins ? RustHost.UiFrameClampSpan(y, size.H, m.T, m.B, 0f, vh) : Window.ClampAxis(y, size.H, vh);
            }
        }
        Rect = (x, y, r.W, r.H);
    }

    private byte ResizeMode => Snap ? (byte)ResizeSnap : RustHost.FrameResizeFree;

    private void Bounds(out (float W, float H) min, out (float W, float H) max)
    {
        min = MinSize?.Invoke() ?? (MinW, MinH);
        max = MaxSize?.Invoke() ?? (float.PositiveInfinity, float.PositiveInfinity);
        if (MaxSize == null) return;
        RustHost.UiFrameSizeBounds(ref min.W, ref max.W, MinBoundedByMax);
        RustHost.UiFrameSizeBounds(ref min.H, ref max.H, MinBoundedByMax);
    }

    /// <summary>Each moved edge in <see cref="ResizeSnap"/>'s mode: a far edge lengthens from the press's rect, a near
    /// edge moves with the pointer and keeps the opposite edge still, between the floor and the cap.</summary>
    private void ApplyResize(float mx, float my)
    {
        byte e = _grab.Edges, mode = ResizeMode;
        float dx = mx - _pressX, dy = my - _pressY;
        float x = _startX, y = _startY, ww = _startW, hh = _startH;
        Bounds(out var min, out var max);
        bool r = (e & RustHost.FrameEdgeRight) != 0, b = (e & RustHost.FrameEdgeBottom) != 0;
        RustUiSnapSettings snap = WindowSnap.EffectiveSettings;
        if (r || (e & RustHost.FrameEdgeLeft) != 0)
            (x, ww) = RustHost.UiFrameResizeAxis(in snap, 0, mode, r, _startX, _startW, dx, min.W, max.W);
        if (b || (e & RustHost.FrameEdgeTop) != 0)
            (y, hh) = RustHost.UiFrameResizeAxis(in snap, 1, mode, b, _startY, _startH, dy, min.H, max.H);
        if (Snap && SnapNeighbours && mode == RustHost.FrameResizeFarSnap
            && snap.EdgeThresh > 0f && _snapRects.Length > 0)
            WindowSnap.SnapResizeToRects(e, ref x, ref y, ref ww, ref hh, min.W, max.W, min.H, max.H, _snapRects);
        Rect = (x, y, ww, hh);
    }

    /// <summary>The minimap's square resize: the side follows the pointer's larger travel from the anchored corner,
    /// fits between the anchor and the screen, and is pulled flush to a screen edge within the magnet.</summary>
    private void ApplySquare(float mx, float my)
    {
        byte e = _grab.Edges;
        bool gl = (e & RustHost.FrameEdgeLeft) != 0, gt = (e & RustHost.FrameEdgeTop) != 0;
        Bounds(out var min, out var max);
        float extra = SquareExtraH?.Invoke() ?? 0f;
        float next = RustHost.UiFrameSquareTarget(_startW, mx - _pressX, my - _pressY, gl, gt, min.W, max.W);
        FrameMargins m = Margins?.Invoke(next) ?? default;
        var (vw, vh) = ViewportNow;
        RustUiSnapSettings s = Snap ? WindowSnap.EffectiveSettings : default;
        next = RustHost.UiFrameSquareFit(in s, next, _anchorX, _anchorY, gl, gt, m.L + m.R, m.T + m.B, extra, min.W, max.W, vw, vh);
        m = Margins?.Invoke(next) ?? default;
        float x = RustHost.UiFramePlaceFromAnchor(_anchorX, next, m.L, m.R, gl);
        float y = RustHost.UiFramePlaceFromAnchor(_anchorY, next + extra, m.T, m.B, gt);
        Rect = (x, y, next, next + extra);
    }

    /// <summary>The left release: ends the grab and reports it -- <see cref="OnPlaced"/> after a move or resize,
    /// <see cref="OnClick"/> after a click. True when there was a grab.</summary>
    public bool Release()
    {
        if (_grab.Kind == RustHost.FrameGrabNone) return false;
        byte how = RustHost.UiFrameGrabRelease(ref _grab);
        _snapRects = Array.Empty<NuiSnapRect>();
        Untrack();
        if (how == RustHost.FrameReleaseMoved) OnPlaced?.Invoke(false);
        else if (how == RustHost.FrameReleaseResized) OnPlaced?.Invoke(true);
        else if (how == RustHost.FrameReleaseClick) OnClick?.Invoke();
        return true;
    }

    /// <summary><see cref="Release()"/> at a point, kept as <see cref="LastX"/>/<see cref="LastY"/> for an
    /// <see cref="OnClick"/> that needs it.</summary>
    public bool Release(float mx, float my)
    {
        LastX = mx; LastY = my;
        return Release();
    }

    /// <summary>Drops the grab with no save and no click (focus lost, the window closed); true when there was one. The
    /// window stays where the last motion put it.</summary>
    public bool Cancel()
    {
        _snapRects = Array.Empty<NuiSnapRect>();
        bool had = RustHost.UiFrameGrabCancel(ref _grab);
        if (had) Untrack();
        return had;
    }

    /// <summary>Registers this window's rect as a snap target at <paramref name="order"/> while
    /// <paramref name="visible"/> holds (cold; the provider allocates nothing when asked). Idempotent per slot: the
    /// first registration keeps it.</summary>
    public void RegisterSnapTarget(int order, Func<bool> visible)
    {
        SnapOrder = order;
        WindowSnap.Register(order, (out (float X, float Y, float W, float H) r) =>
        {
            r = Rect;
            return r.W > 0f && r.H > 0f && visible();
        });
    }
}
