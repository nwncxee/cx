using System;
using System.Collections.Generic;
using System.Text;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Spellbook;

/// <summary>
/// Pure C# UI window for the CX Spellbook: class tabs, spell-level strip, metamagic bar, live search,
/// per-character memorization and quickbar loadouts, prepared two-column / spontaneous single-column
/// spell lists, right-click context popup, and spell tooltips.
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
    public bool PopupOpen => _popupOpen;

    public Action? OnClose;
    public Action? OnToggleQuickcast;
    public Action? OnToggleRadial;
    public Action<byte, uint, byte, byte, byte>? OnMemorize;
    public Action<byte, byte, byte>? OnUnmemorize;
    public Action<uint, byte, byte, byte, bool, bool>? OnCast;
    public Action<uint>? OnExamine;
    public Action<int, long>? OnAssignQuickbar;
    public Action<uint, byte, byte, byte>? OnAddToRadial;
    public Action<uint>? OnToggleExclude;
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
        PopupCast,
        PopupCastSelf,
        PopupExamine,
        PopupQbSlot,
        PopupRadial,
        PopupExclude,
        PopupForget,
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

    private readonly List<HitRect> _hits = new(128);
    private readonly List<HitRect> _popupHits = new(20);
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

    private bool _popupOpen;
    private float _popupX, _popupY, _popupW, _popupH;
    private uint _popupSpellId;
    private byte _popupClassIdx;
    private byte _popupDomainLevel;
    private byte _popupMeta;
    private bool _popupSpontaneous;
    private bool _popupIsMemSlot;
    private byte _popupMemSlotIdx;
    private bool _popupMemReadied;
    private string _popupSpellName = "";

    private uint _tipSpellId = uint.MaxValue;
    private byte _tipMeta = byte.MaxValue;
    private object _tipKey = new();
    private string _tipText = "";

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
        if (_popupOpen && InRect(px, py, _popupX, _popupY, _popupX + _popupW, _popupY + _popupH))
            return true;
        return InRect(px, py, X, Y, X + W, Y + H);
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

        if (_popupOpen)
        {
            _confirmClearLevel = -1;
            if (InRect(x, y, _popupX, _popupY, _popupX + _popupW, _popupY + _popupH))
            {
                if (button == ButtonLeft) HandlePopupClick(x, y);
                return true;
            }
            _popupOpen = false;
            return true;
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
        if (_popupOpen) return true;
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
            if (_popupOpen) { _popupOpen = false; return true; }
            if (_searchFocused || _loadoutNameFocused)
            {
                _searchFocused = false;
                _loadoutNameFocused = false;
                return true;
            }
            Open = false;
            _popupOpen = false;
            _dragging = false;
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
        _popupHits.Clear();
        _knownScroll.Native = skin != null;
        _memScroll.Native = skin != null;

        float pad = PadPx * _s;
        float gap = GapPx * _s;

        // Window frame
        SpellChrome.DrawFrame(bg, skin, X, Y, X + W, Y + H);

        // 1. Title bar
        float titleH = TitleHPx * _s;
        DrawTitleBar(skin, bg, fg, text, small, titleH, pad, gap);

        float curY = Y + titleH + gap;
        if (snap.Classes.Count == 0)
        {
            string emptyMsg = "No spellcasting classes on this character.";
            float mw = UiText.Measure(text, emptyMsg);
            UiText.Draw(fg, text, emptyMsg, X + (W - mw) * 0.5f, curY + 40f * _s + text.Ascent, Tx2, X + W - pad);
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

        if (!hoveredSpell || _popupOpen || _dragging)
            _tooltip.Leave();

        // 7. Inline context popup
        if (_popupOpen)
            DrawContextPopup(exclusions, fg, small);
    }

    public void DrawTooltip(VertexBatch batch, GlyphAtlas small, int vw, int vh)
    {
        if (!Open) return;
        _tooltip.Draw(batch, small, small.Ascent, C(PanelBg, 0.96f), Tx, vw, vh);
    }

    // ---- Chrome & Strip Drawing ----

    private void DrawTitleBar(Skin? skin, VertexBatch bg, VertexBatch fg, GlyphAtlas text, GlyphAtlas small, float titleH, float pad, float gap)
    {
        SpellChrome.DrawHeader(bg, skin, X, Y, X + W, Y + titleH);

        float btnH = titleH - 6f * _s;
        float btnY0 = Y + 3f * _s;
        float btnY1 = btnY0 + btnH;

        float closeW = 22f * _s;
        float closeX1 = X + W - pad * 0.5f;
        float closeX0 = closeX1 - closeW;
        bool closeHot = !_popupOpen && InRect(_mx, _my, closeX0, btnY0, closeX1, btnY1);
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
        UiText.Draw(fg, text, "CX Spellbook", X + pad, baseY, Tx, qcX0 - gap);
    }

    private void DrawClassTabs(SpellbookSnapshot snap, Skin? skin, VertexBatch bg, VertexBatch fg, GlyphAtlas small, float y0, float h, float pad, float gap)
    {
        float x = X + pad;
        float maxX = X + W - pad;
        float baseY = CenterBaseline(y0, h, small);

        for (int i = 0; i < snap.Classes.Count; i++)
        {
            CasterClassView cv = snap.Classes[i];
            string kind = cv.MemorizesSpells ? "Prepared" : "Spont";
            string label = $"{cv.ClassName} {cv.ClassLevel} ({kind})";
            float pw = UiText.Measure(small, label) + 14f * _s;
            if (x + pw > maxX && i > 0) break;
            float x1 = MathF.Min(x + pw, maxX);

            bool sel = i == _selectedClassIdx;
            bool hov = !_popupOpen && InRect(_mx, _my, x, y0, x1, y0 + h);
            SpellChrome.DrawTab(bg, skin, x, y0, x1, y0 + h, active: sel, hot: hov);
            UiText.Draw(fg, small, label, x + 7f * _s, baseY, sel ? Tx : Tx2, x1 - 4f * _s);
            _hits.Add(new HitRect(HitKind.ClassTab, x, y0, x1, y0 + h, Index: i));
            x = x1 + gap;
        }
    }

    private void DrawLevelStrip(CasterClassView cv, Skin? skin, VertexBatch bg, VertexBatch fg, GlyphAtlas small, float y0, float h, float pad, float gap)
    {
        float innerW = W - 2f * pad;
        float cellW = (innerW - gap * 9f) / 10f;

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
            bool hov = !_popupOpen && InRect(_mx, _my, x0, y0, x1, y0 + h);

            float tabAlpha = available || sel ? 1f : 0.45f;
            SpellChrome.DrawTab(bg, skin, x0, y0, x1, y0 + h, active: sel, hot: hov, alpha: tabAlpha);

            string lvStr = lv.ToString();
            float lvW = UiText.Measure(small, lvStr);
            float topBase = y0 + 2f * _s + small.Ascent;
            UiText.Draw(fg, small, lvStr, x0 + (cellW - lvW) * 0.5f, topBase, sel ? Tx : available ? Tx : Tx3, x1 - 2f);

            string sub = cv.MemorizesSpells
                ? (total > 0 ? $"{ready}/{total}" : "-")
                : (left > 0 || knownCount > 0 ? left.ToString() : "-");
            float subW = UiText.Measure(small, sub);
            float botBase = y0 + h - 3f * _s;
            ChromeCol subCol = sel ? Accent : available ? Tx2 : Tx3;
            UiText.Draw(fg, small, sub, x0 + (cellW - subW) * 0.5f, botBase, subCol, x1 - 2f);

            _hits.Add(new HitRect(HitKind.LevelPill, x0, y0, x1, y0 + h, Index: lv));
        }
    }

    private void DrawMetaStrip(SpellbookSnapshot snap, Skin? skin, VertexBatch bg, VertexBatch fg, GlyphAtlas small, float y0, float h, float pad, float gap)
    {
        float x = X + pad;
        float maxX = X + W - pad;
        float baseY = CenterBaseline(y0, h, small);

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
            bool hov = canUse && !_popupOpen && InRect(_mx, _my, x, y0, x1, y0 + h);
            SpellChrome.DrawTab(bg, skin, x, y0, x1, y0 + h, active: sel, hot: hov, alpha: canUse ? 1f : 0.45f);
            UiText.Draw(fg, small, label, x + 6f * _s, baseY, !canUse ? Tx3 : sel ? Tx : Tx2, x1 - 4f * _s);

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
        float hdrH = ColHdrHPx * _s;
        SpellChrome.DrawHeader(bg, skin, colX, colY, colX + colW, colY + hdrH);

        byte metaCost = _selectedMeta == 0 ? (byte)0 : snap.MetaCost(_selectedMeta);
        int baseLevel = _selectedLevel - metaCost;

        string hdrTitle = _selectedMeta == 0
            ? $"Known Spells (Lv {_selectedLevel})"
            : $"Known (Base Lv {baseLevel} + {MetaMagicDef.ShortTag(_selectedMeta)})";
        float hdrBase = CenterBaseline(colY, hdrH, small);
        UiText.Draw(fg, small, hdrTitle, colX + 6f * _s, hdrBase, Tx, colX + colW - 80f * _s);

        if (!prepared)
        {
            byte left = cv.SpellsPerDayLeft[_selectedLevel];
            string badge = $"{left} casts left";
            float bw = UiText.Measure(small, badge);
            UiText.Draw(fg, small, badge, colX + colW - bw - 6f * _s, hdrBase, left > 0 ? Ok : Tx3, colX + colW - 4f * _s);
        }

        float listY = colY + hdrH;
        float listH = MathF.Max(20f * _s, colH - hdrH);
        SpellChrome.DrawPanel(bg, skin, colX, listY, colX + colW, listY + listH);

        _knownScroll.SetRect(colX, listY, colW, listH);

        if (baseLevel < 0 || baseLevel >= SpellbookSnapshot.MaxLevels)
        {
            _knownScroll.ContentH = 0f;
            _knownScroll.Clamp();
            string msg = $"Requires spell level >= {metaCost}.";
            UiText.Draw(fg, small, msg, colX + 8f * _s, listY + 18f * _s, Tx3, colX + colW - 8f * _s);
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
            bool hov = !_popupOpen && !_dragging && !_knownScroll.Dragging && !_memScroll.Dragging && inView;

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
                alpha: excluded ? 0.65f : 1f,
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
        if (_knownScroll.Overflows)
        {
            float sbX0 = colX + colW - _knownScroll.Width;
            bool sbHot = _knownScroll.Dragging || (!_popupOpen && _knownScroll.OverBar(_mx, _my));
            SpellChrome.DrawScrollbar(bg, skin, sbX0, listY, colX + colW, listY + listH,
                _knownScroll.Offset, listH, _knownScroll.ContentH, sbHot);
        }

        if (shown == 0)
        {
            string msg = _searchUtf8.Length > 0 ? "No matching spells." : "No known spells at this level.";
            UiText.Draw(fg, small, msg, colX + 8f * _s, listY + 18f * _s, Tx3, colX + colW - 8f * _s);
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
        float hdrH = ColHdrHPx * _s;
        SpellChrome.DrawHeader(bg, skin, colX, colY, colX + colW, colY + hdrH);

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
        UiText.Draw(fg, small, $"Memorized ({ready}/{slots.Count})", colX + 6f * _s, hdrBase, Tx, clearX0 - 4f * _s);

        float listY = colY + hdrH;
        float listH = MathF.Max(20f * _s, colH - hdrH);
        SpellChrome.DrawPanel(bg, skin, colX, listY, colX + colW, listY + listH);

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
                Fill(bg, rx0 + 1f, ry0, rx1 - 1f, ry1, SubBg, 0.35f);
                Outline(bg, rx0 + 1f, ry0, rx1 - 1f, ry1, Border, 0.45f);
                string emptyLbl = slot.IsDomain ? "Empty Domain Slot" : "Empty Slot";
                UiText.Draw(fg, small, emptyLbl, rx0 + 8f * _s, CenterBaseline(ry0, rowH, small), Tx3, rx1 - 6f * _s);
                continue;
            }

            SpellInfo info = ResolveSpell(snap, slot.SpellId);
            bool inView = InRect(_mx, _my, rx0, MathF.Max(ry0, listY), rx1, MathF.Min(ry1, listY + listH));
            bool hov = !_popupOpen && !_dragging && !_knownScroll.Dragging && !_memScroll.Dragging && inView;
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
                alpha: rowAlpha,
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
        if (_memScroll.Overflows)
        {
            float sbX0 = colX + colW - _memScroll.Width;
            bool sbHot = _memScroll.Dragging || (!_popupOpen && _memScroll.OverBar(_mx, _my));
            SpellChrome.DrawScrollbar(bg, skin, sbX0, listY, colX + colW, listY + listH,
                _memScroll.Offset, listH, _memScroll.ContentH, sbHot);
        }

        if (slots.Count == 0)
            UiText.Draw(fg, small, "No spell slots at this level.", colX + 8f * _s, listY + 18f * _s, Tx3, colX + colW - 8f * _s);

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
        Fill(bg, x0 + 1f, y0, x1 - 1f, y1, hovered ? Hi : SubBg, hovered ? 0.9f : 0.55f * alpha);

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

    // ---- Right-Click Context Popup ----

    private void OpenContextPopup(
        float x,
        float y,
        uint spellId,
        byte classIdx,
        byte domainLevel,
        byte meta,
        bool spontaneous,
        bool isMemSlot = false,
        byte memSlotIdx = 0,
        bool isReadied = false)
    {
        SpellInfo info = _lastSnap != null ? ResolveSpell(_lastSnap, spellId) : FallbackSpell(spellId);
        _popupOpen = true;
        _popupSpellId = spellId;
        _popupClassIdx = classIdx;
        _popupDomainLevel = domainLevel;
        _popupMeta = meta;
        _popupSpontaneous = spontaneous;
        _popupIsMemSlot = isMemSlot;
        _popupMemSlotIdx = memSlotIdx;
        _popupMemReadied = isReadied;
        _popupSpellName = info.Name;
        _popupW = 196f * _s;
        int itemCount = isMemSlot ? 6 : 5;
        float sepH = isMemSlot ? 4f : 0f;
        _popupH = (22f + 22f * itemCount + sepH + 46f + 12f) * _s;
        _popupX = Window.ClampAxis(x, _popupW, _vw);
        _popupY = Window.ClampAxis(y, _popupH, _vh);
        _tooltip.Cut();
    }

    private void DrawContextPopup(HashSet<uint> exclusions, VertexBatch fg, GlyphAtlas small)
    {
        float pad = 5f * _s;
        float itemH = 22f * _s;

        SpellChrome.DrawFrame(fg, null, _popupX, _popupY, _popupX + _popupW, _popupY + _popupH, 0.98f);
        Outline(fg, _popupX, _popupY, _popupX + _popupW, _popupY + _popupH, Accent);

        float cy = _popupY + pad;
        UiText.Draw(fg, small, _popupSpellName, _popupX + pad + 2f * _s, CenterBaseline(cy, itemH, small), Accent, _popupX + _popupW - pad);
        cy += itemH;
        Fill(fg, _popupX + pad, cy, _popupX + _popupW - pad, cy + 1f, Border);
        cy += 3f * _s;

        DrawPopupItem(fg, small, "Cast Spell", cy, itemH, pad, HitKind.PopupCast);
        cy += itemH;
        DrawPopupItem(fg, small, "Cast on Self", cy, itemH, pad, HitKind.PopupCastSelf);
        cy += itemH;
        DrawPopupItem(fg, small, "Examine Spell", cy, itemH, pad, HitKind.PopupExamine);
        cy += itemH;

        // Quickbar F1..F6 & F7..F12 grid
        UiText.Draw(fg, small, "Assign to Quickbar:", _popupX + pad + 2f * _s, cy + small.Ascent, Tx2, _popupX + _popupW - pad);
        cy += small.LineHeight + 2f * _s;
        float btnGap = 2f * _s;
        float btnW = (_popupW - 2f * pad - 5f * btnGap) / 6f;
        float btnH = 16f * _s;
        for (int row = 0; row < 2; row++)
        {
            for (int col = 0; col < 6; col++)
            {
                int slot = row * 6 + col;
                float bx0 = _popupX + pad + col * (btnW + btnGap);
                float bx1 = bx0 + btnW;
                float by0 = cy + row * (btnH + btnGap);
                float by1 = by0 + btnH;
                bool hov = InRect(_mx, _my, bx0, by0, bx1, by1);
                Fill(fg, bx0, by0, bx1, by1, hov ? Selected : SubBg);
                Outline(fg, bx0, by0, bx1, by1, hov ? Accent : Border);
                string lbl = $"F{slot + 1}";
                float lw = UiText.Measure(small, lbl);
                UiText.Draw(fg, small, lbl, bx0 + (btnW - lw) * 0.5f, CenterBaseline(by0, btnH, small), hov ? Tx : Tx2, bx1);
                _popupHits.Add(new HitRect(HitKind.PopupQbSlot, bx0, by0, bx1, by1, Index: slot));
            }
        }
        cy += 2f * (btnH + btnGap) + 2f * _s;

        DrawPopupItem(fg, small, "Add to Spell Radial", cy, itemH, pad, HitKind.PopupRadial);
        cy += itemH;

        bool isExcluded = exclusions.Contains(_popupSpellId);
        DrawPopupItem(fg, small, isExcluded ? "Un-exclude from Quickcast" : "Exclude from Quickcast", cy, itemH, pad, HitKind.PopupExclude);
        cy += itemH;

        if (_popupIsMemSlot)
        {
            Fill(fg, _popupX + pad, cy, _popupX + _popupW - pad, cy + 1f, Border);
            cy += 3f * _s;
            string forgetLbl = _popupMemReadied ? "Forget Spell (readied!)" : "Forget Spell";
            DrawPopupItem(fg, small, forgetLbl, cy, itemH, pad, HitKind.PopupForget, warn: _popupMemReadied);
            cy += itemH;
        }

        cy += pad;
        _popupH = cy - _popupY;
    }

    private void DrawPopupItem(
        VertexBatch fg,
        GlyphAtlas small,
        string label,
        float y0,
        float h,
        float pad,
        HitKind kind,
        bool warn = false)
    {
        float x0 = _popupX + pad;
        float x1 = _popupX + _popupW - pad;
        bool hov = InRect(_mx, _my, x0, y0, x1, y0 + h);
        if (hov) Fill(fg, x0, y0, x1, y0 + h, Selected);
        ChromeCol col = warn ? Warn : hov ? Tx : Tx2;
        UiText.Draw(fg, small, label, x0 + 4f * _s, CenterBaseline(y0, h, small), col, x1 - 2f * _s);
        _popupHits.Add(new HitRect(kind, x0, y0, x1, y0 + h));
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
        SpellChrome.DrawEdit(bg, skin, x0, y0, x1, y1, focused);

        float textRight = x1 - 5f * _s;
        if (clearButton && value.Length > 0)
        {
            float cw = 16f * _s;
            float cx0 = x1 - cw - 2f * _s;
            bool chov = !_popupOpen && InRect(_mx, _my, cx0, y0 + 2f * _s, x1 - 2f * _s, y1 - 2f * _s);
            if (chov) Fill(fg, cx0, y0 + 2f * _s, x1 - 2f * _s, y1 - 2f * _s, Hi);
            UiText.Draw(fg, small, "x", cx0 + 4f * _s, CenterBaseline(y0, y1 - y0, small), chov ? Tx : Tx2, x1 - 2f * _s);
            _hits.Add(new HitRect(HitKind.SearchClear, cx0, y0, x1, y1));
            textRight = cx0 - 2f * _s;
        }

        float baseY = CenterBaseline(y0, y1 - y0, small);
        float textX = x0 + 5f * _s;
        float availW = MathF.Max(10f, textRight - textX);

        if (value.Length == 0 && !focused)
        {
            UiText.Draw(fg, small, placeholder, textX, baseY, Tx3, textRight);
        }
        else
        {
            int from = UiText.TailFrom(small, value, availW - 4f * _s);
            float endX = UiText.DrawTyped(fg, small, value, from, textX, baseY, Tx, textRight);
            if (focused)
            {
                float cx = MathF.Min(endX + 1f, textRight - 1f);
                Fill(fg, cx, y0 + 3f * _s, cx + 1.5f * _s, y1 - 3f * _s, Accent);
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
        bool hov = enabled && !_popupOpen && InRect(_mx, _my, x0, y0, x1, y1);
        SpellChrome.DrawButton(bg, skin, x0, y0, x1, y1, active: false, hot: hov, alpha: enabled ? 1f : 0.45f);
        float lw = UiText.Measure(small, label);
        float tx = x0 + MathF.Max(4f * _s, (x1 - x0 - lw) * 0.5f);
        ChromeCol col = !enabled ? Tx3 : (forceWarn || (warn && hov)) ? Warn : hov ? Tx : Tx2;
        UiText.Draw(fg, small, label, tx, CenterBaseline(y0, y1 - y0, small), col, x1 - 3f * _s);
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
        bool hov = enabled && !_popupOpen && InRect(_mx, _my, x0, y0, x1, y1);
        SpellChrome.DrawButton(bg, skin, x0, y0, x1, y1, active: on, hot: hov, alpha: enabled ? 1f : 0.45f);
        float lw = UiText.Measure(small, label);
        float tx = x0 + MathF.Max(4f * _s, (x1 - x0 - lw) * 0.5f);
        UiText.Draw(fg, small, label, tx, CenterBaseline(y0, y1 - y0, small), !enabled ? Tx3 : on ? Ok : hov ? Tx : Tx2, x1 - 3f * _s);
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
                OpenContextPopup(x, y, h.SpellId, cv.MultiClassIdx, h.ByteA, h.ByteB, !cv.MemorizesSpells);
                return;
            }
            if (button == ButtonLeft)
            {
                if (cv.MemorizesSpells)
                {
                    int slotIdx = FindEmptySlot(cv, _selectedLevel, h.Flag);
                    if (slotIdx >= 0)
                        OnMemorize?.Invoke(cv.MultiClassIdx, h.SpellId, (byte)slotIdx, h.ByteA, h.ByteB);
                }
                else
                {
                    OnCast?.Invoke(h.SpellId, cv.MultiClassIdx, 0, h.ByteB, true, false);
                }
            }
            return;
        }

        if (h.Kind == HitKind.MemSlot)
        {
            CasterClassView? cv = CurrentClass();
            if (cv == null) return;
            if (button == ButtonRight)
            {
                OpenContextPopup(
                    x, y, h.SpellId, cv.MultiClassIdx, h.ByteA, h.ByteB,
                    spontaneous: false, isMemSlot: true, memSlotIdx: (byte)h.Index, isReadied: h.Flag);
            }
            return;
        }

        if (button != ButtonLeft && h.Kind != HitKind.CycleMem && h.Kind != HitKind.CycleQb)
            return;

        switch (h.Kind)
        {
            case HitKind.Close:
                Open = false;
                _popupOpen = false;
                _searchFocused = false;
                _loadoutNameFocused = false;
                _dragging = false;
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
                }
                break;
            case HitKind.LevelPill:
                if (_selectedLevel != h.Index)
                {
                    _selectedLevel = h.Index;
                    _knownScroll.Reset();
                    _memScroll.Reset();
                }
                break;
            case HitKind.MetaPill:
                _selectedMeta = _selectedMeta == h.ByteA ? (byte)0 : h.ByteA;
                _knownScroll.Reset();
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
                    break;
                }
                _confirmClearLevel = -1;
                CasterClassView? cv = CurrentClass();
                if (cv != null)
                {
                    List<MemSlotItem> slots = cv.Memorized[_selectedLevel];
                    for (int i = 0; i < slots.Count; i++)
                    {
                        if (!slots[i].IsEmpty)
                            OnUnmemorize?.Invoke(cv.MultiClassIdx, (byte)_selectedLevel, slots[i].SlotIdx);
                    }
                }
                break;
            }
        }
    }

    private void HandlePopupClick(float x, float y)
    {
        for (int i = _popupHits.Count - 1; i >= 0; i--)
        {
            HitRect h = _popupHits[i];
            if (!InRect(x, y, h.X0, h.Y0, h.X1, h.Y1)) continue;

            switch (h.Kind)
            {
                case HitKind.PopupCast:
                    OnCast?.Invoke(_popupSpellId, _popupClassIdx, _popupDomainLevel, _popupMeta, _popupSpontaneous, false);
                    break;
                case HitKind.PopupCastSelf:
                    OnCast?.Invoke(_popupSpellId, _popupClassIdx, _popupDomainLevel, _popupMeta, _popupSpontaneous, true);
                    break;
                case HitKind.PopupExamine:
                    OnExamine?.Invoke(_popupSpellId);
                    break;
                case HitKind.PopupQbSlot:
                {
                    long packed = RustHost.SpellPackId(
                        (ushort)_popupSpellId, _popupClassIdx, _popupDomainLevel, _popupMeta, _popupSpontaneous);
                    OnAssignQuickbar?.Invoke(h.Index, packed);
                    break;
                }
                case HitKind.PopupRadial:
                    OnAddToRadial?.Invoke(_popupSpellId, _popupClassIdx, _popupDomainLevel, _popupMeta);
                    break;
                case HitKind.PopupExclude:
                    OnToggleExclude?.Invoke(_popupSpellId);
                    break;
                case HitKind.PopupForget:
                    OnUnmemorize?.Invoke(_popupClassIdx, (byte)_selectedLevel, _popupMemSlotIdx);
                    break;
            }
            _popupOpen = false;
            return;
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
