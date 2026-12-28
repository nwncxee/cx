using CX.Framework;
using CX.Services.Chat.Core;

namespace CX.Services.Chat;

/// <summary>A pasted setup rebuilds the chat windows: its windows and tabs stand in for the old ones, and the open
/// tells carry on in the new Main window. Oracle: the tab names, sizes and server written by hand.</summary>
internal static class ChatReloadChecks
{
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void Run(ExtenderLog log)
    {
        var check = new Checker(log, "ChatReload.SelfCheck");
        var old = new ChatLayout(new ChatWindow(10, 10, 400, 300, [new Tab("Old", uint.MaxValue)]));
        old.AddWindow(new ChatWindow(500, 10, 400, 300, [new Tab("Gone", 0x080)]));
        var tell = new Tab("T:alice_acct", 0x002, 42u) { PinnedName = "alice_acct" };
        old.Windows[1].AddTab(tell);
        old.EnterWorld("10.0.0.1:5121");

        ChatLayout fresh = ChatService.Rebuilt(old, ChatConfig.From(
        [
            new("w0.x", "60"), new("w0.y", "70"), new("w0.w", "420"), new("w0.h", "310"),
            new("w0.t0.label", "Talk"), new("w0.t0.mask", "1"),
        ]));
        check.Expect(fresh.Persists && fresh.Count == 1 && fresh.Main.W == 420f && fresh.Main.H == 310f,
            $"the pasted windows replace the old ones, and are the player's own to save: {fresh.Count} window(s), {fresh.Main.W}x{fresh.Main.H}");
        check.Expect(fresh.Main.Tabs.Count == 2 && fresh.Main.Tabs[0].Label == "Talk" && fresh.Main.Tabs[1] == tell,
            "Main has the pasted tab, then the open tell");
        check.Expect(!fresh.WorldPending && fresh.EnterWorld("10.0.0.2:5121") && fresh.Main.Tabs.Count == 1,
            "the tell still goes when the player moves to another server");

        ChatLayout plain = ChatService.Rebuilt(new ChatLayout(new ChatWindow(10, 10, 400, 300, [new Tab("Old", 1u)])), ChatConfig.From([]));
        check.Expect(plain.Count == 1 && plain.Main.Tabs.Count == 1 && plain.Main.Tabs[0].Label == "All" && plain.WorldPending,
            "a setup that says nothing of chat gives the default window with its All tab");
        log.Info(check.Ok ? "ChatReload.SelfCheck: passed" : "ChatReload.SelfCheck: FAILED");
    }
}
