using System;
using System.Collections.Generic;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Spellbook;

/// <summary>Floating/dockable NWN2-style Quickcast HUD widget: live target badge, search,
/// contextual target filtering, per-character exclusions, list and compact icon grid modes.</summary>
internal sealed class QuickcastWindow
{
    private const float DesignW = 290f;
    private const float DesignH = 420f;
    private const int MaxSearchLen = 64;

    private const int MouseLeft = 1;
    private const int MouseRight = 3;
    private const int SdlkBackspace = 8;
    private const int SdlkReturn = 13;
    private const int SdlkEscape = 27;

    private readonly record struct Rect(float X0, float Y0, float X1, float Y1)
    {
        public float W => X1 - X0;
        public float H => Y1 - Y0;
        public bool Contains(float px, float py) => px >= X0 && px <= X1 && py >= Y0 && py <= Y1;
    }

    private readonly record struct VisibleItem(ReadySpellEntry Entry, byte Relevance, byte Visibility, bool Excluded);
    private readonly record struct HitItem(Rect Box, ReadySpellEntry Entry, byte Relevance, byte Visibility, bool Excluded);
    private readonly record struct TipKey(uint SpellId, byte ClassIdx, byte DomainLevel, byte Meta, byte UsesLeft, byte Relevance, bool Excluded);

    public bool Open { get; set; }
    public float X, Y, W, H;
    public bool WantsKeyboard => _searchFocused;

    public Action? OnClose;
    public Action<ReadySpellEntry, bool>? OnCast;
    public Action<uint>? OnToggleExclude;
    public Action<float, float>? OnMoved;

    private int _vw = 1280, _vh = 720;
    private float _scale = 1f;
    private bool _dragging;
    private float _dragOffX, _dragOffY;
    private float _mouseX = -1f, _mouseY = -1f;

    private bool _searchFocused;
    private string _search = "";
    private byte[] _searchUtf8 = Array.Empty<byte>();
    private bool _showExcluded;

    private float _scroll;
    private float _maxScroll;

    private Rect _titleRect, _closeRect, _searchRect, _searchClearRect, _bodyRect;
    private readonly Rect[] _pillRects = new Rect[4];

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

        W = MathF.Min(DesignW * _scale, MathF.Max(180f, _vw - 16f));
        H = MathF.Min(DesignH * _scale, MathF.Max(200f, _vh - 32f));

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
            if (_dragging && button == MouseLeft)
            {
                _dragging = false;
                OnMoved?.Invoke(X, Y);
                return true;
            }
            return Contains(x, y);
        }

        if (!Contains(x, y))
        {
            _searchFocused = false;
            return false;
        }

        if (button == MouseLeft && _closeRect.Contains(x, y))
        {
            Open = false;
            _searchFocused = false;
            _dragging = false;
            _tip.Cut();
            OnClose?.Invoke();
            return true;
        }

        if (button == MouseLeft && _titleRect.Contains(x, y))
        {
            _searchFocused = false;
            _dragging = true;
            _dragOffX = x - X;
            _dragOffY = y - Y;
            return true;
        }

        if (button == MouseLeft && _searchRect.Contains(x, y))
        {
            if (_search.Length > 0 && _searchClearRect.Contains(x, y))
            {
                SetSearch("");
                _searchFocused = true;
                return true;
            }
            _searchFocused = true;
            return true;
        }

        _searchFocused = false;

        if (button == MouseLeft)
        {
            for (int i = 0; i < _pillRects.Length; i++)
            {
                if (_pillRects[i].Contains(x, y))
                {
                    HandlePillClick(i);
                    return true;
                }
            }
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
                    if ((mods & SdlKeymod.Shift) != 0)
                        OnCast?.Invoke(hit.Entry, true);
                    else
                        OnToggleExclude?.Invoke(hit.Entry.SpellId);
                    return true;
                }
            }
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

    public bool Key(int sdlKey, int sdlMods)
    {
        if (!Open || !_searchFocused) return false;

        if (sdlKey == SdlkEscape)
        {
            if (_search.Length > 0) SetSearch("");
            else _searchFocused = false;
            return true;
        }
        if (sdlKey == SdlkReturn)
        {
            _searchFocused = false;
            return true;
        }
        if (sdlKey == SdlkBackspace)
        {
            if (_search.Length > 0)
            {
                int cut = _search.Length - 1;
                if (cut > 0 && char.IsLowSurrogate(_search[cut]) && char.IsHighSurrogate(_search[cut - 1]))
                    cut--;
                SetSearch(_search[..cut]);
            }
            return true;
        }
        if ((sdlMods & SdlKeymod.Ctrl) != 0 && (sdlKey == 'u' || sdlKey == 'a'))
        {
            SetSearch("");
            return true;
        }

        return true;
    }

    public void Type(string text)
    {
        if (!Open || !_searchFocused || string.IsNullOrEmpty(text)) return;

        var sb = new StringBuilder(_search, Math.Min(MaxSearchLen, _search.Length + text.Length));
        for (int i = 0; i < text.Length && sb.Length < MaxSearchLen; i++)
        {
            char c = text[i];
            if (c >= ' ' && c != 127) sb.Append(c);
        }
        if (sb.Length != _search.Length)
            SetSearch(sb.ToString());
    }

    public void Draw(SpellbookSnapshot snap, HashSet<uint> exclusions, VertexBatch bg, VertexBatch fg,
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

        // Outer panel frame
        Fill(bg, X, Y, X + W, Y + H, PanelBg);
        Outline(bg, X, Y, X + W, Y + H, Border);

        // Title bar
        Fill(bg, _titleRect.X0, _titleRect.Y0, _titleRect.X1, _titleRect.Y1, HeaderBg);
        Fill(bg, X + 1f, _titleRect.Y1 - 1f, X + W - 1f, _titleRect.Y1, ColBorder);

        float titleBase = BaselineIn(_titleRect, text);
        float titleEnd = UiText.Draw(fg, text, "Quickcast", _titleRect.X0 + pad, titleBase, Tx, _closeRect.X0 - pad);

        // Target status badge in title bar
        DrawTargetBadge(snap.Target, titleEnd + 6f * s, _closeRect.X0 - 4f * s, _titleRect, bg, fg, small);

        // Close [X] button
        bool hoverClose = _closeRect.Contains(_mouseX, _mouseY);
        if (hoverClose) Fill(bg, _closeRect.X0, _closeRect.Y0, _closeRect.X1, _closeRect.Y1, Hi);
        Outline(bg, _closeRect.X0, _closeRect.Y0, _closeRect.X1, _closeRect.Y1, Border);
        DrawCentered(fg, small, "X", _closeRect, hoverClose ? Tx : Tx2);

        // Search box
        Fill(bg, _searchRect.X0, _searchRect.Y0, _searchRect.X1, _searchRect.Y1, Input);
        Outline(bg, _searchRect.X0, _searchRect.Y0, _searchRect.X1, _searchRect.Y1, _searchFocused ? Accent : Border);
        float searchBase = BaselineIn(_searchRect, small);
        float searchTextClip = _search.Length > 0 ? _searchClearRect.X0 - 3f * s : _searchRect.X1 - 4f * s;
        if (_search.Length > 0)
        {
            int from = UiText.TailFrom(small, _search, MathF.Max(16f, searchTextClip - (_searchRect.X0 + 5f * s)));
            float endX = UiText.DrawTyped(fg, small, _search, from, _searchRect.X0 + 5f * s, searchBase, Tx, searchTextClip);
            if (_searchFocused)
                Fill(fg, endX + 1f, _searchRect.Y0 + 3f * s, endX + 2f, _searchRect.Y1 - 3f * s, Accent);

            bool hoverClear = _searchClearRect.Contains(_mouseX, _mouseY);
            DrawCentered(fg, small, "x", _searchClearRect, hoverClear ? Tx : Tx3);
        }
        else
        {
            string placeholder = _searchFocused ? "|" : "Search spells...";
            UiText.Draw(fg, small, placeholder, _searchRect.X0 + 5f * s, searchBase, _searchFocused ? Accent : Tx3, searchTextClip);
        }

        // Toggle pills
        string ctxLabel = SpellbookKnobs.QuickcastContext.V switch
        {
            SpellbookKnobs.ContextHide => "Ctx:Hide",
            SpellbookKnobs.ContextDim => "Ctx:Dim",
            _ => "Ctx:Off",
        };
        DrawPill(_pillRects[0], ctxLabel, SpellbookKnobs.QuickcastContext.V != SpellbookKnobs.ContextOff, bg, fg, small);
        DrawPill(_pillRects[1], "Rdy", SpellbookKnobs.QuickcastReadyOnly.V, bg, fg, small);
        DrawPill(_pillRects[2], "Grid", SpellbookKnobs.QuickcastCompact.V, bg, fg, small);
        DrawPill(_pillRects[3], "Excl", _showExcluded, bg, fg, small);

        // Body background
        Fill(bg, _bodyRect.X0, _bodyRect.Y0, _bodyRect.X1, _bodyRect.Y1, ListBg);
        Outline(bg, _bodyRect.X0, _bodyRect.Y0, _bodyRect.X1, _bodyRect.Y1, ColBorder);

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
        bool hasSearch = _searchUtf8.Length > 0;

        int totalVisible = 0;
        for (int i = 0; i < snap.ReadySpells.Count; i++)
        {
            ReadySpellEntry e = snap.ReadySpells[i];
            if (hasSearch && !RustHost.SpellAsciiContainsCi(e.Info.NameUtf8, _searchUtf8))
                continue;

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
            string emptyMsg = snap.ReadySpells.Count == 0 ? "No castable spells" : "No matching spells";
            DrawCentered(fg, small, emptyMsg, _bodyRect, Tx3);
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

            // Level divider header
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

        // Scrollbar
        if (_maxScroll > 0f)
        {
            float sbX0 = _bodyRect.X1 - scrollBarW - 2f * s;
            float sbX1 = _bodyRect.X1 - 2f * s;
            float sbY0 = _bodyRect.Y0 + 2f * s;
            float sbY1 = _bodyRect.Y1 - 2f * s;
            float trackH = MathF.Max(1f, sbY1 - sbY0);
            Fill(bg, sbX0, sbY0, sbX1, sbY1, Track);
            float thumbH = MathF.Max(18f * s, trackH * (viewH / contentH));
            float thumbY = sbY0 + (trackH - thumbH) * (_scroll / _maxScroll);
            Fill(bg, sbX0, thumbY, sbX1, thumbY + thumbH, Grip);
        }

        // Hover & tooltip update
        UpdateHoverTooltip(snap.Target);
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

            ChromeCol rowBg = hovered ? Hi : highlighted ? Selected : SubBg;
            Fill(bg, x0, y0, x1, y1, rowBg, dimmed ? 0.65f : 1f);
            if (highlighted)
                Outline(bg, x0, y0, x1, y1, Accent);
            else if (hovered)
                Outline(bg, x0, y0, x1, y1, Frame);

            // Icon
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

            // Uses badge on right
            string usesStr = $"x{item.Entry.UsesLeft}";
            float usesW = UiText.Measure(small, usesStr);
            float usesX = x1 - usesW - 5f * s;
            ChromeCol usesCol = item.Entry.UsesLeft == 0 ? Tx3 : highlighted ? Accent : Tx;
            UiText.Draw(fg, small, usesStr, usesX, baseY, usesCol, x1 - 2f * s, alpha);

            float rightLimit = usesX - 4f * s;

            // [excl] marker if excluded
            if (item.Excluded)
            {
                const string exclTag = "[excl]";
                float ew = UiText.Measure(small, exclTag);
                float ex = rightLimit - ew;
                if (ex > ix + iconSz + 24f * s)
                {
                    UiText.Draw(fg, small, exclTag, ex, baseY, Warn, rightLimit, 0.85f);
                    rightLimit = ex - 3f * s;
                }
            }

            // Metamagic short tag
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

            // Spell name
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
        bool mouseInBody = _bodyRect.Contains(_mouseX, _mouseY);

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

            // Metamagic tag in top-left
            string metaTag = MetaMagicDef.ShortTag(item.Entry.Meta);
            if (metaTag.Length > 0)
            {
                float mw = MathF.Min(tileSz - 4f * s, UiText.Measure(small, metaTag) + 3f * s);
                float mh = small.LineHeight * 0.85f;
                Fill(fg, tx0 + 1f, ty0 + 1f, tx0 + 1f + mw, ty0 + 1f + mh, PanelBg, 0.85f);
                UiText.Draw(fg, small, metaTag, tx0 + 2f * s, ty0 + small.Ascent * 0.85f, Accent2, tx1 - 2f * s, alpha);
            }

            // Uses count overlay in bottom-right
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

    private void DrawTargetBadge(TargetSnapshot target, float minX, float maxX, Rect titleRect,
                                 VertexBatch bg, VertexBatch fg, GlyphAtlas small)
    {
        float avail = maxX - minX;
        if (avail < 32f * _scale) return;

        ChromeCol badgeCol = target.Kind switch
        {
            SpellTargetKind.Hostile => Warn,
            SpellTargetKind.Friend or SpellTargetKind.Self => Ok,
            SpellTargetKind.None => Tx3,
            _ => Tx2,
        };

        string label = target.Valid && target.Name.Length > 0
            ? $"{target.KindLabel}: {target.Name}"
            : target.KindLabel;

        float padX = 5f * _scale;
        float textW = UiText.Measure(small, label);
        float badgeW = MathF.Min(avail, textW + padX * 2f);
        float bx1 = maxX;
        float bx0 = bx1 - badgeW;
        float by0 = titleRect.Y0 + 4f * _scale;
        float by1 = titleRect.Y1 - 4f * _scale;

        Fill(bg, bx0, by0, bx1, by1, SubBg, 0.9f);
        Outline(bg, bx0, by0, bx1, by1, badgeCol, 0.85f);
        float baseY = by0 + (by1 - by0 - small.LineHeight) * 0.5f + small.Ascent;
        UiText.Draw(fg, small, label, bx0 + padX, baseY, badgeCol, bx1 - padX);
    }

    private void DrawPill(Rect r, string label, bool active, VertexBatch bg, VertexBatch fg, GlyphAtlas small)
    {
        bool hover = r.Contains(_mouseX, _mouseY);
        Fill(bg, r.X0, r.Y0, r.X1, r.Y1, active ? Selected : hover ? Hi : SubBg);
        Outline(bg, r.X0, r.Y0, r.X1, r.Y1, active ? Accent : Border);
        DrawCentered(fg, small, label, r, active ? Tx : Tx2);
    }

    private void UpdateHoverTooltip(TargetSnapshot target)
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
        var key = new TipKey(e.SpellId, e.MultiClassIdx, e.DomainLevel, e.Meta, e.UsesLeft, hit.Relevance, hit.Excluded);
        if (!_hasTipKey || key != _lastTipKey)
        {
            _lastTipKey = key;
            _hasTipKey = true;
            _tipKeyObj = new object();
            _tipText = BuildTooltipText(e, hit.Relevance, hit.Excluded, target);
        }
        _tip.Hover(_tipKeyObj, _tipText, hit.Box.X0, hit.Box.Y0, hit.Box.Y1);
    }

    private static string BuildTooltipText(ReadySpellEntry e, byte rel, bool excluded, TargetSnapshot target)
    {
        var sb = new StringBuilder(256);
        sb.Append(e.Info.Name);
        string meta = MetaMagicDef.ShortTag(e.Meta);
        if (meta.Length > 0) sb.Append(" [").Append(meta).Append(']');
        sb.Append(" (Lv ").Append(e.SpellLevel).Append(", ").Append(MetaMagicDef.SchoolShort(e.Info.School)).Append(')');

        sb.Append(" | Uses: ").Append(e.UsesLeft);
        if (excluded) sb.Append(" [Excluded]");

        string relStr = rel switch
        {
            SpellRelevance.Recommended => "Recommended",
            SpellRelevance.Incompatible => "Incompatible",
            _ => "Allowed",
        };
        sb.Append(" | Target (").Append(target.KindLabel).Append("): ").Append(relStr);
        sb.Append(" | LMB: Cast, Shift+RMB: Self, RMB: ").Append(excluded ? "Include" : "Exclude");

        if (!string.IsNullOrWhiteSpace(e.Info.Desc))
        {
            string desc = e.Info.Desc.Replace('\r', ' ').Replace('\n', ' ').Trim();
            if (desc.Length > 220) desc = desc[..220] + "...";
            sb.Append(" — ").Append(desc);
        }

        return sb.ToString();
    }

    private void HandlePillClick(int idx)
    {
        switch (idx)
        {
            case 0:
            {
                string next = SpellbookKnobs.QuickcastContext.V switch
                {
                    SpellbookKnobs.ContextOff => SpellbookKnobs.ContextDim,
                    SpellbookKnobs.ContextDim => SpellbookKnobs.ContextHide,
                    _ => SpellbookKnobs.ContextOff,
                };
                SpellbookKnobs.QuickcastContext.Set(next);
                break;
            }
            case 1:
                SpellbookKnobs.QuickcastReadyOnly.Set(!SpellbookKnobs.QuickcastReadyOnly.V);
                break;
            case 2:
                SpellbookKnobs.QuickcastCompact.Set(!SpellbookKnobs.QuickcastCompact.V);
                break;
            case 3:
                _showExcluded = !_showExcluded;
                break;
        }
        _scroll = 0f;
    }

    private void SetSearch(string s)
    {
        _search = s;
        _searchUtf8 = s.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(s);
        _scroll = 0f;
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
        float titleH = 26f * s;
        float closeSz = 18f * s;
        float searchH = 22f * s;
        float pillH = 20f * s;

        _titleRect = new Rect(X + 1f, Y + 1f, X + W - 1f, Y + 1f + titleH);
        _closeRect = new Rect(X + W - pad - closeSz, Y + 1f + (titleH - closeSz) * 0.5f,
                              X + W - pad, Y + 1f + (titleH + closeSz) * 0.5f);

        float sy0 = _titleRect.Y1 + 5f * s;
        _searchRect = new Rect(X + pad, sy0, X + W - pad, sy0 + searchH);
        _searchClearRect = new Rect(_searchRect.X1 - 18f * s, _searchRect.Y0, _searchRect.X1, _searchRect.Y1);

        float py0 = _searchRect.Y1 + 4f * s;
        float gap = 4f * s;
        float pillW = (W - pad * 2f - gap * 3f) * 0.25f;
        for (int i = 0; i < 4; i++)
        {
            float px0 = X + pad + i * (pillW + gap);
            _pillRects[i] = new Rect(px0, py0, px0 + pillW, py0 + pillH);
        }

        float by0 = py0 + pillH + 5f * s;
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
