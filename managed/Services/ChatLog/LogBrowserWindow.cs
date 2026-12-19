using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.ChatLog;

/// <summary>
/// Pure virtualized in-game Chat Log Browser window. Fetches only the visible row window (+ overscan) from Rust
/// via <see cref="RustHost.ChatLogViewRowsRaw"/>, emits zero-alloc steady-state frames into the caller's
/// <see cref="VertexBatch"/> and <see cref="Skin"/>, and uses shared CX UI primitives (<see cref="WindowFrame"/>,
/// <see cref="ScrollColumn"/>, <see cref="Dropdown"/>, <see cref="TextInput"/>, <see cref="WindowOpenFade"/>, <see cref="UiChrome"/>).
/// </summary>
internal sealed class LogBrowserWindow
{
    public const float FacePx = 20f, SmallPx = 16f;
    private const int SnapSlot = 22; // free slot in WindowSnap.Order (8..19, 21..23)
    private const float MinW = 640f, MinH = 420f;
    private const float DefaultW = 1360f, DefaultH = 860f;
    private const float SidebarBaseW = 270f;
    private const float HeaderBaseH = 40f;
    private const float FooterBaseH = 32f;
    private const float SearchBaseH = 38f;
    private const float FilterBaseH = 34f;
    private const float ErrorBaseH = 26f;
    private const float PadBase = 8f;
    private const int OverscanRows = 6;
    private const int FetchBufferCap = 256;
    private const int BlockSize = 64;
    private const float OpenFadeSec = 0.14f;
    private const uint AllSpeechChannels = 0x0001u | 0x0002u | 0x0004u | 0x0008u | 0x0040u | 0x0400u; // not-an-offset: chat channel bitmask
    private const uint AllChannelsMask = 0x0001u | 0x0002u | 0x0004u | 0x0008u | 0x0010u | 0x0020u | 0x0040u | 0x0080u | 0x0400u; // not-an-offset: chat channel bitmask

    // SDL2 keysyms used locally (matches SDL_keycode.h).
    private const uint SdlkEscape = 27u;
    private const uint SdlkBackspace = 8u;
    private const uint SdlkReturn = 13u;
    private const uint SdlkKpEnter = 0x40000058u; // not-an-offset: SDL keycode
    private const uint SdlkTab = 9u;
    private const uint SdlkA = 'a';
    private const uint SdlkC = 'c';
    private const uint SdlkF = 'f';
    private const uint SdlkUp = 0x40000052u; // not-an-offset: SDL keycode
    private const uint SdlkDown = 0x40000051u; // not-an-offset: SDL keycode
    private const uint SdlkPageUp = 0x4000004Bu; // not-an-offset: SDL keycode
    private const uint SdlkPageDown = 0x4000004Eu; // not-an-offset: SDL keycode
    private const uint SdlkHome = 0x4000004Au; // not-an-offset: SDL keycode
    private const uint SdlkEnd = 0x4000004Du; // not-an-offset: SDL keycode

    private enum FocusField : byte { None = 0, Search = 1, SessionFilter = 2 }
    private enum BtnId : byte
    {
        None = 0,
        Sessions, Folder, ExportTxt, CopyLegacy, Copy, Close,
        AllSessions,
        SearchClear, CaseToggle, RegexToggle, ModeToggle, ContextDrop,
        PrevMatch, NextMatch,
        SpeakerDrop, ServerDrop, CharDrop,
        FollowTail,
    }

    private readonly struct RectF(float x, float y, float w, float h)
    {
        public readonly float X = x, Y = y, W = w, H = h;
        public float R => X + W;
        public float B => Y + H;
        public bool Contains(float px, float py) => px >= X && px < X + W && py >= Y && py < Y + H;
    }

    private readonly struct ChannelPill(string label, uint bit, bool isAll, bool isArea, uint rgb)
    {
        public readonly string Label = label;
        public readonly uint Bit = bit;
        public readonly bool IsAll = isAll;
        public readonly bool IsArea = isArea;
        public readonly uint Rgb = rgb;
    }

    private static readonly ChannelPill[] Pills =
    {
        new("All", AllChannelsMask, isAll: true, isArea: false, 0xD8DCE4u),
        new("RP", 0x0001u | 0x0002u | 0x0004u | 0x0008u | 0x0040u | 0x0400u, isAll: false, isArea: false, 0xE6D8B8u),
        new("Talk", 0x0001u, isAll: false, isArea: false, 0xE8E8E8u),
        new("Tell", 0x0002u, isAll: false, isArea: false, 0x7CE67Cu),
        new("Whisper", 0x0008u, isAll: false, isArea: false, 0xA9C7E8u),
        new("Shout", 0x0004u, isAll: false, isArea: false, 0xFFBC6Eu),
        new("Party", 0x0040u, isAll: false, isArea: false, 0xFFD966u),
        new("DM", 0x0400u, isAll: false, isArea: false, 0xFF8C7Au),
        new("Combat", 0x0010u, isAll: false, isArea: false, 0xE09F7Du),
        new("Server", 0x0020u, isAll: false, isArea: false, 0x99CCFFu),
        new("Feedback", 0x0080u, isAll: false, isArea: false, 0xB8C4D4u),
        new("Area", ChatLogFlags.AreaChannel, isAll: false, isArea: true, 0x8ECDC8u),
    };

    private static readonly string[] ContextLabels = { "±0", "±3", "±5" };
    private static readonly byte[] ContextValues = { 0, 3, 5 };

    private static readonly object[] BtnTipKeys = CreateKeys(20);
    private static readonly string[] BtnTips =
    {
        "",
        "Show or hide the session browser sidebar.",
        "Open the chat logs folder in your file manager and copy its path.",
        "Export the selected messages (or whole view) to a .txt file in chat/exports.",
        "Copy selected messages (or whole view) in legacy NWN log format (Ctrl+Shift+C).",
        "Copy selected messages (or whole view) in CX format (Ctrl+C).",
        "Close the Chat Log Browser (Esc).",
        "Search across all archived sessions and show match count badges.",
        "Clear the search box.",
        "Match letter case exactly.",
        "Interpret search text as a regular expression.",
        "Switch between Filter mode (matching rows only) and Jump mode (all rows).",
        "Number of surrounding context lines shown around each search match.",
        "Jump to the previous search match (Shift+Enter).",
        "Jump to the next search match (Enter).",
        "Filter messages by speaker name.",
        "Filter the session list by server.",
        "Filter the session list by character.",
        "Automatically scroll to the newest message in the live session.",
    };

    private static readonly object[] PillTipKeys = CreateKeys(Pills.Length);
    private static readonly string[] PillTips =
    {
        "Show all channels. Right-click to reset.",
        "Toggle all RP speech channels (Talk, Tell, Whisper, Shout, Party, DM). Right-click to solo.",
        "Toggle Talk channel. Right-click to solo.",
        "Toggle Tell channel. Right-click to solo.",
        "Toggle Whisper channel. Right-click to solo.",
        "Toggle Shout channel. Right-click to solo.",
        "Toggle Party channel. Right-click to solo.",
        "Toggle DM channel. Right-click to solo.",
        "Toggle Combat rolls and hits. Right-click to solo.",
        "Toggle Server messages. Right-click to solo.",
        "Toggle Feedback lines (XP, items, etc.). Right-click to solo.",
        "Toggle area transition dividers (CX logs only). Right-click to solo.",
    };

    private static object[] CreateKeys(int n)
    {
        var arr = new object[n];
        for (int i = 0; i < n; i++) arr[i] = new object();
        return arr;
    }

    public readonly struct PortraitDraw(float x, float y, float w, float h, string resref, float alpha)
    {
        public readonly float X = x, Y = y, W = w, H = h;
        public readonly string Resref = resref;
        public readonly float Alpha = alpha;
    }

    private readonly struct WrapSpan(int start, int len)
    {
        public readonly int Start = start;
        public readonly int Len = len;
    }

    private sealed class DecodedRow
    {
        public uint LineIndex;
        public uint Channel;
        public byte Flags;
        public byte Hour, Minute, Second;
        public string TimeStr = "";
        public string TagStr = "";
        public string Speaker = "";
        public string Portrait = "";
        public int SpeakerColorLen;
        public string Text = "";
        public string AreaLabel = "";
        public float MetaW;
        public readonly List<WrapSpan> Lines = new(4);
        public float BlockH;
        public uint HlStart, HlLen;
        public bool Valid;
    }

    // Callbacks wired by ChatLogService (or self-check fakes).
    public Action? OnRequestScan;
    public Action<ulong>? OnRequestOpenSession;
    public Action? OnRequestQuery;
    public Action? OnOpenFolder;
    public Action<float, float, float, float>? OnBoundsChanged;
    public Action? OnClosed;
    public Func<string, bool>? CopyClipboard;

    // Window state.
    public bool Open { get; private set; }
    public float X, Y, W = DefaultW, H = DefaultH;
    public float VpW = 1280f, VpH = 720f;
    public float Scale = 1f;
    public float Em { get; private set; } = FacePx;
    public float Opacity = 0.96f;
    public GlyphAtlas? Body;
    public GlyphAtlas? Small;
    public readonly WindowFrame Frame;
    public readonly WindowOpenFade OpenFade = new();
    public readonly ScrollColumn MsgScroll = new();
    public readonly ScrollColumn SessionScroll = new();
    public readonly Dropdown Drop = new();
    public readonly Tooltip Tip = new();
    public readonly TextInput SearchInput = new() { MaxLength = 256 };
    public readonly TextInput SessionFilterInput = new() { MaxLength = 128 };
    private readonly List<PortraitDraw> _portraits = new(32);
    public List<PortraitDraw> Portraits => _portraits;
    public bool HasOverlay => Open && (Drop.Open || Tip.Alpha > 0f);

    // Sidebar / query state.
    private bool _sidebarOpen = true;
    private bool _allSessions;
    private bool _caseSensitive;
    private bool _isRegex;
    private bool _filterMode = true;
    private int _contextIdx;
    private uint _channelMask = AllChannelsMask;
    private bool _includeArea = true;
    private string _selectedSpeaker = "";
    private string _selectedServer = "";
    private string _selectedChar = "";
    private string _queryError = "";
    private FocusField _focus = FocusField.None;

    // Session & speaker snapshots.
    private List<ChatLogSessionEntry> _allSessionEntries = new();
    private readonly List<ChatLogSessionEntry> _filteredSessions = new();
    private string[] _serverChoices = { "All servers" };
    private string[] _charChoices = { "All characters" };
    private string[] _speakerChoices = { "All speakers" };
    private ulong _activeSessionId;

    // Rust view meta & row window cache.
    private uint _rowCount;
    private uint _matchCount;
    private ulong _liveGen;
    private ulong _searchGen;
    private bool _searchBusy;
    private int _currentMatchOrdinal = -1;
    private bool _followTail = true;
    private ulong _lastFetchedLiveGen = ulong.MaxValue;
    private ulong _lastFetchedSearchGen = ulong.MaxValue;
    private int _lastFetchedStart = -1;
    private int _lastFetchedCount;
    private readonly RustChatLogViewRow[] _rawRows = new RustChatLogViewRow[FetchBufferCap];
    private byte[] _rawStrBuf = new byte[64 * 1024];
    private readonly DecodedRow[] _decodedRows = new DecodedRow[FetchBufferCap];

    // Variable-height block-sum table (virtualized word wrap).
    private float[] _measuredH = Array.Empty<float>();
    private float[] _blockSums = Array.Empty<float>();
    private float _totalContentH;
    private float _lastWrapWidth = -1f;
    private float _lastWrapBodyH = -1f;
    private float _lastWrapSmallH = -1f;

    // Selection state (row indices into current filtered view).
    private int _selAnchor = -1;
    private int _selCursor = -1;
    private int _hoverSessionIdx = -1;
    private int _hoverRowIdx = -1;
    private BtnId _hoverBtn = BtnId.None;
    private int _hoverPill = -1;

    // Temporary status toast text.
    private string _toastText = "";
    private long _toastUntilTick;

    // Cached layout rects.
    private RectF _hdrRect, _ftrRect, _sideRect, _mainRect;
    private RectF _btnSessions, _btnFolder, _btnExport, _btnCopyLeg, _btnCopy, _btnClose;
    private RectF _btnServerDrop, _btnCharDrop, _sessFilterRect, _btnAllSess;
    private RectF _searchRect, _btnSearchClear, _btnCase, _btnRegex, _btnMode, _btnContext;
    private RectF _btnPrevMatch, _btnNextMatch, _btnSpeakerDrop, _btnFollowTail;
    private RectF _errRect, _pillStripRect, _msgRect;
    private readonly RectF[] _pillRects = new RectF[Pills.Length];
    private float _baseRowH = 26f;
    private float _portraitW = 24f, _portraitH = 38f;
    private float _sessRowH = 46f;
    private float _s = 1f;

    // Precomputed zero-alloc draw strings.
    private string _matchCounterText = "0/0";
    private string _statusText = "0 rows · 0 matches";

    public bool WantsKeyboard => Open && (_focus != FocusField.None || (Drop.Open && Drop.Searching));
    public bool TextEditing => Open && (_focus != FocusField.None || (Drop.Open && Drop.Searching));
    public bool Moving => Frame.Placing;
    public string QueryError => _queryError;
    public bool SidebarOpen => _sidebarOpen;
    public bool AllSessions => _allSessions;
    public bool FollowTail => _followTail;
    public uint RowCount => _rowCount;
    public uint MatchCount => _matchCount;
    public int SelectionStart => _selAnchor < 0 || _selCursor < 0 ? -1 : Math.Min(_selAnchor, _selCursor);
    public int SelectionEnd => _selAnchor < 0 || _selCursor < 0 ? -1 : Math.Max(_selAnchor, _selCursor);
    public int SelectionCount => SelectionStart < 0 ? 0 : SelectionEnd - SelectionStart + 1;

    public LogBrowserWindow()
    {
        for (int i = 0; i < _decodedRows.Length; i++) _decodedRows[i] = new DecodedRow();

        Frame = new WindowFrame(
            () => (X, Y, W, H),
            (nx, ny, nw, nh) =>
            {
                bool moved = nx != X || ny != Y || nw != W || nh != H;
                X = nx; Y = ny; W = nw; H = nh;
                if (moved) Relayout();
            })
        {
            MinW = MinW,
            MinH = MinH,
            ResizeEdges = RustHost.FrameEdgeLeft | RustHost.FrameEdgeTop | RustHost.FrameEdgeRight | RustHost.FrameEdgeBottom,
            GripCorners = RustHost.FrameGripBottomRight | RustHost.FrameGripBottomLeft | RustHost.FrameGripTopRight | RustHost.FrameGripTopLeft,
            EdgePx = 5f,
            GripPx = 12f,
            TitlePx = HeaderBaseH,
            SnapOrder = SnapSlot,
            Clamp = true,
            ResizeSnap = FrameResizeSnap.Grid,
            ZoneScale = () => _s,
            CursorVeto = (mx, my) => IsOverHeaderButton(mx, my),
            OnPlaced = _ => OnBoundsChanged?.Invoke(X, Y, W, H),
        };
        Frame.RegisterSnapTarget(SnapSlot, () => Open);

        MsgScroll.Smooth = false;
        MsgScroll.BarWidthPx = 9f;
        SessionScroll.Smooth = false;
        SessionScroll.BarWidthPx = 8f;
        Drop.Animate = false;
    }

    public bool Contains(float mx, float my)
        => Open && (Drop.Contains(mx, my) || (mx >= X && mx < X + W && my >= Y && my < Y + H));

    public static void FitFacePx(float vpW, float vpH, float scale, out float bodyPx, out float smallPx)
    {
        float s = Math.Clamp(scale, 0.5f, 4f);
        float maxW = vpW > 0f ? MathF.Round(vpW * 0.94f) : float.MaxValue;
        float maxH = vpH > 0f ? MathF.Round(vpH * 0.92f) : float.MaxValue;
        float maxEm = MathF.Min(maxW / 54f, maxH / 24f);
        bodyPx = MathF.Round(Math.Clamp(MathF.Min(FacePx * s, maxEm), TextRig.MinFontPx, TextRig.AtlasMaxPx));
        smallPx = MathF.Round(Math.Clamp(bodyPx * (SmallPx / FacePx), TextRig.MinFontPx, TextRig.AtlasMaxPx));
    }

    public void OpenAt(float vpW, float vpH, float scale, float opacity,
                       GlyphAtlas? body, GlyphAtlas? small,
                       float? savedX, float? savedY, float? savedW, float? savedH,
                       float bodyPx = 0f)
    {
        VpW = vpW > 0f ? vpW : 1280f;
        VpH = vpH > 0f ? vpH : 720f;
        Scale = Math.Clamp(scale, 0.75f, 2f);
        Opacity = Math.Clamp(opacity, 0.25f, 1f);
        Body = body;
        Small = small ?? body;
        Em = bodyPx > 0f ? bodyPx : FacePx * Scale;
        _s = bodyPx > 0f ? bodyPx / Metrics.DesignFontPx : Scale * MathF.Max(0.75f, Metrics.Scale);

        float dw = savedW ?? MathF.Round(Math.Clamp(VpW * 0.80f, Math.Min(MinW, VpW), MathF.Min(VpW - 32f, 1480f)));
        float dh = savedH ?? MathF.Round(Math.Clamp(VpH * 0.80f, Math.Min(MinH, VpH), MathF.Min(VpH - 32f, 980f)));
        W = Math.Clamp(dw, Math.Min(MinW, VpW), Math.Max(MinW, VpW - 16f));
        H = Math.Clamp(dh, Math.Min(MinH, VpH), Math.Max(MinH, VpH - 16f));
        if (savedX.HasValue && savedY.HasValue)
        {
            X = Math.Clamp(savedX.Value, 0f, Math.Max(0f, VpW - W));
            Y = Math.Clamp(savedY.Value, 0f, Math.Max(0f, VpH - H));
        }
        else
        {
            X = MathF.Round((VpW - W) * 0.5f);
            Y = MathF.Round((VpH - H) * 0.5f);
        }

        bool wasOpen = Open;
        Open = true;
        Drop.Close();
        Tip.Cut();
        OpenFade.Start();
        WindowOpenFade.PlayOpenClose(wasOpen, true);
        RefreshMatchCounterText();
        RefreshStatusText();
        Relayout();
        OnRequestScan?.Invoke();
        OnRequestQuery?.Invoke();
    }

    public void Close()
    {
        if (!Open) return;
        Open = false;
        _focus = FocusField.None;
        Drop.Close();
        Tip.Cut();
        Frame.Cancel();
        OpenFade.Stop();
        WindowOpenFade.PlayOpenClose(true, false);
        OnClosed?.Invoke();
    }

    public void Rebase(float vpW, float vpH, float scale, float opacity, GlyphAtlas? body, GlyphAtlas? small, float bodyPx = 0f)
    {
        VpW = vpW > 0f ? vpW : VpW;
        VpH = vpH > 0f ? vpH : VpH;
        Scale = Math.Clamp(scale, 0.75f, 2f);
        Opacity = Math.Clamp(opacity, 0.25f, 1f);
        Body = body;
        Small = small ?? body;
        Em = bodyPx > 0f ? bodyPx : FacePx * Scale;
        _s = bodyPx > 0f ? bodyPx / Metrics.DesignFontPx : Scale * MathF.Max(0.75f, Metrics.Scale);
        W = Math.Clamp(W, Math.Min(MinW, VpW), Math.Max(MinW, VpW - 16f));
        H = Math.Clamp(H, Math.Min(MinH, VpH), Math.Max(MinH, VpH - 16f));
        X = Math.Clamp(X, 0f, Math.Max(0f, VpW - W));
        Y = Math.Clamp(Y, 0f, Math.Max(0f, VpH - H));
        Relayout();
    }

    public void SetSessions(List<ChatLogSessionEntry> entries)
    {
        foreach (ChatLogSessionEntry e in entries)
        {
            e.SearchHitsText = e.SearchHits > 0 ? e.SearchHits.ToString(CultureInfo.InvariantCulture) : "";
            e.SubLabel = e.IsLive
                ? (e.Character.Length > 0 ? e.Character : "current")
                : (e.IsLegacyOnly ? $"{e.LineCount} lines · legacy" : $"{e.LineCount} lines");
        }
        _allSessionEntries = entries;
        RebuildSessionFilters();
        ApplySessionFilter();
    }

    public void SetSpeakers(List<string> speakers)
    {
        var arr = new string[speakers.Count + 1];
        arr[0] = "All speakers";
        for (int i = 0; i < speakers.Count; i++) arr[i + 1] = speakers[i];
        _speakerChoices = arr;
        if (_selectedSpeaker.Length > 0 && Array.IndexOf(_speakerChoices, _selectedSpeaker) < 0)
            _selectedSpeaker = "";
    }

    public void PushQueryToRust()
    {
        _ = RustHost.ChatLogSetQuery(
            SearchInput.Text,
            _channelMask,
            _includeArea,
            _selectedSpeaker,
            _caseSensitive,
            _isRegex,
            _filterMode,
            ContextValues[_contextIdx],
            _allSessions,
            out string err);
        _queryError = err;
        _currentMatchOrdinal = -1;
        _lastFetchedStart = -1;
        _lastWrapWidth = -1f;
        RefreshMatchCounterText();
        RefreshStatusText();
        Relayout();
        OnRequestQuery?.Invoke();
    }

    public void SyncViewMeta()
    {
        RustHost.ChatLogViewMeta(out uint rc, out uint mc, out ulong lg, out ulong sg, out bool busy);
        bool changed = rc != _rowCount || mc != _matchCount || lg != _liveGen || sg != _searchGen || busy != _searchBusy;
        if (!changed) return;

        bool liveAdvanced = lg != _liveGen && _activeSessionId == 0 && !busy;
        bool wasAtBottom = _followTail && _activeSessionId == 0;
        uint prevRows = _rowCount;
        ulong prevSearchGen = _searchGen;
        _rowCount = rc;
        _matchCount = mc;
        _liveGen = lg;
        _searchGen = sg;
        _searchBusy = busy;
        if (sg != prevSearchGen || rc < prevRows)
            ResetRowHeights(rc);
        else if (rc > prevRows)
            GrowRowHeights(prevRows, rc);
        MsgScroll.ContentH = _totalContentH;
        if (wasAtBottom && MsgScroll.Overflows)
            MsgScroll.Offset = MsgScroll.MaxOffset;
        else
            MsgScroll.Clamp();
        _lastFetchedStart = -1;
        if (_selAnchor >= (int)_rowCount) _selAnchor = (int)_rowCount - 1;
        if (_selCursor >= (int)_rowCount) _selCursor = (int)_rowCount - 1;
        RefreshMatchCounterText();
        RefreshStatusText();
        if (liveAdvanced) OnRequestQuery?.Invoke();
    }

    public void ShowToast(string msg, double seconds = 3.0)
    {
        _toastText = msg;
        _toastUntilTick = Stopwatch.GetTimestamp() + (long)(seconds * Stopwatch.Frequency);
    }

    public void FocusSearch()
    {
        _focus = FocusField.Search;
        SearchInput.SelectAll();
    }

    public void FocusLost()
    {
        Frame.Cancel();
        Drop.Close();
        Tip.Cut();
        SearchInput.MouseUp();
        SessionFilterInput.MouseUp();
    }

    public void MessageClipRect(out int cx, out int cy, out int cw, out int ch)
    {
        cx = (int)MathF.Floor(_msgRect.X);
        cy = (int)MathF.Floor(_msgRect.Y + 1f);
        cw = (int)MathF.Ceiling(_msgRect.W);
        ch = (int)MathF.Ceiling(MathF.Max(0f, _msgRect.H - 2f));
    }

    public void Relayout()
    {
        float s = _s;
        float pad = PadBase * s;
        float hdrH = HeaderBaseH * s;
        float ftrH = FooterBaseH * s;
        float lineH = Body?.LineHeight ?? 20f * s;
        _baseRowH = MathF.Max(lineH + 8f * s, 26f * s);
        _portraitW = MathF.Round(lineH * 1.15f);
        _portraitH = MathF.Round(_portraitW / TextRig.PortraitAspect);
        _sessRowH = MathF.Max((Small?.LineHeight ?? 16f * s) * 2f + 14f * s, 46f * s);
        SessionScroll.Scale = s;
        MsgScroll.Scale = s;
        Frame.TitlePx = HeaderBaseH;

        _hdrRect = new RectF(X, Y, W, hdrH);
        _ftrRect = new RectF(X, Y + H - ftrH, W, ftrH);

        // Header right-side buttons (laid out right-to-left).
        float by = Y + 4f * s;
        float bh = hdrH - 8f * s;
        float bx = X + W - pad;
        _btnClose = PlaceRight(ref bx, by, bh, bh, pad * 0.6f);
        _btnCopy = PlaceRight(ref bx, by, MathF.Max(58f * s, MeasureSmall("Copy") + 18f * s), bh, pad * 0.6f);
        _btnCopyLeg = PlaceRight(ref bx, by, MathF.Max(104f * s, MeasureSmall("Copy Legacy") + 18f * s), bh, pad * 0.6f);
        _btnExport = PlaceRight(ref bx, by, MathF.Max(96f * s, MeasureSmall("Export .txt") + 18f * s), bh, pad * 0.6f);
        _btnFolder = PlaceRight(ref bx, by, MathF.Max(68f * s, MeasureSmall("Folder") + 18f * s), bh, pad * 0.6f);
        _btnSessions = PlaceRight(ref bx, by, MathF.Max(84f * s, MeasureSmall("Sessions") + 18f * s), bh, pad * 0.8f);

        float bodyY = _hdrRect.B;
        float bodyH = MathF.Max(0f, _ftrRect.Y - bodyY);
        float sideW = _sidebarOpen ? MathF.Min(SidebarBaseW * s, MathF.Max(190f * s, W * 0.30f)) : 0f;
        _sideRect = new RectF(X, bodyY, sideW, bodyH);
        _mainRect = new RectF(X + sideW, bodyY, MathF.Max(0f, W - sideW), bodyH);

        // Sidebar controls.
        if (_sidebarOpen)
        {
            float sx = _sideRect.X + pad;
            float sw = MathF.Max(40f, _sideRect.W - pad * 2f);
            float sy = _sideRect.Y + pad;
            float ch = 30f * s;
            _btnServerDrop = new RectF(sx, sy, sw, ch); sy += ch + pad * 0.7f;
            _btnCharDrop = new RectF(sx, sy, sw, ch); sy += ch + pad * 0.7f;
            _sessFilterRect = new RectF(sx, sy, sw, ch); sy += ch + pad * 0.7f;
            _btnAllSess = new RectF(sx, sy, sw, ch); sy += ch + pad;
            float listH = MathF.Max(0f, _sideRect.B - sy - pad);
            SessionScroll.SetRect(sx, sy, sw, listH);
            SessionScroll.ContentH = _filteredSessions.Count * _sessRowH;
            SessionScroll.Clamp();
        }

        // Main pane top search bar.
        float mx = _mainRect.X + pad;
        float mw = MathF.Max(80f, _mainRect.W - pad * 2f);
        float my = _mainRect.Y + pad;
        float searchH = SearchBaseH * s - 4f * s;
        float rx = mx + mw;
        _btnNextMatch = PlaceRight(ref rx, my, 28f * s, searchH, 4f * s);
        _btnPrevMatch = PlaceRight(ref rx, my, 28f * s, searchH, 4f * s);
        float matchCountW = 64f * s;
        rx -= matchCountW + 4f * s;
        _btnContext = PlaceRight(ref rx, my, 52f * s, searchH, 4f * s);
        _btnMode = PlaceRight(ref rx, my, MathF.Max(56f * s, MeasureSmall(_filterMode ? "Filter" : "Jump") + 16f * s), searchH, 4f * s);
        _btnRegex = PlaceRight(ref rx, my, 34f * s, searchH, 4f * s);
        _btnCase = PlaceRight(ref rx, my, 34f * s, searchH, 4f * s);
        _btnSearchClear = PlaceRight(ref rx, my, 26f * s, searchH, 2f * s);
        float swInput = MathF.Max(60f, _btnSearchClear.X - mx - 2f);
        _searchRect = new RectF(mx, my, swInput, searchH);
        my += searchH + pad * 0.7f;

        if (_queryError.Length > 0)
        {
            _errRect = new RectF(mx, my, mw, ErrorBaseH * s);
            my += _errRect.H + pad * 0.5f;
        }
        else
            _errRect = default;

        // Filter strip: speaker dropdown on right, channel pills on left.
        float fH = FilterBaseH * s - 4f * s;
        _pillStripRect = new RectF(mx, my, mw, fH);
        float spkW = MathF.Min(190f * s, MathF.Max(110f * s, mw * 0.24f));
        _btnSpeakerDrop = new RectF(mx + mw - spkW, my, spkW, fH);
        float px = mx;
        float maxPx = _btnSpeakerDrop.X - pad;
        for (int i = 0; i < Pills.Length; i++)
        {
            float pw = MeasureSmall(Pills[i].Label) + 14f * s;
            if (px + pw > maxPx)
                _pillRects[i] = default;
            else
            {
                _pillRects[i] = new RectF(px, my, pw, fH);
                px += pw + 4f * s;
            }
        }
        my += fH + pad * 0.7f;

        // Message viewport.
        float msgH = MathF.Max(0f, _ftrRect.Y - my - pad * 0.5f);
        _msgRect = new RectF(mx, my, mw, msgH);
        MsgScroll.SetRect(_msgRect.X, _msgRect.Y, _msgRect.W, _msgRect.H);
        if (_measuredH.Length < _rowCount)
            ResetRowHeights(_rowCount);
        MsgScroll.ContentH = _totalContentH;
        MsgScroll.Clamp();

        // Footer right-side follow-tail toggle.
        float fx = X + W - pad;
        float fbH = ftrH - 6f * s;
        float fy = _ftrRect.Y + 3f * s;
        _btnFollowTail = PlaceRight(ref fx, fy, MathF.Max(110f * s, MeasureSmall("Follow tail: ON") + 18f * s), fbH, 0f);
    }

    public void SetSnapRects(NuiSnapRect[] rects) => Frame.UseSnapRects(rects);

    public bool MouseDown(float mx, float my, int button, int sdlMods, int clicks)
    {
        if (!Open) return false;
        bool shift = (sdlMods & SdlKeymod.Shift) != 0;

        // 1. Open dropdown consumes press first. Capture Tag BEFORE Drop.MouseDown closes it!
        if (Drop.Open)
        {
            Tip.Cut();
            object? dropTag = Drop.Tag;
            bool handled = Drop.MouseDown(mx, my, out int picked);
            if (picked >= 0 && dropTag is string tag)
                HandleDropdownPick(tag, picked);
            return handled;
        }
        Tip.Cut();

        // 2. Right-click on channel pill solos that channel.
        if (button == 3)
        {
            for (int i = 0; i < Pills.Length; i++)
            {
                if (_pillRects[i].W > 0f && _pillRects[i].Contains(mx, my))
                {
                    if (Pills[i].IsAll)
                    {
                        _channelMask = AllChannelsMask;
                        _includeArea = true;
                    }
                    else if (Pills[i].IsArea)
                    {
                        _channelMask = 0u;
                        _includeArea = true;
                    }
                    else
                    {
                        _channelMask = Pills[i].Bit;
                        _includeArea = false;
                    }
                    PushQueryToRust();
                    return true;
                }
            }
            return Contains(mx, my);
        }

        if (button != 1) return Contains(mx, my);
        if (!Contains(mx, my)) return false;

        // 3. Header buttons (before WindowFrame drag).
        if (HandleHeaderButton(mx, my)) return true;

        // 4. Resize / title drag.
        if (Frame.Press(mx, my)) return true;

        // 5. Scrollbars.
        if (_sidebarOpen && SessionScroll.MouseDown(mx, my)) return true;
        if (MsgScroll.MouseDown(mx, my)) { _followTail = false; return true; }

        // 6. Search row & inputs.
        if (_searchRect.Contains(mx, my))
        {
            _focus = FocusField.Search;
            SearchInput.MouseDown(Small, _searchRect.X + 4f * _s, _searchRect.R - 4f * _s, mx, shift, clicks >= 2);
            return true;
        }
        if (_btnSearchClear.Contains(mx, my))
        {
            if (SearchInput.Length > 0) { SearchInput.Clear(); PushQueryToRust(); }
            return true;
        }
        if (_btnCase.Contains(mx, my)) { _caseSensitive = !_caseSensitive; PushQueryToRust(); return true; }
        if (_btnRegex.Contains(mx, my)) { _isRegex = !_isRegex; PushQueryToRust(); return true; }
        if (_btnMode.Contains(mx, my)) { _filterMode = !_filterMode; Relayout(); PushQueryToRust(); return true; }
        if (_btnContext.Contains(mx, my))
        {
            Drop.OpenAt(ContextLabels, _contextIdx, "context", _btnContext.X, _btnContext.Y, _btnContext.B, MathF.Max(_btnContext.W, 74f * _s), 28f * _s, Y + H);
            return true;
        }
        if (_btnPrevMatch.Contains(mx, my)) { JumpMatch(-1); return true; }
        if (_btnNextMatch.Contains(mx, my)) { JumpMatch(+1); return true; }
        if (_btnSpeakerDrop.Contains(mx, my))
        {
            int sel = _selectedSpeaker.Length == 0 ? 0 : Math.Max(0, Array.IndexOf(_speakerChoices, _selectedSpeaker));
            Drop.OpenAt(_speakerChoices, sel, "speaker", _btnSpeakerDrop.X, _btnSpeakerDrop.Y, _btnSpeakerDrop.B, MathF.Max(_btnSpeakerDrop.W, 180f * _s), 28f * _s, Y + H, search: _speakerChoices.Length > 8);
            return true;
        }

        // 7. Channel pills.
        for (int i = 0; i < Pills.Length; i++)
        {
            if (_pillRects[i].W > 0f && _pillRects[i].Contains(mx, my))
            {
                if (Pills[i].IsAll) { _channelMask = AllChannelsMask; _includeArea = true; }
                else if (Pills[i].IsArea) _includeArea = !_includeArea;
                else _channelMask ^= Pills[i].Bit;
                PushQueryToRust();
                return true;
            }
        }

        // 8. Sidebar controls & session list.
        if (_sidebarOpen && _sideRect.Contains(mx, my))
        {
            if (_btnServerDrop.Contains(mx, my))
            {
                int sel = _selectedServer.Length == 0 ? 0 : Math.Max(0, Array.IndexOf(_serverChoices, _selectedServer));
                Drop.OpenAt(_serverChoices, sel, "server", _btnServerDrop.X, _btnServerDrop.Y, _btnServerDrop.B, _btnServerDrop.W, 28f * _s, Y + H);
                return true;
            }
            if (_btnCharDrop.Contains(mx, my))
            {
                int sel = _selectedChar.Length == 0 ? 0 : Math.Max(0, Array.IndexOf(_charChoices, _selectedChar));
                Drop.OpenAt(_charChoices, sel, "char", _btnCharDrop.X, _btnCharDrop.Y, _btnCharDrop.B, _btnCharDrop.W, 28f * _s, Y + H);
                return true;
            }
            if (_sessFilterRect.Contains(mx, my))
            {
                _focus = FocusField.SessionFilter;
                SessionFilterInput.MouseDown(Small, _sessFilterRect.X + 4f * _s, _sessFilterRect.R - 4f * _s, mx, shift, clicks >= 2);
                return true;
            }
            if (_btnAllSess.Contains(mx, my))
            {
                _allSessions = !_allSessions;
                PushQueryToRust();
                return true;
            }
            if (SessionScroll.Contains(mx, my) && !SessionScroll.OverBar(mx, my))
            {
                int idx = (int)(SessionScroll.ToContent(my) / _sessRowH);
                if ((uint)idx < (uint)_filteredSessions.Count)
                {
                    ChatLogSessionEntry entry = _filteredSessions[idx];
                    _activeSessionId = entry.Id;
                    _selAnchor = _selCursor = -1;
                    _followTail = entry.IsLive;
                    MsgScroll.Reset();
                    RefreshStatusText();
                    OnRequestOpenSession?.Invoke(entry.Id);
                }
                return true;
            }
        }

        // 9. Footer follow tail.
        if (_activeSessionId == 0 && _btnFollowTail.Contains(mx, my))
        {
            _followTail = !_followTail;
            if (_followTail && MsgScroll.Overflows) MsgScroll.Offset = MsgScroll.MaxOffset;
            return true;
        }

        // 10. Message row click / Shift+Click selection.
        _focus = FocusField.None;
        if (_msgRect.Contains(mx, my) && !MsgScroll.OverBar(mx, my))
        {
            int row = RowAtY(MsgScroll.ToContent(my), out _);
            if ((uint)row < _rowCount)
            {
                if (shift && _selAnchor >= 0) _selCursor = row;
                else _selAnchor = _selCursor = row;
            }
            else
            {
                _selAnchor = _selCursor = -1;
            }
            RefreshStatusText();
            return true;
        }

        return true;
    }

    public bool MouseMove(float mx, float my)
    {
        if (!Open) return false;
        if (Drop.Open)
        {
            Tip.Leave();
            return Drop.MouseMove(mx, my);
        }
        if (Frame.Motion(mx, my)) { Tip.Cut(); return true; }
        if (SessionScroll.MouseMove(mx, my)) { Tip.Cut(); return true; }
        if (MsgScroll.MouseMove(mx, my)) { _followTail = false; Tip.Cut(); return true; }
        if (SearchInput.Dragging && SearchInput.MouseMove(Small, _searchRect.X + 4f * _s, _searchRect.R - 4f * _s, mx)) { Tip.Cut(); return true; }
        if (SessionFilterInput.Dragging && SessionFilterInput.MouseMove(Small, _sessFilterRect.X + 4f * _s, _sessFilterRect.R - 4f * _s, mx)) { Tip.Cut(); return true; }

        BtnId prevBtn = _hoverBtn;
        int prevPill = _hoverPill;
        int prevSess = _hoverSessionIdx;
        int prevRow = _hoverRowIdx;

        _hoverBtn = HitButton(mx, my);
        _hoverPill = -1;
        for (int i = 0; i < Pills.Length; i++)
            if (_pillRects[i].W > 0f && _pillRects[i].Contains(mx, my)) { _hoverPill = i; break; }

        bool tipChanged;
        if (_hoverBtn != BtnId.None && (int)_hoverBtn < BtnTips.Length && BtnTips[(int)_hoverBtn].Length > 0)
        {
            RectF tr = RectOfBtn(_hoverBtn);
            tipChanged = Tip.Hover(BtnTipKeys[(int)_hoverBtn], BtnTips[(int)_hoverBtn], tr.X, tr.Y, tr.B);
        }
        else if (_hoverPill >= 0 && _hoverPill < PillTips.Length)
        {
            RectF pr = _pillRects[_hoverPill];
            tipChanged = Tip.Hover(PillTipKeys[_hoverPill], PillTips[_hoverPill], pr.X, pr.Y, pr.B);
        }
        else
        {
            tipChanged = Tip.Leave();
        }

        _hoverSessionIdx = _sidebarOpen && SessionScroll.Contains(mx, my) && !SessionScroll.OverBar(mx, my)
            ? (int)(SessionScroll.ToContent(my) / _sessRowH)
            : -1;
        if ((uint)_hoverSessionIdx >= (uint)_filteredSessions.Count) _hoverSessionIdx = -1;

        _hoverRowIdx = _msgRect.Contains(mx, my) && !MsgScroll.OverBar(mx, my)
            ? RowAtY(MsgScroll.ToContent(my), out _)
            : -1;
        if ((uint)_hoverRowIdx >= _rowCount) _hoverRowIdx = -1;

        return tipChanged || prevBtn != _hoverBtn || prevPill != _hoverPill || prevSess != _hoverSessionIdx || prevRow != _hoverRowIdx;
    }

    public bool MouseUp()
    {
        if (!Open) return false;
        bool handled = Frame.Release();
        handled |= Drop.MouseUp();
        handled |= SessionScroll.MouseUp();
        handled |= MsgScroll.MouseUp();
        SearchInput.MouseUp();
        SessionFilterInput.MouseUp();
        return handled;
    }

    public bool MouseWheel(float mx, float my, int dy)
    {
        if (!Open) return false;
        if (Drop.Open)
        {
            _ = Drop.MouseWheel(dy);
            Tip.Cut();
            return true;
        }
        if (_sidebarOpen && _sideRect.Contains(mx, my))
        {
            _ = SessionScroll.MouseWheel(dy, _sessRowH);
            Tip.Cut();
            return true;
        }
        if (Contains(mx, my))
        {
            bool mm = MsgScroll.MouseWheel(dy, _baseRowH * 3f);
            if (mm)
            {
                if (dy > 0) _followTail = false;
                else if (MsgScroll.Offset >= MsgScroll.MaxOffset - 1f && _activeSessionId == 0) _followTail = true;
            }
            Tip.Cut();
            return true;
        }
        return false;
    }

    public bool KeyDown(uint sdlKey, int sdlMods)
    {
        if (!Open) return false;
        Tip.Cut();
        bool ctrl = (sdlMods & SdlKeymod.Ctrl) != 0;
        bool shift = (sdlMods & SdlKeymod.Shift) != 0;

        if (sdlKey == SdlkEscape)
        {
            if (Drop.Open) { Drop.Close(); return true; }
            if (_focus != FocusField.None) { _focus = FocusField.None; return true; }
            Close();
            return false; // signal closed
        }

        if (Drop.Open && Drop.Searching)
        {
            if (sdlKey == SdlkBackspace) { Drop.Backspace(); return true; }
            if (sdlKey == SdlkReturn || sdlKey == SdlkKpEnter)
            {
                object? dropTag = Drop.Tag;
                int picked = Drop.Accept();
                if (picked >= 0 && dropTag is string tag)
                    HandleDropdownPick(tag, picked);
                return true;
            }
            return true;
        }

        if (ctrl && sdlKey == SdlkF)
        {
            FocusSearch();
            return true;
        }

        if (_focus == FocusField.Search)
        {
            if (sdlKey == SdlkReturn || sdlKey == SdlkKpEnter)
            {
                JumpMatch(shift ? -1 : +1);
                return true;
            }
            if (SearchInput.Key(sdlKey, sdlMods, out bool changed))
            {
                if (changed) PushQueryToRust();
                return true;
            }
            return true;
        }

        if (_focus == FocusField.SessionFilter)
        {
            if (SessionFilterInput.Key(sdlKey, sdlMods, out bool changed))
            {
                if (changed) ApplySessionFilter();
                return true;
            }
            return true;
        }

        if (ctrl && sdlKey == SdlkA)
        {
            if (_rowCount > 0) { _selAnchor = 0; _selCursor = (int)_rowCount - 1; RefreshStatusText(); }
            return true;
        }
        if (ctrl && sdlKey == SdlkC)
        {
            CopySelection(legacyFmt: shift);
            return true;
        }
        if (sdlKey == SdlkReturn || sdlKey == SdlkKpEnter) { JumpMatch(shift ? -1 : +1); return true; }
        if (sdlKey == SdlkPageUp) { _followTail = false; MsgScroll.ScrollBy(-MathF.Max(_baseRowH, _msgRect.H - _baseRowH)); return true; }
        if (sdlKey == SdlkPageDown) { MsgScroll.ScrollBy(MathF.Max(_baseRowH, _msgRect.H - _baseRowH)); return true; }
        if (sdlKey == SdlkHome) { _followTail = false; MsgScroll.Offset = 0f; return true; }
        if (sdlKey == SdlkEnd) { _followTail = _activeSessionId == 0; MsgScroll.Offset = MsgScroll.MaxOffset; return true; }
        if (sdlKey == SdlkUp) { _followTail = false; MsgScroll.ScrollBy(-_baseRowH); return true; }
        if (sdlKey == SdlkDown) { MsgScroll.ScrollBy(_baseRowH); return true; }
        if (sdlKey == SdlkTab) { FocusSearch(); return true; }
        return true;
    }

    public void TextInput(string s)
    {
        if (!Open || string.IsNullOrEmpty(s)) return;
        if (Drop.Open && Drop.Searching)
        {
            Drop.Type(s);
            return;
        }
        if (_focus == FocusField.Search)
        {
            if (SearchInput.Insert(s)) PushQueryToRust();
        }
        else if (_focus == FocusField.SessionFilter)
        {
            if (SessionFilterInput.Insert(s)) ApplySessionFilter();
        }
    }

    /// <summary>Emit window chrome and visible rows into both <paramref name="skin"/> and <paramref name="b"/>
    /// every frame (zero-alloc in steady state). Never skips emission when a <see cref="Skin"/> is active, because
    /// <see cref="ThemedSkin.Begin"/> clears its per-frame native quad list on every call.</summary>
    public bool Emit(VertexBatch b, Skin? skin, bool anim = true)
    {
        if (!Open || Body == null) return false;
        GlyphAtlas body = Body;
        GlyphAtlas small = Small ?? body;

        long now = Stopwatch.GetTimestamp();
        float fadeA = OpenFade.Tick(now, OpenFadeSec, anim);
        float alpha = Opacity * fadeA;
        bool toastVisible = _toastText.Length > 0 && now < _toastUntilTick;

        b.Reset(body.SolidU, body.SolidV);
        float s = _s;
        float bodyBase = body.Ascent;
        float smallBaseOff = small.Ascent;

        // Window frame, header, footer.
        UiChrome.Frame(b, skin, X, Y, X + W, Y + H, alpha, shadow: true);
        UiChrome.Header(b, skin, _hdrRect.X, _hdrRect.Y, _hdrRect.R, _hdrRect.B, fadeA);
        UiChrome.Footer(b, skin, _ftrRect.X, _ftrRect.Y, _ftrRect.R, _ftrRect.B, fadeA);

        // Title.
        float titleY = _hdrRect.Y + (_hdrRect.H - body.LineHeight) * 0.5f + body.Ascent;
        UiText.DrawShadowed(b, body, "Chat Log Browser", _hdrRect.X + 12f * s, titleY, Hi, _btnSessions.X - 8f * s, fadeA);

        DrawBtn(b, skin, small, _btnSessions, "Sessions", _sidebarOpen, _hoverBtn == BtnId.Sessions, fadeA);
        DrawBtn(b, skin, small, _btnFolder, "Folder", false, _hoverBtn == BtnId.Folder, fadeA);
        DrawBtn(b, skin, small, _btnExport, "Export .txt", false, _hoverBtn == BtnId.ExportTxt, fadeA);
        DrawBtn(b, skin, small, _btnCopyLeg, "Copy Legacy", false, _hoverBtn == BtnId.CopyLegacy, fadeA);
        DrawBtn(b, skin, small, _btnCopy, "Copy", false, _hoverBtn == BtnId.Copy, fadeA);
        UiChrome.Close(b, skin, body, _btnClose.X, _btnClose.Y, _btnClose.R, _btnClose.B, _hoverBtn == BtnId.Close, fadeA);

        // Sidebar.
        if (_sidebarOpen)
        {
            if (skin == null)
                Fill(b, _sideRect.X + 1f, _sideRect.Y, _sideRect.R, _sideRect.B, CatBg, alpha);
            Fill(b, _sideRect.R - 1f, _sideRect.Y, _sideRect.R, _sideRect.B, ColBorder, fadeA);

            string srvVal = _selectedServer.Length == 0 ? "All servers" : _selectedServer;
            string chrVal = _selectedChar.Length == 0 ? "All characters" : _selectedChar;
            DrawDropBox(b, skin, small, _btnServerDrop, srvVal, fadeA);
            DrawDropBox(b, skin, small, _btnCharDrop, chrVal, fadeA);

            UiChrome.Edit(b, skin, _sessFilterRect.X, _sessFilterRect.Y, _sessFilterRect.R, _sessFilterRect.B, _focus == FocusField.SessionFilter, fadeA);
            float sfBase = _sessFilterRect.Y + (_sessFilterRect.H - small.LineHeight) * 0.5f + smallBaseOff;
            SessionFilterInput.Draw(b, small, _sessFilterRect.X + 6f * s, _sessFilterRect.R - 6f * s, _sessFilterRect.Y, _sessFilterRect.B, sfBase, fadeA, _focus == FocusField.SessionFilter, "Filter sessions...");

            DrawBtn(b, skin, small, _btnAllSess, _allSessions ? "All Sessions: ON" : "All Sessions", _allSessions, _hoverBtn == BtnId.AllSessions, fadeA);

            // Session list.
            UiChrome.Panel(b, skin, SessionScroll.X, SessionScroll.Y, SessionScroll.X + SessionScroll.W, SessionScroll.Y + SessionScroll.H, alpha, listGround: true);
            b.ClipY(SessionScroll.Y + 1f, SessionScroll.Y + SessionScroll.H - 1f);
            float listTop = SessionScroll.TopOffset;
            int firstS = Math.Max(0, (int)(listTop / _sessRowH));
            int lastS = Math.Min(_filteredSessions.Count - 1, (int)((listTop + SessionScroll.H) / _sessRowH) + 1);
            float swContent = SessionScroll.W - (SessionScroll.Overflows ? SessionScroll.Width : 0f);
            for (int i = firstS; i <= lastS; i++)
            {
                ChatLogSessionEntry entry = _filteredSessions[i];
                float ry0 = SessionScroll.Y + i * _sessRowH - listTop;
                float ry1 = ry0 + _sessRowH;
                bool active = entry.Id == _activeSessionId;
                bool hover = i == _hoverSessionIdx;
                if (active) Fill(b, SessionScroll.X + 1f, ry0, SessionScroll.X + swContent - 1f, ry1, Selected, fadeA);
                else if (hover) Fill(b, SessionScroll.X + 1f, ry0, SessionScroll.X + swContent - 1f, ry1, Accent, 0.20f * fadeA);

                float lx = SessionScroll.X + 8f * s;
                float clipR = SessionScroll.X + swContent - 8f * s;
                float line1Y = ry0 + 5f * s + small.Ascent;
                float line2Y = ry0 + _sessRowH * 0.5f + small.Ascent;
                string title = entry.IsLive ? "● Live Session" : entry.Label;
                uint titleCol = entry.IsLive ? Ok : Tx;
                if (_allSessions && entry.SearchHitsText.Length > 0)
                {
                    string badge = entry.SearchHitsText;
                    float bw = UiText.Measure(small, badge) + 8f * s;
                    float bx0 = clipR - bw;
                    Fill(b, bx0, ry0 + 5f * s, clipR, ry0 + small.LineHeight + 7f * s, Accent2, 0.85f * fadeA);
                    UiText.Draw(b, small, badge, bx0 + 4f * s, line1Y, Hi, clipR, fadeA);
                    clipR = bx0 - 4f * s;
                }
                UiText.Draw(b, small, title, lx, line1Y, titleCol, clipR, fadeA);
                UiText.Draw(b, small, entry.SubLabel, lx, line2Y, Tx3, SessionScroll.X + swContent - 8f * s, fadeA);
                Fill(b, SessionScroll.X + 4f * s, ry1 - 1f, SessionScroll.X + swContent - 4f * s, ry1, ColBorder, 0.35f * fadeA);
            }
            b.ClearClip();
            SessionScroll.Native = skin != null;
            SessionScroll.Draw(b, C(Frame2, fadeA), skin, hot: false, alpha: fadeA);
        }

        // Main pane search row.
        UiChrome.Edit(b, skin, _searchRect.X, _searchRect.Y, _searchRect.R, _searchRect.B, _focus == FocusField.Search, fadeA);
        float srBase = _searchRect.Y + (_searchRect.H - small.LineHeight) * 0.5f + smallBaseOff;
        SearchInput.Draw(b, small, _searchRect.X + 6f * s, _searchRect.R - 6f * s, _searchRect.Y, _searchRect.B, srBase, fadeA, _focus == FocusField.Search, "Search messages... (Ctrl+F)");

        DrawBtn(b, skin, small, _btnSearchClear, "×", false, _hoverBtn == BtnId.SearchClear, fadeA);
        DrawBtn(b, skin, small, _btnCase, "Aa", _caseSensitive, _hoverBtn == BtnId.CaseToggle, fadeA);
        DrawBtn(b, skin, small, _btnRegex, ".*", _isRegex, _hoverBtn == BtnId.RegexToggle, fadeA);
        DrawBtn(b, skin, small, _btnMode, _filterMode ? "Filter" : "Jump", _filterMode, _hoverBtn == BtnId.ModeToggle, fadeA);
        DrawDropBox(b, skin, small, _btnContext, ContextLabels[_contextIdx], fadeA);
        DrawBtn(b, skin, small, _btnPrevMatch, "<", false, _hoverBtn == BtnId.PrevMatch, fadeA);
        DrawBtn(b, skin, small, _btnNextMatch, ">", false, _hoverBtn == BtnId.NextMatch, fadeA);

        // Match counter.
        float mcX = _btnContext.R + 8f * s;
        UiText.Draw(b, small, _matchCounterText, mcX, _btnContext.Y + (_btnContext.H - small.LineHeight) * 0.5f + small.Ascent, Tx2, _btnPrevMatch.X - 4f * s, fadeA);

        // Regex error strip.
        if (_queryError.Length > 0 && _errRect.H > 0f)
        {
            Fill(b, _errRect.X, _errRect.Y, _errRect.R, _errRect.B, Warn, 0.22f * fadeA);
            Outline(b, _errRect.X, _errRect.Y, _errRect.R, _errRect.B, Warn, 0.8f * fadeA);
            UiText.Draw(b, small, _queryError, _errRect.X + 8f * s, _errRect.Y + (_errRect.H - small.LineHeight) * 0.5f + small.Ascent, Warn, _errRect.R - 8f * s, fadeA);
        }

        // Channel pills + speaker dropdown.
        for (int i = 0; i < Pills.Length; i++)
        {
            RectF pr = _pillRects[i];
            if (pr.W <= 0f) continue;
            bool on = Pills[i].IsAll
                ? (_channelMask == AllChannelsMask && _includeArea)
                : Pills[i].IsArea ? _includeArea : (_channelMask & Pills[i].Bit) != 0;
            DrawBtn(b, skin, small, pr, Pills[i].Label, on, _hoverPill == i, fadeA);
        }
        string spkVal = _selectedSpeaker.Length == 0 ? "All speakers" : _selectedSpeaker;
        DrawDropBox(b, skin, small, _btnSpeakerDrop, spkVal, fadeA);

        // Message viewport (virtualized with word wrap & speaker portraits).
        _portraits.Clear();
        UiChrome.Panel(b, skin, _msgRect.X, _msgRect.Y, _msgRect.R, _msgRect.B, alpha, listGround: true);
        float contentRight = _msgRect.R - MsgScroll.Width - 6f * s;
        float textLeftBase = _msgRect.X + 8f * s;
        float textAreaW = MathF.Max(120f * s, contentRight - textLeftBase);

        bool wrapChanged = MathF.Abs(textAreaW - _lastWrapWidth) > 0.5f
            || body.LineHeight != _lastWrapBodyH
            || small.LineHeight != _lastWrapSmallH;
        if (wrapChanged)
        {
            int oldAnchor = _rowCount > 0 ? RowAtY(MsgScroll.TopOffset, out _) : 0;
            _lastWrapWidth = textAreaW;
            _lastWrapBodyH = body.LineHeight;
            _lastWrapSmallH = small.LineHeight;
            ResetRowHeights(_rowCount);
            if (_followTail && _activeSessionId == 0 && MsgScroll.Overflows)
                MsgScroll.Offset = MsgScroll.MaxOffset;
            else if (oldAnchor > 0 && oldAnchor < (int)_rowCount)
            {
                MsgScroll.Offset = RowTopY(oldAnchor);
                MsgScroll.Clamp();
            }
            _lastFetchedStart = -1;
        }

        float topOff = MsgScroll.TopOffset;
        int firstVis = _rowCount == 0 ? 0 : RowAtY(topOff, out _);
        int visEst = Math.Max(4, (int)MathF.Ceiling(_msgRect.H / MathF.Max(1f, _baseRowH)) + 2);
        int fetchStart = Math.Max(0, firstVis - OverscanRows);
        int fetchCount = _rowCount == 0 ? 0 : Math.Min(Math.Min(FetchBufferCap, visEst + OverscanRows * 2), (int)_rowCount - fetchStart);
        EnsureRowsFetched(fetchStart, fetchCount, body, small, textAreaW, s, firstVis);
        topOff = MsgScroll.TopOffset;

        int selA = SelectionStart, selB = SelectionEnd;
        float rowCursorY = _msgRect.Y + RowTopY(_lastFetchedStart) - topOff;
        float bodyLineH = body.LineHeight;
        float smallLineH = small.LineHeight;
        float vpTop = _msgRect.Y - 2f;
        float vpBot = _msgRect.B + 2f;
        b.ClipY(_msgRect.Y + 1f, _msgRect.B - 1f);
        for (int i = 0; i < _lastFetchedCount; i++)
        {
            int rowIdx = _lastFetchedStart + i;
            DecodedRow r = _decodedRows[i];
            if (!r.Valid) continue;
            float ry0 = rowCursorY;
            float bh = r.BlockH;
            float ry1 = ry0 + bh;
            rowCursorY = ry1;
            if (ry1 < vpTop) continue;
            if (ry0 > vpBot) break;

            if (rowIdx >= selA && rowIdx <= selB)
                Fill(b, _msgRect.X + 1f, ry0, contentRight + 3f * s, ry1, Selected, 0.90f * fadeA);
            else if (rowIdx == _hoverRowIdx)
                Fill(b, _msgRect.X + 1f, ry0, contentRight + 3f * s, ry1, Accent, 0.14f * fadeA);

            if ((r.Flags & ChatLogFlags.IsDivider) != 0)
            {
                float midY = ry0 + bh * 0.5f;
                Fill(b, _msgRect.X + 16f * s, midY, contentRight - 16f * s, midY + 1f, ColBorder, 0.65f * fadeA);
                continue;
            }
            if ((r.Flags & ChatLogFlags.IsArea) != 0)
            {
                Fill(b, _msgRect.X + 4f * s, ry0 + 1f, contentRight, ry1 - 1f, SubBg, 0.70f * fadeA);
                float areaY = ry0 + 4f * s + small.Ascent;
                for (int w = 0; w < r.Lines.Count; w++)
                {
                    WrapSpan sp = r.Lines[w];
                    UiText.DrawTyped(b, small, r.AreaLabel.AsSpan(sp.Start, sp.Len), _msgRect.X + 10f * s, areaY + w * smallLineH, 0x8ECDC8u, contentRight, fadeA);
                }
                continue;
            }

            float rowAlpha = (r.Flags & ChatLogFlags.IsContext) != 0 && (r.Flags & ChatLogFlags.IsMatch) == 0 ? 0.55f * fadeA : fadeA;
            bool hasPortrait = r.Portrait.Length > 0;
            float gutter = hasPortrait ? _portraitW + 8f * s : 0f;
            float textX0 = textLeftBase + gutter;
            float contX0 = textLeftBase + (hasPortrait ? gutter : 18f * s);
            uint chRgb = ChannelColor(r.Channel);

            if (hasPortrait)
            {
                float px = textLeftBase;
                float py = ry0 + 4f * s;
                Fill(b, px - 1f, py - 1f, px + _portraitW + 1f, py + _portraitH + 1f, ColBorder, 0.75f * rowAlpha);
                _portraits.Add(new PortraitDraw(px, py, _portraitW, _portraitH, r.Portrait, rowAlpha));
            }

            float line0Top = ry0 + 4f * s;
            float metaBaseY = line0Top + (bodyLineH - smallLineH) * 0.5f + small.Ascent;
            float metaPen = textX0;
            metaPen = UiText.DrawTyped(b, small, r.TimeStr.AsSpan(), metaPen, metaBaseY, Tx3, contentRight, rowAlpha) + 6f * s;
            _ = UiText.DrawTyped(b, small, r.TagStr.AsSpan(), metaPen, metaBaseY, chRgb, contentRight, rowAlpha);

            bool isMatch = (r.Flags & ChatLogFlags.IsMatch) != 0 && r.HlLen > 0 && r.HlStart < r.Text.Length;
            int hlS = isMatch ? (int)r.HlStart : 0;
            int hlE = isMatch ? (int)Math.Min((uint)r.Text.Length, r.HlStart + r.HlLen) : 0;
            int spkLen = r.SpeakerColorLen;

            for (int w = 0; w < r.Lines.Count; w++)
            {
                WrapSpan sp = r.Lines[w];
                int spanStart = sp.Start;
                int spanEnd = sp.Start + sp.Len;
                float lineTop = line0Top + w * bodyLineH;
                float lineBase = lineTop + bodyBase;
                float lx = w == 0 ? textX0 + r.MetaW : contX0;

                if (isMatch && hlE > spanStart && hlS < spanEnd)
                {
                    int o0 = Math.Max(spanStart, hlS);
                    int o1 = Math.Min(spanEnd, hlE);
                    float hx0 = lx + UiText.MeasureTyped(body, r.Text.AsSpan(spanStart, o0 - spanStart));
                    float hx1 = hx0 + UiText.MeasureTyped(body, r.Text.AsSpan(o0, o1 - o0));
                    if (hx0 < contentRight)
                        Fill(b, hx0, lineTop + 1f, MathF.Min(hx1, contentRight), lineTop + bodyLineH - 1f, Accent2, 0.38f * fadeA);
                }

                float pen = lx;
                if (spkLen > spanStart)
                {
                    int spkEnd = Math.Min(spanEnd, spkLen);
                    pen = UiText.DrawTyped(b, body, r.Text.AsSpan(spanStart, spkEnd - spanStart), pen, lineBase, chRgb, contentRight, rowAlpha);
                    if (spkEnd < spanEnd)
                        _ = UiText.DrawTyped(b, body, r.Text.AsSpan(spkEnd, spanEnd - spkEnd), pen, lineBase, Tx, contentRight, rowAlpha);
                }
                else
                {
                    _ = UiText.DrawTyped(b, body, r.Text.AsSpan(spanStart, sp.Len), pen, lineBase, Tx, contentRight, rowAlpha);
                }
            }
        }
        b.ClearClip();
        MsgScroll.Native = skin != null;
        MsgScroll.Draw(b, C(Frame2, fadeA), skin, hot: false, alpha: fadeA);

        // Footer status & follow-tail toggle.
        float ftrBase = _ftrRect.Y + (_ftrRect.H - small.LineHeight) * 0.5f + small.Ascent;
        UiText.Draw(b, small, toastVisible ? _toastText : _statusText, _ftrRect.X + 10f * s, ftrBase, toastVisible ? Ok : Tx2, _btnFollowTail.X - 8f * s, fadeA);
        if (_activeSessionId == 0)
            DrawBtn(b, skin, small, _btnFollowTail, _followTail ? "Follow tail: ON" : "Follow tail", _followTail, _hoverBtn == BtnId.FollowTail, fadeA);

        // Corner resize grip.
        UiChrome.ResizeGrip(b, X + W - 2f, Y + H - 2f, hot: false, alpha: fadeA);

        return true;
    }

    /// <summary>Emit any open dropdown or tooltip overlay in a separate flush pass above body text and portraits.</summary>
    public void EmitOverlay(VertexBatch b, Skin? skin)
    {
        if (!Open) return;
        GlyphAtlas? small = Small ?? Body;
        if (small == null) return;
        if (Drop.Open)
            Drop.Draw(b, small, small.Ascent, C(SubBg, 0.98f), C(Selected, 0.95f), Tx, skin);
        else if (Tip.Alpha > 0f)
            Tip.Draw(b, small, small.Ascent, C(SubBg, 0.98f), Tx, VpW, VpH, skin);
    }

    private void EnsureRowsFetched(int start, int count, GlyphAtlas body, GlyphAtlas small, float textAreaW, float s, int anchorRow)
    {
        if (count <= 0)
        {
            _lastFetchedStart = 0;
            _lastFetchedCount = 0;
            return;
        }
        if (_lastFetchedStart == start && _lastFetchedCount == count
            && _lastFetchedLiveGen == _liveGen && _lastFetchedSearchGen == _searchGen)
            return;

        int got = RustHost.ChatLogViewRowsRaw((uint)start, (uint)count, _rawRows, ref _rawStrBuf);
        _lastFetchedStart = start;
        _lastFetchedCount = got;
        _lastFetchedLiveGen = _liveGen;
        _lastFetchedSearchGen = _searchGen;

        bool wasAtBottom = _followTail && _activeSessionId == 0;
        for (int i = 0; i < got; i++)
        {
            ref readonly RustChatLogViewRow src = ref _rawRows[i];
            DecodedRow dst = _decodedRows[i];
            dst.LineIndex = src.LineIndex;
            dst.Channel = src.Channel;
            dst.Flags = src.Flags;
            dst.Hour = src.Hour;
            dst.Minute = src.Minute;
            dst.Second = src.Second;
            dst.HlStart = src.HlStart;
            dst.HlLen = src.HlLen;
            dst.TimeStr = $"{src.Hour:00}:{src.Minute:00}:{src.Second:00}";
            dst.TagStr = ChannelTag(src.Channel);
            dst.Speaker = SliceUtf8(_rawStrBuf, src.SpeakerOff, src.SpeakerLen);
            dst.Portrait = SliceUtf8(_rawStrBuf, src.PortraitOff, src.PortraitLen);
            dst.Text = SliceUtf8(_rawStrBuf, src.TextOff, src.TextLen);
            dst.AreaLabel = (src.Flags & ChatLogFlags.IsArea) != 0 ? "─── " + dst.Text + " ───" : "";
            dst.SpeakerColorLen = ComputeSpeakerColorLen(dst.Channel, dst.Speaker, dst.Text);
            WrapDecodedRow(dst, body, small, textAreaW, s);
            dst.Valid = true;
            UpdateRowHeight(start + i, dst.BlockH, anchorRow, adjustScroll: !wasAtBottom);
        }
        for (int i = got; i < _decodedRows.Length; i++) _decodedRows[i].Valid = false;
        MsgScroll.ContentH = _totalContentH;
        if (wasAtBottom && MsgScroll.Overflows)
            MsgScroll.Offset = MsgScroll.MaxOffset;
        else
            MsgScroll.Clamp();
    }

    private static int ComputeSpeakerColorLen(uint channel, string speaker, string text)
    {
        if (speaker.Length > 0 && text.Length >= speaker.Length + 2
            && text.StartsWith(speaker, StringComparison.Ordinal)
            && text[speaker.Length] == ':' && text[speaker.Length + 1] == ' ')
            return speaker.Length + 2;
        if ((channel & AllSpeechChannels) != 0)
        {
            int limit = Math.Min(64, text.Length);
            int idx = text.AsSpan(0, limit).IndexOf(": ", StringComparison.Ordinal);
            if (idx > 0) return idx + 2;
        }
        return 0;
    }

    private void WrapDecodedRow(DecodedRow dst, GlyphAtlas body, GlyphAtlas small, float textAreaW, float s)
    {
        dst.Lines.Clear();
        if ((dst.Flags & ChatLogFlags.IsDivider) != 0)
        {
            dst.MetaW = 0f;
            dst.BlockH = MathF.Max(14f * s, _baseRowH * 0.6f);
            return;
        }
        if ((dst.Flags & ChatLogFlags.IsArea) != 0)
        {
            dst.MetaW = 0f;
            float areaAvail = MathF.Max(60f * s, textAreaW - 20f * s);
            WrapText(dst.AreaLabel, small, areaAvail, areaAvail, dst.Lines);
            dst.BlockH = MathF.Max(dst.Lines.Count * small.LineHeight + 8f * s, _baseRowH);
            return;
        }

        bool hasPortrait = dst.Portrait.Length > 0;
        float gutter = hasPortrait ? _portraitW + 8f * s : 0f;
        dst.MetaW = UiText.MeasureTyped(small, dst.TimeStr.AsSpan()) + 6f * s
            + UiText.MeasureTyped(small, dst.TagStr.AsSpan()) + 6f * s;
        float line0Avail = MathF.Max(80f * s, textAreaW - gutter - dst.MetaW);
        float contIndent = hasPortrait ? gutter : 18f * s;
        float contAvail = MathF.Max(80f * s, textAreaW - contIndent);
        WrapText(dst.Text, body, line0Avail, contAvail, dst.Lines);
        float textH = dst.Lines.Count * body.LineHeight + 8f * s;
        dst.BlockH = hasPortrait ? MathF.Max(textH, _portraitH + 8f * s) : MathF.Max(textH, _baseRowH);
    }

    private static void WrapText(string text, GlyphAtlas atlas, float firstLineW, float contLineW, List<WrapSpan> outLines)
    {
        if (text.Length == 0)
        {
            outLines.Add(new WrapSpan(0, 0));
            return;
        }
        ReadOnlySpan<char> span = text.AsSpan();
        int i = 0;
        int lineStart = 0;
        int lastBreakEnd = -1;
        int lastBreakTrim = -1;
        float lineW = 0f;
        float maxW = firstLineW;

        while (i < span.Length)
        {
            char ch = span[i];
            if (ch == '\r' || ch == '\n')
            {
                int trimEnd = i;
                while (trimEnd > lineStart && span[trimEnd - 1] == ' ') trimEnd--;
                outLines.Add(new WrapSpan(lineStart, trimEnd - lineStart));
                i++;
                if (ch == '\r' && i < span.Length && span[i] == '\n') i++;
                lineStart = i;
                lastBreakEnd = -1;
                lastBreakTrim = -1;
                lineW = 0f;
                maxW = contLineW;
                continue;
            }

            Rune.DecodeFromUtf16(span[i..], out Rune ru, out int used);
            float adv = atlas.AdvanceOf(ru);
            if (lineW + adv > maxW && i > lineStart)
            {
                if (lastBreakEnd > lineStart)
                {
                    outLines.Add(new WrapSpan(lineStart, Math.Max(0, lastBreakTrim - lineStart)));
                    i = lastBreakEnd;
                }
                else
                {
                    outLines.Add(new WrapSpan(lineStart, i - lineStart));
                }
                lineStart = i;
                lastBreakEnd = -1;
                lastBreakTrim = -1;
                lineW = 0f;
                maxW = contLineW;
                continue;
            }

            lineW += adv;
            i += used;
            if (ch == ' ' || ch == '\t')
            {
                lastBreakTrim = i - used;
                lastBreakEnd = i;
            }
        }
        if (lineStart <= span.Length)
        {
            int len = span.Length - lineStart;
            if (len > 0 || outLines.Count == 0)
                outLines.Add(new WrapSpan(lineStart, len));
        }
    }

    private void ResetRowHeights(uint count)
    {
        int n = (int)count;
        if (_measuredH.Length < n)
            _measuredH = new float[Math.Max(n, Math.Max(256, _measuredH.Length * 2))];
        int blocks = (n + BlockSize - 1) / BlockSize;
        if (_blockSums.Length < blocks)
            _blockSums = new float[Math.Max(blocks, Math.Max(16, _blockSums.Length * 2))];
        for (int i = 0; i < n; i++) _measuredH[i] = 0f;
        for (int b = 0; b < blocks; b++)
        {
            int lo = b * BlockSize;
            int hi = Math.Min(n, lo + BlockSize);
            _blockSums[b] = (hi - lo) * _baseRowH;
        }
        _totalContentH = n * _baseRowH;
    }

    private void GrowRowHeights(uint oldCount, uint newCount)
    {
        int oldN = (int)oldCount;
        int newN = (int)newCount;
        if (newN <= oldN) return;
        if (_measuredH.Length < newN)
        {
            float[] next = new float[Math.Max(newN, Math.Max(256, _measuredH.Length * 2))];
            Array.Copy(_measuredH, next, oldN);
            _measuredH = next;
        }
        int oldBlocks = (oldN + BlockSize - 1) / BlockSize;
        int newBlocks = (newN + BlockSize - 1) / BlockSize;
        if (_blockSums.Length < newBlocks)
        {
            float[] nextB = new float[Math.Max(newBlocks, Math.Max(16, _blockSums.Length * 2))];
            Array.Copy(_blockSums, nextB, oldBlocks);
            _blockSums = nextB;
        }
        for (int i = oldN; i < newN; i++)
        {
            _measuredH[i] = 0f;
            _blockSums[i / BlockSize] += _baseRowH;
        }
        _totalContentH += (newN - oldN) * _baseRowH;
    }

    private float HeightOfRow(int rowIdx)
    {
        if ((uint)rowIdx >= _rowCount) return _baseRowH;
        float m = _measuredH[rowIdx];
        return m > 0f ? m : _baseRowH;
    }

    private void UpdateRowHeight(int rowIdx, float exactH, int anchorRow, bool adjustScroll)
    {
        if ((uint)rowIdx >= _rowCount || exactH <= 0f) return;
        float prev = HeightOfRow(rowIdx);
        _measuredH[rowIdx] = exactH;
        float delta = exactH - prev;
        if (MathF.Abs(delta) < 0.01f) return;
        _blockSums[rowIdx / BlockSize] += delta;
        _totalContentH += delta;
        if (adjustScroll && rowIdx < anchorRow)
            MsgScroll.Offset = MathF.Max(0f, MsgScroll.Offset + delta);
    }

    private float RowTopY(int rowIdx)
    {
        if (rowIdx <= 0 || _rowCount == 0) return 0f;
        int clamped = Math.Min(rowIdx, (int)_rowCount);
        int fullBlocks = clamped / BlockSize;
        float sum = 0f;
        for (int b = 0; b < fullBlocks; b++) sum += _blockSums[b];
        int remStart = fullBlocks * BlockSize;
        for (int i = remStart; i < clamped; i++) sum += HeightOfRow(i);
        return sum;
    }

    private int RowAtY(float y, out float rowTopY)
    {
        rowTopY = 0f;
        int n = (int)_rowCount;
        if (n <= 0 || y <= 0f) return 0;
        int blocks = (n + BlockSize - 1) / BlockSize;
        float acc = 0f;
        int b = 0;
        while (b < blocks && acc + _blockSums[b] <= y)
        {
            acc += _blockSums[b];
            b++;
        }
        if (b >= blocks)
        {
            rowTopY = MathF.Max(0f, _totalContentH - HeightOfRow(n - 1));
            return n - 1;
        }
        int i = b * BlockSize;
        int hi = Math.Min(n, i + BlockSize);
        while (i < hi)
        {
            float h = HeightOfRow(i);
            if (acc + h > y)
            {
                rowTopY = acc;
                return i;
            }
            acc += h;
            i++;
        }
        rowTopY = MathF.Max(0f, acc - HeightOfRow(n - 1));
        return n - 1;
    }

    private RectF RectOfBtn(BtnId id) => id switch
    {
        BtnId.Sessions => _btnSessions,
        BtnId.Folder => _btnFolder,
        BtnId.ExportTxt => _btnExport,
        BtnId.CopyLegacy => _btnCopyLeg,
        BtnId.Copy => _btnCopy,
        BtnId.Close => _btnClose,
        BtnId.AllSessions => _btnAllSess,
        BtnId.SearchClear => _btnSearchClear,
        BtnId.CaseToggle => _btnCase,
        BtnId.RegexToggle => _btnRegex,
        BtnId.ModeToggle => _btnMode,
        BtnId.ContextDrop => _btnContext,
        BtnId.PrevMatch => _btnPrevMatch,
        BtnId.NextMatch => _btnNextMatch,
        BtnId.SpeakerDrop => _btnSpeakerDrop,
        BtnId.ServerDrop => _btnServerDrop,
        BtnId.CharDrop => _btnCharDrop,
        BtnId.FollowTail => _btnFollowTail,
        _ => default,
    };

    private void HandleDropdownPick(string tag, int picked)
    {
        switch (tag)
        {
            case "context":
                if ((uint)picked < (uint)ContextValues.Length) { _contextIdx = picked; PushQueryToRust(); }
                break;
            case "speaker":
                _selectedSpeaker = picked <= 0 || picked >= _speakerChoices.Length ? "" : _speakerChoices[picked];
                PushQueryToRust();
                break;
            case "server":
                _selectedServer = picked <= 0 || picked >= _serverChoices.Length ? "" : _serverChoices[picked];
                RebuildCharChoices();
                ApplySessionFilter();
                break;
            case "char":
                _selectedChar = picked <= 0 || picked >= _charChoices.Length ? "" : _charChoices[picked];
                ApplySessionFilter();
                break;
        }
    }

    private bool HandleHeaderButton(float mx, float my)
    {
        if (_btnClose.Contains(mx, my)) { Close(); return true; }
        if (_btnSessions.Contains(mx, my)) { _sidebarOpen = !_sidebarOpen; Relayout(); return true; }
        if (_btnFolder.Contains(mx, my)) { OnOpenFolder?.Invoke(); ShowToast("Opened logs folder"); return true; }
        if (_btnCopy.Contains(mx, my)) { CopySelection(legacyFmt: false); return true; }
        if (_btnCopyLeg.Contains(mx, my)) { CopySelection(legacyFmt: true); return true; }
        if (_btnExport.Contains(mx, my)) { ExportSelection(); return true; }
        return false;
    }

    private bool IsOverHeaderButton(float mx, float my)
        => _btnClose.Contains(mx, my) || _btnSessions.Contains(mx, my) || _btnFolder.Contains(mx, my)
           || _btnExport.Contains(mx, my) || _btnCopyLeg.Contains(mx, my) || _btnCopy.Contains(mx, my);

    private BtnId HitButton(float mx, float my)
    {
        if (_btnClose.Contains(mx, my)) return BtnId.Close;
        if (_btnCopy.Contains(mx, my)) return BtnId.Copy;
        if (_btnCopyLeg.Contains(mx, my)) return BtnId.CopyLegacy;
        if (_btnExport.Contains(mx, my)) return BtnId.ExportTxt;
        if (_btnFolder.Contains(mx, my)) return BtnId.Folder;
        if (_btnSessions.Contains(mx, my)) return BtnId.Sessions;
        if (_btnSearchClear.Contains(mx, my)) return BtnId.SearchClear;
        if (_btnCase.Contains(mx, my)) return BtnId.CaseToggle;
        if (_btnRegex.Contains(mx, my)) return BtnId.RegexToggle;
        if (_btnMode.Contains(mx, my)) return BtnId.ModeToggle;
        if (_btnContext.Contains(mx, my)) return BtnId.ContextDrop;
        if (_btnPrevMatch.Contains(mx, my)) return BtnId.PrevMatch;
        if (_btnNextMatch.Contains(mx, my)) return BtnId.NextMatch;
        if (_btnSpeakerDrop.Contains(mx, my)) return BtnId.SpeakerDrop;
        if (_sidebarOpen && _btnServerDrop.Contains(mx, my)) return BtnId.ServerDrop;
        if (_sidebarOpen && _btnCharDrop.Contains(mx, my)) return BtnId.CharDrop;
        if (_sidebarOpen && _btnAllSess.Contains(mx, my)) return BtnId.AllSessions;
        if (_activeSessionId == 0 && _btnFollowTail.Contains(mx, my)) return BtnId.FollowTail;
        return BtnId.None;
    }

    private void JumpMatch(int delta)
    {
        if (_matchCount == 0) return;
        int n = (int)_matchCount;
        _currentMatchOrdinal = _currentMatchOrdinal < 0
            ? (delta >= 0 ? 0 : n - 1)
            : (_currentMatchOrdinal + delta + n) % n;
        int row = RustHost.ChatLogMatchRowIndex((uint)_currentMatchOrdinal);
        if (row >= 0)
        {
            _followTail = false;
            float target = MathF.Max(0f, RowTopY(row) - _msgRect.H * 0.4f);
            MsgScroll.Offset = target;
            MsgScroll.Clamp();
            _selAnchor = _selCursor = row;
        }
        RefreshMatchCounterText();
        RefreshStatusText();
    }

    private void RefreshMatchCounterText()
    {
        _matchCounterText = _matchCount > 0
            ? $"{Math.Max(0, _currentMatchOrdinal + 1)}/{_matchCount}"
            : (_searchBusy ? "..." : "0/0");
    }

    private void RefreshStatusText()
    {
        int sel = SelectionCount;
        _statusText = sel > 0
            ? $"{_rowCount} rows · {_matchCount} matches · {sel} selected"
            : $"{_rowCount} rows · {_matchCount} matches";
    }

    private void CopySelection(bool legacyFmt)
    {
        if (_rowCount == 0) return;
        uint start = SelectionStart >= 0 ? (uint)SelectionStart : 0u;
        uint end = SelectionEnd >= 0 ? (uint)SelectionEnd : _rowCount - 1;
        string text = RustHost.ChatLogFormatCopy(start, end, legacyFmt);
        if (text.Length == 0) return;
        _ = (CopyClipboard ?? SelectableText.Copy)(text);
        uint lines = end - start + 1;
        ShowToast(legacyFmt ? $"Copied {lines} lines (legacy)" : $"Copied {lines} lines");
    }

    private void ExportSelection()
    {
        if (_rowCount == 0) return;
        uint start = SelectionStart >= 0 ? (uint)SelectionStart : 0u;
        uint end = SelectionEnd >= 0 ? (uint)SelectionEnd : _rowCount - 1;
        string path = RustHost.ChatLogExportSnippet(start, end, legacyFmt: false, RustChatLogStamp.Now());
        if (path.Length > 0)
        {
            _ = (CopyClipboard ?? SelectableText.Copy)(path);
            ShowToast("Exported to " + System.IO.Path.GetFileName(path));
        }
    }

    private void RebuildSessionFilters()
    {
        var servers = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (ChatLogSessionEntry e in _allSessionEntries)
            if (e.Server.Length > 0) servers.Add(e.Server);
        var srvList = new List<string>(servers);
        srvList.Sort(StringComparer.OrdinalIgnoreCase);
        srvList.Insert(0, "All servers");
        _serverChoices = srvList.ToArray();
        if (_selectedServer.Length > 0 && Array.IndexOf(_serverChoices, _selectedServer) < 0)
            _selectedServer = "";
        RebuildCharChoices();
    }

    private void RebuildCharChoices()
    {
        var chars = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (ChatLogSessionEntry e in _allSessionEntries)
        {
            if (_selectedServer.Length > 0 && !string.Equals(e.Server, _selectedServer, StringComparison.OrdinalIgnoreCase)) continue;
            if (e.Character.Length > 0) chars.Add(e.Character);
        }
        var chList = new List<string>(chars);
        chList.Sort(StringComparer.OrdinalIgnoreCase);
        chList.Insert(0, "All characters");
        _charChoices = chList.ToArray();
        if (_selectedChar.Length > 0 && Array.IndexOf(_charChoices, _selectedChar) < 0)
            _selectedChar = "";
    }

    private void ApplySessionFilter()
    {
        _filteredSessions.Clear();
        string needle = SessionFilterInput.Text.Trim();
        foreach (ChatLogSessionEntry e in _allSessionEntries)
        {
            if (!e.IsLive)
            {
                if (_selectedServer.Length > 0 && !string.Equals(e.Server, _selectedServer, StringComparison.OrdinalIgnoreCase)) continue;
                if (_selectedChar.Length > 0 && !string.Equals(e.Character, _selectedChar, StringComparison.OrdinalIgnoreCase)) continue;
                if (needle.Length > 0
                    && !e.Label.Contains(needle, StringComparison.OrdinalIgnoreCase)
                    && !e.Server.Contains(needle, StringComparison.OrdinalIgnoreCase)
                    && !e.Character.Contains(needle, StringComparison.OrdinalIgnoreCase))
                    continue;
            }
            _filteredSessions.Add(e);
        }
        SessionScroll.ContentH = _filteredSessions.Count * _sessRowH;
        SessionScroll.Clamp();
    }

    private float MeasureSmall(string text) => Small != null ? UiText.Measure(Small, text) : text.Length * 7f * _s;

    private static RectF PlaceRight(ref float right, float y, float w, float h, float gap)
    {
        float x = right - w;
        right = x - gap;
        return new RectF(x, y, w, h);
    }

    private static void DrawBtn(VertexBatch b, Skin? skin, GlyphAtlas font, RectF r, string label, bool active, bool hot, float alpha)
    {
        if (r.W <= 0f || r.H <= 0f) return;
        UiChrome.Button(b, skin, r.X, r.Y, r.R, r.B, active, hot, alpha: alpha);
        float tw = UiText.Measure(font, label);
        float tx = r.X + MathF.Max(2f, (r.W - tw) * 0.5f);
        float ty = r.Y + (r.H - font.LineHeight) * 0.5f + font.Ascent;
        UiText.Draw(b, font, label, tx, ty, active || hot ? Hi : Tx, r.R - 2f, alpha);
    }

    private static void DrawDropBox(VertexBatch b, Skin? skin, GlyphAtlas font, RectF r, string value, float alpha)
    {
        if (r.W <= 0f || r.H <= 0f) return;
        UiChrome.Edit(b, skin, r.X, r.Y, r.R, r.B, focused: false, alpha: alpha);
        float by = r.Y + (r.H - font.LineHeight) * 0.5f + font.Ascent;
        Dropdown.DrawBox(b, font, r.X + 1f, r.Y + 1f, r.R - 1f, r.B - 1f, by, value, C(Input, 0f), Tx, alpha);
    }

    private static string SliceUtf8(byte[] buf, uint off, uint len)
    {
        if (len == 0 || off >= buf.Length) return "";
        int n = (int)Math.Min(len, (uint)(buf.Length - (int)off));
        return Encoding.UTF8.GetString(buf, (int)off, n);
    }

    private static string ChannelTag(uint ch)
    {
        if ((ch & ChatLogFlags.AreaChannel) != 0) return "[Area]";
        if ((ch & 0x0400u) != 0) return "[DM]";
        if ((ch & 0x0002u) != 0) return "[Tell]";
        if ((ch & 0x0008u) != 0) return "[Whisper]";
        if ((ch & 0x0004u) != 0) return "[Shout]";
        if ((ch & 0x0040u) != 0) return "[Party]";
        if ((ch & 0x0010u) != 0) return "[Combat]";
        if ((ch & 0x0020u) != 0) return "[Server]";
        if ((ch & 0x0080u) != 0) return "[Feedback]";
        return "[Talk]";
    }

    private static uint ChannelColor(uint ch)
    {
        if ((ch & ChatLogFlags.AreaChannel) != 0) return 0x8ECDC8u;
        if ((ch & 0x0400u) != 0) return 0xFF8C7Au;
        if ((ch & 0x0002u) != 0) return 0x7CE67Cu;
        if ((ch & 0x0008u) != 0) return 0xA9C7E8u;
        if ((ch & 0x0004u) != 0) return 0xFFBC6Eu;
        if ((ch & 0x0040u) != 0) return 0xFFD966u;
        if ((ch & 0x0010u) != 0) return 0xE09F7Du;
        if ((ch & 0x0020u) != 0) return 0x99CCFFu;
        if ((ch & 0x0080u) != 0) return 0xB8C4D4u;
        return 0xE8E8E8u;
    }
}
