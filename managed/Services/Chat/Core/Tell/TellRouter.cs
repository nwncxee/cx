using CX.Framework;

namespace CX.Services.Chat.Core;

/// <summary>Pure routing decision for incoming Tells: given a mode, a layout snapshot, and the
/// sender name, decide whether to create a tab, a window, or do nothing. Self-checks off-device.</summary>
public static class TellRouter
{
    /// <summary>Result of <see cref="Route"/>: what to do + where.</summary>
    public readonly struct Decision
    {
        public readonly TellRoute Action;
        /// <summary>Window index for <see cref="TellRoute.NewTab"/> / <see cref="TellRoute.NewWindow"/>.
        /// For Exists, the window holding the existing pinned tab.</summary>
        public readonly int WindowIndex;
        /// <summary>Tab index within the window for <see cref="TellRoute.Exists"/>.</summary>
        public readonly int TabIndex;
        public Decision(TellRoute action, int windowIndex = 0, int tabIndex = 0)
        { Action = action; WindowIndex = windowIndex; TabIndex = tabIndex; }
    }

    /// <summary>Decide what to do with an incoming Tell from <paramref name="senderName"/>.</summary>
    public static Decision Route(TellAutoOpen mode, ChatWindow[] windows, int focusedIndex, string senderName)
    {
        int modeTag = mode switch
        {
            TellAutoOpen.Off => 0,
            TellAutoOpen.NewTab => 1,
            _ => 2,
        };
        int existingWin = -1, existingTab = 0;
        for (int i = 0; i < windows.Length && existingWin < 0; i++)
        {
            var tabs = windows[i].Tabs;
            for (int j = 0; j < tabs.Count; j++)
                if (tabs[j].PinnedName == senderName) { existingWin = i; existingTab = j; break; }
        }
        int firstTellsHere = -1;
        for (int i = 0; i < windows.Length; i++)
            if (windows[i].TellsHere) { firstTellsHere = i; break; }

        RustTellDecision d = RustHost.ChatRouteTell(modeTag, focusedIndex, windows.Length, firstTellsHere, existingWin, existingTab);
        TellRoute action = d.Action switch
        {
            1 => TellRoute.Exists,
            2 => TellRoute.NewTab,
            3 => TellRoute.NewWindow,
            _ => TellRoute.None,
        };
        return new(action, d.WindowIndex, d.TabIndex);
    }

    /// <summary>A tell someone else sent: not the player's own sent-tell echo, which carries a recipient or the local
    /// player's ingest id (<paramref name="localId"/>, null when unknown).</summary>
    public static bool IsIncoming(ChatLine line, uint? localId)
        => (line.Channel & 0x002) != 0 && line.TellRecipient.Length == 0 && localId != line.PlayerId;

    /// <summary>Flag the hidden tabs a tell should flash on (cold: the network thread's ingest). A Tell tab flashes for
    /// every tell it holds while it is not showing; any other tab, such as an All tab behind a Party tab, flashes only for
    /// a tell no window is showing, so a tell already on screen does not light up every window. <paramref name="incoming"/>
    /// is false for the player's own sent-tell echo, which never flashes. A tab stops when it is selected.</summary>
    public static void MarkUnread(ChatWindow[] windows, ChatLine line, bool incoming)
    {
        if (!incoming) return;
        bool shownOnActive = false;
        for (int i = 0; i < windows.Length && !shownOnActive; i++) shownOnActive = windows[i].Active.Matches(line);
        for (int i = 0; i < windows.Length; i++)
        {
            var tabs = windows[i].Tabs;
            int at = windows[i].ActiveTab;
            for (int t = 0; t < tabs.Count; t++)
                if (RustHost.ChatTellTabUnread(true, t == at, tabs[t].Ephemeral, tabs[t].Matches(line), shownOnActive))
                    tabs[t].Unread = true;
        }
    }

    /// <summary>Off-device proof of the four ACs + edge cases.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        // AC1: Off mode -> None.
        var wins = new[] { new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff) }) };
        var d = Route(TellAutoOpen.Off, wins, 0, "Alice");
        check.Expect(d.Action == TellRoute.None, "Off mode returns None");

        // AC3: existing pinned tab -> Exists (no duplicate).
        var pinned = new ChatWindow(0, 0, 400, 300, new[] { new Tab("Tell:Alice", 0x002) { PinnedName = "Alice" } });
        wins = new[] { new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff) }), pinned };
        d = Route(TellAutoOpen.NewTab, wins, 0, "Alice");
        check.Expect(d.Action == TellRoute.Exists && d.WindowIndex == 1, "existing pin -> Exists in window 1");

        // AC2 NewTab: no TellsHere -> focused window.
        wins = new[]
        {
            new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff) }),
            new ChatWindow(50, 50, 400, 300, new[] { new Tab("All", 0xffffffff) }),
        };
        d = Route(TellAutoOpen.NewTab, wins, 1, "Bob");
        check.Expect(d.Action == TellRoute.NewTab && d.WindowIndex == 1, "NewTab targets focused window");

        // AC2 NewTab: TellsHere set on window 0, focused=1 -> routes to window 0.
        wins[0].TellsHere = true;
        d = Route(TellAutoOpen.NewTab, wins, 1, "Bob");
        check.Expect(d.Action == TellRoute.NewTab && d.WindowIndex == 0, "NewTab targets TellsHere window");
        wins[0].TellsHere = false;

        // NewWindow mode.
        d = Route(TellAutoOpen.NewWindow, wins, 0, "Carol");
        check.Expect(d.Action == TellRoute.NewWindow, "NewWindow mode creates a window");

        // NewWindow at cap -> falls back to NewTab.
        var full = new ChatWindow[ChatLayout.MaxWindows];
        for (int i = 0; i < full.Length; i++)
            full[i] = new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff) });
        d = Route(TellAutoOpen.NewWindow, full, 0, "Dave");
        check.Expect(d.Action == TellRoute.NewTab, "NewWindow at cap falls back to NewTab");

        log.Info(check.Ok ? "TellRouter.SelfCheck: passed" : "TellRouter.SelfCheck: FAILED");
    }
}
