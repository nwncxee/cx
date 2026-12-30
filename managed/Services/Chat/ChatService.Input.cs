using System;
using System.Runtime.InteropServices;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Services.Chat.Render;
using CX.Ui;

namespace CX.Services.Chat;

/// <summary>The pointer side of the chatbox: press / release / motion / wheel routed from the framework Window, window
/// hit-testing and hover, the gear and portrait clicks, and window create / snap geometry.</summary>
public sealed unsafe partial class ChatService
{
    private static volatile int _lastMx, _lastMy;   // latest pointer pos, for wheel hit-testing
    private static bool _mdiag;                      // one-shot: log first click coords + rect
    private static int _hoverIndex = -1;             // window under the pointer (-1 = none), for grip visibility
    private static bool _anyTabDrag;                 // true while any window has an active tab drag

    /// <summary>A press in the edit text is ours until its release (<see cref="_editDrag"/>: the caret follows the
    /// pointer until then); the click counter tells a double / triple press by time and place.</summary>
    private static bool _editPress, _editDrag;
    private static int _clicks, _clickX, _clickY;
    private static long _clickAt;

    /// <summary>A second press within this long, and this near, is a double click (SDL's own default window).</summary>
    private const int DoubleClickMs = 500, ClickSlopPx = 4;

    /// <summary>Every chat window's rect but the one the gather leaves out (the <see cref="WindowSnap.Order.Chat"/>
    /// source <see cref="Initialize"/> registers).</summary>
    private static void WriteChatSnapRects(ref SnapRectSink sink)
    {
        ChatWindow[] wins = _layout?.Windows ?? System.Array.Empty<ChatWindow>();
        foreach (ChatWindow w in wins)
        {
            if (!ReferenceEquals(w, sink.Exclude)) sink.Add(w.X, w.Y, w.W, w.H);
            if (w.InputMode == InputMode.Bar && w.FooterVisible && !ReferenceEquals(_gameChat.Bar, sink.Exclude))
                sink.Add(w.BarRect.X, w.BarRect.Y, w.BarRect.W, w.BarRect.H);
        }
    }

    /// <summary>The framework Window mouse-button delegate: pointer press/release, true when it lands on any chat
    /// window so the WM shell consumes it instead of the 3D world. The focused window is checked first (it owns
    /// the typing strip and a channel list that can stack past its frame), then the rest in reverse draw order. A press that
    /// moves typing to another tab or window swaps the unsent lines (<c>chat.drafts</c>).</summary>
    public static bool OnMouseButton(bool down, int button, int x, int y)
    {
        if (down && VoiceMenu.Covers(x, y)) return false;
        bool consumed = MouseButton(down, button, x, y);
        if (down) SyncDraftTab();
        return consumed;
    }

    private static bool MouseButton(bool down, int button, int x, int y)
    {
        if (_layout == null || !GameGate.InGame || button != 1) return false;
        ChatWindow? fwin = _focused;
        if (fwin == null) return false;
        if (down && !_mdiag)
        {
            _mdiag = true;
            _log?.Info($"[chat] first click ({x},{y}) windows={_layout.Count}");
        }
        if (down)
        {
            // Settings window is modal and owned by the focused window.
            if (_settings.Open)
            {
                bool cs = _settings.MouseDown(x, y, fwin);
                if (FollowPick(_layout, _settings))
                {
                    fwin = _layout.Focused;
                    if (IsTyping) CloseChat(false);
                }
                if (_settings.CopyWindowRequested)
                {
                    _settings.CopyWindowRequested = false;
                    _settings.Reset();
                    CreateWindow(copyFrom: fwin);
                }
                if (_settings.CloseWindowRequested)
                {
                    int idx = _layout.FocusedIndex;
                    _settings.Reset();
                    if (IsTyping) CloseChat(false);
                    if (_layout.CloseWindow(idx)) { SyncWindowFaces(); SaveConfig(); _log?.Info($"[chat] window {idx} closed (settings)"); }
                    Rebuild(); return true;
                }
                if (_settings.CopyRequested >= 0)
                {
                    int src = _settings.CopyRequested;
                    _settings.CopyRequested = -1;
                    ChatWindow[] wins = _layout.Windows;
                    if ((uint)src < (uint)wins.Length)
                    {
                        fwin.CopySettingsFrom(wins[src]);
                        _settings.Layout(fwin);
                    }
                }
                if (_settings.LayoutPicked != SettingsWindow.GamePick.None)
                {
                    bool split = _settings.LayoutPicked == SettingsWindow.GamePick.Split;
                    _settings.Reset();
                    if (IsTyping) CloseChat(false);
                    UseGameLayout(split);
                    return true;
                }
                if (_settings.BarResetRequested) { _settings.BarResetRequested = false; ChatKnobs.InputPlacement.Reset(); _settings.Layout(fwin); }
                if (_settings.BarLockToggled)
                {
                    _settings.BarLockToggled = false;
                    ChatKnobs.InputLocked.Set(!ChatKnobs.InputLocked.V);
                    _settings.Layout(fwin);
                    DirtyAll();
                }
                // The shared knob and a window font pick apply here, on the input thread (the face bakes cold).
                if (_settings.TellOpenPicked >= 0) { ChatKnobs.TellOpen.Set(_settings.TellOpenPicked); _settings.TellOpenPicked = -1; }
                if (_settings.AnchorChanged)
                {
                    _settings.AnchorChanged = false;
                    fwin.CaptureAnchor(TextRig.ViewportW, TextRig.ViewportH);
                    SaveConfig();
                }
                if (_settings.FontChanged) { _settings.FontChanged = false; EnsureFace(fwin); }
                // TellsHere exclusivity — clear all other windows when one turns it on.
                if (_settings.TellsHereChanged)
                {
                    _settings.TellsHereChanged = false;
                    ChatWindow[] wins = _layout.Windows;
                    for (int i = 0; i < wins.Length; i++)
                        if (wins[i] != fwin) wins[i].TellsHere = false;
                }
                DirtyAll(); SyncFieldKeyboard();
                if (IsTyping && (!fwin.HasSendable || fwin.ClickThrough)) CloseChat(false);
                Rebuild(); return cs;
            }
            if (EditPress(fwin, x, y) || StripPress(x, y)) return true;
            // Check focused first: it owns the strip and a channel list that can stack past its frame.
            if (DownOnWindow(_layout.FocusedIndex, x, y)) return true;
            int hit = FocusAt(_layout, x, y);
            if (hit < 0) return false;
            if (!DownOnWindow(hit, x, y)) Rebuild();
            return true;
        }
        // Up: an edit-text press, then settings, then tab-drag cross-window drop, then generic grabs.
        if (_editPress) { _editPress = _editDrag = false; return true; }
        if (_gameChat.Bar.Release(x, y)) { PlaceBar(_layout.Main); Rebuild(); return true; }
        if (_settings.MouseUp())
        {
            if (_settings.FontChanged && _focused != null) { _settings.FontChanged = false; EnsureFace(_focused); }
            SaveConfig(); Rebuild(); return true;
        }
        // Cross-window tab drop: resolve before MouseUp clears the grab state.
        for (int i = 0; i < _layout.Count; i++)
        {
            ChatWindow src = _layout.Windows[i];
            if (!src.TabDragActive) continue;
            // Scan other windows in reverse draw order for a drop target.
            for (int j = _layout.Count - 1; j >= 0; j--)
            {
                if (j == i) continue;
                int dp = _layout.Windows[j].TabBarDropIndex(x, y);
                if (dp < 0) continue;
                if (_layout.TransferTab(i, src.ActiveTab, j, dp))
                {
                    _layout.FocusedIndex = j;
                    _layout.Windows[j].SelectTab(dp);
                    if (IsTyping && !_layout.Windows[j].HasSendable) CloseChat(false);
                }
                break;
            }
            src.MouseUp(x, y);
            _anyTabDrag = false;
            DirtyAll();   // every window drew its header as a drop target
            SaveConfig(); Rebuild();
            return true;
        }
        for (int i = 0; i < _layout.Count; i++)
        {
            ChatWindow w = _layout.Windows[i];
            bool wasPlacing = w.Placing;
            bool cu = w.MouseUp(x, y);
            if (cu)
            {
                if (wasPlacing) w.CaptureAnchor(TextRig.ViewportW, TextRig.ViewportH);
                SaveConfig(); Rebuild(); return true;
            }
        }
        return false;
    }

    /// <summary>The chatbox's focus-lost (the game window lost focus, minimised or hid): an edit-text press and every chat
    /// window's move, resize, tab or scrollbar drag end where they are, with no release -- the pointer grab is gone, so
    /// the window would otherwise follow the pointer back in -- and a move, resize or tab move is saved, as its release
    /// would have saved it; the chat settings window's slider drag or move stops the same way and is saved; then the
    /// typing line and a settings field edit close as before.</summary>
    private static void OnChatFocusLost()
    {
        bool held = _editPress || _anyTabDrag;
        _editPress = _editDrag = false;
        _anyTabDrag = false;
        bool settingsHeld = _settings.Panel.SliderDragging || _settings.Panel.Moving;
        _settings.Panel.CancelDrags();
        if (settingsHeld) { SaveConfig(); held = true; }
        held |= _gameChat.Bar.Cancel();
        if (_layout != null)
        {
            float vpW = TextRig.ViewportW, vpH = TextRig.ViewportH;
            ChatWindow[] wins = _layout.Windows;
            for (int i = 0; i < wins.Length; i++)
                if (wins[i].Placing) wins[i].CaptureAnchor(vpW, vpH);
            if (CancelPointer(_layout, out bool grabbed)) SaveConfig();
            held |= grabbed;
        }
        if (held) Rebuild();
        CancelActiveInputOnFocusLost();
    }

    /// <summary>Drops every window's press in progress (<see cref="ChatWindow.CancelGrab"/>); true when one was moved,
    /// resized or had its tabs reordered. <paramref name="any"/>: some window held a grab.</summary>
    internal static bool CancelPointer(ChatLayout layout, out bool any)
    {
        bool placed = false;
        any = false;
        ChatWindow[] wins = layout.Windows;
        for (int i = 0; i < wins.Length; i++)
        {
            any |= wins[i].Dragging;
            placed |= wins[i].CancelGrab();
        }
        return placed;
    }

    /// <summary>A press over a window other than the focused one focuses it; its index, or -1 when the press is over
    /// the focused window or none.</summary>
    internal static int FocusAt(ChatLayout layout, float x, float y)
    {
        int hit = layout.WindowAt(x, y);
        if (hit < 0 || hit == layout.FocusedIndex) return -1;
        layout.FocusedIndex = hit;
        return hit;
    }

    /// <summary>The settings panel's window list switched windows: focus the picked one, so every later press edits
    /// it. True when it did.</summary>
    internal static bool FollowPick(ChatLayout layout, SettingsWindow settings)
    {
        if (settings.WindowPicked < 0) return false;
        layout.FocusedIndex = settings.WindowPicked;
        settings.WindowPicked = -1;
        return true;
    }

    /// <summary>A press in the typing window's edit text (<c>chat.mouse</c>): place the caret (Shift extends the
    /// selection) and follow the pointer until release; a double press selects the word, a triple the line.</summary>
    private static bool EditPress(ChatWindow win, int x, int y)
    {
        if (!IsTyping || !ChatKnobs.Mouse.V || !win.FooterVisible || win.ChannelListOpen
            || !InputStripLayout.InEditArea(win, x, y) || TextRig.Atlas is not GlyphAtlas atlas) return false;
        long now = System.Diagnostics.Stopwatch.GetTimestamp();
        bool again = Math.Abs(x - _clickX) <= ClickSlopPx && Math.Abs(y - _clickY) <= ClickSlopPx
                     && System.Diagnostics.Stopwatch.GetElapsedTime(_clickAt, now).TotalMilliseconds <= DoubleClickMs;
        _clicks = again ? _clicks % 3 + 1 : 1;
        _clickAt = now; _clickX = x; _clickY = y;
        string text = Edit.Text;
        GlyphAtlas chrome = WindowChromeAtlas(win, atlas);
        if (_clicks == 1)
        {
            bool shift = EngineFn.SdlGetModState != null && (EngineFn.SdlGetModState() & SdlKeymod.Shift) != 0;
            Edit.SetCaret(InputStripLayout.HitTest(win, chrome, text, x), shift);
            _editDrag = true;
        }
        else if (_clicks == 2) Edit.SelectWordAt(InputStripLayout.HitTest(win, chrome, text, x, charUnder: true));
        else Edit.SelectAll();
        _editPress = true;
        _completer.Reset();
        Rebuild();
        return true;
    }

    /// <summary>Press dispatch on a single window: the [⚙] then ChatWindow.MouseDown. Focuses and returns true if consumed.</summary>
    private static bool DownOnWindow(int index, int x, int y)
    {
        ChatWindow win = _layout!.Windows[index];
        if (win.ClickThrough) return false;
        if (win.OverGear(x, y))
        {
            UiSound.PlayButton();
            _layout.FocusedIndex = index;
            win.ChannelListOpen = false;
            float vw = TextRig.ViewportW > 0 ? TextRig.ViewportW : 1280f;
            float vh = TextRig.ViewportH > 0 ? TextRig.ViewportH : 720f;
            RequestSettingsFaces(vw, vh, out GlyphAtlas? body, out GlyphAtlas? small);
            _settings.OpenAt(win, vw, vh, _panelPx, body, small,
                             winIndex: index, windows: _layout.Windows);
            Rebuild(); return true;
        }
        // Portrait click: intercept before ChatWindow.MouseDown (which would consume it as a body no-op).
        if (TryPortraitClick(win, index, x, y)) return true;
        bool cd = win.MouseDown(x, y);
        if (cd)
        {
            _layout.FocusedIndex = index;
            if (IsTyping && !win.HasSendable) LeaveLine();
            Rebuild();
        }
        return cd;
    }

    /// <summary>Portrait click → tell flow: the line's sender (<see cref="TellTarget.OfLine"/>) gets the Tell
    /// entry path, a pinned tab or the <c>/tp "Player" </c> prefill vanilla's own portrait click writes.
    /// Returns true if the click landed on a portrait and was consumed.</summary>
    private static bool TryPortraitClick(ChatWindow win, int winIndex, int x, int y)
    {
        PortraitHit[] ph = win.PortraitHits;
        for (int i = 0; i < ph.Length; i++)
        {
            var h = ph[i];
            if (h.TipOnly) continue;
            if (x >= h.X && x < h.X + h.W && y >= h.Y && y < h.Y + h.H)
            {
                (string? name, uint? pid) = TellTarget.OfLine(h.Speaker, h.PlayerId, _playerResolver);
                if (name != null)
                {
                    _layout!.FocusedIndex = winIndex;
                    if (pid is uint live && _playerResolver?.CreatureOf(live) is uint creature)
                        NotifyGuiEvent(GuiEventChatLogPortrait, 0, creature);
                    StartTellTo(name, pid, nameIsPlayer: true);
                }
                else _log?.Info($"[chat] portrait click: pid=0x{h.PlayerId:x} names no player (roster {_playerResolver?.OnlineNames().Count ?? -1})");
                return true;
            }
        }
        return false;
    }

    /// <summary>Open a new window: <paramref name="copyFrom"/>'s look (the panel's "Copy this window") or the
    /// defaults (<c>/newwin</c>), one All tab, offset from Main, and focus it.</summary>
    private static void CreateWindow(ChatWindow? copyFrom = null)
    {
        if (_layout == null) return;
        ChatWindow win = WindowNearMain(new Tab("All", 0xffffffff));
        if (copyFrom != null) { win.CopySettingsFrom(copyFrom); EnsureFace(win); }
        if (_layout.AddWindow(win) == null)
        {
            _log?.Info("[chat] new window: cap reached");
            return;
        }
        _layout.FocusedIndex = _layout.Count - 1;
        if (TextRig.ViewportW > 0 && TextRig.ViewportH > 0)
            win.CaptureAnchor(TextRig.ViewportW, TextRig.ViewportH);
        SaveConfig();
        _log?.Info($"[chat] window {_layout.Count - 1} created");
        Rebuild();
    }

    /// <summary>Pointer motion. Consumed (true) only while dragging/resizing; also tracks hover grips.
    /// Only rebuilds when a drag is active or the hover target changes (avoids a full re-wrap on every
    /// mouse-poll event).</summary>
    public static bool OnMouseMotion(int x, int y)
    {
        _lastMx = x; _lastMy = y;
        if (_layout == null || !GameGate.InGame) return false;
        if (_editDrag && IsTyping && TextRig.Atlas is GlyphAtlas ea)
        {
            Edit.SetCaret(InputStripLayout.HitTest(_layout.Focused, WindowChromeAtlas(_layout.Focused, ea), Edit.Text, x), true);
            Rebuild();
            return true;
        }
        if (_settings.Open && _focused != null)
        {
            // The panel draws itself from live state every frame (no rebuild for a move or a hover); only a
            // slider drag changes the window's look, which the frames carry.
            if (_settings.MouseMove(x, y, _focused) && _settings.Panel.SliderDragging) { DirtyAll(); Rebuild(); }
            return true;
        }
        ChatWindow[] wins = _layout.Windows;
        if (_gameChat.Bar.Active)
        {
            _gameChat.Bar.Motion(x, y);
            PlaceBar(wins[0]);
            Rebuild();
            return true;
        }
        bool consumed = false;
        for (int i = 0; i < wins.Length; i++)
        {
            if (wins[i].MouseMove(x, y)) consumed = true;
            if (wins[i].ScrollDragging) wins[i].LastScroll = System.DateTime.UtcNow;
        }
        // Topmost window under the pointer (reverse draw order = focused last = checked first).
        // During a tab drag, don't let the source's Dragging pin the hover -- the pointer may be over
        // a target window whose header must stay visible for the drop.
        int newHover = -1;
        int fi = _layout.FocusedIndex;
        bool tabDrag = false;
        for (int i = 0; i < wins.Length; i++) if (wins[i].TabDragActive) { tabDrag = true; break; }
        _anyTabDrag = tabDrag;
        bool fiDrag = (uint)fi < (uint)wins.Length && wins[fi].Dragging && !wins[fi].TabDragActive;
        if ((uint)fi < (uint)wins.Length && (wins[fi].TakesPointer(x, y) || fiDrag)) newHover = fi;
        else for (int i = wins.Length - 1; i >= 0; i--)
            if (wins[i].TakesPointer(x, y) || (wins[i].Dragging && !wins[i].TabDragActive)) { newHover = i; break; }
        // Portrait hover: hit-test the topmost window's portrait rects for a highlight.
        int oldPortraitHover = -1;
        int newPortraitHover = -1;
        if (newHover >= 0 && (uint)newHover < (uint)wins.Length)
        {
            oldPortraitHover = wins[newHover].HoveredPortrait;
            PortraitHit[] ph = wins[newHover].PortraitHits;
            for (int i = 0; i < ph.Length; i++)
            {
                var h = ph[i];
                if (x >= h.X && x < h.X + h.W && y >= h.Y && y < h.Y + h.H) { newPortraitHover = i; break; }
            }
            wins[newHover].HoveredPortrait = newPortraitHover;
        }
        // Clear hover on the window we left (if different).
        if (_hoverIndex >= 0 && _hoverIndex != newHover && (uint)_hoverIndex < (uint)wins.Length)
            wins[_hoverIndex].HoveredPortrait = -1;
        bool hoverChanged = newHover != _hoverIndex || newPortraitHover != oldPortraitHover;
        System.DateTime hnow = System.DateTime.UtcNow;
        for (int i = 0; i < wins.Length; i++)
            if (wins[i].SetHoverTab(i == newHover ? x : float.NaN, y, hnow) | wins[i].TrackStrip(newHover <= 0 ? x : float.NaN, y))
            { wins[i].Dirty = true; hoverChanged = true; }
        if (consumed || hoverChanged)
        {
            // Mark the windows that actually changed dirty.
            if (consumed) wins[fi].Dirty = true;   // the dragging window IS focused (press focuses before grab)
            if (hoverChanged)
            {
                if (newHover >= 0 && (uint)newHover < (uint)wins.Length) wins[newHover].Dirty = true;
                if (_hoverIndex >= 0 && (uint)_hoverIndex < (uint)wins.Length) wins[_hoverIndex].Dirty = true;
            }
            if (tabDrag) DirtyAll();   // tab drag needs all headers for drop targets
            _hoverIndex = newHover;
            Rebuild();
        }
        return consumed;
    }

    /// <summary>Lines a wheel notch scrolls.</summary>
    private const float WheelLines = 3f;

    /// <summary>Wheel notch. Consumed (and scrolls) only when the pointer is over a chat window. Routes
    /// to the hovered window (not necessarily focused). Scrolling on the focused window eases the residual;
    /// on others it snaps.</summary>
    public static bool OnMouseWheel(int dy)
    {
        if (_layout == null || !GameGate.InGame || VoiceMenu.Covers(_lastMx, _lastMy)) return false;
        if (_settings.Open) { _settings.MouseWheel(dy); return true; }   // the panel / its open list scrolls; it draws itself
        GlyphAtlas? atlas = TextRig.Atlas;
        int hitIdx = Wheel(_layout, _lastMx, _lastMy, dy, w => atlas == null ? 0f : WindowAtlas(w, atlas).LineHeight, out float applied);
        if (hitIdx < 0) return false;
        Rebuild();
        if (applied != 0f && hitIdx == _layout.FocusedIndex && UiMotion.SmoothScroll) ChatAnim.AddResidual(-applied);
        return true;
    }

    /// <summary>Scroll the topmost window that takes the pointer at (<paramref name="x"/>, <paramref name="y"/>) by
    /// <paramref name="dy"/> notches of its own line height, resetting its fade clock; its index, or -1 when the
    /// wheel belongs to the game. <paramref name="applied"/> is the px it moved.</summary>
    internal static int Wheel(ChatLayout layout, float x, float y, int dy, Func<ChatWindow, float> lineH, out float applied)
    {
        applied = 0f;
        int i = layout.WindowAt(x, y);
        if (i < 0) return -1;
        ChatWindow hit = layout.Windows[i];
        float before = hit.Active.ScrollPx;
        hit.ScrollByPx(dy * WheelLines * lineH(hit));
        hit.Dirty = true;
        hit.LastScroll = DateTime.UtcNow;
        applied = hit.Active.ScrollPx - before;
        return i;
    }

    /// <summary>True while a chat popup on <paramref name="above"/>'s side of NUI is up: a window's channel list, or a
    /// dropdown or tooltip of the chat settings panel.</summary>
    private static bool PopupOpen(bool above)
    {
        if (_layout == null || !GameGate.InGame) return false;
        if ((_settings.Panel.Drop.Open || _settings.Panel.Tip.Alpha > 0f) && SettingsAbove() == above) return true;
        ChatWindow[] wins = _layout.Windows;
        for (int i = 0; i < wins.Length; i++)
            if (wins[i].ChannelListOpen && wins[i].AboveNui == above) return true;
        return false;
    }

    /// <summary>True when (<paramref name="x"/>, <paramref name="y"/>) is over a chat UI element on <paramref name="above"/>'s
    /// side of NUI: window frames, input strips, open channel dropdowns, or the settings panel.</summary>
    private static bool MouseOverUi(int x, int y, bool above)
    {
        if (_layout == null || !GameGate.InGame) return false;
        if (_settings.Open && SettingsAbove() == above && _settings.Contains(x, y)) return true;
        ChatWindow[] wins = _layout.Windows;
        for (int i = 0; i < wins.Length; i++)
            if (wins[i].AboveNui == above && wins[i].HitTestFull(x, y)) return true;
        return false;
    }
}
