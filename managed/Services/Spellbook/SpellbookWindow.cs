using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Services.Setup;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Spellbook;

/// <summary>
/// Pure C# UI window for the CX Spellbook: class tabs, memorization loadout dropdown and modal,
/// global live search with cross-level match highlighting, spell-level strip, metamagic bar,
/// prepared two-column / spontaneous single-column spell lists, drag-and-drop, right-click
/// context menu requests, and spell tooltips.
/// </summary>
internal sealed partial class SpellbookWindow
{
    private const float DesignW = 720f;
    private const float DesignH = 520f;
    private const float PadPx = 8f;
    private const float TitleHPx = 26f;
    private const float ClassBarHPx = 24f;
    private const float SearchBarHPx = 22f;
    private const float LevelBarHPx = 30f;
    private const float MetaBarHPx = 22f;
    private const float ColHdrHPx = 22f;
    private const float RowHPx = 28f;
    private const float IconPx = 22f;
    private const float GapPx = 4f;
    private const float WheelRows = 2.5f;
    private const float OpenFadeSec = 0.12f;
    private const double DropPulseHz = 3.2;
    private const int MaxSearchChars = 48;
    private const int MaxLoadoutChars = 32;
    private const string NewLoadoutChoice = "+ New Loadout...";

    private const int ButtonLeft = 1;
    private const int ButtonRight = 3;
    private const int SdlKReturn = 0x0D;        // not-an-offset: SDL keycode
    private const int SdlKEscape = 0x1B;        // not-an-offset: SDL keycode
    private const int SdlKKpEnter = 0x40000058; // not-an-offset: SDL keycode

    private static readonly string[] LevelLabels = { "0", "1", "2", "3", "4", "5", "6", "7", "8", "9" };
    private static readonly string[] HitLabels = BuildHitLabels(32);

    public bool Open { get; set; }
    public float X, Y, W, H;
    public bool Placing => Mover is { Placing: true };
    public bool WantsKeyboard => _searchFocused || _newLoadoutModal || _buffKeyCapture;
    public bool HasOverlay => _loadoutDrop.Open || _newLoadoutModal;
    public int SelectedLevel => _selectedLevel;
    public byte SelectedMeta => _selectedMeta;
    public void CutTooltip() => _tooltip.Cut();

    public Action? OnClose;
    public Action<string>? OnSound;
    public Action<byte, uint, byte, byte, byte>? OnMemorize;
    public Action<byte, byte, byte>? OnUnmemorize;
    public Action<uint, byte, byte, byte, bool, bool>? OnCast;
    public Action<uint>? OnExamine;
    public Action<float, float, SpellContextRequest>? OnContextMenu;
    public Func<float, float, long, bool>? OnDropQuickbar;
    public Action<CasterClassView, string>? OnSaveMemLoadout;
    public Action<CasterClassView, string>? OnApplyMemLoadout;
    public Action<CasterClassView, string>? OnDeleteMemLoadout;
    public Action<float, float>? OnMoved;

    /// <summary>The framework mover the title-bar drag runs on, null until <see cref="AttachFrame"/>: the book decides
    /// what is its title bar and presses it, the frame snaps the move, and the book clamps it to its own viewport.</summary>
    public WindowFrame? Mover { get; private set; }

    /// <summary>Optional resolver for static <see cref="SpellInfo"/> by spell ID; falls back to the snapshot's ready list.</summary>
    public Func<uint, SpellInfo?>? LookupSpell;

    private enum HitKind : byte
    {
        Close,
        ClassTab,
        LoadoutDrop,
        SaveMem,
        ApplyMem,
        DelMem,
        SearchBox,
        SearchClear,
        LevelPill,
        MetaPill,
        ClearLevel,
        KnownRow,
        MemSlot,
        BuffTab,
        BuffSeq,
        BuffNew,
        BuffRun,
        BuffDel,
        BuffUp,
        BuffDown,
        BuffRemove,
        BuffKey,
        BuffAdd,
        BuffRow,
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

    private readonly record struct ModalLayout(
        float CardX0, float CardY0, float CardX1, float CardY1,
        float EditX0, float EditY0, float EditX1, float EditY1,
        float CreateX0, float CreateY0, float CreateX1, float CreateY1,
        float CancelX0, float CancelY0, float CancelX1, float CancelY1);

    private readonly List<HitRect> _hits = new(128);
    private readonly ScrollColumn _knownScroll = new();
    private readonly ScrollColumn _memScroll = new();
    private readonly Tooltip _tooltip = new();
    private readonly Dropdown _loadoutDrop = new();
    private readonly Dictionary<uint, SpellInfo> _fallbackSpells = new();
    private readonly int[] _levelMatches = new int[SpellbookSnapshot.MaxLevels];
    private readonly TextInput _searchInput = new() { MaxLength = MaxSearchChars };
    private readonly TextInput _newLoadoutInput = new() { MaxLength = MaxLoadoutChars };

    private SpellbookSnapshot? _lastSnap;
    private GlyphAtlas? _smallAtlas;
    private float _searchTx0, _searchTclip;

    private int _vw = 1280, _vh = 720;
    private float _s = 1f;
    private bool _positioned;

    private float _mx, _my;
    private int _pressBtn;
    private bool _hasPressed;
    private HitKind _pressedKind;
    private int _pressedIndex;
    private byte _pressedByteA;
    private int _modalPress; // 0 none, 1 create, 2 cancel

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
    private string _dragIcon = "";

    private int _selectedClassIdx;
    private int _selectedLevel;
    private byte _selectedMeta;
    private int _confirmClearLevel = -1;

    private byte[] _searchUtf8 = Array.Empty<byte>();
    private bool _searchFocused;

    private string _activeLoadout = "";
    private string[] _dropChoices = Array.Empty<string>();
    private string _loadedCharKey = "";
    private int _loadedAdoptions;
    private byte _loadedClassId = byte.MaxValue;

    private bool _newLoadoutModal;

    private uint _tipSpellId = uint.MaxValue;
    private byte _tipMeta = byte.MaxValue;
    private int _tipClassLevel = -1;
    private int _tipLabelVer = -1;
    private object _tipKey = new();
    private string _tipText = "";

    // Per-frame zero-alloc display caches (rebuilt only on value/label change)
    private readonly string[] _classTabCache = new string[8];
    private readonly string[] _classTabName = new string[8];
    private readonly byte[] _classTabLevel = new byte[8];
    private readonly bool[] _classTabMem = new bool[8];

    private readonly string[] _levelSubCache = new string[SpellbookSnapshot.MaxLevels];
    private readonly int[] _levelSubA = new int[SpellbookSnapshot.MaxLevels];
    private readonly int[] _levelSubB = new int[SpellbookSnapshot.MaxLevels];
    private readonly byte[] _levelSubKind = new byte[SpellbookSnapshot.MaxLevels];

    private readonly string[] _metaPillCache = new string[7];
    private readonly sbyte[] _metaPillCost = new sbyte[7];
    private int _metaPillLabelVer = -1;

    private string _knownHdrCache = "";
    private int _knownHdrLv = -1;
    private byte _knownHdrMeta = byte.MaxValue;
    private int _knownHdrBase = int.MinValue;
    private int _knownHdrLabelVer = -1;

    private string _castsLeftCache = "";
    private int _castsLeftVal = -1;

    private string _knownRangeMsgCache = "";
    private int _knownRangeMsgCost = int.MinValue;

    private string _memHdrCache = "";
    private int _memHdrReady = -1;
    private int _memHdrTotal = -1;

    private readonly WindowOpenFade _fade = new();
    private long _lastFrameTick;
    private float _openAlpha = 1f;
    private float _bgAlpha = 1f;

    private static string[] BuildHitLabels(int count)
    {
        var arr = new string[count];
        arr[0] = "0";
        if (count > 1) arr[1] = "1 hit";
        for (int i = 2; i < count; i++)
            arr[i] = $"{i} hits";
        return arr;
    }

    private static string FormatHitCount(int matches)
        => (uint)matches < (uint)HitLabels.Length ? HitLabels[matches] : $"{matches} hits";

    public void NotifyOpened()
    {
        long now = Stopwatch.GetTimestamp();
        _fade.Start(now);
        _lastFrameTick = now;
        _positioned = false;   // the window layout may have changed, or the window been put back, since it was last open
        _loadoutDrop.Close();
        _newLoadoutModal = false;
        _newLoadoutInput.Clear();
        _loadedCharKey = "";
        _loadedClassId = byte.MaxValue;
    }

    public void Layout(int vw, int vh, float scale)
    {
        _vw = Math.Max(1, vw);
        _vh = Math.Max(1, vh);
        _s = Math.Clamp(scale, 0.5f, 3.5f);

        W = MathF.Min(DesignW * _s, MathF.Max(260f, _vw - 16f));
        H = MathF.Min(DesignH * _s, MathF.Max(220f, _vh - 16f));

        if (SpellbookKnobs.BookPlacement.IsPlaced || !_positioned)
        {
            SpellbookKnobs.BookPlacement.EnsureAnchored(_vw, _vh, W, H);
            SpellbookKnobs.BookPlacement.ResolvePosition(_vw, _vh, W, H,
                SetupKnobs.LikeGame ? 0f : MathF.Floor(MathF.Max(0f, (_vw - W) * 0.5f)),
                SetupKnobs.LikeGame ? 0f : MathF.Floor(MathF.Max(0f, (_vh - H) * 0.5f)),
                out X, out Y);
            _positioned = true;
        }
        else
        {
            X = Window.ClampAxis(X, W, _vw);
            Y = Window.ClampAxis(Y, H, _vh);
        }
        SyncMoverRect();

        _knownScroll.Scale = _s;
        _memScroll.Scale = _s;
        _buffScroll.Scale = _s;
        _loadoutDrop.List.Scale = _s;
    }

    public bool Contains(float px, float py)
    {
        if (!Open) return false;
        if (_newLoadoutModal) return true;
        return InRect(px, py, X, Y, X + W, Y + H) || _loadoutDrop.Contains(px, py);
    }

    public bool DragIcon(out SpellIconQuad quad)
    {
        if (Open && _buffDragActive && _buffDragIcon.Length > 0)
        {
            float sz = 28f * _s;
            quad = new SpellIconQuad(_buffDragIcon, _mx - sz * 0.5f, _my - sz * 0.5f, sz, sz, 0.92f, Meta: _buffDragMeta);
            return true;
        }
        if (Open && _dragActive && !string.IsNullOrEmpty(_dragIcon))
        {
            float sz = 28f * _s;
            quad = new SpellIconQuad(_dragIcon, _mx - sz * 0.5f, _my - sz * 0.5f, sz, sz, 0.92f, Meta: _dragMeta);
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

        if (_newLoadoutModal)
        {
            if (!down)
            {
                if (button == ButtonLeft)
                {
                    int mp = _modalPress;
                    _modalPress = 0;
                    _newLoadoutInput.MouseUp();
                    ModalLayout ml = ComputeModalLayout();
                    if (mp == 1 && InRect(x, y, ml.CreateX0, ml.CreateY0, ml.CreateX1, ml.CreateY1))
                        CommitNewLoadoutModal();
                    else if (mp == 2 && InRect(x, y, ml.CancelX0, ml.CancelY0, ml.CancelX1, ml.CancelY1))
                        CancelNewLoadoutModal();
                }
                return true;
            }
            if (button == ButtonLeft)
            {
                ModalLayout ml = ComputeModalLayout();
                if (InRect(x, y, ml.EditX0, ml.EditY0, ml.EditX1, ml.EditY1))
                    _newLoadoutInput.MouseDown(_smallAtlas, ml.EditX0 + 6f * _s, ml.EditX1 - 6f * _s, x, doubleClick: UiHost.Clicks >= 2);
                else if (InRect(x, y, ml.CreateX0, ml.CreateY0, ml.CreateX1, ml.CreateY1))
                    _modalPress = 1;
                else if (InRect(x, y, ml.CancelX0, ml.CancelY0, ml.CancelX1, ml.CancelY1))
                    _modalPress = 2;
                else if (!InRect(x, y, ml.CardX0, ml.CardY0, ml.CardX1, ml.CardY1))
                    CancelNewLoadoutModal();
            }
            return true;
        }

        if (_loadoutDrop.Open)
        {
            if (!down)
            {
                _loadoutDrop.MouseUp();
                return true;
            }
            if (button == ButtonLeft)
            {
                _loadoutDrop.MouseDown(x, y, out int picked);
                if (picked >= 0 && picked < _dropChoices.Length)
                {
                    if (picked == _dropChoices.Length - 1 && _dropChoices[picked] == NewLoadoutChoice)
                    {
                        OpenNewLoadoutModal();
                    }
                    else
                    {
                        _activeLoadout = _dropChoices[picked];
                        OnSound?.Invoke(SpellSounds.Button);
                    }
                }
            }
            else
            {
                _loadoutDrop.Close();
            }
            return true;
        }

        if (!down)
        {
            bool handled = false;
            if (_pressBtn == button)
            {
                _pressBtn = 0;
                handled = true;
            }
            if (button == ButtonLeft)
            {
                _hasPressed = false;
                if (_buffDragArmed || _buffDragActive)
                {
                    bool drop = _buffDragActive;
                    int from = _buffDragFrom;
                    _buffDragArmed = false;
                    _buffDragActive = false;
                    if (drop) HandleBuffDrop(x, y, from);
                    CancelBuffDrag();
                    return true;
                }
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
                if (Mover is { Active: true } mover)
                {
                    mover.Release();
                    handled = true;
                }
                if (_knownScroll.MouseUp()) handled = true;
                if (_memScroll.MouseUp()) handled = true;
                if (_buffScroll.MouseUp()) handled = true;
                if (_searchInput.Dragging) { _searchInput.MouseUp(); handled = true; }
            }
            return handled;
        }

        if (!InRect(x, y, X, Y, X + W, Y + H))
        {
            _searchFocused = false;
            _confirmClearLevel = -1;
            return false;
        }

        _tooltip.Cut();
        _pressBtn = button;

        if (button == ButtonLeft)
        {
            if (_knownScroll.MouseDown(x, y) || _memScroll.MouseDown(x, y) || _buffScroll.MouseDown(x, y))
            {
                _confirmClearLevel = -1;
                return true;
            }
        }

        for (int i = _hits.Count - 1; i >= 0; i--)
        {
            HitRect h = _hits[i];
            if (!InRect(x, y, h.X0, h.Y0, h.X1, h.Y1)) continue;
            if (button == ButtonLeft)
            {
                _hasPressed = true;
                _pressedKind = h.Kind;
                _pressedIndex = h.Index;
                _pressedByteA = h.ByteA;
            }
            HandleHit(h, button, x, y);
            return true;
        }

        _searchFocused = false;
        _confirmClearLevel = -1;

        if (button == ButtonLeft && y < Y + TitleHPx * _s)
        {
            SyncMoverRect();
            Mover?.Press(x, y);
        }
        return true;
    }

    public bool MouseMove(float x, float y)
    {
        _mx = x;
        _my = y;
        if (!Open) return false;

        if (_newLoadoutModal)
        {
            if (_newLoadoutInput.Dragging)
            {
                ModalLayout ml = ComputeModalLayout();
                _newLoadoutInput.MouseMove(_smallAtlas, ml.EditX0 + 6f * _s, ml.EditX1 - 6f * _s, x);
            }
            return true;
        }

        if (_loadoutDrop.Open)
        {
            _loadoutDrop.MouseMove(x, y);
            return true;
        }

        if (_searchInput.Dragging)
        {
            _searchInput.MouseMove(_smallAtlas, _searchTx0, _searchTclip, x);
            return true;
        }

        if (_buffDragArmed && !_buffDragActive)
        {
            float bdx = x - _buffDragX, bdy = y - _buffDragY, bt = 5f * _s;
            if (bdx * bdx + bdy * bdy > bt * bt)
            {
                _buffDragActive = true;
                _tooltip.Cut();
            }
        }
        if (_buffDragActive) return true;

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
        if (_dragActive) return Contains(x, y);

        if (Mover is { Active: true } mover)
        {
            mover.Motion(x, y);
            X = Window.ClampAxis(mover.Window.X, W, _vw);
            Y = Window.ClampAxis(mover.Window.Y, H, _vh);
            SyncMoverRect();
            return true;
        }

        if (_knownScroll.MouseMove(x, y) || _memScroll.MouseMove(x, y) || _buffScroll.MouseMove(x, y))
            return true;

        return Contains(x, y);
    }

    public bool MouseWheel(float dy)
    {
        if (!Open) return false;
        if (_newLoadoutModal) return true;

        if (_loadoutDrop.Open)
        {
            int dropNotch = dy > 0f ? 1 : dy < 0f ? -1 : 0;
            if (dropNotch != 0) _loadoutDrop.MouseWheel(dropNotch);
            return true;
        }

        if (!InRect(_mx, _my, X, Y, X + W, Y + H)) return false;

        int notch = dy > 0f ? 1 : dy < 0f ? -1 : 0;
        if (notch == 0) return true;
        float step = RowHPx * _s * WheelRows;
        bool smooth = SpellbookKnobs.Anim.V && UiMotion.SmoothScroll;
        if (_knownScroll.Contains(_mx, _my))
        {
            _knownScroll.Smooth = smooth;
            _knownScroll.MouseWheel(notch, step);
            return true;
        }
        if (_memScroll.Contains(_mx, _my))
        {
            _memScroll.Smooth = smooth;
            _memScroll.MouseWheel(notch, step);
            return true;
        }
        if (_buffScroll.Contains(_mx, _my))
        {
            _buffScroll.Smooth = smooth;
            _buffScroll.MouseWheel(notch, step);
            return true;
        }
        return true;
    }

    public bool Key(int sdlKey, int sdlMods)
    {
        if (!Open) return false;

        if (_buffKeyCapture && BuffKeyCaptureKey(sdlKey, sdlMods)) return true;

        if (_newLoadoutModal)
        {
            if (sdlKey == SdlKEscape)
            {
                CancelNewLoadoutModal();
                return true;
            }
            if (sdlKey is SdlKReturn or SdlKKpEnter)
            {
                CommitNewLoadoutModal();
                return true;
            }
            _newLoadoutInput.Key((uint)sdlKey, sdlMods, out _);
            return true;
        }

        if (_loadoutDrop.Open && sdlKey == SdlKEscape)
        {
            _loadoutDrop.Close();
            return true;
        }

        if (sdlKey == SdlKEscape)
        {
            if (_dragActive || _dragArmed || _buffDragActive || _buffDragArmed)
            {
                _dragArmed = false;
                _dragActive = false;
                CancelBuffDrag();
                return true;
            }
            if (_searchFocused)
            {
                _searchFocused = false;
                return true;
            }
            CloseInternal();
            return true;
        }

        if (_searchFocused)
        {
            if (sdlKey is SdlKReturn or SdlKKpEnter)
            {
                _searchFocused = false;
                return true;
            }
            if (_searchInput.Key((uint)sdlKey, sdlMods, out bool changed) && changed)
                OnSearchChanged();
            return true;
        }

        return false;
    }

    public void Type(string text)
    {
        if (!Open || string.IsNullOrEmpty(text)) return;

        if (_newLoadoutModal)
        {
            _newLoadoutInput.Insert(text);
            return;
        }

        if (_searchFocused && _searchInput.Insert(text))
            OnSearchChanged();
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
            _loadoutDrop.Close();
            _newLoadoutModal = false;
            _buffKeyCapture = false;
            _lastFrameTick = 0;
            return;
        }

        _lastSnap = snap;
        _hits.Clear();
        _knownColRect = default;
        _memColRect = default;
        _knownScroll.Native = skin != null;
        _memScroll.Native = skin != null;
        _buffScroll.Native = skin != null;

        long now = Stopwatch.GetTimestamp();
        float dt = _lastFrameTick != 0
            ? Math.Clamp((float)((double)(now - _lastFrameTick) / Stopwatch.Frequency), 0f, 0.1f)
            : 0f;
        _lastFrameTick = now;
        bool anim = SpellbookKnobs.Anim.V && UiMotion.Enabled;
        bool smoothScroll = anim && UiMotion.SmoothScroll;
        _knownScroll.Smooth = smoothScroll;
        _memScroll.Smooth = smoothScroll;
        _knownScroll.TickSmooth(dt);
        _memScroll.TickSmooth(dt);
        _buffScroll.Smooth = smoothScroll;
        _buffScroll.TickSmooth(dt);

        _openAlpha = _fade.Tick(now, OpenFadeSec, anim);
        _bgAlpha = Math.Clamp(SpellbookKnobs.Opacity.V, 0.25f, 1f) * _openAlpha;

        float pad = PadPx * _s;
        float gap = GapPx * _s;

        // Window frame
        SpellChrome.DrawFrame(bg, skin, X, Y, X + W, Y + H, _bgAlpha);

        // Row 1: Title bar
        float titleH = TitleHPx * _s;
        DrawTitleBar(skin, bg, fg, text, titleH, pad, gap);

        float curY = Y + titleH + gap;
        if (snap.Classes.Count == 0)
        {
            // No class casts spells: the book is its Buffs tab, where feats and spell-like abilities still sequence.
            ShowBuffTab(true);
            float tabH = ClassBarHPx * _s;
            DrawBuffTabPill(skin, bg, fg, small, X + pad, curY, tabH, X + W - pad, CenterBaseline(curY, tabH, small),
                5f * _s, MathF.Max(1f, 1.25f * _s));
            bool hoveredRow = DrawBuffsTab(snap, skin, bg, fg, text, small, icons, curY + tabH + gap, pad, gap);
            if (!hoveredRow || Placing || HasOverlay)
                _tooltip.Leave();
            return;
        }

        if (_selectedClassIdx < 0 || _selectedClassIdx >= snap.Classes.Count)
            _selectedClassIdx = 0;
        CasterClassView cv = snap.Classes[_selectedClassIdx];
        _selectedLevel = Math.Clamp(_selectedLevel, 0, SpellbookSnapshot.MaxLevels - 1);
        if (_selectedMeta != 0 && (!MetaMagicDef.IsValidSingle(_selectedMeta) || (snap.OwnedMetaMask & _selectedMeta) == 0))
            _selectedMeta = 0;

        SyncActiveLoadout(snap, cv);
        if (!cv.MemorizesSpells && _loadoutDrop.Open)
            _loadoutDrop.Close();

        // Row 2: Class tabs + Loadout Dropdown bar
        float classH = ClassBarHPx * _s;
        DrawClassAndLoadoutBar(snap, cv, skin, bg, fg, small, curY, classH, pad, gap);
        curY += classH + gap;

        if (_buffTab)
        {
            bool hoveredStep = DrawBuffsTab(snap, skin, bg, fg, text, small, icons, curY, pad, gap);
            if (!hoveredStep || Placing || HasOverlay)
                _tooltip.Leave();
            return;
        }
        _buffScroll.SetRect(0f, 0f, 0f, 0f);

        // Row 3: Global Search bar (above spell level strip)
        float searchH = SearchBarHPx * _s;
        DrawSearchBar(skin, bg, fg, small, curY, searchH, pad);
        curY += searchH + gap;

        // Row 4: Spell Level strip (0-9) with Global Search Highlighting
        ComputeLevelMatches(snap, cv);
        float levelH = LevelBarHPx * _s;
        DrawLevelStrip(cv, skin, bg, fg, small, curY, levelH, pad, gap);
        curY += levelH + gap;

        // Row 5: Metamagic bar
        float metaH = MetaBarHPx * _s;
        DrawMetaStrip(snap, skin, bg, fg, small, curY, metaH, pad, gap);
        curY += metaH + gap + 2f * _s;

        // Row 6: Known Spells | Memorized spell lists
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
            float pulse = anim ? 0.55f + 0.45f * (0.5f + 0.5f * MathF.Sin(phase)) : 0.95f;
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

        if (!hoveredSpell || Placing || _dragActive || HasOverlay)
            _tooltip.Leave();
    }

    public void DrawOverlay(Skin? skin, VertexBatch b, GlyphAtlas text, GlyphAtlas small, int vw, int vh)
    {
        if (!Open) return;
        _vw = Math.Max(1, vw);
        _vh = Math.Max(1, vh);

        if (_loadoutDrop.Open)
        {
            _loadoutDrop.List.Scale = _s;
            _loadoutDrop.Draw(b, small, small.Ascent, C(PanelBg), C(Selected), Tx, skin);
        }

        if (_newLoadoutModal)
        {
            DrawNewLoadoutModal(skin, b, text, small);
        }
    }

    public void DrawTooltip(VertexBatch batch, GlyphAtlas small, int vw, int vh, Skin? skin)
    {
        if (!Open || HasOverlay) return;
        _tooltip.DrawThemed(batch, small, skin, vw, vh);
    }

    // ---- Chrome & Strip Drawing ----

    private void DrawTitleBar(Skin? skin, VertexBatch bg, VertexBatch fg, GlyphAtlas text, float titleH, float pad, float gap)
    {
        SpellChrome.DrawHeader(bg, skin, X, Y, X + W, Y + titleH, _bgAlpha);

        float btnH = titleH - 6f * _s;
        float btnY0 = Y + 3f * _s;
        float btnY1 = btnY0 + btnH;

        float closeW = 22f * _s;
        float closeX1 = X + W - pad * 0.5f;
        float closeX0 = closeX1 - closeW;
        bool closeHot = !_dragActive && !HasOverlay && InRect(_mx, _my, closeX0, btnY0, closeX1, btnY1);
        bool closePressed = closeHot && IsPressed(HitKind.Close);
        if (_openAlpha > 0.1f)
            SpellChrome.DrawClose(bg, skin, text, closeX0, btnY0, closeX1, btnY1, closeHot, _openAlpha, closePressed);
        _hits.Add(new HitRect(HitKind.Close, closeX0, btnY0, closeX1, btnY1));

        float baseY = CenterBaseline(Y, titleH, text);
        UiText.Draw(fg, text, "Spellbook", X + pad, baseY, Tx, closeX0 - gap, _openAlpha);
    }

    private void DrawClassAndLoadoutBar(
        SpellbookSnapshot snap,
        CasterClassView activeClass,
        Skin? skin,
        VertexBatch bg,
        VertexBatch fg,
        GlyphAtlas small,
        float y0,
        float h,
        float pad,
        float gap)
    {
        float xLeft = X + pad;
        float xRight = X + W - pad;
        float baseY = CenterBaseline(y0, h, small);
        float bracketArm = 5f * _s;
        float bracketThick = MathF.Max(1f, 1.25f * _s);

        float tabsMaxX = xRight;

        if (!_buffTab && activeClass.MemorizesSpells)
        {
            float delW = UiText.Measure(small, "Del") + 10f * _s;
            float appW = UiText.Measure(small, "Apply") + 10f * _s;
            float savW = UiText.Measure(small, "Save") + 10f * _s;
            float dropW = Math.Clamp(132f * _s, 84f * _s, MathF.Max(84f * _s, (xRight - xLeft) * 0.30f));

            float delX1 = xRight;
            float delX0 = delX1 - delW;
            float appX1 = delX0 - gap;
            float appX0 = appX1 - appW;
            float savX1 = appX0 - gap;
            float savX0 = savX1 - savW;
            float dropX1 = savX0 - gap;
            float dropX0 = dropX1 - dropW;

            tabsMaxX = MathF.Max(xLeft + 60f * _s, dropX0 - gap * 2f);
            if (dropX0 < tabsMaxX + gap)
                dropX0 = tabsMaxX + gap;

            if (dropX1 > dropX0 + 24f * _s)
            {
                bool dropOpen = _loadoutDrop.Open;
                bool dropHot = !_dragActive && !HasOverlay && InRect(_mx, _my, dropX0, y0, dropX1, y0 + h);
                bool dropPressed = dropHot && IsPressed(HitKind.LoadoutDrop);
                SpellChrome.DrawButton(bg, skin, dropX0, y0, dropX1, y0 + h, active: dropOpen, hot: dropHot, alpha: _bgAlpha, pressed: dropPressed);

                float po = UiChrome.PressOffset(dropPressed);
                string arrow = small.TryGet('▾', out _) ? "▾" : "v";
                float arrowW = UiText.Measure(small, arrow);
                float arrowX = dropX1 - arrowW - 5f * _s;
                UiText.Draw(fg, small, arrow, arrowX + po, baseY + po, dropOpen ? Hi : dropHot ? Tx : Tx2, dropX1 - 2f * _s, _openAlpha);

                string dropLabel = _activeLoadout.Length > 0 ? _activeLoadout : "(none)";
                ChromeCol dropCol = dropOpen ? Hi : _activeLoadout.Length > 0 ? Tx : Tx3;
                UiText.Draw(fg, small, dropLabel, dropX0 + 6f * _s + po, baseY + po, dropCol, arrowX - 3f * _s, _openAlpha);

                _hits.Add(new HitRect(HitKind.LoadoutDrop, dropX0, y0, dropX1, y0 + h));
            }

            bool hasActive = _activeLoadout.Length > 0;
            DrawButton(skin, bg, fg, small, savX0, y0, savX1, y0 + h, "Save", HitKind.SaveMem, enabled: true);
            DrawButton(skin, bg, fg, small, appX0, y0, appX1, y0 + h, "Apply", HitKind.ApplyMem, enabled: hasActive, clickWhenDisabled: true);
            DrawButton(skin, bg, fg, small, delX0, y0, delX1, y0 + h, "Del", HitKind.DelMem, enabled: hasActive, warn: true, clickWhenDisabled: true);
        }

        float x = xLeft;
        for (int i = 0; i < snap.Classes.Count; i++)
        {
            CasterClassView cv = snap.Classes[i];
            string label = FormatClassTab(i, cv);
            float pw = UiText.Measure(small, label) + 14f * _s;
            if (x + pw > tabsMaxX && i > 0) break;
            float x1 = MathF.Min(x + pw, tabsMaxX);

            bool sel = !_buffTab && i == _selectedClassIdx;
            bool hov = !_dragActive && !HasOverlay && InRect(_mx, _my, x, y0, x1, y0 + h);
            bool pressed = hov && IsPressed(HitKind.ClassTab, index: i);
            SpellChrome.DrawTab(bg, skin, x, y0, x1, y0 + h, active: sel, hot: hov, alpha: _bgAlpha, pressed: pressed);
            if (sel)
                SpellChrome.DrawBrackets(fg, x, y0, x1, y0 + h, bracketArm, bracketThick, Accent, 0.85f * _openAlpha);
            ChromeCol tabCol = sel ? Hi : hov ? Tx : Tx2;
            float po = UiChrome.PressOffset(pressed);
            UiText.Draw(fg, small, label, x + 7f * _s + po, baseY + po, tabCol, x1 - 4f * _s, _openAlpha);
            _hits.Add(new HitRect(HitKind.ClassTab, x, y0, x1, y0 + h, Index: i));
            x = x1 + gap;
        }
        DrawBuffTabPill(skin, bg, fg, small, x, y0, h, tabsMaxX, baseY, bracketArm, bracketThick);
    }

    private void DrawSearchBar(Skin? skin, VertexBatch bg, VertexBatch fg, GlyphAtlas small, float y0, float h, float pad)
    {
        _smallAtlas = small;
        float x0 = X + pad;
        float x1 = X + W - pad;
        float y1 = y0 + h;

        if (_openAlpha > 0.1f)
            SpellChrome.DrawEdit(bg, skin, x0, y0, x1, y1, _searchFocused, _bgAlpha);

        float textRight = x1 - 5f * _s;
        if (_searchInput.Length > 0)
        {
            float cw = 16f * _s;
            float cx0 = x1 - cw - 2f * _s;
            bool chov = !_dragActive && !HasOverlay && InRect(_mx, _my, cx0, y0 + 2f * _s, x1 - 2f * _s, y1 - 2f * _s);
            if (chov)
            {
                Fill(fg, cx0, y0 + 2f * _s, x1 - 2f * _s, y1 - 2f * _s, Selected, 0.45f * _openAlpha);
                Outline(fg, cx0, y0 + 2f * _s, x1 - 2f * _s, y1 - 2f * _s, Accent2, 0.6f * _openAlpha);
            }
            UiText.Draw(fg, small, "x", cx0 + 4f * _s, CenterBaseline(y0, h, small), chov ? Hi : Tx2, x1 - 2f * _s, _openAlpha);
            _hits.Add(new HitRect(HitKind.SearchClear, cx0, y0, x1, y1));
            textRight = cx0 - 2f * _s;
        }

        float baseY = CenterBaseline(y0, h, small);
        float textX = x0 + 6f * _s;
        _searchTx0 = textX;
        _searchTclip = textRight;

        _searchInput.Draw(fg, small, textX, textRight, y0, y1, baseY, _openAlpha, _searchFocused, "Search spells...");

        _hits.Add(new HitRect(HitKind.SearchBox, x0, y0, textRight, y1));
    }

    private void DrawLevelStrip(CasterClassView cv, Skin? skin, VertexBatch bg, VertexBatch fg, GlyphAtlas small, float y0, float h, float pad, float gap)
    {
        float innerW = W - 2f * pad;
        float cellW = (innerW - gap * 9f) / 10f;
        float bracketArm = 5f * _s;
        float bracketThick = MathF.Max(1f, 1.25f * _s);
        bool searching = _searchInput.Length > 0;

        for (int lv = 0; lv < SpellbookSnapshot.MaxLevels; lv++)
        {
            float x0 = X + pad + lv * (cellW + gap);
            float x1 = x0 + cellW;

            int total = cv.Memorized[lv].Count;
            int ready = 0;
            if (cv.MinAbilityMet[lv])
            {
                for (int i = 0; i < total; i++)
                {
                    MemSlotItem slot = cv.Memorized[lv][i];
                    if (!slot.IsEmpty && slot.Readied) ready++;
                }
            }
            int knownCount = cv.Known[lv].Count;
            byte left = cv.MinAbilityMet[lv] ? cv.SpellsPerDayLeft[lv] : (byte)0;
            bool hasSlots = cv.MinAbilityMet[lv] || total > 0 || knownCount > 0 || left > 0;

            int matches = searching ? _levelMatches[lv] : 0;
            bool searchHit = searching && matches > 0;
            bool searchDim = searching && matches == 0;

            bool sel = lv == _selectedLevel;
            bool hov = !_dragActive && !HasOverlay && InRect(_mx, _my, x0, y0, x1, y0 + h);
            bool pressed = hov && IsPressed(HitKind.LevelPill, index: lv);

            float pillAlpha = sel ? 1f : searchHit ? 1f : searchDim ? 0.42f : hasSlots ? 1f : 0.45f;
            SpellChrome.DrawTab(bg, skin, x0, y0, x1, y0 + h, active: sel, hot: hov, alpha: pillAlpha * _bgAlpha, pressed: pressed);

            if (searchHit && !sel)
            {
                Fill(bg, x0 + 1f, y0 + 1f, x1 - 1f, y0 + h - 1f, Selected, 0.30f * _openAlpha);
                Outline(fg, x0, y0, x1, y0 + h, Accent, 0.90f * _openAlpha);
                SpellChrome.DrawBrackets(fg, x0, y0, x1, y0 + h, bracketArm, bracketThick, Accent, 0.95f * _openAlpha);
            }
            else if (sel)
            {
                if (searchHit)
                    Outline(fg, x0, y0, x1, y0 + h, Accent, 0.90f * _openAlpha);
                SpellChrome.DrawBrackets(fg, x0, y0, x1, y0 + h, bracketArm, bracketThick, Accent, 0.90f * _openAlpha);
            }

            float textAlpha = (searchDim && !sel ? 0.42f : 1f) * _openAlpha;
            float po = UiChrome.PressOffset(pressed);

            string lvStr = LevelLabels[lv];
            float lvW = UiText.Measure(small, lvStr);
            float topBase = y0 + 2f * _s + small.Ascent;
            ChromeCol lvCol = sel ? Hi : searchHit ? Hi : hasSlots ? Tx : Tx3;
            UiText.Draw(fg, small, lvStr, x0 + (cellW - lvW) * 0.5f + po, topBase + po, lvCol, x1 - 2f, textAlpha);

            string sub = searchHit
                ? FormatHitCount(matches)
                : cv.MemorizesSpells
                    ? (total > 0 ? FormatLevelMemSub(lv, ready, total) : "-")
                    : (cv.MinAbilityMet[lv] && (left > 0 || knownCount > 0) ? FormatLevelSpontSub(lv, left) : "-");
            float subW = UiText.Measure(small, sub);
            float botBase = y0 + h - 3f * _s;
            ChromeCol subCol = sel
                ? (searchHit ? Hi : Tx)
                : searchHit
                    ? Accent
                    : hasSlots ? Tx2 : Tx3;
            float subAlpha = sel ? (searchHit ? 1f : 0.95f) * _openAlpha : textAlpha;
            UiText.Draw(fg, small, sub, x0 + (cellW - subW) * 0.5f + po, botBase + po, subCol, x1 - 2f, subAlpha);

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

            sbyte cost = i == 0 ? (sbyte)0 : snap.MetaCosts[i];
            int reqBase = _selectedLevel - cost;
            bool canUse = reqBase >= 0 && reqBase < SpellbookSnapshot.MaxLevels;
            string label = FormatMetaPill(i, cost);
            float pw = UiText.Measure(small, label) + 12f * _s;
            if (x + pw > maxX && i > 0) break;
            float x1 = MathF.Min(x + pw, maxX);

            bool sel = _selectedMeta == bit;
            bool hov = (canUse || sel) && !_dragActive && !HasOverlay && InRect(_mx, _my, x, y0, x1, y0 + h);
            bool pressed = hov && IsPressed(HitKind.MetaPill, byteA: bit);
            SpellChrome.DrawTab(bg, skin, x, y0, x1, y0 + h, active: sel, hot: hov, alpha: (sel || canUse ? 1f : 0.45f) * _bgAlpha, pressed: pressed);
            if (sel)
                SpellChrome.DrawBrackets(fg, x, y0, x1, y0 + h, bracketArm, bracketThick, Accent, 0.85f * _openAlpha);
            ChromeCol metaCol = sel ? Hi : !canUse ? Tx3 : hov ? Tx : Tx2;
            float po = UiChrome.PressOffset(pressed);
            UiText.Draw(fg, small, label, x + 6f * _s + po, baseY + po, metaCol, x1 - 4f * _s, _openAlpha);

            if (canUse || sel)
                _hits.Add(new HitRect(HitKind.MetaPill, x, y0, x1, y0 + h, ByteA: bit));
            x = x1 + gap;
        }
    }

    // ---- Modal Overlay ----

    private ModalLayout ComputeModalLayout()
    {
        float cw = MathF.Min(280f * _s, MathF.Max(180f * _s, W - 24f * _s));
        float ch = 114f * _s;
        float cx0 = MathF.Floor(Math.Clamp(X + (W - cw) * 0.5f, 8f, MathF.Max(8f, _vw - cw - 8f)));
        float cy0 = MathF.Floor(Math.Clamp(Y + (H - ch) * 0.5f, 8f, MathF.Max(8f, _vh - ch - 8f)));
        float cx1 = cx0 + cw;
        float cy1 = cy0 + ch;

        float pad = 12f * _s;
        float ex0 = cx0 + pad;
        float ex1 = cx1 - pad;
        float ey0 = cy0 + 36f * _s;
        float ey1 = ey0 + 26f * _s;

        float btnH = 24f * _s;
        float btnGap = 8f * _s;
        float btnW = MathF.Min(78f * _s, (cw - pad * 2f - btnGap) * 0.5f);
        float btnY1 = cy1 - 12f * _s;
        float btnY0 = btnY1 - btnH;

        float cancelX1 = cx1 - pad;
        float cancelX0 = cancelX1 - btnW;
        float createX1 = cancelX0 - btnGap;
        float createX0 = createX1 - btnW;

        return new ModalLayout(
            cx0, cy0, cx1, cy1,
            ex0, ey0, ex1, ey1,
            createX0, btnY0, createX1, btnY1,
            cancelX0, btnY0, cancelX1, btnY1);
    }

    private void DrawNewLoadoutModal(Skin? skin, VertexBatch b, GlyphAtlas text, GlyphAtlas small)
    {
        ModalLayout ml = ComputeModalLayout();

        // Scrim around the modal card (4 non-overlapping strips so native skin frames stay un-darkened)
        float sx0 = X, sy0 = Y, sx1 = X + W, sy1 = Y + H;
        float ix0 = Math.Clamp(ml.CardX0, sx0, sx1);
        float ix1 = Math.Clamp(ml.CardX1, sx0, sx1);
        float iy0 = Math.Clamp(ml.CardY0, sy0, sy1);
        float iy1 = Math.Clamp(ml.CardY1, sy0, sy1);
        if (iy0 > sy0) Fill(b, sx0, sy0, sx1, iy0, PanelBg, 0.58f);
        if (iy1 < sy1) Fill(b, sx0, iy1, sx1, sy1, PanelBg, 0.58f);
        if (ix0 > sx0 && iy1 > iy0) Fill(b, sx0, iy0, ix0, iy1, PanelBg, 0.58f);
        if (ix1 < sx1 && iy1 > iy0) Fill(b, ix1, iy0, sx1, iy1, PanelBg, 0.58f);

        float modalAlpha = Math.Clamp(SpellbookKnobs.Opacity.V, 0.25f, 1f);
        SpellChrome.DrawFrame(b, skin, ml.CardX0, ml.CardY0, ml.CardX1, ml.CardY1, modalAlpha);
        SpellChrome.DrawBrackets(b, ml.CardX0, ml.CardY0, ml.CardX1, ml.CardY1, 10f * _s, MathF.Max(1.5f, 1.5f * _s), Accent, 0.92f);

        float pad = 12f * _s;
        UiText.Draw(b, text, _modalForBuff ? "New Buff Sequence" : "New Loadout", ml.CardX0 + pad, ml.CardY0 + 10f * _s + text.Ascent, Hi, ml.CardX1 - pad);

        SpellChrome.DrawEdit(b, skin, ml.EditX0, ml.EditY0, ml.EditX1, ml.EditY1, focused: true, alpha: modalAlpha);
        _smallAtlas = small;
        float textX = ml.EditX0 + 6f * _s;
        float textRight = ml.EditX1 - 6f * _s;
        float editBase = CenterBaseline(ml.EditY0, ml.EditY1 - ml.EditY0, small);
        _newLoadoutInput.Draw(b, small, textX, textRight, ml.EditY0, ml.EditY1, editBase, 1f, focused: true, _modalForBuff ? "Enter sequence name..." : "Enter loadout name...");

        bool hasName = !string.IsNullOrWhiteSpace(_newLoadoutInput.Text);
        bool createHot = InRect(_mx, _my, ml.CreateX0, ml.CreateY0, ml.CreateX1, ml.CreateY1);
        bool cancelHot = InRect(_mx, _my, ml.CancelX0, ml.CancelY0, ml.CancelX1, ml.CancelY1);
        bool createPressed = hasName && createHot && _modalPress == 1;
        bool cancelPressed = cancelHot && _modalPress == 2;

        SpellChrome.DrawButton(b, skin, ml.CreateX0, ml.CreateY0, ml.CreateX1, ml.CreateY1,
            active: hasName && createHot, hot: createHot, alpha: hasName ? 1f : 0.60f, pressed: createPressed);
        float cpo = UiChrome.PressOffset(createPressed);
        float createLw = UiText.Measure(small, "Create");
        ChromeCol createCol = !hasName ? Tx3 : createHot ? Hi : Tx;
        UiText.Draw(b, small, "Create",
            ml.CreateX0 + (ml.CreateX1 - ml.CreateX0 - createLw) * 0.5f + cpo,
            CenterBaseline(ml.CreateY0, ml.CreateY1 - ml.CreateY0, small) + cpo,
            createCol, ml.CreateX1 - 3f * _s);

        SpellChrome.DrawButton(b, skin, ml.CancelX0, ml.CancelY0, ml.CancelX1, ml.CancelY1,
            active: false, hot: cancelHot, alpha: 1f, pressed: cancelPressed);
        float xpo = UiChrome.PressOffset(cancelPressed);
        float cancelLw = UiText.Measure(small, "Cancel");
        UiText.Draw(b, small, "Cancel",
            ml.CancelX0 + (ml.CancelX1 - ml.CancelX0 - cancelLw) * 0.5f + xpo,
            CenterBaseline(ml.CancelY0, ml.CancelY1 - ml.CancelY0, small) + xpo,
            cancelHot ? Tx : Tx2, ml.CancelX1 - 3f * _s);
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
        SpellChrome.DrawHeader(bg, skin, colX, colY, colX + colW, colY + hdrH, _bgAlpha);

        sbyte metaCost = _selectedMeta == 0 ? (sbyte)0 : snap.MetaCost(_selectedMeta);
        int baseLevel = _selectedLevel - metaCost;

        string hdrTitle = FormatKnownHeader(_selectedLevel, _selectedMeta, baseLevel);
        float hdrBase = CenterBaseline(colY, hdrH, small);
        UiText.Draw(fg, small, hdrTitle, colX + 6f * _s, hdrBase, Tx, colX + colW - 80f * _s, _openAlpha);

        if (!prepared)
        {
            byte left = cv.MinAbilityMet[_selectedLevel] ? cv.SpellsPerDayLeft[_selectedLevel] : (byte)0;
            string badge = FormatCastsLeft(left);
            float bw = UiText.Measure(small, badge);
            UiText.Draw(fg, small, badge, colX + colW - bw - 6f * _s, hdrBase, left > 0 ? Ok : Tx3, colX + colW - 4f * _s, _openAlpha);
        }

        float listY = colY + hdrH;
        float listH = MathF.Max(20f * _s, colH - hdrH);
        SpellChrome.DrawPanel(bg, skin, colX, listY, colX + colW, listY + listH, _bgAlpha);

        _knownScroll.SetRect(colX, listY, colW, listH);

        if (baseLevel < 0 || baseLevel >= SpellbookSnapshot.MaxLevels)
        {
            _knownScroll.ContentH = 0f;
            _knownScroll.Clamp();
            string msg = FormatKnownRangeMsg(metaCost);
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
            if (snap.EffectiveSpellLevel((byte)baseLevel, _selectedMeta, info.AllowedMeta) != _selectedLevel) continue;
            if (!MatchesSearch(info)) continue;

            float ry0 = _knownScroll.ToScreen(curY);
            float ry1 = ry0 + rowH;
            curY += rowH + 1f * _s;
            shown++;

            if (ry1 <= listY || ry0 >= listY + listH) continue;

            float rx0 = colX + 1f;
            float rx1 = colX + contentW;
            bool inView = InRect(_mx, _my, rx0, MathF.Max(ry0, listY), rx1, MathF.Min(ry1, listY + listH));
            bool hov = !HasOverlay && !Placing && !_dragActive && !_knownScroll.Dragging && !_memScroll.Dragging && inView;

            bool excluded = SpellbookStore.IsExcluded(exclusions, item.SpellId, _selectedMeta);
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

            byte domainLevel = item.IsDomain ? item.BaseLevel : (byte)0;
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
                HoverSpellTooltip(info, _selectedMeta, baseLevel, rx0, ry0, ry1);
                hoveredAny = true;
            }
        }

        bg.ClearClip();
        fg.ClearClip();

        _knownScroll.ContentH = curY + 2f * _s;
        _knownScroll.Clamp();
        if (_knownScroll.Overflows && _openAlpha > 0.1f)
        {
            bool sbHot = _knownScroll.Dragging || (!_dragActive && !HasOverlay && _knownScroll.OverBar(_mx, _my));
            _knownScroll.Draw(bg, C(sbHot ? Accent : Frame2), skin, sbHot, _bgAlpha);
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
        SpellChrome.DrawHeader(bg, skin, colX, colY, colX + colW, colY + hdrH, _bgAlpha);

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
        UiText.Draw(fg, small, FormatMemHeader(ready, slots.Count), colX + 6f * _s, hdrBase, Tx, clearX0 - 4f * _s, _openAlpha);

        float listY = colY + hdrH;
        float listH = MathF.Max(20f * _s, colH - hdrH);
        SpellChrome.DrawPanel(bg, skin, colX, listY, colX + colW, listY + listH, _bgAlpha);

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
            bool hov = !HasOverlay && !Placing && !_dragActive && !_knownScroll.Dragging && !_memScroll.Dragging && inView;
            bool searchMatch = MatchesSearch(info);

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
                excluded: SpellbookStore.IsExcluded(exclusions, slot.SpellId, slot.Meta),
                recommended: slot.Readied && relevance == SpellRelevance.Recommended,
                bg: bg,
                fg: fg,
                text: text,
                small: small,
                icons: icons);

            int slotBase = _selectedLevel - snap.MetaCost(slot.Meta);
            byte slotDomLv = slot.IsDomain && slotBase is >= 0 and < SpellbookSnapshot.MaxLevels ? (byte)slotBase : (byte)0;
            _hits.Add(new HitRect(
                HitKind.MemSlot,
                rx0,
                MathF.Max(ry0, listY),
                rx1,
                MathF.Min(ry1, listY + listH),
                SpellId: slot.SpellId,
                Index: slot.SlotIdx,
                ByteA: slotDomLv,
                ByteB: slot.Meta,
                Flag: slot.Readied));

            if (hov)
            {
                int tipLv = slotBase is >= 0 and < SpellbookSnapshot.MaxLevels ? slotBase : _selectedLevel;
                HoverSpellTooltip(info, slot.Meta, tipLv, rx0, ry0, ry1);
                hoveredAny = true;
            }
        }

        bg.ClearClip();
        fg.ClearClip();

        _memScroll.ContentH = curY + 2f * _s;
        _memScroll.Clamp();
        if (_memScroll.Overflows && _openAlpha > 0.1f)
        {
            bool sbHot = _memScroll.Dragging || (!_dragActive && !HasOverlay && _memScroll.OverBar(_mx, _my));
            _memScroll.Draw(bg, C(sbHot ? Accent : Frame2), skin, sbHot, _bgAlpha);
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

        if (info.HasSubSpells)
        {
            rightX = DrawRightTag(bg, fg, small, ">", rightX, y0, rowH, tagBase, Accent2, alpha);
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
        bool forceWarn = false,
        bool clickWhenDisabled = false)
    {
        bool hov = enabled && !_dragActive && !HasOverlay && InRect(_mx, _my, x0, y0, x1, y1);
        bool pressed = hov && IsPressed(kind);
        SpellChrome.DrawButton(bg, skin, x0, y0, x1, y1, active: false, hot: hov, alpha: (enabled ? 1f : 0.45f) * _bgAlpha, pressed: pressed);
        float po = UiChrome.PressOffset(pressed);
        float lw = UiText.Measure(small, label);
        float tx = x0 + MathF.Max(4f * _s, (x1 - x0 - lw) * 0.5f) + po;
        ChromeCol col = !enabled ? Tx3 : (forceWarn || (warn && hov)) ? Warn : hov ? Tx : Tx2;
        UiText.Draw(fg, small, label, tx, CenterBaseline(y0, y1 - y0, small) + po, col, x1 - 3f * _s, _openAlpha);
        if (enabled || clickWhenDisabled)
            _hits.Add(new HitRect(kind, x0, y0, x1, y1));
    }

    private bool IsPressed(HitKind kind, int index = 0, byte byteA = 0)
        => _hasPressed && _pressedKind == kind && _pressedIndex == index && _pressedByteA == byteA;

    // ---- Click Dispatch ----

    private void HandleHit(HitRect h, int button, float x, float y)
    {
        _searchFocused = h.Kind == HitKind.SearchBox;
        if (h.Kind != HitKind.ClearLevel)
            _confirmClearLevel = -1;
        if (HandleBuffHit(h, button, x, y)) return;

        if (h.Kind == HitKind.KnownRow)
        {
            CasterClassView? cv = CurrentClass();
            if (cv == null) return;
            if (button == ButtonRight)
            {
                // Spontaneous bit (0x04 / bit 37) is Cleric/Druid spontaneous conversion only, never Sorcerer/Bard.
                OnContextMenu?.Invoke(x, y, new SpellContextRequest(
                    h.SpellId, cv.MultiClassIdx, h.ByteA, h.ByteB, Spontaneous: false,
                    IsMemSlot: false, MemSlotIdx: 0, IsReadied: false));
                return;
            }
            if (button == ButtonLeft)
            {
                ArmSpellDrag(
                    x, y, h.SpellId, cv.MultiClassIdx, h.ByteA, h.ByteB,
                    spontaneous: false, isMemSlot: false, memSlotIdx: 0);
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
                    h.SpellId, cv.MultiClassIdx, h.ByteA, h.ByteB, Spontaneous: false,
                    IsMemSlot: true, MemSlotIdx: (byte)h.Index, IsReadied: h.Flag));
                return;
            }
            if (button == ButtonLeft)
            {
                ArmSpellDrag(
                    x, y, h.SpellId, cv.MultiClassIdx, h.ByteA, h.ByteB,
                    spontaneous: false, isMemSlot: true, memSlotIdx: (byte)h.Index);
            }
            return;
        }

        if (button != ButtonLeft)
            return;

        switch (h.Kind)
        {
            case HitKind.Close:
                CloseInternal();
                break;
            case HitKind.ClassTab:
                if (_selectedClassIdx != h.Index || _buffTab)
                {
                    _buffTab = false;
                    _selectedClassIdx = h.Index;
                    _loadoutDrop.Close();
                    _knownScroll.Reset();
                    _memScroll.Reset();
                    _loadedClassId = byte.MaxValue;
                    if (_searchInput.Length > 0) OnSearchChanged();
                    OnSound?.Invoke(SpellSounds.Button);
                }
                break;
            case HitKind.SearchBox:
                _searchInput.MouseDown(_smallAtlas, _searchTx0, _searchTclip, x, doubleClick: UiHost.Clicks >= 2);
                break;
            case HitKind.LoadoutDrop:
                OpenLoadoutDropdown(h);
                break;
            case HitKind.SaveMem:
            {
                CasterClassView? cv = CurrentClass();
                if (cv != null && cv.MemorizesSpells)
                {
                    if (_activeLoadout.Length > 0)
                        OnSaveMemLoadout?.Invoke(cv, _activeLoadout);
                    else
                        OpenNewLoadoutModal();
                }
                break;
            }
            case HitKind.ApplyMem:
            {
                CasterClassView? cv = CurrentClass();
                if (cv != null && cv.MemorizesSpells)
                {
                    if (_activeLoadout.Length > 0)
                        OnApplyMemLoadout?.Invoke(cv, _activeLoadout);
                    else
                        OnSound?.Invoke(SpellSounds.Empty);
                }
                break;
            }
            case HitKind.DelMem:
            {
                CasterClassView? cv = CurrentClass();
                if (cv != null && cv.MemorizesSpells)
                {
                    if (_activeLoadout.Length > 0)
                    {
                        string toDelete = _activeLoadout;
                        OnDeleteMemLoadout?.Invoke(cv, toDelete);
                        _activeLoadout = "";
                        RefreshActiveLoadout(cv);
                    }
                    else
                    {
                        OnSound?.Invoke(SpellSounds.Empty);
                    }
                }
                break;
            }
            case HitKind.LevelPill:
                if (_selectedLevel != h.Index)
                {
                    _selectedLevel = h.Index;
                    if (_selectedMeta != 0 && _lastSnap != null)
                    {
                        int b = _selectedLevel - _lastSnap.MetaCost(_selectedMeta);
                        if (b < 0 || b >= SpellbookSnapshot.MaxLevels)
                            _selectedMeta = 0;
                    }
                    _knownScroll.Reset();
                    _memScroll.Reset();
                    OnSound?.Invoke(SpellSounds.Button);
                }
                break;
            case HitKind.MetaPill:
                _selectedMeta = _selectedMeta == h.ByteA ? (byte)0 : h.ByteA;
                _knownScroll.Reset();
                OnSound?.Invoke(SpellSounds.Button);
                break;
            case HitKind.SearchClear:
                _searchInput.Clear();
                OnSearchChanged();
                break;
            case HitKind.ClearLevel:
            {
                if (_confirmClearLevel != _selectedLevel)
                {
                    _confirmClearLevel = _selectedLevel;
                    OnSound?.Invoke(SpellSounds.Button);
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
                        OnSound?.Invoke(SpellSounds.SpellErase);
                }
                break;
            }
        }
    }

    /// <summary>Puts the title-bar drag on a framework mover attached to <paramref name="w"/> (cold, once) and answers
    /// it. The book shows no move cursor, so the window drops the frame's cursor zones; the frame neither clamps (the book
    /// clamps to the viewport it was laid out in) nor waits for a threshold (the press grabs, and every release saves).</summary>
    public WindowFrame AttachFrame(Window w)
    {
        Mover = new WindowFrame(w) { MoveAnywhere = true, Clamp = false, Cursor = FrameCursor.None, OnPlaced = _ => OnMoved?.Invoke(X, Y) };
        SyncMoverRect();
        return Mover;
    }

    /// <summary>The mover's window carries the book's rect: the frame grabs and snaps from it, and it is the rect the
    /// book registers as a snap target.</summary>
    private void SyncMoverRect()
    {
        if (Mover is not { } mover) return;
        Window w = mover.Window;
        w.X = X; w.Y = Y; w.W = W; w.H = H;
    }

    /// <summary>Ends a title-bar drag where it stands with nothing saved (a close the book did not run itself).</summary>
    public void CancelPlacement() => Mover?.Cancel();

    /// <summary>The game window lost focus (an Alt-Tab with a button held): the title-bar and scrollbar drags end where
    /// they stand with nothing saved, and the search field lets go of the keyboard as a click away from it does. The press
    /// stays the book's, so the late release is still swallowed.</summary>
    public void FocusLost()
    {
        Mover?.Cancel();
        _knownScroll.MouseUp();
        _memScroll.MouseUp();
        _searchInput.MouseUp();
        _newLoadoutInput.MouseUp();
        _searchFocused = false;
    }

    private void CloseInternal()
    {
        Open = false;
        _searchFocused = false;
        _loadoutDrop.Close();
        _newLoadoutModal = false;
        _newLoadoutInput.Clear();
        Mover?.Cancel();
        _dragArmed = false;
        _dragActive = false;
        CancelBuffDrag();
        _pressBtn = 0;
        _hasPressed = false;
        _modalPress = 0;
        _lastFrameTick = 0;
        _confirmClearLevel = -1;
        _tooltip.Cut();
        OnClose?.Invoke();
    }

    private void OpenLoadoutDropdown(HitRect anchor)
    {
        CasterClassView? cv = CurrentClass();
        if (cv == null || _lastSnap == null || !cv.MemorizesSpells) return;

        List<string> saved = SpellbookStore.ListMemLoadouts(_lastSnap.CharacterKey, cv.ClassId);
        var choices = new string[saved.Count + 1];
        int selectedIdx = -1;
        string activeSafe = _activeLoadout.Length > 0 ? SpellbookStore.SafeKey(_activeLoadout) : "";

        for (int i = 0; i < saved.Count; i++)
        {
            choices[i] = saved[i];
            if (selectedIdx < 0 && _activeLoadout.Length > 0 &&
                (string.Equals(saved[i], _activeLoadout, StringComparison.OrdinalIgnoreCase) ||
                 string.Equals(saved[i], activeSafe, StringComparison.OrdinalIgnoreCase)))
            {
                selectedIdx = i;
            }
        }
        choices[saved.Count] = NewLoadoutChoice;
        _dropChoices = choices;

        float dropW = MathF.Max(anchor.X1 - anchor.X0, 152f * _s);
        float dropX = MathF.Min(anchor.X0, MathF.Max(4f, _vw - dropW - 4f));
        float itemH = 22f * _s;
        _loadoutDrop.List.Scale = _s;
        _loadoutDrop.OpenAt(_dropChoices, selectedIdx, null, dropX, anchor.Y0, anchor.Y1, dropW, itemH, _vh - 8f);
        _tooltip.Cut();
        OnSound?.Invoke(SpellSounds.Button);
    }

    private void OpenNewLoadoutModal()
    {
        _loadoutDrop.Close();
        _newLoadoutModal = true;
        _modalForBuff = false;
        _newLoadoutInput.Clear();
        _searchFocused = false;
        _confirmClearLevel = -1;
        _tooltip.Cut();
        OnSound?.Invoke(SpellSounds.Button);
    }

    private void CommitNewLoadoutModal()
    {
        string clean = _newLoadoutInput.Text.Trim();
        if (clean.Length == 0)
        {
            OnSound?.Invoke(SpellSounds.Empty);
            return;
        }
        CasterClassView? cv = CurrentClass();
        _newLoadoutModal = false;
        _newLoadoutInput.Clear();
        if (_modalForBuff)
        {
            _modalForBuff = false;
            OnBuffNew?.Invoke(clean);
            return;
        }
        if (cv != null && cv.MemorizesSpells)
        {
            OnSaveMemLoadout?.Invoke(cv, clean);
            _activeLoadout = clean;
        }
    }

    private void CancelNewLoadoutModal()
    {
        _newLoadoutModal = false;
        _newLoadoutInput.Clear();
    }

    private void SyncActiveLoadout(SpellbookSnapshot snap, CasterClassView cv)
    {
        if (string.Equals(_loadedCharKey, snap.CharacterKey, StringComparison.Ordinal) && _loadedClassId == cv.ClassId
            && _loadedAdoptions == SpellbookStore.Adoptions)
            return;
        _loadedCharKey = snap.CharacterKey;
        _loadedAdoptions = SpellbookStore.Adoptions;
        _loadedClassId = cv.ClassId;
        RefreshActiveLoadout(cv);
    }

    private void RefreshActiveLoadout(CasterClassView cv)
    {
        if (_lastSnap == null || !cv.MemorizesSpells)
        {
            _activeLoadout = "";
            return;
        }
        List<string> list = SpellbookStore.ListMemLoadouts(_lastSnap.CharacterKey, cv.ClassId);
        if (list.Count == 0)
        {
            _activeLoadout = "";
            return;
        }
        if (_activeLoadout.Length > 0)
        {
            string activeSafe = SpellbookStore.SafeKey(_activeLoadout);
            for (int i = 0; i < list.Count; i++)
            {
                if (string.Equals(list[i], _activeLoadout, StringComparison.OrdinalIgnoreCase) ||
                    string.Equals(list[i], activeSafe, StringComparison.OrdinalIgnoreCase))
                    return;
            }
        }
        _activeLoadout = list[0];
    }

    private void OnSearchChanged()
    {
        string s = _searchInput.Text;
        _searchUtf8 = s.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(s);
        _knownScroll.Reset();
        _memScroll.Reset();

        CasterClassView? cv = CurrentClass();
        if (cv != null && _lastSnap != null)
        {
            ComputeLevelMatches(_lastSnap, cv);
            if (s.Length > 0 && _levelMatches[_selectedLevel] == 0)
            {
                for (int lv = 0; lv < SpellbookSnapshot.MaxLevels; lv++)
                {
                    if (_levelMatches[lv] > 0)
                    {
                        _selectedLevel = lv;
                        break;
                    }
                }
            }
        }
        else
        {
            Array.Clear(_levelMatches);
        }
    }

    private bool MatchesSearch(SpellInfo info)
        => _searchUtf8.Length == 0 || RustHost.SpellAsciiContainsCi(info.NameUtf8, _searchUtf8);

    private void ComputeLevelMatches(SpellbookSnapshot snap, CasterClassView cv)
    {
        Array.Clear(_levelMatches);
        if (_searchUtf8.Length == 0) return;

        sbyte metaCost = _selectedMeta == 0 ? (sbyte)0 : snap.MetaCost(_selectedMeta);
        for (int lv = 0; lv < SpellbookSnapshot.MaxLevels; lv++)
        {
            int count = 0;
            int baseLevel = lv - metaCost;
            if (baseLevel >= 0 && baseLevel < SpellbookSnapshot.MaxLevels)
            {
                List<KnownSpellItem> known = cv.Known[baseLevel];
                for (int i = 0; i < known.Count; i++)
                {
                    SpellInfo info = ResolveSpell(snap, known[i].SpellId);
                    if (snap.EffectiveSpellLevel((byte)baseLevel, _selectedMeta, info.AllowedMeta) != lv) continue;
                    if (MatchesSearch(info)) count++;
                }
            }
            if (cv.MemorizesSpells)
            {
                List<MemSlotItem> slots = cv.Memorized[lv];
                for (int i = 0; i < slots.Count; i++)
                {
                    MemSlotItem slot = slots[i];
                    if (slot.IsEmpty) continue;
                    SpellInfo info = ResolveSpell(snap, slot.SpellId);
                    if (MatchesSearch(info)) count++;
                }
            }
            _levelMatches[lv] = count;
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
        byte memSlotIdx)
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
        _dragIcon = _lastSnap != null ? ResolveSpell(_lastSnap, spellId).Icon : "";
    }

    private void HandleSpellDrop(float x, float y)
    {
        if (_buffPillRect.Contains(x, y))
        {
            OnBuffDropSpell?.Invoke(x, y, _dragSpellId, _dragClassIdx, _dragDomainLevel, _dragMeta, _dragSpontaneous);
            return;
        }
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
                    int slotIdx = FindEmptySlot(cv, _selectedLevel);
                    if (slotIdx >= 0)
                    {
                        OnMemorize?.Invoke(cv.MultiClassIdx, _dragSpellId, (byte)slotIdx, _dragDomainLevel, _dragMeta);
                        OnSound?.Invoke(SpellSounds.SpellMem);
                    }
                }
            }
        }
        else if (_knownColRect.Contains(x, y) || !InRect(x, y, X, Y, X + W, Y + H))
        {
            OnUnmemorize?.Invoke(_dragClassIdx, (byte)_selectedLevel, _dragMemSlotIdx);
            OnSound?.Invoke(SpellSounds.SpellErase);
        }
    }

    private void HandleSpellClick()
    {
        if (_dragIsMemSlot)
        {
            if (_lastSnap != null)
            {
                SpellInfo memInfo = ResolveSpell(_lastSnap, _dragSpellId);
                if (memInfo.HasSubSpells)
                    OnCast?.Invoke(_dragSpellId, _dragClassIdx, _dragDomainLevel, _dragMeta, false, false);
            }
            return;
        }

        CasterClassView? cv = CurrentClass();
        if (cv == null) return;

        if (cv.MemorizesSpells)
        {
            int slotIdx = FindEmptySlot(cv, _selectedLevel);
            if (slotIdx >= 0)
            {
                OnMemorize?.Invoke(cv.MultiClassIdx, _dragSpellId, (byte)slotIdx, _dragDomainLevel, _dragMeta);
                OnSound?.Invoke(SpellSounds.SpellMem);
            }
        }
        else
        {
            if (_lastSnap != null)
            {
                SpellInfo info = ResolveSpell(_lastSnap, _dragSpellId);
                byte uses = _lastSnap.UsesLeftFor(
                    _dragSpellId, _dragClassIdx, _dragDomainLevel, _dragMeta,
                    info.EffectiveMasterId, info.AllowedMeta);
                if (uses == 0)
                {
                    OnSound?.Invoke(SpellSounds.Empty);
                    return;
                }
            }
            OnCast?.Invoke(_dragSpellId, _dragClassIdx, _dragDomainLevel, _dragMeta, false, false);
        }
    }

    // ---- Helpers ----

    private CasterClassView? CurrentClass()
    {
        if (_lastSnap == null || _lastSnap.Classes.Count == 0) return null;
        if (_selectedClassIdx < 0 || _selectedClassIdx >= _lastSnap.Classes.Count) return null;
        return _lastSnap.Classes[_selectedClassIdx];
    }

    private static int FindEmptySlot(CasterClassView cv, int level)
    {
        List<MemSlotItem> slots = cv.Memorized[level];
        for (int i = 0; i < slots.Count; i++)
        {
            if (slots[i].IsEmpty)
                return slots[i].SlotIdx;
        }
        return -1;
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

    private byte ClassifyRelevance(SpellbookSnapshot snap, SpellInfo info)
    {
        if (!snap.Target.Valid) return SpellRelevance.Allowed;
        return SpellbookSnapshot.ClassifyRelevance(snap.Target.Kind, info, LookupSpell);
    }

    private void HoverSpellTooltip(SpellInfo info, byte meta, int classSpellLevel, float x, float top, float bottom)
    {
        int labelVer = MetaMagicDef.LabelVersion;
        if (_tipSpellId != info.SpellId || _tipMeta != meta || _tipClassLevel != classSpellLevel || _tipLabelVer != labelVer)
        {
            _tipSpellId = info.SpellId;
            _tipMeta = meta;
            _tipClassLevel = classSpellLevel;
            _tipLabelVer = labelVer;
            _tipKey = new object();
            _tipText = FormatTooltip(info, meta, classSpellLevel);
        }
        _tooltip.Hover(_tipKey, _tipText, x, top, bottom);
    }

    internal static string FormatTooltip(SpellInfo info, byte meta, int classSpellLevel)
    {
        var sb = new StringBuilder(96);
        sb.Append(info.Name);
        if (meta != 0)
        {
            string tag = MetaMagicDef.ShortTag(meta);
            if (tag.Length > 0) sb.Append(" [").Append(tag).Append(']');
        }
        sb.Append(" | ").Append(MetaMagicDef.SchoolName(info.School));
        int lv = classSpellLevel >= 0 ? classSpellLevel : info.InnateLevel;
        sb.Append(" | Lv ").Append(lv);
        return sb.ToString();
    }

    private string FormatClassTab(int idx, CasterClassView cv)
    {
        if ((uint)idx >= (uint)_classTabCache.Length)
            return $"{cv.ClassName} {cv.ClassLevel} ({(cv.MemorizesSpells ? "Prepared" : "Spont")})";
        if (_classTabCache[idx] == null
            || _classTabLevel[idx] != cv.ClassLevel
            || _classTabMem[idx] != cv.MemorizesSpells
            || !string.Equals(_classTabName[idx], cv.ClassName, StringComparison.Ordinal))
        {
            _classTabName[idx] = cv.ClassName;
            _classTabLevel[idx] = cv.ClassLevel;
            _classTabMem[idx] = cv.MemorizesSpells;
            _classTabCache[idx] = $"{cv.ClassName} {cv.ClassLevel} ({(cv.MemorizesSpells ? "Prepared" : "Spont")})";
        }
        return _classTabCache[idx];
    }

    private string FormatLevelMemSub(int lv, int ready, int total)
    {
        if (_levelSubCache[lv] == null || _levelSubKind[lv] != 1 || _levelSubA[lv] != ready || _levelSubB[lv] != total)
        {
            _levelSubKind[lv] = 1;
            _levelSubA[lv] = ready;
            _levelSubB[lv] = total;
            _levelSubCache[lv] = $"{ready}/{total}";
        }
        return _levelSubCache[lv];
    }

    private string FormatLevelSpontSub(int lv, int left)
    {
        if (_levelSubCache[lv] == null || _levelSubKind[lv] != 2 || _levelSubA[lv] != left)
        {
            _levelSubKind[lv] = 2;
            _levelSubA[lv] = left;
            _levelSubCache[lv] = left.ToString(System.Globalization.CultureInfo.InvariantCulture);
        }
        return _levelSubCache[lv];
    }

    private string FormatMetaPill(int idx, sbyte cost)
    {
        int ver = MetaMagicDef.LabelVersion;
        if (_metaPillLabelVer != ver)
        {
            Array.Clear(_metaPillCache);
            _metaPillLabelVer = ver;
        }
        if (idx == 0) return MetaMagicDef.Names[0];
        if (_metaPillCache[idx] == null || _metaPillCost[idx] != cost)
        {
            _metaPillCost[idx] = cost;
            _metaPillCache[idx] = $"{MetaMagicDef.Names[idx]} {MetaMagicDef.FormatCost(cost)}";
        }
        return _metaPillCache[idx];
    }

    private string FormatKnownHeader(int selLv, byte selMeta, int baseLv)
    {
        int ver = MetaMagicDef.LabelVersion;
        if (_knownHdrLv != selLv || _knownHdrMeta != selMeta || _knownHdrBase != baseLv || _knownHdrLabelVer != ver)
        {
            _knownHdrLv = selLv;
            _knownHdrMeta = selMeta;
            _knownHdrBase = baseLv;
            _knownHdrLabelVer = ver;
            _knownHdrCache = selMeta == 0
                ? $"Known Spells (Lv {selLv})"
                : $"Known (Base Lv {baseLv} + {MetaMagicDef.ShortTag(selMeta)})";
        }
        return _knownHdrCache;
    }

    private string FormatCastsLeft(byte left)
    {
        if (_castsLeftVal != left)
        {
            _castsLeftVal = left;
            _castsLeftCache = $"{left} casts left";
        }
        return _castsLeftCache;
    }

    private string FormatKnownRangeMsg(sbyte metaCost)
    {
        if (_knownRangeMsgCost != metaCost)
        {
            _knownRangeMsgCost = metaCost;
            _knownRangeMsgCache = metaCost >= 0
                ? $"Requires spell level >= {metaCost}."
                : $"Exceeds maximum spell level with {MetaMagicDef.FormatCost(metaCost)}.";
        }
        return _knownRangeMsgCache;
    }

    private string FormatMemHeader(int ready, int total)
    {
        if (_memHdrReady != ready || _memHdrTotal != total)
        {
            _memHdrReady = ready;
            _memHdrTotal = total;
            _memHdrCache = $"Memorized ({ready}/{total})";
        }
        return _memHdrCache;
    }

    private static float CenterBaseline(float y0, float h, GlyphAtlas atlas)
        => y0 + (h - atlas.LineHeight) * 0.5f + atlas.Ascent;

    private static bool InRect(float px, float py, float x0, float y0, float x1, float y1)
        => px >= x0 && px < x1 && py >= y0 && py < y1;
}
