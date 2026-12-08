using System;
using CX.Engine;
using CX.Framework;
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

    private readonly Tooltip _tip = new();
    private readonly object _tipKeyHit = new();
    private readonly object _tipKeyBtn = new();

    public float X, Y, Size = 210f;
    private float _pillH;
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

    // Cached info-pill right text so steady frames allocate nothing.
    private int _pillPx = int.MinValue, _pillPy, _pillHour = -1, _pillFlags = -1;
    private string _pillRightText = "";

    private bool _dragging;
    private float _dragOffX, _dragOffY;
    private bool _dragMoved;
    private float _dragStartMx, _dragStartMy;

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

    public bool IsCircle => MapKnobs.Shape.V != MapKnobs.ShapeSquare;

    public void EnsurePlaced(int vw, int vh)
    {
        float s = Metrics.Scale;
        Size = MapKnobs.MinimapSize.V * s;
        _pillH = 22f * s;
        float totalH = Size + _pillH + 6f * s;

        if (MapKnobs.MmPlaced.V)
        {
            X = Math.Clamp(MapKnobs.MmX.V, 0f, MathF.Max(0f, vw - Size));
            Y = Math.Clamp(MapKnobs.MmY.V, 0f, MathF.Max(0f, vh - totalH));
        }
        else
        {
            // Default MMO location: upper-right corner with clean breathing room
            X = MathF.Max(8f * s, vw - Size - 18f * s);
            Y = 18f * s;
        }
        ComputeGeometry(vw, vh);
    }

    public void ComputeGeometry(int vw, int vh)
    {
        float s = Metrics.Scale;
        Size = MapKnobs.MinimapSize.V * s;
        _pillH = 22f * s;
        float totalH = Size + _pillH + 6f * s;
        X = Math.Clamp(X, 0f, MathF.Max(0f, vw - Size));
        Y = Math.Clamp(Y, 0f, MathF.Max(0f, vh - totalH));

        _cx = X + Size * 0.5f;
        _cy = Y + Size * 0.5f;
        _outerR = Size * 0.5f;
        _innerR = MathF.Max(20f, _outerR - 6f * s);

        if (IsCircle)
        {
            _mapX = _cx - _innerR;
            _mapY = _cy - _innerR;
            _mapW = _innerR * 2f;
            _mapH = _innerR * 2f;

            // Orbiting micro-buttons tucked neatly along bottom-left / bottom-right / top-right rim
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
            float pad = 4f * s;
            _mapX = X + pad;
            _mapY = Y + pad;
            _mapW = MathF.Max(24f, Size - pad * 2f);
            _mapH = MathF.Max(24f, Size - pad * 2f);

            float br = 9.5f * s;
            float step = br * 2f + 4f * s;
            float bx = X + Size - pad - br - 2f * s;
            float by = Y + pad + br + 2f * s;
            for (int i = 0; i < SquareMicroSpecs.Length; i++)
                _microBtns[i] = (bx, by + i * step, br, SquareMicroSpecs[i].Label, SquareMicroSpecs[i].Tip);
        }
    }

    private bool InMapViewport(float px, float py)
    {
        if (IsCircle)
        {
            float dx = px - _cx, dy = py - _cy;
            return dx * dx + dy * dy <= _innerR * _innerR;
        }
        return px >= _mapX && px <= _mapX + _mapW && py >= _mapY && py <= _mapY + _mapH;
    }

    public bool Contains(float px, float py, int mods)
    {
        if (MapKnobs.ClickThrough.V && (mods & SdlKeymod.LAlt) == 0)
            return false;

        if (IsCircle)
        {
            float dx = px - _cx, dy = py - _cy;
            float hitR = _outerR + (_hoverReveal > 0.1f ? 11f * Metrics.Scale : 2f);
            if (dx * dx + dy * dy <= hitR * hitR) return true;
            // Also hit-test the compact info pill below the circle
            float pillY0 = Y + Size + 2f * Metrics.Scale;
            return px >= X + 6f && px <= X + Size - 6f && py >= pillY0 && py <= pillY0 + _pillH;
        }
        else
        {
            return px >= X && px <= X + Size && py >= Y && py <= Y + Size + _pillH + 4f * Metrics.Scale;
        }
    }

    public void Draw(
        MapModel model, MapRenderer renderer, Skin? skin,
        VertexBatch bg, VertexBatch fg, VertexBatch bezel,
        GlyphAtlas small, int vw, int vh, double nowSec)
    {
        MapSnapshot snap = model.Snap;
        if (!snap.Valid) return;

        ComputeGeometry(vw, vh);
        float dt = _lastDrawSec > 0 ? Math.Clamp((float)(nowSec - _lastDrawSec), 0f, 0.25f) : 0.016f;
        _lastDrawSec = nowSec;

        // Smooth hover reveal for rim micro-buttons & full opacity on hover
        float targetRev = (_hoveredWidget || _dragging) ? 1f : 0f;
        _hoverReveal += (targetRev - _hoverReveal) * MathF.Min(1f, dt * 12f);

        float baseOp = Math.Clamp(MapKnobs.Opacity.V, 0.2f, 1f);
        float moveMul = 1f - snap.MoveBlend * (1f - Math.Clamp(MapKnobs.MoveFade.V, 0.2f, 1f));
        float opacity = Math.Clamp(baseOp * (moveMul + (1f - moveMul) * _hoverReveal), 0.15f, 1f);

        bool circle = IsCircle;
        bool rotate = MapKnobs.Rotate.V;
        float pxPerMeter = MapKnobs.MinimapZoom.V * Metrics.Scale;
        var xf = model.BuildMinimapTransform(circle ? _cx : _mapX + _mapW * 0.5f, circle ? _cy : _mapY + _mapH * 0.5f, pxPerMeter, rotate);

        // Draw map interior (circle-clipped or rect-clipped)
        renderer.DrawMap(
            model, in xf, bg, fg, small,
            _mapX, _mapY, _mapW, _mapH,
            isCircle: circle, _cx, _cy, _innerR,
            opacity, nowSec,
            isMinimap: true,
            showGrid: false,
            showEdgeIndicators: MapKnobs.EdgeIndicators.V,
            hovered: in _hoveredHit,
            draggingPin: false, 0, 0f, 0f);

        // Draw bezel, compass ticks, info pill, and hover-reveal micro-buttons
        float s = Metrics.Scale;
        bezel.Clear();

        if (circle)
        {
            // Outer drop shadow halo
            bezel.Ring(_cx, _cy, _outerR - 1f, _outerR + 3.0f * s, 56, 0f, 0f, 0f, opacity * 0.45f);
            // Main antique/slate metallic bezel
            var bBg = C(HeaderBg, opacity);
            bezel.Ring(_cx, _cy, _innerR, _outerR, 56, bBg.r * 0.85f, bBg.g * 0.85f, bBg.b * 0.90f, opacity * 0.96f);
            // Outer rim highlight + inner hairline
            var rim = C(Border, opacity);
            bezel.Ring(_cx, _cy, _outerR - 1.5f * s, _outerR, 56, rim.r, rim.g, rim.b, opacity * 0.95f);
            var acc = C(Accent, opacity);
            bezel.Ring(_cx, _cy, _innerR - 0.8f * s, _innerR + 1.1f * s, 56, acc.r * 0.85f, acc.g * 0.85f, acc.b * 0.85f, opacity * 0.78f);

            // Orbiting N / E / S / W compass markers along the bezel!
            DrawCompassTicksCircle(bezel, small, _cx, _cy, _innerR + 3f * s, rotate ? snap.CameraRotRad : 0f, opacity);
        }
        else
        {
            // Clean square themed frame
            float pad = 4f * s;
            var bBg = C(HeaderBg, opacity);
            bezel.Rect(X, Y, X + Size, Y + pad, bBg.r, bBg.g, bBg.b, opacity * 0.96f);
            bezel.Rect(X, Y + Size - pad, X + Size, Y + Size, bBg.r, bBg.g, bBg.b, opacity * 0.96f);
            bezel.Rect(X, Y + pad, X + pad, Y + Size - pad, bBg.r, bBg.g, bBg.b, opacity * 0.96f);
            bezel.Rect(X + Size - pad, Y + pad, X + Size, Y + Size - pad, bBg.r, bBg.g, bBg.b, opacity * 0.96f);
            Outline(bezel, X, Y, X + Size, Y + Size, Border, opacity);
            Outline(bezel, _mapX - 1f, _mapY - 1f, _mapX + _mapW + 1f, _mapY + _mapH + 1f, Accent, opacity * 0.55f);

            // Compact N marker on square border (orbits along edge if rotating)
            DrawNorthSquareBadge(bezel, small, X, Y, Size, rotate ? snap.CameraRotRad : 0f, opacity);
        }

        // Info pill below minimap (Area name + clock + coords)
        DrawInfoPill(bezel, small, snap, opacity);

        // Hover-reveal micro-buttons
        if (_hoverReveal > 0.04f)
        {
            float ba = _hoverReveal * opacity;
            for (int i = 0; i < _microBtns.Length; i++)
            {
                var mb = _microBtns[i];
                bool hot = _hoverMicro == i;
                bool active = i == 4 && MapKnobs.Rotate.V;
                var col = active ? C(Accent, ba) : hot ? C(Selected, ba) : C(HeaderBg, ba * 0.94f);
                bezel.Disc(mb.Cx, mb.Cy, mb.R + 1.2f * s, 18, 0f, 0f, 0f, ba * 0.55f);
                bezel.Disc(mb.Cx, mb.Cy, mb.R, 18, col.r, col.g, col.b, col.a);
                var bc = C(hot ? Hi : Border, ba);
                bezel.Ring(mb.Cx, mb.Cy, mb.R - 1.1f * s, mb.R, 18, bc.r, bc.g, bc.b, bc.a);
                float lw = UiText.Measure(small, mb.Label);
                UiText.Draw(bezel, small, mb.Label, mb.Cx - lw * 0.5f, mb.Cy - small.LineHeight * 0.5f + small.Ascent,
                            hot || active ? Hi : Tx, mb.Cx + mb.R, ba);
            }
        }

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
            b.Disc(px, py, badgeR + 1f, 14, 0.04f, 0.05f, 0.07f, opacity * 0.92f);
            if (d.IsNorth)
                b.Disc(px, py, badgeR, 14, 0.72f, 0.20f, 0.18f, opacity * 0.96f);
            else
            {
                var c = C(SubBg, opacity * 0.90f);
                b.Disc(px, py, badgeR, 14, c.r, c.g, c.b, c.a);
            }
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
        b.Disc(px, py, r + 1f, 14, 0.04f, 0.05f, 0.07f, opacity * 0.95f);
        b.Disc(px, py, r, 14, 0.72f, 0.20f, 0.18f, opacity * 0.96f);
        float lw = UiText.Measure(small, "N");
        UiText.Draw(b, small, "N", px - lw * 0.5f, py - small.LineHeight * 0.5f + small.Ascent, Hi, px + r, opacity);
    }

    private void DrawInfoPill(VertexBatch b, GlyphAtlas small, MapSnapshot snap, float opacity)
    {
        float s = Metrics.Scale;
        float py0 = Y + Size + 3f * s;
        float py1 = py0 + _pillH;
        float px0 = X + 4f * s;
        float px1 = X + Size - 4f * s;

        Fill(b, px0, py0, px1, py1, PanelBg, opacity * 0.86f);
        Outline(b, px0, py0, px1, py1, Border, opacity * 0.72f);

        float textBase = py0 + (_pillH - small.LineHeight) * 0.5f + small.Ascent;
        bool showCoords = MapKnobs.Coords.V;
        bool showClock = MapKnobs.Clock.V;
        int flags = (showCoords ? 1 : 0) | (showClock ? 2 : 0);
        int ipx = (int)MathF.Round(snap.PlayerX);
        int ipy = (int)MathF.Round(snap.PlayerY);
        int hr = snap.Hour;
        if (flags != _pillFlags || (showCoords && (ipx != _pillPx || ipy != _pillPy)) || (showClock && hr != _pillHour))
        {
            _pillFlags = flags;
            _pillPx = ipx; _pillPy = ipy; _pillHour = hr;
            if (showCoords && showClock) _pillRightText = $"{ipx},{ipy} · {hr:D2}:00";
            else if (showCoords) _pillRightText = $"{ipx}, {ipy}";
            else if (showClock) _pillRightText = $"{hr:D2}:00";
            else _pillRightText = "";
        }

        float rw = _pillRightText.Length > 0 ? UiText.Measure(small, _pillRightText) : 0f;
        if (rw > 0f)
            UiText.Draw(b, small, _pillRightText, px1 - rw - 6f * s, textBase, Tx2, px1 - 4f * s, opacity);

        string titleOverride = MapPolicy.TitleOverride;
        string name = !string.IsNullOrEmpty(titleOverride) ? titleOverride : snap.AreaName;
        float nameRight = rw > 0f ? px1 - rw - 12f * s : px1 - 6f * s;
        if (nameRight > px0 + 18f * s)
            UiText.Draw(b, small, name, px0 + 6f * s, textBase, Tx, nameRight, opacity);
    }

    public void DrawTooltip(VertexBatch tipBatch, GlyphAtlas small, int vw, int vh)
    {
        _tip.Draw(tipBatch, small, small.Ascent, C(PanelBg, 0.96f), Tx, vw - 8f, vh - 8f);
    }

    public bool MouseButton(MapModel model, bool down, int btn, int mx, int my, int mods, int clicks)
    {
        if (!down)
        {
            if (_dragging)
            {
                _dragging = false;
                if (_dragMoved)
                {
                    OnMoved?.Invoke(X, Y);
                    return true;
                }
                // Short click on minimap interior (no drag); ignore clicks on bezel/info pill
                if (InMapViewport(mx, my))
                    HandleMinimapClick(model, mx, my, mods, clicks);
                return true;
            }
            return Contains(mx, my, mods);
        }

        if (!Contains(mx, my, mods)) return false;
        _tip.Cut();

        // Micro-button click
        if (btn == BtnLeft && _hoverReveal > 0.1f)
        {
            int mb = HitMicroButton(mx, my);
            if (mb >= 0)
            {
                HandleMicroButton(mb);
                return true;
            }
        }

        bool inViewport = InMapViewport(mx, my);
        float wx = model.Snap.Valid ? model.Snap.PlayerX : 0f;
        float wy = model.Snap.Valid ? model.Snap.PlayerY : 0f;
        MapHit hit = default;
        if (inViewport)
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
            if (hit.Kind == MapHitKind.AreaPin)
            {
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
                OnClickServerMarker?.Invoke(hit.MarkerId);
                return true;
            }

            // Start drag candidate (if unlocked) or click candidate (if locked)
            _dragging = true;
            _dragMoved = false;
            _dragStartMx = mx; _dragStartMy = my;
            _dragOffX = mx - X; _dragOffY = my - Y;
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

    public bool MouseMove(MapModel model, int mx, int my, int vw, int vh, int mods)
    {
        if (_dragging)
        {
            if (!MapKnobs.Lock.V)
            {
                float d2 = (mx - _dragStartMx) * (mx - _dragStartMx) + (my - _dragStartMy) * (my - _dragStartMy);
                if (d2 > 25f) _dragMoved = true;
                if (_dragMoved)
                {
                    float totalH = Size + _pillH + 6f * Metrics.Scale;
                    X = Math.Clamp(mx - _dragOffX, 0f, MathF.Max(0f, vw - Size));
                    Y = Math.Clamp(my - _dragOffY, 0f, MathF.Max(0f, vh - totalH));
                }
            }
            return true;
        }

        bool inside = Contains(mx, my, mods);
        _hoveredWidget = inside;
        if (!inside)
        {
            _hoverMicro = -1;
            _hoveredHit = default;
            _tip.Leave();
            return false;
        }

        int mb = _hoverReveal > 0.1f ? HitMicroButton(mx, my) : -1;
        _hoverMicro = mb;
        if (mb >= 0)
        {
            _hoveredHit = default;
            var b = _microBtns[mb];
            _tip.Hover(_tipKeyBtn, b.Tip, b.Cx - b.R, b.Cy - b.R, b.Cy + b.R);
            return true;
        }

        if (model.Snap.Valid && InMapViewport(mx, my))
        {
            var xf = CurrentTransform(model);
            MapHit hit = MapRenderer.HitTest(model, in xf, mx, my, _mapX, _mapY, _mapW, _mapH, IsCircle, _cx, _cy, _innerR);
            bool changed = hit.Kind != _hoveredHit.Kind || hit.Index != _hoveredHit.Index || hit.Id != _hoveredHit.Id
                           || !string.Equals(hit.MarkerId, _hoveredHit.MarkerId, StringComparison.Ordinal);
            _hoveredHit = hit;
            if (hit.Kind != MapHitKind.None)
            {
                if (changed || !_tip.Hovering || hit.Kind == MapHitKind.PartyMember || hit.Kind == MapHitKind.Waypoint)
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

    public bool MouseWheel(int dy)
    {
        if (dy == 0 || !_hoveredWidget) return false;
        float step = dy > 0 ? 0.5f : -0.5f;
        MapKnobs.MinimapZoom.V = Math.Clamp(MapKnobs.MinimapZoom.V + step, 1.0f, 8.0f);
        return true;
    }

    public void CancelDrags()
    {
        _dragging = false;
        _hoveredWidget = false;
        _hoverMicro = -1;
        _hoveredHit = default;
        _tip.Cut();
    }

    private MapViewTransform CurrentTransform(MapModel model)
    {
        bool circle = IsCircle;
        float pxPerMeter = MapKnobs.MinimapZoom.V * Metrics.Scale;
        return model.BuildMinimapTransform(
            circle ? _cx : _mapX + _mapW * 0.5f,
            circle ? _cy : _mapY + _mapH * 0.5f,
            pxPerMeter, MapKnobs.Rotate.V);
    }

    private int HitMicroButton(float px, float py)
    {
        for (int i = 0; i < _microBtns.Length; i++)
        {
            var mb = _microBtns[i];
            float dx = px - mb.Cx, dy = py - mb.Cy;
            if (dx * dx + dy * dy <= (mb.R + 2f) * (mb.R + 2f))
                return i;
        }
        return -1;
    }

    private void HandleMicroButton(int idx)
    {
        switch (idx)
        {
            case 0: OnOpenFullMap?.Invoke(); break;
            case 1: MapKnobs.MinimapZoom.V = Math.Clamp(MapKnobs.MinimapZoom.V + 0.5f, 1.0f, 8.0f); break;
            case 2: MapKnobs.MinimapZoom.V = Math.Clamp(MapKnobs.MinimapZoom.V - 0.5f, 1.0f, 8.0f); break;
            case 3: OnRequestQuickPin?.Invoke(0f, 0f, 0f); break; // service supplies live player pos
            case 4: MapKnobs.Rotate.V = !MapKnobs.Rotate.V; break;
        }
    }
}
