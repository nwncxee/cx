using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.Text;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Workshop;

/// <summary>
/// Multi-source RimWorld-style Mod &amp; Asset Manager modal supporting Override and Development tiers,
/// source filters, profiles + clipboard export/import, dependency diagnostics &amp; topological auto-sort,
/// 2DA conflict warnings, linked external folders, and live Dev hot-reload controls.
/// Pure UI layout and emit state so <see cref="Emit"/> allocates 0 bytes cleanly.
/// </summary>
public sealed partial class WorkshopWindow
{
    public enum ManagerView
    {
        ModManager = 0,
        AllOverlaps = 1,
        DevHotReload = 2,
        StatusAndPaths = 3,
        Settings = 4,
    }

    public sealed class ModRowVm
    {
        public ulong Id;
        public ulong SteamId;
        public string Uid = "";
        public byte Tier;
        public bool Enabled;
        public bool Mounted;
        public byte Source;
        public byte SourceKind;
        public byte TitleSource;
        public bool IsSeparator;
        public bool SepCollapsed;
        public byte SepColor;
        public int RawActiveSlot = -1;
        public bool CanStepUp;
        public bool CanStepDn;
        public int SectionModCount;
        public string SectionCountLabel = "";
        public int ActiveRank = -1;
        public string RankLabel = "";
        public string SourceBadge = "";
        public string GitBadge = "";
        public string Title = "";
        public string SubLine = "";
        public string OverlapBadge = "";
        public string PinBadge = "";
        public string ConflictTag = "";
        public string WarningTip = "";
        public byte ConflictRelation; // 0 = none, 1 = selected wins, 2 = shadows selected
        public bool HasWarning;
        public bool HasVanillaShd;
        public bool Has2daConflict;
        public bool HasDepIssue;
        public bool HasPinWins;
        public bool HasPinLosses;
    }

    public sealed class InspectorOverlapVm
    {
        public byte Tier;
        public string BucketLabel = "";
        public string Filename = "";
        public string Label = "";
        public string Detail = "";
        public string PickerText = "";
        public ulong JumpModId;
        public string JumpUid = "";
        public string WinnerUid = "";
        public bool WinnerIsLocal;
        public string PinnedTarget = "";
        public bool ModWins;
        public bool IsLocal;
        public bool Is2da;
        public bool IsPinned;
        public bool PinStale;
        public bool LocalParticipates;
        public string[] CandidateUids = Array.Empty<string>();
    }

    public sealed class InspectorVm
    {
        public ulong ModId;
        public ulong SteamId;
        public string Uid = "";
        public byte Tier;
        public bool Exists;
        public bool Enabled;
        public bool Mounted;
        public byte Source;
        public byte SourceKind;
        public byte TitleSource;
        public bool HasManifest;
        public bool IsArchive;
        public bool CanCreateManifest;
        public bool IsSeparator;
        public bool SepCollapsed;
        public byte SepColor;
        public int RawActiveSlot = -1;
        public int RawActiveTotal;
        public bool CanStepUp;
        public bool CanStepDn;
        public int SectionModCount;
        public string[] SectionModUids = Array.Empty<string>();
        public int ActiveRank = -1;
        public int ActiveTotal;
        public string StatusBadge = "";
        public string SourceBadge = "";
        public string KindBadge = "";
        public string GitBranch = "";
        public string IdLine = "";
        public string DisplayTitle = "";
        public string[] TitleLines = Array.Empty<string>();
        public (string Key, string Val)[] MetaRows = Array.Empty<(string, string)>();
        public string[] WarningLines = Array.Empty<string>();
        public string[] DepIssueLines = Array.Empty<string>();
        public string[] DescLines = Array.Empty<string>();
        public InspectorOverlapVm[] Overlaps = Array.Empty<InspectorOverlapVm>();
        public string UrlText = "";
        public string PathText = "";
    }

    public sealed class OverlapRowVm
    {
        public byte Tier;
        public string BucketLabel = "";
        public string Filename = "";
        public bool Is2da;
        public bool IsPinned;
        public bool PinStale;
        public bool IsUnmatchedPin;
        public bool UnmatchedTargetActive;
        public bool LocalParticipates;
        public bool NaturalWinnerIsLocal;
        public string TierBadge = "";
        public string StatusPill = "";
        public string Title = "";
        public string Detail = "";
        public string PickerText = "";
        public ulong WinnerId;
        public string WinnerUid = "";
        public bool WinnerIsLocal;
        public string NaturalWinnerUid = "";
        public string PinnedTarget = "";
        public string[] CandidateUids = Array.Empty<string>();
    }

    public sealed class DevLinkVm
    {
        public byte Tier;
        public string TierLabel = "";
        public string Uid = "";
        public string Title = "";
        public string Path = "";
    }

    public sealed class DevEventVm
    {
        public string Header = "";
        public string Detail = "";
        public string Action = "";
    }

    public sealed class StatusRowVm
    {
        public bool IsSection;
        public bool IsWarn;
        public string Title = "";
        public string Detail = "";
        public string CopyPayload = "";
        public string CopyKey = "";
    }

    public const float FacePx = 18f, SmallPx = 14.5f;
    private const float WheelEm = 3.0f;
    private const float DragSlop = 5f;
    private const float ConfirmSec = 4f;
    private const float CopiedSec = 1.5f;

    internal Func<long> Clock = Stopwatch.GetTimestamp;
    public ExtenderLog? Log;

    // ---- external service hooks ----
    public Func<WorkshopSnapshotData>? SnapshotProvider;
    public Func<string>? ReportProvider;
    public Func<(bool InFlight, string Message)>? FetchStatusProvider;
    public Action<byte, string, bool>? OnToggleModUid;
    public Action<byte, string, int>? OnActivateModUidAt;
    public Action<string, string>? OnSetTitleUid;
    public Action<byte, bool>? OnSetTierAllEnabled;
    public Action<int>? OnSetPriority;
    public Action<int>? OnSetDevPriority;
    public Action<byte>? OnResetTierOrder;
    public Action<byte>? OnAutoSortTier;
    public Action<bool>? OnSetDevMasterOff;
    public Func<string, bool>? OnCreateManifest;
    public Action<string>? OnSelectProfile;
    public Func<string, bool, bool>? OnCreateProfile;
    public Action<string>? OnDeleteProfile;
    public Func<string>? OnExportProfile;
    public Func<string, bool>? OnImportProfile;
    public Func<string>? OnReadClipboard;
    public Func<byte, string, bool>? OnAddLink;
    public Action<string>? OnRemoveLink;
    public Action<bool>? OnSetHotReload;
    public Action? OnForceDevReload;
    public Action? OnRefresh;
    public Action? OnFetchMetadata;
    public Action<string>? OnCopyText;
    public Action<byte, string, byte>? OnAddSeparator;
    public Action<byte, string>? OnRemoveSeparator;
    public Action<byte, string, bool>? OnSetSeparatorCollapsed;
    public Action<byte, string, byte>? OnSetSeparatorColor;
    public Action<byte, string[]>? OnDisableModsBatch;
    public Action<byte, string, string, string>? OnSetFilePin;
    public Action<byte, string, string>? OnClearFilePin;
    public Action? OnClearAllFilePins;
    public Action? OnTestToast;
    public Action<float, float>? OnMoved;

    private sealed class ConflictDropContext
    {
        public byte Tier;
        public string BucketLabel = "";
        public string Filename = "";
        public string[] Targets = Array.Empty<string>();
    }

    // ---- geometry & typography ----
    public bool Open { get; private set; }
    public float X, Y, W, H;
    public float VpW, VpH;
    public float Em { get; private set; } = FacePx;
    public GlyphAtlas? Body, Small;
    public ManagerView View { get; private set; } = ManagerView.ModManager;

    public readonly ScrollColumn InactiveCol = new();
    public readonly ScrollColumn ActiveCol = new();
    public readonly ScrollColumn InspectorCol = new();
    public readonly ScrollColumn FullCol = new();
    public readonly Dropdown ProfileDrop = new();
    public readonly Dropdown ConflictDrop = new();
    public readonly Tooltip Tip = new();

    private static readonly string[] DefaultProfileChoices = { "default" };

    private readonly ThemedSkin _chrome = new();
    private readonly ThemedSkin _rowChrome = new();

    // ---- view state ----
    private WorkshopSnapshotData _snap = WorkshopSnapshotData.Empty;
    private WorkshopSnapshotData _lastRelayoutSnap = WorkshopSnapshotData.Empty;
    private readonly List<ModRowVm> _inactiveRows = new();
    private readonly List<ModRowVm> _activeRows = new();
    private readonly List<OverlapRowVm> _overlapRows = new();
    private readonly List<StatusRowVm> _statusRows = new();
    private readonly List<DevLinkVm> _devLinkRows = new();
    private readonly List<DevEventVm> _devEventRows = new();
    private InspectorVm _inspector = new();
    private readonly Dictionary<string, int> _activeIndexByUid = new(StringComparer.Ordinal);
    private readonly Dictionary<string, byte> _relToSelected = new(StringComparer.Ordinal);

    private byte _activeTier; // 0 = Override, 1 = Dev
    private byte _sourceFilter; // 0=All, 1=WS, 2=OVR, 3=MOD, 4=DEV, 5=HAK, 6=LNK
    private byte _overlapFilter; // 0=All, 1=Override, 2=Dev, 3=2DA Only, 4=Pinned
    private byte _linkTier = 1; // 0=Override, 1=Dev
    private string _summaryText = "";
    private string _overlapsTabLabel = "All Overlaps";
    private string _pinnedFilterLabel = "Pinned (0)";
    private string _pinBannerText = "";
    private string _inactiveHeader = "Inactive (0)";
    private string _activeHeader = "Active (0 · top wins)";
    private string _profileBtnLabel = "Profile: default";
    private string _devTierTabLabel = "Dev";
    private string _devTierTip = "";
    private string _devWatchBtnLabel = "Watchdog: ON";
    private string _devMasterBtnLabel = "Dev Tier: ON";
    private string _devMasterTip = "";
    private bool _hasAnyDevMods;
    private string _devWatchCountText = "Watching 0 Dev file(s)";
    private string _twoDaNoticeText = "";
    private string _conflictTruncBannerText = "";
    private string _inspOverlapTruncText = "";
    private string _inspOverlapNoneText = "No overlapping files in this tier.";
    private string _modSearch = "";
    private string _overlapSearch = "";
    private string ActiveSearch
    {
        get => View == ManagerView.AllOverlaps ? _overlapSearch : _modSearch;
        set
        {
            if (View == ManagerView.AllOverlaps) _overlapSearch = value;
            else _modSearch = value;
        }
    }
    private bool HidesCollapsedSections => _sourceFilter == 0 && string.IsNullOrEmpty(_modSearch);
    private bool CanStepDown(int rawSlot, bool isSep, bool sepCollapsed, int secModCount)
        => (HidesCollapsedSections && isSep && sepCollapsed ? rawSlot + 1 + secModCount : rawSlot + 1) < _unfilteredActiveCount;
    private bool _searchFocused;
    private string _selectedUid = "";
    private ulong _selectedId;
    private bool _renaming;
    private string _renameText = "";
    private bool _creatingProfile;
    private string _newProfileName = "";
    private bool _creatingSep;
    private string _newSepName = "";
    private byte _newSepColor;
    private string _linkPathText = "";
    private bool _linkPathFocused;
    private string _settingsPathInput = "";
    private bool _settingsPathFocused;
    private bool _settingsResetArmed;
    private long _settingsResetArmedAt;
    private string _lastFetchText = "";
    private bool _lastFetchInFlight;

    private int _unfilteredActiveCount;
    private int _unfilteredActiveModCount;
    private int _unfilteredInactiveCount;
    private int _unfilteredOrphanCount;
    private float _inspectorTextY0;
    private float _inspBadgesY;
    private float _inspRenameY;
    private float _inspRenameHintY;
    private float _inspSepColorY;
    private float _inspMetaY;
    private float _inspDepY;
    private float _inspDepH;
    private float _inspWarnY;
    private float _inspWarnH;
    private float _inspDescHeadY;
    private float _inspDescBodyY;
    private float _inspOverlapsHeadY;
    private float _inspectorOverlapsY0;
    private float _inspectorOverlapsRowH;

    // ---- interaction state ----
    private bool _pressed;
    /// <summary>The header move: the framework mover over <see cref="X"/>/<see cref="Y"/>, grabbed by the header
    /// press, saved through <see cref="OnMoved"/>.</summary>
    private readonly WindowFrame _frame;
    private float _lastMx, _lastMy;
    private int _hoverView = -1;
    private bool _hoverClose;
    private int _hoverFooterBtn = -1;
    private int _hoverInspBtn = -1;
    private int _hoverOverlapIdx = -1;
    private int _hoverInspOvResetIdx = -1;
    private int _hoverInspOvPickerIdx = -1;
    private int _hoverFullOverlapIdx = -1;
    private int _hoverOverlapResetIdx = -1;
    private int _hoverOverlapPickerIdx = -1;
    private bool _hoverPinBannerReset;
    private string _hoverModUid = "";
    private bool _hoverModActive;
    private int _hoverInlineBtn = -1; // active: 0=up,1=dn,2=rem ; inactive: 0=add
    private int _hoverDevLinkRemove = -1;
    private bool _hoverAddSepBtn;
    private int _hoverSepColor = -1;
    private int _hoverInspSepColor = -1;
    private int _hoverSettingsBtn = -1;
    private int _hoverTierBtn = -1;
    private int _hoverPrioBtn = -1;
    private int _hoverOverlapFilter = -1;
    private int _hoverProfileBtn = -1;
    private int _hoverSourceFilter = -1;
    private int _hoverToggleAll = -1;
    private int _hoverSepCreateBtn = -1;
    private bool _hoverAutoSort;
    private bool _hoverDevMaster;

    private string _pressModUid = "";
    private bool _pressFromActive;
    private float _pressX, _pressY;
    private bool _dragging;
    private string _dragModUid = "";
    private bool _dragFromActive;
    private bool _dragIsSeparator;
    private string _dragTitle = "";
    private bool _dropOnActive;
    private bool _dropOnInactive;
    private int _dropVisualSlot;

    private bool _resetArmed;
    private long _resetArmedAt;
    private bool _clearPinsArmed;
    private long _clearPinsArmedAt;
    private bool _profileDeleteArmed;
    private long _profileDeleteArmedAt;
    private bool _lastEmitNative;
    private string _copiedTag = "";
    private long _copiedAt;

    public string SearchText => ActiveSearch;
    public bool SearchFocused => _searchFocused;
    public bool Renaming => _renaming;
    public bool CreatingSeparator => _creatingSep;
    public bool TextEditing => _searchFocused || _renaming || _creatingProfile || _creatingSep || _linkPathFocused || _settingsPathFocused;
    public bool Dragging => _dragging;
    public bool Moving => _frame.Active;
    /// <summary>The header move is placing the window (the pointer has moved since the press), for the alignment grid.</summary>
    internal bool Placing => _frame.Placing && _frame.Moved;
    /// <summary>The header move's frame: the host registers it as a snap target and gathers its neighbours.</summary>
    internal WindowFrame Frame => _frame;
    public ulong SelectedId => _selectedId;
    public string SelectedUid => _selectedUid;
    public byte ActiveTier => _activeTier;
    public byte SourceFilter => _sourceFilter;
    public byte OverlapFilter => _overlapFilter;
    internal string DevTierTabLabel => _devTierTabLabel;
    internal string DevMasterButtonLabel => _devMasterBtnLabel;
    public IReadOnlyList<ModRowVm> InactiveRows => _inactiveRows;
    public IReadOnlyList<ModRowVm> ActiveRows => _activeRows;
    public IReadOnlyList<OverlapRowVm> OverlapRows => _overlapRows;
    public IReadOnlyList<DevLinkVm> DevLinkRows => _devLinkRows;
    public IReadOnlyList<DevEventVm> DevEventRows => _devEventRows;
    public IReadOnlyList<StatusRowVm> StatusRows => _statusRows;
    public InspectorVm SelectedInspector => _inspector;
    internal float InspectorOverlapRowScreenY(int idx)
        => InspectorCol.ToScreen(_inspectorOverlapsY0 + idx * _inspectorOverlapsRowH + _inspectorOverlapsRowH * 0.5f);

    internal float InspectorOverlapRowTopScreenY(int idx)
        => InspectorCol.ToScreen(_inspectorOverlapsY0 + idx * _inspectorOverlapsRowH);

    private const string OverrideTierTip = "Override tier (11M–13M): Steam Workshop, override/, mods/, userpatch.ini, and linked Override folders.";
    private static readonly string[] ViewNames = { "Mod Manager", "All Overlaps", "Dev & Hot-Reload", "Status & Paths", "Settings" };
    private static readonly string[] SepColorNames = { "Gold", "Blue", "Emerald", "Violet", "Crimson", "Slate" };
    private static readonly uint[] SepAccentRgb = { 0xC8963Eu, 0x4E8CD2u, 0x46A86Cu, 0x9B6CE0u, 0xCD5555u, 0x7E8C9Eu }; // not-an-offset: 24-bit RGB palette
    private static readonly string[] SourceFilterLabels = { "All", "WS", "OVR", "MOD", "DEV", "HAK", "LNK" };
    private static readonly string[] OverlapFilterLabels = { "All", "Override", "Dev", "2DA Only", "Pinned" };
    private static readonly string[] InspOrderLabels = { "Top", "Up", "Dn", "Bot" };
    private static readonly string[] InspUtilLabels = { "Rename", "Copy URL", "Copy Path" };
    private static readonly string[] FooterLabels = { "Fetch Steam Info", "Reset Order", "Copy Report", "Apply & Refresh" };

    private string ViewTabLabel(int idx) => idx == (int)ManagerView.AllOverlaps ? _overlapsTabLabel : ViewNames[idx];
    private string OverlapFilterCaption(int idx) => idx == 4 ? _pinnedFilterLabel : OverlapFilterLabels[idx];

    // ---- em metrics ----
    private float BodyLh => Body?.LineHeight ?? Em * 1.2f;
    private float SmallLh => Small?.LineHeight ?? Em * 0.95f;
    private float Pad => 0.9f * Em;
    private float HeaderH => 2.5f * Em;
    private float CloseW => 1.7f * Em;
    private float ToolbarH => 2.25f * Em;
    private float SubToolbarH => View == ManagerView.ModManager ? 2.05f * Em : 0f;
    private float DevControlBarH => View == ManagerView.DevHotReload ? 4.4f * Em : 0f;
    private float FooterH => 2.5f * Em;
    private float ColGap => 0.55f * Em;
    private float PaneHeadH => 2.0f * Em;
    private float RowH => 2.95f * Em;
    private float OverlapBannerH => 2.2f * Em;
    private float OverlapRowH => 3.0f * Em;
    private float InspBtnH => 1.55f * Em;
    private float InspActionH => 2f * InspBtnH + 0.9f * Em;
    private float FooterBtnH => 1.65f * Em;
    private float ViewTabH => 1.65f * Em;

    /// <summary>A closed manager. Its header move clamps to the viewport it was measured at, snaps (the grid only once the
    /// pointer moves), takes its neighbours from the host (<see cref="SetSnapRects"/>), and saves on release.</summary>
    public WorkshopWindow()
    {
        _frame = new WindowFrame(() => (X, Y, W, H), (x, y, _, _) => { X = x; Y = y; })
        {
            Viewport = () => (VpW, VpH),
            ClampAlways = true,
            GridAfterMotion = true,
            GatherOnPress = false,
            SnapOrder = WindowSnap.Order.Workshop,
            Cursor = FrameCursor.None,
            MoveHandle = HeaderMoveAt,
            OnApplied = _ => Place(),
            OnPlaced = _ => OnMoved?.Invoke(X, Y),
        };
    }

    public void OpenAt(float vpW, float vpH, float em = FacePx, GlyphAtlas? body = null, GlyphAtlas? small = null,
                       float? savedX = null, float? savedY = null)
    {
        if (!Open) UiSound.PlayOpen();
        Open = true;
        _pressed = false;
        _frame.Cancel();
        CancelDrag();
        _renaming = false;
        _renameText = "";
        _creatingProfile = false;
        _newProfileName = "";
        _creatingSep = false;
        _newSepName = "";
        _newSepColor = 0;
        _linkPathFocused = false;
        _settingsPathInput = WorkshopKnobs.UiPath();
        _settingsPathFocused = false;
        _settingsResetArmed = false;
        _searchFocused = false;
        _resetArmed = false;
        _clearPinsArmed = false;
        _profileDeleteArmed = false;
        _copiedTag = "";
        ProfileDrop.Close();
        ConflictDrop.Close();
        Tip.Cut();
        ClearHoverState();
        InactiveCol.Reset();
        ActiveCol.Reset();
        InspectorCol.Reset();
        FullCol.Reset();

        Measure(vpW, vpH, em, body, small);
        float defX = MathF.Round((vpW - W) * 0.5f);
        float defY = MathF.Round((vpH - H) * 0.5f);
        X = savedX.HasValue ? Window.ClampAxis(savedX.Value, W, vpW) : defX;
        Y = savedY.HasValue ? Window.ClampAxis(savedY.Value, H, vpH) : defY;
        Place();
        Relayout();
    }

    public void Rebase(float vpW, float vpH, float em, GlyphAtlas? body, GlyphAtlas? small)
    {
        CancelDrag();
        ProfileDrop.Close();
        ConflictDrop.Close();
        Tip.Cut();
        ClearHoverState();
        Measure(vpW, vpH, em, body, small);
        X = Window.ClampAxis(X, W, vpW);
        Y = Window.ClampAxis(Y, H, vpH);
        Place();
        Relayout();
    }

    public void FitFacePx(float vpW, float vpH, float scale, out float bodyPx, out float smallPx)
    {
        float s = Math.Clamp(scale, 0.5f, 4f);
        float maxW = vpW > 0f ? MathF.Round(vpW * 0.94f) : float.MaxValue;
        float maxH = vpH > 0f ? MathF.Round(vpH * 0.92f) : float.MaxValue;
        float maxEm = MathF.Min(maxW / 66f, maxH / 26f);
        bodyPx = MathF.Round(Math.Clamp(MathF.Min(FacePx * s, maxEm), TextRig.MinFontPx, TextRig.AtlasMaxPx));
        smallPx = MathF.Round(Math.Clamp(bodyPx * (SmallPx / FacePx), TextRig.MinFontPx, TextRig.AtlasMaxPx));
    }

    private void Measure(float vpW, float vpH, float em, GlyphAtlas? body, GlyphAtlas? small)
    {
        VpW = vpW;
        VpH = vpH;
        Em = em;
        Body = body;
        Small = small;

        float baseW = MathF.Round(vpW * 0.88f);
        float baseH = MathF.Round(vpH * 0.86f);
        float maxW = MathF.Round(vpW * 0.95f);
        float maxH = MathF.Round(vpH * 0.93f);
        W = MathF.Round(Math.Clamp(MathF.Max(baseW, 66f * em), baseW, maxW));
        H = MathF.Round(Math.Clamp(MathF.Max(baseH, 26f * em), baseH, maxH));
    }

    public void Close()
    {
        if (Open) UiSound.PlayClose();
        Open = false;
        _pressed = false;
        _frame.Cancel();
        CancelDrag();
        ClearTextFocus();
        _newSepColor = 0;
        _settingsPathInput = WorkshopKnobs.UiPath();
        _settingsResetArmed = false;
        _resetArmed = false;
        _clearPinsArmed = false;
        _profileDeleteArmed = false;
        ProfileDrop.Close();
        ConflictDrop.Close();
        Tip.Cut();
        ClearHoverState();
        InactiveCol.MouseUp();
        ActiveCol.MouseUp();
        InspectorCol.MouseUp();
        FullCol.MouseUp();
    }

    /// <summary>The snap targets for the header move just started (cold: once per press). Nothing while not moving.</summary>
    internal void SetSnapRects(NuiSnapRect[] rects)
    {
        if (_frame.Active) _frame.UseSnapRects(rects);
    }

    /// <summary>The game window lost focus: a header move stops where the last motion put it, unsaved (as
    /// <see cref="WindowFrame.Cancel"/> does); a row drag is dropped with no move; a scrollbar thumb lets go; and a text
    /// field closes the way a press on the header closes it. Dropdowns stay open.</summary>
    internal void FocusLost()
    {
        if (!Open) return;
        _pressed = false;
        _frame.Cancel();
        CancelDrag();
        InactiveCol.MouseUp();
        ActiveCol.MouseUp();
        InspectorCol.MouseUp();
        FullCol.MouseUp();
        ProfileDrop.MouseUp();
        ConflictDrop.MouseUp();
        BlurTextFields();
    }

    public void SetView(ManagerView view)
    {
        if (View == view) return;
        UiSound.PlaySelect();
        View = view;
        ClearTextFocus();
        _settingsResetArmed = false;
        _clearPinsArmed = false;
        _profileDeleteArmed = false;
        if (view == ManagerView.Settings)
            _settingsPathInput = WorkshopKnobs.UiPath();
        CancelDrag();
        ProfileDrop.Close();
        ConflictDrop.Close();
        Tip.Cut();
        ClearHoverState();
        FullCol.Reset();
        Place();
        Relayout();
    }

    public void SetTier(byte tier)
    {
        if (_activeTier == tier) return;
        UiSound.PlaySelect();
        _activeTier = tier;
        if ((tier == 0 && _sourceFilter == 4) || (tier == 1 && _sourceFilter is 1 or 2 or 3))
            _sourceFilter = 0;
        ClearTextFocus();
        _profileDeleteArmed = false;
        CancelDrag();
        ProfileDrop.Close();
        ConflictDrop.Close();
        Tip.Cut();
        ClearHoverState();
        InactiveCol.Offset = 0f;
        ActiveCol.Offset = 0f;
        InspectorCol.Offset = 0f;
        Relayout();
    }

    private void Place()
    {
        SyncColumnLook();
        float bodyY = BodyTop();
        float bodyH = MathF.Max(4f * Em, BodyBottom() - bodyY);
        float innerW = W - 2f * Pad;

        if (View == ManagerView.ModManager)
        {
            PaneBounds(0, out float ix0, out float ix1);
            PaneBounds(1, out float ax0, out float ax1);
            PaneBounds(2, out float px0, out float px1);
            float listTop = bodyY + PaneHeadH;
            float listH = MathF.Max(2f * Em, bodyH - PaneHeadH);
            InactiveCol.SetRect(ix0, listTop, ix1 - ix0, listH);
            ActiveCol.SetRect(ax0, listTop, ax1 - ax0, listH);
            InspectorCol.SetRect(px0, listTop + InspActionH, px1 - px0, MathF.Max(2f * Em, listH - InspActionH));
            FullCol.SetRect(X + Pad, bodyY, innerW, bodyH);
        }
        else if (View == ManagerView.DevHotReload)
        {
            float listY = bodyY + DevControlBarH + 0.35f * Em;
            float listH = MathF.Max(3f * Em, BodyBottom() - listY);
            FullCol.SetRect(X + Pad, listY, innerW, listH);
        }
        else
        {
            FullCol.SetRect(X + Pad, bodyY, innerW, bodyH);
        }
    }

    private float ActiveSubToolbarH => View == ManagerView.ModManager ? SubToolbarH : 0f;
    private float DisabledBannerH => !_snap.EnabledBoot || !WorkshopKnobs.UiEnabled() ? 1.85f * Em : 0f;
    private float ToolbarBottom() => Y + HeaderH + ToolbarH + ActiveSubToolbarH;
    private float BodyTop() => ToolbarBottom() + DisabledBannerH;
    private float BodyBottom() => Y + H - FooterH;

    private void CancelDrag()
    {
        _dragging = false;
        _dragModUid = "";
        _dragIsSeparator = false;
        _pressModUid = "";
        _dropOnActive = false;
        _dropOnInactive = false;
    }

    private void ClearHoverState()
    {
        _hoverView = -1;
        _hoverClose = false;
        _hoverFooterBtn = -1;
        _hoverInspBtn = -1;
        _hoverOverlapIdx = -1;
        _hoverInspOvResetIdx = -1;
        _hoverInspOvPickerIdx = -1;
        _hoverFullOverlapIdx = -1;
        _hoverOverlapResetIdx = -1;
        _hoverOverlapPickerIdx = -1;
        _hoverPinBannerReset = false;
        _hoverModUid = "";
        _hoverModActive = false;
        _hoverInlineBtn = -1;
        _hoverDevBtn = -1;
        _hoverDevLinkRemove = -1;
        _hoverAddSepBtn = false;
        _hoverSepColor = -1;
        _hoverInspSepColor = -1;
        _hoverSettingsBtn = -1;
        _hoverTierBtn = -1;
        _hoverPrioBtn = -1;
        _hoverOverlapFilter = -1;
        _hoverProfileBtn = -1;
        _hoverSourceFilter = -1;
        _hoverToggleAll = -1;
        _hoverSepCreateBtn = -1;
        _hoverAutoSort = false;
        _hoverDevMaster = false;
    }

    private void PaneBounds(int idx, out float x0, out float x1)
    {
        float innerW = W - 2f * Pad - 2f * ColGap;
        float w0 = MathF.Round(innerW * 0.285f);
        float w1 = MathF.Round(innerW * 0.375f);
        float w2 = MathF.Max(4f * Em, innerW - w0 - w1);
        float baseX = X + Pad;
        switch (idx)
        {
            case 0: x0 = baseX; x1 = x0 + w0; break;
            case 1: x0 = baseX + w0 + ColGap; x1 = x0 + w1; break;
            default: x0 = baseX + w0 + ColGap + w1 + ColGap; x1 = x0 + w2; break;
        }
    }

    private void SyncColumnLook()
    {
        bool nat = NativeArt;
        float sc = Em > 0f ? Em / FacePx : 0f;
        InactiveCol.Native = nat; InactiveCol.Scale = sc;
        ActiveCol.Native = nat; ActiveCol.Scale = sc;
        InspectorCol.Native = nat; InspectorCol.Scale = sc;
        FullCol.Native = nat; FullCol.Scale = sc;
        ProfileDrop.List.Native = nat; ProfileDrop.List.Scale = sc;
        ConflictDrop.List.Native = nat; ConflictDrop.List.Scale = sc;
    }

    public void Relayout()
    {
        WorkshopSnapshotData next = SnapshotProvider?.Invoke() ?? WorkshopSnapshotData.Empty;
        if (!ReferenceEquals(next, _lastRelayoutSnap))
        {
            _lastRelayoutSnap = next;
            ProfileDrop.Close();
            ConflictDrop.Close();
            CancelDrag();
        }
        _snap = next;
        if (FetchStatusProvider != null)
            (_lastFetchInFlight, _lastFetchText) = FetchStatusProvider();
        RebuildView();
    }

    internal bool PollAsyncStatus()
    {
        if (FetchStatusProvider == null) return false;
        (bool inFlight, string msg) = FetchStatusProvider();
        if (inFlight == _lastFetchInFlight && msg == _lastFetchText) return false;
        _lastFetchInFlight = inFlight;
        _lastFetchText = msg;
        Relayout();
        return true;
    }

    private void RebuildView()
    {
        Place();

        int totalDevMods = 0;
        foreach (WorkshopModEntry m in _snap.Mods)
            if (m.Tier == 1 && !m.IsSeparator) totalDevMods++;
        _hasAnyDevMods = totalDevMods > 0;
        _devTierTabLabel = totalDevMods == 0
            ? "Dev"
            : _snap.DevMasterOff
                ? "Dev (OFF)"
                : $"Dev ({_snap.MountedDevMods})";
        _devTierTip = _snap.DevMasterOff
            ? "Development tier (70M–71M, currently PAUSED via Dev Tier: OFF). Always overrides Override & server files when ON."
            : $"Development tier (70M–71M, {_snap.MountedDevMods}/{totalDevMods} active). Always overrides Override & server NWSync/HAK files.";
        _devMasterBtnLabel = _snap.DevMasterOff ? "Dev Tier: OFF" : "Dev Tier: ON";
        _devMasterTip = _snap.DevMasterOff
            ? "Development tier is OFF (all Dev packages paused; order preserved). Click to turn Development tier ON live."
            : _snap.MountedDevMods > 0
                ? $"Development tier is ON ({_snap.MountedDevMods} active package(s), {_snap.MountedDevFiles} file(s) outranking Override & server files). Click to pause all Development packages live."
                : "Development tier is ON (0 active packages). Click to pause the Development tier live.";

        _summaryText = !_snap.EnabledBoot
            ? "Mod Manager off (restart after enabling)"
            : $"Profile: {_snap.ActiveProfile} · Ovr {_snap.MountedOverrideMods} ({_snap.MountedOverrideFiles}) · Dev {_snap.MountedDevMods} ({_snap.MountedDevFiles})"
              + (_snap.TwoDaConflicts > 0 ? $" · {_snap.TwoDaConflicts} 2DA" : "")
              + (_snap.ActivePinCount > 0 ? $" · {_snap.ActivePinCount} pin{(_snap.ActivePinCount == 1 ? "" : "s")}" : "")
              + (_snap.DevMasterOff ? " · DEV OFF" : "");

        _overlapsTabLabel = _snap.ActivePinCount > 0
            ? $"All Overlaps ({_snap.ActivePinCount} pin{(_snap.ActivePinCount == 1 ? "" : "s")})"
            : "All Overlaps";
        _pinnedFilterLabel = $"Pinned ({_snap.ActivePinCount})";
        _pinBannerText = _snap.ActivePinCount == 0
            ? ""
            : _snap.StalePinCount > 0
                ? $"Pinned Overrides ({_snap.ActivePinCount} active · {_snap.StalePinCount} stale/idle) — per-file winners override load order"
                : $"Pinned Overrides ({_snap.ActivePinCount} active) — per-file winners override load order";
        if (_snap.ActivePinCount == 0) _clearPinsArmed = false;
        _twoDaNoticeText = _snap.TwoDaConflicts > 0
            ? $"{_snap.TwoDaConflicts} .2da conflict(s) detected (2DAs are NOT auto-merged; top active package wins whole file)"
            : "";
        _conflictTruncBannerText = _snap.TotalConflicts > _snap.Conflicts.Length
            ? $"Showing first {_snap.Conflicts.Length} of {_snap.TotalConflicts} overlaps — filter or resolve top conflicts to see remaining"
            : "";

        if (View == ManagerView.ModManager)
        {
            _inactiveRows.Clear();
            _activeRows.Clear();
            _activeIndexByUid.Clear();

            var modByUid = new Dictionary<string, WorkshopModEntry>(_snap.Mods.Length, StringComparer.Ordinal);
            var modRankByUid = new Dictionary<string, int>(_snap.Mods.Length, StringComparer.Ordinal);
            var secModCounts = new Dictionary<string, int>(StringComparer.Ordinal);
            var secModUids = new Dictionary<string, List<string>>(StringComparer.Ordinal);
            _unfilteredActiveCount = 0;
            _unfilteredActiveModCount = 0;
            _unfilteredInactiveCount = 0;
            _unfilteredOrphanCount = 0;
            string? curSepUid = null;

            foreach (WorkshopModEntry m in _snap.Mods)
            {
                if (!string.IsNullOrEmpty(m.Uid)) modByUid[m.Uid] = m;
                if (m.Tier != _activeTier) continue;
                if (m.Source == 2)
                {
                    _unfilteredOrphanCount++;
                }
                else if (m.Enabled)
                {
                    _activeIndexByUid[m.Uid] = _unfilteredActiveCount;
                    _unfilteredActiveCount++;
                    if (m.IsSeparator)
                    {
                        curSepUid = m.Uid;
                        if (!secModUids.ContainsKey(curSepUid))
                            secModUids[curSepUid] = new List<string>();
                    }
                    else
                    {
                        modRankByUid[m.Uid] = _unfilteredActiveModCount;
                        _unfilteredActiveModCount++;
                        if (curSepUid != null)
                        {
                            secModCounts[curSepUid] = secModCounts.TryGetValue(curSepUid, out int sc) ? sc + 1 : 1;
                            secModUids[curSepUid].Add(m.Uid);
                        }
                    }
                }
                else if (!m.IsSeparator)
                {
                    _unfilteredInactiveCount++;
                }
            }

            string prevSel = _selectedUid;
            if (string.IsNullOrEmpty(_selectedUid) || !modByUid.TryGetValue(_selectedUid, out WorkshopModEntry? selEntry) || selEntry.Tier != _activeTier)
            {
                _selectedUid = "";
                foreach (WorkshopModEntry m in _snap.Mods)
                {
                    if (m.Tier == _activeTier && m.Enabled && m.Source != 2 && !m.IsSeparator) { _selectedUid = m.Uid; break; }
                }
                if (string.IsNullOrEmpty(_selectedUid))
                {
                    foreach (WorkshopModEntry m in _snap.Mods)
                    {
                        if (m.Tier == _activeTier) { _selectedUid = m.Uid; break; }
                    }
                }
            }
            _selectedId = !string.IsNullOrEmpty(_selectedUid) && modByUid.TryGetValue(_selectedUid, out WorkshopModEntry? sm) ? sm.Id : 0;
            if (_selectedUid != prevSel)
            {
                _renaming = false;
                _renameText = "";
            }

            _relToSelected.Clear();
            if (!string.IsNullOrEmpty(_selectedUid))
            {
                foreach (WorkshopConflictEntry c in _snap.Conflicts)
                {
                    if (!c.WinnerIsLocal && c.WinnerUid == _selectedUid)
                    {
                        foreach (string suid in c.ShadowedUids)
                            if (!string.IsNullOrEmpty(suid) && suid != _selectedUid && !_relToSelected.ContainsKey(suid))
                                _relToSelected[suid] = 1;
                    }
                    else
                    {
                        bool selShadowed = false;
                        foreach (string suid in c.ShadowedUids)
                            if (suid == _selectedUid) { selShadowed = true; break; }
                        if (selShadowed && !c.WinnerIsLocal && !string.IsNullOrEmpty(c.WinnerUid))
                            _relToSelected[c.WinnerUid] = 2;
                    }
                }
            }

            bool insideCollapsedSep = false;
            int visibleActiveMods = 0;

            foreach (WorkshopModEntry m in _snap.Mods)
            {
                if (m.Tier != _activeTier) continue;
                if (m.IsSeparator)
                {
                    insideCollapsedSep = m.SepCollapsed;
                    if (_sourceFilter != 0) continue;
                    if (!string.IsNullOrEmpty(_modSearch) && !MatchesSearch(m, _modSearch)) continue;
                    int sepRawSlot = _activeIndexByUid.TryGetValue(m.Uid, out int rs) ? rs : 0;
                    int secCount = secModCounts.TryGetValue(m.Uid, out int sc) ? sc : 0;
                    string secLbl = secCount == 1
                        ? (m.SepCollapsed ? "1 hidden" : "1 mod")
                        : (m.SepCollapsed ? $"{secCount} hidden" : $"{secCount} mods");
                    _activeRows.Add(new ModRowVm
                    {
                        Id = m.Id,
                        Uid = m.Uid,
                        Tier = m.Tier,
                        Enabled = true,
                        Mounted = true,
                        Source = 0,
                        SourceKind = 10,
                        TitleSource = m.TitleSource,
                        IsSeparator = true,
                        SepCollapsed = m.SepCollapsed,
                        SepColor = m.SepColor,
                        RawActiveSlot = sepRawSlot,
                        SectionModCount = secCount,
                        SectionCountLabel = secLbl,
                        ActiveRank = -1,
                        Title = string.IsNullOrEmpty(m.DisplayTitle) ? "Section" : m.DisplayTitle,
                    });
                    continue;
                }

                bool isActive = m.Enabled && m.Source != 2;
                if (isActive && HidesCollapsedSections && insideCollapsedSep) continue;
                if (!MatchesSourceFilter(m, _sourceFilter)) continue;
                if (!MatchesSearch(m, _modSearch)) continue;

                bool alloyOn = CX.Alloy.Renderer.On;
                bool hasWarn = m.Source == 2 || (m.VanillaShdCount > 0 && alloyOn) || m.MisplacedRootFiles > 0
                    || m.OversizedResRefCount > 0 || m.DepIssueCount > 0;
                string warnTip = BuildWarningTip(m);
                uint ovrTotal = m.ConflictWins + m.ConflictLosses;
                string ovrBadge = m.TwoDaConflictCount > 0
                    ? $"[2DA:{m.TwoDaConflictCount}]"
                    : ovrTotal > 0 ? $"{ovrTotal} ovr" : "";
                string pinBadge = m.PinWins > 0 && m.PinLosses > 0
                    ? $"PIN:+{m.PinWins}/-{m.PinLosses}"
                    : m.PinWins > 0
                        ? $"PIN:+{m.PinWins}"
                        : m.PinLosses > 0
                            ? $"PIN:-{m.PinLosses}"
                            : "";
                string subLine = m.Source == 2
                    ? $"{m.Uid} · orphan · {FormatSize(m.SizeBytes)}"
                    : BuildModSubLine(m);
                string gitBadge = string.IsNullOrEmpty(m.GitBranch) ? "" : m.GitBranch;

                if (isActive)
                {
                    int rawIdx = _activeIndexByUid.TryGetValue(m.Uid, out int r) ? r : 0;
                    int mRank = modRankByUid.TryGetValue(m.Uid, out int mr) ? mr : 0;
                    byte rel = _relToSelected.TryGetValue(m.Uid, out byte rl) ? rl : (byte)0;
                    visibleActiveMods++;
                    _activeRows.Add(new ModRowVm
                    {
                        Id = m.Id,
                        SteamId = m.SteamId,
                        Uid = m.Uid,
                        Tier = m.Tier,
                        Enabled = true,
                        Mounted = m.Mounted,
                        Source = m.Source,
                        SourceKind = m.SourceKind,
                        TitleSource = m.TitleSource,
                        RawActiveSlot = rawIdx,
                        ActiveRank = mRank,
                        RankLabel = m.Tier == 1 && _snap.DevMasterOff ? "HOLD" : $"#{mRank + 1}",
                        SourceBadge = SourceKindBadge(m.SourceKind),
                        GitBadge = gitBadge,
                        Title = m.DisplayTitle,
                        SubLine = subLine,
                        OverlapBadge = ovrBadge,
                        PinBadge = pinBadge,
                        ConflictRelation = rel,
                        ConflictTag = rel == 1 ? "Shadowed" : rel == 2 ? "Shadows" : "",
                        HasWarning = hasWarn,
                        HasVanillaShd = m.VanillaShdCount > 0 && CX.Alloy.Renderer.On,
                        Has2daConflict = m.TwoDaConflictCount > 0,
                        HasDepIssue = m.DepIssueCount > 0,
                        HasPinWins = m.PinWins > 0,
                        HasPinLosses = m.PinLosses > 0,
                        WarningTip = warnTip,
                    });
                }
                else
                {
                    _inactiveRows.Add(new ModRowVm
                    {
                        Id = m.Id,
                        SteamId = m.SteamId,
                        Uid = m.Uid,
                        Tier = m.Tier,
                        Enabled = false,
                        Mounted = false,
                        Source = m.Source,
                        SourceKind = m.SourceKind,
                        TitleSource = m.TitleSource,
                        RawActiveSlot = -1,
                        ActiveRank = -1,
                        RankLabel = m.Source == 2 ? "ORPH" : "OFF",
                        SourceBadge = SourceKindBadge(m.SourceKind),
                        GitBadge = gitBadge,
                        Title = m.DisplayTitle,
                        SubLine = subLine,
                        OverlapBadge = ovrBadge,
                        PinBadge = pinBadge,
                        HasWarning = hasWarn,
                        HasVanillaShd = m.VanillaShdCount > 0 && CX.Alloy.Renderer.On,
                        Has2daConflict = m.TwoDaConflictCount > 0,
                        HasDepIssue = m.DepIssueCount > 0,
                        HasPinWins = m.PinWins > 0,
                        HasPinLosses = m.PinLosses > 0,
                        WarningTip = warnTip,
                    });
                }
            }

            string tierLbl = _activeTier == 1 ? "Dev" : "Override";
            _inactiveHeader = _unfilteredOrphanCount > 0
                ? $"{tierLbl} Inactive ({_inactiveRows.Count}/{_unfilteredInactiveCount + _unfilteredOrphanCount}, {_unfilteredOrphanCount} orphan)"
                : $"{tierLbl} Inactive ({_inactiveRows.Count})";
            _activeHeader = _activeTier == 1 && _snap.DevMasterOff
                ? "Dev Active (PAUSED — Dev Tier: OFF)"
                : $"{tierLbl} Active ({visibleActiveMods}/{_unfilteredActiveModCount} · top wins)";
            _profileBtnLabel = $"Profile: {_snap.ActiveProfile}";

            InactiveCol.ContentH = _inactiveRows.Count * RowH + 0.4f * Em;
            InactiveCol.Clamp();
            ActiveCol.ContentH = _activeRows.Count * RowH + 0.4f * Em;
            ActiveCol.Clamp();

            for (int i = 0; i < _activeRows.Count; i++)
            {
                ModRowVm row = _activeRows[i];
                row.CanStepUp = ComputeVisualStepSlot(row.Uid, -1) >= 0;
                row.CanStepDn = ComputeVisualStepSlot(row.Uid, 1) >= 0;
            }

            RebuildInspector(modByUid, modRankByUid, secModCounts, secModUids);
        }
        else if (View == ManagerView.AllOverlaps)
        {
            _overlapRows.Clear();
            var modByUid = new Dictionary<string, WorkshopModEntry>(_snap.Mods.Length, StringComparer.Ordinal);
            foreach (WorkshopModEntry m in _snap.Mods)
                if (!string.IsNullOrEmpty(m.Uid)) modByUid[m.Uid] = m;
            RebuildOverlaps(modByUid);
        }
        else if (View == ManagerView.DevHotReload)
        {
            _devLinkRows.Clear();
            _devEventRows.Clear();
            _devWatchBtnLabel = _snap.HotReloadEnabled ? "Watchdog: ON" : "Watchdog: OFF";
            _devWatchCountText = _snap.DevMasterOff
                ? "Development tier paused (Dev Tier: OFF — checkboxes & order preserved)"
                : !CX.Alloy.Renderer.On
                    ? $"Watching {_snap.WatchFileCount} Dev asset file(s) · {_snap.HotEvents.Length} event(s) (Alloy off: .shd/.mtr/.mdl live reload inactive)"
                    : $"Watching {_snap.WatchFileCount} Dev asset file(s) · {_snap.HotEvents.Length} recent event(s)";
            RebuildDevTab();
        }
        else if (View == ManagerView.StatusAndPaths)
        {
            _statusRows.Clear();
            RebuildStatus();
        }
        else if (View == ManagerView.Settings)
        {
            RebuildSettingsTab();
        }
    }

    private void RebuildInspector(
        Dictionary<string, WorkshopModEntry> modByUid,
        Dictionary<string, int> modRankByUid,
        Dictionary<string, int> secModCounts,
        Dictionary<string, List<string>> secModUids)
    {
        if (string.IsNullOrEmpty(_selectedUid) || !modByUid.TryGetValue(_selectedUid, out WorkshopModEntry? m))
        {
            _inspOverlapTruncText = "";
            _inspOverlapNoneText = "No overlapping files in this tier.";
            _inspector = new InspectorVm
            {
                TitleLines = new[] { "No package selected" },
                DescLines = new[] { "Select a package from Inactive or Active to inspect metadata, git branch, dependency status, and file overlaps." },
            };
            InspectorCol.ContentH = 6f * Em;
            InspectorCol.Clamp();
            return;
        }

        float textW = MathF.Max(8f * Em, InspectorCol.W - 2f * Pad - InspectorCol.Width);
        string[] titleLines = WordWrap(Body, m.DisplayTitle, textW);

        if (m.IsSeparator)
        {
            _inspOverlapTruncText = "";
            _inspOverlapNoneText = "No overlapping files in this tier.";
            int sepRawSlot = _activeIndexByUid.TryGetValue(m.Uid, out int srs) ? srs : -1;
            int secCount = secModCounts.TryGetValue(m.Uid, out int scnt) ? scnt : 0;
            List<string>? secList = secModUids.TryGetValue(m.Uid, out List<string>? sl) ? sl : null;
            var secMods = new List<InspectorOverlapVm>(secCount);
            if (secList != null)
            {
                for (int i = 0; i < secList.Count; i++)
                {
                    string muid = secList[i];
                    int mrk = modRankByUid.TryGetValue(muid, out int mri) ? mri : i;
                    secMods.Add(new InspectorOverlapVm
                    {
                        Label = TitleOfUid(modByUid, muid),
                        Detail = $"#{mrk + 1} · {muid}",
                        JumpUid = muid,
                        ModWins = true,
                    });
                }
            }
            string[] sepDesc = WordWrap(
                Small,
                "Separators visually group active packages and persist per profile. Collapse hides section mods until searched; Delete removes only the divider while mods stay active.",
                textW);
            float sy = 0.5f * Em;
            _inspectorTextY0 = sy;
            sy += titleLines.Length * BodyLh + 0.3f * Em;
            _inspBadgesY = sy;
            sy += SmallLh + 0.55f * Em;
            _inspRenameY = sy;
            _inspRenameHintY = sy + 1.85f * Em;
            if (_renaming) sy += 1.85f * Em + SmallLh + 0.35f * Em;
            _inspSepColorY = sy;
            sy += SmallLh + 2.25f * Em;
            _inspDescHeadY = sy;
            sy += SmallLh + 0.35f * Em;
            _inspDescBodyY = sy;
            sy += sepDesc.Length * SmallLh + 0.65f * Em;
            _inspOverlapsHeadY = sy;
            sy += SmallLh + 0.35f * Em;
            _inspectorOverlapsY0 = sy;
            _inspectorOverlapsRowH = 2.35f * Em;
            sy += Math.Max(1, secMods.Count) * _inspectorOverlapsRowH + 0.6f * Em;

            _inspector = new InspectorVm
            {
                Uid = m.Uid,
                Tier = m.Tier,
                Exists = true,
                Enabled = true,
                Mounted = true,
                SourceKind = 10,
                TitleSource = m.TitleSource,
                IsSeparator = true,
                SepCollapsed = m.SepCollapsed,
                SepColor = m.SepColor,
                RawActiveSlot = sepRawSlot,
                RawActiveTotal = _unfilteredActiveCount,
                CanStepUp = ComputeVisualStepSlot(m.Uid, -1) >= 0,
                CanStepDn = ComputeVisualStepSlot(m.Uid, 1) >= 0,
                SectionModCount = secCount,
                SectionModUids = secList != null ? secList.ToArray() : Array.Empty<string>(),
                ActiveRank = -1,
                ActiveTotal = _unfilteredActiveModCount,
                StatusBadge = m.SepCollapsed ? "Collapsed" : "Expanded",
                KindBadge = "SECTION",
                SourceBadge = SepColorNames[m.SepColor % SepColorNames.Length],
                IdLine = m.Uid,
                DisplayTitle = m.DisplayTitle,
                TitleLines = titleLines,
                DescLines = sepDesc,
                Overlaps = secMods.ToArray(),
            };
            InspectorCol.ContentH = sy;
            InspectorCol.Clamp();
            return;
        }

        string statusBadge = m.Source == 2
            ? "Orphan"
            : m.Tier == 1 && m.Enabled && _snap.DevMasterOff
                ? "Dev Paused"
                : m.Enabled
                    ? (modRankByUid.TryGetValue(m.Uid, out int rank) ? $"Active #{rank + 1}" : "Active")
                    : "Inactive";
        string sourceBadge = m.TitleSource switch
        {
            4 => "Manifest Name",
            3 => "Custom Name",
            2 => "Steam Title",
            1 => "Local Hint",
            _ => "Default Name",
        };
        string kindBadge = SourceKindBadge(m.SourceKind);
        bool canCreateMan = m.SteamId == 0 && !m.HasManifest && !m.IsArchive && m.Source != 2 && !string.IsNullOrEmpty(m.InstallPath);

        var meta = new List<(string, string)>(10)
        {
            ("Source", $"{SourceKindLabel(m.SourceKind)} ({(m.Tier == 1 ? "Dev 70M+" : "Override 11M+")})"),
            ("Buckets", string.IsNullOrEmpty(m.SummaryDesc) ? "none" : m.SummaryDesc),
            ("Files", $"{m.OverrideFiles} override / {m.TotalFiles} total"),
            ("Size", FormatSize(m.SizeBytes)),
            ("Overlaps", $"{m.ConflictWins} wins · {m.ConflictLosses} shadowed" + (m.TwoDaConflictCount > 0 ? $" · {m.TwoDaConflictCount} [2DA]" : "")),
        };
        if (m.PinWins > 0 || m.PinLosses > 0)
            meta.Add(("File Pins", $"+{m.PinWins} pinned win(s) · -{m.PinLosses} pinned away"));
        if (!string.IsNullOrEmpty(m.Version)) meta.Add(("Version", m.Version));
        if (!string.IsNullOrEmpty(m.Author)) meta.Add(("Author", m.Author));
        if (!string.IsNullOrEmpty(m.GitBranch)) meta.Add(("Git Branch", m.GitBranch));
        if (m.Requires.Length > 0) meta.Add(("Requires", string.Join(", ", m.Requires)));
        if (m.TimeUpdated > 0) meta.Add(("Updated", FormatUnixDate(m.TimeUpdated)));
        if (m.UppercaseRepaired > 0 || m.NestedRepaired > 0)
            meta.Add(("Repairs", $"{m.UppercaseRepaired} case-fixed · {m.NestedRepaired} nested-fixed"));
        if (!string.IsNullOrEmpty(m.Tags))
            meta.Add(("Tags", m.Tags));

        var depLines = new List<string>();
        foreach (WorkshopDepIssue di in _snap.DepIssues)
        {
            if (di.ModUid == m.Uid || di.Target == m.Uid)
                AddWrapped(depLines, Small, $"[DEP] {di.Message}", textW - Em);
        }

        var warns = new List<string>();
        if (m.Source == 2)
            AddWrapped(warns, Small, "Orphan folder: present on disk without an appworkshop_704450.acf entry (left unmounted).", textW - Em);
        if (m.TwoDaConflictCount > 0)
            AddWrapped(warns, Small, $"{m.TwoDaConflictCount} .2da conflict(s): 2DA files are NOT auto-merged; higher priority package wins the whole file.", textW - Em);
        if (m.VanillaShdCount > 0 && CX.Alloy.Renderer.On)
            AddWrapped(warns, Small, $"{m.VanillaShdCount} vanilla .shd file(s): ignored in Override/Workshop because Alloy owns its shaders (use Dev tier for CX shaders).", textW - Em);
        if (m.MisplacedRootFiles > 0)
            AddWrapped(warns, Small, $"{m.MisplacedRootFiles} NWN file(s) sit directly in the Steam root instead of override/ or another subfolder.", textW - Em);
        if (m.OversizedResRefCount > 0)
            AddWrapped(warns, Small, $"{m.OversizedResRefCount} override file(s) exceed NWN's 16-character ResRef limit.", textW - Em);
        if (m.Enabled && m.TotalFiles == 0 && m.MisplacedRootFiles == 0)
            AddWrapped(warns, Small, "No mountable NWN resource files were found in this package.", textW - Em);

        string descRaw = string.IsNullOrWhiteSpace(m.Description)
            ? (m.SteamId > 0
                ? (_lastFetchInFlight ? "Fetching Steam Workshop description..." : "No description cached. Press 'Fetch Steam Info' or add a cx-mod.toml.")
                : "No cx-mod.toml or description.txt found. Use 'Create cx-mod.toml' above to add version, tags, and load-order rules.")
            : m.Description;
        string[] descLines = WordWrap(Small, descRaw, textW);

        var overlaps = new List<InspectorOverlapVm>();
        foreach (WorkshopConflictEntry c in _snap.Conflicts)
        {
            bool isWinner = !c.WinnerIsLocal && c.WinnerUid == m.Uid;
            bool isShadowed = false;
            foreach (string suid in c.ShadowedUids)
                if (suid == m.Uid) { isShadowed = true; break; }
            if (!isWinner && !isShadowed) continue;

            string localRoot = LocalRootLabel(c.Tier, c.BucketLabel);
            string winText = ResolveSlotTitle(modByUid, c.WinnerIsLocal, c.WinnerUid, localRoot);
            string natText = ResolveSlotTitle(modByUid, c.NaturalWinnerIsLocal, c.NaturalWinnerUid, localRoot);
            string pinText = ResolvePinTargetTitle(modByUid, c.PinnedTarget, localRoot);
            string pickerText = !c.IsPinned ? "Auto" : c.PinStale ? $"Stale: {pinText}" : winText;
            bool natMatchesWin = c.NaturalWinnerIsLocal == c.WinnerIsLocal && c.NaturalWinnerUid == c.WinnerUid;

            if (isWinner)
            {
                string firstUid = c.ShadowedUids.Length > 0 ? c.ShadowedUids[0] : "";
                ulong firstId = c.ShadowedIds.Length > 0 ? c.ShadowedIds[0] : 0;
                bool alsoLocal = c.LocalParticipates && !c.WinnerIsLocal;
                string loserText = c.ShadowedUids.Length switch
                {
                    0 => alsoLocal ? localRoot : "",
                    1 => alsoLocal ? $"{TitleOfUid(modByUid, firstUid)}, {localRoot}" : TitleOfUid(modByUid, firstUid),
                    _ => $"{TitleOfUid(modByUid, firstUid)} (+{c.ShadowedUids.Length - 1 + (alsoLocal ? 1 : 0)})",
                };
                string overPart = string.IsNullOrEmpty(loserText) ? "" : $" over {loserText}";
                string detail = !c.IsPinned
                    ? $"Wins{overPart}"
                    : c.PinStale
                        ? $"Pin stale ({pinText} off) · Natural win{overPart}"
                        : natMatchesWin
                            ? $"Pinned win (matches order){overPart}"
                            : $"PINNED win (load order: {natText}){overPart}";
                overlaps.Add(new InspectorOverlapVm
                {
                    Tier = c.Tier,
                    BucketLabel = c.BucketLabel,
                    Filename = c.Filename,
                    Label = (c.Is2da ? "[2DA] " : "") + $"[{c.BucketLabel}] {c.Filename}",
                    Detail = detail,
                    PickerText = pickerText,
                    JumpModId = firstId,
                    JumpUid = firstUid,
                    WinnerUid = c.WinnerUid,
                    WinnerIsLocal = c.WinnerIsLocal,
                    PinnedTarget = c.PinnedTarget,
                    ModWins = true,
                    IsLocal = string.IsNullOrEmpty(firstUid),
                    Is2da = c.Is2da,
                    IsPinned = c.IsPinned,
                    PinStale = c.PinStale,
                    LocalParticipates = c.LocalParticipates,
                    CandidateUids = c.CandidateUids,
                });
            }
            else
            {
                string detail = !c.IsPinned
                    ? $"Shadowed by {winText}"
                    : c.PinStale
                        ? $"Shadowed by {winText} (pin stale: {pinText})"
                        : $"Pinned to {winText} (load order: {natText})";
                overlaps.Add(new InspectorOverlapVm
                {
                    Tier = c.Tier,
                    BucketLabel = c.BucketLabel,
                    Filename = c.Filename,
                    Label = (c.Is2da ? "[2DA] " : "") + $"[{c.BucketLabel}] {c.Filename}",
                    Detail = detail,
                    PickerText = pickerText,
                    JumpModId = c.WinnerIsLocal ? 0 : c.WinnerId,
                    JumpUid = c.WinnerIsLocal ? "" : c.WinnerUid,
                    WinnerUid = c.WinnerUid,
                    WinnerIsLocal = c.WinnerIsLocal,
                    PinnedTarget = c.PinnedTarget,
                    ModWins = false,
                    IsLocal = c.WinnerIsLocal,
                    Is2da = c.Is2da,
                    IsPinned = c.IsPinned,
                    PinStale = c.PinStale,
                    LocalParticipates = c.LocalParticipates,
                    CandidateUids = c.CandidateUids,
                });
            }
        }

        float y = 0.5f * Em;
        _inspectorTextY0 = y;
        y += titleLines.Length * BodyLh + 0.3f * Em;
        _inspBadgesY = y;
        y += SmallLh + 0.55f * Em;
        _inspRenameY = y;
        _inspRenameHintY = y + 1.85f * Em;
        if (_renaming) y += 1.85f * Em + SmallLh + 0.35f * Em;
        _inspMetaY = y;
        y += meta.Count * (SmallLh + 0.32f * Em) + 0.35f * Em;
        _inspDepY = y;
        _inspDepH = depLines.Count > 0 ? depLines.Count * SmallLh + 0.7f * Em : 0f;
        if (depLines.Count > 0) y += _inspDepH + 0.45f * Em;
        _inspWarnY = y;
        _inspWarnH = warns.Count > 0 ? warns.Count * SmallLh + 0.7f * Em : 0f;
        if (warns.Count > 0) y += _inspWarnH + 0.55f * Em;
        _inspDescHeadY = y;
        y += SmallLh + 0.35f * Em;
        _inspDescBodyY = y;
        y += descLines.Length * SmallLh + 0.65f * Em;
        _inspOverlapsHeadY = y;
        y += SmallLh + 0.35f * Em;
        _inspOverlapTruncText = _snap.TotalConflicts > _snap.Conflicts.Length
            ? $"Showing first {_snap.Conflicts.Length} of {_snap.TotalConflicts} conflicts (list truncated)"
            : "";
        _inspOverlapNoneText = !string.IsNullOrEmpty(_inspOverlapTruncText)
            ? $"No overlaps for this mod within the first {_snap.Conflicts.Length} conflicts."
            : "No overlapping files in this tier.";
        if (!string.IsNullOrEmpty(_inspOverlapTruncText))
            y += SmallLh + 0.25f * Em;
        _inspectorOverlapsY0 = y;
        _inspectorOverlapsRowH = 2.35f * Em;
        y += Math.Max(1, overlaps.Count) * _inspectorOverlapsRowH + 0.6f * Em;

        _inspector = new InspectorVm
        {
            ModId = m.Id,
            SteamId = m.SteamId,
            Uid = m.Uid,
            Tier = m.Tier,
            Exists = true,
            Enabled = m.Enabled,
            Mounted = m.Mounted,
            Source = m.Source,
            SourceKind = m.SourceKind,
            TitleSource = m.TitleSource,
            HasManifest = m.HasManifest,
            IsArchive = m.IsArchive,
            CanCreateManifest = canCreateMan,
            ActiveRank = modRankByUid.TryGetValue(m.Uid, out int rk) ? rk : -1,
            ActiveTotal = _unfilteredActiveModCount,
            RawActiveSlot = _activeIndexByUid.TryGetValue(m.Uid, out int rrk) ? rrk : -1,
            RawActiveTotal = _unfilteredActiveCount,
            CanStepUp = ComputeVisualStepSlot(m.Uid, -1) >= 0,
            CanStepDn = ComputeVisualStepSlot(m.Uid, 1) >= 0,
            StatusBadge = statusBadge,
            SourceBadge = sourceBadge,
            KindBadge = kindBadge,
            GitBranch = m.GitBranch,
            IdLine = m.Uid,
            DisplayTitle = m.DisplayTitle,
            TitleLines = titleLines,
            MetaRows = meta.ToArray(),
            DepIssueLines = depLines.ToArray(),
            WarningLines = warns.ToArray(),
            DescLines = descLines,
            Overlaps = overlaps.ToArray(),
            UrlText = m.SteamId > 0 ? $"https://steamcommunity.com/sharedfiles/filedetails/?id={m.SteamId}" : "",
            PathText = m.InstallPath,
        };

        InspectorCol.ContentH = y;
        InspectorCol.Clamp();
    }

    private void RebuildOverlaps(Dictionary<string, WorkshopModEntry> modByUid)
    {
        foreach (WorkshopConflictEntry c in _snap.Conflicts)
            if (c.IsPinned) AddConflictOverlapRow(c, modByUid);

        foreach (WorkshopUnmatchedPinEntry u in _snap.UnmatchedPins)
            AddUnmatchedOverlapRow(u, modByUid);

        if (_overlapFilter != 4)
        {
            foreach (WorkshopConflictEntry c in _snap.Conflicts)
                if (!c.IsPinned) AddConflictOverlapRow(c, modByUid);
        }

        if (View == ManagerView.AllOverlaps)
        {
            FullCol.ContentH = OverlapListY0Offset() + Math.Max(1, _overlapRows.Count) * OverlapRowH + 1.0f * Em;
            FullCol.Clamp();
        }
    }

    private float OverlapListY0Offset()
        => 0.3f * Em
        + (!string.IsNullOrEmpty(_pinBannerText) ? OverlapBannerH : 0f)
        + (!string.IsNullOrEmpty(_twoDaNoticeText) ? OverlapBannerH : 0f)
        + (!string.IsNullOrEmpty(_conflictTruncBannerText) ? OverlapBannerH : 0f);

    private bool MatchesOverlapTierFilter(byte tier, bool is2da)
    {
        if (_overlapFilter == 1 && tier != 0) return false;
        if (_overlapFilter == 2 && tier != 1) return false;
        if (_overlapFilter == 3 && !is2da) return false;
        return true;
    }

    private void AddConflictOverlapRow(WorkshopConflictEntry c, Dictionary<string, WorkshopModEntry> modByUid)
    {
        if (!MatchesOverlapTierFilter(c.Tier, c.Is2da)) return;
        if (_overlapFilter == 4 && !c.IsPinned) return;

        string localRoot = LocalRootLabel(c.Tier, c.BucketLabel);
        string winner = ResolveSlotTitle(modByUid, c.WinnerIsLocal, c.WinnerUid, localRoot);
        string natWinner = ResolveSlotTitle(modByUid, c.NaturalWinnerIsLocal, c.NaturalWinnerUid, localRoot);
        string pinTitle = ResolvePinTargetTitle(modByUid, c.PinnedTarget, localRoot);
        var losers = new string[c.ShadowedUids.Length];
        for (int i = 0; i < c.ShadowedUids.Length; i++)
            losers[i] = TitleOfUid(modByUid, c.ShadowedUids[i]);
        string shadowedMods = string.Join(", ", losers);
        string shadowedText = c.LocalParticipates && !c.WinnerIsLocal
            ? (losers.Length > 0 ? $"{shadowedMods}, {localRoot}" : localRoot)
            : shadowedMods;
        string beatsClause = string.IsNullOrEmpty(shadowedText) ? "" : $" · Beats: {shadowedText}";
        string tierTag = c.Tier == 1 ? "[DEV]" : "[OVR]";
        string title = (c.Is2da ? "[2DA] " : "") + $"{tierTag} [{c.BucketLabel}] {c.Filename}";
        string detail = !c.IsPinned
            ? $"Winner: {winner} (load order){beatsClause}"
            : c.PinStale
                ? $"Pin stale: '{pinTitle}' off -> Load order: {winner}{beatsClause}"
                : c.WinnerIsLocal == c.NaturalWinnerIsLocal && c.WinnerUid == c.NaturalWinnerUid
                    ? $"Pinned: {winner} (matches load order){beatsClause}"
                    : $"Pinned: {winner} (overrides {natWinner}){beatsClause}";
        if (!string.IsNullOrEmpty(_overlapSearch)
            && !title.Contains(_overlapSearch, StringComparison.OrdinalIgnoreCase)
            && !detail.Contains(_overlapSearch, StringComparison.OrdinalIgnoreCase))
            return;

        string pill = c.IsPinned ? (c.PinStale ? "STALE PIN" : "PINNED") : (c.Is2da ? "2DA" : "");
        string pickerText = !c.IsPinned ? "Auto (load order)" : c.PinStale ? $"Stale: {pinTitle}" : winner;

        _overlapRows.Add(new OverlapRowVm
        {
            Tier = c.Tier,
            BucketLabel = c.BucketLabel,
            Filename = c.Filename,
            Is2da = c.Is2da,
            IsPinned = c.IsPinned,
            PinStale = c.PinStale,
            LocalParticipates = c.LocalParticipates,
            NaturalWinnerIsLocal = c.NaturalWinnerIsLocal,
            TierBadge = tierTag,
            StatusPill = pill,
            Title = title,
            Detail = detail,
            PickerText = pickerText,
            WinnerId = c.WinnerId,
            WinnerUid = c.WinnerUid,
            WinnerIsLocal = c.WinnerIsLocal,
            NaturalWinnerUid = c.NaturalWinnerUid,
            PinnedTarget = c.PinnedTarget,
            CandidateUids = c.CandidateUids,
        });
    }

    private void AddUnmatchedOverlapRow(WorkshopUnmatchedPinEntry u, Dictionary<string, WorkshopModEntry> modByUid)
    {
        bool is2da = u.Filename.EndsWith(".2da", StringComparison.OrdinalIgnoreCase);
        if (!MatchesOverlapTierFilter(u.Tier, is2da)) return;

        string localRoot = LocalRootLabel(u.Tier, u.BucketLabel);
        string pinTitle = ResolvePinTargetTitle(modByUid, u.PinnedTarget, localRoot);
        string tierTag = u.Tier == 1 ? "[DEV]" : "[OVR]";
        string title = (is2da ? "[2DA] " : "") + $"{tierTag} [{u.BucketLabel}] {u.Filename}";
        string detail = u.TargetActive
            ? $"Pin idle: only '{pinTitle}' supplies this file (no overlap)"
            : $"Pin stale: '{pinTitle}' is disabled or missing (no overlap)";
        if (!string.IsNullOrEmpty(_overlapSearch)
            && !title.Contains(_overlapSearch, StringComparison.OrdinalIgnoreCase)
            && !detail.Contains(_overlapSearch, StringComparison.OrdinalIgnoreCase))
            return;

        string pill = u.TargetActive ? "PIN IDLE" : "STALE PIN";
        _overlapRows.Add(new OverlapRowVm
        {
            Tier = u.Tier,
            BucketLabel = u.BucketLabel,
            Filename = u.Filename,
            Is2da = is2da,
            IsPinned = true,
            PinStale = !u.TargetActive,
            IsUnmatchedPin = true,
            UnmatchedTargetActive = u.TargetActive,
            LocalParticipates = u.TargetActive && string.Equals(u.PinnedTarget, WorkshopConflictEntry.LocalPinTarget, StringComparison.Ordinal),
            TierBadge = tierTag,
            StatusPill = pill,
            Title = title,
            Detail = detail,
            PickerText = $"Pin: {pinTitle}",
            PinnedTarget = u.PinnedTarget,
            CandidateUids = u.TargetActive && !string.Equals(u.PinnedTarget, WorkshopConflictEntry.LocalPinTarget, StringComparison.Ordinal)
                ? new[] { u.PinnedTarget }
                : Array.Empty<string>(),
        });
    }

    private static string LocalRootLabel(byte tier, string bucketLabel)
        => tier == 1 ? "development/" : (string.IsNullOrEmpty(bucketLabel) ? "override/" : bucketLabel + "/");

    private static string ResolveSlotTitle(Dictionary<string, WorkshopModEntry> map, bool isLocal, string uid, string localRoot)
        => isLocal ? localRoot : TitleOfUid(map, uid);

    private static string ResolvePinTargetTitle(Dictionary<string, WorkshopModEntry> map, string target, string localRoot)
        => string.Equals(target, WorkshopConflictEntry.LocalPinTarget, StringComparison.Ordinal) ? localRoot : TitleOfUid(map, target);

    private void RebuildDevTab()
    {
        foreach (WorkshopLinkEntry l in _snap.Links)
        {
            _devLinkRows.Add(new DevLinkVm
            {
                Tier = l.Tier,
                TierLabel = l.Tier == 1 ? "DEV" : "OVR",
                Uid = l.Uid,
                Title = $"{l.Slug} ({l.Uid})",
                Path = l.Path,
            });
        }
        foreach (WorkshopHotEvent ev in _snap.HotEvents)
        {
            ulong sec = ev.TimestampMs / 1000UL;
            _devEventRows.Add(new DevEventVm
            {
                Header = $"[{ev.Action.ToUpperInvariant()}] {ev.FileLabel}  ·  {ev.PackageName}",
                Detail = $"+{sec}s uptime  ·  ResMan & Alloy caches flushed",
                Action = ev.Action,
            });
        }
        if (View == ManagerView.DevHotReload)
        {
            int sections = 2;
            int rows = Math.Max(1, _devLinkRows.Count) + Math.Max(1, _devEventRows.Count) + sections;
            FullCol.ContentH = rows * (2.6f * Em) + 1.0f * Em;
            FullCol.Clamp();
        }
    }

    private void RebuildStatus()
    {
        string stateTitle = !_snap.EnabledBoot
            ? "Mod Manager off (running stock engine path)"
            : _snap.BootScanned
                ? "Mod & Asset Manager active (multi-source search path mounted)"
                : "Mod & Asset Manager active (waiting for search-path mount)";
        _statusRows.Add(new StatusRowVm { IsSection = true, Title = "STATUS & ENGINE CONFIGURATION" });
        _statusRows.Add(new StatusRowVm
        {
            Title = stateTitle,
            Detail = $"Profile: {_snap.ActiveProfile} · Override {_snap.MountedOverrideMods} ({_snap.MountedOverrideFiles} files) · Dev {_snap.MountedDevMods} ({_snap.MountedDevFiles} files)"
                + (_snap.PendingApply ? " · Pending Override refresh" : "")
                + (_snap.DevMasterOff ? " · DEV TIER OFF" : ""),
        });
        _statusRows.Add(new StatusRowVm
        {
            Title = (_snap.PriorityMode == 1 ? "Override: Above override/" : "Override: Below override/")
                + "  |  " + (_snap.DevPriorityMode == 1 ? "Dev: Above development/" : "Dev: Below development/"),
            Detail = $"Scan subfolders: {(_snap.Recursive ? "on" : "off")} · Watchdog: {(_snap.HotReloadEnabled ? "on" : "off")} ({_snap.WatchFileCount} files) · Scan: {_snap.ScanMs} ms",
        });
        if (!string.IsNullOrEmpty(_lastFetchText))
            _statusRows.Add(new StatusRowVm { Title = "Steam metadata", Detail = _lastFetchText });
        if (!string.IsNullOrEmpty(_snap.LastError))
            _statusRows.Add(new StatusRowVm { IsWarn = true, Title = "Startup issue", Detail = _snap.LastError });

        _statusRows.Add(new StatusRowVm { IsSection = true, Title = "DISCOVERED ROOTS & LINKED FOLDERS (CLICK TO COPY)" });
        if (_snap.Roots.Length == 0 && _snap.Links.Length == 0)
        {
            _statusRows.Add(new StatusRowVm
            {
                Title = "None discovered",
                Detail = "Place mods in override/, mods/, userpatch.ini, development/, Steam Workshop, or add links in Dev & Hot-Reload.",
            });
        }
        else
        {
            foreach (string r in _snap.Roots)
                _statusRows.Add(new StatusRowVm { Title = r, Detail = "Discovered root (click to copy)", CopyPayload = r, CopyKey = "status:" + r });
            foreach (WorkshopLinkEntry l in _snap.Links)
                _statusRows.Add(new StatusRowVm { Title = l.Path, Detail = $"Linked {(l.Tier == 1 ? "Dev" : "Override")} ({l.Uid}) — click to copy", CopyPayload = l.Path, CopyKey = "status:" + l.Uid });
        }

        if (_snap.DepIssues.Length > 0)
        {
            _statusRows.Add(new StatusRowVm { IsSection = true, Title = $"DEPENDENCY DIAGNOSTICS ({_snap.DepIssues.Length})" });
            foreach (WorkshopDepIssue di in _snap.DepIssues)
                _statusRows.Add(new StatusRowVm { IsWarn = true, Title = di.Message, Detail = $"{di.ModUid} -> {di.Target}" });
        }

        if (_snap.Warnings.Length > 0)
        {
            _statusRows.Add(new StatusRowVm { IsSection = true, Title = $"WARNINGS ({_snap.Warnings.Length})" });
            foreach (string w in _snap.Warnings)
                _statusRows.Add(new StatusRowVm { IsWarn = true, Title = w });
        }

        if (View == ManagerView.StatusAndPaths)
        {
            FullCol.ContentH = _statusRows.Count * (2.6f * Em) + 1.0f * Em;
            FullCol.Clamp();
        }
    }

    private static bool MatchesSourceFilter(WorkshopModEntry m, byte filter) => filter switch
    {
        1 => m.SourceKind <= 2,
        2 => m.SourceKind == 3,
        3 => m.SourceKind == 4,
        4 => m.SourceKind == 6,
        5 => m.SourceKind == 5 || m.SourceKind == 7 || m.SourceKind == 11 || m.IsArchive,
        6 => m.SourceKind == 8 || m.SourceKind == 9,
        _ => true,
    };

    private static bool MatchesSearch(WorkshopModEntry m, string q)
    {
        if (string.IsNullOrEmpty(q)) return true;
        return m.DisplayTitle.Contains(q, StringComparison.OrdinalIgnoreCase)
            || m.Uid.Contains(q, StringComparison.OrdinalIgnoreCase)
            || m.SummaryDesc.Contains(q, StringComparison.OrdinalIgnoreCase)
            || m.Tags.Contains(q, StringComparison.OrdinalIgnoreCase)
            || m.GitBranch.Contains(q, StringComparison.OrdinalIgnoreCase)
            || (m.SteamId > 0 && m.SteamId.ToString(CultureInfo.InvariantCulture).Contains(q, StringComparison.Ordinal));
    }

    private static string SourceKindBadge(byte kind) => kind switch
    {
        0 or 1 or 2 => "WS",
        3 => "OVR",
        4 => "MOD",
        5 or 7 => "HAK",
        6 => "DEV",
        8 or 9 => "LNK",
        10 => "SEP",
        11 => "PATCH",
        _ => "MOD",
    };

    private static string SourceKindLabel(byte kind) => kind switch
    {
        0 => "Steam Workshop",
        1 => "Workshop (dir)",
        2 => "Workshop Orphan",
        3 => "override/ folder",
        4 => "mods/ folder",
        5 => "mods/ archive",
        6 => "development/ folder",
        7 => "development/ archive",
        8 => "Linked Override",
        9 => "Linked Dev",
        10 => "Section Separator",
        11 => "userpatch.ini",
        _ => "Local Package",
    };

    private static string BuildModSubLine(WorkshopModEntry m)
    {
        string ovr = m.OverrideFiles > 0 ? $"{m.OverrideFiles} ovr" : $"{m.TotalFiles} files";
        return string.IsNullOrEmpty(m.SummaryDesc)
            ? $"{m.Uid} · {ovr} · {FormatSize(m.SizeBytes)}"
            : $"{m.SummaryDesc} · {ovr} · {FormatSize(m.SizeBytes)}";
    }

    private static string BuildWarningTip(WorkshopModEntry m)
    {
        var sb = new StringBuilder();
        if (m.Source == 2) sb.Append("Orphan folder (missing ACF manifest).");
        if (m.DepIssueCount > 0)
        {
            if (sb.Length > 0) sb.Append(' ');
            sb.Append($"{m.DepIssueCount} dependency/order issue(s).");
        }
        if (m.TwoDaConflictCount > 0)
        {
            if (sb.Length > 0) sb.Append(' ');
            sb.Append($"{m.TwoDaConflictCount} .2da overlap(s).");
        }
        if (m.VanillaShdCount > 0 && CX.Alloy.Renderer.On)
        {
            if (sb.Length > 0) sb.Append(' ');
            sb.Append($"{m.VanillaShdCount} vanilla .shd shader(s) skipped under Alloy.");
        }
        if (m.MisplacedRootFiles > 0)
        {
            if (sb.Length > 0) sb.Append(' ');
            sb.Append($"{m.MisplacedRootFiles} misplaced NWN file(s) in root.");
        }
        if (m.OversizedResRefCount > 0)
        {
            if (sb.Length > 0) sb.Append(' ');
            sb.Append($"{m.OversizedResRefCount} override ResRef >16 chars.");
        }
        return sb.ToString();
    }

    private static string TitleOfUid(Dictionary<string, WorkshopModEntry> map, string uid)
        => !string.IsNullOrEmpty(uid) && map.TryGetValue(uid, out WorkshopModEntry? m) ? m.DisplayTitle : (string.IsNullOrEmpty(uid) ? "local" : uid);

    private static string FormatUnixDate(ulong sec)
    {
        if (sec == 0 || sec > 253_402_300_799UL) return "-";
        return DateTimeOffset.FromUnixTimeSeconds((long)sec).UtcDateTime.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture);
    }

    private static string FormatSize(ulong bytes)
    {
        if (bytes >= 1024UL * 1024UL * 1024UL)
            return (bytes / (1024.0 * 1024.0 * 1024.0)).ToString("0.00", CultureInfo.InvariantCulture) + " GiB";
        if (bytes >= 1024UL * 1024UL)
            return (bytes / (1024.0 * 1024.0)).ToString("0.0", CultureInfo.InvariantCulture) + " MiB";
        if (bytes >= 1024UL)
            return (bytes / 1024.0).ToString("0.0", CultureInfo.InvariantCulture) + " KiB";
        return bytes.ToString(CultureInfo.InvariantCulture) + " B";
    }

    private static void AddWrapped(List<string> dst, GlyphAtlas? face, string text, float maxW)
    {
        foreach (string l in WordWrap(face, text, maxW)) dst.Add(l);
    }

    internal static string[] WordWrap(GlyphAtlas? face, string text, float maxW)
    {
        if (string.IsNullOrEmpty(text)) return Array.Empty<string>();
        if (maxW <= 0f || face == null) return new[] { text };
        var lines = new List<string>();
        float space = face.SpaceAdvance > 0f ? face.SpaceAdvance : 5f;
        string normalized = text.Replace("\r\n", "\n");
        string[] paras = normalized.Split('\n');
        var sb = new StringBuilder();
        foreach (string para in paras)
        {
            string p = para.Trim();
            if (p.Length == 0)
            {
                if (lines.Count > 0 && lines[^1].Length > 0) lines.Add("");
                continue;
            }
            string[] words = p.Split(' ', StringSplitOptions.RemoveEmptyEntries);
            sb.Clear();
            float lineW = 0f;
            for (int i = 0; i < words.Length; i++)
            {
                string w = words[i];
                float ww = UiText.Measure(face, w);
                if (sb.Length > 0 && lineW + space + ww > maxW)
                {
                    lines.Add(sb.ToString());
                    sb.Clear();
                    lineW = 0f;
                }
                if (sb.Length > 0) { sb.Append(' '); lineW += space; }
                if (ww > maxW && sb.Length == 0)
                {
                    int start = 0;
                    while (start < w.Length)
                    {
                        int len = 1;
                        while (start + len <= w.Length && UiText.Measure(face, w.Substring(start, len)) <= maxW) len++;
                        int take = Math.Max(1, len - 1);
                        if (start + take < w.Length && char.IsHighSurrogate(w[start + take - 1]) && char.IsLowSurrogate(w[start + take]))
                            take = take > 1 ? take - 1 : Math.Min(2, w.Length - start);
                        lines.Add(w.Substring(start, take));
                        start += take;
                    }
                    continue;
                }
                sb.Append(w);
                lineW += ww;
            }
            if (sb.Length > 0) lines.Add(sb.ToString());
        }
        return lines.Count > 0 ? lines.ToArray() : new[] { text };
    }
}
