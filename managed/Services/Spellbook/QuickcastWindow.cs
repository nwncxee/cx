using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Spellbook;

/// <summary>Floating/dockable NWN2-style Quickcast HUD widget with minimal chrome,
/// list and compact icon grid modes, and right-click context menus.</summary>
internal sealed class QuickcastWindow
{
    private const float DesignW = 260f;
    private const float DesignH = 400f;

    private const int MouseLeft = 1;
    private const int MouseRight = 3;
    private const int SdlkEscape = 27;

    private enum CtxAction
    {
        Cast,
        CastSelf,
        Examine,
        AddToRadial,
        ToggleExclude,
        ToggleLock,
        ToggleCompact,
        ToggleReadyOnly,
        ToggleShowExcluded,
        CycleOpacity,
        CloseWindow,
    }

    private readonly record struct Rect(float X0, float Y0, float X1, float Y1)
    {
        public float W => X1 - X0;
        public float H => Y1 - Y0;
        public bool Contains(float px, float py) => px >= X0 && px <= X1 && py >= Y0 && py <= Y1;
    }

    private readonly record struct VisibleItem(ReadySpellEntry Entry, byte Relevance, byte Visibility, bool Excluded);
    private readonly record struct HitItem(Rect Box, ReadySpellEntry Entry, byte Relevance, byte Visibility, bool Excluded);
    private readonly record struct TipKey(uint SpellId, byte Meta);
    private readonly record struct CtxItem(string Label, CtxAction Action, bool Checked = false, bool Danger = false);

    public bool Open { get; set; }
    public float X, Y, W, H;
    public bool WantsKeyboard => false;

    public Action? OnClose;
    public Action<ReadySpellEntry, bool>? OnCast;
    public Action<uint>? OnExamine;
    public Action<uint, byte, byte, byte>? OnAddToRadial;
    public Action<uint>? OnToggleExclude;
    public Action<float, float>? OnMoved;

    private int _vw = 1280, _vh = 720;
    private float _scale = 1f;
    private bool _dragging;
    private float _dragOffX, _dragOffY;
    private float _mouseX = -1f, _mouseY = -1f;

    private bool _showExcluded;
    private float _scroll;
    private float _maxScroll;

    private Rect _titleRect, _closeRect, _bodyRect;

    private readonly List<VisibleItem>[] _byLevel = CreateLevelBuckets();
    private readonly List<HitItem> _hits = new(128);
    private int _hoverHitIdx = -1;

    private bool _ctxOpen;
    private float _ctxAnchorX, _ctxAnchorY;
    private Rect _ctxRect;
    private ReadySpellEntry _ctxSpell;
    private readonly List<CtxItem> _ctxItems = new(8);
    private readonly List<Rect> _ctxItemRects = new(8);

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

        W = MathF.Min(DesignW * _scale, MathF.Max(160f, _vw - 16f));
        H = MathF.Min(DesignH * _scale, MathF.Max(180f, _vh - 32f));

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
        if (_ctxOpen) LayoutContextMenu();
    }

    public bool Contains(float px, float py)
    {
        if (!Open) return false;
        if (_ctxOpen && _ctxRect.Contains(px, py)) return true;
        return px >= X && px <= X + W && py >= Y && py <= Y + H;
    }

    public bool MouseButton(bool down, int button, float x, float y, int mods)
    {
        if (!Open) return false;
        _mouseX = x;
        _mouseY = y;

        if (!down)
        {
            if (_dragging && button == MouseLeft)
            {
                _dragging = false;
                OnMoved?.Invoke(X, Y);
                return true;
            }
            return Contains(x, y);
        }

        // Context menu intercepts clicks first
        if (_ctxOpen)
        {
            if (_ctxRect.Contains(x, y))
            {
                if (button == MouseLeft)
                {
                    for (int i = 0; i < _ctxItemRects.Count && i < _ctxItems.Count; i++)
                    {
                        if (_ctxItemRects[i].Contains(x, y))
                        {
                            ExecuteContextAction(_ctxItems[i].Action);
                            CloseContextMenu();
                            return true;
                        }
                    }
                }
                CloseContextMenu();
                return true;
            }

            CloseContextMenu();
            if (!WindowContains(x, y))
                return false;
        }

        if (!WindowContains(x, y))
            return false;

        bool locked = SpellbookKnobs.QuickcastLocked.V;

        if (button == MouseLeft && !locked && _closeRect.Contains(x, y))
        {
            CloseWindow();
            return true;
        }

        if (_titleRect.Contains(x, y))
        {
            if (button == MouseRight)
            {
                OpenWindowMenu(x, y);
                return true;
            }
            if (button == MouseLeft && !locked)
            {
                _dragging = true;
                _dragOffX = x - X;
                _dragOffY = y - Y;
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
                    OpenSpellMenu(x, y, hit.Entry, hit.Excluded);
                    return true;
                }
            }

            if (button == MouseRight)
            {
                OpenWindowMenu(x, y);
                return true;
            }
        }
        else if (button == MouseRight)
        {
            OpenWindowMenu(x, y);
            return true;
        }

        return true;
    }

    public bool MouseMove(float x, float y)
    {
        if (!Open) return false;
        _mouseX = x;
        _mouseY = y;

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
        if (_ctxOpen) return true;
        if (_maxScroll > 0f && dy != 0f)
            _scroll = Math.Clamp(_scroll - dy * 34f * _scale, 0f, _maxScroll);
        return true;
    }

    public bool Key(int sdlKey, int sdlMods)
    {
        if (!Open) return false;
        if (_ctxOpen && sdlKey == SdlkEscape)
        {
            CloseContextMenu();
            return true;
        }
        return false;
    }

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

        // Minimal title bar: "Quickcast" + optional [x] when unlocked
        SpellChrome.DrawHeader(bg, skin, X, Y, X + W, _titleRect.Y1, bgAlpha);
        float titleBase = BaselineIn(_titleRect, text);
        float titleClipX = locked ? _titleRect.X1 - pad : _closeRect.X0 - pad;
        UiText.Draw(fg, text, "Quickcast", _titleRect.X0 + pad, titleBase, Tx, titleClipX);

        if (!locked)
        {
            bool hoverClose = !_ctxOpen && _closeRect.Contains(_mouseX, _mouseY);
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
            byte vis = RustHost.SpellQuickcastVisible(e.UsesLeft, readyOnly, excluded, _showExcluded, rel, ctxMode);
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
            if (_ctxOpen) DrawContextMenu(fg, small);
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

            if (curY + headerH > _bodyRect.Y0 && curY < _bodyRect.Y1)
            {
                Fill(bg, contentX0, curY, contentX1, curY + headerH, CatBg);
                float hBase = curY + (headerH - small.LineHeight) * 0.5f + small.Ascent;
                string lvLabel = lv == 0 ? "Level 0" : $"Level {lv}";
                UiText.Draw(fg, small, lvLabel, contentX0 + 4f * s, hBase, Tx2, contentX1 - 4f * s);
            }
            curY += headerH + 2f * s;

            if (compact)
                curY = DrawCompactLevel(list, contentX0, availW, curY, bg, fg, small, icons);
            else
                curY = DrawListLevel(list, contentX0, contentX1, curY, bg, fg, small, icons);

            curY += 4f * s;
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
            bool sbHot = !_ctxOpen && _mouseX >= sbX0 && _mouseX <= sbX1 && _mouseY >= sbY0 && _mouseY <= sbY1;
            SpellChrome.DrawScrollbar(bg, skin, sbX0, sbY0, sbX1, sbY1, _scroll, viewH, contentH, sbHot);
        }

        UpdateHoverTooltip();

        // Draw context menu in fg so it sits above skin, bg, and spell icons
        if (_ctxOpen) DrawContextMenu(fg, small);
    }

    public void DrawTooltip(VertexBatch batch, GlyphAtlas small, int vw, int vh)
    {
        if (!Open || _ctxOpen) return;
        _tip.Draw(batch, small, small.Ascent, C(PanelBg), Tx, vw, vh);
    }

    private float DrawListLevel(List<VisibleItem> list, float x0, float x1, float curY,
                                VertexBatch bg, VertexBatch fg, GlyphAtlas small, List<SpellIconQuad> icons)
    {
        float s = _scale;
        float rowH = 24f * s;
        float iconSz = 18f * s;
        bool mouseInBody = !_ctxOpen && _bodyRect.Contains(_mouseX, _mouseY);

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

            ChromeCol rowBg = hovered ? Hi : highlighted ? Selected : SubBg;
            Fill(bg, x0, y0, x1, y1, rowBg, dimmed ? 0.65f : 1f);
            if (highlighted)
                Outline(bg, x0, y0, x1, y1, Accent);
            else if (hovered)
                Outline(bg, x0, y0, x1, y1, Frame);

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

    private float DrawCompactLevel(List<VisibleItem> list, float x0, float availW, float curY,
                                   VertexBatch bg, VertexBatch fg, GlyphAtlas small, List<SpellIconQuad> icons)
    {
        float s = _scale;
        float tileSz = 32f * s;
        float gap = 4f * s;
        int cols = Math.Max(1, (int)((availW + gap) / (tileSz + gap)));
        bool mouseInBody = !_ctxOpen && _bodyRect.Contains(_mouseX, _mouseY);

        for (int i = 0; i < list.Count; i++)
        {
            int col = i % cols;
            int row = i / cols;
            float tx0 = x0 + col * (tileSz + gap);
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

            Fill(bg, tx0, ty0, tx1, ty1, hovered ? Hi : SubBg, dimmed ? 0.65f : 1f);

            float inset = 2f * s;
            if (!string.IsNullOrEmpty(item.Entry.Info.Icon))
            {
                icons.Add(new SpellIconQuad(
                    item.Entry.Info.Icon, tx0 + inset, ty0 + inset, tileSz - inset * 2f, tileSz - inset * 2f, alpha,
                    Clipped: true, ClipX0: _bodyRect.X0 + 1f, ClipY0: _bodyRect.Y0 + 1f,
                    ClipX1: _bodyRect.X1 - 1f, ClipY1: _bodyRect.Y1 - 1f));
            }

            if (highlighted)
                Outline(fg, tx0, ty0, tx1, ty1, Accent);
            else if (item.Excluded)
                Outline(fg, tx0, ty0, tx1, ty1, Warn, 0.75f);
            else
                Outline(fg, tx0, ty0, tx1, ty1, hovered ? Tx2 : Border);

            string metaTag = MetaMagicDef.ShortTag(item.Entry.Meta);
            if (metaTag.Length > 0)
            {
                float mw = MathF.Min(tileSz - 4f * s, UiText.Measure(small, metaTag) + 3f * s);
                float mh = small.LineHeight * 0.85f;
                Fill(fg, tx0 + 1f, ty0 + 1f, tx0 + 1f + mw, ty0 + 1f + mh, PanelBg, 0.85f);
                UiText.Draw(fg, small, metaTag, tx0 + 2f * s, ty0 + small.Ascent * 0.85f, Accent2, tx1 - 2f * s, alpha);
            }

            string usesStr = item.Entry.UsesLeft.ToString();
            float uw = UiText.Measure(small, usesStr) + 4f * s;
            float uh = small.LineHeight * 0.9f;
            float ux0 = MathF.Max(tx0 + 1f, tx1 - uw - 1f);
            float uy0 = MathF.Max(ty0 + 1f, ty1 - uh - 1f);
            Fill(fg, ux0, uy0, tx1 - 1f, ty1 - 1f, PanelBg, 0.85f);
            UiText.Draw(fg, small, usesStr, ux0 + 2f * s, uy0 + small.Ascent * 0.9f,
                item.Entry.UsesLeft == 0 ? Tx3 : Tx, tx1 - 1f, alpha);
        }

        int totalRows = (list.Count + cols - 1) / cols;
        return curY + totalRows * (tileSz + gap);
    }

    private void OpenSpellMenu(float x, float y, ReadySpellEntry entry, bool excluded)
    {
        _ctxSpell = entry;
        _ctxItems.Clear();
        _ctxItems.Add(new CtxItem("Cast Spell", CtxAction.Cast));
        _ctxItems.Add(new CtxItem("Cast on Self", CtxAction.CastSelf));
        _ctxItems.Add(new CtxItem("Examine Spell", CtxAction.Examine));
        _ctxItems.Add(new CtxItem("Add to Spell Radial", CtxAction.AddToRadial));
        _ctxItems.Add(new CtxItem(excluded ? "Show in Quickcast" : "Hide from Quickcast", CtxAction.ToggleExclude));

        _ctxAnchorX = x;
        _ctxAnchorY = y;
        _ctxOpen = true;
        _tip.Cut();
        LayoutContextMenu();
    }

    private void OpenWindowMenu(float x, float y)
    {
        bool locked = SpellbookKnobs.QuickcastLocked.V;
        bool compact = SpellbookKnobs.QuickcastCompact.V;
        bool readyOnly = SpellbookKnobs.QuickcastReadyOnly.V;

        _ctxItems.Clear();
        _ctxItems.Add(new CtxItem(locked ? "Unlock Window" : "Lock Window", CtxAction.ToggleLock, Checked: locked));
        _ctxItems.Add(new CtxItem(compact ? "List View" : "Compact Icon Grid", CtxAction.ToggleCompact));
        _ctxItems.Add(new CtxItem("Ready Spells Only", CtxAction.ToggleReadyOnly, Checked: readyOnly));
        _ctxItems.Add(new CtxItem("Show Hidden Spells", CtxAction.ToggleShowExcluded, Checked: _showExcluded));
        int pct = (int)MathF.Round(Math.Clamp(SpellbookKnobs.QuickcastOpacity.V, 0f, 1f) * 100f);
        _ctxItems.Add(new CtxItem($"Background Opacity: {pct}%", CtxAction.CycleOpacity));
        if (!locked)
            _ctxItems.Add(new CtxItem("Close Quickcast", CtxAction.CloseWindow, Danger: true));

        _ctxAnchorX = x;
        _ctxAnchorY = y;
        _ctxOpen = true;
        _tip.Cut();
        LayoutContextMenu();
    }

    private void CloseContextMenu()
    {
        _ctxOpen = false;
        _ctxItems.Clear();
        _ctxItemRects.Clear();
    }

    private void LayoutContextMenu()
    {
        float s = _scale;
        float pad = 4f * s;
        float itemH = 22f * s;
        float menuW = 164f * s;
        float menuH = pad * 2f + _ctxItems.Count * itemH;

        float mx0 = Math.Clamp(_ctxAnchorX, 4f * s, MathF.Max(4f * s, _vw - menuW - 4f * s));
        float my0 = Math.Clamp(_ctxAnchorY, 4f * s, MathF.Max(4f * s, _vh - menuH - 4f * s));
        _ctxRect = new Rect(mx0, my0, mx0 + menuW, my0 + menuH);

        _ctxItemRects.Clear();
        float curY = my0 + pad;
        for (int i = 0; i < _ctxItems.Count; i++)
        {
            _ctxItemRects.Add(new Rect(mx0 + pad, curY, mx0 + menuW - pad, curY + itemH));
            curY += itemH;
        }
    }

    private void DrawContextMenu(VertexBatch fg, GlyphAtlas small)
    {
        if (!_ctxOpen || _ctxItems.Count == 0) return;
        LayoutContextMenu();

        float s = _scale;
        SpellChrome.DrawFrame(fg, null, _ctxRect.X0, _ctxRect.Y0, _ctxRect.X1, _ctxRect.Y1, 0.98f);
        Outline(fg, _ctxRect.X0, _ctxRect.Y0, _ctxRect.X1, _ctxRect.Y1, Accent2);

        for (int i = 0; i < _ctxItems.Count && i < _ctxItemRects.Count; i++)
        {
            CtxItem item = _ctxItems[i];
            Rect r = _ctxItemRects[i];
            bool hover = r.Contains(_mouseX, _mouseY);

            if (hover)
                Fill(fg, r.X0, r.Y0, r.X1, r.Y1, Hi, 0.95f);

            float textX = r.X0 + 6f * s;
            float clipX = r.X1 - 6f * s;
            if (item.Checked)
            {
                float dot = 6f * s;
                float dx0 = r.X1 - dot - 6f * s;
                float dy0 = r.Y0 + (r.H - dot) * 0.5f;
                Fill(fg, dx0, dy0, dx0 + dot, dy0 + dot, Accent);
                clipX = dx0 - 4f * s;
            }

            ChromeCol col = item.Danger ? Warn : (item.Checked ? Accent : (hover ? Tx : Tx2));
            UiText.Draw(fg, small, item.Label, textX, BaselineIn(r, small), col, clipX);
        }
    }

    private void ExecuteContextAction(CtxAction action)
    {
        switch (action)
        {
            case CtxAction.Cast:
                OnCast?.Invoke(_ctxSpell, false);
                break;
            case CtxAction.CastSelf:
                OnCast?.Invoke(_ctxSpell, true);
                break;
            case CtxAction.Examine:
                OnExamine?.Invoke(_ctxSpell.SpellId);
                break;
            case CtxAction.AddToRadial:
                OnAddToRadial?.Invoke(_ctxSpell.SpellId, _ctxSpell.MultiClassIdx, _ctxSpell.DomainLevel, _ctxSpell.Meta);
                break;
            case CtxAction.ToggleExclude:
                OnToggleExclude?.Invoke(_ctxSpell.SpellId);
                break;
            case CtxAction.ToggleLock:
                SpellbookKnobs.QuickcastLocked.Set(!SpellbookKnobs.QuickcastLocked.V);
                if (SpellbookKnobs.QuickcastLocked.V) _dragging = false;
                break;
            case CtxAction.ToggleCompact:
                SpellbookKnobs.QuickcastCompact.Set(!SpellbookKnobs.QuickcastCompact.V);
                _scroll = 0f;
                break;
            case CtxAction.ToggleReadyOnly:
                SpellbookKnobs.QuickcastReadyOnly.Set(!SpellbookKnobs.QuickcastReadyOnly.V);
                _scroll = 0f;
                break;
            case CtxAction.ToggleShowExcluded:
                _showExcluded = !_showExcluded;
                _scroll = 0f;
                break;
            case CtxAction.CycleOpacity:
            {
                float cur = SpellbookKnobs.QuickcastOpacity.V;
                float next = cur > 0.875f ? 0.75f : cur > 0.625f ? 0.50f : cur > 0.375f ? 0.25f : cur > 0.125f ? 0f : 1f;
                SpellbookKnobs.QuickcastOpacity.Set(next);
                break;
            }
            case CtxAction.CloseWindow:
                if (!SpellbookKnobs.QuickcastLocked.V) CloseWindow();
                break;
        }
    }

    private void CloseWindow()
    {
        Open = false;
        _dragging = false;
        CloseContextMenu();
        _tip.Cut();
        OnClose?.Invoke();
    }

    private void UpdateHoverTooltip()
    {
        _hoverHitIdx = -1;
        if (!_ctxOpen && _bodyRect.Contains(_mouseX, _mouseY))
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

    private bool WindowContains(float px, float py)
        => px >= X && px <= X + W && py >= Y && py <= Y + H;

    private void ClampToViewport()
    {
        X = Math.Clamp(X, 0f, MathF.Max(0f, _vw - W));
        Y = Math.Clamp(Y, 0f, MathF.Max(0f, _vh - H));
    }

    private void ComputeChromeRects()
    {
        float s = _scale;
        float pad = 6f * s;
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
