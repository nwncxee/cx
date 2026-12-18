using System;
using System.Collections.Generic;
using CX.Framework;

namespace CX.Services.Chat.Core;

/// <summary>Pure send-decision for Tell tabs (ADR 0002): typed target beats pin; a pin is a PLAYER name and
/// resolves as one; unresolvable targets drop (never rerouted).</summary>
public static class TellTarget
{
    /// <summary>Who a submitted Tell goes to. <see cref="Id"/> is the live roster entry, null when nobody answers
    /// to <see cref="Name"/>; <see cref="ByPlayer"/> says the name is a player name; <see cref="ByServer"/> says
    /// the name goes to the server to look up (vanilla's <c>/o</c>), so it has no id here.</summary>
    public readonly record struct Target(uint? Id, string? Name, bool ByPlayer, bool ByServer = false);

    /// <summary>Resolve a submitted Tell the way <c>CGuiInGameChatPrompt::ParseChatString</c> does: a typed target
    /// (<paramref name="typedName"/>) beats the tab pin, <c>/tp</c> (<paramref name="typedByPlayer"/>) looks it up
    /// among player names only and <c>/t</c> among character names only; <c>/o</c>
    /// (<paramref name="typedByServer"/>) is not looked up here at all. A typed name is a target even when empty.
    /// A pin is a player name, so it resolves as <c>/tp</c> would: never by a character who bears the same name.</summary>
    public static Target SendTarget(Tab tab, string? typedName, bool typedByPlayer, IPlayerResolver? roster, bool typedByServer = false)
    {
        return RustHost.ChatTellTargetKind(typedName != null, tab.PinnedName.Length > 0) switch
        {
            1 when typedByServer => new(null, typedName, false, true),
            1 => new(typedByPlayer ? roster?.ResolvePlayer(typedName!) : roster?.Resolve(typedName!), typedName, typedByPlayer),
            2 => new(roster?.ResolvePlayer(tab.PinnedName), tab.PinnedName, true),
            _ => default,
        };
    }

    /// <summary>Who a click on a chat line's portrait tells: the player the line named when it arrived
    /// (<paramref name="sender"/>, a player name), under the id that player has on the roster now (null while
    /// offline). A line's own id is its sender's connection at arrival and names nobody, or somebody else, after a
    /// relog; only a line that carries no name falls back to it. Vanilla's reply button goes by that id alone.</summary>
    public static (string? Name, uint? PlayerId) OfLine(string sender, uint linePlayerId, IPlayerResolver? roster)
    {
        if (sender.Length > 0) return (sender, roster?.ResolvePlayer(sender));
        string? name = roster?.PlayerNameOf(linePlayerId);
        return (name, name != null ? linePlayerId : null);
    }

    /// <summary>Who a click on a nameplate tells: the player playing <paramref name="creatureId"/>, so each of
    /// several players sharing one character name is reached through their own plate. A creature no player plays
    /// falls back to whoever <c>/t</c> finds under the plate's <paramref name="name"/>.</summary>
    public static uint? OfPlate(string name, uint creatureId, IPlayerResolver? roster)
        => roster?.PlayerOfCreature(creatureId) ?? roster?.Resolve(name);

    /// <summary>What the prompt holds when a Tell is started with routing off: <c>/tp "Player" </c> for a known
    /// <paramref name="player"/>, as <c>CGuiInGame::PrepChatPromptForTellToPlayer</c> writes it for the chat-log
    /// portrait, the party-bar portrait and the radial's "send message"; <c>/t "name" </c> for a name no player
    /// answers to.</summary>
    public static string Prefill(string? player, string name)
        => player != null ? $"/tp \"{player}\" " : $"/t \"{name}\" ";

    /// <summary>Record a tell about to go out so its echo can be tagged with the recipient. The echo the
    /// server returns is a plain tell from yourself; nothing in it names who it went to. <paramref name="wire"/>
    /// is the line in the engine's own byte space (one char per wire byte, <c>Native.EngineBytes</c> read Latin1),
    /// which is how ingest reads the echo back.</summary>
    public static void Sent(string recipient, string wire) => RustHost.ChatTellSent(recipient, wire);

    /// <summary>Recipient for an arriving self-tell line, or "" when none is pending. Matches by text so a
    /// dropped echo (target gone before the server fanned out) cannot shift every later echo onto the
    /// wrong pin; entries older than the match are discarded as dropped.</summary>
    // ponytail: identical texts to two targets in flight resolve oldest-first; fine for humans typing.
    public static string TakeEcho(string raw) => RustHost.ChatTellTakeEcho(raw);

    /// <summary>Off-device proof of the three AC cases + edge cases. Oracle: hand-written names and ids
    /// against a fake roster.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        // Echo ledger: text-matched, oldest dropped entries discarded, nothing pending = "".
        RustHost.ChatTellClear();
        check.Expect(TakeEcho("Me: [Tell] hi") == "", "no pending echo = empty");
        Sent("Alice", "hi"); Sent("Bob", "yo"); Sent("Carol", "sup");
        check.Expect(TakeEcho("<cRGB>Me</c>: [Tell] yo") == "Bob", "echo matched by text, not by order");
        check.Expect(TakeEcho("Me: [Tell] hi") == "", "entries older than a match are dropped echoes");
        check.Expect(TakeEcho("Me: [Tell] sup") == "Carol", "later entry survives");
        check.Expect(TakeEcho("Me: [Tell] sup") == "", "consumed once");
        for (int i = 0; i < 20; i++) Sent("X" + i, "t" + i);
        check.Expect(TakeEcho("t0") == "" && TakeEcho("t19") == "X19", "ledger is capped");
        Sent("Zośka", "cze\u009c\u00e6");   // cp1250 bytes of "cześć", as EngineBytes hands them over
        check.Expect(TakeEcho("Me: [Powiedz] cze\u009c\u00e6") == "Zośka", "byte-space text matches its byte-per-char echo");

        // Two players share the character name "Unknown" (a server that hides names); Alice's player name is
        // also Bob's character name.
        var roster = new FakeRoster();
        roster.Add(42u, player: "alice_acct", character: "Alice");
        roster.Add(99u, player: "Alice", character: "Bob");
        roster.Add(7u, player: "x1", character: "Unknown");
        roster.Add(8u, player: "x2", character: "Unknown");
        static uint? Id(Target t) => t.Id;

        // Pinned + online -> the pinned PLAYER, even when another player's character bears the pin's name.
        var pinned = new Tab("T:Bob", 0x002) { PinnedName = "Alice" };
        check.Expect(Id(SendTarget(pinned, null, false, roster)) == 99u, "a pin resolves as a player name, not a character name");
        check.Expect(SendTarget(pinned, null, false, roster) == new Target(99u, "Alice", true), "a pin sends by player name");

        // Two "Unknown"s: each tab reaches its own player.
        var hidden1 = new Tab("T:x1", 0x002) { PinnedName = "x1" };
        var hidden2 = new Tab("T:x2", 0x002) { PinnedName = "x2" };
        check.Expect(Id(SendTarget(hidden1, null, false, roster)) == 7u && Id(SendTarget(hidden2, null, false, roster)) == 8u,
            "two players with one character name each keep their own tab's tells");

        // Pinned + offline -> no id (drop, never reroute); a character of that name is not the player.
        var offline = new Tab("T:Eve", 0x002) { PinnedName = "Eve" };
        check.Expect(SendTarget(offline, null, false, roster) == new Target(null, "Eve", true), "pinned offline has no id");
        var charPin = new Tab("T:Unknown", 0x002) { PinnedName = "Unknown" };
        check.Expect(Id(SendTarget(charPin, null, false, roster)) == null, "a pin never falls back to a character name");

        // Typed target beats pin, in the name space its command names.
        check.Expect(SendTarget(pinned, "Alice", false, roster) == new Target(42u, "Alice", false), "/t finds the character");
        check.Expect(SendTarget(pinned, "Alice", true, roster) == new Target(99u, "Alice", true), "/tp finds the player");
        check.Expect(Id(SendTarget(pinned, "x2", true, roster)) == 8u, "/tp reaches the second of two same-named characters");
        check.Expect(Id(SendTarget(pinned, "Unknown", false, roster)) == 7u, "/t reaches the first bearer of a shared character name, as vanilla does");
        check.Expect(Id(SendTarget(pinned, "Unknown", true, roster)) == null, "/tp does not take a character name");
        check.Expect(Id(SendTarget(pinned, "x1", false, roster)) == null, "/t does not take a player name, as vanilla's does not");
        check.Expect(SendTarget(pinned, "", false, roster) == new Target(null, "", false), "an empty typed name is still a typed target, and beats the pin");
        check.Expect(SendTarget(pinned, "Bob", false, roster, typedByServer: true) == new Target(null, "Bob", false, true), "/o is left to the server, on the roster or not");
        check.Expect(Id(SendTarget(pinned, "Eve", false, roster)) == null, "typed offline has no id even with a valid pin");

        // Unpinned: no target without a typed one.
        var unpinned = new Tab("Tell", 0x002);
        check.Expect(SendTarget(unpinned, null, false, roster) == default, "unpinned with no target is nobody");
        check.Expect(Id(SendTarget(unpinned, "Bob", false, roster)) == 99u, "unpinned with typed target resolves");
        check.Expect(Id(SendTarget(new Tab("Tell", 0x002) { PinnedName = "" }, null, false, roster)) == null, "empty pin = unpinned");

        // Case-sensitive: engine uses strcmp, so "alice" != "Alice".
        check.Expect(Id(SendTarget(new Tab("T:alice", 0x002) { PinnedName = "alice" }, null, false, roster)) == null, "case-sensitive: wrong case has no id");

        // Null resolver -> no id, name kept.
        check.Expect(SendTarget(pinned, null, false, null) == new Target(null, "Alice", true), "null resolver: pinned has no id");
        check.Expect(SendTarget(unpinned, "Alice", false, null) == new Target(null, "Alice", false), "null resolver: typed has no id");

        // The prompt with routing off: vanilla's /tp for a player, /t for a name no player answers to.
        check.Expect(Prefill("x2", "Unknown") == "/tp \"x2\" ", "a known player prefills /tp with the player name");
        check.Expect(Prefill(null, "Guard") == "/t \"Guard\" ", "a name with no player prefills /t");
        check.Expect(Prefill("", "") == "/tp \"\" ", "a roster entry with no player name prefills vanilla's empty /tp");

        // A portrait click: the line's sender is a player name, so the second "Unknown" is told, not the first.
        check.Expect(OfLine("x2", 8u, roster) == ("x2", 8u), "a line's portrait tells its own sender among same-named characters");
        // After the sender relogged: alice_acct spoke as 42, came back as 57, and x1 took 42.
        var relog = new FakeRoster();
        relog.Add(57u, player: "alice_acct", character: "Alice");
        relog.Add(42u, player: "x1", character: "Unknown");
        check.Expect(OfLine("alice_acct", 42u, relog) == ("alice_acct", 57u), "a line's sender is told under the id she has now");
        relog.Remove(57u);
        check.Expect(OfLine("alice_acct", 42u, relog) == ("alice_acct", null), "an offline sender keeps her name and has no id");
        check.Expect(OfLine("", 42u, relog) == ("x1", 42u), "a line with no name falls back to its id");
        check.Expect(OfLine("", 7u, relog) == (null, null), "a line with no name and a dead id names nobody");
        check.Expect(OfLine("alice_acct", 42u, null) == ("alice_acct", null), "no roster still names the sender");

        // A nameplate click: the plate's creature names the player, so the second "Unknown" is told through
        // their own plate; a creature nobody plays goes by the plate's name.
        var plates = new FakeRoster();
        plates.Add(7u, player: "x1", character: "Unknown", creature: 0x7ffffff0u);
        plates.Add(8u, player: "x2", character: "Unknown", creature: 0x7ffffff1u);
        check.Expect(OfPlate("Unknown", 0x7ffffff1u, plates) == 8u, "a plate tells the player playing its creature, not the first of that name");
        check.Expect(OfPlate("Unknown", 0x7ffffff0u, plates) == 7u, "the first same-named player's plate still tells them");
        check.Expect(OfPlate("Unknown", 0x1234u, plates) == 7u, "a creature no player plays goes by its name, as /t does");
        check.Expect(OfPlate("Guard", 0x1234u, plates) == null, "an NPC's plate names no player");
        check.Expect(OfPlate("Unknown", 0x7ffffff1u, null) == null, "no roster names no player");

        RustHost.ChatTellClear();
        for (int i = 0; i < 8; i++) Sent("Pal", $"echo-{(char)('a' + i)}");
        check.Expect(TakeEcho("Me: [Tell] echo-a") == "Pal", "MaxPending: eight sends keep the first one's echo");
        RustHost.ChatTellClear();

        log.Info(check.Ok ? "TellTarget.SelfCheck: passed" : "TellTarget.SelfCheck: FAILED");
    }

    /// <summary>In-memory fake for off-device tests: roster entries with a player and a character name each, in
    /// roster order. Case-sensitive, first match wins (matching the engine's strcmp list walks).</summary>
    internal sealed class FakeRoster : IPlayerResolver
    {
        private readonly List<(uint Id, string Player, string Character, uint Creature)> _entries = new();
        /// <summary>The id <see cref="LocalIngestId"/> answers with: the player at the keyboard.</summary>
        public uint? Local;
        public uint? LocalIngestId() => Local;
        public IReadOnlyList<string> OnlineNames() => _entries.ConvertAll(e => e.Character);
        public void Add(uint id, string player, string character, uint creature = 0) => _entries.Add((id, player, character, creature));
        public uint? PartyObjectOf(string characterName)
        {
            foreach (var e in _entries) if (e.Character == characterName) return e.Creature;
            return null;
        }
        public uint? CreatureOf(uint playerId)
        {
            foreach (var e in _entries) if (e.Id == playerId && e.Creature != 0) return e.Creature;
            return null;
        }
        public uint? PlayerOfCreature(uint creatureId)
        {
            foreach (var e in _entries) if (creatureId != 0 && e.Creature == creatureId) return e.Id;
            return null;
        }
        public void Remove(uint id) => _entries.RemoveAll(e => e.Id == id);
        public uint? ResolvePlayer(string playerName)
        {
            foreach (var e in _entries) if (e.Player == playerName) return e.Id;
            return null;
        }
        public uint? Resolve(string name)
        {
            foreach (var e in _entries) if (e.Character == name) return e.Id;
            return null;
        }
        public string? NameOf(uint playerId)
        {
            foreach (var e in _entries) if (e.Id == playerId) return e.Character;
            return null;
        }
        public string? PlayerNameOf(uint playerId)
        {
            foreach (var e in _entries) if (e.Id == playerId) return e.Player;
            return null;
        }
    }
}
