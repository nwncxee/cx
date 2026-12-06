using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Text;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Spellbook;

/// <summary>
/// Pure C# UI window for the CX Spellbook: class tabs, spell-level strip, metamagic bar, live search,
/// per-character memorization and quickbar loadouts, prepared two-column / spontaneous single-column
/// spell lists, drag-and-drop, right-click context menu requests, and spell tooltips.
/// </summary>
internal sealed class SpellbookWindow
{
    private const float DesignW = 720f;
    private const float DesignH = 520f;
    private const float PadPx = 8f;
    private const float TitleHPx = 26f;
    private const float ClassBarHPx = 24f;
    private const float LevelBarHPx = 30f;
    private const float MetaBarHPx = 22f;
    private const float ToolRowHPx = 22f;
    private const float ColHdrHPx = 22f;
    private const float RowHPx = 28f;
    private const float IconPx = 22f;
    private const float GapPx = 4f;
    private const float WheelRows = 2.5f;
    private const float OpenFadeSec = 0.12f;
    private const double DropPulseHz = 3.2;
    private const int MaxSearchChars = 48;
    private const int MaxLoadoutChars = 32;

    private const int ButtonLeft = 1;
    private const int ButtonRight = 3;
    private const int SdlKBackspace = 0x08;     // not-an-offset: SDL keycode
    private const int SdlKTab = 0x09;           // not-an-offset: SDL keycode
    private const int SdlKReturn = 0x0D;        // not-an-offset: SDL keycode
    private const int SdlKEscape = 0x1B;        // not-an-offset: SDL keycode
    private const int SdlKKpEnter = 0x40000058; // not-an-offset: SDL keycode

    public bool Open { get; set; }
    public float X, Y, W, H;
    public bool WantsKeyboard => _searchFocused || _loadoutNameFocused;
    public int SelectedLevel => _selectedLevel;

    public Action? OnClose;
    public Action<string>? OnSound;
    public Action? OnToggleQuickcast;
    public Action? OnToggleRadial;
    public Action<byte, uint, byte, byte, byte>? OnMemorize;
    public Action<byte, byte, byte>? OnUnmemorize;
    public Action<uint, byte, byte, byte, bool, bool>? OnCast;
    public Action<uint>? OnExamine;
    public Action<float, float, SpellContextRequest>? OnContextMenu;
    public Func<float, float, long, bool>? OnDropQuickbar;
    public Action<CasterClassView, string, bool>? OnSaveMemLoadout;
    public Action<CasterClassView, string>? OnApplyMemLoadout;
    public Action<CasterClassView, string>? OnDeleteMemLoadout;
    public Action<string>? OnSaveQbLoadout;
    public Action<string>? OnApplyQbLoadout;
    public Action<string>? OnDeleteQbLoadout;
    public Action<float, float>? OnMoved;

    /// <summary>Optional resolver for static <see cref="SpellInfo"/> by spell ID; falls back to the snapshot's ready list.</summary>
    public Func<uint, SpellInfo?>? LookupSpell;

    private enum HitKind : byte
    {
        Close,
        ToggleQuickcast,
        ToggleRadial,
        ClassTab,
        LevelPill,
        MetaPill,
        SearchBox,
        SearchClear,
        LoadoutBox,
        SaveMem,
        ApplyMem,
        DelMem,
        LinkQb,
        CycleMem,
        CycleQb,
        SaveQb,
        LoadQb,
        DelQb,
        ClearLevel,
        KnownRow,
        MemSlot,
    }

    private readonly record struct HitRect(
        HitKind Kind,
        float X0,
        float Y0,
        float X1,
        float Y1,
        uint SpellId = 0,
        int Index = 0,
        byte ByteA = 0,
        byte ByteB = 0,
        bool Flag = false);

    private readonly record struct ColRect(float X0, float Y0, float X1, float Y1)
    {
        public bool Contains(float px, float py) => px >= X0 && px < X1 && py >= Y0 && py < Y1;
    }

    private readonly List<HitRect> _hits = new(128);
    private readonly ScrollColumn _knownScroll = new();
    private readonly ScrollColumn _memScroll = new();
    private readonly Tooltip _tooltip = new();
    private readonly Dictionary<uint, SpellInfo> _fallbackSpells = new();

    private SpellbookSnapshot? _lastSnap;

    private int _vw = 1280, _vh = 720;
    private float _s = 1f;
    private bool _positioned;

    private bool _dragging;
    private float _dragOffX, _dragOffY;
    private float _mx, _my;

    private ColRect _knownColRect;
    private ColRect _memColRect;
    private bool _dragArmed;
    private bool _dragActive;
    private float _dragStartX, _dragStartY;
    private uint _dragSpellId;
    private byte _dragClassIdx;
    private byte _dragDomainLevel;
    private byte _dragMeta;
    private bool _dragSpontaneous;
    private bool _dragIsMemSlot;
    private byte _dragMemSlotIdx;
    private bool _dragIsDomain;
    private string _dragIcon = "";

    private int _selectedClassIdx;
    private int _selectedLevel;
    private byte _selectedMeta;
    private int _confirmClearLevel = -1;

    private string _searchText = "";
    private byte[] _searchUtf8 = Array.Empty<byte>();
    private bool _searchFocused;

    private string _loadoutName = "";
    private bool _loadoutNameFocused;
    private bool _linkQb;
    private int _memLoadoutIdx;
    private int _qbLoadoutIdx;

    private uint _tipSpellId = uint.MaxValue;
    private byte _tipMeta = byte.MaxValue;
    private object _tipKey = new();
    private string _tipText = "";

    private long _openTick;
    private float _openAlpha = 1f;

    public void NotifyOpened()
    {
        _openTick = Stopwatch.GetTimestamp();
    }

    public void Layout(int vw, int vh, float scale)
    {
        _vw = Math.Max(1, vw);
        _vh = Math.Max(1, vh);
        _s = Math.Clamp(scale, 0.5f, 3.5f);

        W = MathF.Min(DesignW * _s, MathF.Max(260f, _vw - 16f));
        H = MathF.Min(DesignH * _s, MathF.Max(220f, _vh - 16f));

        if (SpellbookKnobs.Placed.V)
        {
            X = Window.ClampAxis(SpellbookKnobs.X.V, W, _vw);
            Y = Window.ClampAxis(SpellbookKnobs.Y.V, H, _vh);
            _positioned = true;
        }
        else if (!_positioned)
        {
            X = MathF.Floor(MathF.Max(0f, (_vw - W) * 0.5f));
            Y = MathF.Floor(MathF.Max(0f, (_vh - H) * 0.5f));
            _positioned = true;
        }
        else
        {
            X = Window.ClampAxis(X, W, _vw);
            Y = Window.ClampAxis(Y, H, _vh);
        }

        _knownScroll.Scale = _s;
        _memScroll.Scale = _s;
    }

    public bool Contains(float px, float py)
    {
        if (!Open) return false;
        return InRect(px, py, X, Y, X + W, Y + H);
    }

    public bool DragIcon(out SpellIconQuad quad)
    {
        if (Open && _dragActive && !string.IsNullOrEmpty(_dragIcon))
        {
            float sz = 28f * _s;
            quad = new SpellIconQuad(_dragIcon, _mx - sz * 0.5f, _my - sz * 0.5f, sz, sz, 0.92f);
            return true;
        }
        quad = default;
        return false;
    }

    public bool MouseButton(bool down, int button, float x, float y)
    {
        if (!Open) return false;
        _mx = x;
        _my = y;

        if (!down)
        {
            bool handled = false;
            if (button == ButtonLeft)
            {
                if (_dragActive)
                {
                    _dragArmed = false;
                    _dragActive = false;
                    HandleSpellDrop(x, y);
                    return true;
                }
                if (_dragArmed)
                {
                    _dragArmed = false;
                    HandleSpellClick();
                    return true;
                }
                if (_dragging)
                {
                    _dragging = false;
                    OnMoved?.Invoke(X, Y);
                    handled = true;
                }
                if (_knownScroll.MouseUp()) handled = true;
                if (_memScroll.MouseUp()) handled = true;
            }
            return handled || Contains(x, y);
        }

        if (!InRect(x, y, X, Y, X + W, Y + H))
        {
            _searchFocused = false;
            _loadoutNameFocused = false;
            _confirmClearLevel = -1;
            return false;
        }

        _tooltip.Cut();

        if (button == ButtonLeft)
        {
            if (_knownScroll.MouseDown(x, y) || _memScroll.MouseDown(x, y))
            {
                _confirmClearLevel = -1;
                return true;
            }
        }

        for (int i = _hits.Count - 1; i >= 0; i--)
        {
            HitRect h = _hits[i];
            if (!InRect(x, y, h.X0, h.Y0, h.X1, h.Y1)) continue;
            HandleHit(h, button, x, y);
            return true;
        }

        _searchFocused = false;
        _loadoutNameFocused = false;
        _confirmClearLevel = -1;

        if (button == ButtonLeft && y < Y + TitleHPx * _s)
        {
            _dragging = true;
            _dragOffX = x - X;
            _dragOffY = y - Y;
        }
        return true;
    }

    public bool MouseMove(float x, float y)
    {
        _mx = x;
        _my = y;
        if (!Open) return false;

        if (_dragArmed && !_dragActive)
        {
            float dx = x - _dragStartX;
            float dy = y - _dragStartY;
            float thresh = 5f * _s;
            if (dx * dx + dy * dy > thresh * thresh)
            {
                _dragActive = true;
                _tooltip.Cut();
            }
        }
        if (_dragActive) return true;

        if (_dragging)
        {
            X = Window.ClampAxis(x - _dragOffX, W, _vw);
            Y = Window.ClampAxis(y - _dragOffY, H, _vh);
            return true;
        }

        if (_knownScroll.MouseMove(x, y) || _memScroll.MouseMove(x, y))
            return true;

        return Contains(x, y);
    }

    public bool MouseWheel(float dy)
    {
        if (!Open) return false;
        if (!InRect(_mx, _my, X, Y, X + W, Y + H)) return false;

        float step = RowHPx * _s * WheelRows;
        if (_knownScroll.Contains(_mx, _my))
        {
            _knownScroll.ScrollBy(-dy * step);
            return true;
        }
        if (_memScroll.Contains(_mx, _my))
        {
            _memScroll.ScrollBy(-dy * step);
            return true;
        }
        return true;
    }

    public bool Key(int sdlKey, int sdlMods)
    {
        if (!Open) return false;

        if (sdlKey == SdlKEscape)
        {
            if (_dragActive || _dragArmed)
            {
                _dragArmed = false;
                _dragActive = false;
                return true;
            }
            if (_searchFocused || _loadoutNameFocused)
            {
                _searchFocused = false;
                _loadoutNameFocused = false;
                return true;
            }
            Open = false;
            _dragging = false;
            _dragArmed = false;
            _dragActive = false;
            _confirmClearLevel = -1;
            _tooltip.Cut();
            OnClose?.Invoke();
            return true;
        }

        if (_searchFocused)
        {
            if (sdlKey == SdlKBackspace)
            {
                if (_searchText.Length > 0)
                {
                    _searchText = PopLastChar(_searchText);
                    _searchUtf8 = _searchText.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(_searchText);
                    _knownScroll.Reset();
                }
                return true;
            }
            if (sdlKey == SdlKReturn || sdlKey == SdlKKpEnter) { _searchFocused = false; return true; }
            if (sdlKey == SdlKTab) { _searchFocused = false; _loadoutNameFocused = true; return true; }
            return true;
        }

        if (_loadoutNameFocused)
        {
            if (sdlKey == SdlKBackspace)
            {
                if (_loadoutName.Length > 0) _loadoutName = PopLastChar(_loadoutName);
                return true;
            }
            if (sdlKey == SdlKReturn || sdlKey == SdlKKpEnter) { _loadoutNameFocused = false; return true; }
            if (sdlKey == SdlKTab) { _loadoutNameFocused = false; _searchFocused = true; return true; }
            return true;
        }

        return false;
    }

    public void Type(string text)
    {
        if (!Open || string.IsNullOrEmpty(text)) return;

        if (_searchFocused)
        {
            string updated = AppendPrintable(_searchText, text, MaxSearchChars);
            if (!ReferenceEquals(updated, _searchText))
            {
                _searchText = updated;
                _searchUtf8 = Encoding.UTF8.GetBytes(_searchText);
                _knownScroll.Reset();
            }
        }
        else if (_loadoutNameFocused)
        {
            _loadoutName = AppendPrintable(_loadoutName, text, MaxLoadoutChars);
        }
    }

    public void Draw(
        SpellbookSnapshot snap,
        HashSet<uint> exclusions,
        Skin? skin,
        VertexBatch bg,
        VertexBatch fg,
        GlyphAtlas text,
        GlyphAtlas small,
        List<SpellIconQuad> icons)
    {
        if (!Open)
        {
            _tooltip.Leave();
            return;
        }

        _lastSnap = snap;
        _hits.Clear();
        _knownColRect = default;
        _memColRect = default;
        _knownScroll.Native = skin != null;
        _memScroll.Native = skin != null;

        long now = Stopwatch.GetTimestamp();
        _openAlpha = 1f;
        if (SpellbookKnobs.Anim.V && _openTick != 0)
        {
            double elapsed = (double)(now - _openTick) / Stopwatch.Frequency;
            if (elapsed < OpenFadeSec)
                _openAlpha = SpellChrome.EaseOutCubic((float)(elapsed / OpenFadeSec));
            else
                _openTick = 0;
        }
        else
        {
            _openTick = 0;
        }

        float pad = PadPx * _s;
        float gap = GapPx * _s;

        // Window frame
        SpellChrome.DrawFrame(bg, skin, X, Y, X + W, Y + H, 0.97f * _openAlpha);

        // 1. Title bar
        float titleH = TitleHPx * _s;
        DrawTitleBar(skin, bg, fg, text, small, titleH, pad, gap);

        float curY = Y + titleH + gap;
        if (snap.Classes.Count == 0)
        {
            string emptyMsg = "No spellcasting classes on this character.";
            float mw = UiText.Measure(text, emptyMsg);
            UiText.Draw(fg, text, emptyMsg, X + (W - mw) * 0.5f, curY + 40f * _s + text.Ascent, Tx2, X + W - pad, _openAlpha);
            _tooltip.Leave();
            return;
        }

        if (_selectedClassIdx < 0 || _selectedClassIdx >= snap.Classes.Count)
            _selectedClassIdx = 0;
        CasterClassView cv = snap.Classes[_selectedClassIdx];
        _selectedLevel = Math.Clamp(_selectedLevel, 0, SpellbookSnapshot.MaxLevels - 1);

        // 2. Class tabs
        float classH = ClassBarHPx * _s;
        DrawClassTabs(snap, skin, bg, fg, small, curY, classH, pad, gap);
        curY += classH + gap;

        // 3. Level strip (0-9)
        float levelH = LevelBarHPx * _s;
        DrawLevelStrip(cv, skin, bg, fg, small, curY, levelH, pad, gap);
        curY += levelH + gap;

        // 4. Metamagic strip
        float metaH = MetaBarHPx * _s;
        DrawMetaStrip(snap, skin, bg, fg, small, curY, metaH, pad, gap);
        curY += metaH + gap;

        // 5. Search & Loadouts bar (two rows)
        float rowH = ToolRowHPx * _s;
        DrawSearchAndLoadoutRow1(cv, skin, bg, fg, small, curY, rowH, pad, gap);
        curY += rowH + gap;
        DrawLoadoutRow2(snap, cv, skin, bg, fg, small, curY, rowH, pad, gap);
        curY += rowH + gap + 2f * _s;

        // 6. Body
        float bodyH = MathF.Max(40f * _s, (Y + H - pad) - curY);
        bool hoveredSpell = false;
        if (cv.MemorizesSpells)
        {
            float colW = (W - 2f * pad - gap * 1.5f) * 0.5f;
            float leftX = X + pad;
            float rightX = leftX + colW + gap * 1.5f;
            hoveredSpell |= DrawKnownColumn(snap, cv, exclusions, skin, bg, fg, text, small, icons, leftX, curY, colW, bodyH, prepared: true);
            hoveredSpell |= DrawMemorizedColumn(snap, cv, exclusions, skin, bg, fg, text, small, icons, rightX, curY, colW, bodyH);
        }
        else
        {
            _memScroll.SetRect(0f, 0f, 0f, 0f);
            hoveredSpell |= DrawKnownColumn(snap, cv, exclusions, skin, bg, fg, text, small, icons, X + pad, curY, W - 2f * pad, bodyH, prepared: false);
        }

        // Drag-and-drop target highlight
        if (_dragActive)
        {
            double sec = (double)now / Stopwatch.Frequency;
            float phase = (float)((sec * DropPulseHz) % 1.0) * MathF.Tau;
            float pulse = SpellbookKnobs.Anim.V ? 0.55f + 0.45f * (0.5f + 0.5f * MathF.Sin(phase)) : 0.95f;
            float bracketArm = 14f * _s;
            float bracketThick = MathF.Max(2f, 2f * _s);

            if (!_dragIsMemSlot && cv.MemorizesSpells && _memColRect.Contains(_mx, _my))
            {
                Fill(fg, _memColRect.X0, _memColRect.Y0, _memColRect.X1, _memColRect.Y1, Accent, (0.06f + 0.06f * pulse) * _openAlpha);
                Outline(fg, _memColRect.X0, _memColRect.Y0, _memColRect.X1, _memColRect.Y1, Accent, 0.75f * pulse * _openAlpha);
                SpellChrome.DrawBrackets(fg, _memColRect.X0, _memColRect.Y0, _memColRect.X1, _memColRect.Y1, bracketArm, bracketThick, Accent, pulse * _openAlpha);
            }
            else if (_dragIsMemSlot && _knownColRect.Contains(_mx, _my))
            {
                Fill(fg, _knownColRect.X0, _knownColRect.Y0, _knownColRect.X1, _knownColRect.Y1, Warn, (0.06f + 0.06f * pulse) * _openAlpha);
                Outline(fg, _knownColRect.X0, _knownColRect.Y0, _knownColRect.X1, _knownColRect.Y1, Warn, 0.75f * pulse * _openAlpha);
                SpellChrome.DrawBrackets(fg, _knownColRect.X0, _knownColRect.Y0, _knownColRect.X1, _knownColRect.Y1, bracketArm, bracketThick, Warn, pulse * _openAlpha);
            }
        }

        if (!hoveredSpell || _dragging || _dragActive)
            _tooltip.Leave();
    }

    public void DrawTooltip(VertexBatch batch, GlyphAtlas small, int vw, int vh)
    {
        if (!Open) return;
        _tooltip.Draw(batch, small, small.Ascent, C(PanelBg, 0.96f), Tx, vw, vh);
    }

    // ---- Chrome & Strip Drawing ----

    private void DrawTitleBar(Skin? skin, VertexBatch bg, VertexBatch fg, GlyphAtlas text, GlyphAtlas small, float titleH, float pad, float gap)
    {
        SpellChrome.DrawHeader(bg, skin, X, Y, X + W, Y + titleH, _openAlpha);

        float btnH = titleH - 6f * _s;
        float btnY0 = Y + 3f * _s;
        float btnY1 = btnY0 + btnH;

        float closeW = 22f * _s;
        float closeX1 = X + W - pad * 0.5f;
        float closeX0 = closeX1 - closeW;
        bool closeHot = !_dragActive && InRect(_mx, _my, closeX0, btnY0, closeX1, btnY1);
        if (_openAlpha > 0.1f)
            SpellChrome.DrawClose(bg, skin, text, closeX0, btnY0, closeX1, btnY1, closeHot);
        _hits.Add(new HitRect(HitKind.Close, closeX0, btnY0, closeX1, btnY1));

        float radW = UiText.Measure(small, "Radial") + 14f * _s;
        float radX1 = closeX0 - gap;
        float radX0 = radX1 - radW;
        DrawButton(skin, bg, fg, small, radX0, btnY0, radX1, btnY1, "Radial", HitKind.ToggleRadial);

        float qcW = UiText.Measure(small, "Quickcast") + 14f * _s;
        float qcX1 = radX0 - gap;
        float qcX0 = qcX1 - qcW;
        DrawButton(skin, bg, fg, small, qcX0, btnY0, qcX1, btnY1, "Quickcast", HitKind.ToggleQuickcast);

        float baseY = CenterBaseline(Y, titleH, text);
        UiText.Draw(fg, text, "CX Spellbook", X + pad, baseY, Tx, qcX0 - gap, _openAlpha);
    }

    private void DrawClassTabs(SpellbookSnapshot snap, Skin? skin, VertexBatch bg, VertexBatch fg, GlyphAtlas small, float y0, float h, float pad, float gap)
    {
        float x = X + pad;
        float maxX = X + W - pad;
        float baseY = CenterBaseline(y0, h, small);
        float bracketArm = 5f * _s;
        float bracketThick = MathF.Max(1f, 1.25f * _s);

        for (int i = 0; i < snap.Classes.Count; i++)
        {
            CasterClassView cv = snap.Classes[i];
            string kind = cv.MemorizesSpells ? "Prepared" : "Spont";
            string label = $"{cv.ClassName} {cv.ClassLevel} ({kind})";
            float pw = UiText.Measure(small, label) + 14f * _s;
            if (x + pw > maxX && i > 0) break;
            float x1 = MathF.Min(x + pw, maxX);

            bool sel = i == _selectedClassIdx;
            bool hov = !_dragActive && InRect(_mx, _my, x, y0, x1, y0 + h);
            SpellChrome.DrawTab(bg, skin, x, y0, x1, y0 + h, active: sel, hot: hov, alpha: _openAlpha);
            if (sel)
                SpellChrome.DrawBrackets(fg, x, y0, x1, y0 + h, bracketArm, bracketThick, Accent, 0.85f * _openAlpha);
            UiText.Draw(fg, small, label, x + 7f * _s, baseY, sel ? Tx : Tx2, x1 - 4f * _s, _openAlpha);
            _hits.Add(new HitRect(HitKind.ClassTab, x, y0, x1, y0 + h, Index: i));
            x = x1 + gap;
        }
    }

    private void DrawLevelStrip(CasterClassView cv, Skin? skin, VertexBatch bg, VertexBatch fg, GlyphAtlas small, float y0, float h, float pad, float gap)
    {
        float innerW = W - 2f * pad;
        float cellW = (innerW - gap * 9f) / 10f;
        float bracketArm = 5f * _s;
        float bracketThick = MathF.Max(1f, 1.25f * _s);

        for (int lv = 0; lv < SpellbookSnapshot.MaxLevels; lv++)
        {
            float x0 = X + pad + lv * (cellW + gap);
            float x1 = x0 + cellW;

            int total = cv.Memorized[lv].Count;
            int ready = 0;
            for (int i = 0; i < total; i++)
            {
                MemSlotItem slot = cv.Memorized[lv][i];
                if (!slot.IsEmpty && slot.Readied) ready++;
            }
            int knownCount = cv.Known[lv].Count;
            byte left = cv.SpellsPerDayLeft[lv];
            bool available = cv.MinAbilityMet[lv] || total > 0 || knownCount > 0 || left > 0;

            bool sel = lv == _selectedLevel;
            bool hov = !_dragActive && InRect(_mx, _my, x0, y0, x1, y0 + h);

            float tabAlpha = (available || sel ? 1f : 0.45f) * _openAlpha;
            SpellChrome.DrawTab(bg, skin, x0, y0, x1, y0 + h, active: sel, hot: hov, alpha: tabAlpha);
            if (sel)
                SpellChrome.DrawBrackets(fg, x0, y0, x1, y0 + h, bracketArm, bracketThick, Accent, 0.85f * _openAlpha);

            string lvStr = lv.ToString();
            float lvW = UiText.Measure(small, lvStr);
            float topBase = y0 + 2f * _s + small.Ascent;
            UiText.Draw(fg, small, lvStr, x0 + (cellW - lvW) * 0.5f, topBase, sel ? Tx : available ? Tx : Tx3, x1 - 2f, _openAlpha);

            string sub = cv.MemorizesSpells
                ? (total > 0 ? $"{ready}/{total}" : "-")
                : (left > 0 || knownCount > 0 ? left.ToString() : "-");
            float subW = UiText.Measure(small, sub);
            float botBase = y0 + h - 3f * _s;
            ChromeCol subCol = sel ? Accent : available ? Tx2 : Tx3;
            UiText.Draw(fg, small, sub, x0 + (cellW - subW) * 0.5f, botBase, subCol, x1 - 2f, _openAlpha);

            _hits.Add(new HitRect(HitKind.LevelPill, x0, y0, x1, y0 + h, Index: lv));
        }
    }

    private void DrawMetaStrip(SpellbookSnapshot snap, Skin? skin, VertexBatch bg, VertexBatch fg, GlyphAtlas small, float y0, float h, float pad, float gap)
    {
        float x = X + pad;
        float maxX = X + W - pad;
        float baseY = CenterBaseline(y0, h, small);
        float bracketArm = 5f * _s;
        float bracketThick = MathF.Max(1f, 1.25f * _s);

        for (int i = 0; i < MetaMagicDef.Bits.Length; i++)
        {
            byte bit = MetaMagicDef.Bits[i];
            if (i > 0 && (snap.OwnedMetaMask & bit) == 0) continue;

            byte cost = i == 0 ? (byte)0 : snap.MetaCosts[i];
            bool canUse = _selectedLevel >= cost;
            string label = i == 0 ? MetaMagicDef.Names[0] : $"{MetaMagicDef.Names[i]} +{cost}";
            float pw = UiText.Measure(small, label) + 12f * _s;
            if (x + pw > maxX && i > 0) break;
            float x1 = MathF.Min(x + pw, maxX);

            bool sel = _selectedMeta == bit;
            bool hov = canUse && !_dragActive && InRect(_mx, _my, x, y0, x1, y0 + h);
            SpellChrome.DrawTab(bg, skin, x, y0, x1, y0 + h, active: sel, hot: hov, alpha: (canUse ? 1f : 0.45f) * _openAlpha);
            if (sel)
                SpellChrome.DrawBrackets(fg, x, y0, x1, y0 + h, bracketArm, bracketThick, Accent, 0.85f * _openAlpha);
            UiText.Draw(fg, small, label, x + 6f * _s, baseY, !canUse ? Tx3 : sel ? Tx : Tx2, x1 - 4f * _s, _openAlpha);

            if (canUse)
                _hits.Add(new HitRect(HitKind.MetaPill, x, y0, x1, y0 + h, ByteA: bit));
            x = x1 + gap;
        }
    }

    private void DrawSearchAndLoadoutRow1(CasterClassView cv, Skin? skin, VertexBatch bg, VertexBatch fg, GlyphAtlas small, float y0, float h, float pad, float gap)
    {
        float x0 = X + pad;
        float x1 = X + W - pad;
        float innerW = x1 - x0;

        // Search box on the left
        float searchW = MathF.Round(innerW * 0.34f);
        float sx1 = x0 + searchW;
        DrawTextBox(skin, bg, fg, small, x0, y0, sx1, y0 + h, _searchText, "Search spells...", _searchFocused, HitKind.SearchBox, clearButton: true);

        // Loadout controls on the right
        float lx = sx1 + gap * 1.5f;
        float linkW = UiText.Measure(small, "Link QB") + 12f * _s;
        float delW = UiText.Measure(small, "Del") + 10f * _s;
        float appW = UiText.Measure(small, "Apply") + 10f * _s;
        float savW = UiText.Measure(small, "Save") + 10f * _s;

        float linkX0 = x1 - linkW;
        float delX0 = linkX0 - gap - delW;
        float appX0 = delX0 - gap - appW;
        float savX0 = appX0 - gap - savW;
        float nameX1 = MathF.Max(lx + 40f * _s, savX0 - gap);

        DrawTextBox(skin, bg, fg, small, lx, y0, nameX1, y0 + h, _loadoutName, "Loadout name", _loadoutNameFocused, HitKind.LoadoutBox, clearButton: false);

        bool canMem = cv.MemorizesSpells;
        DrawButton(skin, bg, fg, small, savX0, y0, savX0 + savW, y0 + h, "Save", HitKind.SaveMem, enabled: canMem);
        DrawButton(skin, bg, fg, small, appX0, y0, appX0 + appW, y0 + h, "Apply", HitKind.ApplyMem, enabled: canMem);
        DrawButton(skin, bg, fg, small, delX0, y0, delX0 + delW, y0 + h, "Del", HitKind.DelMem, enabled: canMem, warn: true);
        DrawToggleButton(skin, bg, fg, small, linkX0, y0, x1, y0 + h, "Link QB", _linkQb, HitKind.LinkQb, enabled: canMem);
    }

    private void DrawLoadoutRow2(SpellbookSnapshot snap, CasterClassView cv, Skin? skin, VertexBatch bg, VertexBatch fg, GlyphAtlas small, float y0, float h, float pad, float gap)
    {
        float x0 = X + pad;
        float x1 = X + W - pad;

        // Saved Mem Loadout selector pill
        List<string> memNames = SpellbookStore.ListMemLoadouts(snap.CharacterKey, cv.ClassId);
        if (memNames.Count > 0) _memLoadoutIdx %= memNames.Count;
        else _memLoadoutIdx = 0;
        string memLabel = memNames.Count > 0
            ? $"Loadout: {memNames[_memLoadoutIdx]} ({_memLoadoutIdx + 1}/{memNames.Count})"
            : "Loadout: (none)";

        // Saved QB Loadout selector + Save QB / Load QB / Del QB
        List<string> qbNames = SpellbookStore.ListQbLoadouts(snap.CharacterKey);
        if (qbNames.Count > 0) _qbLoadoutIdx %= qbNames.Count;
        else _qbLoadoutIdx = 0;
        string qbLabel = qbNames.Count > 0
            ? $"QB: {qbNames[_qbLoadoutIdx]} ({_qbLoadoutIdx + 1}/{qbNames.Count})"
            : "QB: (none)";

        float delQbW = UiText.Measure(small, "Del QB") + 10f * _s;
        float loadQbW = UiText.Measure(small, "Load QB") + 10f * _s;
        float saveQbW = UiText.Measure(small, "Save QB") + 10f * _s;

        float delQbX0 = x1 - delQbW;
        float loadQbX0 = delQbX0 - gap - loadQbW;
        float saveQbX0 = loadQbX0 - gap - saveQbW;

        float pillsRight = saveQbX0 - gap * 1.5f;
        float pillW = MathF.Max(60f * _s, (pillsRight - x0 - gap) * 0.5f);

        DrawButton(skin, bg, fg, small, x0, y0, x0 + pillW, y0 + h, memLabel, HitKind.CycleMem, enabled: cv.MemorizesSpells && memNames.Count > 0);
        DrawButton(skin, bg, fg, small, x0 + pillW + gap, y0, pillsRight, y0 + h, qbLabel, HitKind.CycleQb, enabled: qbNames.Count > 0);

        DrawButton(skin, bg, fg, small, saveQbX0, y0, saveQbX0 + saveQbW, y0 + h, "Save QB", HitKind.SaveQb);
        DrawButton(skin, bg, fg, small, loadQbX0, y0, loadQbX0 + loadQbW, y0 + h, "Load QB", HitKind.LoadQb, enabled: qbNames.Count > 0 || !string.IsNullOrWhiteSpace(_loadoutName));
        DrawButton(skin, bg, fg, small, delQbX0, y0, x1, y0 + h, "Del QB", HitKind.DelQb, enabled: qbNames.Count > 0 || !string.IsNullOrWhiteSpace(_loadoutName), warn: true);
    }

    // ---- Body Columns ----

    private bool DrawKnownColumn(
        SpellbookSnapshot snap,
        CasterClassView cv,
        HashSet<uint> exclusions,
        Skin? skin,
        VertexBatch bg,
        VertexBatch fg,
        GlyphAtlas text,
        GlyphAtlas small,
        List<SpellIconQuad> icons,
        float colX,
        float colY,
        float colW,
        float colH,
        bool prepared)
    {
        _knownColRect = new ColRect(colX, colY, colX + colW, colY + colH);
        float hdrH = ColHdrHPx * _s;
        SpellChrome.DrawHeader(bg, skin, colX, colY, colX + colW, colY + hdrH, _openAlpha);

        byte metaCost = _selectedMeta == 0 ? (byte)0 : snap.MetaCost(_selectedMeta);
        int baseLevel = _selectedLevel - metaCost;

        string hdrTitle = _selectedMeta == 0
            ? $"Known Spells (Lv {_selectedLevel})"
            : $"Known (Base Lv {baseLevel} + {MetaMagicDef.ShortTag(_selectedMeta)})";
        float hdrBase = CenterBaseline(colY, hdrH, small);
        UiText.Draw(fg, small, hdrTitle, colX + 6f * _s, hdrBase, Tx, colX + colW - 80f * _s, _openAlpha);

        if (!prepared)
        {
            byte left = cv.SpellsPerDayLeft[_selectedLevel];
            string badge = $"{left} casts left";
            float bw = UiText.Measure(small, badge);
            UiText.Draw(fg, small, badge, colX + colW - bw - 6f * _s, hdrBase, left > 0 ? Ok : Tx3, colX + colW - 4f * _s, _openAlpha);
        }

        float listY = colY + hdrH;
        float listH = MathF.Max(20f * _s, colH - hdrH);
        SpellChrome.DrawPanel(bg, skin, colX, listY, colX + colW, listY + listH, _openAlpha);

        _knownScroll.SetRect(colX, listY, colW, listH);

        if (baseLevel < 0 || baseLevel >= SpellbookSnapshot.MaxLevels)
        {
            _knownScroll.ContentH = 0f;
            _knownScroll.Clamp();
            string msg = $"Requires spell level >= {metaCost}.";
            UiText.Draw(fg, small, msg, colX + 8f * _s, listY + 18f * _s, Tx3, colX + colW - 8f * _s, _openAlpha);
            return false;
        }

        List<KnownSpellItem> known = cv.Known[baseLevel];
        float rowH = RowHPx * _s;
        float contentW = _knownScroll.Overflows ? colW - _knownScroll.Width - 2f * _s : colW - 2f * _s;
        float curY = 2f * _s;
        int shown = 0;
        bool hoveredAny = false;

        bg.ClipY(listY + 1f, listY + listH - 1f);
        fg.ClipY(listY + 1f, listY + listH - 1f);

        for (int i = 0; i < known.Count; i++)
        {
            KnownSpellItem item = known[i];
            SpellInfo info = ResolveSpell(snap, item.SpellId);
            if (_selectedMeta != 0 && (info.AllowedMeta & _selectedMeta) == 0) continue;
            if (_searchUtf8.Length > 0 && !RustHost.SpellAsciiContainsCi(info.NameUtf8, _searchUtf8)) continue;

            float ry0 = _knownScroll.ToScreen(curY);
            float ry1 = ry0 + rowH;
            curY += rowH + 1f * _s;
            shown++;

            if (ry1 <= listY || ry0 >= listY + listH) continue;

            float rx0 = colX + 1f;
            float rx1 = colX + contentW;
            bool inView = InRect(_mx, _my, rx0, MathF.Max(ry0, listY), rx1, MathF.Min(ry1, listY + listH));
            bool hov = !_dragging && !_dragActive && !_knownScroll.Dragging && !_memScroll.Dragging && inView;

            bool excluded = exclusions.Contains(item.SpellId);
            byte relevance = ClassifyRelevance(snap, info);

            DrawSpellRow(
                info,
                rx0,
                ry0,
                rx1,
                ry1,
                listY,
                listY + listH,
                hov,
                alpha: (excluded ? 0.65f : 1f) * _openAlpha,
                metaTag: _selectedMeta != 0 ? MetaMagicDef.ShortTag(_selectedMeta) : "",
                isDomain: item.IsDomain,
                pendingRest: false,
                excluded: excluded,
                recommended: relevance == SpellRelevance.Recommended,
                bg: bg,
                fg: fg,
                text: text,
                small: small,
                icons: icons);

            byte domainLevel = item.IsDomain ? (byte)_selectedLevel : (byte)0;
            _hits.Add(new HitRect(
                HitKind.KnownRow,
                rx0,
                MathF.Max(ry0, listY),
                rx1,
                MathF.Min(ry1, listY + listH),
                SpellId: item.SpellId,
                Index: i,
                ByteA: domainLevel,
                ByteB: _selectedMeta,
                Flag: item.IsDomain));

            if (hov)
            {
                HoverSpellTooltip(info, _selectedMeta, rx0, ry0, ry1);
                hoveredAny = true;
            }
        }

        bg.ClearClip();
        fg.ClearClip();

        _knownScroll.ContentH = curY + 2f * _s;
        _knownScroll.Clamp();
        if (_knownScroll.Overflows && _openAlpha > 0.1f)
        {
            float sbX0 = colX + colW - _knownScroll.Width;
            bool sbHot = _knownScroll.Dragging || (!_dragActive && _knownScroll.OverBar(_mx, _my));
            SpellChrome.DrawScrollbar(bg, skin, sbX0, listY, colX + colW, listY + listH,
                _knownScroll.Offset, listH, _knownScroll.ContentH, sbHot);
        }

        if (shown == 0)
        {
            string msg = _searchUtf8.Length > 0 ? "No matching spells." : "No known spells at this level.";
            UiText.Draw(fg, small, msg, colX + 8f * _s, listY + 18f * _s, Tx3, colX + colW - 8f * _s, _openAlpha);
        }

        return hoveredAny;
    }

    private bool DrawMemorizedColumn(
        SpellbookSnapshot snap,
        CasterClassView cv,
        HashSet<uint> exclusions,
        Skin? skin,
        VertexBatch bg,
        VertexBatch fg,
        GlyphAtlas text,
        GlyphAtlas small,
        List<SpellIconQuad> icons,
        float colX,
        float colY,
        float colW,
        float colH)
    {
        _memColRect = new ColRect(colX, colY, colX + colW, colY + colH);
        float hdrH = ColHdrHPx * _s;
        SpellChrome.DrawHeader(bg, skin, colX, colY, colX + colW, colY + hdrH, _openAlpha);

        List<MemSlotItem> slots = cv.Memorized[_selectedLevel];
        int ready = 0, filled = 0;
        for (int i = 0; i < slots.Count; i++)
        {
            if (slots[i].IsEmpty) continue;
            filled++;
            if (slots[i].Readied) ready++;
        }

        if (filled == 0 && _confirmClearLevel == _selectedLevel)
            _confirmClearLevel = -1;
        bool confirmClear = _confirmClearLevel == _selectedLevel && filled > 0;
        string clearLbl = confirmClear ? "Confirm?" : "Clear Lv";
        float clearW = UiText.Measure(small, clearLbl) + 10f * _s;
        float clearX1 = colX + colW - 3f * _s;
        float clearX0 = clearX1 - clearW;
        DrawButton(skin, bg, fg, small, clearX0, colY + 2f * _s, clearX1, colY + hdrH - 2f * _s, clearLbl, HitKind.ClearLevel, enabled: filled > 0, warn: true, forceWarn: confirmClear);

        float hdrBase = CenterBaseline(colY, hdrH, small);
        UiText.Draw(fg, small, $"Memorized ({ready}/{slots.Count})", colX + 6f * _s, hdrBase, Tx, clearX0 - 4f * _s, _openAlpha);

        float listY = colY + hdrH;
        float listH = MathF.Max(20f * _s, colH - hdrH);
        SpellChrome.DrawPanel(bg, skin, colX, listY, colX + colW, listY + listH, _openAlpha);

        _memScroll.SetRect(colX, listY, colW, listH);

        float rowH = RowHPx * _s;
        float contentW = _memScroll.Overflows ? colW - _memScroll.Width - 2f * _s : colW - 2f * _s;
        float curY = 2f * _s;
        bool hoveredAny = false;

        bg.ClipY(listY + 1f, listY + listH - 1f);
        fg.ClipY(listY + 1f, listY + listH - 1f);

        for (int i = 0; i < slots.Count; i++)
        {
            MemSlotItem slot = slots[i];
            float ry0 = _memScroll.ToScreen(curY);
            float ry1 = ry0 + rowH;
            curY += rowH + 1f * _s;

            if (ry1 <= listY || ry0 >= listY + listH) continue;

            float rx0 = colX + 1f;
            float rx1 = colX + contentW;

            if (slot.IsEmpty)
            {
                Fill(bg, rx0 + 1f, ry0, rx1 - 1f, ry1, SubBg, 0.35f * _openAlpha);
                Outline(bg, rx0 + 1f, ry0, rx1 - 1f, ry1, Border, 0.45f * _openAlpha);
                string emptyLbl = slot.IsDomain ? "Empty Domain Slot" : "Empty Slot";
                UiText.Draw(fg, small, emptyLbl, rx0 + 8f * _s, CenterBaseline(ry0, rowH, small), Tx3, rx1 - 6f * _s, _openAlpha);
                continue;
            }

            SpellInfo info = ResolveSpell(snap, slot.SpellId);
            bool inView = InRect(_mx, _my, rx0, MathF.Max(ry0, listY), rx1, MathF.Min(ry1, listY + listH));
            bool hov = !_dragging && !_dragActive && !_knownScroll.Dragging && !_memScroll.Dragging && inView;
            bool searchMatch = _searchUtf8.Length == 0 || RustHost.SpellAsciiContainsCi(info.NameUtf8, _searchUtf8);

            float rowAlpha = slot.Readied ? 1f : 0.58f;
            if (!searchMatch) rowAlpha *= 0.45f;

            byte relevance = ClassifyRelevance(snap, info);
            DrawSpellRow(
                info,
                rx0,
                ry0,
                rx1,
                ry1,
                listY,
                listY + listH,
                hov,
                alpha: rowAlpha * _openAlpha,
                metaTag: MetaMagicDef.ShortTag(slot.Meta),
                isDomain: slot.IsDomain,
                pendingRest: !slot.Readied,
                excluded: exclusions.Contains(slot.SpellId),
                recommended: slot.Readied && relevance == SpellRelevance.Recommended,
                bg: bg,
                fg: fg,
                text: text,
                small: small,
                icons: icons);

            _hits.Add(new HitRect(
                HitKind.MemSlot,
                rx0,
                MathF.Max(ry0, listY),
                rx1,
                MathF.Min(ry1, listY + listH),
                SpellId: slot.SpellId,
                Index: slot.SlotIdx,
                ByteA: slot.IsDomain ? (byte)_selectedLevel : (byte)0,
                ByteB: slot.Meta,
                Flag: slot.Readied));

            if (hov)
            {
                HoverSpellTooltip(info, slot.Meta, rx0, ry0, ry1);
                hoveredAny = true;
            }
        }

        bg.ClearClip();
        fg.ClearClip();

        _memScroll.ContentH = curY + 2f * _s;
        _memScroll.Clamp();
        if (_memScroll.Overflows && _openAlpha > 0.1f)
        {
            float sbX0 = colX + colW - _memScroll.Width;
            bool sbHot = _memScroll.Dragging || (!_dragActive && _memScroll.OverBar(_mx, _my));
            SpellChrome.DrawScrollbar(bg, skin, sbX0, listY, colX + colW, listY + listH,
                _memScroll.Offset, listH, _memScroll.ContentH, sbHot);
        }

        if (slots.Count == 0)
            UiText.Draw(fg, small, "No spell slots at this level.", colX + 8f * _s, listY + 18f * _s, Tx3, colX + colW - 8f * _s, _openAlpha);

        return hoveredAny;
    }

    private void DrawSpellRow(
        SpellInfo info,
        float x0,
        float y0,
        float x1,
        float y1,
        float clipY0,
        float clipY1,
        bool hovered,
        float alpha,
        string metaTag,
        bool isDomain,
        bool pendingRest,
        bool excluded,
        bool recommended,
        VertexBatch bg,
        VertexBatch fg,
        GlyphAtlas text,
        GlyphAtlas small,
        List<SpellIconQuad> icons)
    {
        float rowH = y1 - y0;
        if (hovered)
        {
            Fill(bg, x0 + 1f, y0, x1 - 1f, y1, Selected, 0.45f * _openAlpha);
            Outline(bg, x0 + 1f, y0, x1 - 1f, y1, Accent2, 0.6f * _openAlpha);
            SpellChrome.DrawBrackets(fg, x0 + 1f, y0, x1 - 1f, y1, 6f * _s, MathF.Max(1f, 1.25f * _s), Accent, 0.85f * _openAlpha);
        }
        else
        {
            Fill(bg, x0 + 1f, y0, x1 - 1f, y1, SubBg, 0.55f * alpha);
        }

        // School accent stripe
        (float sr, float sg, float sb) = MetaMagicDef.SchoolColor(info.School);
        bg.Rect(x0 + 1f, y0 + 1f, x0 + 1f + 3f * _s, y1 - 1f, sr, sg, sb, 0.95f * alpha);

        float curX = x0 + 6f * _s;
        float iconSz = IconPx * _s;
        float iconY = y0 + (rowH - iconSz) * 0.5f;
        if (!string.IsNullOrEmpty(info.Icon))
        {
            icons.Add(new SpellIconQuad(
                info.Icon, curX, iconY, iconSz, iconSz, alpha,
                Clipped: true, ClipX0: x0, ClipY0: clipY0, ClipX1: x1, ClipY1: clipY1));
        }
        else
        {
            Fill(bg, curX, iconY, curX + iconSz, iconY + iconSz, Frame, 0.5f * alpha);
        }
        curX += iconSz + 5f * _s;

        // Right-aligned tags
        float rightX = x1 - 5f * _s;
        float tagBase = CenterBaseline(y0, rowH, small);

        if (recommended)
        {
            float dot = 5f * _s;
            float dy = y0 + (rowH - dot) * 0.5f;
            Fill(bg, rightX - dot, dy, rightX, dy + dot, Ok, alpha);
            rightX -= dot + 4f * _s;
        }

        if (isDomain)
        {
            rightX = DrawRightTag(bg, fg, small, "D", rightX, y0, rowH, tagBase, Warn, alpha);
        }

        if (!string.IsNullOrEmpty(metaTag))
        {
            rightX = DrawRightTag(bg, fg, small, metaTag, rightX, y0, rowH, tagBase, Accent, alpha);
        }

        if (pendingRest)
        {
            rightX = DrawRightTag(bg, fg, small, "rest", rightX, y0, rowH, tagBase, Tx3, alpha);
        }

        if (excluded)
        {
            rightX = DrawRightTag(bg, fg, small, "excl", rightX, y0, rowH, tagBase, Off, alpha);
        }

        string schoolShort = MetaMagicDef.SchoolShort(info.School);
        float sw = UiText.Measure(small, schoolShort);
        if (rightX - sw > curX + 40f * _s)
        {
            UiText.Draw(fg, small, schoolShort, rightX - sw, tagBase, Tx3, rightX, alpha * 0.85f);
            rightX -= sw + 5f * _s;
        }

        float nameBase = CenterBaseline(y0, rowH, text);
        UiText.Draw(fg, text, info.Name, curX, nameBase, Tx, rightX, alpha);
    }

    private float DrawRightTag(
        VertexBatch bg,
        VertexBatch fg,
        GlyphAtlas small,
        string tag,
        float rightX,
        float rowY0,
        float rowH,
        float baseline,
        ChromeCol col,
        float alpha)
    {
        float tw = UiText.Measure(small, tag) + 6f * _s;
        float tx0 = rightX - tw;
        float ty0 = rowY0 + 4f * _s;
        float ty1 = rowY0 + rowH - 4f * _s;
        Fill(bg, tx0, ty0, rightX, ty1, BadgeFrame, 0.7f * alpha);
        Outline(bg, tx0, ty0, rightX, ty1, col, 0.7f * alpha);
        UiText.Draw(fg, small, tag, tx0 + 3f * _s, baseline, col, rightX - 2f * _s, alpha);
        return tx0 - 3f * _s;
    }

    // ---- Shared Widgets ----

    private void DrawTextBox(
        Skin? skin,
        VertexBatch bg,
        VertexBatch fg,
        GlyphAtlas small,
        float x0,
        float y0,
        float x1,
        float y1,
        string value,
        string placeholder,
        bool focused,
        HitKind kind,
        bool clearButton)
    {
        if (_openAlpha > 0.1f)
            SpellChrome.DrawEdit(bg, skin, x0, y0, x1, y1, focused);

        float textRight = x1 - 5f * _s;
        if (clearButton && value.Length > 0)
        {
            float cw = 16f * _s;
            float cx0 = x1 - cw - 2f * _s;
            bool chov = !_dragActive && InRect(_mx, _my, cx0, y0 + 2f * _s, x1 - 2f * _s, y1 - 2f * _s);
            if (chov)
            {
                Fill(fg, cx0, y0 + 2f * _s, x1 - 2f * _s, y1 - 2f * _s, Selected, 0.45f * _openAlpha);
                Outline(fg, cx0, y0 + 2f * _s, x1 - 2f * _s, y1 - 2f * _s, Accent2, 0.6f * _openAlpha);
            }
            UiText.Draw(fg, small, "x", cx0 + 4f * _s, CenterBaseline(y0, y1 - y0, small), chov ? Tx : Tx2, x1 - 2f * _s, _openAlpha);
            _hits.Add(new HitRect(HitKind.SearchClear, cx0, y0, x1, y1));
            textRight = cx0 - 2f * _s;
        }

        float baseY = CenterBaseline(y0, y1 - y0, small);
        float textX = x0 + 5f * _s;
        float availW = MathF.Max(10f, textRight - textX);

        if (value.Length == 0 && !focused)
        {
            UiText.Draw(fg, small, placeholder, textX, baseY, Tx3, textRight, _openAlpha);
        }
        else
        {
            int from = UiText.TailFrom(small, value, availW - 4f * _s);
            float endX = UiText.DrawTyped(fg, small, value, from, textX, baseY, Tx, textRight, _openAlpha);
            if (focused)
            {
                float cx = MathF.Min(endX + 1f, textRight - 1f);
                Fill(fg, cx, y0 + 3f * _s, cx + 1.5f * _s, y1 - 3f * _s, Accent, _openAlpha);
            }
        }

        _hits.Add(new HitRect(kind, x0, y0, textRight, y1));
    }

    private void DrawButton(
        Skin? skin,
        VertexBatch bg,
        VertexBatch fg,
        GlyphAtlas small,
        float x0,
        float y0,
        float x1,
        float y1,
        string label,
        HitKind kind,
        bool enabled = true,
        bool warn = false,
        bool forceWarn = false)
    {
        bool hov = enabled && !_dragActive && InRect(_mx, _my, x0, y0, x1, y1);
        SpellChrome.DrawButton(bg, skin, x0, y0, x1, y1, active: false, hot: hov, alpha: (enabled ? 1f : 0.45f) * _openAlpha);
        float lw = UiText.Measure(small, label);
        float tx = x0 + MathF.Max(4f * _s, (x1 - x0 - lw) * 0.5f);
        ChromeCol col = !enabled ? Tx3 : (forceWarn || (warn && hov)) ? Warn : hov ? Tx : Tx2;
        UiText.Draw(fg, small, label, tx, CenterBaseline(y0, y1 - y0, small), col, x1 - 3f * _s, _openAlpha);
        if (enabled) _hits.Add(new HitRect(kind, x0, y0, x1, y1));
    }

    private void DrawToggleButton(
        Skin? skin,
        VertexBatch bg,
        VertexBatch fg,
        GlyphAtlas small,
        float x0,
        float y0,
        float x1,
        float y1,
        string label,
        bool on,
        HitKind kind,
        bool enabled = true)
    {
        bool hov = enabled && !_dragActive && InRect(_mx, _my, x0, y0, x1, y1);
        SpellChrome.DrawButton(bg, skin, x0, y0, x1, y1, active: on, hot: hov, alpha: (enabled ? 1f : 0.45f) * _openAlpha);
        float lw = UiText.Measure(small, label);
        float tx = x0 + MathF.Max(4f * _s, (x1 - x0 - lw) * 0.5f);
        UiText.Draw(fg, small, label, tx, CenterBaseline(y0, y1 - y0, small), !enabled ? Tx3 : on ? Ok : hov ? Tx : Tx2, x1 - 3f * _s, _openAlpha);
        if (enabled) _hits.Add(new HitRect(kind, x0, y0, x1, y1));
    }

    // ---- Click Dispatch ----

    private void HandleHit(HitRect h, int button, float x, float y)
    {
        _searchFocused = h.Kind == HitKind.SearchBox;
        _loadoutNameFocused = h.Kind == HitKind.LoadoutBox;
        if (h.Kind != HitKind.ClearLevel)
            _confirmClearLevel = -1;

        if (h.Kind == HitKind.KnownRow)
        {
            CasterClassView? cv = CurrentClass();
            if (cv == null) return;
            if (button == ButtonRight)
            {
                OnContextMenu?.Invoke(x, y, new SpellContextRequest(
                    h.SpellId, cv.MultiClassIdx, h.ByteA, h.ByteB, !cv.MemorizesSpells,
                    IsMemSlot: false, MemSlotIdx: 0, IsReadied: false));
                return;
            }
            if (button == ButtonLeft)
            {
                ArmSpellDrag(
                    x, y, h.SpellId, cv.MultiClassIdx, h.ByteA, h.ByteB,
                    spontaneous: !cv.MemorizesSpells, isMemSlot: false, memSlotIdx: 0, isDomain: h.Flag);
            }
            return;
        }

        if (h.Kind == HitKind.MemSlot)
        {
            CasterClassView? cv = CurrentClass();
            if (cv == null) return;
            if (button == ButtonRight)
            {
                OnContextMenu?.Invoke(x, y, new SpellContextRequest(
                    h.SpellId, cv.MultiClassIdx, h.ByteA, h.ByteB, !cv.MemorizesSpells,
                    IsMemSlot: true, MemSlotIdx: (byte)h.Index, IsReadied: h.Flag));
                return;
            }
            if (button == ButtonLeft)
            {
                ArmSpellDrag(
                    x, y, h.SpellId, cv.MultiClassIdx, h.ByteA, h.ByteB,
                    spontaneous: false, isMemSlot: true, memSlotIdx: (byte)h.Index, isDomain: h.ByteA != 0);
            }
            return;
        }

        if (button != ButtonLeft && h.Kind != HitKind.CycleMem && h.Kind != HitKind.CycleQb)
            return;

        switch (h.Kind)
        {
            case HitKind.Close:
                Open = false;
                _searchFocused = false;
                _loadoutNameFocused = false;
                _dragging = false;
                _dragArmed = false;
                _dragActive = false;
                _tooltip.Cut();
                OnClose?.Invoke();
                break;
            case HitKind.ToggleQuickcast:
                OnToggleQuickcast?.Invoke();
                break;
            case HitKind.ToggleRadial:
                OnToggleRadial?.Invoke();
                break;
            case HitKind.ClassTab:
                if (_selectedClassIdx != h.Index)
                {
                    _selectedClassIdx = h.Index;
                    _knownScroll.Reset();
                    _memScroll.Reset();
                    _memLoadoutIdx = 0;
                    OnSound?.Invoke("gui_button");
                }
                break;
            case HitKind.LevelPill:
                if (_selectedLevel != h.Index)
                {
                    _selectedLevel = h.Index;
                    _knownScroll.Reset();
                    _memScroll.Reset();
                    OnSound?.Invoke("gui_button");
                }
                break;
            case HitKind.MetaPill:
                _selectedMeta = _selectedMeta == h.ByteA ? (byte)0 : h.ByteA;
                _knownScroll.Reset();
                OnSound?.Invoke("gui_button");
                break;
            case HitKind.SearchClear:
                _searchText = "";
                _searchUtf8 = Array.Empty<byte>();
                _knownScroll.Reset();
                break;
            case HitKind.LinkQb:
                _linkQb = !_linkQb;
                break;
            case HitKind.SaveMem:
            {
                CasterClassView? cv = CurrentClass();
                if (cv != null)
                    OnSaveMemLoadout?.Invoke(cv, EffectiveLoadoutName(cv), _linkQb);
                break;
            }
            case HitKind.ApplyMem:
            {
                CasterClassView? cv = CurrentClass();
                if (cv != null)
                    OnApplyMemLoadout?.Invoke(cv, EffectiveLoadoutName(cv));
                break;
            }
            case HitKind.DelMem:
            {
                CasterClassView? cv = CurrentClass();
                if (cv != null)
                    OnDeleteMemLoadout?.Invoke(cv, EffectiveLoadoutName(cv));
                break;
            }
            case HitKind.CycleMem:
            {
                CasterClassView? cv = CurrentClass();
                if (cv != null && _lastSnap != null)
                {
                    List<string> list = SpellbookStore.ListMemLoadouts(_lastSnap.CharacterKey, cv.ClassId);
                    if (list.Count > 0)
                    {
                        int delta = button == ButtonRight ? -1 : 1;
                        _memLoadoutIdx = (_memLoadoutIdx + delta + list.Count) % list.Count;
                        _loadoutName = list[_memLoadoutIdx];
                        OnSound?.Invoke("gui_scroll");
                    }
                }
                break;
            }
            case HitKind.CycleQb:
            {
                if (_lastSnap != null)
                {
                    List<string> list = SpellbookStore.ListQbLoadouts(_lastSnap.CharacterKey);
                    if (list.Count > 0)
                    {
                        int delta = button == ButtonRight ? -1 : 1;
                        _qbLoadoutIdx = (_qbLoadoutIdx + delta + list.Count) % list.Count;
                        OnSound?.Invoke("gui_scroll");
                    }
                }
                break;
            }
            case HitKind.SaveQb:
                OnSaveQbLoadout?.Invoke(EffectiveQbLoadoutName());
                break;
            case HitKind.LoadQb:
                OnApplyQbLoadout?.Invoke(EffectiveQbLoadoutName());
                break;
            case HitKind.DelQb:
                OnDeleteQbLoadout?.Invoke(EffectiveQbLoadoutName());
                break;
            case HitKind.ClearLevel:
            {
                if (_confirmClearLevel != _selectedLevel)
                {
                    _confirmClearLevel = _selectedLevel;
                    OnSound?.Invoke("gui_button");
                    break;
                }
                _confirmClearLevel = -1;
                CasterClassView? cv = CurrentClass();
                if (cv != null)
                {
                    List<MemSlotItem> slots = cv.Memorized[_selectedLevel];
                    bool clearedAny = false;
                    for (int i = 0; i < slots.Count; i++)
                    {
                        if (!slots[i].IsEmpty)
                        {
                            OnUnmemorize?.Invoke(cv.MultiClassIdx, (byte)_selectedLevel, slots[i].SlotIdx);
                            clearedAny = true;
                        }
                    }
                    if (clearedAny)
                        OnSound?.Invoke("gui_spell_erase");
                }
                break;
            }
        }
    }

    private void ArmSpellDrag(
        float x,
        float y,
        uint spellId,
        byte classIdx,
        byte domainLevel,
        byte meta,
        bool spontaneous,
        bool isMemSlot,
        byte memSlotIdx,
        bool isDomain)
    {
        _dragArmed = true;
        _dragActive = false;
        _dragStartX = x;
        _dragStartY = y;
        _dragSpellId = spellId;
        _dragClassIdx = classIdx;
        _dragDomainLevel = domainLevel;
        _dragMeta = meta;
        _dragSpontaneous = spontaneous;
        _dragIsMemSlot = isMemSlot;
        _dragMemSlotIdx = memSlotIdx;
        _dragIsDomain = isDomain;
        _dragIcon = _lastSnap != null ? ResolveSpell(_lastSnap, spellId).Icon : "";
    }

    private void HandleSpellDrop(float x, float y)
    {
        long packed = RustHost.SpellPackId(
            (ushort)_dragSpellId, _dragClassIdx, _dragDomainLevel, _dragMeta, _dragSpontaneous);
        if (OnDropQuickbar?.Invoke(x, y, packed) == true)
            return;

        if (!_dragIsMemSlot)
        {
            if (_memColRect.Contains(x, y))
            {
                CasterClassView? cv = CurrentClass();
                if (cv != null && cv.MemorizesSpells)
                {
                    int slotIdx = FindEmptySlot(cv, _selectedLevel, _dragIsDomain);
                    if (slotIdx >= 0)
                        OnMemorize?.Invoke(cv.MultiClassIdx, _dragSpellId, (byte)slotIdx, _dragDomainLevel, _dragMeta);
                }
            }
        }
        else if (_knownColRect.Contains(x, y) || !InRect(x, y, X, Y, X + W, Y + H))
        {
            OnUnmemorize?.Invoke(_dragClassIdx, (byte)_selectedLevel, _dragMemSlotIdx);
        }
    }

    private void HandleSpellClick()
    {
        if (_dragIsMemSlot) return;

        CasterClassView? cv = CurrentClass();
        if (cv == null) return;

        if (cv.MemorizesSpells)
        {
            int slotIdx = FindEmptySlot(cv, _selectedLevel, _dragIsDomain);
            if (slotIdx >= 0)
                OnMemorize?.Invoke(cv.MultiClassIdx, _dragSpellId, (byte)slotIdx, _dragDomainLevel, _dragMeta);
        }
        else
        {
            OnCast?.Invoke(_dragSpellId, _dragClassIdx, 0, _dragMeta, true, false);
        }
    }

    // ---- Helpers ----

    private CasterClassView? CurrentClass()
    {
        if (_lastSnap == null || _lastSnap.Classes.Count == 0) return null;
        if (_selectedClassIdx < 0 || _selectedClassIdx >= _lastSnap.Classes.Count) return null;
        return _lastSnap.Classes[_selectedClassIdx];
    }

    private static int FindEmptySlot(CasterClassView cv, int level, bool isDomain)
    {
        List<MemSlotItem> slots = cv.Memorized[level];
        for (int i = 0; i < slots.Count; i++)
        {
            if (slots[i].IsEmpty && slots[i].IsDomain == isDomain)
                return slots[i].SlotIdx;
        }
        return -1;
    }

    private string EffectiveLoadoutName(CasterClassView cv)
    {
        string trimmed = _loadoutName.Trim();
        if (trimmed.Length > 0) return trimmed;
        if (_lastSnap != null)
        {
            List<string> list = SpellbookStore.ListMemLoadouts(_lastSnap.CharacterKey, cv.ClassId);
            if (list.Count > 0) return list[_memLoadoutIdx % list.Count];
        }
        return "default";
    }

    private string EffectiveQbLoadoutName()
    {
        if (_lastSnap != null)
        {
            List<string> list = SpellbookStore.ListQbLoadouts(_lastSnap.CharacterKey);
            if (list.Count > 0 && string.IsNullOrWhiteSpace(_loadoutName))
                return list[_qbLoadoutIdx % list.Count];
        }
        string trimmed = _loadoutName.Trim();
        return trimmed.Length > 0 ? trimmed : "default";
    }

    private SpellInfo ResolveSpell(SpellbookSnapshot snap, uint spellId)
    {
        SpellInfo? info = LookupSpell?.Invoke(spellId);
        if (info != null) return info;

        for (int i = 0; i < snap.ReadySpells.Count; i++)
        {
            if (snap.ReadySpells[i].SpellId == spellId)
                return snap.ReadySpells[i].Info;
        }
        return FallbackSpell(spellId);
    }

    private SpellInfo FallbackSpell(uint spellId)
    {
        if (!_fallbackSpells.TryGetValue(spellId, out SpellInfo? info))
        {
            string name = $"Spell #{spellId}";
            info = new SpellInfo
            {
                SpellId = spellId,
                Name = name,
                NameUtf8 = Encoding.UTF8.GetBytes(name),
            };
            _fallbackSpells[spellId] = info;
        }
        return info;
    }

    private static byte ClassifyRelevance(SpellbookSnapshot snap, SpellInfo info)
    {
        if (!snap.Target.Valid) return SpellRelevance.Allowed;
        RustHost.SpellClassifyTarget(snap.Target.Kind, info.TargetType, info.Hostile, out byte relevance, out _);
        return relevance;
    }

    private void HoverSpellTooltip(SpellInfo info, byte meta, float x, float top, float bottom)
    {
        if (_tipSpellId != info.SpellId || _tipMeta != meta)
        {
            _tipSpellId = info.SpellId;
            _tipMeta = meta;
            _tipKey = new object();
            _tipText = FormatTooltip(info, meta);
        }
        _tooltip.Hover(_tipKey, _tipText, x, top, bottom);
    }

    private static string FormatTooltip(SpellInfo info, byte meta)
    {
        var sb = new StringBuilder(96);
        sb.Append(info.Name);
        if (meta != 0)
        {
            string tag = MetaMagicDef.ShortTag(meta);
            if (tag.Length > 0) sb.Append(" [").Append(tag).Append(']');
        }
        sb.Append(" | ").Append(MetaMagicDef.SchoolName(info.School));
        sb.Append(" | Lv ").Append(info.InnateLevel);
        return sb.ToString();
    }

    private static string PopLastChar(string s)
    {
        if (s.Length == 0) return s;
        int len = s.Length - 1;
        if (len > 0 && char.IsLowSurrogate(s[len]) && char.IsHighSurrogate(s[len - 1]))
            len--;
        return s[..len];
    }

    private static string AppendPrintable(string current, string add, int maxLen)
    {
        if (current.Length >= maxLen) return current;
        var sb = new StringBuilder(current, Math.Min(maxLen, current.Length + add.Length));
        for (int i = 0; i < add.Length && sb.Length < maxLen; i++)
        {
            char c = add[i];
            if (!char.IsControl(c)) sb.Append(c);
        }
        return sb.Length == current.Length ? current : sb.ToString();
    }

    private static float CenterBaseline(float y0, float h, GlyphAtlas atlas)
        => y0 + (h - atlas.LineHeight) * 0.5f + atlas.Ascent;

    private static bool InRect(float px, float py, float x0, float y0, float x1, float y1)
        => px >= x0 && px < x1 && py >= y0 && py < y1;
}
