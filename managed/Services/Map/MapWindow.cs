using System;
using System.Collections.Generic;
using CX.Engine;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Map;

/// <summary>Sidebar row descriptor for the searchable full-map pin/marker/party/transition drawer.</summary>
internal struct MapSidebarEntry
{
    public MapHitKind Kind;
    public int SourceIndex;
    public uint Id;
    public string MarkerId;
    public float Wx, Wy, Wz;
    public string Label;
    public string Badge;
    public (float R, float G, float B) Color;
}

/// <summary>
/// Full resizable CX Area Map window: smooth cursor-centered zoom, drag-to-pan, drag-to-reposition
/// player pins, double-click to drop a pin, collapsible searchable pin/marker sidebar, DM jump,
/// Ctrl+Click walk, Alt+Click ping, and right-click context menu.
/// </summary>
internal sealed class MapWindow
{
    private const byte BtnLeft = 1, BtnMiddle = 2, BtnRight = 3;
    private const uint KeyEscape = 0x1B;      // not-an-offset: SDLK_ESCAPE
    private const uint KeyHome = 0x4000004A;  // not-an-offset: SDLK_HOME
    private const float MinW = 380f, MinH = 300f;
    private static float ChromeScale => Metrics.Scale * MapKnobs.Scale.V;

    private static readonly (string Label, float BaseW, string Tip)[] ToolSpecs =
    {
        ("x", 22f, "Close map (M / Esc)"),
        ("Pins", 38f, "Toggle searchable pin & marker sidebar"),
        ("Mini", 38f, "Toggle persistent HUD minimap"),
        ("Grid", 36f, "Toggle 10m tile grid"),
        ("+Pin", 38f, "Quickly add a map pin at your current position"),
        ("Me", 30f, "Center and follow your character (Home)"),
        ("Fit", 30f, "Fit entire area into view"),
    };

    private readonly Tooltip _tip = new();
    private readonly TextInput _search = new() { MaxLength = 80 };
    private readonly ScrollColumn _sideScroll = new();
    private readonly List<MapSidebarEntry> _sideEntries = new(64);
    private readonly object _tipKeyMap = new();
    private readonly object _tipKeyBtn = new();

    public bool Open;
    public bool SearchFocused;
    public float X, Y, W = 700f, H = 540f;
    public bool Placing => _draggingWin || _resizingWin;

    // Layout rects
    private float _hdrH, _ftrH, _sideW;
    private float _canvasX, _canvasY, _canvasW, _canvasH;
    private float _sideX, _sideY, _sideH;
    private float _searchX, _searchY, _searchW, _searchH;
    private float _listY, _listH;
    private float _addAtMeX0, _addAtMeY0, _addAtMeX1, _addAtMeY1;

    // Toolbar buttons (7 slots: Fit, Follow, QuickPin, Grid, Minimap, Sidebar, Close)
    private readonly (float X0, float Y0, float X1, float Y1, string Label, string Tip)[] _toolBtns = new (float, float, float, float, string, string)[7];
    private int _hoverTool = -1;
    private int _pressTool = -1;
    private int _hoverSideRow = -1;
    private bool _hoverAddAtMe;
    private bool _pressAddAtMe;
    private bool _hoverResize;
    private int _pressBtn;
    private double _lastDrawSec;

    // Mouse / drag state
    private int _lastMx, _lastMy;
    private bool _cursorInCanvas;
    private float _cursorWx, _cursorWy;
    private MapHit _hovered;

    private bool _draggingWin;
    private float _dragWinOffX, _dragWinOffY;
    private bool _resizingWin;
    private float _resizeStartMx, _resizeStartMy, _resizeStartW, _resizeStartH;
    private (float X, float Y, float W, float H)[] _snapRects = Array.Empty<(float, float, float, float)>();

    private bool _panning;
    private float _panStartMx, _panStartMy, _panLastMx, _panLastMy;
    private bool _panMoved;

    private bool _pinDragging;
    private bool _pinDragMoved;
    private uint _pinDragId;
    private float _pinDragStartMx, _pinDragStartMy;
    private float _pinDragWx, _pinDragWy, _pinDragWz;
    private string _pinDragNote = "";

    // Cached formatted HUD strings so steady frames allocate nothing.
    private int _metaPct = -1;
    private string _metaSubtitle = "";
    private string _metaCache = "";
    private bool _coordCachedInCanvas;
    private int _coordCachedCx10 = int.MinValue, _coordCachedCy10, _coordCachedTx, _coordCachedTy;
    private string _coordCache = "";
    private string _hoveredTip = "";

    // Callbacks into MapService
    public Action? OnClose;
    public Action<float, float, float>? OnRequestAddPin;
    public Action<uint, float, float, float, string>? OnRequestEditPin;
    public Action<uint, float, float, float, string>? OnCommitMovePin;
    public Action<uint>? OnClickAreaPin;
    public Action<string>? OnClickServerMarker;
    public Action<float, float, float>? OnDmJump;
    public Action<float, float, float>? OnWalkTo;
    public Action<float, float>? OnPingAt;
    public Action<float, float, float, float, MapHit>? OnContextMenu;
    public Action<float, float>? OnMoved;
    public Action<float, float>? OnResized;
    public Action? OnKeyboardFocusChanged;
    public Func<(float X, float Y, float W, float H)[]>? GatherSnapRects;

    public bool Contains(float px, float py)
        => Open && px >= X && px <= X + W && py >= Y && py <= Y + H;

    public void EnsurePlaced(int vw, int vh)
    {
        float s = ChromeScale;
        if (MapKnobs.FullPlacement.IsPlaced)
        {
            MapKnobs.FullPlacement.ResolveSize(vw, vh, MinW * s, MinH * s, 20f, out W, out H);
            MapKnobs.FullPlacement.ResolvePosition(vw, vh, W, H, 0f, 0f, out X, out Y);
        }
        else
        {
            W = Math.Clamp(720f * s, MinW * s, MathF.Max(MinW * s, vw * 0.72f));
            H = Math.Clamp(540f * s, MinH * s, MathF.Max(MinH * s, vh * 0.72f));
            X = MathF.Round((vw - W) * 0.5f);
            Y = MathF.Round((vh - H) * 0.5f);
        }
    }

    public void ComputeLayout(int vw, int vh)
    {
        float s = ChromeScale;
        W = Math.Clamp(W, MinW * s, MathF.Max(MinW * s, vw - 16f));
        H = Math.Clamp(H, MinH * s, MathF.Max(MinH * s, vh - 16f));
        X = Math.Clamp(X, 0f, MathF.Max(0f, vw - W));
        Y = Math.Clamp(Y, 0f, MathF.Max(0f, vh - H));

        _hdrH = 30f * s;
        _ftrH = 24f * s;
        bool sidebarOn = MapKnobs.Sidebar.V && W >= 520f * s;
        _sideW = sidebarOn ? Math.Clamp(215f * s, 175f * s, W * 0.34f) : 0f;

        _canvasX = X + 2f;
        _canvasY = Y + _hdrH + 1f;
        _canvasW = MathF.Max(40f, W - 4f - _sideW);
        _canvasH = MathF.Max(40f, H - _hdrH - _ftrH - 2f);

        // Toolbar buttons right-aligned in header
        float btnH = 20f * s;
        float by0 = Y + (_hdrH - btnH) * 0.5f;
        float by1 = by0 + btnH;
        float curX = X + W - 6f * s;
        float gap = 4f * s;

        for (int i = 0; i < ToolSpecs.Length; i++)
        {
            float x1 = curX;
            float x0 = x1 - ToolSpecs[i].BaseW * s;
            _toolBtns[i] = (x0, by0, x1, by1, ToolSpecs[i].Label, ToolSpecs[i].Tip);
            curX = x0 - gap;
        }

        if (sidebarOn)
        {
            _sideX = _canvasX + _canvasW + 1f;
            _sideY = _canvasY;
            _sideH = _canvasH;
            float pad = 6f * s;
            _searchX = _sideX + pad;
            _searchY = _sideY + pad;
            _searchW = _sideW - pad * 2f;
            _searchH = 22f * s;
            float addBtnH = 24f * s;
            _addAtMeX0 = _sideX + pad;
            _addAtMeX1 = _sideX + _sideW - pad;
            _addAtMeY1 = _sideY + _sideH - pad;
            _addAtMeY0 = _addAtMeY1 - addBtnH;
            _listY = _searchY + _searchH + 5f * s;
            _listH = MathF.Max(20f, _addAtMeY0 - _listY - 5f * s);
        }
    }

    public void Draw(
        MapModel model, MapRenderer renderer, Skin? skin,
        VertexBatch chrome, VertexBatch mapBg, VertexBatch mapFg,
        GlyphAtlas text, GlyphAtlas small,
        int vw, int vh, double nowSec)
    {
        if (!Open) return;
        ComputeLayout(vw, vh);

        MapSnapshot snap = model.Snap;
        if (snap.Valid && model.NeedsFit)
        {
            if (MapKnobs.FullZoom.V >= MapModel.MinFullZoom)
            {
                model.Zoom = model.TargetZoom = Math.Clamp(MapKnobs.FullZoom.V, MapModel.MinFullZoom, MapModel.MaxFullZoom);
                model.CenterWx = snap.PlayerX;
                model.CenterWy = snap.PlayerY;
                model.FollowPlayer = true;
                model.NeedsFit = false;
            }
            else
            {
                model.FitArea(_canvasW, _canvasH);
            }
        }

        float dt = _lastDrawSec > 0 ? Math.Clamp((float)(nowSec - _lastDrawSec), 0f, 0.25f) : 0.016f;
        _lastDrawSec = nowSec;
        _sideScroll.Smooth = UiMotion.SmoothScroll;
        _sideScroll.TickSmooth(dt);

        float s = ChromeScale;
        float bgAlpha = Math.Clamp(MapKnobs.FullOpacity.V, 0.25f, 1f);
        chrome.Clear();

        // Outer window chrome & header (native NUI art when ui.look=native, flat palette otherwise)
        UiChrome.Frame(chrome, skin, X, Y, X + W, Y + H, bgAlpha);
        UiChrome.Header(chrome, skin, X, Y, X + W, Y + _hdrH, bgAlpha);

        string titleOverride = MapPolicy.TitleOverride;
        string areaTitle = !string.IsNullOrEmpty(titleOverride) ? titleOverride
                         : (snap.Valid && !string.IsNullOrEmpty(snap.AreaName) ? snap.AreaName : "Area Map");
        string subtitle = MapPolicy.SubtitleOverride;
        int pct = snap.Valid && snap.TileW * snap.TileH > 0
            ? (int)MathF.Round(100f * snap.ExploredCount / (snap.TileW * snap.TileH))
            : 0;

        float leftLimit = _toolBtns[^1].X0 - 8f * s;
        float titleBase = Y + (_hdrH - text.LineHeight) * 0.5f + text.Ascent;
        UiText.Draw(chrome, text, areaTitle, X + 10f * s, titleBase, Hi, leftLimit);
        float tw = UiText.Measure(text, areaTitle);
        if (pct != _metaPct || !string.Equals(subtitle, _metaSubtitle, StringComparison.Ordinal))
        {
            _metaPct = pct;
            _metaSubtitle = subtitle;
            _metaCache = string.IsNullOrEmpty(subtitle) ? $"{pct}% explored" : $"{subtitle} · {pct}%";
        }
        float metaBase = Y + (_hdrH - small.LineHeight) * 0.5f + small.Ascent;
        if (X + 18f * s + tw < leftLimit - 30f * s)
            UiText.Draw(chrome, small, _metaCache, X + 18f * s + tw, metaBase, Tx2, leftLimit);

        // Toolbar buttons (index 0 = Close uses NativeChrome.Close; 1..6 use NativeChrome.Button*)
        for (int i = 0; i < _toolBtns.Length; i++)
        {
            var tb = _toolBtns[i];
            bool hot = _hoverTool == i;
            bool pressed = hot && _pressTool == i;
            if (i == 0)
            {
                UiChrome.Close(chrome, skin, small, tb.X0, tb.Y0, tb.X1, tb.Y1, hot, 1f, pressed);
                continue;
            }
            bool active = (i == 1 && MapKnobs.Sidebar.V)
                          || (i == 2 && MapKnobs.Minimap.V)
                          || (i == 3 && MapKnobs.Grid.V)
                          || (i == 5 && model.FollowPlayer);
            UiChrome.Button(chrome, skin, tb.X0, tb.Y0, tb.X1, tb.Y1, active, hot, pressed: pressed);
            float po = UiChrome.PressOffset(pressed);
            float lw = UiText.Measure(small, tb.Label);
            UiText.Draw(chrome, small, tb.Label, tb.X0 + (tb.X1 - tb.X0 - lw) * 0.5f + po,
                        tb.Y0 + (tb.Y1 - tb.Y0 - small.LineHeight) * 0.5f + small.Ascent + po,
                        active || hot ? Hi : Tx, tb.X1);
        }

        // Flush header/frame chrome first so map draws cleanly on top of window panel
        skin?.Flush();
        if (chrome.VertexCount > 0)
            TextRig.DrawBatch(chrome.AsSpan(), chrome.VertexCount);

        // Map canvas
        if (snap.Valid && snap.HasTileData)
        {
            MapViewTransform xf = model.BuildFullTransform(_canvasX, _canvasY, _canvasW, _canvasH);
            renderer.DrawMap(
                model, in xf, mapBg, mapFg, small,
                _canvasX, _canvasY, _canvasW, _canvasH,
                isCircle: false, 0f, 0f, 0f,
                opacity: 1f, nowSec,
                isMinimap: false,
                showGrid: MapKnobs.Grid.V,
                showEdgeIndicators: false,
                hovered: in _hovered,
                draggingPin: _pinDragging && _pinDragMoved,
                draggingPinId: _pinDragId,
                dragPinWx: _pinDragWx,
                dragPinWy: _pinDragWy);
        }
        else
        {
            renderer.DrawNoData(mapBg, small, _canvasX, _canvasY, _canvasW, _canvasH,
                                isCircle: false, 0f, 0f, 0f, opacity: 1f);
        }

        // Phase 2 foreground chrome: sidebar, footer, resize grip (re-begin skin so sidebar/footer native art flushes!)
        skin?.Begin();
        chrome.Clear();
        if (_sideW > 0f)
            DrawSidebar(model, chrome, small, skin, bgAlpha);

        // Footer bar (themed NativeChrome.Header or flat CatBg + Border)
        float fy = Y + H - _ftrH;
        UiChrome.Footer(chrome, skin, X, fy, X + W, Y + H, bgAlpha);

        float fBase = fy + (_ftrH - small.LineHeight) * 0.5f + small.Ascent;
        if (MapKnobs.Coords.V && snap.Valid)
        {
            float cx = _cursorInCanvas ? _cursorWx : snap.PlayerX;
            float cy = _cursorInCanvas ? _cursorWy : snap.PlayerY;
            int cx10 = (int)MathF.Round(cx * 10f);
            int cy10 = (int)MathF.Round(cy * 10f);
            int tx = (int)MathF.Floor(cx * 0.1f);
            int ty = (int)MathF.Floor(cy * 0.1f);
            if (_cursorInCanvas != _coordCachedInCanvas || cx10 != _coordCachedCx10 || cy10 != _coordCachedCy10
                || tx != _coordCachedTx || ty != _coordCachedTy)
            {
                _coordCachedInCanvas = _cursorInCanvas;
                _coordCachedCx10 = cx10; _coordCachedCy10 = cy10;
                _coordCachedTx = tx; _coordCachedTy = ty;
                string tag = _cursorInCanvas ? "Cursor" : "You";
                _coordCache = $"{tag}: ({cx:F1}, {cy:F1})  Tile ({tx}, {ty})";
            }
            UiText.Draw(chrome, small, _coordCache, X + 10f * s, fBase, Tx2, X + W - 180f * s);
        }

        string hint = snap.CanDmJump
            ? "Click: DM Jump · Drag: Pan · DblClick: Pin · RClick: Menu"
            : "Drag: Pan · Wheel: Zoom · DblClick: Pin · RClick: Menu";
        float hw = UiText.Measure(small, hint);
        if (hw < W - 260f * s)
            UiText.Draw(chrome, small, hint, X + W - 18f * s - hw, fBase, Tx3, X + W - 16f * s);

        // Resize corner grip (bottom-right, chatbox style)
        UiChrome.ResizeGrip(chrome, X + W - 3f * s, Y + H - 3f * s, _hoverResize || _resizingWin);

        skin?.Flush();
        if (chrome.VertexCount > 0)
            TextRig.DrawBatch(chrome.AsSpan(), chrome.VertexCount);
    }

    private void DrawSidebar(MapModel model, VertexBatch b, GlyphAtlas small, Skin? skin, float bgAlpha)
    {
        float s = ChromeScale;
        UiChrome.Panel(b, skin, _sideX, _sideY, _sideX + _sideW, _sideY + _sideH, bgAlpha);

        // Search box
        UiChrome.Edit(b, skin, _searchX, _searchY, _searchX + _searchW, _searchY + _searchH, SearchFocused, bgAlpha);
        float sBase = _searchY + (_searchH - small.LineHeight) * 0.5f + small.Ascent;
        _search.Draw(b, small, _searchX + 5f * s, _searchX + _searchW - 5f * s, _searchY, _searchY + _searchH, sBase, 1f, SearchFocused, "Search pins & markers...");

        RebuildSidebarEntries(model);

        float rowH = 22f * s;
        float contentH = _sideEntries.Count * rowH;
        _sideScroll.Native = skin != null;
        _sideScroll.Scale = s;
        _sideScroll.SetRect(_sideX, _listY, _sideW, _listH);
        _sideScroll.ContentH = contentH;
        float scrollOff = _sideScroll.DisplayOffset;

        b.ClipY(_listY, _listY + _listH);
        float rowRight = _sideScroll.Overflows ? _sideX + _sideW - _sideScroll.Width - 4f * s : _sideX + _sideW - 5f * s;
        if (_sideEntries.Count == 0)
        {
            UiText.Draw(b, small, "No pins or markers", _sideX + 10f * s, _listY + 16f * s, Tx3, rowRight);
        }
        else
        {
            for (int i = 0; i < _sideEntries.Count; i++)
            {
                float ry0 = _listY + i * rowH - scrollOff;
                float ry1 = ry0 + rowH;
                if (ry1 < _listY || ry0 > _listY + _listH) continue;
                MapSidebarEntry e = _sideEntries[i];
                bool hot = _hoverSideRow == i;
                if (hot) Fill(b, _sideX + 3f * s, ry0, rowRight, ry1, Selected, 0.85f);

                // Colored marker swatch
                b.Disc(_sideX + 12f * s, (ry0 + ry1) * 0.5f, 3.6f * s, 10, e.Color.R, e.Color.G, e.Color.B, 1f);
                float rBase = ry0 + (rowH - small.LineHeight) * 0.5f + small.Ascent;
                float badgeW = UiText.Measure(small, e.Badge);
                UiText.Draw(b, small, e.Badge, rowRight - badgeW - 3f * s, rBase, Tx3, rowRight);
                UiText.Draw(b, small, e.Label, _sideX + 21f * s, rBase, hot ? Hi : Tx, rowRight - badgeW - 6f * s);
            }
        }
        b.ClearClip();
        _sideScroll.Draw(b, C(Grip, 0.9f), skin, _sideScroll.OverBar(_lastMx, _lastMy) || _sideScroll.Dragging, bgAlpha);

        // Bottom "+ Pin at My Position" quick button (fast one-click entry for free-text pin prompts)
        bool addPressed = _hoverAddAtMe && _pressAddAtMe;
        UiChrome.Button(b, skin, _addAtMeX0, _addAtMeY0, _addAtMeX1, _addAtMeY1, active: true, hot: _hoverAddAtMe, pressed: addPressed);
        const string addLbl = "+ Pin at My Position";
        float po = UiChrome.PressOffset(addPressed);
        float aw = UiText.Measure(small, addLbl);
        UiText.Draw(b, small, addLbl, _addAtMeX0 + (_addAtMeX1 - _addAtMeX0 - aw) * 0.5f + po,
                    _addAtMeY0 + (_addAtMeY1 - _addAtMeY0 - small.LineHeight) * 0.5f + small.Ascent + po, Hi, _addAtMeX1 - 2f);
    }

    private void RebuildSidebarEntries(MapModel model)
    {
        _sideEntries.Clear();
        MapSnapshot snap = model.Snap;
        if (!snap.Valid) return;
        string q = _search.Text.Trim();

        bool Matches(string a, string b)
            => q.Length == 0
               || a.Contains(q, StringComparison.OrdinalIgnoreCase)
               || b.Contains(q, StringComparison.OrdinalIgnoreCase);

        for (int i = 0; i < snap.Pins.Count; i++)
        {
            MapPinEntry p = snap.Pins[i];
            if (!p.IsPlayer && !snap.IsTileExplored(p.Wx, p.Wy)) continue;
            if (!Matches(p.DisplayNote, p.IsPlayer ? "pin" : "area")) continue;
            _sideEntries.Add(new MapSidebarEntry
            {
                Kind = p.IsPlayer ? MapHitKind.PlayerPin : MapHitKind.AreaPin,
                SourceIndex = i, Id = p.PinId, Wx = p.Wx, Wy = p.Wy, Wz = p.Wz,
                Label = p.TitleLine,
                Badge = p.IsPlayer ? "Pin" : "Area",
                Color = p.IsPlayer ? (0.95f, 0.72f, 0.22f) : (0.34f, 0.76f, 0.98f),
            });
        }
        for (int i = 0; i < model.AreaMarkers.Count; i++)
        {
            ServerMapMarker m = model.AreaMarkers[i];
            if (!m.Reveal && !snap.IsTileExplored(m.Wx, m.Wy)) continue;
            if (!Matches(m.Label, m.Note)) continue;
            _sideEntries.Add(new MapSidebarEntry
            {
                Kind = MapHitKind.ServerMarker, SourceIndex = i, MarkerId = m.Id,
                Wx = m.Wx, Wy = m.Wy, Wz = snap.PlayerZ,
                Label = m.Label, Badge = "Mark",
                Color = (m.Color.R, m.Color.G, m.Color.B),
            });
        }
        for (int i = 0; i < snap.Party.Count; i++)
        {
            PartyMarker pm = snap.Party[i];
            if (!Matches(pm.Name, "party")) continue;
            _sideEntries.Add(new MapSidebarEntry
            {
                Kind = MapHitKind.PartyMember, SourceIndex = i, Id = pm.ObjectId,
                Wx = pm.Wx, Wy = pm.Wy, Wz = pm.Wz,
                Label = pm.Name, Badge = pm.IsOwnAssociate ? "Assoc" : "Party",
                Color = pm.IsOwnAssociate ? (0.25f, 0.86f, 0.42f) : (0.92f, 0.28f, 0.28f),
            });
        }
        if (MapKnobs.Transitions.V)
        {
            for (int i = 0; i < snap.Transitions.Count; i++)
            {
                TransitionMarker tr = snap.Transitions[i];
                if (!Matches(tr.Name, "transition")) continue;
                _sideEntries.Add(new MapSidebarEntry
                {
                    Kind = MapHitKind.Transition, SourceIndex = i, Id = tr.ObjectId,
                    Wx = tr.Wx, Wy = tr.Wy, Wz = snap.PlayerZ,
                    Label = tr.Name, Badge = tr.IsDoor ? "Door" : "Exit",
                    Color = tr.IsDoor ? (0.92f, 0.68f, 0.30f) : (0.45f, 0.85f, 0.80f),
                });
            }
        }
    }

    public void DrawTooltip(VertexBatch tipBatch, GlyphAtlas small, int vw, int vh, Skin? skin)
    {
        if (!Open) return;
        _tip.DrawThemed(tipBatch, small, skin, vw - 8f, vh - 8f);
    }

    public bool MouseButton(MapModel model, bool down, int btn, int mx, int my, int mods, int clicks, GlyphAtlas? small)
    {
        if (!Open) return false;
        _lastMx = mx; _lastMy = my;
        float s = ChromeScale;

        if (!down)
        {
            bool handled = false;
            if (_pressBtn == btn)
            {
                _pressBtn = 0;
                handled = true;
            }
            if (btn == BtnLeft)
            {
                _pressTool = -1;
                _pressAddAtMe = false;
                if (_search.Dragging) { _search.MouseUp(); handled = true; }
                else _search.MouseUp();
            }
            if (_draggingWin)
            {
                _draggingWin = false;
                OnMoved?.Invoke(X, Y);
                return true;
            }
            if (_resizingWin)
            {
                _resizingWin = false;
                OnResized?.Invoke(W, H);
                return true;
            }
            if (_sideScroll.MouseUp()) return true;

            if (_pinDragging)
            {
                _pinDragging = false;
                if (_pinDragMoved)
                {
                    UiSound.PlaySelect();
                    OnCommitMovePin?.Invoke(_pinDragId, _pinDragWx, _pinDragWy, _pinDragWz, _pinDragNote);
                }
                else
                {
                    // Short click on player pin -> open full multiline pin editor
                    OnRequestEditPin?.Invoke(_pinDragId, _pinDragWx, _pinDragWy, _pinDragWz, _pinDragNote);
                }
                return true;
            }

            if (_panning)
            {
                _panning = false;
                if (!_panMoved && btn == BtnLeft && model.Snap.Valid)
                {
                    var xf = model.BuildFullTransform(_canvasX, _canvasY, _canvasW, _canvasH);
                    xf.ScreenToWorld(mx, my, out float wx, out float wy);
                    bool ctrl = (mods & SdlKeymod.Ctrl) != 0;
                    bool alt = (mods & SdlKeymod.LAlt) != 0;
                    if (alt)
                    {
                        UiSound.PlayButton();
                        OnPingAt?.Invoke(wx, wy);
                    }
                    else if (clicks >= 2)
                    {
                        OnRequestAddPin?.Invoke(wx, wy, model.Snap.PlayerZ);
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
                return true;
            }
            return handled;
        }

        if (!Contains(mx, my))
        {
            SetSearchFocused(false);
            return false;
        }

        _tip.Cut();
        _pressBtn = btn;

        // Sidebar search box focus
        if (_sideW > 0f && InRect(mx, my, _searchX, _searchY, _searchX + _searchW, _searchY + _searchH))
        {
            SetSearchFocused(true);
            _search.MouseDown(small, _searchX + 5f * s, _searchX + _searchW - 5f * s, mx, (mods & SdlKeymod.Shift) != 0, clicks >= 2);
            return true;
        }
        SetSearchFocused(false);

        // Resize corner (bottom-right 16x16)
        if (btn == BtnLeft && mx >= X + W - 16f * s && my >= Y + H - 16f * s)
        {
            _resizingWin = true;
            _resizeStartMx = mx; _resizeStartMy = my;
            _resizeStartW = W; _resizeStartH = H;
            return true;
        }

        // Header toolbar buttons
        if (btn == BtnLeft && my <= Y + _hdrH)
        {
            for (int i = 0; i < _toolBtns.Length; i++)
            {
                var tb = _toolBtns[i];
                if (InRect(mx, my, tb.X0, tb.Y0, tb.X1, tb.Y1))
                {
                    _pressTool = i;
                    HandleToolbarButton(model, i);
                    return true;
                }
            }
            // Drag window by header
            _draggingWin = true;
            _dragWinOffX = mx - X;
            _dragWinOffY = my - Y;
            _snapRects = GatherSnapRects?.Invoke() ?? Array.Empty<(float, float, float, float)>();
            return true;
        }

        // Sidebar interactions
        if (_sideW > 0f && mx >= _sideX)
        {
            if (btn == BtnLeft && InRect(mx, my, _addAtMeX0, _addAtMeY0, _addAtMeX1, _addAtMeY1))
            {
                _pressAddAtMe = true;
                UiSound.PlayButton();
                if (model.Snap.Valid)
                    OnRequestAddPin?.Invoke(model.Snap.PlayerX, model.Snap.PlayerY, model.Snap.PlayerZ);
                return true;
            }
            if (btn == BtnLeft && _sideScroll.MouseDown(mx, my)) return true;
            if (InRect(mx, my, _sideX, _listY, _sideX + _sideW, _listY + _listH))
            {
                float rowH = 22f * s;
                int row = (int)((my - _listY + _sideScroll.DisplayOffset) / rowH);
                if (row >= 0 && row < _sideEntries.Count)
                {
                    MapSidebarEntry e = _sideEntries[row];
                    model.CenterWx = e.Wx;
                    model.CenterWy = e.Wy;
                    model.FollowPlayer = false;
                    model.HighlightKind = e.Kind;
                    model.HighlightId = e.Id;
                    model.HighlightMarkerId = e.MarkerId ?? "";
                    if (btn == BtnLeft && clicks >= 2 && e.Kind == MapHitKind.PlayerPin && e.SourceIndex < model.Snap.Pins.Count)
                    {
                        MapPinEntry pin = model.Snap.Pins[e.SourceIndex];
                        OnRequestEditPin?.Invoke(pin.PinId, pin.Wx, pin.Wy, pin.Wz, pin.DisplayNote);
                    }
                    else if (btn == BtnLeft)
                    {
                        UiSound.PlaySelect();
                    }
                    else if (btn == BtnRight)
                    {
                        var hit = new MapHit { Kind = e.Kind, Index = e.SourceIndex, Id = e.Id, MarkerId = e.MarkerId ?? "", Wx = e.Wx, Wy = e.Wy, Wz = e.Wz, Title = e.Label };
                        OnContextMenu?.Invoke(mx, my, e.Wx, e.Wy, hit);
                    }
                    return true;
                }
            }
            return true;
        }

        // Map canvas interactions
        if (InRect(mx, my, _canvasX, _canvasY, _canvasX + _canvasW, _canvasY + _canvasH))
        {
            var xf = model.BuildFullTransform(_canvasX, _canvasY, _canvasW, _canvasH);
            xf.ScreenToWorld(mx, my, out float wx, out float wy);
            MapHit hit = MapRenderer.HitTest(model, in xf, mx, my, _canvasX, _canvasY, _canvasW, _canvasH);

            if (btn == BtnRight)
            {
                OnContextMenu?.Invoke(mx, my, wx, wy, hit);
                return true;
            }

            if (btn == BtnMiddle)
            {
                _panning = true;
                _panStartMx = _panLastMx = mx;
                _panStartMy = _panLastMy = my;
                _panMoved = true;
                return true;
            }

            if (btn == BtnLeft)
            {
                if (hit.Kind == MapHitKind.PlayerPin && hit.Index < model.Snap.Pins.Count)
                {
                    MapPinEntry pin = model.Snap.Pins[hit.Index];
                    _pinDragging = true;
                    _pinDragMoved = false;
                    _pinDragId = pin.PinId;
                    _pinDragStartMx = mx;
                    _pinDragStartMy = my;
                    _pinDragWx = pin.Wx;
                    _pinDragWy = pin.Wy;
                    _pinDragWz = pin.Wz;
                    _pinDragNote = pin.DisplayNote;
                    return true;
                }
                if (hit.Kind == MapHitKind.AreaPin)
                {
                    UiSound.PlaySelect();
                    OnClickAreaPin?.Invoke(hit.Id);
                    return true;
                }
                if (hit.Kind == MapHitKind.ServerMarker && hit.Clickable)
                {
                    UiSound.PlaySelect();
                    OnClickServerMarker?.Invoke(hit.MarkerId);
                    return true;
                }

                // Start pan candidate (or click on release if mouse didn't move)
                _panning = true;
                _panStartMx = _panLastMx = mx;
                _panStartMy = _panLastMy = my;
                _panMoved = false;
                return true;
            }
        }

        return true;
    }

    public bool MouseMove(MapModel model, int mx, int my, int vw, int vh, GlyphAtlas? small)
    {
        if (!Open) return false;
        _lastMx = mx; _lastMy = my;
        float s = ChromeScale;

        if (_draggingWin)
        {
            float nx = mx - _dragWinOffX;
            float ny = my - _dragWinOffY;
            Chat.Core.ChatWindow.SnapRect(ref nx, ref ny, W, H);
            if (Chat.Core.ChatWindow.EdgeThresh > 0)
                Chat.Core.ChatWindow.SnapToRects(ref nx, ref ny, W, H, _snapRects);
            X = Math.Clamp(nx, 0f, MathF.Max(0f, vw - W));
            Y = Math.Clamp(ny, 0f, MathF.Max(0f, vh - H));
            return true;
        }
        if (_resizingWin)
        {
            W = Math.Clamp(_resizeStartW + (mx - _resizeStartMx), MinW * s, MathF.Max(MinW * s, vw - X));
            H = Math.Clamp(_resizeStartH + (my - _resizeStartMy), MinH * s, MathF.Max(MinH * s, vh - Y));
            return true;
        }
        if (_sideScroll.MouseMove(mx, my)) return true;

        if (_pinDragging)
        {
            float dist2 = (mx - _pinDragStartMx) * (mx - _pinDragStartMx) + (my - _pinDragStartMy) * (my - _pinDragStartMy);
            if (dist2 > 25f) _pinDragMoved = true;
            if (_pinDragMoved)
            {
                var xf = model.BuildFullTransform(_canvasX, _canvasY, _canvasW, _canvasH);
                xf.ScreenToWorld(mx, my, out float wx, out float wy);
                _pinDragWx = Math.Clamp(wx, 0f, model.Snap.AreaWidthM);
                _pinDragWy = Math.Clamp(wy, 0f, model.Snap.AreaHeightM);
            }
            return true;
        }

        if (_panning)
        {
            float dx = mx - _panLastMx, dy = my - _panLastMy;
            _panLastMx = mx; _panLastMy = my;
            float total2 = (mx - _panStartMx) * (mx - _panStartMx) + (my - _panStartMy) * (my - _panStartMy);
            if (total2 > 25f) _panMoved = true;
            if (_panMoved) model.PanByScreenDelta(dx, dy);
            return true;
        }

        if (SearchFocused && _search.Dragging && small != null)
        {
            _search.MouseMove(small, _searchX + 5f * s, _searchX + _searchW - 5f * s, mx);
            return true;
        }

        if (!Contains(mx, my))
        {
            _hoverTool = -1;
            _hoverSideRow = -1;
            _hoverAddAtMe = false;
            _hoverResize = false;
            _cursorInCanvas = false;
            _hovered = default;
            _tip.Leave();
            return false;
        }

        _hoverResize = mx >= X + W - 16f * s && my >= Y + H - 16f * s;

        // Toolbar hover + tooltips
        _hoverTool = -1;
        if (my <= Y + _hdrH)
        {
            for (int i = 0; i < _toolBtns.Length; i++)
            {
                var tb = _toolBtns[i];
                if (InRect(mx, my, tb.X0, tb.Y0, tb.X1, tb.Y1))
                {
                    _hoverTool = i;
                    _tip.Hover(_tipKeyBtn, tb.Tip, tb.X0, tb.Y0, tb.Y1);
                    break;
                }
            }
            if (_hoverTool < 0) _tip.Leave();
            _cursorInCanvas = false;
            _hovered = default;
            return true;
        }

        // Sidebar hover
        _hoverAddAtMe = _sideW > 0f && InRect(mx, my, _addAtMeX0, _addAtMeY0, _addAtMeX1, _addAtMeY1);
        _hoverSideRow = -1;
        if (_sideW > 0f && mx >= _sideX)
        {
            _cursorInCanvas = false;
            _hovered = default;
            if (InRect(mx, my, _sideX, _listY, _sideX + _sideW, _listY + _listH))
            {
                float rowH = 22f * s;
                int row = (int)((my - _listY + _sideScroll.DisplayOffset) / rowH);
                if (row >= 0 && row < _sideEntries.Count)
                {
                    _hoverSideRow = row;
                    MapSidebarEntry e = _sideEntries[row];
                    model.HighlightKind = e.Kind;
                    model.HighlightId = e.Id;
                    model.HighlightMarkerId = e.MarkerId ?? "";
                }
            }
            _tip.Leave();
            return true;
        }

        model.HighlightKind = MapHitKind.None;

        // Map canvas hover
        _cursorInCanvas = InRect(mx, my, _canvasX, _canvasY, _canvasX + _canvasW, _canvasY + _canvasH);
        if (_cursorInCanvas && model.Snap.Valid)
        {
            var xf = model.BuildFullTransform(_canvasX, _canvasY, _canvasW, _canvasH);
            xf.ScreenToWorld(mx, my, out _cursorWx, out _cursorWy);
            MapHit hit = MapRenderer.HitTest(model, in xf, mx, my, _canvasX, _canvasY, _canvasW, _canvasH);
            bool changed = hit.Kind != _hovered.Kind || hit.Index != _hovered.Index || hit.Id != _hovered.Id
                           || !string.Equals(hit.MarkerId, _hovered.MarkerId, StringComparison.Ordinal);
            _hovered = hit;
            if (hit.Kind != MapHitKind.None)
            {
                if (changed || !_tip.Hovering || hit.Kind == MapHitKind.PartyMember)
                    _hoveredTip = FormatHitTooltip(in hit);
                _tip.Hover(_tipKeyMap, _hoveredTip, mx + 12f, my - 4f, my + 12f);
            }
            else
            {
                _tip.Leave();
            }
        }
        else
        {
            _hovered = default;
            _tip.Leave();
        }
        return true;
    }

    public bool MouseWheel(MapModel model, int dy)
    {
        if (!Open || dy == 0) return false;
        if (_sideW > 0f && InRect(_lastMx, _lastMy, _sideX, _listY, _sideX + _sideW, _listY + _listH))
        {
            _sideScroll.MouseWheel(dy, 22f * ChromeScale);
            return true;
        }
        if (InRect(_lastMx, _lastMy, _canvasX, _canvasY, _canvasX + _canvasW, _canvasY + _canvasH))
        {
            float factor = dy > 0 ? 1.18f : (1f / 1.18f);
            model.ZoomAboutScreen(factor, _lastMx, _lastMy, _canvasX, _canvasY, _canvasW, _canvasH);
            MapKnobs.FullZoom.Set(model.TargetZoom);
            return true;
        }
        return Contains(_lastMx, _lastMy);
    }

    public bool Key(MapModel model, uint sdlKey, int sdlMods)
    {
        if (!Open) return false;
        if (SearchFocused)
        {
            if (sdlKey == KeyEscape)
            {
                if (_search.Length > 0) _search.Clear();
                else SetSearchFocused(false);
                return true;
            }
            if (_search.Key(sdlKey, sdlMods, out _)) return true;
        }
        if (sdlKey == KeyEscape)
        {
            OnClose?.Invoke();
            return true;
        }
        if (sdlKey == KeyHome && !SearchFocused)
        {
            model.CenterOnPlayer(keepZoom: true);
            return true;
        }
        return false;
    }

    public void ClearSearchFocus() => SetSearchFocused(false);

    public void Type(string s)
    {
        if (!Open || !SearchFocused || string.IsNullOrEmpty(s)) return;
        _search.Insert(s);
    }

    public void CancelDrags()
    {
        _draggingWin = false;
        _resizingWin = false;
        _panning = false;
        _pinDragging = false;
        _pressBtn = 0;
        _pressTool = -1;
        _pressAddAtMe = false;
        _tip.Cut();
        SetSearchFocused(false);
    }

    private void SetSearchFocused(bool v)
    {
        if (SearchFocused == v) return;
        SearchFocused = v;
        OnKeyboardFocusChanged?.Invoke();
    }

    private void HandleToolbarButton(MapModel model, int idx)
    {
        switch (idx)
        {
            case 0: OnClose?.Invoke(); break;
            case 1:
                UiSound.PlayCheck();
                MapKnobs.Sidebar.Set(!MapKnobs.Sidebar.Own);
                break;
            case 2:
                UiSound.PlayCheck();
                MapKnobs.Minimap.Set(!MapKnobs.Minimap.Own);
                break;
            case 3:
                UiSound.PlayCheck();
                MapKnobs.Grid.Set(!MapKnobs.Grid.Own);
                break;
            case 4:
                UiSound.PlayButton();
                if (model.Snap.Valid)
                    OnRequestAddPin?.Invoke(model.Snap.PlayerX, model.Snap.PlayerY, model.Snap.PlayerZ);
                break;
            case 5:
                UiSound.PlayButton();
                model.CenterOnPlayer(keepZoom: true);
                break;
            case 6:
                UiSound.PlayButton();
                model.FitArea(_canvasW, _canvasH);
                MapKnobs.FullZoom.Set(0f); // remember auto-fit preference
                break;
        }
    }

    internal static string FormatHitTooltip(in MapHit hit)
    {
        return hit.Kind switch
        {
            MapHitKind.PlayerPin => string.IsNullOrEmpty(hit.Detail)
                ? "Player Pin (click to edit, drag to move)"
                : $"{TruncateTip(hit.Detail)}\n[Click: Edit · Drag: Move]",
            MapHitKind.AreaPin => string.IsNullOrEmpty(hit.Detail) ? "Area Pin" : TruncateTip(hit.Detail),
            MapHitKind.ServerMarker => string.IsNullOrEmpty(hit.Detail)
                ? (hit.Clickable ? $"{hit.Title}\n[Click to interact]" : hit.Title)
                : $"{hit.Title}\n{TruncateTip(hit.Detail)}",
            MapHitKind.PartyMember => hit.Detail,
            MapHitKind.Transition => $"{hit.Title}\n{hit.Detail}",
            _ => hit.Title ?? "",
        };
    }

    private static string TruncateTip(string s)
    {
        const int max = 280;
        return s.Length <= max ? s : string.Concat(s.AsSpan(0, max - 1), "…");
    }

    private static bool InRect(float px, float py, float x0, float y0, float x1, float y1)
        => px >= x0 && px <= x1 && py >= y0 && py <= y1;
}
