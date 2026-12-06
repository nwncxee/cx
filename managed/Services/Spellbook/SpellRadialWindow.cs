using System;
using System.Collections.Generic;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Spellbook;

/// <summary>Configurable 8-wedge, 8-page Spell Radial popup menu with fixed-position stability,
/// contextual target awareness, 1-8 / Numpad 1-8 instant casting, and in-place wedge assignment.</summary>
internal sealed class SpellRadialWindow
{
    private const int PageCount = SpellbookStore.MaxRadialPages;
    private const int WedgeCount = SpellbookStore.RadialWedges;

    private const int MouseLeft = 1;
    private const int MouseRight = 3;
    private const int SdlkTab = 9;
    private const int SdlkEscape = 27;
    private const int SdlkE = 'e';
    private const int SdlkQ = 'q';

    private static readonly string[] KeyCaps = { "1", "2", "3", "4", "5", "6", "7", "8" };

    private readonly record struct Rect(float X0, float Y0, float X1, float Y1)
    {
        public float W => X1 - X0;
        public float H => Y1 - Y0;
        public bool Contains(float px, float py) => px >= X0 && px <= X1 && py >= Y0 && py <= Y1;
    }

    private struct WedgeSlot
    {
        public bool Assigned;
        public uint SpellId;
        public byte ClassIdx;
        public byte DomainLevel;
        public byte Meta;
        public byte IsSla;
    }

    private readonly record struct PickerHit(Rect Box, ReadySpellEntry Entry);
    private readonly record struct TipKey(int Wedge, uint SpellId, byte ClassIdx, byte DomainLevel, byte Meta, byte Uses, byte Rel);

    public bool Open { get; set; }
    public string ActiveProfile { get; set; } = "default";
    public byte ActivePage { get; set; }

    public Action<uint, byte, byte, byte, bool>? OnCast;
    public Action<string>? OnFeedback;

    private readonly WedgeSlot[,] _slots = new WedgeSlot[PageCount, WedgeCount];
    private readonly string[] _pageNames = (string[])SpellbookStore.DefaultPageNames.Clone();

    private string _charKey = "default";
    private bool _profileLoaded;

    private int _vw = 1280, _vh = 720;
    private float _scale = 1f;
    private float _cx = 640f, _cy = 360f;
    private float _outerR = 135f, _innerR = 46f;

    private float _mouseX = -1f, _mouseY = -1f;
    private int _hoverWedge = -2;
    private bool _editMode;

    private readonly Rect[] _wedgeRects = new Rect[WedgeCount];
    private Rect _hubRect;
    private Rect _editPillRect;
    private readonly Rect[] _pagePillRects = new Rect[PageCount];
    private Rect _profilePillRect;
    private Rect _stripRect;

    private bool _pickerOpen;
    private int _pickerWedge = -1;
    private Rect _pickerRect, _pickerCloseRect, _pickerClearRect, _pickerAutoRect, _pickerBodyRect;
    private float _pickerScroll, _pickerMaxScroll;
    private readonly List<PickerHit> _pickerHits = new(64);

    private SpellbookSnapshot? _lastSnap;

    private readonly Tooltip _tip = new();
    private TipKey _lastTipKey;
    private bool _hasTipKey;
    private object _tipKeyObj = new();
    private string _tipText = "";

    public void OpenAt(float cx, float cy, int vw, int vh, string charKey)
    {
        _vw = Math.Max(1, vw);
        _vh = Math.Max(1, vh);
        _scale = MathF.Max(0.5f, Metrics.Scale * SpellbookKnobs.Size.V);
        _outerR = SpellbookKnobs.RadialRadius.V * _scale;
        _innerR = _outerR * 0.34f;

        float marginX = _outerR + 54f * _scale;
        float marginTop = _outerR + 38f * _scale;
        float marginBot = _outerR + 82f * _scale;

        _cx = marginX * 2f < _vw ? Math.Clamp(cx, marginX, _vw - marginX) : _vw * 0.5f;
        _cy = marginTop + marginBot < _vh ? Math.Clamp(cy, marginTop, _vh - marginBot) : _vh * 0.45f;

        _charKey = string.IsNullOrWhiteSpace(charKey) ? "default" : charKey;
        LoadProfile(_charKey, ActiveProfile);

        _pickerOpen = false;
        _pickerWedge = -1;
        _pickerScroll = 0f;
        _hoverWedge = -2;
        _tip.Cut();
        Open = true;
    }

    public void Close()
    {
        Open = false;
        _pickerOpen = false;
        _pickerWedge = -1;
        _editMode = false;
        _hoverWedge = -2;
        _tip.Cut();
    }

    public void AddSpellToCurrentPage(string charKey, uint spellId, byte classIdx, byte domainLevel, byte meta)
    {
        string safeChar = string.IsNullOrWhiteSpace(charKey) ? "default" : charKey;
        if (!_profileLoaded || !string.Equals(_charKey, safeChar, StringComparison.Ordinal))
        {
            _charKey = safeChar;
            LoadProfile(_charKey, ActiveProfile);
        }

        int page = ActivePage % PageCount;
        int targetWedge = 0;
        for (int w = 0; w < WedgeCount; w++)
        {
            if (!_slots[page, w].Assigned)
            {
                targetWedge = w;
                break;
            }
        }

        _slots[page, targetWedge] = new WedgeSlot
        {
            Assigned = true,
            SpellId = spellId,
            ClassIdx = classIdx,
            DomainLevel = domainLevel,
            Meta = meta,
            IsSla = 0,
        };
        SaveProfile();
        OnFeedback?.Invoke($"Assigned spell to Radial page {page + 1} ({_pageNames[page]}), slot {targetWedge + 1}.");
    }

    public bool Contains(float px, float py) => Open;

    public bool MouseButton(bool down, int button, float x, float y)
    {
        if (!Open) return false;
        _mouseX = x;
        _mouseY = y;

        if (!down) return true;

        // 1. Inline Wedge Picker captures clicks while open
        if (_pickerOpen)
        {
            if (_pickerRect.Contains(x, y))
            {
                if (button == MouseLeft && _pickerCloseRect.Contains(x, y))
                {
                    ClosePicker();
                    return true;
                }
                if (button == MouseLeft && _pickerClearRect.Contains(x, y))
                {
                    if (_pickerWedge >= 0 && _pickerWedge < WedgeCount)
                    {
                        _slots[ActivePage % PageCount, _pickerWedge] = default;
                        SaveProfile();
                        OnFeedback?.Invoke($"Cleared radial slot {_pickerWedge + 1}.");
                    }
                    ClosePicker();
                    return true;
                }
                if (button == MouseLeft && _pickerAutoRect.Contains(x, y))
                {
                    AutoFillCurrentPage();
                    ClosePicker();
                    return true;
                }
                if (button == MouseLeft && _pickerBodyRect.Contains(x, y))
                {
                    for (int i = 0; i < _pickerHits.Count; i++)
                    {
                        if (_pickerHits[i].Box.Contains(x, y))
                        {
                            AssignPickerSpell(_pickerHits[i].Entry);
                            ClosePicker();
                            return true;
                        }
                    }
                }
                return true;
            }

            ClosePicker();
            return true;
        }

        // 2. Bottom page & profile strip
        if (_stripRect.Contains(x, y))
        {
            if (button == MouseLeft)
            {
                for (int i = 0; i < PageCount; i++)
                {
                    if (_pagePillRects[i].Contains(x, y))
                    {
                        ActivePage = (byte)i;
                        return true;
                    }
                }
                if (_profilePillRect.Contains(x, y))
                {
                    CycleProfile();
                    return true;
                }
            }
            return true;
        }

        // 3. Edit toggle inside center hub
        if (_editPillRect.Contains(x, y))
        {
            if (button == MouseLeft || button == MouseRight)
                _editMode = !_editMode;
            return true;
        }

        // 4. Radial hub & wedges
        int hit = HitTestRadial(x, y);
        if (hit == -1)
        {
            if (button == MouseLeft)
                ActivePage = RustHost.SpellRadialCyclePage(ActivePage, PageCount, 1);
            else if (button == MouseRight)
                _editMode = !_editMode;
            return true;
        }

        if (hit >= 0 && hit < WedgeCount)
        {
            WedgeSlot slot = _slots[ActivePage % PageCount, hit];
            if (button == MouseRight || _editMode || !slot.Assigned)
            {
                OpenPicker(hit);
                return true;
            }

            if (button == MouseLeft)
            {
                OnCast?.Invoke(slot.SpellId, slot.ClassIdx, slot.DomainLevel, slot.Meta, false);
                Close();
                return true;
            }
            return true;
        }

        // 5. Click outside radial closes it
        Close();
        return true;
    }

    public bool MouseMove(float x, float y)
    {
        if (!Open) return false;
        _mouseX = x;
        _mouseY = y;
        _hoverWedge = _pickerOpen && _pickerRect.Contains(x, y) ? -2 : HitTestRadial(x, y);
        return true;
    }

    public bool MouseWheel(float dy)
    {
        if (!Open) return false;
        if (dy == 0f) return true;

        if (_pickerOpen)
        {
            if (_pickerMaxScroll > 0f)
                _pickerScroll = Math.Clamp(_pickerScroll - dy * 28f * _scale, 0f, _pickerMaxScroll);
            return true;
        }

        int delta = dy > 0f ? -1 : 1;
        ActivePage = RustHost.SpellRadialCyclePage(ActivePage, PageCount, delta);
        return true;
    }

    public bool Key(int sdlKey, int sdlMods)
    {
        if (!Open) return false;

        if (sdlKey == SdlkEscape)
        {
            if (_pickerOpen) ClosePicker();
            else Close();
            return true;
        }

        int wedgeIdx = RustHost.SpellRadialKeyToWedge(sdlKey, WedgeCount);
        if (wedgeIdx >= 0 && wedgeIdx < WedgeCount)
        {
            WedgeSlot slot = _slots[ActivePage % PageCount, wedgeIdx];
            if (slot.Assigned)
            {
                bool forceSelf = (sdlMods & SdlKeymod.Shift) != 0;
                OnCast?.Invoke(slot.SpellId, slot.ClassIdx, slot.DomainLevel, slot.Meta, forceSelf);
                Close();
            }
            else
            {
                OnFeedback?.Invoke($"Radial slot {wedgeIdx + 1} is empty (right-click to assign).");
            }
            return true;
        }

        if (sdlKey == SdlkQ)
        {
            ActivePage = RustHost.SpellRadialCyclePage(ActivePage, PageCount, -1);
            return true;
        }
        if (sdlKey == SdlkE)
        {
            ActivePage = RustHost.SpellRadialCyclePage(ActivePage, PageCount, 1);
            return true;
        }
        if (sdlKey == SdlkTab)
        {
            int dir = (sdlMods & SdlKeymod.Shift) != 0 ? -1 : 1;
            ActivePage = RustHost.SpellRadialCyclePage(ActivePage, PageCount, dir);
            return true;
        }

        return false;
    }

    public void Draw(SpellbookSnapshot snap, VertexBatch bg, VertexBatch fg,
                     GlyphAtlas text, GlyphAtlas small, List<SpellIconQuad> icons)
    {
        _lastSnap = snap;
        if (!Open)
        {
            _tip.Leave();
            return;
        }

        _scale = MathF.Max(0.5f, Metrics.Scale * SpellbookKnobs.Size.V);
        _outerR = SpellbookKnobs.RadialRadius.V * _scale;
        _innerR = _outerR * 0.34f;

        float s = _scale;
        int page = ActivePage % PageCount;

        // Soft translucent backing behind the ring
        float bgR = _outerR + 36f * s;
        Fill(bg, _cx - bgR, _cy - bgR, _cx + bgR, _cy + bgR, PanelBg, 0.55f);
        Outline(bg, _cx - bgR, _cy - bgR, _cx + bgR, _cy + bgR, ColBorder, 0.65f);

        // 8 fixed wedges arranged clockwise from North
        float tileW = MathF.Max(78f * s, _outerR * 0.58f);
        float tileH = MathF.Max(46f * s, _outerR * 0.35f);
        float ringR = _outerR * 0.72f;
        string radialCtx = SpellbookKnobs.RadialContext.V;

        bool tipUpdated = false;

        for (int i = 0; i < WedgeCount; i++)
        {
            var (wx, wy) = RustHost.SpellRadialWedgeCenter((byte)i, WedgeCount, ringR);
            float x0 = _cx + wx - tileW * 0.5f;
            float y0 = _cy + wy - tileH * 0.5f;
            float x1 = x0 + tileW;
            float y1 = y0 + tileH;
            var rect = new Rect(x0, y0, x1, y1);
            _wedgeRects[i] = rect;

            WedgeSlot slot = _slots[page, i];
            bool hovered = !_pickerOpen && _hoverWedge == i;
            bool editingThis = _pickerOpen && _pickerWedge == i;

            if (!slot.Assigned)
            {
                Fill(bg, x0, y0, x1, y1, hovered || editingThis ? Hi : SubBg, 0.62f);
                Outline(bg, x0, y0, x1, y1, editingThis ? Accent : _editMode ? Warn : Border, 0.75f);
                DrawKeyCap(bg, fg, small, x0, y0, KeyCaps[i], 0.75f);
                DrawCentered(fg, small, _editMode ? "+ Assign" : "Empty", rect, Tx3, 0.75f);
                continue;
            }

            byte uses = snap.UsesLeftFor(slot.SpellId, slot.ClassIdx, slot.DomainLevel, slot.Meta);
            SpellInfo? info = FindSpellInfo(snap, slot.SpellId);
            byte rel = SpellRelevance.Allowed;
            if (info != null && radialCtx != SpellbookKnobs.ContextOff)
                RustHost.SpellClassifyTarget(snap.Target.Kind, info.TargetType, info.Hostile, out rel, out _);

            bool dimCtx = radialCtx == SpellbookKnobs.ContextDim && rel == SpellRelevance.Incompatible;
            bool hiCtx = radialCtx == SpellbookKnobs.ContextHighlight && rel == SpellRelevance.Recommended;
            bool spent = uses == 0;
            bool dimmed = spent || dimCtx;
            float alpha = dimmed ? 0.42f : 1f;

            ChromeCol fillCol = editingThis ? Selected : hovered ? Hi : ListBg;
            Fill(bg, x0, y0, x1, y1, fillCol, dimmed ? 0.72f : 0.96f);

            if (editingThis || hiCtx)
            {
                Outline(bg, x0 - 1f, y0 - 1f, x1 + 1f, y1 + 1f, Accent);
                Outline(bg, x0, y0, x1, y1, Accent);
            }
            else if (_editMode && hovered)
            {
                Outline(bg, x0, y0, x1, y1, Warn);
            }
            else
            {
                Outline(bg, x0, y0, x1, y1, hovered ? Tx2 : Border);
            }

            // Keycap badge in top-left
            DrawKeyCap(bg, fg, small, x0, y0, KeyCaps[i], alpha);

            // Spell icon
            float iconSz = MathF.Min(22f * s, tileH - 12f * s);
            float ix = x0 + 16f * s;
            float iy = y0 + 4f * s;
            if (info != null && !string.IsNullOrEmpty(info.Icon))
                icons.Add(new SpellIconQuad(info.Icon, ix, iy, iconSz, iconSz, alpha));
            else
                Fill(bg, ix, iy, ix + iconSz, iy + iconSz, Frame, alpha);

            // Uses badge in top-right
            string usesStr = uses.ToString();
            float uw = UiText.Measure(small, usesStr) + 6f * s;
            float uh = small.LineHeight + 1f * s;
            float ux0 = x1 - uw - 2f * s;
            float uy0 = y0 + 2f * s;
            Fill(bg, ux0, uy0, x1 - 2f * s, uy0 + uh, PanelBg, 0.85f);
            ChromeCol usesCol = spent ? Tx3 : hiCtx ? Accent : Tx;
            UiText.Draw(fg, small, usesStr, ux0 + 3f * s, uy0 + small.Ascent, usesCol, x1 - 2f * s, alpha);

            // Metamagic tag right of icon (below uses badge if needed)
            string metaTag = MetaMagicDef.ShortTag(slot.Meta);
            if (metaTag.Length > 0)
            {
                float mx = ix + iconSz + 3f * s;
                float my = y0 + uh + 2f * s;
                UiText.Draw(fg, small, metaTag, mx, my + small.Ascent * 0.8f, Accent2, x1 - 3f * s, alpha);
            }

            // Truncated spell name along bottom of wedge tile
            string name = info != null && info.Name.Length > 0 ? info.Name : $"Spell #{slot.SpellId}";
            float nameY = y1 - 3f * s - (small.LineHeight - small.Ascent);
            UiText.Draw(fg, small, name, x0 + 4f * s, nameY, dimmed ? Tx3 : Tx, x1 - 4f * s, alpha);

            if (hovered)
            {
                UpdateWedgeTooltip(i, slot, info, uses, rel, snap.Target, rect);
                tipUpdated = true;
            }
        }

        if (!tipUpdated)
            _tip.Leave();

        // Center hub
        DrawCenterHub(snap.Target, page, bg, fg, text, small);

        // Bottom page & profile strip
        DrawBottomStrip(page, bg, fg, small);

        // Inline wedge picker popup
        if (_pickerOpen)
            DrawPicker(snap, bg, fg, text, small, icons);
    }

    public void DrawTooltip(VertexBatch batch, GlyphAtlas small, int vw, int vh)
    {
        if (!Open || _pickerOpen) return;
        _tip.Draw(batch, small, small.Ascent, C(PanelBg), Tx, vw, vh);
    }

    private void DrawCenterHub(TargetSnapshot target, int page, VertexBatch bg, VertexBatch fg,
                               GlyphAtlas text, GlyphAtlas small)
    {
        float s = _scale;
        float hubW = MathF.Max(88f * s, _innerR * 1.85f);
        float hubH = MathF.Max(74f * s, _innerR * 1.65f);
        _hubRect = new Rect(_cx - hubW * 0.5f, _cy - hubH * 0.5f, _cx + hubW * 0.5f, _cy + hubH * 0.5f);

        bool hubHover = !_pickerOpen && _hoverWedge == -1;
        Fill(bg, _hubRect.X0, _hubRect.Y0, _hubRect.X1, _hubRect.Y1, hubHover ? Hi : HeaderBg, 0.96f);
        Outline(bg, _hubRect.X0, _hubRect.Y0, _hubRect.X1, _hubRect.Y1, _editMode ? Warn : Accent);

        float rowH = hubH * 0.25f;
        var nameRect = new Rect(_hubRect.X0 + 3f * s, _hubRect.Y0 + 2f * s, _hubRect.X1 - 3f * s, _hubRect.Y0 + rowH + 2f * s);
        DrawCentered(fg, text, _pageNames[page], nameRect, Tx);

        var idxRect = new Rect(_hubRect.X0 + 3f * s, nameRect.Y1, _hubRect.X1 - 3f * s, nameRect.Y1 + rowH * 0.85f);
        DrawCentered(fg, small, $"{page + 1}/{PageCount}", idxRect, Tx2);

        ChromeCol tgtCol = target.Kind switch
        {
            SpellTargetKind.Hostile => Warn,
            SpellTargetKind.Friend or SpellTargetKind.Self => Ok,
            SpellTargetKind.None => Tx3,
            _ => Tx2,
        };
        var tgtRect = new Rect(_hubRect.X0 + 3f * s, idxRect.Y1, _hubRect.X1 - 3f * s, idxRect.Y1 + rowH * 0.85f);
        DrawCentered(fg, small, target.KindLabel, tgtRect, tgtCol);

        float editW = MathF.Min(hubW - 12f * s, 54f * s);
        float editH = MathF.Max(15f * s, rowH * 0.82f);
        _editPillRect = new Rect(_cx - editW * 0.5f, _hubRect.Y1 - editH - 3f * s, _cx + editW * 0.5f, _hubRect.Y1 - 3f * s);
        bool editHover = !_pickerOpen && _editPillRect.Contains(_mouseX, _mouseY);
        Fill(bg, _editPillRect.X0, _editPillRect.Y0, _editPillRect.X1, _editPillRect.Y1, _editMode ? Selected : editHover ? Hi : SubBg);
        Outline(bg, _editPillRect.X0, _editPillRect.Y0, _editPillRect.X1, _editPillRect.Y1, _editMode ? Warn : Border);
        DrawCentered(fg, small, _editMode ? "Editing" : "Edit", _editPillRect, _editMode ? Warn : Tx2);
    }

    private void DrawBottomStrip(int page, VertexBatch bg, VertexBatch fg, GlyphAtlas small)
    {
        float s = _scale;
        float pillH = 20f * s;
        float gap = 3f * s;
        float pillW = MathF.Min(64f * s, MathF.Max(34f * s, (_vw - 32f * s) / PageCount - gap));
        float row1W = PageCount * pillW + (PageCount - 1) * gap;
        float stripPad = 5f * s;
        float totalW = row1W + stripPad * 2f;
        float totalH = pillH * 2f + gap + stripPad * 2f;

        float sx0 = Math.Clamp(_cx - totalW * 0.5f, 4f * s, MathF.Max(4f * s, _vw - totalW - 4f * s));
        float sy0 = MathF.Min(_cy + _outerR + 24f * s, MathF.Max(4f * s, _vh - totalH - 6f * s));
        _stripRect = new Rect(sx0, sy0, sx0 + totalW, sy0 + totalH);

        Fill(bg, _stripRect.X0, _stripRect.Y0, _stripRect.X1, _stripRect.Y1, PanelBg, 0.92f);
        Outline(bg, _stripRect.X0, _stripRect.Y0, _stripRect.X1, _stripRect.Y1, Border);

        // Row 1: 8 page pills
        float py0 = sy0 + stripPad;
        for (int i = 0; i < PageCount; i++)
        {
            float px0 = sx0 + stripPad + i * (pillW + gap);
            var pr = new Rect(px0, py0, px0 + pillW, py0 + pillH);
            _pagePillRects[i] = pr;

            bool active = i == page;
            bool hover = !_pickerOpen && pr.Contains(_mouseX, _mouseY);
            Fill(bg, pr.X0, pr.Y0, pr.X1, pr.Y1, active ? Selected : hover ? Hi : SubBg);
            Outline(bg, pr.X0, pr.Y0, pr.X1, pr.Y1, active ? Accent : Border);

            string pLabel = $"{i + 1}:{_pageNames[i]}";
            UiText.Draw(fg, small, pLabel, pr.X0 + 3f * s, BaselineIn(pr, small), active ? Tx : Tx2, pr.X1 - 3f * s);
        }

        // Row 2: Profile switcher pill + quick hint
        float row2Y0 = py0 + pillH + gap;
        string profLabel = $"Profile: {ActiveProfile}";
        float profW = MathF.Min(totalW * 0.45f, MathF.Max(92f * s, UiText.Measure(small, profLabel) + 12f * s));
        _profilePillRect = new Rect(sx0 + stripPad, row2Y0, sx0 + stripPad + profW, row2Y0 + pillH);
        bool profHover = !_pickerOpen && _profilePillRect.Contains(_mouseX, _mouseY);
        Fill(bg, _profilePillRect.X0, _profilePillRect.Y0, _profilePillRect.X1, _profilePillRect.Y1, profHover ? Hi : SubBg);
        Outline(bg, _profilePillRect.X0, _profilePillRect.Y0, _profilePillRect.X1, _profilePillRect.Y1, profHover ? Accent : Border);
        DrawCentered(fg, small, profLabel, _profilePillRect, Tx);

        float hintX = _profilePillRect.X1 + 8f * s;
        float hintMax = _stripRect.X1 - stripPad;
        if (hintMax - hintX > 40f * s)
        {
            UiText.Draw(fg, small, "1-8: Cast | Wheel/Q/E: Page | RMB: Edit",
                hintX, BaselineIn(_profilePillRect, small), Tx3, hintMax);
        }
    }

    private void DrawPicker(SpellbookSnapshot snap, VertexBatch bg, VertexBatch fg,
                            GlyphAtlas text, GlyphAtlas small, List<SpellIconQuad> icons)
    {
        float s = _scale;
        float pw = MathF.Min(240f * s, MathF.Max(180f, _vw - 16f));
        float ph = MathF.Min(300f * s, MathF.Max(180f, _vh - 24f));

        float px0 = _cx + _outerR + 44f * s;
        if (px0 + pw > _vw - 6f * s)
            px0 = _cx - _outerR - 44f * s - pw;
        px0 = Math.Clamp(px0, 6f * s, MathF.Max(6f * s, _vw - pw - 6f * s));
        float py0 = Math.Clamp(_cy - ph * 0.5f, 6f * s, MathF.Max(6f * s, _vh - ph - 6f * s));

        _pickerRect = new Rect(px0, py0, px0 + pw, py0 + ph);
        Fill(bg, _pickerRect.X0, _pickerRect.Y0, _pickerRect.X1, _pickerRect.Y1, PanelBg);
        Outline(bg, _pickerRect.X0, _pickerRect.Y0, _pickerRect.X1, _pickerRect.Y1, Accent);

        float pad = 6f * s;
        float headerH = 24f * s;
        var headerRect = new Rect(px0 + 1f, py0 + 1f, px0 + pw - 1f, py0 + 1f + headerH);
        Fill(bg, headerRect.X0, headerRect.Y0, headerRect.X1, headerRect.Y1, HeaderBg);

        float closeSz = 16f * s;
        _pickerCloseRect = new Rect(px0 + pw - pad - closeSz, py0 + 1f + (headerH - closeSz) * 0.5f,
                                    px0 + pw - pad, py0 + 1f + (headerH + closeSz) * 0.5f);
        UiText.Draw(fg, text, $"Assign Slot {_pickerWedge + 1}", px0 + pad, BaselineIn(headerRect, text), Tx, _pickerCloseRect.X0 - 4f * s);
        bool hoverClose = _pickerCloseRect.Contains(_mouseX, _mouseY);
        if (hoverClose) Fill(bg, _pickerCloseRect.X0, _pickerCloseRect.Y0, _pickerCloseRect.X1, _pickerCloseRect.Y1, Hi);
        Outline(bg, _pickerCloseRect.X0, _pickerCloseRect.Y0, _pickerCloseRect.X1, _pickerCloseRect.Y1, Border);
        DrawCentered(fg, small, "X", _pickerCloseRect, hoverClose ? Tx : Tx2);

        // Action bar: [Clear Wedge] [Auto-Fill Page]
        float actY0 = headerRect.Y1 + 4f * s;
        float actH = 20f * s;
        float gap = 4f * s;
        float halfW = (pw - pad * 2f - gap) * 0.5f;
        _pickerClearRect = new Rect(px0 + pad, actY0, px0 + pad + halfW, actY0 + actH);
        _pickerAutoRect = new Rect(_pickerClearRect.X1 + gap, actY0, px0 + pw - pad, actY0 + actH);

        bool hoverClear = _pickerClearRect.Contains(_mouseX, _mouseY);
        Fill(bg, _pickerClearRect.X0, _pickerClearRect.Y0, _pickerClearRect.X1, _pickerClearRect.Y1, hoverClear ? Hi : SubBg);
        Outline(bg, _pickerClearRect.X0, _pickerClearRect.Y0, _pickerClearRect.X1, _pickerClearRect.Y1, hoverClear ? Warn : Border);
        DrawCentered(fg, small, "Clear Wedge", _pickerClearRect, hoverClear ? Warn : Tx2);

        bool hoverAuto = _pickerAutoRect.Contains(_mouseX, _mouseY);
        Fill(bg, _pickerAutoRect.X0, _pickerAutoRect.Y0, _pickerAutoRect.X1, _pickerAutoRect.Y1, hoverAuto ? Hi : SubBg);
        Outline(bg, _pickerAutoRect.X0, _pickerAutoRect.Y0, _pickerAutoRect.X1, _pickerAutoRect.Y1, hoverAuto ? Accent : Border);
        DrawCentered(fg, small, "Auto-Fill Page", _pickerAutoRect, hoverAuto ? Tx : Tx2);

        // Scrollable spell list
        float bodyY0 = actY0 + actH + 5f * s;
        _pickerBodyRect = new Rect(px0 + pad, bodyY0, px0 + pw - pad, py0 + ph - pad);
        Fill(bg, _pickerBodyRect.X0, _pickerBodyRect.Y0, _pickerBodyRect.X1, _pickerBodyRect.Y1, ListBg);
        Outline(bg, _pickerBodyRect.X0, _pickerBodyRect.Y0, _pickerBodyRect.X1, _pickerBodyRect.Y1, ColBorder);

        _pickerHits.Clear();
        if (snap.ReadySpells.Count == 0)
        {
            _pickerMaxScroll = 0f;
            _pickerScroll = 0f;
            DrawCentered(fg, small, "No spells available", _pickerBodyRect, Tx3);
            return;
        }

        float innerPad = 3f * s;
        float sbW = 4f * s;
        float rowX0 = _pickerBodyRect.X0 + innerPad;
        float rowX1 = _pickerBodyRect.X1 - innerPad - sbW - 2f * s;
        float rowH = 22f * s;
        float iconSz = 16f * s;
        bool mouseInBody = _pickerBodyRect.Contains(_mouseX, _mouseY);

        bg.ClipX(_pickerBodyRect.X0 + 1f, _pickerBodyRect.X1 - 1f);
        bg.ClipY(_pickerBodyRect.Y0 + 1f, _pickerBodyRect.Y1 - 1f);
        fg.ClipX(_pickerBodyRect.X0 + 1f, _pickerBodyRect.X1 - 1f);
        fg.ClipY(_pickerBodyRect.Y0 + 1f, _pickerBodyRect.Y1 - 1f);

        float curY = _pickerBodyRect.Y0 + innerPad - _pickerScroll;
        float startY = curY;

        for (int i = 0; i < snap.ReadySpells.Count; i++)
        {
            ReadySpellEntry e = snap.ReadySpells[i];
            float y0 = curY;
            float y1 = curY + rowH;
            curY = y1 + 2f * s;

            if (y1 <= _pickerBodyRect.Y0 || y0 >= _pickerBodyRect.Y1) continue;

            var rowRect = new Rect(rowX0, y0, rowX1, y1);
            _pickerHits.Add(new PickerHit(rowRect, e));

            bool hovered = mouseInBody && rowRect.Contains(_mouseX, _mouseY);
            Fill(bg, rowX0, y0, rowX1, y1, hovered ? Hi : SubBg);
            if (hovered) Outline(bg, rowX0, y0, rowX1, y1, Accent);

            float ix = rowX0 + 3f * s;
            float iy = y0 + (rowH - iconSz) * 0.5f;
            if (!string.IsNullOrEmpty(e.Info.Icon))
            {
                icons.Add(new SpellIconQuad(
                    e.Info.Icon, ix, iy, iconSz, iconSz, 1f,
                    Clipped: true, ClipX0: _pickerBodyRect.X0 + 1f, ClipY0: _pickerBodyRect.Y0 + 1f,
                    ClipX1: _pickerBodyRect.X1 - 1f, ClipY1: _pickerBodyRect.Y1 - 1f));
            }

            float baseY = BaselineIn(rowRect, small);
            string rightTag = $"L{e.SpellLevel} x{e.UsesLeft}";
            float rw = UiText.Measure(small, rightTag);
            float rx = rowX1 - rw - 4f * s;
            UiText.Draw(fg, small, rightTag, rx, baseY, e.UsesLeft == 0 ? Tx3 : Tx2, rowX1 - 2f * s);

            float nameClip = rx - 4f * s;
            string meta = MetaMagicDef.ShortTag(e.Meta);
            if (meta.Length > 0)
            {
                float mw = UiText.Measure(small, meta) + 3f * s;
                float mx = nameClip - mw;
                if (mx > ix + iconSz + 20f * s)
                {
                    UiText.Draw(fg, small, meta, mx, baseY, Accent2, nameClip);
                    nameClip = mx - 2f * s;
                }
            }

            UiText.Draw(fg, small, e.Info.Name, ix + iconSz + 4f * s, baseY, Tx, nameClip);
        }

        bg.ClearClip();
        fg.ClearClip();

        float contentH = (curY - startY) + innerPad;
        float viewH = _pickerBodyRect.H;
        _pickerMaxScroll = MathF.Max(0f, contentH - viewH);
        if (_pickerScroll > _pickerMaxScroll) _pickerScroll = _pickerMaxScroll;

        if (_pickerMaxScroll > 0f)
        {
            float sbX0 = _pickerBodyRect.X1 - sbW - 2f * s;
            float sbX1 = _pickerBodyRect.X1 - 2f * s;
            float sbY0 = _pickerBodyRect.Y0 + 2f * s;
            float sbY1 = _pickerBodyRect.Y1 - 2f * s;
            float trackH = MathF.Max(1f, sbY1 - sbY0);
            Fill(bg, sbX0, sbY0, sbX1, sbY1, Track);
            float thumbH = MathF.Max(16f * s, trackH * (viewH / contentH));
            float thumbY = sbY0 + (trackH - thumbH) * (_pickerScroll / _pickerMaxScroll);
            Fill(bg, sbX0, thumbY, sbX1, thumbY + thumbH, Grip);
        }
    }

    private void DrawKeyCap(VertexBatch bg, VertexBatch fg, GlyphAtlas small, float x0, float y0, string cap, float alpha)
    {
        float s = _scale;
        float kw = 13f * s;
        float kh = 14f * s;
        var kr = new Rect(x0 + 1f, y0 + 1f, x0 + 1f + kw, y0 + 1f + kh);
        Fill(bg, kr.X0, kr.Y0, kr.X1, kr.Y1, PanelBg, 0.88f * alpha);
        Outline(bg, kr.X0, kr.Y0, kr.X1, kr.Y1, BadgeFrame, alpha);
        DrawCentered(fg, small, cap, kr, Accent, alpha);
    }

    private int HitTestRadial(float x, float y)
    {
        int hit = RustHost.SpellRadialHit(x - _cx, y - _cy, _innerR, _outerR, WedgeCount);
        if (hit != -2) return hit;

        for (int i = 0; i < WedgeCount; i++)
        {
            if (_wedgeRects[i].Contains(x, y))
                return i;
        }
        return -2;
    }

    private void OpenPicker(int wedgeIdx)
    {
        _pickerOpen = true;
        _pickerWedge = wedgeIdx;
        _pickerScroll = 0f;
        _tip.Cut();
    }

    private void ClosePicker()
    {
        _pickerOpen = false;
        _pickerWedge = -1;
    }

    private void AssignPickerSpell(ReadySpellEntry e)
    {
        if (_pickerWedge < 0 || _pickerWedge >= WedgeCount) return;
        int page = ActivePage % PageCount;
        _slots[page, _pickerWedge] = new WedgeSlot
        {
            Assigned = true,
            SpellId = e.SpellId,
            ClassIdx = e.MultiClassIdx,
            DomainLevel = e.DomainLevel,
            Meta = e.Meta,
            IsSla = 0,
        };
        SaveProfile();
        OnFeedback?.Invoke($"Assigned {e.Info.Name} to slot {_pickerWedge + 1}.");
    }

    private void AutoFillCurrentPage()
    {
        if (_lastSnap == null) return;
        int page = ActivePage % PageCount;
        int added = 0;

        for (int i = 0; i < _lastSnap.ReadySpells.Count; i++)
        {
            ReadySpellEntry e = _lastSnap.ReadySpells[i];
            if (IsAssignedOnPage(page, e.SpellId, e.MultiClassIdx, e.DomainLevel, e.Meta))
                continue;

            int empty = -1;
            for (int w = 0; w < WedgeCount; w++)
            {
                if (!_slots[page, w].Assigned) { empty = w; break; }
            }
            if (empty < 0) break;

            _slots[page, empty] = new WedgeSlot
            {
                Assigned = true,
                SpellId = e.SpellId,
                ClassIdx = e.MultiClassIdx,
                DomainLevel = e.DomainLevel,
                Meta = e.Meta,
                IsSla = 0,
            };
            added++;
        }

        if (added > 0)
        {
            SaveProfile();
            OnFeedback?.Invoke($"Auto-filled {added} slot(s) on {_pageNames[page]}.");
        }
        else
        {
            OnFeedback?.Invoke($"No empty slots to fill on {_pageNames[page]}.");
        }
    }

    private bool IsAssignedOnPage(int page, uint spellId, byte classIdx, byte domainLevel, byte meta)
    {
        for (int w = 0; w < WedgeCount; w++)
        {
            WedgeSlot s = _slots[page, w];
            if (s.Assigned && s.SpellId == spellId && s.ClassIdx == classIdx
                && s.DomainLevel == domainLevel && s.Meta == meta)
                return true;
        }
        return false;
    }

    private void CycleProfile()
    {
        List<string> profiles = SpellbookStore.ListRadialProfiles(_charKey);
        if (profiles.Count == 0) return;

        int cur = -1;
        for (int i = 0; i < profiles.Count; i++)
        {
            if (string.Equals(profiles[i], ActiveProfile, StringComparison.OrdinalIgnoreCase))
            {
                cur = i;
                break;
            }
        }
        ActiveProfile = profiles[(cur + 1) % profiles.Count];
        LoadProfile(_charKey, ActiveProfile);
        OnFeedback?.Invoke($"Radial profile: {ActiveProfile}");
    }

    private void LoadProfile(string charKey, string profile)
    {
        Array.Clear(_slots);
        Span<CxRadialSlotEntry> buf = stackalloc CxRadialSlotEntry[SpellbookStore.MaxRadialSlots];
        int count = SpellbookStore.LoadRadialProfile(charKey, profile, buf, _pageNames);
        for (int i = 0; i < count; i++)
        {
            CxRadialSlotEntry e = buf[i];
            if (e.Page < PageCount && e.Wedge < WedgeCount)
            {
                _slots[e.Page, e.Wedge] = new WedgeSlot
                {
                    Assigned = true,
                    SpellId = e.SpellId,
                    ClassIdx = e.ClassIdx,
                    DomainLevel = e.DomainLevel,
                    Meta = e.Meta,
                    IsSla = e.IsSla,
                };
            }
        }
        _profileLoaded = true;
    }

    private void SaveProfile()
    {
        Span<CxRadialSlotEntry> buf = stackalloc CxRadialSlotEntry[SpellbookStore.MaxRadialSlots];
        int count = 0;
        for (int p = 0; p < PageCount; p++)
        {
            for (int w = 0; w < WedgeCount; w++)
            {
                WedgeSlot s = _slots[p, w];
                if (!s.Assigned) continue;
                buf[count++] = new CxRadialSlotEntry
                {
                    Page = (byte)p,
                    Wedge = (byte)w,
                    ClassIdx = s.ClassIdx,
                    DomainLevel = s.DomainLevel,
                    Meta = s.Meta,
                    IsSla = s.IsSla,
                    SpellId = s.SpellId,
                };
            }
        }
        SpellbookStore.SaveRadialProfile(_charKey, ActiveProfile, buf[..count], _pageNames);
    }

    private static SpellInfo? FindSpellInfo(SpellbookSnapshot snap, uint spellId)
    {
        for (int i = 0; i < snap.ReadySpells.Count; i++)
        {
            if (snap.ReadySpells[i].SpellId == spellId)
                return snap.ReadySpells[i].Info;
        }
        return null;
    }

    private void UpdateWedgeTooltip(int wedgeIdx, WedgeSlot slot, SpellInfo? info, byte uses, byte rel,
                                    TargetSnapshot target, Rect rect)
    {
        var key = new TipKey(wedgeIdx, slot.SpellId, slot.ClassIdx, slot.DomainLevel, slot.Meta, uses, rel);
        if (!_hasTipKey || key != _lastTipKey)
        {
            _lastTipKey = key;
            _hasTipKey = true;
            _tipKeyObj = new object();
            _tipText = BuildWedgeTooltip(wedgeIdx, slot, info, uses, rel, target);
        }
        _tip.Hover(_tipKeyObj, _tipText, rect.X0, rect.Y0, rect.Y1);
    }

    private static string BuildWedgeTooltip(int wedgeIdx, WedgeSlot slot, SpellInfo? info, byte uses, byte rel, TargetSnapshot target)
    {
        var sb = new StringBuilder(256);
        sb.Append('[').Append(wedgeIdx + 1).Append("] ");
        sb.Append(info != null && info.Name.Length > 0 ? info.Name : $"Spell #{slot.SpellId}");
        string meta = MetaMagicDef.ShortTag(slot.Meta);
        if (meta.Length > 0) sb.Append(" [").Append(meta).Append(']');

        sb.Append(" | Uses: ").Append(uses);
        if (uses == 0) sb.Append(" (spent)");

        string relStr = rel switch
        {
            SpellRelevance.Recommended => "Recommended",
            SpellRelevance.Incompatible => "Incompatible",
            _ => "Allowed",
        };
        sb.Append(" | Target (").Append(target.KindLabel).Append("): ").Append(relStr);
        sb.Append(" | LMB/Key: Cast, RMB: Configure");

        if (info != null && !string.IsNullOrWhiteSpace(info.Desc))
        {
            string desc = info.Desc.Replace('\r', ' ').Replace('\n', ' ').Trim();
            if (desc.Length > 220) desc = desc[..220] + "...";
            sb.Append(" — ").Append(desc);
        }

        return sb.ToString();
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
