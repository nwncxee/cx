using System;
using System.Collections.Generic;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Spellbook;

/// <summary>Configurable 8-wedge, 8-page Spell Radial popup menu with fixed-position stability,
/// contextual target awareness, 1-8 / Numpad 1-8 instant casting, in-place wedge assignment,
/// page renaming, and multi-profile support.</summary>
internal sealed class SpellRadialWindow
{
    private const int PageCount = SpellbookStore.MaxRadialPages;
    private const int WedgeCount = SpellbookStore.RadialWedges;
    private const int MaxPageNameLen = 20;

    private const int MouseLeft = 1;
    private const int MouseRight = 3;
    private const int SdlkBackspace = 8;
    private const int SdlkTab = 9;
    private const int SdlkReturn = 13;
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

    private readonly record struct PickerKey(uint SpellId, byte ClassIdx, byte DomainLevel, byte Meta);
    private readonly record struct PickerHit(Rect Box, ReadySpellEntry Entry);
    private readonly record struct TipKey(int Wedge, uint SpellId, byte Meta, byte Uses);

    public bool Open { get; set; }
    public string ActiveProfile { get; set; } = "default";
    public byte ActivePage { get; set; }

    public Func<uint, SpellInfo?>? LookupSpell;
    public Action<uint, byte, byte, byte, bool>? OnCast;
    public Action<uint>? OnExamine;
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
    private bool _renamingPage;
    private string _renameBuf = "";

    private readonly Rect[] _wedgeRects = new Rect[WedgeCount];
    private Rect _hubRect;
    private Rect _editPillRect;
    private Rect _renamePillRect;
    private readonly Rect[] _pagePillRects = new Rect[PageCount];
    private Rect _profilePillRect;
    private Rect _newProfPillRect;
    private Rect _stripRect;

    private bool _pickerOpen;
    private int _pickerWedge = -1;
    private Rect _pickerRect, _pickerCloseRect, _pickerExamineRect, _pickerClearRect, _pickerAutoRect, _pickerBodyRect;
    private float _pickerScroll, _pickerMaxScroll;
    private readonly List<ReadySpellEntry> _pickerEntries = new(128);
    private readonly HashSet<PickerKey> _pickerSeen = new();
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
        _renamingPage = false;
        _renameBuf = "";
        _hoverWedge = -2;
        _tip.Cut();

        ComputeGeometry();
        Open = true;
    }

    public void Close()
    {
        Open = false;
        _pickerOpen = false;
        _pickerWedge = -1;
        _editMode = false;
        _renamingPage = false;
        _renameBuf = "";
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
                if (button == MouseLeft && _pickerWedge >= 0 && _pickerWedge < WedgeCount)
                {
                    WedgeSlot curSlot = _slots[ActivePage % PageCount, _pickerWedge];
                    if (curSlot.Assigned && _pickerExamineRect.Contains(x, y))
                    {
                        uint sid = curSlot.SpellId;
                        Close();
                        OnExamine?.Invoke(sid);
                        return true;
                    }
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
                        CommitRenameIfActive();
                        ActivePage = (byte)i;
                        return true;
                    }
                }
                if (_profilePillRect.Contains(x, y))
                {
                    CommitRenameIfActive();
                    CycleProfile();
                    return true;
                }
                if (_editMode && _newProfPillRect.Contains(x, y))
                {
                    CommitRenameIfActive();
                    CreateNewProfile();
                    return true;
                }
            }
            return true;
        }

        // 3. Edit & Rename buttons inside center hub
        if (_editMode && _renamePillRect.Contains(x, y))
        {
            if (button == MouseLeft)
            {
                if (_renamingPage) CommitRenameIfActive();
                else BeginRenamePage();
            }
            return true;
        }

        if (_editPillRect.Contains(x, y))
        {
            if (button == MouseLeft || button == MouseRight)
            {
                if (_editMode) CommitRenameIfActive();
                _editMode = !_editMode;
            }
            return true;
        }

        // 4. Radial hub & wedges
        int hit = HitTestRadial(x, y);
        if (hit == -1)
        {
            if (_renamingPage) return true;
            if (button == MouseLeft)
                ActivePage = RustHost.SpellRadialCyclePage(ActivePage, PageCount, 1);
            else if (button == MouseRight)
                _editMode = !_editMode;
            return true;
        }

        if (hit >= 0 && hit < WedgeCount)
        {
            CommitRenameIfActive();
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
        CommitRenameIfActive();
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

        if (_renamingPage) return true;

        int delta = dy > 0f ? -1 : 1;
        ActivePage = RustHost.SpellRadialCyclePage(ActivePage, PageCount, delta);
        return true;
    }

    public bool Key(int sdlKey, int sdlMods)
    {
        if (!Open) return false;

        if (_renamingPage)
        {
            if (sdlKey == SdlkEscape)
            {
                _renamingPage = false;
                _renameBuf = "";
                return true;
            }
            if (sdlKey == SdlkReturn)
            {
                CommitRenameIfActive();
                return true;
            }
            if (sdlKey == SdlkBackspace)
            {
                if (_renameBuf.Length > 0)
                {
                    int cut = _renameBuf.Length - 1;
                    if (cut > 0 && char.IsLowSurrogate(_renameBuf[cut]) && char.IsHighSurrogate(_renameBuf[cut - 1]))
                        cut--;
                    _renameBuf = _renameBuf[..cut];
                }
                return true;
            }
            if ((sdlMods & SdlKeymod.Ctrl) != 0 && (sdlKey == 'u' || sdlKey == 'a'))
            {
                _renameBuf = "";
                return true;
            }
            return true;
        }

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

    public void Type(string text)
    {
        if (!Open || !_renamingPage || string.IsNullOrEmpty(text)) return;

        var sb = new StringBuilder(_renameBuf, Math.Min(MaxPageNameLen, _renameBuf.Length + text.Length));
        for (int i = 0; i < text.Length && sb.Length < MaxPageNameLen; i++)
        {
            char c = text[i];
            if (c >= ' ' && c != 127 && c != '|') sb.Append(c);
        }
        _renameBuf = sb.ToString();
    }

    public void Draw(SpellbookSnapshot snap, Skin? skin, VertexBatch bg, VertexBatch fg,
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
        ComputeGeometry();

        float s = _scale;
        int page = ActivePage % PageCount;

        // Soft translucent backing behind the ring
        float bgR = _outerR + 36f * s;
        Fill(bg, _cx - bgR, _cy - bgR, _cx + bgR, _cy + bgR, PanelBg, 0.55f);
        Outline(bg, _cx - bgR, _cy - bgR, _cx + bgR, _cy + bgR, ColBorder, 0.65f);

        string radialCtx = SpellbookKnobs.RadialContext.V;
        bool tipUpdated = false;

        for (int i = 0; i < WedgeCount; i++)
        {
            Rect rect = _wedgeRects[i];
            float x0 = rect.X0, y0 = rect.Y0, x1 = rect.X1, y1 = rect.Y1;
            float tileH = rect.H;

            WedgeSlot slot = _slots[page, i];
            bool hovered = !_pickerOpen && _hoverWedge == i;
            bool editingThis = _pickerOpen && _pickerWedge == i;

            if (!slot.Assigned)
            {
                SpellChrome.DrawButton(bg, skin, x0, y0, x1, y1, active: editingThis, hot: hovered, alpha: 0.62f);
                if (editingThis)
                    Outline(bg, x0, y0, x1, y1, Accent, 0.75f);
                else if (_editMode)
                    Outline(bg, x0, y0, x1, y1, Warn, 0.75f);
                DrawKeyCap(bg, fg, small, x0, y0, KeyCaps[i], 0.75f);
                DrawCentered(fg, small, _editMode ? "+ Assign" : "Empty", rect, Tx3, 0.75f);
                continue;
            }

            byte uses = snap.UsesLeftFor(slot.SpellId, slot.ClassIdx, slot.DomainLevel, slot.Meta);
            SpellInfo? info = ResolveSpellInfo(snap, slot.SpellId);
            byte rel = SpellRelevance.Allowed;
            if (info != null && radialCtx != SpellbookKnobs.ContextOff)
                RustHost.SpellClassifyTarget(snap.Target.Kind, info.TargetType, info.Hostile, out rel, out _);

            bool dimCtx = radialCtx == SpellbookKnobs.ContextDim && rel == SpellRelevance.Incompatible;
            bool hiCtx = radialCtx == SpellbookKnobs.ContextHighlight && rel == SpellRelevance.Recommended;
            bool spent = uses == 0;
            bool dimmed = spent || dimCtx;
            float alpha = dimmed ? 0.42f : 1f;

            float wedgeAlpha = dimmed ? 0.72f : 0.96f;
            SpellChrome.DrawButton(bg, skin, x0, y0, x1, y1, active: editingThis || hovered || hiCtx, hot: hovered, alpha: wedgeAlpha);

            if (editingThis || hiCtx)
            {
                Outline(bg, x0 - 1f, y0 - 1f, x1 + 1f, y1 + 1f, Accent);
                Outline(bg, x0, y0, x1, y1, Accent);
            }
            else if (_editMode && hovered)
            {
                Outline(bg, x0, y0, x1, y1, Warn);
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

            // Metamagic tag right of icon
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
                UpdateWedgeTooltip(i, slot, info, uses, rect);
                tipUpdated = true;
            }
        }

        if (!tipUpdated)
            _tip.Leave();

        // Center hub
        DrawCenterHub(snap.Target, page, skin, bg, fg, text, small);

        // Bottom page & profile strip
        DrawBottomStrip(page, skin, bg, fg, small);

        // Inline wedge picker popup
        if (_pickerOpen)
            DrawPicker(snap, skin, bg, fg, text, small, icons);
    }

    public void DrawTooltip(VertexBatch batch, GlyphAtlas small, int vw, int vh)
    {
        if (!Open || _pickerOpen) return;
        _tip.Draw(batch, small, small.Ascent, C(PanelBg), Tx, vw, vh);
    }

    private void ComputeGeometry()
    {
        float s = _scale;

        // 8 fixed wedges arranged clockwise from North
        float tileW = MathF.Max(78f * s, _outerR * 0.58f);
        float tileH = MathF.Max(46f * s, _outerR * 0.35f);
        float ringR = _outerR * 0.72f;
        for (int i = 0; i < WedgeCount; i++)
        {
            var (wx, wy) = RustHost.SpellRadialWedgeCenter((byte)i, WedgeCount, ringR);
            float x0 = _cx + wx - tileW * 0.5f;
            float y0 = _cy + wy - tileH * 0.5f;
            _wedgeRects[i] = new Rect(x0, y0, x0 + tileW, y0 + tileH);
        }

        // Center hub
        float hubW = MathF.Max(96f * s, _innerR * 1.92f);
        float hubH = MathF.Max(76f * s, _innerR * 1.65f);
        _hubRect = new Rect(_cx - hubW * 0.5f, _cy - hubH * 0.5f, _cx + hubW * 0.5f, _cy + hubH * 0.5f);

        float rowH = hubH * 0.25f;
        float btnH = MathF.Max(15f * s, rowH * 0.82f);
        float btnY1 = _hubRect.Y1 - 3f * s;
        float btnY0 = btnY1 - btnH;
        if (_editMode)
        {
            float pad = 4f * s;
            float gap = 3f * s;
            float halfW = (hubW - pad * 2f - gap) * 0.5f;
            _renamePillRect = new Rect(_hubRect.X0 + pad, btnY0, _hubRect.X0 + pad + halfW, btnY1);
            _editPillRect = new Rect(_renamePillRect.X1 + gap, btnY0, _hubRect.X1 - pad, btnY1);
        }
        else
        {
            float editW = MathF.Min(hubW - 12f * s, 54f * s);
            _editPillRect = new Rect(_cx - editW * 0.5f, btnY0, _cx + editW * 0.5f, btnY1);
            _renamePillRect = default;
        }

        // Bottom strip
        float pillH = 20f * s;
        float sGap = 3f * s;
        float pillW = MathF.Min(64f * s, MathF.Max(34f * s, (_vw - 32f * s) / PageCount - sGap));
        float row1W = PageCount * pillW + (PageCount - 1) * sGap;
        float stripPad = 5f * s;
        float totalW = row1W + stripPad * 2f;
        float totalH = pillH * 2f + sGap + stripPad * 2f;

        float sx0 = Math.Clamp(_cx - totalW * 0.5f, 4f * s, MathF.Max(4f * s, _vw - totalW - 4f * s));
        float sy0 = MathF.Min(_cy + _outerR + 24f * s, MathF.Max(4f * s, _vh - totalH - 6f * s));
        _stripRect = new Rect(sx0, sy0, sx0 + totalW, sy0 + totalH);

        float py0 = sy0 + stripPad;
        for (int i = 0; i < PageCount; i++)
        {
            float px0 = sx0 + stripPad + i * (pillW + sGap);
            _pagePillRects[i] = new Rect(px0, py0, px0 + pillW, py0 + pillH);
        }

        float row2Y0 = py0 + pillH + sGap;
        float profW = MathF.Min(totalW * 0.40f, 110f * s);
        _profilePillRect = new Rect(sx0 + stripPad, row2Y0, sx0 + stripPad + profW, row2Y0 + pillH);
        if (_editMode)
        {
            float newW = 46f * s;
            _newProfPillRect = new Rect(_profilePillRect.X1 + 4f * s, row2Y0, _profilePillRect.X1 + 4f * s + newW, row2Y0 + pillH);
        }
        else
        {
            _newProfPillRect = default;
        }
    }

    private void DrawCenterHub(TargetSnapshot target, int page, Skin? skin, VertexBatch bg, VertexBatch fg,
                               GlyphAtlas text, GlyphAtlas small)
    {
        float s = _scale;
        bool hubHover = !_pickerOpen && _hoverWedge == -1;
        SpellChrome.DrawFrame(bg, skin, _hubRect.X0, _hubRect.Y0, _hubRect.X1, _hubRect.Y1, hubHover ? 1f : 0.96f);
        Outline(bg, _hubRect.X0, _hubRect.Y0, _hubRect.X1, _hubRect.Y1, _editMode ? Warn : Accent);

        float rowH = _hubRect.H * 0.25f;
        var nameRect = new Rect(_hubRect.X0 + 3f * s, _hubRect.Y0 + 2f * s, _hubRect.X1 - 3f * s, _hubRect.Y0 + rowH + 2f * s);

        if (_renamingPage)
        {
            SpellChrome.DrawEdit(bg, skin, nameRect.X0, nameRect.Y0, nameRect.X1, nameRect.Y1, focused: true);
            float baseY = BaselineIn(nameRect, small);
            float tx0 = nameRect.X0 + 3f * s;
            float clipX = nameRect.X1 - 3f * s;
            int from = UiText.TailFrom(small, _renameBuf, MathF.Max(12f, clipX - tx0));
            float endX = UiText.DrawTyped(fg, small, _renameBuf, from, tx0, baseY, Tx, clipX);
            Fill(fg, endX + 1f, nameRect.Y0 + 2f * s, endX + 2f, nameRect.Y1 - 2f * s, Accent);
        }
        else
        {
            DrawCentered(fg, text, _pageNames[page], nameRect, Tx);
        }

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

        if (_editMode)
        {
            bool renHover = !_pickerOpen && _renamePillRect.Contains(_mouseX, _mouseY);
            SpellChrome.DrawButton(bg, skin, _renamePillRect.X0, _renamePillRect.Y0, _renamePillRect.X1, _renamePillRect.Y1, _renamingPage, renHover);
            DrawCentered(fg, small, _renamingPage ? "Save" : "Rename", _renamePillRect, _renamingPage ? Accent : Tx);
        }

        bool editHover = !_pickerOpen && _editPillRect.Contains(_mouseX, _mouseY);
        SpellChrome.DrawButton(bg, skin, _editPillRect.X0, _editPillRect.Y0, _editPillRect.X1, _editPillRect.Y1, _editMode, editHover);
        if (_editMode)
            Outline(bg, _editPillRect.X0, _editPillRect.Y0, _editPillRect.X1, _editPillRect.Y1, Warn);
        DrawCentered(fg, small, _editMode ? "Done" : "Edit", _editPillRect, _editMode ? Warn : Tx2);
    }

    private void DrawBottomStrip(int page, Skin? skin, VertexBatch bg, VertexBatch fg, GlyphAtlas small)
    {
        float s = _scale;
        float stripPad = 5f * s;
        float pillH = 20f * s;
        float gap = 3f * s;

        SpellChrome.DrawFrame(bg, skin, _stripRect.X0, _stripRect.Y0, _stripRect.X1, _stripRect.Y1, 0.92f);

        // Row 1: 8 page pills
        for (int i = 0; i < PageCount; i++)
        {
            Rect pr = _pagePillRects[i];
            bool active = i == page;
            bool hover = !_pickerOpen && pr.Contains(_mouseX, _mouseY);
            SpellChrome.DrawTab(bg, skin, pr.X0, pr.Y0, pr.X1, pr.Y1, active, hover);

            string pLabel = $"{i + 1}:{_pageNames[i]}";
            UiText.Draw(fg, small, pLabel, pr.X0 + 3f * s, BaselineIn(pr, small), active ? Tx : Tx2, pr.X1 - 3f * s);
        }

        // Row 2: Profile switcher pill + optional [+Prof] in Edit mode + hint
        float row2Y0 = _stripRect.Y0 + stripPad + pillH + gap;
        string profLabel = $"Profile: {ActiveProfile}";
        float profW = MathF.Min(_stripRect.W * 0.42f, MathF.Max(88f * s, UiText.Measure(small, profLabel) + 12f * s));
        _profilePillRect = new Rect(_stripRect.X0 + stripPad, row2Y0, _stripRect.X0 + stripPad + profW, row2Y0 + pillH);

        bool profHover = !_pickerOpen && _profilePillRect.Contains(_mouseX, _mouseY);
        SpellChrome.DrawButton(bg, skin, _profilePillRect.X0, _profilePillRect.Y0, _profilePillRect.X1, _profilePillRect.Y1, false, profHover);
        DrawCentered(fg, small, profLabel, _profilePillRect, Tx);

        float hintX = _profilePillRect.X1 + 6f * s;
        if (_editMode)
        {
            float newW = MathF.Max(46f * s, UiText.Measure(small, "+Prof") + 10f * s);
            _newProfPillRect = new Rect(_profilePillRect.X1 + 4f * s, row2Y0, _profilePillRect.X1 + 4f * s + newW, row2Y0 + pillH);
            bool newHover = !_pickerOpen && _newProfPillRect.Contains(_mouseX, _mouseY);
            SpellChrome.DrawButton(bg, skin, _newProfPillRect.X0, _newProfPillRect.Y0, _newProfPillRect.X1, _newProfPillRect.Y1, false, newHover);
            DrawCentered(fg, small, "+Prof", _newProfPillRect, Accent);
            hintX = _newProfPillRect.X1 + 6f * s;
        }
        else
        {
            _newProfPillRect = default;
        }

        float hintMax = _stripRect.X1 - stripPad;
        if (hintMax - hintX > 40f * s)
        {
            UiText.Draw(fg, small, "1-8: Cast | Wheel/Q/E: Page | RMB: Assign",
                hintX, BaselineIn(_profilePillRect, small), Tx3, hintMax);
        }
    }

    private void DrawPicker(SpellbookSnapshot snap, Skin? skin, VertexBatch bg, VertexBatch fg,
                            GlyphAtlas text, GlyphAtlas small, List<SpellIconQuad> icons)
    {
        float s = _scale;
        float pw = MathF.Min(256f * s, MathF.Max(190f, _vw - 16f));
        float ph = MathF.Min(320f * s, MathF.Max(180f, _vh - 24f));

        float px0 = _cx + _outerR + 44f * s;
        if (px0 + pw > _vw - 6f * s)
            px0 = _cx - _outerR - 44f * s - pw;
        px0 = Math.Clamp(px0, 6f * s, MathF.Max(6f * s, _vw - pw - 6f * s));
        float py0 = Math.Clamp(_cy - ph * 0.5f, 6f * s, MathF.Max(6f * s, _vh - ph - 6f * s));

        _pickerRect = new Rect(px0, py0, px0 + pw, py0 + ph);
        SpellChrome.DrawFrame(bg, skin, _pickerRect.X0, _pickerRect.Y0, _pickerRect.X1, _pickerRect.Y1);

        float pad = 6f * s;
        float headerH = 24f * s;
        var headerRect = new Rect(px0 + 1f, py0 + 1f, px0 + pw - 1f, py0 + 1f + headerH);
        SpellChrome.DrawHeader(bg, skin, _pickerRect.X0, _pickerRect.Y0, _pickerRect.X1, headerRect.Y1);

        float closeSz = 16f * s;
        _pickerCloseRect = new Rect(px0 + pw - pad - closeSz, py0 + 1f + (headerH - closeSz) * 0.5f,
                                    px0 + pw - pad, py0 + 1f + (headerH + closeSz) * 0.5f);

        bool slotAssigned = _pickerWedge >= 0 && _pickerWedge < WedgeCount
            && _slots[ActivePage % PageCount, _pickerWedge].Assigned;

        float titleClipX = _pickerCloseRect.X0 - 4f * s;
        if (slotAssigned)
        {
            float exW = MathF.Max(52f * s, UiText.Measure(small, "Examine") + 10f * s);
            float exH = 17f * s;
            float exY0 = py0 + 1f + (headerH - exH) * 0.5f;
            _pickerExamineRect = new Rect(_pickerCloseRect.X0 - 4f * s - exW, exY0, _pickerCloseRect.X0 - 4f * s, exY0 + exH);
            bool hoverEx = _pickerExamineRect.Contains(_mouseX, _mouseY);
            SpellChrome.DrawButton(bg, skin, _pickerExamineRect.X0, _pickerExamineRect.Y0, _pickerExamineRect.X1, _pickerExamineRect.Y1, false, hoverEx);
            DrawCentered(fg, small, "Examine", _pickerExamineRect, hoverEx ? Tx : Accent2);
            titleClipX = _pickerExamineRect.X0 - 4f * s;
        }
        else
        {
            _pickerExamineRect = default;
        }

        UiText.Draw(fg, text, $"Slot {_pickerWedge + 1}", px0 + pad, BaselineIn(headerRect, text), Tx, titleClipX);
        bool hoverClose = _pickerCloseRect.Contains(_mouseX, _mouseY);
        SpellChrome.DrawClose(bg, skin, small, _pickerCloseRect.X0, _pickerCloseRect.Y0, _pickerCloseRect.X1, _pickerCloseRect.Y1, hoverClose);

        // Action bar: [Clear Slot] [Auto-Fill Page]
        float actY0 = headerRect.Y1 + 4f * s;
        float actH = 20f * s;
        float gap = 4f * s;
        float halfW = (pw - pad * 2f - gap) * 0.5f;
        _pickerClearRect = new Rect(px0 + pad, actY0, px0 + pad + halfW, actY0 + actH);
        _pickerAutoRect = new Rect(_pickerClearRect.X1 + gap, actY0, px0 + pw - pad, actY0 + actH);

        bool hoverClear = _pickerClearRect.Contains(_mouseX, _mouseY);
        SpellChrome.DrawButton(bg, skin, _pickerClearRect.X0, _pickerClearRect.Y0, _pickerClearRect.X1, _pickerClearRect.Y1, false, hoverClear);
        DrawCentered(fg, small, "Clear Slot", _pickerClearRect, hoverClear ? Warn : Tx2);

        bool hoverAuto = _pickerAutoRect.Contains(_mouseX, _mouseY);
        SpellChrome.DrawButton(bg, skin, _pickerAutoRect.X0, _pickerAutoRect.Y0, _pickerAutoRect.X1, _pickerAutoRect.Y1, false, hoverAuto);
        DrawCentered(fg, small, "Auto-Fill Page", _pickerAutoRect, hoverAuto ? Tx : Tx2);

        // Scrollable spell list (ready + all known spells)
        float bodyY0 = actY0 + actH + 5f * s;
        _pickerBodyRect = new Rect(px0 + pad, bodyY0, px0 + pw - pad, py0 + ph - pad);
        SpellChrome.DrawPanel(bg, skin, _pickerBodyRect.X0, _pickerBodyRect.Y0, _pickerBodyRect.X1, _pickerBodyRect.Y1);

        CollectPickerSpells(snap, _pickerEntries);
        _pickerHits.Clear();
        if (_pickerEntries.Count == 0)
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

        for (int i = 0; i < _pickerEntries.Count; i++)
        {
            ReadySpellEntry e = _pickerEntries[i];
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
                    e.Info.Icon, ix, iy, iconSz, iconSz, e.UsesLeft == 0 ? 0.65f : 1f,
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

            UiText.Draw(fg, small, e.Info.Name, ix + iconSz + 4f * s, baseY, e.UsesLeft == 0 ? Tx2 : Tx, nameClip);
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
            bool sbHot = _mouseX >= sbX0 && _mouseX <= sbX1 && _mouseY >= sbY0 && _mouseY <= sbY1;
            SpellChrome.DrawScrollbar(bg, skin, sbX0, sbY0, sbX1, sbY1, _pickerScroll, viewH, contentH, sbHot);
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
        for (int i = 0; i < WedgeCount; i++)
        {
            if (_wedgeRects[i].Contains(x, y))
                return i;
        }
        if (_hubRect.Contains(x, y))
            return -1;
        return RustHost.SpellRadialHit(x - _cx, y - _cy, _innerR, _outerR, WedgeCount);
    }

    private void CollectPickerSpells(SpellbookSnapshot snap, List<ReadySpellEntry> dst)
    {
        _pickerSeen.Clear();
        dst.Clear();

        for (int i = 0; i < snap.ReadySpells.Count; i++)
        {
            ReadySpellEntry e = snap.ReadySpells[i];
            var key = new PickerKey(e.SpellId, e.MultiClassIdx, e.DomainLevel, e.Meta);
            if (_pickerSeen.Add(key))
                dst.Add(e);
        }

        for (int ci = 0; ci < snap.Classes.Count; ci++)
        {
            CasterClassView cv = snap.Classes[ci];
            for (byte lv = 0; lv < SpellbookSnapshot.MaxLevels; lv++)
            {
                List<KnownSpellItem> known = cv.Known[lv];
                for (int ki = 0; ki < known.Count; ki++)
                {
                    KnownSpellItem k = known[ki];
                    byte domLv = k.IsDomain ? k.BaseLevel : (byte)0;
                    var key = new PickerKey(k.SpellId, cv.MultiClassIdx, domLv, 0);
                    if (!_pickerSeen.Add(key)) continue;

                    SpellInfo? info = ResolveSpellInfo(snap, k.SpellId);
                    if (info == null) continue;
                    byte uses = snap.UsesLeftFor(k.SpellId, cv.MultiClassIdx, domLv, 0);
                    dst.Add(new ReadySpellEntry(
                        k.SpellId, cv.MultiClassIdx, cv.ClassId, lv, domLv, 0,
                        !cv.MemorizesSpells, uses, info));
                }
            }
        }
    }

    private void BeginRenamePage()
    {
        _renamingPage = true;
        _renameBuf = _pageNames[ActivePage % PageCount];
    }

    private void CommitRenameIfActive()
    {
        if (!_renamingPage) return;
        int page = ActivePage % PageCount;
        string trimmed = _renameBuf.Replace('|', ' ').Trim();
        if (trimmed.Length > 0)
        {
            _pageNames[page] = trimmed;
            SaveProfile();
            OnFeedback?.Invoke($"Renamed radial page {page + 1} to '{trimmed}'.");
        }
        _renamingPage = false;
        _renameBuf = "";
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
        CollectPickerSpells(_lastSnap, _pickerEntries);
        int page = ActivePage % PageCount;
        int added = 0;

        for (int i = 0; i < _pickerEntries.Count; i++)
        {
            ReadySpellEntry e = _pickerEntries[i];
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

    private void CreateNewProfile()
    {
        List<string> existing = SpellbookStore.ListRadialProfiles(_charKey);
        int n = 2;
        string candidate;
        while (true)
        {
            candidate = $"profile{n}";
            bool taken = false;
            for (int i = 0; i < existing.Count; i++)
            {
                if (string.Equals(existing[i], candidate, StringComparison.OrdinalIgnoreCase))
                {
                    taken = true;
                    break;
                }
            }
            if (!taken) break;
            n++;
        }

        ActiveProfile = candidate;
        Array.Clear(_slots);
        for (int i = 0; i < PageCount; i++)
            _pageNames[i] = SpellbookStore.DefaultPageNames[i];
        SaveProfile();
        _profileLoaded = true;
        OnFeedback?.Invoke($"Created radial profile: {ActiveProfile}");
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

    private SpellInfo? ResolveSpellInfo(SpellbookSnapshot snap, uint spellId)
    {
        for (int i = 0; i < snap.ReadySpells.Count; i++)
        {
            if (snap.ReadySpells[i].SpellId == spellId)
                return snap.ReadySpells[i].Info;
        }
        return LookupSpell?.Invoke(spellId);
    }

    private void UpdateWedgeTooltip(int wedgeIdx, WedgeSlot slot, SpellInfo? info, byte uses, Rect rect)
    {
        var key = new TipKey(wedgeIdx, slot.SpellId, slot.Meta, uses);
        if (!_hasTipKey || key != _lastTipKey)
        {
            _lastTipKey = key;
            _hasTipKey = true;
            _tipKeyObj = new object();
            string name = info != null && info.Name.Length > 0 ? info.Name : $"Spell #{slot.SpellId}";
            string meta = MetaMagicDef.ShortTag(slot.Meta);
            string useWord = uses == 1 ? "use" : "uses";
            _tipText = meta.Length > 0
                ? $"[{wedgeIdx + 1}] {name} ({meta}) — {uses} {useWord}"
                : $"[{wedgeIdx + 1}] {name} — {uses} {useWord}";
        }
        _tip.Hover(_tipKeyObj, _tipText, rect.X0, rect.Y0, rect.Y1);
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
