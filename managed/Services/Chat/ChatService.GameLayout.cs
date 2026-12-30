using System;
using System.Collections.Generic;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Services.Chat.Render;
using CX.Ui;

namespace CX.Services.Chat;

/// <summary>The chat in the game's own layout: what a player who never set up their chat has, in CX's look. It sits where the
/// game's multiplayer chat would at any scale and resolution, talk on the left and the log on the right, and saves nothing
/// until something is changed. Also the input line that is a bar of its own.</summary>
public sealed unsafe partial class ChatService
{
    /// <summary>What the game shows in the left half of its split chat, the talk. The right one gets everything else, so no
    /// message is in neither.</summary>
    internal const uint GameTalkMask = 0x74f, GameLogMask = ~GameTalkMask;   // not-an-offset: chat channel masks

    private sealed class GameLayoutState
    {
        public readonly ChatInputBar Bar = new();
        /// <summary>The heights the player dragged the game's own chat to, in GUI px (0 = never).</summary>
        public float MainH, RightH;
        public int FontPx;
    }
    private static readonly GameLayoutState _gameChat = new();

    /// <summary>What a player has who changed nothing: two windows in CX's look, where the game's multiplayer chat has its
    /// halves.</summary>
    private static ChatLayout DefaultLayout(bool persists = false)
    {
        ChatLayout layout = GameLayout(split: true, look: false, persists);
        layout.Untouched = true;
        return layout;
    }

    /// <summary>CX's windows where the game has its chat: one with everything, or talk and log side by side, in the game's look
    /// or in CX's.</summary>
    internal static ChatLayout GameLayout(bool split, bool look = true, bool persists = false)
    {
        var layout = new ChatLayout(split ? GameWindow(ChatPane.Left, look, new Tab("Chat", GameTalkMask))
                                          : GameWindow(ChatPane.Whole, look, new Tab("All", uint.MaxValue))) { Persists = persists };
        layout.Main.InputMode = InputMode.Bar;
        if (split) layout.AddWindow(GameWindow(ChatPane.Right, look, new Tab("Log", GameLogMask)));
        return layout;
    }

    private static ChatWindow GameWindow(ChatPane pane, bool look, Tab tab)
    {
        CxRect r = RustHost.ChatStockWindow(1920f, 1080f, 1f, pane, 0f);   // any screen: the first frame puts it on the real one
        return new ChatWindow(r.X, r.Y, r.W, r.H, [tab])
        {
            GameLook = look, Pane = pane, Typeface = FontRegistry.ChatName, AnimEnabled = false,
            Toggles = ChatToggle.MessageBody | ChatToggle.Portrait, BgOpacity = look ? ChatWindow.GameBgOpacity : ChatWindow.DefaultBgOpacity,
        };
    }

    /// <summary>The layout saved windows give: the default for a player with none, and for one whose windows are CX's former
    /// default they never changed; else what was saved.</summary>
    internal static ChatLayout LayoutOf(IReadOnlyList<KeyValuePair<string, string>> saved, bool persists = false)
    {
        if (saved.Count == 0 || RustHost.ChatIsOldDefault(Lines(saved))) return DefaultLayout(persists);
        var layout = new ChatLayout(new ChatWindow(ChatWindow.DefaultX, ChatWindow.DefaultY, ChatWindow.DefaultW, ChatWindow.DefaultH,
            [new Tab("All", uint.MaxValue)])) { Persists = persists };
        ChatConfig config = ChatConfig.From(saved);
        ApplyConfig(layout, config);
        if (config.RetiredColorKeys > 0)
            _log?.Info($"[chat] {config.RetiredColorKeys} retired per-window colour key(s) in cx.cfg ignored "
                     + "-- chat follows the shared look (ui.look / ui.palette); they leave the file on the next save");
        return layout;
    }

    /// <summary>What to save for <paramref name="layout"/>: nothing while it is the default with nothing changed.</summary>
    internal static List<KeyValuePair<string, string>> SavedPairs(ChatLayout layout)
    {
        List<KeyValuePair<string, string>> now = BuildConfig(layout).Pairs();
        if (layout.Untouched)
        {
            if (RustHost.ChatSameSetup(Lines(now), Lines(BuildConfig(DefaultLayout()).Pairs()))) return [];
            layout.Untouched = false;
        }
        return now;
    }

    private static string Lines(IReadOnlyList<KeyValuePair<string, string>> pairs)
    {
        var sb = new StringBuilder();
        for (int i = 0; i < pairs.Count; i++) sb.Append(pairs[i].Key).Append('=').Append(pairs[i].Value).Append('\n');
        return sb.ToString();
    }

    /// <summary>Reads the heights the player dragged the game's own chat to. Once per session: it cannot change while CX's
    /// chat stands in for it.</summary>
    private static void ReadGameChatHeights()
    {
        double main = 0, right = 0;
        StockConfig.TryGetDouble("ui.chat.pane.primary.height"u8, ref main);
        StockConfig.TryGetDouble("ui.chat.pane.secondary.height"u8, ref right);
        _gameChat.MainH = RustHost.ChatSavedHeight((float)main);
        _gameChat.RightH = RustHost.ChatSavedHeight((float)right);
    }

    /// <summary>Per frame in game: every window takes its place on this screen, and the input bar its own. Allocates nothing
    /// unless something moved.</summary>
    private static void SyncViewportAnchors()
    {
        float vpW = TextRig.ViewportW, vpH = TextRig.ViewportH;
        if (_layout == null || vpW <= 0f || vpH <= 0f) return;
        if (_gameChat.FontPx != FontRegistry.StockChatPx)
        {
            _gameChat.FontPx = FontRegistry.StockChatPx;
            SyncWindowFaces();
            DirtyAll();
            _ingest.Pending = true;
        }
        ChatWindow[] wins = _layout.Windows;
        ChatWindow main = wins[0];
        float lift = Quickbar.QuickbarService.ChatLift(vpW, vpH, main.GameScale);
        float up = lift + main.StripRise(vpW, vpH);
        for (int i = 0; i < wins.Length; i++)
            if (wins[i].Pane is ChatPane pane ? wins[i].Follow(vpW, vpH, pane == ChatPane.Right ? _gameChat.RightH : _gameChat.MainH, up)
                                              : wins[i].ApplyViewport(vpW, vpH))
                _ingest.Pending = true;
        if (main.InputMode != InputMode.Bar) return;
        main.Lifted = lift > 0f;
        _gameChat.Bar.Sync(vpW, vpH, main.StripScale, main.BarHome(vpW, vpH, lift));
        PlaceBar(main);
    }

    /// <summary>Hands the bar's place to the window that draws it.</summary>
    private static void PlaceBar(ChatWindow main)
    {
        CxRect was = main.BarRect, now = _gameChat.Bar.Rect;
        if (was.X == now.X && was.Y == now.Y && was.W == now.W && was.H == now.H) return;
        main.BarRect = now;
        main.Dirty = true;
        _ingest.Pending = true;
    }

    /// <summary>Puts <paramref name="fresh"/> in the place of the present windows, dropping any drag, typed line or open gear
    /// panel that points at the old ones; the open tells move into its Main window.</summary>
    private static void Adopt(ChatLayout fresh)
    {
        if (_layout is not ChatLayout old) return;
        CloseActiveInput();
        CancelPointer(old, out _);
        _gameChat.Bar.Cancel();
        _editPress = _editDrag = _anyTabDrag = false;
        _hoverIndex = -1;
        _settings.Reset();
        TakeOver(old, fresh);
        _layout = fresh;
        SyncWindowFaces();
        DirtyAll();
        Rebuild();
    }

    /// <summary>Moves the open tells of <paramref name="old"/> into <paramref name="fresh"/>'s Main window, still tied to the
    /// server they came from.</summary>
    private static void TakeOver(ChatLayout old, ChatLayout fresh)
    {
        foreach (ChatWindow win in old.Windows)
            foreach (Tab tab in win.Tabs)
                if (tab.Ephemeral) fresh.Main.AddTab(tab);
        if (old.World is string world) fresh.EnterWorld(world);
        fresh.WorldPending = old.WorldPending;
    }

    /// <summary>The gear panel's two ways to the game's layout, two windows or one, in the look Main has now and with the input
    /// line back in its place.</summary>
    private static void UseGameLayout(bool split)
    {
        bool look = _layout is { Main.GameLook: true };
        ChatLayout game = split && !look ? DefaultLayout(persists: true) : GameLayout(split, look, persists: true);
        ChatKnobs.InputPlacement.Reset();
        Adopt(game);
        SaveConfig();
        _log?.Info($"[chat] the game's layout{(split ? ", split" : "")}");
    }

    /// <summary>The setup's "Put all windows back": what a new player has, also while the game's chat is up or before CX's
    /// takes its place.</summary>
    internal static void PutBack()
    {
        ChatKnobs.InputPlacement.Reset();
        ChatKnobs.VoicePlacement.Reset();
        ChatKnobs.Windows.Replace([]);
        ReloadConfig(SetupParts.Chat);
    }

    /// <summary>A new window with <paramref name="tab"/>, a step from Main, or above a Main that is where the game has its chat
    /// or as low as it, and in Main's look.</summary>
    private static ChatWindow WindowNearMain(Tab tab)
    {
        ChatWindow main = _layout!.Main;
        float offset = _layout.Count * 30f;
        if (!main.GameLook && main.Pane == null) return new ChatWindow(main.X + offset, main.Y + offset, main.W, main.H, [tab]);
        float h = main.GameLook ? main.Sizes.Window : main.WinMinH;
        var win = new ChatWindow(main.X, Math.Max(0f, main.Y - _layout.Count * (h + main.WinTabBarH)), main.W, h, [tab]);
        win.CopySettingsFrom(main);
        return win;
    }

    // ---- the input line that always shows ----

    /// <summary>A press on Main's input line while nobody types in it: the bar's handles move it, its text opens for typing
    /// there, its channel button opens the list alone, as in the game.</summary>
    private static bool StripPress(int x, int y)
    {
        ChatWindow main = _layout!.Main;
        if (main.InputMode == InputMode.Typing || main.ChannelListOpen || _layout.WindowAt(x, y) > 0 || main.GripOverStrip(x, y)) return false;
        ChatStripZone zone = main.StripZoneAt(x, y);
        if (zone is ChatStripZone.Move or ChatStripZone.Width) return _gameChat.Bar.Press(zone, x, y);
        if (zone == ChatStripZone.None || (IsTyping && _layout.FocusedIndex == 0)) return false;
        if (IsTyping) LeaveLine();   // in another window
        _editPress = true;   // the release is ours too
        if (zone == ChatStripZone.Button)
        {
            _layout.FocusedIndex = 0;
            main.ChannelListOpen = true;
            UiSound.PlayButton();
            Rebuild();
            return true;
        }
        Open();
        if (IsTyping) EditPress(main, x, y);
        return true;
    }

    /// <summary>Closes a channel list that is open while nobody types; false when there is none on
    /// <paramref name="above"/>'s side of NUI (null: on either).</summary>
    private static bool CloseIdleList(bool? above = null)
    {
        if (IsTyping || _layout == null) return false;
        bool any = false;
        foreach (ChatWindow w in _layout.Windows)
        {
            if (!w.ChannelListOpen || (above is bool side && w.AboveNui != side)) continue;
            w.ChannelListOpen = false;
            w.Dirty = any = true;
        }
        if (any) Rebuild();
        return any;
    }

    /// <summary>Every left press, before it is routed: one outside the chat closes a channel list and leaves an input line
    /// that always shows, its text still in it, and goes on to whatever it landed on.</summary>
    internal static void NotePress(int x, int y)
    {
        if (_layout == null || MouseOverUi(x, y, false) || MouseOverUi(x, y, true) || VoiceMenu.Covers(x, y)) return;
        if (!IsTyping) CloseIdleList();
        else if (AlwaysShows(_layout.Focused)) LeaveLine();
    }

    private static bool AlwaysShows(ChatWindow win) => win.InputMode != InputMode.Typing;

    /// <summary>Stops typing and keeps the text: in a line that always shows it stays in sight, whatever
    /// <c>chat.drafts</c> says.</summary>
    private static void LeaveLine()
    {
        if (_layout != null && AlwaysShows(_layout.Main) && _typingTab is { Draft.Length: 0 } tab) tab.Draft = Edit.Text;
        CloseChat(false);
    }

    /// <summary>The face the window's input line draws and hit-tests with: the game's chat font on a game-style line, else the
    /// window's chrome face.</summary>
    private static GlyphAtlas StripAtlas(ChatWindow win, GlyphAtlas atlas)
        => win.StripIsGame ? TextRig.BakedFace(StripFace, StockFacePx(win)) ?? atlas : WindowChromeAtlas(win, atlas);

    private static string StripFace => FontRegistry.UiFace(FontRegistry.ChatName, 0, 0);

    private static float StockFacePx(ChatWindow win) => Math.Clamp(MathF.Round(FontRegistry.StockChatPx * win.GameScale), TextRig.MinFontPx, 72f);
}
