using System;
using CX.Engine;
using CX.Framework;
using CX.Services.Quickbar;
using CX.Services.Setup;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Map;

/// <summary>
/// Persistent MMO-style HUD Minimap supporting both circular (hardware circle-clipped with orbiting
/// N/E/S/W compass ticks and rim micro-buttons) and square shapes, camera rotation or North-Up,
/// MoveFade opacity, lock/unlock drag, click-through with Alt-override, and full pin/marker interaction.
/// </summary>
internal sealed class MinimapWindow
{
    private const byte BtnLeft = 1, BtnRight = 3;
    private const float MinDesignSize = 140f, MaxDesignSize = 360f;
    /// <summary>Design width of the clock-only shape, and the strip its default place leaves at the
    /// bottom: the stock compass, whose top edge is 130 px up, and a gap.</summary>
    private const float ClockDesignW = 104f, CompassClearH = 138f;
    private const float ZoomStep = 0.5f;
    /// <summary>Design pixels between the rim and the area's edge under <c>map.withinarea</c>: room for the player's
    /// arrow and the compass badges.</summary>
    private const float AreaInset = 10f;

    private readonly Tooltip _tip = new();
    private readonly object _tipKeyHit = new();
    private readonly object _tipKeyBtn = new();
    private readonly object _tipKeyGrip = new();
    private readonly object _tipKeyPill = new();

    public float X, Y, Size = 210f;
    public float TotalH => ClockOnly ? _pillH : Size + _pillH + 3f * Metrics.Scale;

    /// <summary>Outer visual margins by which rim micro-buttons and compass badges protrude past <c>(X, Y, Size, TotalH)</c>.</summary>
    public CxMinimapMargins OuterMargins(float size)
        => ClockOnly ? default : RustHost.MapMinimapMargins(size, Metrics.Scale, IsCircle, LabelAbove, MapKnobs.Rotate.V);

    /// <summary>Outer visual bounding rect including protruding rim controls, for viewport clamping and window snapping.</summary>
    public (float X, float Y, float W, float H) OuterRect
    {
        get
        {
            CxMinimapMargins m = OuterMargins(Size);
            return (X - m.Left, Y - m.Top, Size + m.Left + m.Right, TotalH + m.Top + m.Bottom);
        }
    }
    private float _pillH, _pillY0, _mapTopY;
    private float _cx, _cy, _innerR, _outerR;
    private float _mapX, _mapY, _mapW, _mapH;

    private static readonly (float Deg, string Label, string Tip)[] CircleMicroSpecs =
    {
        (-38f, "M", "Open Full Area Map (M)"),
        (-12f, "+", "Zoom Minimap In"),
        (14f, "-", "Zoom Minimap Out"),
        (142f, "P", "Quick Map Pin at My Position"),
        (168f, "R", "Toggle Camera-Rotate / North-Up"),
    };

    private static readonly (string Label, string Tip)[] SquareMicroSpecs =
    {
        ("M", "Open Full Area Map (M)"),
        ("+", "Zoom Minimap In"),
        ("-", "Zoom Minimap Out"),
        ("P", "Quick Map Pin at My Position"),
        ("R", "Toggle Camera-Rotate / North-Up"),
    };

    private static readonly (float Offset, string Label, bool IsNorth)[] CardinalDirs =
    {
        (-MathF.PI * 0.5f, "N", true),
        (0f, "E", false),
        (MathF.PI * 0.5f, "S", false),
        (MathF.PI, "W", false),
    };

    // 5 hover-reveal micro-buttons: Expand (0), Zoom+ (1), Zoom- (2), QuickPin (3), Rotate (4)
    private readonly (float Cx, float Cy, float R, string Label, string Tip)[] _microBtns = new (float, float, float, string, string)[5];
    private int _hoverMicro = -1;
    private bool _hoveredWidget;
    private float _hoverReveal;
    private MapHit _hoveredHit;
    private string _hoveredTip = "";
    private double _lastDrawSec;

    // Cached info-pill right text & tooltip so steady frames allocate nothing.
    private int _pillPx = int.MinValue, _pillPy, _pillHour = -1, _pillMin = -1, _pillFlags = -1;
    private string _pillTag = "";
    private string _pillRightText = "";

    private int _pressBtn;
    private int _pressMicro = -1;

    private bool _hoverResize;
    private bool _gripLeft, _gripTop;

    /// <summary>The minimap's mover: the body drags past 5 px (a shorter press is a map click), the inner-corner grip
    /// resizes at once and keeps the window square, anchored at the opposite outer corner.</summary>
    private readonly WindowFrame _frame;
    /// <summary>The viewport the last pointer motion handed over: a drag clamps and a resize fits to it.</summary>
    private int _vw, _vh;

    public Action? OnOpenFullMap;
    public Action<float, float, float>? OnRequestQuickPin;
    public Action<uint>? OnClickAreaPin;
    public Action<uint, float, float, float, string>? OnClickPlayerPin;
    public Action<string>? OnClickServerMarker;
    public Action<float, float, float>? OnDmJump;
    public Action<float, float, float>? OnWalkTo;
    public Action<float, float>? OnPingAt;
    public Action<float, float, float, float, MapHit>? OnContextMenu;
    public Action<float, float>? OnMoved;
    public Action<float>? OnResized;

    /// <summary>The map is left out: the info pill alone draws, with just the clock (<c>map.shape=clock</c>).</summary>
    public static bool ClockOnly => MapKnobs.Shape.V == MapKnobs.ShapeClock;
    public bool IsCircle => MapKnobs.Shape.V != MapKnobs.ShapeSquare && !ClockOnly;
    public bool LabelAbove => MapKnobs.LabelPos.V == MapKnobs.LabelAbove;
    public bool GripLeft => _gripLeft;
    public bool GripTop => _gripTop;
    public bool Placing => _frame.Placing;
    public bool Hovered => _hoveredWidget || _tip.Hovering;
    public bool Grabbing => _frame.Active;

    public MinimapWindow()
    {
        _frame = new WindowFrame(() => (X, Y, Size, TotalH), (x, y, w, _) => { X = x; Y = y; Size = w; })
        {
            Locked = static () => MapKnobs.Lock.V,
            LockStopsResize = false,
            DragThreshold = 5f,
            ThresholdResizes = false,
            ResizeEdges = (byte)(RustHost.FrameEdgeLeft | RustHost.FrameEdgeTop | RustHost.FrameEdgeRight | RustHost.FrameEdgeBottom),
            ResizeHandle = (px, py) => InResizeGrip(px, py) ? GripEdges : (byte)0,
            Square = true,
            SquareExtraH = () => _pillH + 3f * Metrics.Scale,
            Margins = w =>
            {
                CxMinimapMargins m = OuterMargins(w);
                return new FrameMargins(m.Left, m.Top, m.Right, m.Bottom);
            },
            MinSize = static () => (MinDesignSize * Metrics.Scale, MinDesignSize * Metrics.Scale),
            MaxSize = static () => (MaxDesignSize * Metrics.Scale, MaxDesignSize * Metrics.Scale),
            Viewport = () => (_vw, _vh),
            ClampAlways = true,
            SnapOrder = WindowSnap.Order.Minimap,
            Cursor = FrameCursor.None,
            OnApplied = resize =>
            {
                if (resize) ComputeGeometry(_vw, _vh);
            },
            OnPlaced = resize =>
            {
                if (!resize)
                {
                    OnMoved?.Invoke(X, Y);
                    return;
                }
                float designSize = Math.Clamp(MathF.Round(Size / Metrics.Scale), MinDesignSize, MaxDesignSize);
                OnResized?.Invoke(designSize);
            },
        };
    }

    /// <summary>The edges the inner-corner grip resizes by (<c>RustHost.FrameEdge*</c>).</summary>
    private byte GripEdges
        => (byte)((_gripLeft ? RustHost.FrameEdgeLeft : RustHost.FrameEdgeRight)
                  | (_gripTop ? RustHost.FrameEdgeTop : RustHost.FrameEdgeBottom));

    public void EnsurePlaced(int vw, int vh)
    {
        float s = Metrics.Scale;
        Size = DesignSize * s;
        _pillH = 22f * s;
        float totalH = TotalH;
        CxMinimapMargins m = OuterMargins(Size);
        float below = ClockOnly ? CompassClearH * Metrics.GameUiScale : MathF.Max(18f * s, m.Bottom + 8f * s);
        if (!ClockOnly && SetupKnobs.LikeGame && QuickbarService.CompassShows) below = CompassClearH * Metrics.GameUiScale + m.Bottom;

        MapKnobs.MinimapPlacement.EnsureAnchored(vw, vh, Size, totalH);
        MapKnobs.MinimapPlacement.ResolvePosition(vw, vh, Size, totalH,
            MathF.Max(m.Left + 8f * s, vw - Size - MathF.Max(18f * s, m.Right + 8f * s)),
            MathF.Max(m.Top + 8f * s, vh - totalH - below),
            out X, out Y);
        ComputeGeometry(vw, vh);
    }

    private static float DesignSize => ClockOnly ? ClockDesignW : MapKnobs.MinimapSize.V;

    public void ComputeGeometry(int vw, int vh)
    {
        float s = Metrics.Scale;
        if (!_frame.Resizing)
            Size = DesignSize * s;
        _pillH = 22f * s;
        float gap = 3f * s;
        float totalH = TotalH;
        CxMinimapMargins m = OuterMargins(Size);
        X = Math.Clamp(X, m.Left, MathF.Max(m.Left, vw - Size - m.Right));
        Y = Math.Clamp(Y, m.Top, MathF.Max(m.Top, vh - totalH - m.Bottom));

        if (!_frame.Resizing && vw > 0 && vh > 0)
        {
            // Place the resize grabber on the inner corner facing the open screen so a minimap
            // docked in any corner (including the default bottom-right) can grow cleanly into the screen.
            _gripLeft = X + Size * 0.5f > vw * 0.5f;
            _gripTop = Y + totalH * 0.5f > vh * 0.5f;
        }

        if (ClockOnly)
        {
            _pillY0 = Y;
            return;
        }

        bool above = LabelAbove;
        _pillY0 = above ? Y : Y + Size + gap;
        _mapTopY = above ? Y + _pillH + gap : Y;

        _cx = X + Size * 0.5f;
        _cy = _mapTopY + Size * 0.5f;
        _outerR = Size * 0.5f;
        _innerR = MathF.Max(20f, _outerR - 6f * s);

        if (IsCircle)
        {
            _mapX = _cx - _innerR;
            _mapY = _cy - _innerR;
            _mapW = _innerR * 2f;
            _mapH = _innerR * 2f;

            // Orbiting micro-buttons tucked neatly along left/right rim
            float br = 10.5f * s;
            float orbit = _outerR - 1f * s;
            for (int i = 0; i < CircleMicroSpecs.Length; i++)
            {
                float rad = CircleMicroSpecs[i].Deg * (MathF.PI / 180f);
                _microBtns[i] = (_cx + MathF.Cos(rad) * orbit, _cy + MathF.Sin(rad) * orbit, br, CircleMicroSpecs[i].Label, CircleMicroSpecs[i].Tip);
            }
        }
        else
        {
            float pad = 3f * s;
            _mapX = X + pad;
            _mapY = _mapTopY + pad;
            _mapW = MathF.Max(24f, Size - pad * 2f);
            _mapH = MathF.Max(24f, Size - pad * 2f);

            float br = 9.5f * s;
            float step = br * 2f + 4f * s;
            // Keep square micro-buttons clear of a top-right resize grabber when docked bottom-left
            bool gripTopRight = !_gripLeft && _gripTop && !above;
            float bx = gripTopRight ? X + pad + br + 2f * s : X + Size - pad - br - 2f * s;
            float by = _mapTopY + pad + br + 2f * s;
            for (int i = 0; i < SquareMicroSpecs.Length; i++)
                _microBtns[i] = (bx, by + i * step, br, SquareMicroSpecs[i].Label, SquareMicroSpecs[i].Tip);
        }
    }

    private bool InMapViewport(float px, float py)
    {
        if (ClockOnly) return false;
        if (IsCircle)
        {
            float dx = px - _cx, dy = py - _cy;
            return dx * dx + dy * dy <= _innerR * _innerR;
        }
        return px >= _mapX && px <= _mapX + _mapW && py >= _mapY && py <= _mapY + _mapH;
    }

    private bool InInfoPill(float px, float py)
    {
        float s = Metrics.Scale;
        float px0 = IsCircle ? X + 4f * s : X;
        float px1 = IsCircle ? X + Size - 4f * s : X + Size;
        return px >= px0 && px <= px1 && py >= _pillY0 && py <= _pillY0 + _pillH;
    }

    private void GripCorner(out float cx, out float cy)
    {
        float s = Metrics.Scale;
        bool inPill = _gripTop == LabelAbove;
        float x0 = (IsCircle && inPill) ? X + 4f * s : X;
        float x1 = (IsCircle && inPill) ? X + Size - 4f * s : X + Size;
        cx = _gripLeft ? x0 + 3f * s : x1 - 3f * s;
        cy = _gripTop ? Y + 3f * s : Y + TotalH - 3f * s;
    }

    private bool InResizeGrip(float px, float py)
    {
        if (MapKnobs.Lock.V || ClockOnly) return false;
        float s = Metrics.Scale;
        float g = 16f * s;
        GripCorner(out float cx, out float cy);
        float rx0 = _gripLeft ? cx - 4f * s : cx - g;
        float rx1 = _gripLeft ? cx + g : cx + 4f * s;
        float ry0 = _gripTop ? cy - 4f * s : cy - g;
        float ry1 = _gripTop ? cy + g : cy + 4f * s;
        return px >= rx0 && px <= rx1 && py >= ry0 && py <= ry1;
    }

    public bool Contains(float px, float py, int mods)
    {
        if (MapKnobs.ClickThrough.V && (mods & SdlKeymod.LAlt) == 0)
            return false;

        float s = Metrics.Scale;
        if (_frame.Resizing || InResizeGrip(px, py))
            return true;
        if (IsCircle)
        {
            float dx = px - _cx, dy = py - _cy;
            float hitR = _outerR + (_hoverReveal > 0.1f ? 11f * s : 2f);
            if (dx * dx + dy * dy <= hitR * hitR) return true;
            return InInfoPill(px, py);
        }
        else
        {
            return px >= X && px <= X + Size && py >= Y && py <= Y + TotalH;
        }
    }

    public void Draw(
        MapModel model, MapRenderer renderer, Skin? skin,
        VertexBatch bg, VertexBatch fg, VertexBatch bezel,
        GlyphAtlas small, int vw, int vh, double nowSec)
    {
        MapSnapshot snap = model.Snap;
        ComputeGeometry(vw, vh);
        float dt = _lastDrawSec > 0 ? Math.Clamp((float)(nowSec - _lastDrawSec), 0f, 0.25f) : 0.016f;
        _lastDrawSec = nowSec;

        // Smooth hover reveal for rim micro-buttons, resize grabber & full opacity on hover
        float targetRev = (_hoveredWidget || _frame.Active) ? 1f : 0f;
        float revRate = UiMotion.ScaleRate(12f);
        if (revRate <= 0f)
        {
            _hoverReveal = targetRev;
        }
        else
        {
            _hoverReveal += (targetRev - _hoverReveal) * (1f - MathF.Exp(-dt * revRate));
            if (MathF.Abs(targetRev - _hoverReveal) < 0.002f) _hoverReveal = targetRev;
        }

        float baseOp = Math.Clamp(MapKnobs.Opacity.V, 0.2f, 1f);
        float moveBlend = snap.Valid ? snap.MoveBlend : 0f;
        float moveMul = 1f - moveBlend * (1f - Math.Clamp(MapKnobs.MoveFade.V, 0.2f, 1f));
        float opacity = Math.Clamp(baseOp * (moveMul + (1f - moveMul) * _hoverReveal), 0.15f, 1f);

        if (ClockOnly)
        {
            bezel.Clear();
            DrawInfoPill(bezel, skin, small, snap, model.IsMapUnavailable, opacity, nowSec);
            skin?.Flush();
            if (bezel.VertexCount > 0)
                TextRig.DrawBatch(bezel.AsSpan(), bezel.VertexCount);
            return;
        }

        bool circle = IsCircle;
        bool rotate = MapKnobs.Rotate.V;
        bool unavailable = model.IsMapUnavailable;
        float s = Metrics.Scale;

        // Square frame under-layer (native 9-slice NUI frame draws cleanly around the inset map interior)
        if (!circle && skin != null)
        {
            skin.Draw(NativeChrome.Frame, X, _mapTopY, X + Size, _mapTopY + Size, NativeChrome.White(opacity));
            skin.Flush();
            skin.Begin();
        }

        if (unavailable)
        {
            renderer.DrawNoData(bg, small, _mapX, _mapY, _mapW, _mapH, circle, _cx, _cy, _innerR, opacity, "No Map Data");
        }
        else
        {
            var xf = CurrentTransform(model);
            renderer.DrawMap(
                model, in xf, bg, fg, small,
                _mapX, _mapY, _mapW, _mapH,
                isCircle: circle, _cx, _cy, _innerR,
                opacity, nowSec,
                isMinimap: true,
                showGrid: false,
                showCameraCone: false,
                showEdgeIndicators: MapKnobs.EdgeIndicators.V,
                hovered: in _hoveredHit,
                draggingPin: false, 0, 0f, 0f);
        }

        // Phase 2 bezel, compass ticks, info pill, and hover-reveal micro-buttons (tightly themed)
        bezel.Clear();
        float compassRot = (!unavailable && rotate) ? snap.CameraRotRad : 0f;

        if (circle)
        {
            // Outer soft shadow
            bezel.Ring(_cx, _cy, _outerR - 1f, _outerR + 3.0f * s, 56, 0f, 0f, 0f, opacity * 0.40f);
            // Main circular bezel using Theme roles (Native uses NWN bronze Frame2; Flat uses user PanelBg, keeping palette alpha)
            var bBg = C(Theme.IsNative ? Frame2 : PanelBg, opacity);
            bezel.Ring(_cx, _cy, _innerR, _outerR, 56, bBg.r, bBg.g, bBg.b, bBg.a);
            // Outer rim (Native = NWN gold Border; Flat = user Border)
            var rim = C(Border, opacity);
            bezel.Ring(_cx, _cy, _outerR - 1.5f * s, _outerR, 56, rim.r, rim.g, rim.b, rim.a);
            // Inner hairline (Native = bright gold Frame; Flat = user Accent)
            var acc = C(Theme.IsNative ? Frame : Accent, opacity * 0.85f);
            bezel.Ring(_cx, _cy, _innerR - 0.8f * s, _innerR + 1.1f * s, 56, acc.r, acc.g, acc.b, acc.a);

            DrawCompassTicksCircle(bezel, small, _cx, _cy, _innerR + 3f * s, compassRot, opacity);
        }
        else
        {
            if (skin == null)
            {
                float pad = 3f * s;
                var bBg = C(PanelBg, opacity);
                bezel.Rect(X, _mapTopY, X + Size, _mapTopY + pad, bBg.r, bBg.g, bBg.b, bBg.a);
                bezel.Rect(X, _mapTopY + Size - pad, X + Size, _mapTopY + Size, bBg.r, bBg.g, bBg.b, bBg.a);
                bezel.Rect(X, _mapTopY + pad, X + pad, _mapTopY + Size - pad, bBg.r, bBg.g, bBg.b, bBg.a);
                bezel.Rect(X + Size - pad, _mapTopY + pad, X + Size, _mapTopY + Size - pad, bBg.r, bBg.g, bBg.b, bBg.a);
                Outline(bezel, X, _mapTopY, X + Size, _mapTopY + Size, Border, opacity);
                Outline(bezel, _mapX - 1f, _mapY - 1f, _mapX + _mapW + 1f, _mapY + _mapH + 1f, Frame, opacity * 0.70f);
            }

            if (!unavailable)
                DrawNorthSquareBadge(bezel, small, X, _mapTopY, Size, compassRot, opacity);
        }

        // Info pill (above or below minimap — uses NativeChrome.Frame in Native look, flat PanelBg+Border in Flat look)
        DrawInfoPill(bezel, skin, small, snap, unavailable, opacity, nowSec);

        // Hover-reveal micro-buttons (when unavailable, only show M so player can still test/trigger GUIEVENT 14)
        if (_hoverReveal > 0.04f)
        {
            float ba = _hoverReveal * opacity;
            int btnCount = unavailable ? 1 : _microBtns.Length;
            for (int i = 0; i < btnCount; i++)
            {
                var mb = _microBtns[i];
                bool hot = _hoverMicro == i;
                bool pressed = hot && _pressMicro == i;
                bool active = i == 4 && MapKnobs.Rotate.V;
                if (!circle && skin != null)
                {
                    UiChrome.Button(bezel, skin, mb.Cx - mb.R, mb.Cy - mb.R, mb.Cx + mb.R, mb.Cy + mb.R, active, hot, false, ba, pressed);
                }
                else
                {
                    var col = pressed ? C(Input, ba) : active ? C(NavOn, ba) : hot ? C(Selected, ba) : C(CatBg, ba);
                    bezel.Disc(mb.Cx, mb.Cy, mb.R + 1.2f * s, 18, 0f, 0f, 0f, ba * 0.45f);
                    bezel.Disc(mb.Cx, mb.Cy, mb.R, 18, col.r, col.g, col.b, col.a);
                    var bc = C(pressed ? Accent2 : active ? Accent2 : hot ? Accent : Border, ba);
                    bezel.Ring(mb.Cx, mb.Cy, mb.R - 1.1f * s, mb.R, 18, bc.r, bc.g, bc.b, bc.a);
                }
                float po = UiChrome.PressOffset(pressed);
                float lw = UiText.Measure(small, mb.Label);
                UiText.Draw(bezel, small, mb.Label, mb.Cx - lw * 0.5f + po, mb.Cy - small.LineHeight * 0.5f + small.Ascent + po,
                            hot || active ? Hi : Tx, mb.Cx + mb.R, ba);
            }
        }

        // Chatbox-style inner-corner resize grabber when unlocked and hovered/resizing
        if (!MapKnobs.Lock.V && (_hoverReveal > 0.04f || _frame.Resizing))
        {
            float ga = _frame.Resizing ? opacity : _hoverReveal * opacity;
            GripCorner(out float gx, out float gy);
            UiChrome.ResizeGrip(bezel, gx, gy, _hoverResize || _frame.Resizing, ga, _gripLeft, _gripTop);
        }

        skin?.Flush();
        if (bezel.VertexCount > 0)
            TextRig.DrawBatch(bezel.AsSpan(), bezel.VertexCount);
    }

    private static void DrawCompassTicksCircle(VertexBatch b, GlyphAtlas small, float cx, float cy, float ringR, float rotRad, float opacity)
    {
        float s = Metrics.Scale;
        // Cardinal directions in screen angle (North = -PI/2 + rotRad)
        for (int i = 0; i < CardinalDirs.Length; i++)
        {
            var d = CardinalDirs[i];
            float ang = d.Offset + rotRad;
            float px = cx + MathF.Cos(ang) * ringR;
            float py = cy + MathF.Sin(ang) * ringR;
            float badgeR = (d.IsNorth ? 7.8f : 6.2f) * s;
            var rim = C(d.IsNorth ? Accent2 : Border, opacity);
            b.Disc(px, py, badgeR + 1f, 14, rim.r, rim.g, rim.b, rim.a);
            var fill = C(d.IsNorth ? Accent : CatBg, opacity);
            b.Disc(px, py, badgeR, 14, fill.r, fill.g, fill.b, fill.a);
            float lw = UiText.Measure(small, d.Label);
            UiText.Draw(b, small, d.Label, px - lw * 0.5f, py - small.LineHeight * 0.5f + small.Ascent,
                        d.IsNorth ? Hi : Tx2, px + badgeR, opacity);
        }
    }

    private static void DrawNorthSquareBadge(VertexBatch b, GlyphAtlas small, float x, float y, float size, float rotRad, float opacity)
    {
        float s = Metrics.Scale;
        float cx = x + size * 0.5f, cy = y + size * 0.5f;
        float ang = -MathF.PI * 0.5f + rotRad;
        float sx = cx + MathF.Cos(ang) * size, sy = cy + MathF.Sin(ang) * size;
        var ind = RustHost.MapEdgeIndicator(sx, sy, cx, cy, size * 0.5f, size * 0.5f, false, 2f * s);
        float px = ind.Clamped != 0 ? ind.X : cx;
        float py = ind.Clamped != 0 ? ind.Y : y + 2f * s;
        float r = 7.5f * s;
        var rim = C(Accent2, opacity);
        b.Disc(px, py, r + 1f, 14, rim.r, rim.g, rim.b, rim.a);
        var fill = C(Accent, opacity);
        b.Disc(px, py, r, 14, fill.r, fill.g, fill.b, fill.a);
        float lw = UiText.Measure(small, "N");
        UiText.Draw(b, small, "N", px - lw * 0.5f, py - small.LineHeight * 0.5f + small.Ascent, Hi, px + r, opacity);
    }

    private static bool ResolveClock(MapSnapshot snap, double nowSec, out int hr, out int min, out string tag)
    {
        hr = 0; min = 0; tag = "";
        switch (MapKnobs.Clock.V)
        {
            case MapKnobs.ClockOff when !ClockOnly: // a clock with nothing to show would be an empty box: it reads local time
                return false;
            case MapKnobs.ClockServer:
                if (MapPolicy.TryGetServerTime(nowSec, out hr, out min, out tag))
                    return true;
                if (!snap.Valid) return false;
                hr = snap.Hour; min = 0;
                return true;
            case MapKnobs.ClockModule:
                if (!snap.Valid) return false;
                hr = snap.Hour; min = 0;
                return true;
            default: // ClockLocal (default)
                DateTime local = DateTime.Now;
                hr = local.Hour; min = local.Minute;
                return true;
        }
    }

    internal void DrawInfoPill(VertexBatch b, Skin? skin, GlyphAtlas small, MapSnapshot snap, bool unavailable, float opacity, double nowSec)
    {
        float s = Metrics.Scale;
        float py0 = _pillY0;
        float py1 = py0 + _pillH;
        float px0 = IsCircle ? X + 4f * s : X;
        float px1 = IsCircle ? X + Size - 4f * s : X + Size;

        UiChrome.Frame(b, skin, px0, py0, px1, py1, opacity * (skin != null ? 1f : 0.92f));

        float textBase = py0 + (_pillH - small.LineHeight) * 0.5f + small.Ascent;
        bool showCoords = !ClockOnly && !unavailable && MapKnobs.Coords.V && snap.Valid;
        bool showClock = ResolveClock(snap, nowSec, out int hr, out int min, out string tag);
        int flags = (showCoords ? 1 : 0) | (showClock ? 2 : 0);
        int ipx = showCoords ? (int)MathF.Round(snap.PlayerX) : 0;
        int ipy = showCoords ? (int)MathF.Round(snap.PlayerY) : 0;
        if (flags != _pillFlags
            || (showCoords && (ipx != _pillPx || ipy != _pillPy))
            || (showClock && (hr != _pillHour || min != _pillMin || !string.Equals(tag, _pillTag, StringComparison.Ordinal))))
        {
            _pillFlags = flags;
            _pillPx = ipx; _pillPy = ipy; _pillHour = hr; _pillMin = min; _pillTag = tag;
            string clockStr = tag.Length > 0 ? $"{hr:D2}:{min:D2} {tag}" : $"{hr:D2}:{min:D2}";
            if (showCoords && showClock) _pillRightText = $"{ipx},{ipy} · {clockStr}";
            else if (showCoords) _pillRightText = $"{ipx}, {ipy}";
            else if (showClock) _pillRightText = clockStr;
            else _pillRightText = "";
        }

        // Leave corner clearance only when the resize grabber occupies this end of the info pill
        bool showGrip = !ClockOnly && !MapKnobs.Lock.V && (_hoverReveal > 0.04f || _frame.Resizing);
        bool gripInPill = showGrip && (_gripTop == LabelAbove);
        // A server's time zone tag may hold colour tokens, which only the coloured draw reads.
        bool figures = !_pillRightText.Contains('<');
        float rw = ClockOnly || _pillRightText.Length == 0 ? 0f
                 : figures ? UiText.MeasureFigures(small, _pillRightText) : UiText.Measure(small, _pillRightText);

        string titleOverride = MapPolicy.TitleOverride;
        string name = !string.IsNullOrEmpty(titleOverride) ? titleOverride
                    : (snap.Valid && !string.IsNullOrEmpty(snap.AreaName) ? snap.AreaName : "Map Unavailable");
        if (ClockOnly)
        {
            name = showClock ? _pillRightText : "--:--"; // alone in the pill, it centers as a lone title does
            unavailable = false;
        }
        float nw = UiText.Measure(small, name);

        CxMinimapPillLayout layout = RustHost.MapMinimapPillLayout(px0, px1, s, gripInPill, _gripLeft, nw, rw);
        if (layout.DrawRight != 0 && figures)
            UiText.DrawFigures(b, small, _pillRightText, layout.RightX, textBase, Tx2, layout.RightClipX, opacity);
        else if (layout.DrawRight != 0)
            UiText.Draw(b, small, _pillRightText, layout.RightX, textBase, Tx2, layout.RightClipX, opacity);
        if (layout.DrawName != 0)
            UiText.Draw(b, small, name, layout.NameX, textBase, unavailable ? Tx2 : Tx, layout.NameClipX, opacity);
    }

    private string FormatPillTooltip(MapSnapshot snap, bool unavailable, double nowSec)
    {
        string titleOverride = MapPolicy.TitleOverride;
        string name = !string.IsNullOrEmpty(titleOverride) ? titleOverride
                    : (snap.Valid && !string.IsNullOrEmpty(snap.AreaName) ? snap.AreaName : "Map Unavailable");
        DateTime local = DateTime.Now;
        string line = $"{name}\nLocal: {local.Hour:D2}:{local.Minute:D2}";
        if (MapPolicy.TryGetServerTime(nowSec, out int sh, out int sm, out string stag))
            line += string.IsNullOrEmpty(stag) ? $"  ·  Server: {sh:D2}:{sm:D2}" : $"  ·  Server ({stag}): {sh:D2}:{sm:D2}";
        if (snap.Valid && !unavailable)
            line += $"  ·  Module: {snap.Hour:D2}:00";
        return line;
    }

    public void DrawTooltip(VertexBatch tipBatch, GlyphAtlas small, int vw, int vh, Skin? skin)
    {
        _tip.DrawThemed(tipBatch, small, skin, vw - 8f, vh - 8f);
    }

    public bool MouseButton(MapModel model, bool down, int btn, int mx, int my, int mods, int clicks)
    {
        bool unavailable = model.IsMapUnavailable;
        if (!down)
        {
            bool handled = false;
            if (_pressBtn == btn)
            {
                _pressBtn = 0;
                handled = true;
            }
            // Only the left release ends the left press's move, resize or click: another button's release mid-drag
            // used to end it too, and run the left click on the map.
            if (btn != BtnLeft) return handled;
            _pressMicro = -1;
            if (_frame.Active)
            {
                bool click = !_frame.Placing;
                _frame.Release(mx, my); // a move or resize saves through OnPlaced
                if (!click) return true;
                // Short click on minimap interior (no drag); ignore clicks on bezel/info pill
                if (InMapViewport(mx, my))
                {
                    if (unavailable)
                    {
                        if (clicks >= 2) OnOpenFullMap?.Invoke(); // triggers vanilla GUIEVENT 14 when disabled
                    }
                    else
                    {
                        HandleMinimapClick(model, mx, my, mods, clicks);
                    }
                }
                return true;
            }
            return handled;
        }

        if (!Contains(mx, my, mods)) return false;
        _tip.Cut();
        _pressBtn = btn;

        // Inner-corner resize grabber when unlocked
        byte gripEdges = btn == BtnLeft ? _frame.EdgesAt(mx, my) : (byte)0;
        if (gripEdges != 0)
        {
            _frame.Grab(mx, my, gripEdges);
            return true;
        }

        // Micro-button click (when unavailable, only index 0 = Expand/M is active)
        if (btn == BtnLeft && _hoverReveal > 0.1f)
        {
            int mb = HitMicroButton(mx, my, unavailable ? 1 : _microBtns.Length);
            if (mb >= 0)
            {
                _pressMicro = mb;
                HandleMicroButton(model, mb);
                return true;
            }
        }

        bool inViewport = InMapViewport(mx, my);
        float wx = (!unavailable && model.Snap.Valid) ? model.Snap.PlayerX : 0f;
        float wy = (!unavailable && model.Snap.Valid) ? model.Snap.PlayerY : 0f;
        MapHit hit = default;
        if (inViewport && !unavailable)
        {
            var xf = CurrentTransform(model);
            xf.ScreenToWorld(mx, my, out wx, out wy);
            hit = MapRenderer.HitTest(model, in xf, mx, my, _mapX, _mapY, _mapW, _mapH, IsCircle, _cx, _cy, _innerR);
        }

        if (btn == BtnRight)
        {
            OnContextMenu?.Invoke(mx, my, wx, wy, hit);
            return true;
        }

        if (btn == BtnLeft)
        {
            // Immediate pin/marker clicks (don't start window drag over interactive pins!)
            if (!unavailable)
            {
                if (hit.Kind == MapHitKind.AreaPin)
                {
                    UiSound.PlaySelect();
                    OnClickAreaPin?.Invoke(hit.Id);
                    return true;
                }
                if (hit.Kind == MapHitKind.PlayerPin && hit.Index < model.Snap.Pins.Count)
                {
                    MapPinEntry pin = model.Snap.Pins[hit.Index];
                    OnClickPlayerPin?.Invoke(pin.PinId, pin.Wx, pin.Wy, pin.Wz, pin.DisplayNote);
                    return true;
                }
                if (hit.Kind == MapHitKind.ServerMarker && hit.Clickable)
                {
                    UiSound.PlaySelect();
                    OnClickServerMarker?.Invoke(hit.MarkerId);
                    return true;
                }
            }

            // Start drag candidate (if unlocked) or click candidate (if locked)
            _frame.Grab(mx, my, 0);
            return true;
        }

        return true;
    }

    private void HandleMinimapClick(MapModel model, int mx, int my, int mods, int clicks)
    {
        if (!model.Snap.Valid) return;
        var xf = CurrentTransform(model);
        xf.ScreenToWorld(mx, my, out float wx, out float wy);
        bool ctrl = (mods & SdlKeymod.Ctrl) != 0;
        bool alt = (mods & SdlKeymod.LAlt) != 0;

        if (alt && !MapKnobs.ClickThrough.V)
        {
            OnPingAt?.Invoke(wx, wy);
        }
        else if (clicks >= 2)
        {
            OnOpenFullMap?.Invoke();
        }
        else
        {
            switch (MapPolicy.ClickRoute)
            {
                case PolicyRoute.Deny:
                    break;
                case PolicyRoute.Server:
                    MapPolicy.EmitClick(model.Snap.AreaResRef, wx, wy);
                    break;
                default:
                    if (ctrl && MapKnobs.ClickWalk.V)
                        OnWalkTo?.Invoke(wx, wy, model.Snap.PlayerZ);
                    else if (model.Snap.CanDmJump)
                        OnDmJump?.Invoke(wx, wy, model.Snap.PlayerZ);
                    break;
            }
        }
    }

    public bool MouseMove(MapModel model, int mx, int my, int vw, int vh, int mods, double nowSec)
    {
        float s = Metrics.Scale;
        _vw = vw; _vh = vh;
        if (_frame.Motion(mx, my)) return true; // a move, a resize, or a click candidate held under its threshold

        bool inside = Contains(mx, my, mods);
        _hoveredWidget = inside;
        if (!inside)
        {
            _hoverMicro = -1;
            _hoverResize = false;
            _hoveredHit = default;
            _tip.Leave();
            return false;
        }

        _hoverResize = InResizeGrip(mx, my);
        if (_hoverResize)
        {
            _hoverMicro = -1;
            _hoveredHit = default;
            GripCorner(out float gx, out float gy);
            _tip.Hover(_tipKeyGrip, "Drag to resize minimap", gx, gy - 8f * s, gy + 8f * s);
            return true;
        }

        bool unavailable = model.IsMapUnavailable;
        int mb = _hoverReveal > 0.1f ? HitMicroButton(mx, my, unavailable ? 1 : _microBtns.Length) : -1;
        _hoverMicro = mb;
        if (mb >= 0)
        {
            _hoveredHit = default;
            var b = _microBtns[mb];
            _tip.Hover(_tipKeyBtn, b.Tip, b.Cx - b.R, b.Cy - b.R, b.Cy + b.R);
            return true;
        }

        if (InInfoPill(mx, my))
        {
            _hoveredHit = default;
            _tip.Hover(_tipKeyPill, FormatPillTooltip(model.Snap, unavailable, nowSec), X + 4f * s, _pillY0, _pillY0 + _pillH);
            return true;
        }

        if (!unavailable && InMapViewport(mx, my))
        {
            var xf = CurrentTransform(model);
            MapHit hit = MapRenderer.HitTest(model, in xf, mx, my, _mapX, _mapY, _mapW, _mapH, IsCircle, _cx, _cy, _innerR);
            bool changed = hit.Kind != _hoveredHit.Kind || hit.Index != _hoveredHit.Index || hit.Id != _hoveredHit.Id
                           || !string.Equals(hit.MarkerId, _hoveredHit.MarkerId, StringComparison.Ordinal);
            _hoveredHit = hit;
            if (hit.Kind != MapHitKind.None)
            {
                if (changed || !_tip.Hovering || hit.Kind == MapHitKind.PartyMember)
                    _hoveredTip = MapWindow.FormatHitTooltip(in hit);
                _tip.Hover(_tipKeyHit, _hoveredTip, mx + 12f, my - 4f, my + 12f);
            }
            else
            {
                _tip.Leave();
            }
        }
        else
        {
            _hoveredHit = default;
            _tip.Leave();
        }
        return true;
    }

    public bool MouseWheel(MapModel model, int dy)
    {
        if (dy == 0 || !_hoveredWidget || ClockOnly || model.IsMapUnavailable) return false;
        StepZoom(model, zoomIn: dy > 0);
        return true;
    }

    /// <summary>One wheel notch or button press of zoom. Zooming in starts from the zoom on screen, which a small area
    /// kept in view holds closer than the setting.</summary>
    private void StepZoom(MapModel model, bool zoomIn)
    {
        float zoom = MapKnobs.MinimapZoom.Own;
        if (zoomIn && MapKnobs.WithinArea.V && model.Snap.Valid)
            zoom = MathF.Max(zoom, CurrentTransform(model).PxPerMeter / Metrics.Scale);
        MapKnobs.MinimapZoom.Set(zoom + (zoomIn ? ZoomStep : -ZoomStep));
    }

    public void ClearHover(bool immediate = true)
    {
        _hoveredWidget = false;
        _hoverMicro = -1;
        _hoverResize = false;
        _hoveredHit = default;
        if (immediate) _tip.Cut();
        else _tip.Leave();
    }

    public void CancelDrags()
    {
        _frame.Cancel();
        _pressBtn = 0;
        _pressMicro = -1;
        _hoverResize = false;
        _hoveredWidget = false;
        _hoverMicro = -1;
        _hoveredHit = default;
        _tip.Cut();
    }

    private MapViewTransform CurrentTransform(MapModel model)
    {
        bool circle = IsCircle;
        float s = Metrics.Scale;
        float pxPerMeter = MapKnobs.MinimapZoom.V * s;
        float cx = circle ? _cx : _mapX + _mapW * 0.5f;
        float cy = circle ? _cy : _mapY + _mapH * 0.5f;
        if (!MapKnobs.WithinArea.V)
            return model.BuildMinimapTransform(cx, cy, pxPerMeter, MapKnobs.Rotate.V);
        return model.BuildMinimapAreaTransform(
            cx, cy, _mapW * 0.5f, _mapH * 0.5f, AreaInset * s, circle,
            pxPerMeter, MapKnobs.MinimapZoomMax * s, MapKnobs.Rotate.V);
    }

    private int HitMicroButton(float px, float py, int count)
    {
        int n = ClockOnly ? 0 : Math.Min(count, _microBtns.Length);
        for (int i = 0; i < n; i++)
        {
            var mb = _microBtns[i];
            float dx = px - mb.Cx, dy = py - mb.Cy;
            if (dx * dx + dy * dy <= (mb.R + 2f) * (mb.R + 2f))
                return i;
        }
        return -1;
    }

    private void HandleMicroButton(MapModel model, int idx)
    {
        switch (idx)
        {
            case 0: OnOpenFullMap?.Invoke(); break;
            case 1:
                UiSound.PlayButton();
                StepZoom(model, zoomIn: true);
                break;
            case 2:
                UiSound.PlayButton();
                StepZoom(model, zoomIn: false);
                break;
            case 3:
                UiSound.PlayButton();
                OnRequestQuickPin?.Invoke(0f, 0f, 0f); // service supplies live player pos
                break;
            case 4:
                UiSound.PlayCheck();
                MapKnobs.Rotate.Set(!MapKnobs.Rotate.Own);
                break;
        }
    }
}
