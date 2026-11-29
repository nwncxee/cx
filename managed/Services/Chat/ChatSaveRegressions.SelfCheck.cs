using CX.Framework;
using CX.Services.Chat.Core;
using CX.Ui;
using static CX.Services.Chat.ChatExamplesKit;

namespace CX.Services.Chat;

/// <summary>The chat windows the player saved survive a launch: a self-check that drives a fixture layout through the
/// chat's own input never writes that fixture into <c>cx.cfg</c>. 0.15.0 lost every player's windows this way.</summary>
internal static class ChatSaveRegressions
{
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "ChatSaveRegressions.SelfCheck");

        // Given the player's saved chat windows in cx.cfg, and a self-check's one-window layout swapped in
        // When the self-check drags that window's tab and lets go, which saves a real window
        // Then the saved windows are unchanged
        var held = ChatKnobs.Windows.Pairs;
        ChatKnobs.Windows.Replace(Player);
        var saved = ChatKnobs.Windows.Pairs;
        bool inGame = GameGate.InGame;
        ChatLayout? was = ChatService.UseLayout(new ChatLayout(Window(100f, 400f)));
        try
        {
            GameGate.InGame = true;
            UiHost.Alone(() =>
            {
                ChatService.NewSurfaces();
                var bare = new UiInputService.PointerUnder(Nui: false, Gui: false, MenuOurs: false);
                UiInputService.RoutePress(UiInputService.SdlButtonLeft, 110, 402, bare);
                UiHost.DispatchMouseMotion(160, 452);
                UiHost.DispatchMouseButton(false, UiInputService.SdlButtonLeft, 160, 452);
            });
        }
        finally { ChatService.UseLayout(was); GameGate.InGame = inGame; }
        var after = ChatKnobs.Windows.Pairs;
        bool same = Same(saved, after);
        ChatKnobs.Windows.Replace(held);
        check.Expect(same, $"a self-check's layout leaves the saved chat windows alone ({saved.Length} pairs before, {after.Length} after)");

        log.Info(check.Ok ? "ChatSaveRegressions.SelfCheck: passed" : "ChatSaveRegressions.SelfCheck: FAILED");
    }

    /// <summary>After every suite and before the hooks commit: the game has sent no chat line yet, so a line in the live
    /// chat is a suite's, and the player would see it on the main menu and in the first module.</summary>
    internal static void NoFixtureOutlived(ExtenderLog log)
    {
        var check = new Checker(log, "ChatSaveRegressions.SelfCheck");
        check.Expect(ChatService.LineCount == 0, $"no self-check's line is left in the live chat ({ChatService.LineCount} left)");
    }

    /// <summary>A player's two windows as cx.cfg holds them: Main on All, a second on Party.</summary>
    private static readonly System.Collections.Generic.KeyValuePair<string, string>[] Player =
    [
        new("w0.x", "60"), new("w0.y", "40"), new("w0.w", "520"), new("w0.h", "300"),
        new("w0.t0.label", "All"), new("w0.t0.mask", "ffffffff"),
        new("w1.x", "600"), new("w1.y", "40"), new("w1.w", "400"), new("w1.h", "300"),
        new("w1.t0.label", "Party"), new("w1.t0.mask", "00000040"),
    ];

    private static bool Same(System.Collections.Generic.KeyValuePair<string, string>[] a,
                             System.Collections.Generic.KeyValuePair<string, string>[] b)
    {
        if (a.Length != b.Length) return false;
        var map = new System.Collections.Generic.Dictionary<string, string>(System.StringComparer.OrdinalIgnoreCase);
        foreach (var kv in a) map[kv.Key] = kv.Value;
        foreach (var kv in b) if (!map.TryGetValue(kv.Key, out string? v) || v != kv.Value) return false;
        return true;
    }
}
