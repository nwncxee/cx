using System;
using CX.Framework;
using CX.Services.Chat.Core;

namespace CX.Services.Chat;

/// <summary>A tell tab follows its player through a relog instead of a second tab opening, and goes when the
/// player moves to another server (examples E1 to E9).
/// A relog gives the player a new connection id and may hand the old one to somebody else; the tab is pinned by
/// player name, which the relog keeps. Drives the service's own incoming-tell routing over a fake roster.
/// Oracle: the tab count, pin, id and label written by hand per example.</summary>
internal static class TellRelogApprovedExamples
{
    private const uint Tell = 0x002;  // not-an-offset: chat channel flag
    private const uint You = 1;

    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void Run(ExtenderLog log)
    {
        var check = new Checker(log, "TellRelogApprovedExamples.SelfCheck");
        var roster = new TellTarget.FakeRoster { Local = You };
        var win = new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", uint.MaxValue) });
        var layout = new ChatLayout(win);
        ChatLayout? wasLayout = ChatService.UseLayout(layout);
        IPlayerResolver? wasRoster = ChatService.UsePlayerResolver(roster);
        try
        {
            // What ingest does with a tell: name its sender off the roster, then route it.
            ChatLine Arrive(uint id, string text)
            {
                var line = new ChatLine(Tell, roster.PlayerNameOf(id) ?? "", id, "", Array.Empty<ColorRun>(), DateTime.UtcNow, text);
                ChatService.RouteIncomingTell(line, TellAutoOpen.NewTab);
                return line;
            }
            int Pinned(string pin) { int n = 0; foreach (Tab t in win.Tabs) if (t.PinnedName == pin) n++; return n; }
            int TellTabs() { int n = 0; foreach (Tab t in win.Tabs) if (t.PinnedName.Length > 0) n++; return n; }
            Tab Of(string pin) { foreach (Tab t in win.Tabs) if (t.PinnedName == pin) return t; return win.Tabs[0]; }

            // Given Alice online under connection 42
            // When she sends the player a tell
            // Then one tab opens, pinned to her player name and labelled with it
            layout.EnterWorld("10.0.0.1:5121");
            roster.Add(42u, player: "alice_acct", character: "Alice");
            ChatLine first = Arrive(42u, "hello");
            Tab alice = Of("alice_acct");
            check.Expect(TellTabs() == 1 && alice.PlayerId == 42u && alice.Label == "T:alice_acct",
                "E1 a tell opens one tab, pinned to and labelled with the sender's player name");

            // Given Alice relogged and came back under connection 57
            // When she sends another tell
            // Then it lands in the same tab, which now sends to 57 and still shows what she said before
            roster.Remove(42u);
            roster.Add(57u, player: "alice_acct", character: "Alice");
            ChatLine second = Arrive(57u, "back");
            check.Expect(TellTabs() == 1 && Pinned("alice_acct") == 1, "E2 a tell after the sender's relog opens no second tab");
            check.Expect(alice.PlayerId == 57u && TellTarget.SendTarget(alice, null, false, roster).Id == 57u,
                "E2 the tab sends to the id she has now");
            check.Expect(alice.Matches(first) && alice.Matches(second), "E2 the tab shows her tells from both sides of the relog");

            // Given Bob has since been handed Alice's old connection 42
            // When Bob sends a tell
            // Then Bob gets his own tab, and Alice's keeps her id and shows none of his
            roster.Add(42u, player: "bob_acct", character: "Bob");
            ChatLine fromBob = Arrive(42u, "hi");
            check.Expect(TellTabs() == 2 && Of("bob_acct").PlayerId == 42u, "E3 the next holder of her old id gets a tab of his own");
            check.Expect(alice.PlayerId == 57u && !alice.Matches(fromBob) && Of("bob_acct").Matches(fromBob) && !Of("bob_acct").Matches(first),
                "E3 her old id does not carry his tells into her tab, or hers into his");

            // Given a line Alice sent before she relogged
            // When the player clicks its portrait
            // Then the tell is started to her under the id she has now, not to Bob who holds the line's id
            check.Expect(TellTarget.OfLine(first.SenderName, first.PlayerId, roster) == ("alice_acct", 57u),
                "E4 an old line's portrait tells its sender under her new id");

            // Given Alice relogs onto another character, Alicia, under connection 60
            // When she sends a tell
            // Then it is still her one tab, under the same player name
            roster.Remove(57u);
            roster.Add(60u, player: "alice_acct", character: "Alicia");
            Arrive(60u, "new face");
            check.Expect(TellTabs() == 2 && alice.PlayerId == 60u && alice.Label == "T:alice_acct",
                "E5 the tab follows the player onto another character and keeps her player name");

            // Given the player would rather see characters on their tell tabs
            // When they set the tab name to the character name, and back
            // Then Alice's tab is called by the character she is on now, then by her player name again
            int wasName = ChatKnobs.TellName.V;
            try
            {
                ChatKnobs.TellName.V = ChatKnobs.TellNameCharacter;
                ChatService.RelabelTells();
                check.Expect(alice.Label == "T:Alicia", $"E9 the character choice names the tab by the character she plays: {alice.Label}");
            }
            finally { ChatKnobs.TellName.V = wasName; ChatService.RelabelTells(); }
            check.Expect(alice.Label == "T:alice_acct", "E9 and the login choice names it by her player name again");

            // Given the player themselves relogs, which forgets every tab's connection id
            // When Alice, now under connection 12, sends a tell
            // Then it lands in her tab again
            ChatService.ResetLayoutForSession(layout);
            roster.Remove(60u);
            roster.Remove(42u);
            roster.Add(12u, player: "alice_acct", character: "Alicia");
            check.Expect(alice.PlayerId == null, "E6 the player's own relog forgets the tab's connection id");
            check.Expect(!layout.EnterWorld("10.0.0.1:5121") && TellTabs() == 2, "E6 coming back to the same server keeps the tell tabs");
            Arrive(12u, "you're back");
            check.Expect(TellTabs() == 2 && alice.PlayerId == 12u, "E6 after the player's own relog her tell finds her tab again");

            // Given a server that hands Alice a different player name when she logs in again
            // When she sends a tell
            // Then a second tab opens: the roster holds nothing that says the two names are one person
            roster.Remove(12u);
            roster.Add(13u, player: "scrambled_9", character: "Alicia");
            Arrive(13u, "it's me");
            check.Expect(Pinned("scrambled_9") == 1 && Pinned("alice_acct") == 1 && TellTarget.SendTarget(alice, null, false, roster).Id == null,
                "E7 a player who returns under another player name is a new tab, and the old one sends to nobody");

            // Given the player leaves for another server
            // When they enter its module
            // Then the tell tabs of the server they left are gone, and the window keeps its own tab
            ChatService.ResetLayoutForSession(layout);
            check.Expect(layout.WorldPending && layout.EnterWorld("10.0.0.2:5121"), "E8 a module on another server is noticed");
            check.Expect(TellTabs() == 0 && win.Tabs.Count == 1 && win.Tabs[0].Label == "All", "E8 another server takes the last one's tell tabs with it");
        }
        finally { ChatService.UsePlayerResolver(wasRoster); ChatService.UseLayout(wasLayout); }
        log.Info(check.Ok ? "TellRelogApprovedExamples.SelfCheck: passed" : "TellRelogApprovedExamples.SelfCheck: FAILED");
    }
}
