using CX.Framework;

namespace CX.Services.Chat.Core;

/// <summary>The chat-bar focus/unfocus signal vanilla sends the server, as pure logic: a latch deciding whether
/// an open/close of our chat entry is a state CHANGE worth putting on the wire. Vanilla emits
/// <c>CGuiInGame::NotifyServerAboutGuiEvent(1|2, chatMode, OBJECT_INVALID, {0,0,0})</c> from five
/// <c>CGuiInGameChatPrompt</c> sites our window skips, so we re-emit it; the native call drops it off-module.</summary>
public static class TypingSignal
{
    /// <summary>ChatBarFocus -- the entry took the keyboard.</summary>
    public const int EventFocus = 1;

    /// <summary>ChatBarUnFocus -- the entry gave the keyboard back (sent, cancelled, or lost focus).</summary>
    public const int EventUnfocus = 2;

    /// <summary>OBJECT_INVALID: vanilla passes it as the event's object id at every chat-bar site.</summary>
    public const uint ObjectInvalid = 0x7f000000;  // not-an-offset: the invalid object id

    /// <summary>True while the latch believes the server has been told we are typing.</summary>
    public static bool Focused => RustHost.ChatTypingFocused();

    /// <summary>The entry opened. Returns true exactly once per open -- a repeat while already focused
    /// is suppressed.</summary>
    public static bool Focus() => RustHost.ChatTypingFocus();

    /// <summary>The entry closed. Returns true exactly once per close -- an unfocus while not focused
    /// is suppressed.</summary>
    public static bool Unfocus() => RustHost.ChatTypingUnfocus();

    /// <summary>Drop the latch WITHOUT deciding to send. For the session edge (module unload /
    /// disconnect), where the connection that owned the "typing" state is already gone.</summary>
    public static void Reset() => RustHost.ChatTypingReset();

    /// <summary>Vanilla chat-prompt mode for a channel, as the event's integer payload. Read off the
    /// <c>ParseChatString</c> dispatch on <c>prompt+0x940</c>: 1 Whisper, 2 Shout, 3 Party, 4 DM, and
    /// anything else Talk. Tell has no mode of its own -- vanilla reaches it by typing "/tell" in Talk
    /// mode (<c>PrepChatPromptForTell</c> only prefills the text), so it reports Talk.</summary>
    public static int ModeOf(Channel ch)
    {
        int tag = ch switch
        {
            Channel.Talk    => 0,
            Channel.Whisper => 1,
            Channel.Shout   => 2,
            Channel.Party   => 3,
            Channel.DM      => 4,
            Channel.Tell    => 5,
            _               => 0,
        };
        return RustHost.ChatTypingModeOf(tag);
    }

    /// <summary>Off-device proof of the latch's state machine and the channel-to-mode map.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        Reset();
        check.Expect(!Focused, "starts unfocused");
        check.Expect(Unfocus() == false, "unfocus while not typing sends nothing");
        check.Expect(Focus(), "first focus sends");
        check.Expect(Focused, "latched after focus");
        check.Expect(Focus() == false, "repeat focus sends nothing");
        check.Expect(Unfocus(), "first unfocus sends");
        check.Expect(!Focused, "unlatched after unfocus");
        check.Expect(Unfocus() == false, "repeat unfocus sends nothing");
        check.Expect(Focus(), "re-open after a close sends again");

        // Reset is the session edge: it drops the latch silently, and the next open still sends.
        Reset();
        check.Expect(!Focused, "reset drops the latch");
        check.Expect(Focus(), "focus after reset sends");
        Reset();

        check.Expect(ModeOf(Channel.Talk) == 0 && ModeOf(Channel.Tell) == 0, "talk and tell both report chat mode 0");
        check.Expect(ModeOf(Channel.Whisper) == 1, "whisper is mode 1");
        check.Expect(ModeOf(Channel.Shout) == 2, "shout is mode 2");
        check.Expect(ModeOf(Channel.Party) == 3, "party is mode 3");
        check.Expect(ModeOf(Channel.DM) == 4, "dm is mode 4");

        log.Info(check.Ok ? "TypingSignal.SelfCheck OK" : "TypingSignal.SelfCheck had failures");
    }
}
