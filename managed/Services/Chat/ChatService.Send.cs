using System;
using System.Runtime.InteropServices;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Services.Chat.Render;
using CX.Ui;

namespace CX.Services.Chat;

/// <summary>The wire side of the chatbox: the vanilla SendPlayerToServerChat_* senders, the chat-bar focus notify, local
/// echo, the player roster resolver and the Tell entry / auto-open routing that leans on it.</summary>
public sealed unsafe partial class ChatService
{
    private static IPlayerResolver? _playerResolver;

    /// <summary>Native player roster resolver over CClientExoApp::GetPlayerByCreatureName (what <c>/t</c> names)
    /// and GetPlayerByPlayerName (what <c>/tp</c> names); reads the player ID at CNWCPlayer+0x8. Tell pins are
    /// PLAYER names (<see cref="PlayerNameOf"/>): the player list, nameplates, portraits and incoming tells each
    /// reach a roster entry their own way and pin under its player name, so they share one name space and two
    /// players with one character name never share a tab. Cold.</summary>
    // ponytail: exact-case match (engine strcmp); own roster walk (+0x38/+0x40) with case-folding if players trip
    private sealed class NativePlayerResolver : IPlayerResolver
    {
        private readonly GetPlayerByPlayerNameFn _getByName;
        private readonly GetPlayerByCreatureNameFn _getByCreatureName;

        public NativePlayerResolver(GetPlayerByPlayerNameFn getByName,
                                    GetPlayerByCreatureNameFn getByCreatureName)
        { _getByName = getByName; _getByCreatureName = getByCreatureName; }

        private static IntPtr App() => PlayerIdentity.App();

        public uint? Resolve(string name)
        {
            IntPtr app = App();
            if (app == IntPtr.Zero) return null;
            IntPtr exo = Native.NewExoString(name);
            try
            {
                IntPtr player = _getByCreatureName != null ? _getByCreatureName(app, exo) : IntPtr.Zero;
                if (player == IntPtr.Zero) return null;
                uint id = new CNWCPlayer(player).PlayerId;
                return id == 0xffffffff ? null : id;
            }
            finally { Native.FreeExoString(exo); }
        }

        public uint? PartyObjectOf(string characterName)
        {
            IntPtr app = App();
            if (app == IntPtr.Zero || _getByCreatureName == null) return null;
            IntPtr exo = Native.NewExoString(characterName);
            try
            {
                IntPtr player = _getByCreatureName(app, exo);
                if (player == IntPtr.Zero) return null;
                var p = new CNWCPlayer(player);
                return p.PlayerId == 0xffffffff ? null : p.PartyObjectId;
            }
            finally { Native.FreeExoString(exo); }
        }

        public uint? ResolvePlayer(string playerName)
        {
            IntPtr app = App();
            if (app == IntPtr.Zero || _getByName == null) return null;
            IntPtr exo = Native.NewExoString(playerName);
            try
            {
                IntPtr player = _getByName(app, exo);
                if (player == IntPtr.Zero) return null;
                uint id = new CNWCPlayer(player).PlayerId;
                return id == 0xffffffff ? null : id;
            }
            finally { Native.FreeExoString(exo); }
        }

        public uint? PlayerOfCreature(uint creatureId)
        {
            if (creatureId == 0) return null;
            foreach (CNWCPlayer player in Roster())
                if (player.CreatureId == creatureId) { uint id = player.PlayerId; return id == 0xffffffff ? null : id; }
            return null;
        }

        public uint? CreatureOf(uint playerId)
        {
            foreach (CNWCPlayer player in Roster())
                if (player.PlayerId == playerId) return player.CreatureId;
            return null;
        }

        /// <summary>Read the character name for an ingest PlayerId (+0x8), or null if the player is gone.</summary>
        public string? NameOf(uint playerId)
        {
            foreach (CNWCPlayer player in Roster())
                if (player.PlayerId == playerId) return CharacterName(player);
            return null;
        }

        /// <summary>Read the player (account) name for an ingest PlayerId (+0x8), or null if the player is gone.</summary>
        public string? PlayerNameOf(uint playerId)
        {
            foreach (CNWCPlayer player in Roster())
                if (player.PlayerId == playerId) return Latin1(player.PlayerName, player.PlayerNameLen);
            return null;
        }

        public IReadOnlyList<string> OnlineNames()
        {
            var names = new List<string>();
            foreach (CNWCPlayer player in Roster())
                if (CharacterName(player) is string n) names.Add(n);
            return names;
        }

        /// <summary>The live roster's non-null entries; empty off-module or when the count is implausible.</summary>
        private static List<CNWCPlayer> Roster()
        {
            var list = new List<CNWCPlayer>();
            IntPtr app = App();
            if (app == IntPtr.Zero) return list;
            CClientExoAppInternal intern = new CClientExoApp(app).Internal;
            if (intern.IsNull) return list;
            IntPtr listBase = intern.Players;
            int count = intern.PlayerCount;
            if (listBase == IntPtr.Zero || count <= 0 || count > PlayerIdentity.MaxPlayers) return list;
            var players = new ReadOnlySpan<IntPtr>((void*)listBase, count);
            for (int i = 0; i < count; i++)
            {
                var player = new CNWCPlayer(players[i]);
                if (!player.IsNull) list.Add(player);
            }
            return list;
        }

        /// <summary>A roster entry's character name, or null when unset.</summary>
        private static string? CharacterName(CNWCPlayer player) => Latin1(player.CreatureName, player.CreatureNameLen);

        /// <summary>A CExoString's bytes as text (Latin1: char == source byte), or null when unset or implausibly long.</summary>
        private static string? Latin1(IntPtr buf, uint len)
        {
            if (buf == IntPtr.Zero || len == 0 || len > 128) return null;
            return Encoding.Latin1.GetString(new ReadOnlySpan<byte>((void*)buf, (int)len));
        }

        /// <summary>The local player's ingest-space playerId, from the shared roster walk. Cold (ingest: tells and desktop notifications).</summary>
        public uint? LocalIngestId()
        {
            IntPtr player = PlayerIdentity.LocalPlayer();
            return player == IntPtr.Zero ? null : new CNWCPlayer(player).PlayerId;
        }
    }

    /// <summary>Maximum auto-opened tell tabs kept across chat windows so a hostile server cannot spawn unbounded tabs.</summary>
    private const int MaxAutoTellTabs = 32;

    private static int CountPinnedTellTabs(ChatWindow[] wins)
    {
        int total = 0;
        for (int w = 0; w < wins.Length; w++)
            for (int t = 0; t < wins[w].Tabs.Count; t++)
                if (!string.IsNullOrEmpty(wins[w].Tabs[t].PinnedName)) total++;
        return total;
    }

    /// <summary>Auto-open routing for an incoming Tell. Creates a tab or window per the config;
    /// never steals keyboard focus (no FocusedIndex change on ingest).</summary>
    private static void RouteIncomingTell(ChatLine line) => RouteIncomingTell(line, ChatKnobs.TellMode);

    /// <summary><see cref="RouteIncomingTell(ChatLine)"/> under a given routing <paramref name="mode"/>, so a
    /// self-check can route without writing the player's setting.</summary>
    internal static void RouteIncomingTell(ChatLine line, TellAutoOpen mode)
    {
        if (_layout == null) return;
        // Any line carrying the local player's ingest ID is our own outbound tell echo -- skip routing so it
        // never spawns a phantom tab. Gating on the "[To ]" echo format instead would misfire on servers/locales
        // whose echo lacks that prefix; a genuine self-tell not auto-opening a tab is a non-loss.
        if (_playerResolver?.LocalIngestId() == line.PlayerId)
        { if (TellLog.Allow(Environment.TickCount64, _log)) _log?.Info($"[chat] tell echo skipped pid={line.PlayerId}"); return; }
        string? name = _playerResolver?.PlayerNameOf(line.PlayerId);
        if (name == null)
        { if (TellLog.Allow(Environment.TickCount64, _log)) _log?.Info($"[chat] tell route: unresolvable pid=0x{line.PlayerId:x}"); return; }

        // Refresh matching pinned tabs (even when auto-open is Off) and evict this ID from any other
        // pinned tab that held it before a relog.
        ReconcileTell(name, line.PlayerId);

        var decision = TellRouter.Route(mode, _layout.Windows, _layout.FocusedIndex, name);
        string nameTag = PlayerIdentity.LogTag(name);
        if (TellLog.Allow(Environment.TickCount64, _log)) _log?.Info($"[chat] tell route: peer=#{nameTag} mode={mode} -> {decision.Action} w={decision.WindowIndex} t={decision.TabIndex}");
        switch (decision.Action)
        {
            case TellRoute.Exists:
                break;
            case TellRoute.NewTab:
            {
                ChatWindow[] wins = _layout.Windows;
                if (CountPinnedTellTabs(wins) >= MaxAutoTellTabs)
                {
                    if (TellLog.Allow(Environment.TickCount64, _log)) _log?.Info($"[chat] tell auto-open: pinned tell tab cap ({MaxAutoTellTabs}) reached for peer=#{nameTag}");
                    break;
                }
                if ((uint)decision.WindowIndex < (uint)wins.Length)
                {
                    var tab = new Tab(TellLabel(name, line.PlayerId), 0x002, line.PlayerId) { PinnedName = name };
                    wins[decision.WindowIndex].AddTab(tab);
                    wins[decision.WindowIndex].Dirty = true;
                    if (TellLog.Allow(Environment.TickCount64, _log)) _log?.Info($"[chat] tell auto-open: new tab peer=#{nameTag} (pid={line.PlayerId}) in window {decision.WindowIndex}");
                }
                break;
            }
            case TellRoute.NewWindow:
            {
                ChatWindow[] wins = _layout.Windows;
                if (CountPinnedTellTabs(wins) >= MaxAutoTellTabs)
                {
                    if (TellLog.Allow(Environment.TickCount64, _log)) _log?.Info($"[chat] tell auto-open: pinned tell tab cap ({MaxAutoTellTabs}) reached for peer=#{nameTag}");
                    break;
                }
                ChatWindow main = _layout.Main;
                float offset = _layout.Count * 30f;
                var tab = new Tab(TellLabel(name, line.PlayerId), 0x002, line.PlayerId) { PinnedName = name };
                var win = new ChatWindow(main.X + offset, main.Y + offset, main.W, main.H, new[] { tab });
                if (_layout.AddWindow(win) != null)
                {
                    if (TellLog.Allow(Environment.TickCount64, _log)) _log?.Info($"[chat] tell auto-open: new window for peer=#{nameTag} (pid={line.PlayerId})");
                }
                else
                {
                    int fi = _layout.FocusedIndex;
                    if ((uint)fi < (uint)wins.Length) { wins[fi].AddTab(tab); wins[fi].Dirty = true; }
                    if (TellLog.Allow(Environment.TickCount64, _log)) _log?.Info($"[chat] tell auto-open: window cap, tab fallback for peer=#{nameTag}");
                }
                break;
            }
        }
    }

    /// <summary>The one public door onto the Tell entry path, for a second consumer that has a creature and its
    /// drawn name but no player id (a nameplate click, #click-to-tell): the player is found by
    /// <see cref="TellTarget.OfPlate"/>. Same flow as the portrait click: the pinned Tell tab when routing is on,
    /// the <c>/tp "Player" </c> prefill when it is off. Cold (input thread).</summary>
    public static void StartTell(string name, uint creatureId)
    {
        if (!string.IsNullOrEmpty(name)) StartTellTo(name, TellTarget.OfPlate(name, creatureId, _playerResolver), nameIsPlayer: false);
    }

    /// <summary>What a Tell tab pinned to player <paramref name="pin"/> is called (<c>chat.tellname</c>): the player
    /// (login) name, or the character name <paramref name="playerId"/> has on the roster. The character choice
    /// falls back to the player name when the roster has no character for the id, or gives that character name to
    /// someone else too, so two such tabs can be told apart.</summary>
    private static string TellLabel(string pin, uint? playerId)
    {
        string? character = ChatKnobs.TellName.V == ChatKnobs.TellNameCharacter && playerId is uint p ? _playerResolver?.NameOf(p) : null;
        if (!string.IsNullOrEmpty(character))
        {
            int bearers = 0;
            foreach (string n in _playerResolver!.OnlineNames()) if (n == character) bearers++;
            if (bearers > 1) character = null;
        }
        return $"T:{Native.EngineText(string.IsNullOrEmpty(character) ? pin : character)}";
    }

    /// <summary>Give every Tell tab the label <c>chat.tellname</c> now asks for. Runs when the setting changes.</summary>
    internal static void RelabelTells()
    {
        if (_layout == null) return;
        foreach (ChatWindow win in _layout.Windows)
            foreach (Tab tab in win.Tabs)
            {
                if (tab.PinnedName.Length == 0) continue;
                string label = TellLabel(tab.PinnedName, tab.PlayerId);
                if (tab.Label != label) { tab.Label = label; win.Dirty = true; }
            }
    }

    /// <summary>The player <paramref name="pin"/> was just seen on the roster under <paramref name="playerId"/>:
    /// point that player's tab at the id (<see cref="TellRouter.ReconcilePlayerId"/>) and relabel it, so a tab
    /// follows its player through a relog, onto another character too, instead of a second one opening.</summary>
    private static void ReconcileTell(string pin, uint playerId)
    {
        if (_layout == null) return;
        ChatWindow[] wins = _layout.Windows;
        TellRouter.ReconcilePlayerId(wins, pin, playerId);
        string label = TellLabel(pin, playerId);
        foreach (ChatWindow win in wins)
            foreach (Tab tab in win.Tabs)
                if (tab.PinnedName == pin && tab.Label != label) { tab.Label = label; win.Dirty = true; }
    }

    /// <summary>Open the chat input targeting one player, the way vanilla's portrait reply does
    /// (<c>CGuiInGame::PrepChatPromptForTellToPlayer</c>): by PLAYER name. <paramref name="playerId"/> names the
    /// roster entry when the caller found one; <paramref name="name"/> is then only what to fall back to, and is
    /// itself a player name when <paramref name="nameIsPlayer"/> (a chat line's sender, who may have left).
    /// With Tell routing Off the prompt gets <c>/tp "Player" </c>; otherwise the tab pinned to that player is
    /// selected or made. A name no player answers to (an NPC's plate) gets <c>/t "name" </c> in the prompt in
    /// either mode, since a pin is a player name and there is none to pin; a roster entry whose player name is
    /// unset gets vanilla's <c>/tp "" </c>.</summary>
    private static void StartTellTo(string name, uint? playerId, bool nameIsPlayer)
    {
        if (_layout == null) return;
        string? pin = playerId is uint p ? _playerResolver?.PlayerNameOf(p) : null;
        pin ??= nameIsPlayer ? name : null;
        TellAutoOpen mode = ChatKnobs.TellMode;
        if (mode == TellAutoOpen.Off || string.IsNullOrEmpty(pin))
        {
            Open(draft: false);
            Edit.Insert(Native.EngineText(TellTarget.Prefill(pin, name)));
            Rebuild();
            return;
        }
        name = pin;
        if (playerId is uint live) ReconcileTell(name, live);
        // Route: find or create a pinned tab, switch to it, set channel to Tell, open input.
        var decision = TellRouter.Route(mode, _layout.Windows, _layout.FocusedIndex, name);
        _log?.Info($"[chat] tell start: pid={playerId} mode={mode} -> {decision.Action} w={decision.WindowIndex}");
        switch (decision.Action)
        {
            case TellRoute.Exists:
            {
                ChatWindow win = _layout.Windows[decision.WindowIndex];
                var tabs = win.Tabs;
                for (int j = 0; j < tabs.Count; j++)
                    if (tabs[j].PinnedName == name)
                    {
                        if (tabs[j].PlayerId != playerId) { tabs[j].PlayerId = playerId; win.Dirty = true; }
                        win.SelectTab(j);
                        break;
                    }
                _layout.FocusedIndex = decision.WindowIndex;
                win.SendChannel = Channel.Tell;
                break;
            }
            case TellRoute.NewTab:
            {
                ChatWindow win = _layout.Windows[decision.WindowIndex];
                win.AddTab(new Tab(TellLabel(name, playerId), 0x002, playerId) { PinnedName = name });
                win.SelectTab(win.Tabs.Count - 1);
                _layout.FocusedIndex = decision.WindowIndex;
                win.SendChannel = Channel.Tell;
                break;
            }
            case TellRoute.NewWindow:
            {
                ChatWindow main = _layout.Main;
                float offset = _layout.Count * 30f;
                var tab = new Tab(TellLabel(name, playerId), 0x002, playerId) { PinnedName = name };
                var win = new ChatWindow(main.X + offset, main.Y + offset, main.W, main.H, new[] { tab });
                if (_layout.AddWindow(win) != null)
                {
                    _layout.FocusedIndex = _layout.Count - 1;
                    win.SendChannel = Channel.Tell;
                }
                break;
            }
            default:
                return;
        }
        Open();
        SaveConfig();
        Rebuild();
    }

    /// <summary>Tell the server the chat bar took or gave back the keyboard, the way vanilla's chat
    /// prompt does (ChatBarFocus / ChatBarUnFocus; servers draw a "typing" indicator from it). The
    /// latch suppresses repeats; the engine call drops the packet when we are not in a module.
    /// Cold -- only reached from the input thread's open/close.</summary>
    private static void NotifyChatBar(int eventType, Channel ch)
        => NotifyGuiEvent(eventType, TypingSignal.ModeOf(ch), TypingSignal.ObjectInvalid);

    /// <summary>The GUI event vanilla's chat-log reply button sends before it prefills the tell, with the creature
    /// the line's sender plays (<c>CReplyButton::HandleClick</c>): a server's OnPlayerGuiEvent hears a portrait click.</summary>
    private const int GuiEventChatLogPortrait = 0x1b;  // not-an-offset: GUI event type

    /// <summary>Feedback message vanilla's <c>ParseChatString</c> raises when a tell names nobody on the roster.</summary>
    private const int FeedbackTellNobody = 0x6a;  // not-an-offset: engine feedback message id

    /// <summary>Send one client GUI event (<c>CGuiInGame::NotifyServerAboutGuiEvent</c>). Cold.</summary>
    private static void NotifyGuiEvent(int eventType, int value, uint objectId)
    {
        if (EngineFn.NotifyServerGuiEvent == null) return;
        float* pos = stackalloc float[3];   // Vector const& -- vanilla passes {0,0,0} at every chat-bar site
        pos[0] = 0f; pos[1] = 0f; pos[2] = 0f;
        // `this` is dead in the callee (rdi is clobbered before any read) and the not-in-a-module guard is inside it.
        EngineFn.NotifyServerGuiEvent(IntPtr.Zero, eventType, value, objectId, (IntPtr)pos);
    }

    /// <summary>Party actions vanilla's <c>ParseChatString</c> sends: <c>/invite</c> and <c>/accept</c>.</summary>
    private const int PartyActionInvite = 4;  // not-an-offset: party action id
    private const int PartyActionAccept = 6;  // not-an-offset: party action id

    /// <summary>Run <paramref name="text"/> when it opens with one of vanilla's words that send no chat line
    /// (<see cref="ChatCommands.ChatAction"/>), as <c>ParseChatString</c> runs it. False for any other line. Cold.</summary>
    private static bool RunAction(string text)
    {
        switch (ChatCommands.Action(text, out string arg, out bool spaced))
        {
            case ChatCommands.ChatAction.Console:
                // A player who is neither a game master nor in debug mode has the line swallowed, as in vanilla.
                if (RustHost.ChatConsoleAllowed()) RustHost.ChatRunConsole(arg);
                return true;
            case ChatCommands.ChatAction.Accept:
                PartyAction(TypingSignal.ObjectInvalid, PartyActionAccept);
                return true;
            case ChatCommands.ChatAction.Invite:
                if (_playerResolver?.PartyObjectOf(arg) is uint invited) PartyAction(invited, PartyActionInvite);
                else if (spaced) TellNobody(arg);
                return true;
            default:
                return false;
        }
    }

    private static void PartyAction(uint objectId, int action)
    {
        IntPtr msg = ClientApi.Message();
        if (msg == IntPtr.Zero || EngineFn.SendPartyAction == null) { _log?.Info($"[chat] party action {action} dropped: no live CNWCMessage or sender"); return; }
        EngineFn.SendPartyAction(msg, objectId, action);
    }

    /// <summary>A tell named nobody on the roster: nothing is sent and the engine says so in its own words, as
    /// vanilla's <c>/t</c> and <c>/tp</c> do.</summary>
    private static void TellNobody(string name)
    {
        _log?.Info($"[chat] tell not sent: nobody on the roster is #{PlayerIdentity.LogTag(name)}");
        IntPtr app = PlayerIdentity.App();
        if (app == IntPtr.Zero || EngineFn.AddFeedbackMessage == null) return;
        IntPtr empty = Native.NewExoString("");
        try { EngineFn.AddFeedbackMessage(app, FeedbackTellNobody, IntPtr.Zero, empty); }
        finally { Native.FreeExoString(empty); }
    }

    /// <summary>Put a line in the local chat store without touching the wire -- command feedback the player
    /// can read while standing in the scene they are tuning. Talk channel so it lands in the default tab.</summary>
    internal static void EchoLocal(string text)
    {
        _store.Append(new ChatLine(0x001, "", 0, "", ColorRunParser.Parse(text, engine: false), DateTime.UtcNow, text, GameNow()));
    }

    /// <summary>Route submitted text to the server on <paramref name="ch"/> via the vanilla
    /// SendPlayerToServerChat_* senders (major 0x09, wire unchanged -> the extender stays optional).
    /// <paramref name="tellTo"/> is who a Tell goes to (<see cref="TellTarget.SendTarget"/>).
    /// Cold (input thread) so allocation is fine. The callee copies the CExoString; we own + free it.</summary>
    // ponytail: no content is logged (repo's no-keylog stance) -- the send echoes back through the
    // inbound tap, which logs the delivered line, so a live run still proves each channel end-to-end.
    private static void Send(Channel ch, TellTarget.Target tellTo, string text)
    {
        string? tellName = tellTo.Name;
        IntPtr msg = ClientApi.Message();
        if (msg == IntPtr.Zero) { _log?.Info($"[chat] send dropped (ch={ch}): no live CNWCMessage yet"); return; }
        IntPtr exo = Native.NewExoString(text);
        string wire = Encoding.Latin1.GetString(Native.EngineBytes(text));   // what the tell echo comes back as
        try
        {
            switch (ch)
            {
                case Channel.Talk    when EngineFn.SendChatTalk    != null: EngineFn.SendChatTalk(msg, exo); break;
                case Channel.Shout   when EngineFn.SendChatShout   != null: EngineFn.SendChatShout(msg, exo); break;
                case Channel.Whisper when EngineFn.SendChatWhisper != null: EngineFn.SendChatWhisper(msg, exo); break;
                case Channel.Party   when EngineFn.SendChatParty   != null: EngineFn.SendChatParty(msg, exo); break;
                case Channel.DM      when EngineFn.SendChatDM      != null: EngineFn.SendChatDM(msg, exo); break;
                case Channel.Tell:
                    if (tellName == null) { _log?.Info("[chat] tell dropped: no target name"); break; }
                    if (tellTo.ByServer)
                    {
                        // Vanilla's /o: always the by-name wire form, which the server resolves.
                        if (EngineFn.SendChatTell == null) { _log?.Info("[chat] tell dropped: sender symbols unresolved"); break; }
                        IntPtr nameExo = Native.NewExoString(tellName);
                        _log?.Info($"[chat] tell SENDING via TellName: peer=#{PlayerIdentity.LogTag(tellName)}");
                        TellTarget.Sent(tellName, wire);
                        try { EngineFn.SendChatTell(msg, nameExo, exo); }
                        finally { Native.FreeExoString(nameExo); }
                    }
                    else if (tellTo.Id is uint pid)
                    {
                        // Vanilla's /t and /tp: the name was resolved client-side to the playerId (CNWCPlayer+0x8)
                        // and the id-based form is sent; a found player with no message gets nothing.
                        if (text.Length == 0) break;
                        if (EngineFn.SendChatTellId == null) { _log?.Info("[chat] tell dropped: sender symbols unresolved"); break; }
                        string canon = _playerResolver?.PlayerNameOf(pid) ?? tellName;
                        ReconcileTell(canon, pid);
                        _log?.Info($"[chat] tell SENDING via id: peer=#{PlayerIdentity.LogTag(tellName)} pid={pid}");
                        TellTarget.Sent(canon, wire);   // canonical pin name
                        EngineFn.SendChatTellId(msg, pid, exo);
                    }
                    else TellNobody(tellName);
                    break;
                // A slash line that reached here missed dispatch: log its first token (never the rest -- /tell carries content).
                default: _log?.Info($"[chat] send dropped (ch={ch}): sender symbol unresolved" +
                                    (text.StartsWith('/') ? $" -- undispatched command token '{text.Split(' ', 2)[0]}' len={text.Length}" : "")); break;
            }
        }
        finally { Native.FreeExoString(exo); }
    }
}
