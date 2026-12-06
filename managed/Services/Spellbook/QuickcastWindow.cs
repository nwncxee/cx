using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Spellbook;

/// <summary>Floating/dockable NWN2-style Quickcast HUD widget with minimal chrome,
/// resizable width &amp; height when unlocked, titleless locked mode, list and compact icon grid views,
/// and right-click delegation to CX's shared <see cref="CascadeMenu"/>.</summary>
internal sealed class QuickcastWindow
{
    private const float MinDesignW = 140f;
    private const float MinDesignH = 100f;
    private const float ResizeEdgePx = 8f;
    private const float ResizeCornerPx = 12f;

    private const int MouseLeft = 1;
    private const int MouseRight = 3;

    private static readonly string[] RomanLevels = { "0", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX" };

    private readonly record struct Rect(float X0, float Y0, float X1, float Y1)
    {
        public float W => X1 - X0;
        public float H => Y1 - Y0;
        public bool Contains(float px, float py) => px >= X0 && px <= X1 && py >= Y0 && py <= Y1;
    }

    private readonly record struct VisibleItem(ReadySpellEntry Entry, byte Relevance, byte Visibility, bool Excluded);
    private readonly record struct HitItem(Rect Box, ReadySpellEntry Entry, byte Relevance, byte Visibility, bool Excluded);
    private readonly record struct TipKey(uint SpellId, byte Meta);

    public bool Open { get; set; }
    public float X, Y, W, H;
    public bool WantsKeyboard => false;
    public bool ShowExcluded { get; set; }

    public Action? OnClose;
    public Action<ReadySpellEntry, bool>? OnCast;
    public Action<float, float, ReadySpellEntry, bool>? OnSpellContextMenu;
    public Action<float, float>? OnWindowContextMenu;
    public Action<float, float>? OnMoved;
    public Action<float, float>? OnResized;

    private int _vw = 1280, _vh = 720;
    private float _scale = 1f;
    private bool _dragging;
    private float _dragOffX, _dragOffY;
    private bool _resizingW, _resizingH;
    private float _resizeStartX, _resizeStartY, _resizeStartW, _resizeStartH;
    private float _mouseX = -1f, _mouseY = -1f;

    private float _scroll;
    private float _maxScroll;

    private Rect _titleRect, _closeRect, _bodyRect;

    private readonly List<VisibleItem>[] _byLevel = CreateLevelBuckets();
    private readonly List<HitItem> _hits = new(128);
    private int _hoverHitIdx = -1;

    private readonly Tooltip _tip = new();
    private TipKey _lastTipKey;
    private bool _hasTipKey;
    private object _tipKeyObj = new();
    private string _tipText = "";

    private static List<VisibleItem>[] CreateLevelBuckets()
    {
        var arr = new List<VisibleItem>[SpellbookSnapshot.MaxLevels];
        for (int i = 0; i < arr.Length; i++) arr[i] = new List<VisibleItem>(16);
        return arr;
    }

    public void Layout(int vw, int vh, float scale)
    {
        _vw = Math.Max(1, vw);
        _vh = Math.Max(1, vh);
        _scale = MathF.Max(0.5f, scale);

        float maxW = MathF.Max(80f, _vw - 16f);
        float maxH = MathF.Max(80f, _vh - 16f);
        float minW = MathF.Min(MinDesignW * _scale, maxW);
        float minH = MathF.Min(MinDesignH * _scale, maxH);

        W = Math.Clamp(SpellbookKnobs.QcW.V, minW, maxW);
        H = Math.Clamp(SpellbookKnobs.QcH.V, minH, maxH);

        if (SpellbookKnobs.QcPlaced.V)
        {
            X = SpellbookKnobs.QcX.V;
            Y = SpellbookKnobs.QcY.V;
        }
        else
        {
            X = _vw - W - 14f * _scale;
            Y = (_vh - H) * 0.42f;
        }

        ClampToViewport();
        ComputeChromeRects();
    }

    public bool Contains(float px, float py)
        => Open && px >= X && px <= X + W && py >= Y && py <= Y + H;

    public bool MouseButton(bool down, int button, float x, float y, int mods)
    {
        if (!Open) return false;
        _mouseX = x;
        _mouseY = y;

        if (!down)
        {
            if (button == MouseLeft)
            {
                if (_resizingW || _resizingH)
                {
                    _resizingW = false;
                    _resizingH = false;
                    OnResized?.Invoke(W, H);
                    return true;
                }
                if (_dragging)
                {
                    _dragging = false;
                    OnMoved?.Invoke(X, Y);
                    return true;
                }
            }
            return Contains(x, y);
        }

        if (!Contains(x, y))
            return false;

        bool locked = SpellbookKnobs.QuickcastLocked.V;

        if (!locked && button == MouseLeft && _closeRect.Contains(x, y))
        {
            CloseWindow();
            return true;
        }

        if (!locked && button == MouseLeft)
        {
            bool corner = x >= X + W - ResizeCornerPx && y >= Y + H - ResizeCornerPx;
            bool rightEdge = x >= X + W - ResizeEdgePx;
            bool bottomEdge = y >= Y + H - ResizeEdgePx;
            if (corner || rightEdge || bottomEdge)
            {
                _resizingW = corner || rightEdge;
                _resizingH = corner || bottomEdge;
                _resizeStartX = x;
                _resizeStartY = y;
                _resizeStartW = W;
                _resizeStartH = H;
                _tip.Cut();
                return true;
            }
        }

        if (!locked && _titleRect.Contains(x, y))
        {
            if (button == MouseRight)
            {
                _tip.Cut();
                OnWindowContextMenu?.Invoke(x, y);
                return true;
            }
            if (button == MouseLeft)
            {
                _dragging = true;
                _dragOffX = x - X;
                _dragOffY = y - Y;
                _tip.Cut();
                return true;
            }
            return true;
        }

        if (_bodyRect.Contains(x, y))
        {
            for (int i = 0; i < _hits.Count; i++)
            {
                HitItem hit = _hits[i];
                if (!hit.Box.Contains(x, y)) continue;

                if (button == MouseLeft)
                {
                    _tip.Cut();
                    OnCast?.Invoke(hit.Entry, false);
                    return true;
                }
                if (button == MouseRight)
                {
                    _tip.Cut();
                    OnSpellContextMenu?.Invoke(x, y, hit.Entry, hit.Excluded);
                    return true;
                }
            }

            if (button == MouseRight)
            {
                _tip.Cut();
                OnWindowContextMenu?.Invoke(x, y);
                return true;
            }
        }
        else if (button == MouseRight)
        {
            _tip.Cut();
            OnWindowContextMenu?.Invoke(x, y);
            return true;
        }

        return true;
    }

    public bool MouseMove(float x, float y)
    {
        if (!Open) return false;
        _mouseX = x;
        _mouseY = y;

        if (_resizingW || _resizingH)
        {
            if (SpellbookKnobs.QuickcastLocked.V)
            {
                _resizingW = false;
                _resizingH = false;
                return true;
            }

            float maxW = MathF.Max(80f, MathF.Min(_vw - 16f, _vw - X));
            float maxH = MathF.Max(80f, MathF.Min(_vh - 16f, _vh - Y));
            float minW = MathF.Min(MinDesignW * _scale, maxW);
            float minH = MathF.Min(MinDesignH * _scale, maxH);

            if (_resizingW)
                W = Math.Clamp(_resizeStartW + (x - _resizeStartX), minW, maxW);
            if (_resizingH)
                H = Math.Clamp(_resizeStartH + (y - _resizeStartY), minH, maxH);

            ClampToViewport();
            ComputeChromeRects();
            return true;
        }

        if (_dragging)
        {
            if (SpellbookKnobs.QuickcastLocked.V)
            {
                _dragging = false;
                return true;
            }
            X = x - _dragOffX;
            Y = y - _dragOffY;
            ClampToViewport();
            ComputeChromeRects();
            return true;
        }

        if (!Contains(x, y))
        {
            _hoverHitIdx = -1;
            _tip.Leave();
            return false;
        }

        return true;
    }

    public bool MouseWheel(float dy)
    {
        if (!Open) return false;
        if (!Contains(_mouseX, _mouseY)) return false;
        if (_maxScroll > 0f && dy != 0f)
            _scroll = Math.Clamp(_scroll - dy * 34f * _scale, 0f, _maxScroll);
        return true;
    }

    public bool Key(int sdlKey, int sdlMods) => false;

    public void Type(string text) { }

    public void Draw(SpellbookSnapshot snap, HashSet<uint> exclusions, Skin? skin, VertexBatch bg, VertexBatch fg,
                     GlyphAtlas text, GlyphAtlas small, List<SpellIconQuad> icons)
    {
        if (!Open)
        {
            _tip.Leave();
            return;
        }

        ComputeChromeRects();
        float s = _scale;
        float pad = 6f * s;
        bool locked = SpellbookKnobs.QuickcastLocked.V;
        float bgAlpha = Math.Clamp(SpellbookKnobs.QuickcastOpacity.V, 0f, 1f);

        // Outer panel frame
        SpellChrome.DrawFrame(bg, skin, X, Y, X + W, Y + H, bgAlpha);

        // Title bar only when unlocked
        if (!locked)
        {
            SpellChrome.DrawHeader(bg, skin, X, Y, X + W, _titleRect.Y1, bgAlpha);
            float titleBase = BaselineIn(_titleRect, text);
            float titleClipX = _closeRect.X0 - pad;
            UiText.Draw(fg, text, "Quickcast", _titleRect.X0 + pad, titleBase, Tx, titleClipX);

            bool hoverClose = _closeRect.Contains(_mouseX, _mouseY);
            SpellChrome.DrawClose(bg, skin, small, _closeRect.X0, _closeRect.Y0, _closeRect.X1, _closeRect.Y1, hoverClose);
        }

        // Body background
        SpellChrome.DrawPanel(bg, skin, _bodyRect.X0, _bodyRect.Y0, _bodyRect.X1, _bodyRect.Y1, bgAlpha);

        // Filter & bucket spells by level
        for (int lv = 0; lv < _byLevel.Length; lv++) _byLevel[lv].Clear();
        _hits.Clear();

        byte ctxMode = SpellbookKnobs.QuickcastContext.V switch
        {
            SpellbookKnobs.ContextHide => 2,
            SpellbookKnobs.ContextDim => 1,
            _ => 0,
        };
        bool readyOnly = SpellbookKnobs.QuickcastReadyOnly.V;

        int totalVisible = 0;
        for (int i = 0; i < snap.ReadySpells.Count; i++)
        {
            ReadySpellEntry e = snap.ReadySpells[i];
            RustHost.SpellClassifyTarget(snap.Target.Kind, e.Info.TargetType, e.Info.Hostile, out byte rel, out _);
            bool excluded = exclusions.Contains(e.SpellId);
            byte vis = RustHost.SpellQuickcastVisible(e.UsesLeft, readyOnly, excluded, ShowExcluded, rel, ctxMode);
            if (vis == QcVis.Hidden) continue;

            int lv = Math.Clamp((int)e.SpellLevel, 0, SpellbookSnapshot.MaxLevels - 1);
            _byLevel[lv].Add(new VisibleItem(e, rel, vis, excluded));
            totalVisible++;
        }

        if (totalVisible == 0)
        {
            _maxScroll = 0f;
            _scroll = 0f;
            _hoverHitIdx = -1;
            _tip.Leave();
            string emptyMsg = snap.ReadySpells.Count == 0 ? "No castable spells" : "No ready spells";
            DrawCentered(fg, small, emptyMsg, _bodyRect, Tx3);
            if (!locked) DrawResizeGrip(fg);
            return;
        }

        // Scrollable clipped body draw
        float innerPad = 4f * s;
        float scrollBarW = 5f * s;
        float contentX0 = _bodyRect.X0 + innerPad;
        float contentX1 = _bodyRect.X1 - innerPad - scrollBarW - 2f * s;
        float availW = MathF.Max(20f, contentX1 - contentX0);

        float headerH = 18f * s;
        bool compact = SpellbookKnobs.QuickcastCompact.V;

        bg.ClipX(_bodyRect.X0 + 1f, _bodyRect.X1 - 1f);
        bg.ClipY(_bodyRect.Y0 + 1f, _bodyRect.Y1 - 1f);
        fg.ClipX(_bodyRect.X0 + 1f, _bodyRect.X1 - 1f);
        fg.ClipY(_bodyRect.Y0 + 1f, _bodyRect.Y1 - 1f);

        float curY = _bodyRect.Y0 + innerPad - _scroll;
        float startY = curY;

        for (int lv = SpellbookSnapshot.MaxLevels - 1; lv >= 0; lv--)
        {
            List<VisibleItem> list = _byLevel[lv];
            if (list.Count == 0) continue;

            if (compact)
            {
                curY = DrawCompactLevel(lv, list, contentX0, availW, curY, bgAlpha, bg, fg, small, icons);
            }
            else
            {
                if (curY + headerH > _bodyRect.Y0 && curY < _bodyRect.Y1)
                {
                    Fill(bg, contentX0, curY, contentX1, curY + headerH, CatBg);
                    float hBase = curY + (headerH - small.LineHeight) * 0.5f + small.Ascent;
                    string lvLabel = lv == 0 ? "Level 0" : $"Level {lv}";
                    UiText.Draw(fg, small, lvLabel, contentX0 + 4f * s, hBase, Tx2, contentX1 - 4f * s);
                }
                curY += headerH + 2f * s;

                curY = DrawListLevel(list, contentX0, contentX1, curY, bg, fg, small, icons);
                curY += 4f * s;
            }
        }

        bg.ClearClip();
        fg.ClearClip();

        float contentH = (curY - startY) + innerPad;
        float viewH = _bodyRect.H;
        _maxScroll = MathF.Max(0f, contentH - viewH);
        if (_scroll > _maxScroll) _scroll = _maxScroll;

        if (_maxScroll > 0f)
        {
            float sbX0 = _bodyRect.X1 - scrollBarW - 2f * s;
            float sbX1 = _bodyRect.X1 - 2f * s;
            float sbY0 = _bodyRect.Y0 + 2f * s;
            float sbY1 = _bodyRect.Y1 - 2f * s;
            bool sbHot = _mouseX >= sbX0 && _mouseX <= sbX1 && _mouseY >= sbY0 && _mouseY <= sbY1;
            SpellChrome.DrawScrollbar(bg, skin, sbX0, sbY0, sbX1, sbY1, _scroll, viewH, contentH, sbHot);
        }

        if (!locked) DrawResizeGrip(fg);

        UpdateHoverTooltip();
    }

    public void DrawTooltip(VertexBatch batch, GlyphAtlas small, int vw, int vh)
    {
        if (!Open) return;
        _tip.Draw(batch, small, small.Ascent, C(PanelBg), Tx, vw, vh);
    }

    private float DrawListLevel(List<VisibleItem> list, float x0, float x1, float curY,
                                VertexBatch bg, VertexBatch fg, GlyphAtlas small, List<SpellIconQuad> icons)
    {
        float s = _scale;
        float rowH = 24f * s;
        float iconSz = 18f * s;
        bool mouseInBody = _bodyRect.Contains(_mouseX, _mouseY);

        for (int i = 0; i < list.Count; i++)
        {
            VisibleItem item = list[i];
            float y0 = curY;
            float y1 = curY + rowH;
            curY = y1 + 2f * s;

            if (y1 <= _bodyRect.Y0 || y0 >= _bodyRect.Y1) continue;

            var box = new Rect(x0, y0, x1, y1);
            _hits.Add(new HitItem(box, item.Entry, item.Relevance, item.Visibility, item.Excluded));

            bool hovered = mouseInBody && box.Contains(_mouseX, _mouseY);
            bool dimmed = item.Visibility == QcVis.Dimmed;
            bool highlighted = item.Visibility == QcVis.Highlighted;
            float alpha = dimmed ? 0.42f : 1f;

            if (hovered)
            {
                Fill(bg, x0, y0, x1, y1, Selected, 0.45f);
                Outline(bg, x0, y0, x1, y1, highlighted ? Accent : Accent2, highlighted ? 1f : 0.6f);
            }
            else if (highlighted)
            {
                Fill(bg, x0, y0, x1, y1, Selected, dimmed ? 0.45f : 0.75f);
                Outline(bg, x0, y0, x1, y1, Accent);
            }
            else
            {
                Fill(bg, x0, y0, x1, y1, SubBg, dimmed ? 0.65f : 1f);
            }

            float ix = x0 + 3f * s;
            float iy = y0 + (rowH - iconSz) * 0.5f;
            if (!string.IsNullOrEmpty(item.Entry.Info.Icon))
            {
                icons.Add(new SpellIconQuad(
                    item.Entry.Info.Icon, ix, iy, iconSz, iconSz, alpha,
                    Clipped: true, ClipX0: _bodyRect.X0 + 1f, ClipY0: _bodyRect.Y0 + 1f,
                    ClipX1: _bodyRect.X1 - 1f, ClipY1: _bodyRect.Y1 - 1f));
            }
            else
            {
                Fill(bg, ix, iy, ix + iconSz, iy + iconSz, Frame, alpha);
            }

            float baseY = y0 + (rowH - small.LineHeight) * 0.5f + small.Ascent;

            string usesStr = $"x{item.Entry.UsesLeft}";
            float usesW = UiText.Measure(small, usesStr);
            float usesX = x1 - usesW - 5f * s;
            ChromeCol usesCol = item.Entry.UsesLeft == 0 ? Tx3 : highlighted ? Accent : Tx;
            UiText.Draw(fg, small, usesStr, usesX, baseY, usesCol, x1 - 2f * s, alpha);

            float rightLimit = usesX - 4f * s;

            if (item.Excluded)
            {
                const string exclTag = "[hidden]";
                float ew = UiText.Measure(small, exclTag);
                float ex = rightLimit - ew;
                if (ex > ix + iconSz + 24f * s)
                {
                    UiText.Draw(fg, small, exclTag, ex, baseY, Warn, rightLimit, 0.85f);
                    rightLimit = ex - 3f * s;
                }
            }

            string metaTag = MetaMagicDef.ShortTag(item.Entry.Meta);
            if (metaTag.Length > 0)
            {
                float mw = UiText.Measure(small, metaTag) + 4f * s;
                float mx = rightLimit - mw;
                if (mx > ix + iconSz + 24f * s)
                {
                    UiText.Draw(fg, small, metaTag, mx + 2f * s, baseY, Accent2, rightLimit, alpha);
                    rightLimit = mx - 2f * s;
                }
            }

            float nameX = ix + iconSz + 5f * s;
            ChromeCol nameCol = dimmed ? Tx3 : Tx;
            UiText.Draw(fg, small, item.Entry.Info.Name, nameX, baseY, nameCol, rightLimit, alpha);
        }

        return curY;
    }

    private float DrawCompactLevel(int lv, List<VisibleItem> list, float x0, float availW, float curY, float bgAlpha,
                                   VertexBatch bg, VertexBatch fg, GlyphAtlas small, List<SpellIconQuad> icons)
    {
        float s = _scale;
        float tileSz = 34f * s;
        float gap = 4f * s;
        float gutterW = 22f * s;

        float gx0 = x0;
        float gx1 = x0 + gutterW;
        float iconsX0 = gx1 + gap;
        float iconsAvailW = MathF.Max(tileSz, availW - gutterW - gap);
        int cols = Math.Max(1, (int)((iconsAvailW + gap) / (tileSz + gap)));
        int totalRows = (list.Count + cols - 1) / cols;
        float levelH = totalRows * tileSz + (totalRows - 1) * gap;

        float gy0 = curY;
        float gy1 = curY + levelH;
        if (gy1 > _bodyRect.Y0 && gy0 < _bodyRect.Y1)
        {
            float gutterAlpha = bgAlpha > 0.01f ? bgAlpha * 0.9f : 0.65f;
            Fill(bg, gx0, gy0, gx1, gy1, HeaderBg, gutterAlpha);
            Outline(bg, gx0, gy0, gx1, gy1, ColBorder);
            string roman = (uint)lv < (uint)RomanLevels.Length ? RomanLevels[lv] : lv.ToString();
            DrawCentered(fg, small, roman, new Rect(gx0, gy0, gx1, gy1), Accent);
        }

        bool mouseInBody = _bodyRect.Contains(_mouseX, _mouseY);

        for (int i = 0; i < list.Count; i++)
        {
            int col = i % cols;
            int row = i / cols;
            float tx0 = iconsX0 + col * (tileSz + gap);
            float ty0 = curY + row * (tileSz + gap);
            float tx1 = tx0 + tileSz;
            float ty1 = ty0 + tileSz;

            if (ty1 <= _bodyRect.Y0 || ty0 >= _bodyRect.Y1) continue;

            VisibleItem item = list[i];
            var box = new Rect(tx0, ty0, tx1, ty1);
            _hits.Add(new HitItem(box, item.Entry, item.Relevance, item.Visibility, item.Excluded));

            bool hovered = mouseInBody && box.Contains(_mouseX, _mouseY);
            bool dimmed = item.Visibility == QcVis.Dimmed;
            bool highlighted = item.Visibility == QcVis.Highlighted;
            float alpha = dimmed ? 0.38f : 1f;

            if (hovered)
                Fill(bg, tx0, ty0, tx1, ty1, Selected, 0.45f);
            else
                Fill(bg, tx0, ty0, tx1, ty1, SubBg, dimmed ? 0.65f : 1f);

            float inset = 2f * s;
            if (!string.IsNullOrEmpty(item.Entry.Info.Icon))
            {
                icons.Add(new SpellIconQuad(
                    item.Entry.Info.Icon, tx0 + inset, ty0 + inset, tileSz - inset * 2f, tileSz - inset * 2f, alpha,
                    Clipped: true, ClipX0: _bodyRect.X0 + 1f, ClipY0: _bodyRect.Y0 + 1f,
                    ClipX1: _bodyRect.X1 - 1f, ClipY1: _bodyRect.Y1 - 1f));
            }
            else
            {
                Fill(bg, tx0 + inset, ty0 + inset, tx1 - inset, ty1 - inset, Frame, alpha);
            }

            if (hovered)
                Outline(fg, tx0, ty0, tx1, ty1, Accent2);
            else if (highlighted)
                Outline(fg, tx0, ty0, tx1, ty1, Accent);
            else if (item.Excluded)
                Outline(fg, tx0, ty0, tx1, ty1, Warn, 0.75f);
            else
                Outline(fg, tx0, ty0, tx1, ty1, Border);

            string usesStr = item.Entry.UsesLeft.ToString();
            float uw = UiText.Measure(small, usesStr) + 4f * s;
            float uh = small.LineHeight * 0.9f;
            float ux0 = MathF.Max(tx0 + 1f, tx1 - uw - 1f);
            float uy0 = MathF.Max(ty0 + 1f, ty1 - uh - 1f);
            Fill(fg, ux0, uy0, tx1 - 1f, ty1 - 1f, PanelBg, 0.85f);
            UiText.Draw(fg, small, usesStr, ux0 + 2f * s, uy0 + small.Ascent * 0.9f,
                item.Entry.UsesLeft == 0 ? Tx3 : Tx, tx1 - 1f, alpha);
        }

        return curY + levelH + gap + 2f * s;
    }

    private void DrawResizeGrip(VertexBatch fg)
    {
        bool hot = _resizingW || _resizingH
            || (Contains(_mouseX, _mouseY) && _mouseX >= X + W - ResizeCornerPx && _mouseY >= Y + H - ResizeCornerPx);
        ChromeCol col = hot ? Accent2 : Tx3;
        float a = hot ? 0.85f : 0.45f;
        float x1 = X + W - 3f;
        float y1 = Y + H - 3f;

        // Subtle 3-dot diagonal corner grip
        for (int i = 0; i < 3; i++)
        {
            float d = i * 3f;
            Fill(fg, x1 - 2f - d, y1 - 2f, x1 - d, y1, col, a);
            if (i > 0)
                Fill(fg, x1 - 2f, y1 - 2f - d, x1, y1 - d, col, a);
        }
    }

    private void CloseWindow()
    {
        Open = false;
        _dragging = false;
        _resizingW = false;
        _resizingH = false;
        _tip.Cut();
        OnClose?.Invoke();
    }

    private void UpdateHoverTooltip()
    {
        _hoverHitIdx = -1;
        if (_bodyRect.Contains(_mouseX, _mouseY))
        {
            for (int i = 0; i < _hits.Count; i++)
            {
                if (_hits[i].Box.Contains(_mouseX, _mouseY))
                {
                    _hoverHitIdx = i;
                    break;
                }
            }
        }

        if (_hoverHitIdx < 0)
        {
            _tip.Leave();
            return;
        }

        HitItem hit = _hits[_hoverHitIdx];
        ReadySpellEntry e = hit.Entry;
        var key = new TipKey(e.SpellId, e.Meta);
        if (!_hasTipKey || key != _lastTipKey)
        {
            _lastTipKey = key;
            _hasTipKey = true;
            _tipKeyObj = new object();
            string meta = MetaMagicDef.ShortTag(e.Meta);
            _tipText = meta.Length > 0 ? $"{e.Info.Name} ({meta})" : e.Info.Name;
        }
        _tip.Hover(_tipKeyObj, _tipText, hit.Box.X0, hit.Box.Y0, hit.Box.Y1);
    }

    private void ClampToViewport()
    {
        X = Math.Clamp(X, 0f, MathF.Max(0f, _vw - W));
        Y = Math.Clamp(Y, 0f, MathF.Max(0f, _vh - H));
    }

    private void ComputeChromeRects()
    {
        float s = _scale;
        float pad = 6f * s;

        if (SpellbookKnobs.QuickcastLocked.V)
        {
            _titleRect = default;
            _closeRect = default;
            _bodyRect = new Rect(X + pad, Y + pad, X + W - pad, Y + H - pad);
            return;
        }

        float titleH = 24f * s;
        float closeSz = 16f * s;

        _titleRect = new Rect(X + 1f, Y + 1f, X + W - 1f, Y + 1f + titleH);
        _closeRect = new Rect(X + W - pad - closeSz, Y + 1f + (titleH - closeSz) * 0.5f,
                              X + W - pad, Y + 1f + (titleH + closeSz) * 0.5f);

        float by0 = _titleRect.Y1 + 5f * s;
        _bodyRect = new Rect(X + pad, by0, X + W - pad, Y + H - pad);
    }

    private static float BaselineIn(Rect r, GlyphAtlas atlas)
        => r.Y0 + (r.H - atlas.LineHeight) * 0.5f + atlas.Ascent;

    private static void DrawCentered(VertexBatch fg, GlyphAtlas atlas, string s, Rect r, ChromeCol col, float alpha = 1f)
    {
        float tw = UiText.Measure(atlas, s);
        float tx = r.X0 + MathF.Max(2f, (r.W - tw) * 0.5f);
        UiText.Draw(fg, atlas, s, tx, BaselineIn(r, atlas), col, r.X1 - 2f, alpha);
    }
}
