using System;
using System.Collections.Generic;
using System.Diagnostics;
using CX.Engine;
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
    private const float OpenFadeSec = 0.11f;
    private const float OpenSlidePx = 6f;
    private const float CastFlashSec = 0.18f;

    private const int MouseLeft = 1;
    private const int MouseRight = 3;
    private static readonly string[] RomanLevels = { "0", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX" };
    private static readonly string[] LevelHeaders = { "Level 0", "Level 1", "Level 2", "Level 3", "Level 4", "Level 5", "Level 6", "Level 7", "Level 8", "Level 9" };
    private static readonly string[] UsesLabels = CreateUsesLabels(33, prefix: "");
    private static readonly string[] ListUsesLabels = CreateUsesLabels(33, prefix: "x");

    /// <summary>Sentinel for <see cref="ActiveMeta"/> showing both normal and all applicable metamagic variants.</summary>
    public const byte MetaAll = byte.MaxValue;

    private readonly record struct Rect(float X0, float Y0, float X1, float Y1)
    {
        public float W => X1 - X0;
        public float H => Y1 - Y0;
        public bool Contains(float px, float py) => px >= X0 && px <= X1 && py >= Y0 && py <= Y1;
    }

    private readonly record struct VisibleItem(ReadySpellEntry Entry, byte Relevance, byte Visibility, bool Excluded);
    private readonly record struct HitItem(Rect Box, ReadySpellEntry Entry, byte Relevance, byte Visibility);
    private readonly record struct MetaHitItem(Rect Box, byte Meta, sbyte Cost);
    private readonly record struct TipKey(uint Id, byte Meta, bool IsMetaBar, int LabelVer);

    public bool Open { get; set; }
    public float X, Y, W, H;
    public bool Placing => Mover is { Placing: true };
    public bool WantsKeyboard => false;
    public bool ShowExcluded { get; set; }
    public byte ActiveMeta
    {
        get => _activeMeta;
        set
        {
            if (value == _activeMeta) return;
            _activeMeta = value;
            _scrollCol.Reset();
            _scrollAnchorReset = true;
            _tip.Cut();
        }
    }
    public void CutTooltip() => _tip.Cut();

    public Func<uint, SpellInfo?>? LookupSpell;
    public Action? OnClose;
    public Action<string>? OnSound;
    public Action<ReadySpellEntry, bool>? OnCast;
    public Action<float, float, ReadySpellEntry, bool>? OnSubSpellMenu;
    public Action<float, float, ReadySpellEntry>? OnSpellContextMenu;
    public Action<float, float>? OnWindowContextMenu;
    public Func<float, float, long, bool>? OnDropQuickbar;
    public Action<float, float>? OnMoved;
    public Action<float, float>? OnResized;

    /// <summary>The framework mover the title-bar drag and the corner and edge resize run on, null until
    /// <see cref="AttachFrame"/>: the window decides what is its title bar and presses it, the frame snaps the move, sizes
    /// the resize and cancels either when the window is locked, and the window clamps it to its own viewport.</summary>
    public WindowFrame? Mover { get; private set; }

    private int _vw = 1280, _vh = 720;
    private float _scale = 1f;
    private float _mouseX = -1f, _mouseY = -1f;
    private int _pressBtn;
    private bool _pressClose;
    private bool _hasPressMeta;
    private byte _pressMetaVal;
    private bool _spellDragArmed;
    private bool _spellDragActive;
    private float _spellDragStartX, _spellDragStartY;
    private ReadySpellEntry _spellDragEntry;

    private readonly ScrollColumn _scrollCol = new();
    private float _prevMaxOffset;
    private bool _lastGrowBottom;
    private bool _lastAscending;
    private bool _hasScrollLayout;
    private bool _scrollAnchorReset;
    private readonly WindowOpenFade _fade = new();
    private long _lastFrameTick;
    private uint _flashSpellId;
    private byte _flashMeta;
    private long _flashTick;

    private Rect _titleRect, _closeRect, _metaBarRect, _bodyRect;
    private float _lastMetaBarH;
    private byte _activeMeta;

    private readonly List<VisibleItem>[] _byLevel = CreateLevelBuckets();
    private readonly List<HitItem> _hits = new(128);
    private readonly List<MetaHitItem> _metaHits = new(8);
    private readonly List<Rect> _labelHits = new(SpellbookSnapshot.MaxLevels);

    private const float IslandHeadPx = 8f;
    private const float IslandMinW = 40f;
    private const float IslandMetaMinW = 120f;
    private const float IslandListMaxW = 320f;
    private static readonly Rect Nowhere = new(0f, 0f, -1f, -1f);

    /// <summary>Whether Quickcast is laid out as an island (<c>spellbook.qcisland</c>), as of the last layout.</summary>
    public bool Island { get; private set; }
    /// <summary>The corner the island grows from, in screen pixels.</summary>
    public float CornerX { get; private set; }
    public float CornerY { get; private set; }
    private bool _growLeft, _growUp;
    private float _islandW, _islandH, _islandSpellW;

    private bool GrowsUp => Island ? _growUp : SpellbookKnobs.QuickcastGrowBottom.V;
    private float IslandHeadH => SpellbookKnobs.QuickcastLocked.V ? 0f : IslandHeadPx * _scale;
    private int _hoverHitIdx = -1;
    private int _hoverMetaIdx = -1;

    private readonly Tooltip _tip = new();
    private TipKey _lastTipKey;
    private bool _hasTipKey;
    private object _tipKeyObj = new();
    private string _tipText = "";

    private static string[] CreateUsesLabels(int count, string prefix)
    {
        var arr = new string[count];
        for (int i = 0; i < count; i++) arr[i] = prefix.Length == 0 ? i.ToString() : $"{prefix}{i}";
        return arr;
    }

    private static List<VisibleItem>[] CreateLevelBuckets()
    {
        var arr = new List<VisibleItem>[SpellbookSnapshot.MaxLevels];
        for (int i = 0; i < arr.Length; i++) arr[i] = new List<VisibleItem>(16);
        return arr;
    }

    public void NotifyOpened()
    {
        long now = Stopwatch.GetTimestamp();
        _fade.Start(now);
        _lastFrameTick = now;
        _scrollAnchorReset = true;
    }

    public void FlashSpell(uint spellId, byte meta)
    {
        _flashSpellId = spellId;
        _flashMeta = meta;
        _flashTick = Stopwatch.GetTimestamp();
    }

    public void Layout(int vw, int vh, float scale)
    {
        _vw = Math.Max(1, vw);
        _vh = Math.Max(1, vh);
        _scale = MathF.Max(0.5f, scale);

        SpellbookKnobs.QuickcastPlacement.ResolveSize(_vw, _vh, MinDesignW * _scale, MinDesignH * _scale, 16f, out W, out H);
        SpellbookKnobs.QuickcastPlacement.EnsureAnchored(_vw, _vh, W, H);
        SpellbookKnobs.QuickcastPlacement.ResolvePosition(_vw, _vh, W, H, _vw - W - 14f * _scale, (_vh - H) * 0.42f, out X, out Y);
        if (SpellbookKnobs.QuickcastIsland.V != Island)
        {
            Mover?.Cancel();
            Island = !Island;
            _islandW = _islandH = 0f;
            _scrollAnchorReset = true;
        }
        if (Mover is { } mover) mover.ResizeEdges = Island ? (byte)0 : WindowEdges;
        if (Island) LayoutIsland();
        ComputeChromeRects();
        SyncMoverRect();
    }

    /// <summary>Finds the island's corner: the saved one, or that of the window's place until the island is moved. The
    /// size is the last one drawn; the next draw measures the spells.</summary>
    private void LayoutIsland()
    {
        if (Mover is not { Active: true })
        {
            RustHost.SpellQuickcastIslandCorner(SpellbookKnobs.IslandGrow.V, X, Y, W, H, _vw, _vh, out float homeX, out float homeY);
            SpellbookKnobs.IslandPlacement.EnsureAnchored(_vw, _vh, 0f, 0f);
            SpellbookKnobs.IslandPlacement.ResolvePosition(_vw, _vh, 0f, 0f, homeX, homeY, out float cx, out float cy);
            CornerX = cx;
            CornerY = cy;
        }
        W = _islandW;
        H = _islandH;
        PlaceIsland();
    }

    /// <summary>Makes the island as large as its spells need and puts it back on its corner.</summary>
    private void SizeIsland(SpellbookSnapshot snap, GlyphAtlas small, ReadOnlySpan<uint> levelCounts, bool showMetaBar)
    {
        float s = _scale;
        bool compact = SpellbookKnobs.QuickcastCompact.V;
        Span<float> room = stackalloc float[4];
        IslandRoom(room);
        var input = new CxIslandIn
        {
            MaxW = room[2] - room[0], MaxH = room[3] - room[1], Scale = s,
            RowW = compact ? 0f : MeasureListWidth(small),
            HeadH = IslandHeadH,
            MinW = (showMetaBar ? IslandMetaMinW : IslandHeadH > 0f ? IslandMinW : 0f) * s,
            BarW = _scrollCol.Width,
            PerLine = (uint)Math.Max(0, SpellbookKnobs.IslandPerLine.V),
            Compact = compact ? 1u : 0u,
        };
        CxIslandSize size = RustHost.SpellQuickcastIslandSize(levelCounts, in input);
        if (showMetaBar)
        {
            // The pills wrap to the island's width, which is known only now.
            input.MetaH = MeasureMetaBarHeight(snap, small, MathF.Max(20f, MathF.Max(size.W, input.MinW) - 12f * s), s);
            size = RustHost.SpellQuickcastIslandSize(levelCounts, in input);
        }
        W = _islandW = size.W;
        H = _islandH = size.H;
        _islandSpellW = size.SpellW;
        PlaceIsland();
        SyncMoverRect();
    }

    private void PlaceIsland()
    {
        Span<float> room = stackalloc float[4];
        IslandRoom(room);
        CxIslandPlace p = RustHost.SpellQuickcastIslandPlace(SpellbookKnobs.IslandGrow.V, CornerX, CornerY, W, H, room, _vw, _vh);
        X = p.X;
        Y = p.Y;
        _growLeft = p.Left != 0;
        _growUp = p.Up != 0;
    }

    /// <summary>What the island may cover (min x, min y, max x, max y): the screen, short of the quickbar.</summary>
    private void IslandRoom(Span<float> room)
    {
        HudPanelDraw.Room(_vw, _vh, home: false, above: false, CornerX, CornerY, 0f, 0f, 0f, X, X + W,
                          out float x0, out float y0, out float x1, out float y1);
        room[0] = CornerX + x0;
        room[1] = CornerY + y0;
        room[2] = CornerX + x1;
        room[3] = CornerY + y1;
    }

    /// <summary>Moves the island's corner to where its present rect grows from; false when it is not on the screen.</summary>
    public bool TakeCorner()
    {
        if (!Island || W <= 0f || H <= 0f) return false;
        RustHost.SpellQuickcastIslandCorner(SpellbookKnobs.IslandGrow.V, X, Y, W, H, _vw, _vh, out float cx, out float cy);
        CornerX = cx;
        CornerY = cy;
        return true;
    }

    /// <summary>The width the widest row of the list view needs to show its name whole, within a limit.</summary>
    private float MeasureListWidth(GlyphAtlas small)
    {
        float s = _scale, widest = 0f;
        for (int lv = 0; lv < _byLevel.Length; lv++)
        {
            List<VisibleItem> list = _byLevel[lv];
            for (int i = 0; i < list.Count; i++)
            {
                VisibleItem item = list[i];
                string uses = item.Entry.UsesLeft < ListUsesLabels.Length ? ListUsesLabels[item.Entry.UsesLeft] : "x255";
                float w = UiText.Measure(small, item.Entry.Info.Name) + UiText.Measure(small, uses) + 36f * s;
                if (item.Entry.Info.HasSubSpells) w += UiText.Measure(small, ">") + 3f * s;
                if (item.Excluded) w += UiText.Measure(small, "[hidden]") + 3f * s;
                string meta = MetaMagicDef.ShortTag(item.Entry.Meta);
                if (meta.Length > 0) w += UiText.Measure(small, meta) + 6f * s;
                widest = MathF.Max(widest, w);
            }
        }
        return MathF.Min(MathF.Ceiling(widest), IslandListMaxW * s);
    }

    public bool Contains(float px, float py)
        => Open && px >= X && px <= X + W && py >= Y && py <= Y + H;

    /// <summary>True when Quickcast should capture pointer events at (<paramref name="px"/>, <paramref name="py"/>).
    /// When <see cref="SpellbookKnobs.QuickcastClickThrough"/> is on, empty space, padding, and level headers pass through
    /// so only visible spells (plus metamagic pills, visible scrollbar, and unlocked window chrome) take the pointer. The
    /// empty space of an island always passes through; its level labels do with the setting on.</summary>
    public bool HitTest(float px, float py)
    {
        if (!Contains(px, py)) return false;
        bool clickThrough = PassesThrough(px, py);
        if (!clickThrough) return true;
        bool locked = SpellbookKnobs.QuickcastLocked.V;
        return RustHost.SpellQuickcastHitTakesPointer(
            inWindow: true,
            clickThrough: true,
            locked: locked,
            onSpell: IsOnSpell(px, py),
            onMetaPill: IsOnMetaPill(px, py),
            onVisibleScrollbar: IsOnVisibleScrollbar(px, py),
            onUnlockedChrome: !locked && IsOnUnlockedChrome(px, py));
    }

    private bool PassesThrough(float px, float py)
        => SpellbookKnobs.QuickcastClickThrough.V || (Island && !IsOnLabel(px, py));

    private bool IsOnLabel(float px, float py)
    {
        if (!_bodyRect.Contains(px, py)) return false;
        for (int i = 0; i < _labelHits.Count; i++)
            if (_labelHits[i].Contains(px, py)) return true;
        return false;
    }

    private bool IsOnSpell(float px, float py)
    {
        if (!_bodyRect.Contains(px, py)) return false;
        for (int i = 0; i < _hits.Count; i++)
            if (_hits[i].Box.Contains(px, py)) return true;
        return false;
    }

    private bool IsOnMetaPill(float px, float py)
    {
        if (_metaHits.Count == 0 || !_metaBarRect.Contains(px, py)) return false;
        for (int i = 0; i < _metaHits.Count; i++)
            if (_metaHits[i].Box.Contains(px, py)) return true;
        return false;
    }

    private bool IsOnVisibleScrollbar(float px, float py)
        => _scrollCol.Overflows && SpellbookKnobs.QuickcastOpacity.V > 0.005f && _scrollCol.OverBar(px, py);

    private bool IsOnUnlockedChrome(float px, float py)
        => _closeRect.Contains(px, py)
           || _titleRect.Contains(px, py)
           || (!Island
               && ((px >= X + W - ResizeCornerPx && py >= Y + H - ResizeCornerPx)
                   || px >= X + W - ResizeEdgePx
                   || py >= Y + H - ResizeEdgePx));

    public bool DragIcon(out SpellIconQuad quad)
    {
        if (Open && _spellDragActive && _spellDragEntry.Info != null && !string.IsNullOrEmpty(_spellDragEntry.Info.Icon))
        {
            float sz = 28f * _scale;
            quad = new SpellIconQuad(_spellDragEntry.Info.Icon, _mouseX - sz * 0.5f, _mouseY - sz * 0.5f, sz, sz, 0.92f, Meta: _spellDragEntry.Meta);
            return true;
        }
        quad = default;
        return false;
    }

    public bool MouseButton(bool down, int button, float x, float y, int mods)
    {
        if (!Open) return false;
        _mouseX = x;
        _mouseY = y;

        if (!down)
        {
            bool handled = false;
            if (_pressBtn == button)
            {
                _pressBtn = 0;
                handled = true;
            }
            if (button == MouseLeft)
            {
                _pressClose = false;
                _hasPressMeta = false;
                if (_scrollCol.MouseUp()) handled = true;
                if (_spellDragActive)
                {
                    _spellDragArmed = false;
                    _spellDragActive = false;
                    long packed = RustHost.SpellPackId(
                        (ushort)_spellDragEntry.SpellId, _spellDragEntry.MultiClassIdx,
                        _spellDragEntry.DomainLevel, _spellDragEntry.Meta, _spellDragEntry.Spontaneous);
                    OnDropQuickbar?.Invoke(x, y, packed);
                    return true;
                }
                if (_spellDragArmed)
                {
                    _spellDragArmed = false;
                    ReadySpellEntry entry = _spellDragEntry;
                    _tip.Cut();
                    if (entry.Info.HasSubSpells)
                    {
                        OnSound?.Invoke(SpellSounds.Button);
                        OnSubSpellMenu?.Invoke(x, y, entry, false);
                    }
                    else
                    {
                        FlashSpell(entry.SpellId, entry.Meta);
                        OnCast?.Invoke(entry, false);
                    }
                    return true;
                }
                if (Mover is { Active: true } mover)
                {
                    mover.Release();
                    return true;
                }
            }
            return handled;
        }

        if (!Contains(x, y))
            return false;

        bool locked = SpellbookKnobs.QuickcastLocked.V;
        bool clickThrough = PassesThrough(x, y);

        if (!locked && button == MouseLeft && _closeRect.Contains(x, y))
        {
            _pressBtn = button;
            _pressClose = true;
            CloseWindow();
            return true;
        }

        if (!locked && button == MouseLeft)
        {
            SyncMoverRect();
            byte edges = Mover?.EdgesAt(x, y) ?? 0;
            if (edges != 0 && Mover!.Grab(x, y, edges))
            {
                _pressBtn = button;
                _tip.Cut();
                return true;
            }
        }

        if (!locked && _titleRect.Contains(x, y))
        {
            _pressBtn = button;
            if (button == MouseRight)
            {
                _tip.Cut();
                OnWindowContextMenu?.Invoke(x, y);
                return true;
            }
            if (button == MouseLeft)
            {
                SyncMoverRect();
                Mover?.Press(x, y);
                _tip.Cut();
                return true;
            }
            return true;
        }

        if (_metaHits.Count > 0 && _metaBarRect.Contains(x, y))
        {
            if (button == MouseLeft)
            {
                for (int i = 0; i < _metaHits.Count; i++)
                {
                    MetaHitItem mh = _metaHits[i];
                    if (!mh.Box.Contains(x, y)) continue;
                    _pressBtn = button;
                    _hasPressMeta = true;
                    _pressMetaVal = mh.Meta;
                    ActiveMeta = _activeMeta == mh.Meta ? (byte)0 : mh.Meta;
                    OnSound?.Invoke(SpellSounds.Button);
                    return true;
                }
            }
            else if (!clickThrough && button == MouseRight)
            {
                _pressBtn = button;
                _tip.Cut();
                OnWindowContextMenu?.Invoke(x, y);
                return true;
            }
            if (!clickThrough)
            {
                _pressBtn = button;
                return true;
            }
            return false;
        }

        if (_bodyRect.Contains(x, y))
        {
            bool sbAllowed = !clickThrough || SpellbookKnobs.QuickcastOpacity.V > 0.005f;
            if (button == MouseLeft && sbAllowed && _scrollCol.MouseDown(x, y))
            {
                _pressBtn = button;
                _tip.Cut();
                return true;
            }
            for (int i = 0; i < _hits.Count; i++)
            {
                HitItem hit = _hits[i];
                if (!hit.Box.Contains(x, y)) continue;

                if (button == MouseLeft)
                {
                    _pressBtn = button;
                    _tip.Cut();
                    _spellDragArmed = true;
                    _spellDragActive = false;
                    _spellDragStartX = x;
                    _spellDragStartY = y;
                    _spellDragEntry = hit.Entry;
                    return true;
                }
                if (button == MouseRight)
                {
                    _pressBtn = button;
                    _spellDragArmed = false;
                    _spellDragActive = false;
                    _tip.Cut();
                    ReadySpellEntry e = hit.Entry;
                    if (!RustHost.SpellQuickcastRightClickSelf(SpellbookKnobs.QuickcastRightSelf.V, (mods & SdlKeymod.Shift) != 0,
                            e.UsesLeft, e.Info.TargetType, e.Info.Hostile))
                    {
                        OnSpellContextMenu?.Invoke(x, y, e);
                    }
                    else if (e.Info.HasSubSpells)
                    {
                        OnSound?.Invoke(SpellSounds.Button);
                        OnSubSpellMenu?.Invoke(x, y, e, true);
                    }
                    else
                    {
                        FlashSpell(e.SpellId, e.Meta);
                        OnCast?.Invoke(e, true);
                    }
                    return true;
                }
                if (!clickThrough)
                {
                    _pressBtn = button;
                    return true;
                }
                return false;
            }

            if (clickThrough)
                return false;

            if (button == MouseRight)
            {
                _pressBtn = button;
                _tip.Cut();
                OnWindowContextMenu?.Invoke(x, y);
                return true;
            }
        }
        else if (!clickThrough && button == MouseRight)
        {
            _pressBtn = button;
            _tip.Cut();
            OnWindowContextMenu?.Invoke(x, y);
            return true;
        }

        if (clickThrough)
            return false;

        _pressBtn = button;
        return true;
    }

    public bool MouseMove(float x, float y)
    {
        if (!Open) return false;
        _mouseX = x;
        _mouseY = y;

        if (_spellDragArmed && !_spellDragActive)
        {
            float dx = x - _spellDragStartX;
            float dy = y - _spellDragStartY;
            float thresh = 5f * _scale;
            if (dx * dx + dy * dy > thresh * thresh)
            {
                _spellDragActive = true;
                _tip.Cut();
            }
        }
        if (_spellDragActive) return Contains(x, y);

        if (Mover is { Active: true } mover)
        {
            // The frame places the window and calls FrameApplied; locked mid-drag it drops the grab (CancelOnLock) and the
            // window stays put, saving nothing.
            mover.Motion(x, y);
            return true;
        }

        if (_scrollCol.MouseMove(x, y))
            return true;

        if (!HitTest(x, y))
        {
            _hoverHitIdx = -1;
            _hoverMetaIdx = -1;
            _tip.Leave();
            return false;
        }

        return true;
    }

    public bool MouseWheel(float dy)
    {
        if (!Open) return false;
        bool hits = HitTest(_mouseX, _mouseY);
        bool clickThrough = Island || SpellbookKnobs.QuickcastClickThrough.V;
        if (!RustHost.SpellQuickcastWheelConsumes(hits, clickThrough, _scrollCol.Overflows))
            return false;
        if (_scrollCol.Overflows && dy != 0f)
        {
            int notch = dy > 0f ? 1 : -1;
            _scrollCol.Smooth = SpellbookKnobs.Anim.V && UiMotion.SmoothScroll;
            _scrollCol.MouseWheel(notch, 34f * _scale);
        }
        return true;
    }

    public bool Key(int sdlKey, int sdlMods)
    {
        if (sdlKey == 0x1B && (_spellDragActive || _spellDragArmed)) // not-an-offset: SDLK_ESCAPE
        {
            _spellDragArmed = false;
            _spellDragActive = false;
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
            _lastFrameTick = 0;
            return;
        }

        long now = Stopwatch.GetTimestamp();
        float dt = _lastFrameTick != 0
            ? Math.Clamp((float)((double)(now - _lastFrameTick) / Stopwatch.Frequency), 0f, 0.1f)
            : 0f;
        _lastFrameTick = now;

        bool anim = SpellbookKnobs.Anim.V && UiMotion.Enabled;
        float openT = _fade.Tick(now, OpenFadeSec, anim);

        float castFlashSec = anim ? UiMotion.ScaleSec(CastFlashSec) : 0f;
        float flash = 0f;
        if (castFlashSec > 0f && _flashTick != 0)
        {
            double fElapsed = (double)(now - _flashTick) / Stopwatch.Frequency;
            if (fElapsed >= 0.0 && fElapsed < castFlashSec)
                flash = 1f - SpellChrome.EaseOutCubic((float)(fElapsed / castFlashSec));
            else
                _flashTick = 0;
        }
        else if (castFlashSec <= 0f)
        {
            _flashTick = 0;
        }

        _scrollCol.Smooth = anim && UiMotion.SmoothScroll;
        _scrollCol.TickSmooth(dt);

        float openAlpha = openT;
        float slideY = (1f - openT) * OpenSlidePx * _scale;

        bool showMetaBar = snap.HasSpontaneousCaster && snap.OwnedMetaMask != 0;
        if (!showMetaBar)
        {
            _activeMeta = 0;
        }
        else if (_activeMeta != 0 && _activeMeta != MetaAll
                 && (!MetaMagicDef.IsValidSingle(_activeMeta) || (snap.OwnedMetaMask & _activeMeta) == 0))
        {
            _activeMeta = 0;
        }

        float s = _scale;
        float pad = 6f * s;
        bool island = Island;

        // Filter & bucket spells by level (projecting spontaneous spells for the active metamagic filter)
        for (int lv = 0; lv < _byLevel.Length; lv++) _byLevel[lv].Clear();
        _hits.Clear();
        _labelHits.Clear();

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
            byte rel = SpellbookSnapshot.ClassifyRelevance(snap.Target.Kind, e.Info, LookupSpell);
            bool excluded = SpellbookStore.IsExcluded(exclusions, e.SpellId, e.Meta);
            CasterClassView? cv = snap.FindClass(e.MultiClassIdx);
            bool isSpontBase = cv != null && !cv.MemorizesSpells && e.Meta == 0;

            if (!isSpontBase)
            {
                if (_activeMeta != 0 && _activeMeta != MetaAll && e.Meta != _activeMeta) continue;
                totalVisible += TryAddVisible(e, rel, excluded, readyOnly, ctxMode);
                continue;
            }

            if (_activeMeta == 0)
            {
                totalVisible += TryAddVisible(e, rel, excluded, readyOnly, ctxMode);
            }
            else if (_activeMeta == MetaAll)
            {
                totalVisible += TryAddVisible(e, rel, excluded, readyOnly, ctxMode);
                for (int m = 1; m < MetaMagicDef.Bits.Length; m++)
                {
                    byte bit = MetaMagicDef.Bits[m];
                    if ((snap.OwnedMetaMask & bit) == 0) continue;
                    totalVisible += TryAddSpontaneousMeta(snap, cv!, e, bit, rel, exclusions, readyOnly, ctxMode);
                }
            }
            else
            {
                totalVisible += TryAddSpontaneousMeta(snap, cv!, e, _activeMeta, rel, exclusions, readyOnly, ctxMode);
            }
        }

        Span<uint> levelCounts = stackalloc uint[SpellbookSnapshot.MaxLevels];
        for (int lv = 0; lv < SpellbookSnapshot.MaxLevels; lv++)
            levelCounts[lv] = (uint)_byLevel[lv].Count;

        _scrollCol.Native = skin != null;
        _scrollCol.Scale = s;
        if (island) SizeIsland(snap, small, levelCounts, showMetaBar);
        float drawY = Y + slideY;
        float metaBarH = showMetaBar ? MeasureMetaBarHeight(snap, small, MathF.Max(20f, W - pad * 2f), s) : 0f;
        _lastMetaBarH = metaBarH;

        ComputeChromeRects(slideY, metaBarH);
        bool locked = SpellbookKnobs.QuickcastLocked.V;
        float bgAlpha = Math.Clamp(SpellbookKnobs.QuickcastOpacity.V, 0f, 1f);
        float frameAlpha = bgAlpha * openAlpha;

        // Outer panel frame; an island has a faint shade in its place, and its drag strip for a title bar
        if (island)
        {
            if (W > 0f) HudPanelDraw.Backdrop(bg, skin, 1, X, drawY, X + W, drawY + H, frameAlpha);
            if (!locked)
                HudPanelDraw.Grip(fg, _titleRect.X0, _titleRect.Y0, _titleRect.X1, _titleRect.Y1,
                    Mover is { Active: true } || _titleRect.Contains(_mouseX, _mouseY), openAlpha);
        }
        else
        {
            SpellChrome.DrawFrame(bg, skin, X, drawY, X + W, drawY + H, frameAlpha);
        }

        // Title bar only when unlocked
        if (!locked && !island)
        {
            SpellChrome.DrawHeader(bg, skin, X, drawY, X + W, _titleRect.Y1, frameAlpha);
            float titleBase = BaselineIn(_titleRect, text);
            float titleClipX = _closeRect.X0 - pad;
            UiText.Draw(fg, text, "Quickcast", _titleRect.X0 + pad, titleBase, Tx, titleClipX, openAlpha);

            if (openAlpha > 0.1f)
            {
                bool hoverClose = _closeRect.Contains(_mouseX, _mouseY);
                SpellChrome.DrawClose(bg, skin, small, _closeRect.X0, _closeRect.Y0, _closeRect.X1, _closeRect.Y1, hoverClose, openAlpha, hoverClose && _pressClose);
            }
        }

        // Spontaneous metamagic selector bar (drawn before empty-list return so user can always switch back)
        _metaHits.Clear();
        if (showMetaBar && _metaBarRect.H > 0f)
            DrawMetaBar(snap, skin, bg, fg, small, openAlpha, s);

        // Body background
        if (!island) SpellChrome.DrawPanel(bg, skin, _bodyRect.X0, _bodyRect.Y0, _bodyRect.X1, _bodyRect.Y1, frameAlpha);

        _scrollCol.SetRect(_bodyRect.X0, _bodyRect.Y0, _bodyRect.W, _bodyRect.H);

        if (totalVisible == 0)
        {
            _scrollCol.ContentH = 0f;
            _scrollCol.Reset();
            _prevMaxOffset = 0f;
            _lastGrowBottom = GrowsUp;
            _lastAscending = SpellbookKnobs.QuickcastAscending.V;
            _hasScrollLayout = true;
            _scrollAnchorReset = false;
            _hoverHitIdx = -1;
            if (!island)
            {
                string emptyMsg = snap.ReadySpells.Count == 0 ? "No castable spells" : "No ready spells";
                DrawCentered(fg, small, emptyMsg, _bodyRect, Tx3, openAlpha);
            }
            if (!locked && !island) DrawResizeGrip(fg, slideY, openAlpha);
            UpdateHoverTooltip();
            return;
        }

        // Scrollable clipped body draw
        bool compact = SpellbookKnobs.QuickcastCompact.V;
        bool growBottom = GrowsUp;
        bool ascending = SpellbookKnobs.QuickcastAscending.V;
        float innerPad = 4f * s;
        float contentX0 = _bodyRect.X0 + innerPad;

        bool islandGrid = island && compact;
        float availWNoBar = MathF.Max(20f, (_bodyRect.X1 - innerPad) - contentX0);
        if (islandGrid) availWNoBar = MathF.Min(availWNoBar, _islandSpellW);
        float contentH = RustHost.SpellQuickcastMeasureContentHeight(levelCounts, compact, availWNoBar, s);
        bool overflows = _bodyRect.H > 0f && contentH > _bodyRect.H;
        float contentX1 = overflows
            ? _bodyRect.X1 - _scrollCol.Width - 2f * s
            : _bodyRect.X1 - innerPad;
        float availW = MathF.Max(20f, contentX1 - contentX0);
        if (islandGrid)
        {
            availW = MathF.Min(availW, _islandSpellW);
            if (_growLeft) contentX0 = contentX1 - availW;
        }
        if (overflows && compact && availW != availWNoBar)
            contentH = RustHost.SpellQuickcastMeasureContentHeight(levelCounts, compact, availW, s);

        _scrollCol.ContentH = contentH;
        float newMax = _scrollCol.MaxOffset;
        bool resetAnchor = _scrollAnchorReset || !_hasScrollLayout || growBottom != _lastGrowBottom || ascending != _lastAscending;
        if (resetAnchor || (growBottom && MathF.Abs(newMax - _prevMaxOffset) > 0.001f))
        {
            _scrollCol.Offset = RustHost.SpellQuickcastAdjustScrollOffset(
                _scrollCol.Offset, _prevMaxOffset, newMax, growBottom, resetAnchor);
            if (resetAnchor) _scrollCol.SnapSmooth();
        }
        _scrollCol.Clamp();
        _prevMaxOffset = newMax;
        _lastGrowBottom = growBottom;
        _lastAscending = ascending;
        _hasScrollLayout = true;
        _scrollAnchorReset = false;

        float headerH = 18f * s;

        bg.ClipX(_bodyRect.X0 + 1f, _bodyRect.X1 - 1f);
        bg.ClipY(_bodyRect.Y0 + 1f, _bodyRect.Y1 - 1f);
        fg.ClipX(_bodyRect.X0 + 1f, _bodyRect.X1 - 1f);
        fg.ClipY(_bodyRect.Y0 + 1f, _bodyRect.Y1 - 1f);

        float curY = RustHost.SpellQuickcastContentStartY(
            _bodyRect.Y0, _bodyRect.H, innerPad, contentH, _scrollCol.DisplayOffset, growBottom);

        for (int i = 0; i < SpellbookSnapshot.MaxLevels; i++)
        {
            int lv = ascending ? i : SpellbookSnapshot.MaxLevels - 1 - i;
            List<VisibleItem> list = _byLevel[lv];
            if (list.Count == 0) continue;

            if (compact)
            {
                curY = DrawCompactLevel(lv, list, contentX0, availW, curY, bgAlpha, openAlpha, flash, bg, fg, small, icons);
            }
            else
            {
                if (curY + headerH > _bodyRect.Y0 && curY < _bodyRect.Y1)
                {
                    Fill(bg, contentX0, curY, contentX1, curY + headerH, CatBg, openAlpha);
                    _labelHits.Add(new Rect(contentX0, curY, contentX1, curY + headerH));
                    float hBase = curY + (headerH - small.LineHeight) * 0.5f + small.Ascent;
                    string lvLabel = (uint)lv < (uint)LevelHeaders.Length ? LevelHeaders[lv] : $"Level {lv}";
                    UiText.Draw(fg, small, lvLabel, contentX0 + 4f * s, hBase, Tx2, contentX1 - 4f * s, openAlpha);
                }
                curY += headerH + 2f * s;

                curY = DrawListLevel(list, contentX0, contentX1, curY, openAlpha, flash, bg, fg, small, icons);
                curY += 4f * s;
            }
        }

        bg.ClearClip();
        fg.ClearClip();

        if (_scrollCol.Overflows && frameAlpha > 0.005f)
        {
            bool sbHot = _scrollCol.Dragging || _scrollCol.OverBar(_mouseX, _mouseY);
            _scrollCol.Draw(bg, C(sbHot ? Accent : Frame2), skin, sbHot, frameAlpha);
        }

        if (!locked && !island) DrawResizeGrip(fg, slideY, openAlpha);

        UpdateHoverTooltip();
    }

    public void DrawTooltip(VertexBatch batch, GlyphAtlas small, int vw, int vh, Skin? skin)
    {
        if (!Open) return;
        _tip.DrawThemed(batch, small, skin, vw, vh);
    }

    private float DrawListLevel(List<VisibleItem> list, float x0, float x1, float curY, float openAlpha, float flash,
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
            _hits.Add(new HitItem(box, item.Entry, item.Relevance, item.Visibility));

            bool hovered = mouseInBody && box.Contains(_mouseX, _mouseY);
            bool dimmed = item.Visibility == QcVis.Dimmed;
            bool highlighted = item.Visibility == QcVis.Highlighted;
            bool flashing = flash > 0.005f && item.Entry.SpellId == _flashSpellId && item.Entry.Meta == _flashMeta;
            float alpha = (dimmed ? 0.42f : 1f) * openAlpha;

            if (hovered)
            {
                Fill(bg, x0, y0, x1, y1, Selected, 0.45f * openAlpha);
                Outline(bg, x0, y0, x1, y1, highlighted ? Accent : Accent2, (highlighted ? 1f : 0.6f) * openAlpha);
            }
            else if (highlighted)
            {
                Fill(bg, x0, y0, x1, y1, Selected, (dimmed ? 0.45f : 0.75f) * openAlpha);
                Outline(bg, x0, y0, x1, y1, Accent, openAlpha);
            }
            else
            {
                Fill(bg, x0, y0, x1, y1, SubBg, (dimmed ? 0.65f : 1f) * openAlpha);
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

            string usesStr = item.Entry.UsesLeft < ListUsesLabels.Length
                ? ListUsesLabels[item.Entry.UsesLeft]
                : $"x{item.Entry.UsesLeft}";
            float usesW = UiText.Measure(small, usesStr);
            float usesX = x1 - usesW - 5f * s;
            ChromeCol usesCol = item.Entry.UsesLeft == 0 ? Tx3 : highlighted ? Accent : Tx;
            UiText.Draw(fg, small, usesStr, usesX, baseY, usesCol, x1 - 2f * s, alpha);

            float rightLimit = usesX - 4f * s;

            if (item.Entry.Info.HasSubSpells)
            {
                const string subMark = ">";
                float sw = UiText.Measure(small, subMark);
                float sx = rightLimit - sw;
                if (sx > ix + iconSz + 18f * s)
                {
                    UiText.Draw(fg, small, subMark, sx, baseY, Accent2, rightLimit, alpha);
                    rightLimit = sx - 3f * s;
                }
            }

            if (item.Excluded)
            {
                const string exclTag = "[hidden]";
                float ew = UiText.Measure(small, exclTag);
                float ex = rightLimit - ew;
                if (ex > ix + iconSz + 24f * s)
                {
                    UiText.Draw(fg, small, exclTag, ex, baseY, Warn, rightLimit, 0.85f * openAlpha);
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

            if (flashing)
            {
                float fa = flash * openAlpha;
                Fill(fg, x0, y0, x1, y1, Accent, 0.24f * fa);
                Outline(fg, x0, y0, x1, y1, Accent, 0.85f * fa);
                SpellChrome.DrawBrackets(fg, x0, y0, x1, y1, 7f * s, MathF.Max(1.5f, 1.75f * s), Accent, fa);
            }
            else if (hovered)
            {
                SpellChrome.DrawBrackets(fg, x0, y0, x1, y1, 5f * s, MathF.Max(1f, 1.25f * s), Accent, 0.85f * openAlpha);
            }
        }

        return curY;
    }

    private float DrawCompactLevel(int lv, List<VisibleItem> list, float x0, float availW, float curY, float bgAlpha,
                                   float openAlpha, float flash, VertexBatch bg, VertexBatch fg, GlyphAtlas small, List<SpellIconQuad> icons)
    {
        float s = _scale;
        float tileSz = 34f * s;
        float gap = 4f * s;
        float gutterW = 22f * s;

        // An island growing left has its level labels at the right, where it holds still, and its icons run left of them.
        bool mirror = Island && _growLeft;
        float gx0 = mirror ? x0 + availW - gutterW : x0;
        float gx1 = gx0 + gutterW;
        float iconsX0 = mirror ? gx0 - gap - tileSz : gx1 + gap;
        float iconStep = mirror ? -(tileSz + gap) : tileSz + gap;
        float iconsAvailW = MathF.Max(tileSz, availW - gutterW - gap);
        int cols = Math.Max(1, (int)((iconsAvailW + gap) / (tileSz + gap)));
        int totalRows = (list.Count + cols - 1) / cols;
        float levelH = totalRows * tileSz + (totalRows - 1) * gap;

        float gy0 = curY;
        float gy1 = curY + levelH;
        if (gy1 > _bodyRect.Y0 && gy0 < _bodyRect.Y1)
        {
            float gutterAlpha = (bgAlpha > 0.01f ? bgAlpha * 0.9f : 0.65f) * openAlpha;
            _labelHits.Add(new Rect(gx0, gy0, gx1, gy1));
            Fill(bg, gx0, gy0, gx1, gy1, HeaderBg, gutterAlpha);
            Outline(bg, gx0, gy0, gx1, gy1, ColBorder, openAlpha);
            string roman = (uint)lv < (uint)RomanLevels.Length ? RomanLevels[lv] : lv.ToString();
            DrawCentered(fg, small, roman, new Rect(gx0, gy0, gx1, gy1), Accent, openAlpha);
        }

        bool mouseInBody = _bodyRect.Contains(_mouseX, _mouseY);

        for (int i = 0; i < list.Count; i++)
        {
            int col = i % cols;
            int row = i / cols;
            float tx0 = iconsX0 + col * iconStep;
            float ty0 = curY + row * (tileSz + gap);
            float tx1 = tx0 + tileSz;
            float ty1 = ty0 + tileSz;

            if (ty1 <= _bodyRect.Y0 || ty0 >= _bodyRect.Y1) continue;

            VisibleItem item = list[i];
            var box = new Rect(tx0, ty0, tx1, ty1);
            _hits.Add(new HitItem(box, item.Entry, item.Relevance, item.Visibility));

            bool hovered = mouseInBody && box.Contains(_mouseX, _mouseY);
            bool dimmed = item.Visibility == QcVis.Dimmed;
            bool highlighted = item.Visibility == QcVis.Highlighted;
            bool flashing = flash > 0.005f && item.Entry.SpellId == _flashSpellId && item.Entry.Meta == _flashMeta;
            float alpha = (dimmed ? 0.38f : 1f) * openAlpha;

            if (hovered)
                Fill(bg, tx0, ty0, tx1, ty1, Selected, 0.45f * openAlpha);
            else
                Fill(bg, tx0, ty0, tx1, ty1, SubBg, (dimmed ? 0.65f : 1f) * openAlpha);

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

            if (flashing)
            {
                float fa = flash * openAlpha;
                Fill(fg, tx0, ty0, tx1, ty1, Accent, 0.28f * fa);
                Outline(fg, tx0, ty0, tx1, ty1, Accent, 0.9f * fa);
            }
            else if (hovered)
                Outline(fg, tx0, ty0, tx1, ty1, Accent2, openAlpha);
            else if (highlighted)
                Outline(fg, tx0, ty0, tx1, ty1, Accent, openAlpha);
            else if (item.Excluded)
                Outline(fg, tx0, ty0, tx1, ty1, Warn, 0.75f * openAlpha);
            else
                Outline(fg, tx0, ty0, tx1, ty1, Border, openAlpha);

            string usesStr = item.Entry.UsesLeft < UsesLabels.Length
                ? UsesLabels[item.Entry.UsesLeft]
                : item.Entry.UsesLeft.ToString();
            float uw = UiText.Measure(small, usesStr) + 4f * s;
            float uh = small.LineHeight * 0.9f;
            float ux0 = MathF.Max(tx0 + 1f, tx1 - uw - 1f);
            float uy0 = MathF.Max(ty0 + 1f, ty1 - uh - 1f);
            Fill(fg, ux0, uy0, tx1 - 1f, ty1 - 1f, PanelBg, 0.85f * openAlpha);
            UiText.Draw(fg, small, usesStr, ux0 + 2f * s, uy0 + small.Ascent * 0.9f,
                item.Entry.UsesLeft == 0 ? Tx3 : Tx, tx1 - 1f, alpha);

            if (item.Entry.Info.HasSubSpells)
            {
                const string subMark = ">";
                float sw = UiText.Measure(small, subMark) + 3f * s;
                float sh = small.LineHeight * 0.85f;
                float sx1 = MathF.Min(tx1 - 1f, tx0 + 1f + sw);
                float sy1 = MathF.Min(ty1 - 1f, ty0 + 1f + sh);
                Fill(fg, tx0 + 1f, ty0 + 1f, sx1, sy1, PanelBg, 0.85f * openAlpha);
                UiText.Draw(fg, small, subMark, tx0 + 2.5f * s, ty0 + 1f + small.Ascent * 0.85f, Accent2, sx1, alpha);
            }

            string metaLetter = MetaMagicDef.ShortLetter(item.Entry.Meta);
            if (metaLetter.Length > 0)
            {
                float mw = UiText.Measure(small, metaLetter) + 3.5f * s;
                float mh = small.LineHeight * 0.85f;
                float mx0 = MathF.Max(tx0 + 1f, tx1 - 1f - mw);
                float my1 = MathF.Min(ty1 - 1f, ty0 + 1f + mh);
                Fill(fg, mx0, ty0 + 1f, tx1 - 1f, my1, PanelBg, 0.88f * openAlpha);
                UiText.Draw(fg, small, metaLetter, mx0 + 1.75f * s, ty0 + 1f + small.Ascent * 0.85f, Accent2, tx1 - 1f, alpha);
            }

            if (flashing)
                SpellChrome.DrawBrackets(fg, tx0, ty0, tx1, ty1, 8f * s, MathF.Max(1.5f, 2f * s), Accent, flash * openAlpha);
            else if (hovered)
                SpellChrome.DrawBrackets(fg, tx0, ty0, tx1, ty1, 6f * s, MathF.Max(1.25f, 1.5f * s), Accent, 0.85f * openAlpha);
        }

        return curY + levelH + gap + 2f * s;
    }

    private void DrawResizeGrip(VertexBatch fg, float yOff, float openAlpha)
    {
        bool hot = Mover is { Resizing: true }
            || (Contains(_mouseX, _mouseY) && _mouseX >= X + W - ResizeCornerPx && _mouseY >= Y + H - ResizeCornerPx);
        ChromeCol col = hot ? Accent2 : Tx3;
        float a = (hot ? 0.85f : 0.45f) * openAlpha;
        float x1 = X + W - 3f;
        float y1 = Y + yOff + H - 3f;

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
        Mover?.Cancel();
        _pressBtn = 0;
        _pressClose = false;
        _hasPressMeta = false;
        _scrollCol.MouseUp();
        _spellDragArmed = false;
        _spellDragActive = false;
        _lastFrameTick = 0;
        _flashTick = 0;
        _tip.Cut();
        OnClose?.Invoke();
    }

    private int TryAddVisible(ReadySpellEntry e, byte rel, bool excluded, bool readyOnly, byte ctxMode)
    {
        byte vis = RustHost.SpellQuickcastVisible(e.UsesLeft, readyOnly, excluded, ShowExcluded, rel, ctxMode);
        if (vis == QcVis.Hidden) return 0;
        int lv = Math.Clamp((int)e.SpellLevel, 0, SpellbookSnapshot.MaxLevels - 1);
        _byLevel[lv].Add(new VisibleItem(e, rel, vis, excluded));
        return 1;
    }

    private int TryAddSpontaneousMeta(
        SpellbookSnapshot snap, CasterClassView cv, ReadySpellEntry baseEntry, byte metaBit,
        byte rel, HashSet<uint> exclusions, bool readyOnly, byte ctxMode)
    {
        byte eff = snap.EffectiveSpellLevel(baseEntry.SpellLevel, metaBit, baseEntry.Info.AllowedMeta);
        if (eff >= SpellbookSnapshot.MaxLevels) return 0;
        byte uses = cv.MinAbilityMet[eff] ? cv.SpellsPerDayLeft[eff] : (byte)0;
        var projected = new ReadySpellEntry(
            baseEntry.SpellId, baseEntry.MultiClassIdx, baseEntry.ClassId, eff,
            baseEntry.DomainLevel, metaBit, Spontaneous: false, uses, baseEntry.Info);
        bool excluded = SpellbookStore.IsExcluded(exclusions, baseEntry.SpellId, metaBit);
        return TryAddVisible(projected, rel, excluded, readyOnly, ctxMode);
    }

    private static bool UseShortMetaLabels(SpellbookSnapshot snap, GlyphAtlas small, float availW, float s)
    {
        float gap = 3f * s;
        float padX = 8f * s;
        float sum = UiText.Measure(small, MetaMagicDef.PillLong(0)) + padX + gap + UiText.Measure(small, "All") + padX;
        for (int i = 1; i < MetaMagicDef.Bits.Length; i++)
        {
            if ((snap.OwnedMetaMask & MetaMagicDef.Bits[i]) == 0) continue;
            sum += UiText.Measure(small, MetaMagicDef.PillLong(i)) + padX + gap;
        }
        return sum > availW;
    }

    private static float MeasureMetaBarHeight(SpellbookSnapshot snap, GlyphAtlas small, float availW, float s)
    {
        float rowH = 19f * s;
        float gap = 3f * s;
        bool useShort = UseShortMetaLabels(snap, small, availW, s);
        float padX = (useShort ? 6f : 8f) * s;

        int rows = 1;
        float curX = 0f;
        void Place(string lbl)
        {
            float pw = UiText.Measure(small, lbl) + padX;
            if (curX > 0f && curX + pw > availW)
            {
                rows++;
                curX = 0f;
            }
            curX += pw + gap;
        }

        Place(useShort ? MetaMagicDef.PillShort(0) : MetaMagicDef.PillLong(0));
        for (int i = 1; i < MetaMagicDef.Bits.Length; i++)
        {
            if ((snap.OwnedMetaMask & MetaMagicDef.Bits[i]) == 0) continue;
            Place(useShort ? MetaMagicDef.PillShort(i) : MetaMagicDef.PillLong(i));
        }
        Place("All");
        return rows * rowH + (rows - 1) * gap;
    }

    private void DrawMetaBar(SpellbookSnapshot snap, Skin? skin, VertexBatch bg, VertexBatch fg, GlyphAtlas small, float openAlpha, float s)
    {
        float availW = MathF.Max(20f, _metaBarRect.W);
        float rowH = 19f * s;
        float gap = 3f * s;
        bool useShort = UseShortMetaLabels(snap, small, availW, s);
        float padX = (useShort ? 6f : 8f) * s;

        float x = _metaBarRect.X0;
        float y = _metaBarRect.Y0;
        float maxX = _metaBarRect.X1;

        void DrawPill(string label, byte metaVal, sbyte cost)
        {
            float pw = MathF.Min(UiText.Measure(small, label) + padX, availW);
            if (x > _metaBarRect.X0 && x + pw > maxX + 0.5f)
            {
                x = _metaBarRect.X0;
                y += rowH + gap;
            }
            var box = new Rect(x, y, MathF.Min(x + pw, maxX), y + rowH);
            bool sel = _activeMeta == metaVal;
            bool hov = box.Contains(_mouseX, _mouseY);
            bool pressed = hov && _hasPressMeta && _pressMetaVal == metaVal;
            SpellChrome.DrawTab(bg, skin, box.X0, box.Y0, box.X1, box.Y1, active: sel, hot: hov, alpha: (sel ? 1f : 0.85f) * openAlpha, pressed: pressed);
            if (sel)
                Outline(fg, box.X0, box.Y0, box.X1, box.Y1, Accent, 0.9f * openAlpha);
            else if (hov)
                Outline(fg, box.X0, box.Y0, box.X1, box.Y1, Accent2, 0.7f * openAlpha);
            float po = UiChrome.PressOffset(pressed);
            DrawCentered(fg, small, label, new Rect(box.X0 + po, box.Y0 + po, box.X1, box.Y1), sel ? Hi : hov ? Tx : Tx2, openAlpha);
            _metaHits.Add(new MetaHitItem(box, metaVal, cost));
            x = box.X1 + gap;
        }

        DrawPill(useShort ? MetaMagicDef.PillShort(0) : MetaMagicDef.PillLong(0), 0, 0);
        for (int i = 1; i < MetaMagicDef.Bits.Length; i++)
        {
            byte bit = MetaMagicDef.Bits[i];
            if ((snap.OwnedMetaMask & bit) == 0) continue;
            DrawPill(useShort ? MetaMagicDef.PillShort(i) : MetaMagicDef.PillLong(i), bit, snap.MetaCosts[i]);
        }
        DrawPill("All", MetaAll, 0);
    }

    private void UpdateHoverTooltip()
    {
        if (_spellDragActive)
        {
            _hoverHitIdx = -1;
            _hoverMetaIdx = -1;
            _tip.Leave();
            return;
        }
        _hoverMetaIdx = -1;
        if (_metaHits.Count > 0 && _metaBarRect.Contains(_mouseX, _mouseY))
        {
            for (int i = 0; i < _metaHits.Count; i++)
            {
                if (_metaHits[i].Box.Contains(_mouseX, _mouseY))
                {
                    _hoverMetaIdx = i;
                    break;
                }
            }
        }
        if (_hoverMetaIdx >= 0)
        {
            _hoverHitIdx = -1;
            MetaHitItem mh = _metaHits[_hoverMetaIdx];
            var mkey = new TipKey(unchecked((byte)mh.Cost), mh.Meta, IsMetaBar: true, MetaMagicDef.LabelVersion);
            if (!_hasTipKey || mkey != _lastTipKey)
            {
                _lastTipKey = mkey;
                _hasTipKey = true;
                _tipKeyObj = new object();
                _tipText = mh.Meta == 0
                    ? "Normal spells (no metamagic)"
                    : mh.Meta == MetaAll
                        ? "All spells (Normal + owned metamagic)"
                        : $"{MetaMagicDef.FullName(mh.Meta)} ({MetaMagicDef.FormatCost(mh.Cost)} lv)";
            }
            _tip.Hover(_tipKeyObj, _tipText, mh.Box.X0, mh.Box.Y0, mh.Box.Y1);
            return;
        }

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
        var key = new TipKey(e.SpellId, e.Meta, IsMetaBar: false, MetaMagicDef.LabelVersion);
        if (!_hasTipKey || key != _lastTipKey)
        {
            _lastTipKey = key;
            _hasTipKey = true;
            _tipKeyObj = new object();
            string baseName = MetaMagicDef.FormatSpellName(e.Info.Name, e.Meta);
            _tipText = e.Info.HasSubSpells ? $"{baseName} ({e.Info.SubSpells.Length} sub-spells)" : baseName;
        }
        _tip.Hover(_tipKeyObj, _tipText, hit.Box.X0, hit.Box.Y0, hit.Box.Y1);
    }

    /// <summary>Puts the title-bar drag on a framework mover attached to <paramref name="w"/> (cold, once) and answers
    /// it. The window shows no move cursor, so it drops the frame's cursor zones; the frame neither clamps (the window
    /// clamps to the viewport it was laid out in) nor waits for a threshold (the press grabs, and every release saves),
    /// and a lock taken mid-drag cancels the drag.</summary>
    public WindowFrame AttachFrame(Window w)
    {
        Mover = new WindowFrame(w)
        {
            MoveAnywhere = true,
            Clamp = false,
            Cursor = FrameCursor.None,   // the window shows no move or resize cursor
            Locked = static () => SpellbookKnobs.QuickcastLocked.V,
            CancelOnLock = true,
            // The corner grip and the right and bottom bands, in unscaled px; a resize is never snapped, and a floor above
            // the room to the screen's edge gives way to it.
            ResizeEdges = Island ? (byte)0 : WindowEdges,
            GripPx = ResizeCornerPx,
            EdgePx = ResizeEdgePx,
            ZoneScale = static () => 1f,
            ResizeSnap = FrameResizeSnap.None,
            MinSize = ResizeFloor,
            MaxSize = ResizeCap,
            MinBoundedByMax = true,
            OnApplied = FrameApplied,
            OnPlaced = resize =>
            {
                if (resize) OnResized?.Invoke(W, H);
                else OnMoved?.Invoke(X, Y);
            },
        };
        SyncMoverRect();
        return Mover;
    }

    private const byte WindowEdges = (byte)(RustHost.FrameEdgeRight | RustHost.FrameEdgeBottom);

    private (float W, float H) ResizeFloor() => (MinDesignW * _scale, MinDesignH * _scale);

    private (float W, float H) ResizeCap()
        => (MathF.Max(80f, MathF.Min(_vw - 16f, _vw - X)), MathF.Max(80f, MathF.Min(_vh - 16f, _vh - Y)));

    /// <summary>The frame placed the window (a move's position or a resize's size): take it, keep it on screen, and re-lay
    /// the chrome. A resize leaves the position to the window, which only the clamp moves.</summary>
    private void FrameApplied(bool resize)
    {
        Window w = Mover!.Window;
        if (resize) { W = w.W; H = w.H; }
        else { X = w.X; Y = w.Y; }
        ClampToViewport();
        if (TakeCorner()) PlaceIsland();
        ComputeChromeRects();
        SyncMoverRect();
    }

    /// <summary>The mover's window carries the quickcast rect: the frame grabs and snaps from it, and it is the rect the
    /// window registers as a snap target.</summary>
    private void SyncMoverRect()
    {
        if (Mover is not { } mover) return;
        Window w = mover.Window;
        w.X = X; w.Y = Y; w.W = W; w.H = H;
    }

    /// <summary>Ends a title-bar drag or a resize where it stands with nothing saved (a close the window did not run
    /// itself, or focus lost).</summary>
    public void CancelPlacement() => Mover?.Cancel();

    /// <summary>The game window lost focus (an Alt-Tab with a button held): the drag, the resize and the scrollbar drag
    /// end where they stand with nothing saved. The press stays the window's, so the late release is still swallowed.</summary>
    public void FocusLost()
    {
        CancelPlacement();
        _scrollCol.MouseUp();
    }

    private void ClampToViewport()
    {
        X = Math.Clamp(X, 0f, MathF.Max(0f, _vw - W));
        Y = Math.Clamp(Y, 0f, MathF.Max(0f, _vh - H));
    }

    private void ComputeChromeRects(float yOff = 0f, float metaBarH = -1f)
    {
        float s = _scale;
        float pad = 6f * s;
        float by = Y + yOff;
        float mH = metaBarH >= 0f ? metaBarH : _lastMetaBarH;

        float contentTop, contentBottom = by + H - pad;
        if (Island)
        {
            // The drag strip lies on the side the island grows from.
            float head = IslandHeadH;
            _closeRect = Nowhere;
            _titleRect = head <= 0f ? Nowhere
                : _growUp ? new Rect(X, by + H - head, X + W, by + H)
                : new Rect(X, by, X + W, by + head);
            contentTop = by + pad + (_growUp ? 0f : head);
            contentBottom -= _growUp ? head : 0f;
        }
        else if (SpellbookKnobs.QuickcastLocked.V)
        {
            _titleRect = default;
            _closeRect = default;
            contentTop = by + pad;
        }
        else
        {
            float titleH = 24f * s;
            float closeSz = 16f * s;

            _titleRect = new Rect(X + 1f, by + 1f, X + W - 1f, by + 1f + titleH);
            _closeRect = new Rect(X + W - pad - closeSz, by + 1f + (titleH - closeSz) * 0.5f,
                                  X + W - pad, by + 1f + (titleH + closeSz) * 0.5f);
            contentTop = _titleRect.Y1 + 5f * s;
        }

        CxQuickcastChromeBands bands = RustHost.SpellQuickcastChromeBands(
            contentTop, contentBottom, mH, 4f * s, GrowsUp);
        _metaBarRect = bands.MetaY1 > bands.MetaY0
            ? new Rect(X + pad, bands.MetaY0, X + W - pad, bands.MetaY1)
            : default;
        _bodyRect = new Rect(X + pad, bands.BodyY0, X + W - pad, bands.BodyY1);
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
