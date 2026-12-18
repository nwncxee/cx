using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Services.Chat.Render;
using CX.Ui;

namespace CX.Services.Chat;

/// <summary>The frame side of the chatbox: the framework Window registration, the per-frame content draw and its edge
/// gates, the per-window frame build (Rebuild / BuildOneWindow) and the session reset at the module edge.</summary>
public sealed unsafe partial class ChatService
{
    /// <summary>Always-closed stub passed to non-focused window builds so EmitSettings doesn't duplicate.</summary>
    private static readonly SettingsWindow _closedSettings = new();

    /// <summary>Builds the windows from the persisted state, observes ingest, and registers the framework Window
    /// whose content-draw is the whole chatbox. The atlas is the frame host's (<c>UiHostService</c> bakes it at
    /// <c>ui.font</c>), so the first content draw is the first real build.</summary>
    private static void InitRender(ExtenderLog log, HookService hooks)
    {
        // Tabs are pure receive-filters; the send channel is the dropdown (window-level).
        // Default is a single All tab; the player adds per-channel tabs via the settings window.
        _layout = new ChatLayout(new ChatWindow(60, 40, 520, 300,
        [
            new Tab("All",  0xffffffff),
        ])) { Persists = true };
        LoadConfig();   // the bag bound pre-main: rects, toggles, tabs are there at Initialize
        _store.AddObserver(OnIngest);  // new line -> slide-in/hold + rebuild (cold network thread)
        // The chatbox is the extender's one text surface, so it is where any service's on-screen notice
        // lands -- an Alloy dropout above all. Set here rather than published as a chat API: Notice is the
        // seam, and nothing outside this file needs to know a chatbox drew the line.
        Notice.Sink = EchoLocal;

        // Register the framework Window whose content IS the whole chatbox. UiHostService drives
        // DrawContent once per frame in z-order; the framework input layer (UiInputService) routes captured
        // input through the window's delegates. The chatbox owns many sub-windows internally (ChatLayout), so it
        // stays one framework Window with a hit-test override (its UI extends outside any single rect -- channel
        // lists) and self-manages focus; WantsKeyboard is driven via KeyboardMode -> RequestKeyboard.
        _uiWindow = NewSurfaces(static () => ChatKnobs.BehindWindows.V).Below;
        VoiceMenu.Init(log, hooks);   // after the chat surfaces: the menu draws above the main chat window
        UiHost.AddChordConsumer(new SlashChord());   // "/" opens a command line
        log.Info("ChatService: registered as a framework Window (content-draw + routed input), \"/\" opens a command line");
    }

    /// <summary>Registers the two framework Windows the chatbox draws and takes input through: the one above NUI for
    /// the chat windows set to draw there, first, and the one under NUI for the rest.</summary>
    internal static (Window Below, Window Above) NewSurfaces(Func<bool>? behindWindows = null)
    {
        Window above = Surface(true, behindWindows);
        return (Surface(false, behindWindows), above);
    }

    /// <summary>The framework Window for the chat windows on <paramref name="above"/>'s side of NUI: their draw, routed
    /// input, hit-test and open lists. The settings panel goes with the focused window's side.</summary>
    private static Window Surface(bool above, Func<bool>? behindWindows) => new(0, 0, 0, 0)
    {
        Focusable = false,
        DropUnderGui = behindWindows,
        Layer = above ? UiLayer.AboveNui : UiLayer.BelowNui,
        DrawContent = above ? OnFrameAbove : OnFrame,
        OnMouseButton = OnMouseButton,
        OnMouseMotion = OnMouseMotion,
        OnMouseWheel = OnMouseWheel,
        OnKey = (key, mods) => OnChatKey(above, key, mods),
        OnText = InsertUtf8,
        OnFocusLost = above ? null : OnChatFocusLost,
        HitTestOverride = (px, py) => MouseOverUi((int)px, (int)py, above),
        PopupOpen = () => PopupOpen(above),
        EscArea = () => _settings.Open && SettingsAbove() == above ? (_settings.X, _settings.Y, _settings.W, _settings.H) : null,
    };

    /// <summary>The above-NUI chat surface's content draw: the frames and settings panel of the windows set above NUI.
    /// The per-frame edges run once, in <see cref="OnFrame"/>.</summary>
    private static void OnFrameAbove()
    {
        if (!GameGate.InGame) return;
        ChatRenderer.Draw(true);
        if (SettingsAbove()) DrawSettings();
    }

    /// <summary>Whether the settings panel draws and takes input above NUI: it belongs to the focused window.</summary>
    private static bool SettingsAbove() => _layout != null && _layout.Focused.AboveNui;

    private static Window? _uiWindow;

    private static bool _booted;                  // first-frame viewport relayout done
    private static int _swapTid;                  // managed thread id of the frame-present thread (probe)
    private static bool _wasInModule;             // last frame's GameGate.InModule, for the module-unload edge
    private static float _appliedScale = float.NaN;   // Metrics.Scale we last relaid at (font / GUI-scale edge); NaN = never
    private static int _appliedEpoch = -1;        // TextRig.AtlasEpoch we last relaid at (re-bake edge: typeface, a new face)
    private static float _panelPx, _panelSmallPx; // the settings panel's face heights at the last open
    private const string SettingsFaceOwner = "chatsettings";
    private const string WindowFaceOwner = "chatwin";

    private sealed class WindowFaceState
    {
        public readonly HashSet<(string Face, float Px)> Held = new();
        public readonly HashSet<(string Face, float Px)> Next = new();
        public readonly List<(string Face, float Px)> Stale = new();
        public int Vw, Vh;
    }
    private static readonly WindowFaceState _winFaces = new();

    /// <summary>The chord-consumer face of chat: an unmodified "/" that has fallen past every window opens the
    /// command line. Priority 1, so a hotkey bound to the same key (Priority 2) wins it.</summary>
    private sealed class SlashChord : IChordConsumer
    {
        /// <summary>SDL keycode for <c>/</c> (SDLK_SLASH).</summary>
        private const int KeySlash = 47;  // not-an-offset: SDL key/event code

        public int Priority => 1;

        public bool WantsKey(int key) => key == KeySlash;

        public void Fire(uint key, int sdlMods)
        {
            // Any modifier means the player meant something else (shift+/ = "?", ctrl+/ = a bind).
            if (key != KeySlash || GameGate.ScreenFade || (sdlMods & (SdlKeymod.Shift | SdlKeymod.Ctrl)) != 0) return;
            OpenWith('/');
        }

        public void FireMouse(int button, int sdlMods) { }
    }

    /// <summary>Pull every chat window back inside the live viewport. Rects are restored from <c>cx.cfg</c> in
    /// absolute pixels, so a client that comes up smaller than the one that wrote them (windowed after
    /// fullscreen, another monitor, a Proton prefix) lands the box past the edge, undraggable. Viewport is
    /// whatever the last draw measured, so this is a no-op on the very first frame.</summary>
    private static void KeepOnScreen()
    {
        float vpW = TextRig.ViewportW, vpH = TextRig.ViewportH;
        if (_layout == null || vpW <= 0f || vpH <= 0f) return;
        ChatWindow[] wins = _layout.Windows;
        for (int i = 0; i < wins.Length; i++)
        {
            ChatWindow w = wins[i];
            float nw = System.Math.Min(w.W, vpW), nh = System.Math.Min(w.H, vpH);
            float x = Window.ClampAxis(w.X, nw, vpW), y = Window.ClampAxis(w.Y, nh, vpH);
            if (nw == w.W && nh == w.H && x == w.X && y == w.Y) continue;
            _log?.Info($"[chat] window {i} was off-screen at ({w.X},{w.Y} {w.W}x{w.H}) in {vpW}x{vpH} -- pulled to ({x},{y} {nw}x{nh})");
            w.W = nw; w.H = nh; w.X = x; w.Y = y;
            DirtyAll();
        }
    }

    /// <summary>The chat window's per-frame content draw (UiHostService, via <see cref="UiHost.DrawFrame"/>). Lays
    /// out for the live viewport once, reacts to the host-published gate + scale edges, then draws the box in-game
    /// (or the attribution overlay on the main menu). Hot and zero-alloc in the steady state: bootstrap, session
    /// reset and scale relayout are edge-gated. Draws through ChatRenderer, which owns the cold->hot hand-off.</summary>
    private static void OnFrame()
    {
        if (!_booted)
        {
            _booted = true;
            _swapTid = Environment.CurrentManagedThreadId;
            _log?.Info($"ChatService: first content draw [chatthread] swap tid={_swapTid}");
            _log?.Info($"ChatService: cfg dir = {Native.UserDirectory() ?? "(engine dir unresolved -> ~/.config fallback)"}");
            Rebuild();   // re-layout for the live viewport width
        }
        // Module-unload edge (was inside the old InGame() gate): drop cached engine ptrs + stale state.
        // It now fires once per frame on the render thread instead of possibly on the input thread; ResetSession
        // is documented idempotent and zero-alloc, so the move is safe.
        bool inModule = GameGate.InModule;
        if (_wasInModule && !inModule) ResetSession();
        _wasInModule = inModule;
        // First frame in a module: a server other than the last one takes the old server's Tell tabs with it.
        if (inModule && _layout is { WorldPending: true } entered && entered.EnterWorld(PlayerIdentity.ServerAddress()))
        {
            _log?.Info("[chat] another server: the last one's tell tabs are closed");
            DirtyAll();
            Rebuild();
        }

        if (Owns(IsTyping, _settings) && _layout != null && UnusableTypingReason(_layout.Focused) is string closeWhy)
        {
            _log?.Info($"[chat] {closeWhy} -- closing typing line");
            CloseActiveInput();
        }

        DesktopNotify.Poll();   // the Windows notification icon goes once the game has focus again
        if (GameGate.InGame)
        {
            // Look edge: ui.look / ui.palette moved, or the native art's verdict changed -> re-lay every window's
            // chrome. Probed first, so the build and this frame's draw agree on which look they are drawing.
            ChatSkin.Probe(_log);
            if (ChatSkin.LookChanged()) { DirtyAll(); Rebuild(); }
            // Scale edge: the frame host re-baked the atlas (ui.font or the game's UI scale moved) -> relay the chrome.
            bool scaleChanged = Metrics.Scale != _appliedScale;
            if (scaleChanged)
            {
                _appliedScale = Metrics.Scale;
                if (_layout != null)
                {
                    ChatWindow[] wins = _layout.Windows;
                    for (int i = 0; i < wins.Length; i++) wins[i].ClampToMin();
                    SyncWindowFaces();
                }
                DirtyAll();
                Rebuild();   // re-lay the chrome at the new scale
            }
            int curVw = TextRig.ViewportW, curVh = TextRig.ViewportH;
            if (_settings.Open && curVw > 0 && curVh > 0 && (scaleChanged || curVw != _winFaces.Vw || curVh != _winFaces.Vh))
            {
                RequestSettingsFaces(curVw, curVh, out GlyphAtlas? body, out GlyphAtlas? small);
                _settings.Panel.Rebase(curVw, curVh, _panelPx, body, small);
            }
            // Re-bake edge: the sheet was re-baked (ui.typeface, a per-window face) -> every cached face is stale.
            if (TextRig.AtlasEpoch != _appliedEpoch)
            {
                int nextEpoch = TextRig.AtlasEpoch;
                if (_settings.Open)
                {
                    TextRig.BakedFacePair(_panelPx, _panelSmallPx, out GlyphAtlas? body, out GlyphAtlas? small, out nextEpoch);
                    _settings.SetFaces(body, small);
                }
                _appliedEpoch = nextEpoch;
                DirtyAll();
                Rebuild();
            }
            PollGameClock();
            KeepOnScreen();
            if (_ingest.Pending) Rebuild();
            ChatRenderer.Draw(false);
            if (!SettingsAbove()) DrawSettings();
            // Dialog and the quickbar draw themselves: each registers its own framework Window and UiHostService's
            // z-order roll-call invokes their content-draw after ours. No cross-call from here.
        }
        else if (!inModule) ChatRenderer.DrawOverlay();   // main menu (no module): the attribution overlay
    }

    /// <summary>New line ingested: auto-open Tell routing, then compensate every window whose active
    /// tab matches (scroll hold / slide-in), then publish ONCE. Cold (network thread).</summary>
    private static void OnIngest(ChatLine line)
    {
        GlyphAtlas? atlas = TextRig.Atlas;
        if (_layout == null || atlas == null) { _ingest.Pending = true; return; }

        // route incoming Tells before the scroll-compensation loop so a new tab is visible on rebuild.
        // ponytail: races the input thread's AddTab/AddWindow; atomic array swap keeps it memory-safe.
        if ((line.Channel & 0x002) != 0)
            RouteIncomingTell(line);

        ChatWindow[] wins = _layout.Windows;   // snapshot: concurrent add/close swaps the array
        // Flag hidden tabs for a received tell, on every window -- not only those whose showing tab has the line.
        TellRouter.MarkUnread(wins, line, TellRouter.IsIncoming(line, _playerResolver?.LocalIngestId()));
        int fi = _layout.FocusedIndex;
        for (int i = 0; i < wins.Length; i++)
        {
            Tab active = wins[i].Active;
            if (!active.Matches(line)) continue;
            wins[i].Dirty = true;
            float grow = WindowRenderer.MeasureBlock(wins[i], line, WindowAtlas(wins[i], atlas)) + WindowRenderer.MsgGap;
            if (active.ScrollPx == 0f && i == fi && wins[i].AnimEnabled && UiMotion.Enabled) ChatAnim.AddResidual(grow);
            else if (active.ScrollPx != 0f) active.ScrollPx += grow;
        }
        _ingest.Pending = true;
    }

    /// <summary>Set by an ingested line, cleared by the next <see cref="Rebuild"/>: a burst of lines re-lays the
    /// windows once, at the next content draw, not once per line.</summary>
    private static readonly IngestState _ingest = new();

    private sealed class IngestState
    {
        public volatile bool Pending;
    }

    /// <summary>Trigger a rebuild from outside ChatService (e.g. QuickbarService after a chrome change).
    /// Safe to call from the swap thread (same threading model as <see cref="OnFrame"/>).</summary>
    internal static void RequestRebuild() => Rebuild();

    /// <summary>Per-window last-built frame cache. Keyed on the window reference so an add/close can't
    /// serve a stale frame for a different window.</summary>
    // ponytail: torn two-ref tuple read is a one-frame cosmetic (documented tolerance); volatile struct is the ceiling
    private static (ChatWindow? win, RenderFrame? frame)[] _lastBuilt =
        new (ChatWindow?, RenderFrame?)[ChatLayout.MaxWindows];

    private static VertexBatch? _panelBatch;

    /// <summary>Per frame (render thread, hot): the settings panel over every window, from its live state --
    /// a drag or a hover shows next frame with no rebuild, as the main panel draws. Allocates nothing
    /// while open and idle: the batch is reused and <see cref="KnobPanel.Emit"/> is zero-alloc.</summary>
    private static void DrawSettings()
    {
        GlyphAtlas? atlas = TextRig.Atlas;
        if (!_settings.Open || atlas == null) return;
        VertexBatch b = _panelBatch ??= new VertexBatch(atlas.SolidU, atlas.SolidV);
        b.Reset(atlas.SolidU, atlas.SolidV);
        _settings.Panel.Emit(b);
        TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }

    /// <summary>Mark every window dirty (config change, UI-scale change, session reset).</summary>
    private static void DirtyAll()
    {
        if (_layout == null) return;
        ChatWindow[] wins = _layout.Windows;
        for (int i = 0; i < wins.Length; i++) wins[i].Dirty = true;
    }

    /// <summary>Rebuild vertex batches for all windows and publish them. Only the focused window gets the
    /// input strip, settings panel, and slide residual. Non-focused windows whose
    /// <see cref="ChatWindow.Dirty"/> flag is false reuse their last-built frame, skipping the build +
    /// LOH scratch alloc. The focused window is always rebuilt (it owns drag chrome, grip, strip).</summary>
    private static void Rebuild()
    {
        GlyphAtlas? atlas = TextRig.Atlas;
        if (_layout == null || atlas == null) return;
        _ingest.Pending = false;
        ChatWindow[] wins = _layout.Windows;   // snapshot
        int n = wins.Length;
        // Ghost tab: find the source window (if any) to append a floating ghost frame.
        int dragSrc = -1;
        for (int i = 0; i < n; i++) if (wins[i].TabDragActive) { dragSrc = i; break; }
        var frames = new RenderFrame[n + (dragSrc >= 0 ? 1 : 0)];
        int fi = _layout.FocusedIndex;
        if ((uint)fi >= (uint)n) fi = 0;
        // Build non-focused windows first, focused last, so the focused window draws on top.
        int slot = 0;
        for (int i = 0; i < n; i++)
        {
            if (i == fi) continue;
            // Clean + cached: reuse the last-built frame.
            if (!wins[i].Dirty && i < _lastBuilt.Length
                && _lastBuilt[i].win == wins[i] && _lastBuilt[i].frame != null)
            {
                frames[slot++] = _lastBuilt[i].frame!;
            }
            else
            {
                wins[i].Dirty = false;
                var rf = BuildOneWindow(wins[i], false, atlas, i);
                if (i < _lastBuilt.Length) _lastBuilt[i] = (wins[i], rf);
                frames[slot++] = rf;
            }
        }
        {
            wins[fi].Dirty = false;
            var rf = BuildOneWindow(wins[fi], true, atlas, fi);
            if (fi < _lastBuilt.Length) _lastBuilt[fi] = (wins[fi], rf);
            frames[slot++] = rf;
        }
        if (dragSrc >= 0)
        {
            ChatWindow src = wins[dragSrc];
            float gw = src.TabW;
            frames[slot] = WindowRenderer.BuildGhostTab(WindowChromeAtlas(src, atlas),
                _lastMx - gw * 0.5f, _lastMy - src.WinTabBarH * 0.5f, gw, src.Active.Label, src.ChromeScale);
        }
        // Quickbar chrome: band/borders/cog drawn first (under chat), settings panel drawn last (on top).
        RenderFrame[] qbExtra = Quickbar.QuickbarService.ExtraFrames;
        int chatCount = slot + (dragSrc >= 0 ? 1 : 0);
        if (qbExtra.Length > 0)
        {
            var all = new RenderFrame[1 + chatCount + (qbExtra.Length > 1 ? 1 : 0)];
            int ai = 0;
            all[ai++] = qbExtra[0];
            for (int i = 0; i < chatCount; i++) all[ai++] = frames[i];
            if (qbExtra.Length > 1) all[ai++] = qbExtra[1];
            ChatRenderer.Publish(all);
        }
        else
        {
            ChatRenderer.Publish(frames);
        }
    }

    /// <summary>The window's own face: its typeface / text size at the GUI scale, else the UI atlas.
    /// Hot-safe (a baked-face lookup, never a bake); <see cref="EnsureFace"/> baked it cold when it was picked or
    /// loaded, so a miss here is the bake having refused -- the UI face stands in.</summary>
    private static GlyphAtlas WindowAtlas(ChatWindow win, GlyphAtlas atlas)
    {
        if (FollowsUi(win)) return atlas;
        return TextRig.BakedFace(FaceName(win), WindowFacePx(win)) ?? atlas;
    }

    private static float WindowFacePx(ChatWindow win) => TextRig.FacePx(win.FontPx);

    private static bool HasCustomChromeScale(ChatWindow win)
        => float.IsFinite(win.Scale) && MathF.Abs(Math.Clamp(win.Scale, ChatWindow.MinScale, ChatWindow.MaxScale) - 1f) > 0.001f;

    private static float WindowChromePx(ChatWindow win)
        => Math.Clamp(MathF.Round(TextRig.FacePx(0) * Math.Clamp(win.Scale, ChatWindow.MinScale, ChatWindow.MaxScale)), TextRig.MinFontPx, 72f);

    /// <summary>The window's chrome face: the UI typeface scaled by <see cref="ChatWindow.Scale"/> when non-default, else the UI atlas.</summary>
    private static GlyphAtlas WindowChromeAtlas(ChatWindow win, GlyphAtlas atlas)
        => HasCustomChromeScale(win) ? (TextRig.BakedFace(WindowChromePx(win)) ?? atlas) : atlas;

    /// <summary>The registry name a window's text draws with: its typeface, Default weight and Default style rows applied.</summary>
    internal static string FaceName(ChatWindow win)
        => FontRegistry.UiFace(win.Typeface, win.Weight, win.Style);

    /// <summary>True when the window draws with the UI face: every font row of its own follows the UI.</summary>
    internal static bool FollowsUi(ChatWindow win) => win.FontPx <= 0 && win.Typeface.Length == 0 && win.Weight == 0 && win.Style == 0;

    private static void RequestSettingsFaces(float vw, float vh, out GlyphAtlas? body, out GlyphAtlas? small)
    {
        _winFaces.Vw = TextRig.ViewportW;
        _winFaces.Vh = TextRig.ViewportH;
        _settings.Panel.FitFacePx(vw, vh, Metrics.GameUiScale, out float bodyPx, out float smallPx);
        if (_panelPx > 0f && _panelPx != bodyPx && _panelPx != smallPx) TextRig.ReleaseFace(_panelPx, SettingsFaceOwner);
        if (_panelSmallPx > 0f && _panelSmallPx != _panelPx && _panelSmallPx != bodyPx && _panelSmallPx != smallPx) TextRig.ReleaseFace(_panelSmallPx, SettingsFaceOwner);
        _panelPx = bodyPx; _panelSmallPx = smallPx;
        TextRig.FacePair(_panelPx, _panelSmallPx, SettingsFaceOwner, out body, out small, out _);
    }

    /// <summary>Reconcile every chat window's custom face under <see cref="WindowFaceOwner"/> and release stale ones. Cold.</summary>
    private static void SyncWindowFaces()
    {
        if (!TextRig.Ready) return;
        _winFaces.Next.Clear();
        ChatWindow[]? wins = _layout?.Windows;
        if (wins != null)
            for (int i = 0; i < wins.Length; i++)
            {
                if (!FollowsUi(wins[i])) _winFaces.Next.Add((FaceName(wins[i]), WindowFacePx(wins[i])));
                if (HasCustomChromeScale(wins[i])) _winFaces.Next.Add(("", WindowChromePx(wins[i])));
            }
        _winFaces.Stale.Clear();
        foreach (var k in _winFaces.Held)
            if (!_winFaces.Next.Contains(k)) _winFaces.Stale.Add(k);
        foreach (var k in _winFaces.Stale)
        {
            if (k.Face.Length == 0) TextRig.ReleaseFace(k.Px, WindowFaceOwner);
            else TextRig.ReleaseFace(k.Face, k.Px, WindowFaceOwner);
            _winFaces.Held.Remove(k);
        }
        foreach (var (face, px) in _winFaces.Next)
        {
            GlyphAtlas? baked = face.Length == 0 ? TextRig.Face(px, WindowFaceOwner) : TextRig.Face(face, px, WindowFaceOwner);
            if (baked == null)
                _log?.Info($"[chat] window face {(face.Length == 0 ? "(ui)" : face)} @ {px}px refused; drawing with the UI face");
            else
                _winFaces.Held.Add((face, px));
        }
    }

    /// <summary>Reconcile custom window faces after a pick, closing or removing obsolete sizes. Cold.</summary>
    private static void EnsureFace(ChatWindow _) => SyncWindowFaces();

    private static RenderFrame BuildOneWindow(ChatWindow win, bool focused, GlyphAtlas atlas, int winIndex)
    {
        bool footer = focused && IsTyping && win.HasSendable && !win.ClickThrough;
        win.FooterVisible = footer;
        bool grip = (winIndex == _hoverIndex) || win.Dragging || _anyTabDrag;
        var frame = WindowRenderer.Build(win, focused ? _settings : _closedSettings, _store, WindowAtlas(win, atlas),
            footer, footer ? Edit.Text : "", footer ? Edit.Cursor : 0, grip,
            footer ? Edit.Selection : null, chrome: WindowChromeAtlas(win, atlas));
        frame.ApplyResidual = focused && win.AnimEnabled;
        frame.AboveNui = win.AboveNui;
        return frame;
    }

    /// <summary>Reset all per-session state at a module boundary (the gate's window-drop-to-zero edge, which fires
    /// on clean exit and disconnect alike). Order matters: the engine frees its portrait textures on module unload,
    /// so a cached <c>CAurTexture*</c> must be dropped first or it dangles into the next session and crashes when
    /// bound. Idempotent and zero-alloc -- safe to fire from the hot gate read on the transition frame.</summary>
    private static void ResetSession()
    {
        ChatRenderer.ClearSessionState();   // crash-critical: freed engine textures must not carry over
        ChatSkin.Rearm();                   // the next module's haks decide the native art again
        Dialog.DialogService.Close();       // drop any dialog left open by a mid-conversation disconnect
        _gmHour = -1;                        // drop the game clock: the next module re-anchors it
        // ponytail: racing a late-arriving ingest (disconnect teardown) can leave <=1 stale line; indices
        // stay in-bounds so it's memory-safe, just cosmetic. Add a lock only if the [chatthread] log proves
        // ingest really runs on a separate thread.
        _store.Clear();                     // cosmetic: no prior session's lines leak in
        if (IsTyping) ParkDraft();          // a disconnect mid-post keeps the post (chat.drafts)
        _typingTab = null;
        _completer.Reset();
        Edit.Clear();
        IsTyping = false;
        TypingSignal.Reset();               // session edge: drop the latch, never send (the connection is gone)
        KeyboardMode(false);                // drop any keyboard capture left from the old session
        _settings.Reset();                  // close + drop any half-owned press so no stray up gets eaten next session
        _editPress = _editDrag = false;     // likewise an edit-text press
        if (_layout != null) ResetLayoutForSession(_layout);
    }

    /// <summary>Reset per-session tab and window state across <paramref name="layout"/> at a module boundary:
    /// clears stale session <see cref="Tab.PlayerId"/>s (while preserving <see cref="Tab.PinnedName"/>), unread
    /// flags, scrollback, and channel memory so a recycled ID in the next session cannot leak into a pinned tab, and
    /// drops any press left held. Idempotent and zero-alloc.</summary>
    internal static void ResetLayoutForSession(ChatLayout layout)
    {
        layout.WorldPending = true;
        ChatWindow[] wins = layout.Windows;
        for (int wi = 0; wi < wins.Length; wi++)
        {
            ChatWindow w = wins[wi];
            w.CancelGrab();   // a press the old session never released is not this one's
            var wt = w.Tabs;
            for (int ti = 0; ti < wt.Count; ti++)
            {
                wt[ti].ScrollPx = 0f;
                wt[ti].PlayerId = null;
                wt[ti].Unread = false;
                wt[ti].SendChannel = null;
                wt[ti].StickyChannel = Channel.Talk;
            }
            w.SendChannel = Channel.Talk;
            w.ClampSendChannel();
            w.ChannelListOpen = false;
            w.Dirty = true;
            w.LastScroll = System.DateTime.MinValue;
        }
    }
}
