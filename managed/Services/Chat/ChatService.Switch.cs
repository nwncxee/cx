using CX.Framework;
using CX.Services.Chat.Core;
using CX.Services.Chat.Render;
using CX.Ui;

namespace CX.Services.Chat;

/// <summary><c>chat.enabled</c> in a running client. The hooks are always in; which chat the player has changes at the
/// main menu alone, where the engine has no chat window or prompt to leave half shown. Off, the chatbox has no
/// <see cref="_layout"/>, and everything that draws, takes input or answers a line does nothing without one.</summary>
public sealed unsafe partial class ChatService
{
    private sealed class SwitchState
    {
        /// <summary>The hooks went in, so the chat can change hands.</summary>
        public volatile bool Ready;
        public volatile bool On;
    }

    private static readonly SwitchState _switch = new();

    /// <summary>Whether the CX chatbox is the chat now: <c>chat.enabled</c> as it was at launch or when the main menu was
    /// last up. Off, the stock chat runs as if CX had none, and what others ask of the chatbox does nothing.</summary>
    public static bool Enabled => _switch.On;

    /// <summary>Take the chat at launch, once the hooks answered whether they went in.</summary>
    private static void InitSwitch(bool ready)
    {
        _switch.Ready = ready;
        if (RustHost.ChatActive()) PutUp();
        _log?.Info($"ChatService: {(Enabled ? "the CX chatbox" : "the stock chat")} is the chat (chat.enabled={(ChatKnobs.Enabled.V ? 1 : 0)})");
    }

    /// <summary>Per frame, hot: follow <c>chat.enabled</c> while the main menu is up.</summary>
    private static void FollowSwitch()
    {
        bool wanted = ChatKnobs.Enabled.V;
        if (wanted == Enabled || !_switch.Ready || !GameGate.AtMainMenu || !RustHost.ChatFollow(wanted, true)) return;
        if (wanted)
        {
            _store.Clear();
            PutUp();
        }
        else TakeDown();
        _log?.Info($"ChatService: {(Enabled ? "the CX chatbox" : "the stock chat")} is the chat from here (chat.enabled changed)");
    }

    /// <summary>Build the windows from the persisted state and make them the chat.</summary>
    private static void PutUp()
    {
        _layout = LoadLayout();   // the bag bound pre-main: the saved windows are there at Initialize
        _appliedScale = float.NaN;   // the first frame in game lays them out at the live scale
        // The chatbox is the extender's one text surface, so it is where any service's on-screen notice
        // lands -- an Alloy dropout above all. Set here rather than published as a chat API: Notice is the
        // seam, and nothing outside this file needs to know a chatbox drew the line.
        Notice.Sink = EchoLocal;
        _switch.On = true;
    }

    /// <summary>Close whatever is open and give the chat back to the engine.</summary>
    private static void TakeDown()
    {
        _switch.On = false;
        Notice.Sink = null;
        ResetSession();
        _gameChat.Bar.Cancel();
        _anyTabDrag = false;
        _hoverIndex = -1;
        _layout = null;
        SyncWindowFaces();
        System.Array.Clear(_lastBuilt);
        ChatRenderer.Publish([]);
        VoiceMenu.Reset();
    }

    /// <summary>The line over the chatbox's settings: why the chat on screen is not the one the setting asks for, or ""
    /// when it is or, at the main menu, will be by the next frame.</summary>
    internal static string SwitchStatus(bool ready, bool on, bool wanted, bool atMainMenu)
        => wanted == on ? ""
         : !ready ? "This version of the game gives CX no way to replace the stock chat, so that is what you see."
         : atMainMenu ? ""
         : wanted ? "The CX chatbox takes over when you are back at the main menu."
         : "The stock chat takes over when you are back at the main menu.";

    /// <summary>The status line names the chat to come, and only while there is one.</summary>
    internal static void SwitchSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "ChatService.SwitchSelfCheck");
        check.Expect(SwitchStatus(true, true, true, false).Length == 0 && SwitchStatus(true, false, false, false).Length == 0,
            "the chat on screen is the one asked for: no line");
        check.Expect(SwitchStatus(true, false, true, false).StartsWith("The CX chatbox", System.StringComparison.Ordinal)
                     && SwitchStatus(true, true, false, false).StartsWith("The stock chat", System.StringComparison.Ordinal),
            "a change made in a running game names the chat it brings");
        check.Expect(SwitchStatus(true, false, true, true).Length == 0 && SwitchStatus(true, true, false, true).Length == 0,
            "a change made at the main menu waits for nothing: no line");
        check.Expect(SwitchStatus(false, false, true, true).Contains("no way", System.StringComparison.Ordinal)
                     && SwitchStatus(false, false, false, true).Length == 0,
            "a chatbox that cannot run says so instead of promising the main menu");
        log.Info(check.Ok ? "ChatService.SwitchSelfCheck: passed" : "ChatService.SwitchSelfCheck: FAILED");
    }
}
