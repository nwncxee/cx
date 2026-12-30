using System.Collections.Generic;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Chat.Core;

/// <summary>
/// A movable/resizable chat window: rectangle, tabs, and the pointer drag/resize state machine (all
/// pure -- pixels in, rect out, no native refs, so it self-checks off-device). v1 runs exactly one;
/// every draw/input path takes a <see cref="ChatWindow"/> so multi-window later is a list + a loop.
/// Coordinates are screen pixels, y-down (matching the render ortho and SDL mouse coords).
/// </summary>
public sealed partial class ChatWindow
{
    public float X, Y, W, H;
    /// <summary>User-selected anchor mode (<see cref="UiAnchorMode.Auto"/> by default).</summary>
    public UiAnchorMode AnchorMode = UiAnchorMode.Auto;
    /// <summary>Resolved concrete 9-point anchor (<c>0..8</c>), or <see cref="RustHost.UiAnchorNone"/> before first capture.</summary>
    public byte ResolvedAnchor = RustHost.UiAnchorNone;
    /// <summary>Signed pixel offset from <see cref="ResolvedAnchor"/>'s reference point on each axis.</summary>
    public float AnchorOffX, AnchorOffY;
    /// <summary>Canonical player-chosen width and height preserved across temporary viewport clamps.</summary>
    public float SavedW, SavedH;

    /// <summary>Where the first chat window opens before the player moves it, in screen pixels (the HUD panels'
    /// default spots step clear of this rect).</summary>
    internal const float DefaultX = 60f, DefaultY = 40f, DefaultW = 520f, DefaultH = 300f;

    /// <summary>This window's tabs, swapped atomically so the ingest thread (which reads <see cref="Active"/>
    /// and iterates <see cref="Tabs"/> during <c>Rebuild</c>) always sees a consistent snapshot even while the
    /// input thread adds/removes tabs. The &gt;=1-tab invariant is enforced by the mutation methods.</summary>
    public IReadOnlyList<Tab> Tabs => _tabs;
    private volatile Tab[] _tabs;
    public volatile int ActiveTab;

    /// <summary>Current send channel (the dropdown selection), the active tab's: every write also lands
    /// on <see cref="Tab.SendChannel"/>, so a tab keeps its channel while another is active and
    /// <see cref="SelectTab"/> gives it back. Dropdown and slash commands both write this; the shell resets every
    /// tab to <see cref="Channel.Talk"/> on relog.</summary>
    public Channel SendChannel
    {
        get => _send;
        set { _send = value; Active.SendChannel = value; }
    }
    private Channel _send = Channel.Talk;

    /// <summary>True while the channel dropdown list is expanded (over the body). Set by hit-testing.</summary>
    public bool ChannelListOpen;

    /// <summary>Render options the settings window edits, as (toggle bit, label). Data-driven: a new option is
    /// one entry -- the window grows to fit. <see cref="ChatToggle.MessageBody"/> is deliberately excluded -- a
    /// checkbox that blanks all chat is a trap.</summary>
    public static readonly (uint Bit, string Label)[] Options =
        { (ChatToggle.Timestamp, "Timestamps"), (ChatToggle.Portrait, "Portraits") };

    // ---- per-window settings: each window can look different (unobtrusive combat log vs prominent chat) ----

    /// <summary>Per-window animation master toggle. When false, lines never fade and slides snap.</summary>
    public bool AnimEnabled = true;
    /// <summary>Per-window hold/fade/ease durations.</summary>
    public float HoldSec = 60f, FadeSec = 6f, TauMs = 70f;
    /// <summary>Per-window fade-clock reset: scrolling this window makes its faded messages reappear.</summary>
    public System.DateTime LastScroll = System.DateTime.MinValue;
    /// <summary>Per-window text outline level (dark halo behind body glyphs for readability): a
    /// <c>TextStyle.OutlineLevels</c> value, 0 off, 1 thin, 2 thick.</summary>
    public int Outline;
    /// <summary>Per-window text size in design px; 0 = follow <c>ui.font</c>.</summary>
    public int FontPx;
    /// <summary>Per-window typeface, a <c>FontRegistry</c> name; "" = follow <c>ui.typeface</c>.</summary>
    public string Typeface = "";
    /// <summary>The window's Default weight (0 follows the UI, else 100 to 900) and Default style (0 follows the UI).</summary>
    public int Weight, Style;
    /// <summary>Per-window timestamp presentation.</summary>
    public TsFormat TimeFormat = TsFormat.HourMin;
    public TsSource TimeSource = TsSource.Local;
    /// <summary>Per-window message body text alignment.</summary>
    public TextAlign Align = TextAlign.Left;
    /// <summary>Per-window background fill shape.</summary>
    public BgMode BgMode = BgMode.Solid;
    /// <summary>Default per-window background opacity (0..1): rounds to <c>WindowRenderer.BgA</c> (0xbd ≈ 74%).</summary>
    public const float DefaultBgOpacity = 0.74f;
    /// <summary>Per-window chrome scale limits and default (multiplies <see cref="Metrics.Scale"/>).</summary>
    public const float MinScale = 0.5f, MaxScale = 2f, DefaultScale = 1f;
    /// <summary>Per-window chrome scale multiplier (0.5..2.0, default 1.0): scales this window's tabs, header,
    /// scrollbar, padding, and input bar independently of other chat windows.</summary>
    public float Scale = DefaultScale;
    /// <summary>Live chrome scale for this window: <see cref="Metrics.Scale"/> multiplied by its clamped <see cref="Scale"/>.</summary>
    public float ChromeScale => Metrics.Scale * ClampedScale;
    private float ClampedScale => float.IsFinite(Scale) ? System.Math.Clamp(Scale, MinScale, MaxScale) : DefaultScale;
    /// <summary>Per-window background opacity in [0,1]: 0 hides the background and frame, 1 draws solid (opaque).</summary>
    public float BgOpacity = DefaultBgOpacity;
    /// <summary>Gradient direction in degrees: 0 runs left to right, 90 top to bottom (Radial ignores it).</summary>
    public float BgAngle = 90f;
    /// <summary>Gradient stops in [0,1]: Background holds until <see cref="BgStart"/>, Background 2 from
    /// <see cref="BgEnd"/>; End at or before Start is a hard edge.</summary>
    public float BgStart = 0f, BgEnd = 1f;
    /// <summary>Hide the tab bar when the pointer is not over the window.</summary>
    public bool AutoHideHeader = true;
    /// <summary>Hide the frame (outline + shadow) the same way the header hides.</summary>
    public bool AutoHideFrame;
    /// <summary>Tab under the pointer (-1 none) and when it became so; the tab it left and when. Set by the
    /// shell's motion path, read by Build for the hover plates the draw eases in/out.</summary>
    public int HoveredTab = -1, LeftTab = -1;
    public System.DateTime HoverSince, LeftSince;
    /// <summary>When true, the window cannot be moved, resized by its corner grip, or have its tabs dragged. The grab bar
    /// (<see cref="StretchesFromTop"/>) still stretches it.</summary>
    public bool Locked;
    /// <summary>When true, incoming Tell auto-opens route here instead of the focused window.</summary>
    public bool TellsHere;
    /// <summary>The pointer goes through this window to the game, and hovering it reveals nothing. Never on Main.</summary>
    public bool ClickThrough;
    /// <summary>The window draws over NUI windows and takes the clicks where they overlap.</summary>
    public bool AboveNui;

    /// <summary>Pass-1 wrap cache: block heights + content height, keyed on (width, content, settings).
    /// Volatile swap so concurrent builds see a consistent snapshot.</summary>
    internal volatile LayoutCache? WrapCache;

    /// <summary>Per-window dirty flag. When false, <see cref="ChatService.Rebuild"/>
    /// reuses the last-built frame for this window. Cleared before building, so a concurrent ingest-set survives.
    /// The focused window is always built regardless.</summary>
    public volatile bool Dirty = true;

    /// <summary>Clickable portrait rects, written by Build each rebuild. Input-thread hit-testing reads these
    /// to route portrait clicks to the tell flow. Empty when portraits are off or suppressed.</summary>
    // ponytail: stale line PlayerId goes dead after relog; rects die with store.Clear at session boundaries
    public volatile PortraitHit[] PortraitHits = System.Array.Empty<PortraitHit>();

    /// <summary>Index into <see cref="PortraitHits"/> the pointer is over, or -1. Set by the motion path;
    /// Build reads it to highlight the hovered frame.</summary>
    public int HoveredPortrait = -1;

    /// <summary>The shell sets this each rebuild: typing in this window, or an input line that always shows. The input strip
    /// + dropdown only exist (render + hit-test) while it's true.</summary>
    public bool FooterVisible;

    /// <summary>Put the input strip at the top of the window, under the tab bar, instead of along its bottom edge.
    /// Flips <see cref="StripTop"/> and the channel-list stack direction; the renderer + hit-tests follow.</summary>
    public bool InputOnTop;

    /// <summary>How far (px) the typed line is scrolled left inside the strip, so the caret stays in sight. Written by
    /// <see cref="Render.InputStripLayout.Follow"/> as the strip draws; every hit-test reads the same value.</summary>
    public float InputScroll;

    /// <summary>Render-component toggle bitset (see the render pipeline). Default: timestamp + body + portrait.</summary>
    public uint Toggles = ChatToggle.Timestamp | ChatToggle.MessageBody | ChatToggle.Portrait;

    /// <summary>The six sendable channels, in dropdown order.</summary>
    public static readonly Channel[] SendChannels =
        { Channel.Talk, Channel.Shout, Channel.Whisper, Channel.Tell, Channel.Party, Channel.DM };

    /// <summary>The GUIINGAME_MESSAGE_* flag for a sendable channel (the same bits <see cref="FilterChannel"/>
    /// uses, so the tab mask test is a direct AND).</summary>
    public static uint Bit(Channel ch) => ch switch
    {
        Channel.Talk    => 0x001,
        Channel.Shout   => 0x004,
        Channel.Whisper => 0x008,
        Channel.Tell    => 0x002,
        Channel.Party   => 0x040,
        Channel.DM      => 0x400,
        _ => 0,
    };

    /// <summary>Can the active tab display (and therefore send on) <paramref name="ch"/>?</summary>
    public bool CanSend(Channel ch) => (Active.ChannelMask & Bit(ch)) != 0;

    /// <summary>Can <paramref name="ch"/> appear in the channel dropdown? Tell is hidden when the tab has
    /// other sendable channels — tells are sent via portrait click, /t command, or dedicated tabs.</summary>
    public bool CanSelect(Channel ch)
    {
        if (!CanSend(ch)) return false;
        if (ch != Channel.Tell) return true;
        foreach (Channel o in SendChannels)
            if (o != Channel.Tell && CanSend(o)) return false;
        return true;
    }

    /// <summary>True when the active tab shows at least one sendable channel (else no input line).</summary>
    public bool HasSendable
    {
        get { foreach (Channel ch in SendChannels) if (CanSend(ch)) return true; return false; }
    }

    /// <summary>If <see cref="SendChannel"/> is not visible in the active tab, move it to the first visible
    /// selectable channel (or leave it — no footer will show anyway). Tell-only pinned tabs auto-set Tell.</summary>
    public void ClampSendChannel()
    {
        if (Active.PinnedName.Length > 0 && CanSelect(Channel.Tell)) { SendChannel = Channel.Tell; return; }
        if (CanSelect(SendChannel)) return;
        foreach (Channel ch in SendChannels) if (CanSelect(ch)) { SendChannel = ch; return; }
    }

    /// <summary>Make tab <paramref name="i"/> active and give it back the channel last used on it, clamped to
    /// what it can send. A tab not yet typed in this session starts on <see cref="Channel.Talk"/>, clamped, rather
    /// than inheriting whatever the tab before it was on -- a DM-only tab must not leave the next tab on DM.
    /// Selecting a tab, by click, a tell reply or a tab drop, stops its unread flash.</summary>
    public void SelectTab(int i)
    {
        if ((uint)i >= (uint)_tabs.Length) return;
        _tabs[i].Unread = false;
        ActiveTab = i;
        RestoreChannel();
    }

    /// <summary>The active tab's remembered channel back on the window (<see cref="Channel.Talk"/> when it has none),
    /// clamped.</summary>
    private void RestoreChannel()
    {
        SendChannel = Active.SendChannel ?? Channel.Talk;
        ClampSendChannel();
    }

    /// <summary>Select <paramref name="ch"/> as the active tab's send channel (dropdown pick or restored channel).
    /// Records it on <see cref="Tab.StickyChannel"/> when <paramref name="ch"/> is sticky.</summary>
    public void SelectChannel(Channel ch, System.Func<Channel, bool> isSticky)
    {
        SendChannel = ch;
        if (isSticky(ch)) Active.StickyChannel = ch;
    }

    /// <summary>A channel picked in the list (<see cref="PickStays"/>).</summary>
    internal void PickChannel(Channel ch) => SelectChannel(ch, PickStays ? static c => c != Channel.Tell : ChatKnobs.IsSticky);

    /// <summary>Advance <see cref="SendChannel"/> to the next selectable channel in <see cref="SendChannels"/> order
    /// (<paramref name="back"/>: previous), wrapping around. Leaves <see cref="Tab.StickyChannel"/> untouched so
    /// stepping past a sticky channel never alters what a non-sticky send reverts to. Returns true when the channel
    /// changed.</summary>
    public bool CycleChannel(bool back = false)
    {
        int n = SendChannels.Length;
        int cur = System.Array.IndexOf(SendChannels, SendChannel);
        int idx = cur >= 0 ? cur : (back ? 0 : n - 1);
        for (int k = 0; k < n; k++)
        {
            idx = back ? (idx == 0 ? n - 1 : idx - 1) : (idx + 1 == n ? 0 : idx + 1);
            Channel cand = SendChannels[idx];
            if (!CanSelect(cand)) continue;
            if (cand == SendChannel) return false;
            SendChannel = cand;
            return true;
        }
        return false;
    }

    /// <summary>Update <see cref="SendChannel"/> after submitting a chat line. <paramref name="used"/> is the
    /// channel the line was sent on (or the bare slash-command target when <paramref name="sent"/> is false).
    /// A send on a non-sticky channel reverts to the tab's <see cref="Tab.StickyChannel"/> (falling back to
    /// <see cref="Channel.Talk"/> if no longer sticky), clamped to what the tab can select. Unpinned Tell is
    /// always ephemeral.</summary>
    public void AfterSubmit(Channel used, bool sent, System.Func<Channel, bool> isSticky)
    {
        if (used == Channel.Tell && Active.PinnedName.Length == 0)
        {
            RevertChannel(isSticky);
            return;
        }
        if (!sent)
        {
            SendChannel = used;
            ClampSendChannel();
            if (SendChannel == used && isSticky(used)) Active.StickyChannel = used;
            return;
        }
        if (isSticky(used) && CanSelect(used))
        {
            SendChannel = used;
            Active.StickyChannel = used;
            return;
        }
        RevertChannel(isSticky);
    }

    /// <summary>Return to the active tab's last sticky channel (or <see cref="Channel.Talk"/> if it is no longer
    /// sticky), clamped to what the tab can select.</summary>
    private void RevertChannel(System.Func<Channel, bool> isSticky)
    {
        Channel target = isSticky(Active.StickyChannel) ? Active.StickyChannel : Channel.Talk;
        SendChannel = target;
        ClampSendChannel();
    }

    // Layout metrics: design pixels at Metrics.Scale==1, multiplied by the live scale so the chrome tracks the
    // font size + game UI scale in lockstep (no clipping at larger sizes). Per-window Win* properties multiply
    // further by this window's Scale so each window can scale its chrome independently (at Scale==1 they match
    // the static defaults bit-for-bit).
    public static float TabBarH => 28f * Metrics.Scale;
    public float WinTabBarH => 28f * ChromeScale;
    /// <summary>The grab bar's height, in design px: the full-width bar over the tab row that stretches the window
    /// (<c>chat.stretchtop</c>), as deep as the stock chat's.</summary>
    private const float GrabBarPx = 12f;
    /// <summary>The grab bar's height now: 0 with the setting off.</summary>
    public float WinGrabH => StretchesFromTop ? GrabBarPx * ChromeScale : 0f;
    /// <summary>Top y of the tab row, under the grab bar.</summary>
    public float TabsTop => GameLook ? HeadTop : Y + WinGrabH;
    /// <summary>Whether the window draws tabs, and a row for them: a lone tab is not drawn.</summary>
    public bool HasTabRow => _tabs.Length > 1;
    /// <summary>What the body starts under: the grab bar and the tab row, each only when the window has it; in the game's
    /// look the bar alone.</summary>
    public float HeaderH => GameLook ? Sizes.Bar : WinGrabH + (HasTabRow ? WinTabBarH : 0f);
    /// <summary>Maximum tab width (when few tabs). Tabs shrink to share the bar evenly.</summary>
    public static float MaxTabW => 120f * Metrics.Scale;
    public float WinMaxTabW => 120f * ChromeScale;
    /// <summary>Whether this window can be closed (non-Main). Set by the layout owner.</summary>
    public bool Closeable;
    /// <summary>Width reserved at the tab bar's right edge for buttons: just [⚙]; "Copy this window" and
    /// "Close this window" are rows in the settings panel.</summary>
    public float ButtonsW => WinGearW;
    /// <summary>Actual tab width for this window: bar minus button area, divided by tab count, capped at max.
    /// Takes the snapshotted tab count to avoid a torn read when a concurrent thread swaps _tabs.</summary>
    public float TabWFor(int tabCount) => System.Math.Min(WinMaxTabW, (W - ButtonsW) / (tabCount < 1 ? 1 : tabCount));
    /// <summary>Convenience: TabW from the live tab count (safe when only one thread is reading).</summary>
    public float TabW => TabWFor(_tabs.Length);
    public static float FooterH => 28f * Metrics.Scale;
    public float WinFooterH => 28f * ChromeScale;
    public static float DropdownW => 92f * Metrics.Scale;   // channel selector at the strip's left edge
    public float WinDropdownW => 92f * ChromeScale;
    public static float Pad => 6f * Metrics.Scale;
    public float WinPad => 6f * ChromeScale;
    public static float ResizeGrip => 14f * Metrics.Scale;
    public float WinResizeGrip => 14f * ChromeScale;
    /// <summary>Gear icon hit box: a square at the tab bar's right edge (opens the settings window).</summary>
    public static float GearW => TabBarH;
    public float WinGearW => WinTabBarH;
    public static float MinW => 200f * Metrics.Scale;
    public float WinMinW => 200f * ChromeScale;
    public static float MinH => 120f * Metrics.Scale;
    public float WinMinH => GameLook ? Sizes.Folded : 120f * ChromeScale;
    /// <summary>Scrollbar track width (px): the engine's own bar under the native look, else a thin gutter at
    /// the body's right edge. The text width reserves it either way, so the wider bar never overlaps a line.</summary>
    public static float ScrollbarW => Render.ChatSkin.Native ? NativeChrome.BarWidth(Metrics.Scale) : 8f * Metrics.Scale;
    public float WinScrollbarW => Render.ChatSkin.Native ? NativeChrome.BarWidth(ChromeScale) : 8f * ChromeScale;
    /// <summary>Smallest thumb, so it stays grabbable when the history is very long.</summary>
    public static float SbMinThumb => 24f * Metrics.Scale;
    public float WinSbMinThumb => 24f * ChromeScale;

    /// <summary>Total laid-out content height and the body (viewport) height, written by
    /// <see cref="WindowRenderer.Build"/> each rebuild so the scrollbar hit-test and thumb-drag map against
    /// the exact layout the draw used. 0 until the first build.</summary>
    public float ContentH, ViewH;
    /// <summary>How far the content can scroll up before the oldest line reaches the top (0 when it all fits).</summary>
    public float MaxScroll => ContentH > ViewH ? ContentH - ViewH : 0f;

    /// <summary>The scrollbar: a bottom-anchored <see cref="ScrollColumn"/> over the body's right gutter, its offset the
    /// active tab's <see cref="Tab.ScrollPx"/>. <see cref="SyncBar"/> sets it from the window before every use, so the
    /// draw, the thumb and the hit-test share one geometry. A press on the bare track stays the window's, and every
    /// arrow press clicks, at the end of the range too.</summary>
    private readonly ScrollColumn _bar = new()
    {
        BottomAnchored = true,
        TrackPress = ScrollColumn.TrackPressMode.Ignore,
        ArrowSound = ScrollColumn.ArrowSoundMode.Always,
        HoldOnZeroTravel = true,
        TrackAlpha = 0.6f,
    };

    /// <summary>The flat bar's inset from the body top and the gutter's sides (the renderer's chrome inset).</summary>
    private float SbInset => 3f * ChromeScale;

    /// <summary>Points the bar at the body (<see cref="BodyRect"/> with the header as the last build drew it), so the
    /// track starts at the body top under an Input-on-top strip or a hidden tab bar. The track stops one
    /// <see cref="WinResizeGrip"/> above the body bottom so the thumb never enters the grip corner; a locked window
    /// has no grip. The flat track is inset by <see cref="SbInset"/> at its top, sides and (locked) bottom, and the
    /// thumb with it; the native bar fills the gutter.</summary>
    private void SyncBar(bool native)
    {
        BodyRect(out float bx, out float by, out float bw, out _, HeaderShown);
        float ins = native ? 0f : SbInset;
        _bar.Native = native;
        _bar.Scale = ChromeScale;
        _bar.X = bx; _bar.W = bw;
        _bar.Y = by + ins;
        _bar.H = System.Math.Max(0f, ViewH - ins);
        _bar.View = ViewH;
        _bar.TrackEndInset = Locked ? ins : WinResizeGrip;
        _bar.TrackInsetX = ins;
        _bar.ThumbInsetX = ins;
        _bar.ContentH = ContentH;
        _bar.Offset = Active.ScrollPx;
    }

    /// <summary>Scrollbar track height under the live look (the thumb's travel is this less the thumb).</summary>
    private float SbTrackH
    {
        get
        {
            SyncBar(Render.ChatSkin.Native);
            return _bar.TrackH;
        }
    }

    /// <summary>The native scrollbar's rect: the body's right gutter from the body top to one
    /// <see cref="WinResizeGrip"/> above the body bottom (the body bottom on a locked window), where the renderer lays
    /// the engine's trough, arrows and thumb and the bar hit-tests.</summary>
    public void ScrollbarRect(out float x0, out float y0, out float x1, out float y1)
    {
        BodyRect(out _, out float by, out _, out _, HeaderShown);
        x0 = X + W - WinScrollbarW; x1 = X + W;
        y0 = by; y1 = by + System.Math.Max(0f, ViewH - (Locked ? 0f : WinResizeGrip));
    }

    /// <summary>Thumb rect (<paramref name="top"/>, <paramref name="height"/>) in screen px, or false when
    /// nothing scrolls (content fits). Sits at the track bottom (newest, just above the resize grip) at
    /// ScrollPx 0 and rises to the top as ScrollPx approaches <see cref="MaxScroll"/>, never past either end of the
    /// track; under the native look it is the engine's own thumb, between the bar's two arrows.</summary>
    public bool ThumbRect(out float top, out float height)
    {
        top = 0f; height = 0f;
        if (ContentH <= ViewH || ViewH <= 0f) return false;
        SyncBar(Render.ChatSkin.Native);
        return _bar.ThumbRect(out top, out height);
    }

    /// <summary>True when the pointer is over the scrollbar thumb (the grab zone).</summary>
    public bool OverScrollThumb(float mx, float my)
    {
        if (ContentH <= ViewH || ViewH <= 0f) return false;
        if (GameLook) return RustHost.ChatScrollbar(Art, out float gt, out float gh).Has(mx, my) && my >= gt && my < gt + gh;
        SyncBar(Render.ChatSkin.Native);
        return _bar.OverThumb(mx, my);
    }

    /// <summary>Draws the flat scrollbar (the renderer's non-native branch): the track and a raised
    /// <paramref name="thumb"/>-coloured thumb, nothing when the content fits. Allocates nothing.</summary>
    internal void DrawScrollbar(VertexBatch b, (float r, float g, float b, float a) thumb)
    {
        SyncBar(native: false);
        _bar.Draw(b, thumb);
    }

    /// <summary>A press on the scrollbar: the thumb starts a drag, an arrow steps a tenth of the view. False off the bar
    /// and on its bare track, which stay the window's.</summary>
    private bool BarDown(float mx, float my)
    {
        if (GameLook) return GameBarDown(mx, my);
        if (ContentH <= ViewH || ViewH <= 0f) return false;
        SyncBar(Render.ChatSkin.Native);
        if (!_bar.MouseDown(mx, my)) return false;
        Active.ScrollPx = _bar.Offset;
        return true;
    }

    /// <summary>Whether the tab bar drew in the last build: an Input-on-top strip takes its place while it hides.</summary>
    public bool HeaderShown = true;

    /// <summary>Top y of the one-row input strip, inside the frame: along its bottom edge, or with
    /// <see cref="InputOnTop"/> under the tab bar -- in its place while it hides. In the game's look it hangs under the frame
    /// (<see cref="StripInside"/>). Only live while <see cref="FooterVisible"/>.</summary>
    public float StripTop => InputMode == InputMode.Bar ? BarRect.Y
        : GameLook ? (StripInside ? Y + H - StripH : Y + H)
        : InputOnTop ? Y + (HeaderShown ? HeaderH : 0f) : Y + H - WinFooterH;
    /// <summary>The dropdown button (closed state) on the strip's top row (where the renderer draws it).</summary>
    public bool OverDropdownButton(float mx, float my) => StripZoneAt(mx, my) == ChatStripZone.Button;
    /// <summary>Top y of channel-list item <paramref name="i"/>. The list stacks over the body, away from the window
    /// edge the strip sits on: up from the strip along the bottom, down from it under the tab bar.</summary>
    public float ChannelItemTop(int i) => StripIsGame ? RustHost.ChatListRowTop(GameList, GameScale, FontRegistry.StockChatPx, i)
        : ListDown ? StripTop + WinFooterH * (i + 1) : StripTop - WinFooterH * (i + 1);
    internal float ListRowH => StripIsGame ? Sizes.ListRow : WinFooterH;
    /// <summary>Channel-list item under the pointer while open: returns the <see cref="SendChannels"/>
    /// index of the hit channel, or -1. Only selectable rows are hit-testable (Tell hidden when other
    /// channels exist); the row counter runs over visible entries so the geometry matches the renderer.</summary>
    public int ChannelItemAt(float mx, float my)
    {
        CxRect box = StripIsGame ? GameList : new CxRect(Strip.X, 0f, WinDropdownW, 0f);
        if (mx < box.X || mx >= box.Right) return -1;
        int row = 0;
        foreach (Channel ch in ListOrder)
        {
            if (!CanSelect(ch)) continue;
            float top = ChannelItemTop(row);
            if (my >= top && my < top + ListRowH) return System.Array.IndexOf(SendChannels, ch);
            row++;
        }
        return -1;
    }

    /// <summary>The tab drags; the move, the resize and the scrollbar drag are <see cref="_frame"/>'s and
    /// <see cref="_bar"/>'s.</summary>
    private enum Grab { None, TabHold, TabDrag }
    private Grab _grab;
    private bool _pressConsumed;        // did we consume the matching mouse-down? (button-pair ownership)
    private float _gx, _gy;             // tab-grab anchor: pointer at mouse-down
    private int _dragTabIdx;             // tab index being dragged

    /// <summary>The move and resize: the tab bar's background moves the window (a tab does not), and with no tab row its
    /// whole body does, once the pointer has travelled <see cref="TabDragThreshold"/> so a click never nudges it; the bottom-right
    /// <see cref="WinResizeGrip"/> corner resizes it, the far edge on the grid, flush with the screen edge or a
    /// neighbouring window within the magnet, and at least the minimum. With <c>chat.stretchtop</c> on, the
    /// grab bar over the tab row stretches the window upward from its still bottom edge, no higher than the screen's
    /// top. A locked window still stretches by its grab bar; its grip only eats the press, and a press on its
    /// tab bar falls through to the tab path. The chat clamps nothing (a
    /// window may hang off the screen), and its own regions set the cursor.</summary>
    private readonly WindowFrame _frame;
    /// <summary>Pixel distance the pointer must travel from a press on a tab, or on a body that moves its window, before the
    /// drag activates.</summary>
    private const float TabDragThreshold = 6f;

    /// <summary>Whether this window has a grab bar that stretches it: one where the game has its chat stands on the input line,
    /// so up is the only way.</summary>
    internal bool StretchesFromTop => GameLook || Pane != null || ChatKnobs.StretchTop.V;

    /// <summary>The pointer is on the grab bar, as <see cref="SetHoverTab"/> last saw it.</summary>
    private bool _grabHover;
    /// <summary>The grab bar draws lit: the pointer is on it or is stretching the window by it.</summary>
    internal bool GrabHot => _grabHover || Stretching;
    private bool Stretching => (_frame.GrabEdges & RustHost.FrameEdgeTop) != 0;

    private bool OverGrab(float mx, float my) => GameLook ? OverBar(mx, my) : StretchesFromTop && Contains(mx, my) && my <= TabsTop;

    /// <summary>True while a tab is being dragged (for cross-window drop detection).
    /// The hold phase (pre-threshold) is not a drag — no reorder, no cross-window drop.</summary>
    public bool TabDragActive => _grab == Grab.TabDrag;

    public ChatWindow(float x, float y, float w, float h, Tab[] tabs)
    {
        if (tabs.Length == 0) throw new System.ArgumentException("a window needs >=1 tab", nameof(tabs));
        X = x; Y = y; W = w; H = h; SavedW = w; SavedH = h; _tabs = (Tab[])tabs.Clone();
        _frame = new WindowFrame(() => (X, Y, W, H), (fx, fy, fw, fh) => { X = fx; Y = fy; W = fw; H = fh; })
        {
            Locked = () => Locked,
            SwallowLockedZones = true,
            LockFreeEdges = RustHost.FrameEdgeTop,
            Clamp = false,
            ResizeEdges = (byte)(RustHost.FrameEdgeTop | RustHost.FrameEdgeRight | RustHost.FrameEdgeBottom),
            GripCorners = RustHost.FrameGripBottomRight,
            GripPx = 14f,
            EdgePx = GrabBarPx,
            BandFilter = (_, _, bands) => StretchesFromTop ? (byte)(bands & RustHost.FrameEdgeTop) : (byte)0,
            ZoneScale = () => GameLook ? GameScale : ChromeScale,
            InclusiveZones = true,
            ZonesInside = true,
            MinSize = () => (WinMinW, WinMinH),
            MaxSize = () => (float.PositiveInfinity,
                (_frame!.GrabEdges & RustHost.FrameEdgeTop) != 0 ? Y + H : float.PositiveInfinity),
            ResizeSnap = FrameResizeSnap.Far,
            SnapExclude = this,
            ShowsGrid = false,
            Cursor = FrameCursor.None,
            ThresholdResizes = false,
            InclusiveThreshold = true,
            MoveHandle = (mx, my) => GameLook ? OverHead(mx, my) && TabAt(mx, my) < 0
                                              : !HasTabRow || (my <= Y + HeaderH && TabAt(mx, my) < 0),
            OnApplied = Dragged,
            OnClick = () => { if (_barPress) ToggleFold(); },
        };
    }

    /// <summary>The active tab. Bounds-checks against the snapshot so a stale <see cref="ActiveTab"/>
    /// (visible between the two volatile writes on a mutation) falls back to tab 0 instead of throwing.</summary>
    public Tab Active { get { Tab[] t = _tabs; int i = ActiveTab; return t[(uint)i < (uint)t.Length ? i : 0]; } }

    /// <summary>Append a tab (atomic array swap).</summary>
    public void AddTab(Tab t)
    {
        Tab[] old = _tabs;
        var next = new Tab[old.Length + 1];
        old.CopyTo(next, 0);
        next[old.Length] = t;
        _tabs = next;
    }

    /// <summary>Replace the entire tab list (rejects empty, keeping the &gt;=1 invariant). Resets
    /// <see cref="ActiveTab"/> to 0, which takes over the window's current channel, clamped. Used by the
    /// persistence layer to restore saved tabs. ActiveTab assigned first so a concurrent reader on the old
    /// (possibly longer) array never sees the new (possibly shorter) array with a stale index.</summary>
    public void SetTabs(Tab[] tabs)
    {
        if (tabs.Length == 0) return;
        ActiveTab = 0;
        _tabs = (Tab[])tabs.Clone();
        SendChannel = _send;
        ClampSendChannel();
        if (ChatKnobs.IsSticky(SendChannel)) Active.StickyChannel = SendChannel;
    }

    /// <summary>Remove tab <paramref name="index"/>, refusing the last one so a window always keeps &gt;=1 tab;
    /// returns false and changes nothing on the last tab or an out-of-range index. Keeps the same tab active --
    /// removing one before it decrements <see cref="ActiveTab"/>, and the tab that slides in gets its own channel
    /// back. ActiveTab is written first so a concurrent reader never sees an index past the new array's end.</summary>
    public bool RemoveTab(int index)
    {
        Tab[] old = _tabs;
        if (old.Length <= 1 || (uint)index >= (uint)old.Length) return false;
        int newActive = ActiveTab;
        if (index < newActive) newActive--;
        else if (newActive >= old.Length - 1) newActive = old.Length - 2;
        ActiveTab = newActive;
        var next = new Tab[old.Length - 1];
        System.Array.Copy(old, 0, next, 0, index);
        System.Array.Copy(old, index + 1, next, index, old.Length - index - 1);
        next[newActive].Unread = false;   // it may only now be showing
        _tabs = next;
        RestoreChannel();
        return true;
    }

    /// <summary>Move a tab from one position to another within this window (atomic array swap).
    /// <see cref="ActiveTab"/> follows: if the active tab was moved, it tracks to <paramref name="to"/>;
    /// if another tab shifted past it, the index adjusts so the same tab stays active.</summary>
    public void MoveTab(int from, int to)
    {
        Tab[] old = _tabs;
        if ((uint)from >= (uint)old.Length || (uint)to >= (uint)old.Length || from == to) return;
        var next = (Tab[])old.Clone();
        Tab t = next[from];
        if (from < to) System.Array.Copy(old, from + 1, next, from, to - from);
        else System.Array.Copy(old, to, next, to + 1, from - to);
        next[to] = t;
        int a = ActiveTab;
        if (a == from) a = to;
        else if (from < to && a > from && a <= to) a--;
        else if (from > to && a >= to && a < from) a++;
        ActiveTab = a;
        _tabs = next;
    }

    /// <summary>Insert a tab at <paramref name="index"/> (atomic array swap). Clamps to [0, Count].</summary>
    public void InsertTab(Tab t, int index)
    {
        Tab[] old = _tabs;
        if (index < 0) index = 0;
        if (index > old.Length) index = old.Length;
        var next = new Tab[old.Length + 1];
        System.Array.Copy(old, 0, next, 0, index);
        next[index] = t;
        System.Array.Copy(old, index, next, index + 1, old.Length - index);
        _tabs = next;
    }

    /// <summary>Drop position in the tab bar for a cross-window tab drag. Returns the insert
    /// index (0..<see cref="Tabs"/>.Count) if the pointer is over the tab bar, or -1 if outside.</summary>
    public int TabBarDropIndex(float mx, float my)
    {
        if (ClickThrough) return -1;
        float top = GameLook ? System.Math.Min(HeadTop, Y) : Y, bottom = GameLook ? System.Math.Max(HeadTop + WinTabBarH, Y + Sizes.Bar) : TabsTop + WinTabBarH;
        if (my < top || my > bottom || mx < X || mx >= X + W - ButtonsW) return -1;
        int n = _tabs.Length;
        float tw = TabWFor(n);
        int i = (int)((mx - X) / tw);
        return i < 0 ? 0 : (i > n ? n : i);
    }

    /// <summary>True while dragging, resizing, or scrubbing the scrollbar -- the shell consumes
    /// pointer-motion only then.</summary>
    public bool Dragging => _grab != Grab.None || _frame.Active || ScrollDragging;

    /// <summary>True while the window is being moved or resized, the drags that snap to the grid.</summary>
    public bool Placing => _frame.Placing;

    /// <summary>True while the scrollbar thumb is being dragged (the shell resets the fade clock as it moves).</summary>
    public bool ScrollDragging => _bar.Dragging || _thumbDrag;

    private bool Contains(float mx, float my) => mx >= X && mx <= X + W && my >= Y && my <= Y + H;

    /// <summary>True when a press, wheel or hover at the point belongs to this window rather than the game.</summary>
    public bool TakesPointer(float mx, float my) => !ClickThrough && (Contains(mx, my) || OverHead(mx, my));

    /// <summary>Full UI hit-test: frame + input strip + open channel dropdown.</summary>
    public bool HitTestFull(float mx, float my)
    {
        if (ClickThrough) return false;
        if (Contains(mx, my) || OverHead(mx, my)) return true;
        if (StripZoneAt(mx, my) != ChatStripZone.None) return true;
        return FooterVisible && ChannelListOpen && (StripIsGame ? GameList.Has(mx, my) : ChannelItemAt(mx, my) >= 0);
    }

    /// <summary>Grow the rect to the current scaled minimum. Called when Metrics.Scale or per-window Scale changes so a
    /// rect saved at a smaller scale (or restored before the UI scale synced) can't leave the chrome overflowing its box.</summary>
    public void ClampToMin() { if (W < WinMinW) W = WinMinW; if (H < WinMinH) H = WinMinH; }

    /// <summary>Capture the canonical size and anchor offset for this window's current rect in
    /// <paramref name="vpW"/>x<paramref name="vpH"/>. Called after a completed drag/resize, window creation, or anchor-mode change.</summary>
    public void CaptureAnchor(float vpW, float vpH)
    {
        float h = OpenH > 0f ? OpenH : H, y = Y + H - h;   // a folded window's place is the one it opens to
        SavedW = W;
        SavedH = h;
        _screenH = vpH;
        if (vpW <= 0f || vpH <= 0f)
        {
            if (AnchorMode != UiAnchorMode.Auto)
                ResolvedAnchor = (byte)((int)AnchorMode - 1);
            return;
        }
        float cw = System.MathF.Min(W, vpW);
        float ch = System.MathF.Min(h, vpH);
        float cx = Window.ClampAxis(X, cw, vpW);
        float cy = Window.ClampAxis(y, ch, vpH);
        RustHost.UiAnchorCapture((byte)AnchorMode, cx, cy, cw, ch, vpW, vpH,
            out ResolvedAnchor, out AnchorOffX, out AnchorOffY);
    }

    /// <summary>Project this window's canonical anchor and size onto <paramref name="vpW"/>x<paramref name="vpH"/>,
    /// clamping transiently without overwriting the saved anchor or size so restoring the viewport snaps it back.
    /// Lazily captures an in-memory anchor for legacy configs without one. Returns true when the rect changed.</summary>
    public bool ApplyViewport(float vpW, float vpH)
    {
        _screenH = vpH;
        if (vpW <= 0f || vpH <= 0f || Dragging) return false;
        if (SavedW <= 0f || SavedH <= 0f) { SavedW = W; SavedH = H; }
        float nw = System.MathF.Min(System.MathF.Max(SavedW, WinMinW), vpW);
        float nh = System.MathF.Min(System.MathF.Max(SavedH, WinMinH), vpH);
        float nx, ny;
        if (ResolvedAnchor > RustHost.UiAnchorBottomRight)
        {
            nx = Window.ClampAxis(X, nw, vpW);
            ny = Window.ClampAxis(Y, nh, vpH);
            RustHost.UiAnchorCapture((byte)AnchorMode, nx, ny, nw, nh, vpW, vpH,
                out ResolvedAnchor, out AnchorOffX, out AnchorOffY);
        }
        else
        {
            RustHost.UiAnchorResolve(ResolvedAnchor, AnchorOffX, AnchorOffY, nw, nh, vpW, vpH,
                clamp: true, out nx, out ny);
        }
        Fold(ref ny, ref nh);
        if (nx == X && ny == Y && nw == W && nh == H) return false;
        X = nx; Y = ny; W = nw; H = nh;
        Dirty = true;
        return true;
    }

    public bool OverResizeGrip(float mx, float my)
        => !GameLook && mx >= X + W - WinResizeGrip && mx <= X + W && my >= Y + H - WinResizeGrip && my <= Y + H;

    /// <summary>The corner grip lies on the input strip here: an always visible strip must leave it reachable.</summary>
    internal bool GripOverStrip(float mx, float my)
        => InputMode == InputMode.Attached && !InputOnTop && !Locked && OverResizeGrip(mx, my);

    /// <summary>Set by the shell while a tab is dragged anywhere: a window with no tab row draws where one can be dropped.</summary>
    internal bool ShowDropRow;

    /// <summary>The [⚙] button's rect: the rightmost slot of the tab row, or with no tab row a small box over the text at
    /// the body's top right, clear of the scrollbar and under an input strip on top.</summary>
    internal void GearRect(out float x0, out float y0, out float x1, out float y1)
    {
        if (HasTabRow || GameLook)
        {
            x1 = X + W; x0 = x1 - WinGearW;
            y0 = TabsTop; y1 = y0 + WinTabBarH;
            return;
        }
        float side = 22f * ChromeScale, gap = 3f * ChromeScale;
        BodyRect(out _, out float top, out _, out _, HeaderShown);
        x1 = X + W - WinScrollbarW - gap; x0 = x1 - side;
        y0 = top + gap; y1 = y0 + side;
    }

    /// <summary>True when the pointer is over the [⚙] button.</summary>
    public bool OverGear(float mx, float my)
    {
        if (GameLook && !OverHead(mx, my)) return false;
        GearRect(out float x0, out float y0, out float x1, out float y1);
        return mx >= x0 && mx < x1 && my >= y0 && my <= y1;
    }

    /// <summary>Width of the ephemeral tab close button at the right edge.</summary>
    public static float TabBtnW => 16f * Metrics.Scale;
    public float WinTabBtnW => 16f * ChromeScale;

    /// <summary>True when <paramref name="mx"/> is in the close-X zone of tab <paramref name="i"/>.</summary>
    public bool TabCloseHit(int i, float mx)
    {
        float tw = TabWFor(_tabs.Length);
        float right = X + (i + 1) * tw;
        return mx >= right - WinTabBtnW && mx < right;
    }

    /// <summary>Record the tab under the pointer for the hover plate, and whether it is on the grab bar; true when
    /// either changed (a rebuild is due).</summary>
    public bool SetHoverTab(float mx, float my, System.DateTime now)
    {
        bool head = TrackHead(mx, my);
        int t = (Contains(mx, my) || OverHead(mx, my)) && !OverGear(mx, my) ? TabAt(mx, my) : -1;
        bool grab = OverGrab(mx, my), grabChanged = grab != _grabHover || head;
        _grabHover = grab;
        if (t == HoveredTab) return grabChanged;
        if (HoveredTab >= 0) { LeftTab = HoveredTab; LeftSince = now; }
        HoveredTab = t; HoverSince = now;
        return true;
    }

    /// <summary>Tab index under the pointer in the tab bar, or -1 (bar background = the move handle, or no tab row).</summary>
    private int TabAt(float mx, float my)
    {
        if (!HasTabRow || my < TabsTop || my > TabsTop + WinTabBarH || (GameLook && !OverHead(mx, my))) return -1;
        int n = _tabs.Length;
        float tw = TabWFor(n);
        int i = (int)((mx - X) / tw);
        return (i >= 0 && i < n && mx >= X && mx < X + n * tw) ? i : -1;
    }

    /// <summary>
    /// Pointer press. Returns true if it lands on the window (the shell then consumes it, so the click
    /// doesn't fall through to the 3D world). Grabs move/resize, or switches tab.
    /// </summary>
    public bool MouseDown(float mx, float my)
    {
        // The gear icon (opens the settings window) is claimed by the shell before this runs -- see
        // ChatService.OnMouseButton. ChatWindow owns no options state now.

        // Input strip + channel dropdown (the list can stack past the frame) -- only while typing.
        if (FooterVisible)
        {
            if (ChannelListOpen)
            {
                int item = ChannelItemAt(mx, my);
                if (item >= 0) { PickChannel(SendChannels[item]); UiSound.PlaySelect(); }
                ChannelListOpen = false;                           // any click closes the list
                _pressConsumed = true;
                return true;
            }
            ChatStripZone zone = GripOverStrip(mx, my) ? ChatStripZone.None : StripZoneAt(mx, my);
            if (zone == ChatStripZone.Button) { ChannelListOpen = true; UiSound.PlayButton(); }
            if (zone != ChatStripZone.None) { _pressConsumed = true; return true; }   // a click in the line itself is a no-op here
        }

        if (!TakesPointer(mx, my)) { _pressConsumed = false; return false; }
        _pressConsumed = true;
        // Scrollbar track stops one ResizeGrip above the bottom (see SyncBar), so thumb and grip never share the
        // bottom-right corner -- both stay grabbable regardless of test order.
        if (BarDown(mx, my)) return true;
        _barPress = OverBar(mx, my);
        _frame.DragThreshold = HasTabRow && !_barPress ? 0f : TabDragThreshold;
        if (_frame.Press(mx, my)) return true;
        int tab = TabAt(mx, my);
        if (tab >= 0)
        {
            if (_tabs[tab].Ephemeral && _tabs.Length > 1 && TabCloseHit(tab, mx))
            {
                RemoveTab(tab);
                UiSound.PlayButton();
                return true;
            }
            if (tab != ActiveTab) UiSound.PlaySelect();
            SelectTab(tab);
            if (!Locked) { _grab = Grab.TabHold; _dragTabIdx = tab; _gx = mx; _gy = my; }
            return true;
        }
        return true;   // press inside the body/footer or on a locked bar: consume so the world doesn't get it
    }

    /// <summary>Pointer motion. Consumed (true) only mid-drag, where it moves/resizes the window.</summary>
    public bool MouseMove(float mx, float my)
    {
        // A move snaps to the grid, then the screen edges, then (edge snap on) a neighbour's edge, which wins over both;
        // a resize puts the far edge on the grid, at least the minimum, flush with the screen edge or a neighbour's edge within the magnet;
        // the top edge follows the pointer, flush with a neighbour's edge within the magnet.
        if (_frame.Motion(mx, my)) return true;
        if (_thumbDrag) { DragThumb(my); return true; }
        if (_bar.Dragging)
        {
            // Absolute anchor: the pointer's travel from the grab maps straight to ScrollPx (drag DOWN -> toward newest).
            SyncBar(Render.ChatSkin.Native);
            _bar.MouseMove(mx, my);
            Active.ScrollPx = _bar.Offset;
            return true;
        }
        switch (_grab)
        {
            case Grab.TabHold:
            {
                float dx = mx - _gx, dy = my - _gy;
                if (dx * dx + dy * dy < TabDragThreshold * TabDragThreshold) return true;
                _grab = Grab.TabDrag;
                goto case Grab.TabDrag;
            }
            case Grab.TabDrag:
            {
                int n = _tabs.Length;
                float tw = TabWFor(n);
                int target = (int)((mx - X) / tw);
                if (target < 0) target = 0;
                if (target >= n) target = n - 1;
                if (target != _dragTabIdx) { MoveTab(_dragTabIdx, target); _dragTabIdx = target; }
                return true;
            }
            default: return false;
        }
    }

    /// <summary>Pointer release. Consumed iff we consumed the matching press -- otherwise the engine
    /// owns this button pair (e.g. a world hold-drag that happens to release over the box), and eating
    /// the up would leave it thinking the button is still held.</summary>
    public bool MouseUp(float mx, float my)
    {
        bool c = _frame.Release(mx, my) | _bar.MouseUp() | (_grab != Grab.None) | _thumbDrag | _pressConsumed;
        _grab = Grab.None;
        _thumbDrag = false;
        _pressConsumed = false;
        return c;
    }

    /// <summary>Drops the press in progress with no release (the game window lost focus, the session ended): a move,
    /// resize, tab or scrollbar drag stops where the last motion left it, and the release that follows is no longer
    /// the window's to eat. True when the window was moved, resized or had its tabs reordered, which the release would
    /// have saved.</summary>
    public bool CancelGrab()
    {
        bool placed = _frame.Placing || _grab == Grab.TabDrag;
        _frame.Cancel();
        _bar.MouseUp();
        _grab = Grab.None;
        _thumbDrag = false;
        _pressConsumed = false;
        return placed;
    }

    /// <summary>Scroll by a pixel delta: positive = up, into history. Clamps to the newest line and, once the
    /// renderer has measured the body (<see cref="ViewH"/> above 0), to the oldest (<see cref="MaxScroll"/>), so a
    /// wheel or arrow at the top of history applies nothing.</summary>
    public void ScrollByPx(float dpx)
    {
        float o = Active.ScrollPx + dpx;
        float max = ViewH > 0f ? MaxScroll : float.PositiveInfinity;
        Active.ScrollPx = o < 0f ? 0f : (o > max ? max : o);
    }

    /// <summary>How deep the window's edge draws, in screen px; the text stays inside it. The native frame art's 3 px border
    /// grows by whole steps with the game's GUI scale, not this window's; the flat look's outline and bevel never do.</summary>
    internal static float FrameEdge => FrameEdgeAt(Render.ChatSkin.Native, Metrics.GameUiScale);
    internal static float FrameEdgeAt(bool native, float gameUiScale)
        => native ? 3f * RustHost.UiChromeSkinBorderScale(0f, gameUiScale) : 3f;

    /// <summary>Body rectangle: everything between the tab bar and the frame's bottom, less the input strip's row
    /// while it shows. When <paramref name="headerVisible"/> is false the body expands upward into the header band. Where
    /// the frame's own edge bounds it, top or bottom, it stops inside that edge (<see cref="FrameEdge"/>).</summary>
    public void BodyRect(out float bx, out float by, out float bw, out float bh, bool headerVisible = true)
    {
        if (GameLook)
        {
            bx = X; bw = W; by = Y + Sizes.Bar;
            bh = System.Math.Max(0f, Y + H - (FooterVisible && StripInside ? StripH : 0f) - by);
            return;
        }
        bool strip = FooterVisible && InputMode != InputMode.Bar;
        float edge = FrameEdge, top = headerVisible ? HeaderH : 0f;
        bool stripTop = strip && InputOnTop, stripBottom = strip && !InputOnTop;
        bx = X; bw = W;
        by = stripTop ? StripTop + WinFooterH : Y + (top > 0f ? top : edge);
        bh = Y + H - (stripBottom ? WinFooterH : edge) - by;
    }

    /// <summary>Copy all per-window settings (look, not identity) from <paramref name="src"/>. Tabs and rect
    /// are excluded: tabs are content (the user arranges them per window), rect is position.</summary>
    public void CopySettingsFrom(ChatWindow src)
    {
        SetGameLook(src.GameLook);
        Toggles = src.Toggles;
        InputOnTop = src.InputOnTop;
        AnimEnabled = src.AnimEnabled;
        HoldSec = src.HoldSec; FadeSec = src.FadeSec; TauMs = src.TauMs;
        Outline = src.Outline;
        FontPx = src.FontPx; Typeface = src.Typeface; Weight = src.Weight; Style = src.Style;
        Scale = src.Scale;
        TimeFormat = src.TimeFormat; TimeSource = src.TimeSource;
        Align = src.Align;
        BgMode = src.BgMode; BgOpacity = src.BgOpacity; BgAngle = src.BgAngle; BgStart = src.BgStart; BgEnd = src.BgEnd;
        AutoHideHeader = src.AutoHideHeader; AutoHideFrame = src.AutoHideFrame;
    }
}

