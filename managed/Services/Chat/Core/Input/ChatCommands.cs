using CX.Framework;

namespace CX.Services.Chat.Core;

/// <summary>
/// Parses a leading channel slash-command off a submitted line. Pure -- text in, (channel, rest) out, no
/// native refs -- so it self-checks off-device. The words are vanilla's ParseChatString's and no others:
/// <c>/s /w /p /tk /talk /dm</c>, the tells, and the three that are not channels (<see cref="ChatAction"/>). A
/// word with no space after it sends the whole line, slash included, on its channel, as vanilla does. Any other
/// slash is sent as-is on the current channel.
/// </summary>
public static class ChatCommands
{
    /// <summary>Vanilla's slash words that send no chat line.</summary>
    public enum ChatAction
    {
        None,
        /// <summary><c>/d</c>: run the rest as a console command, for a game master or in debug mode; swallowed otherwise.</summary>
        Console,
        /// <summary><c>/invite</c>: invite the character the rest names into the party.</summary>
        Invite,
        /// <summary><c>/accept</c>: accept the pending party invitation.</summary>
        Accept,
    }

    /// <summary>Which of vanilla's non-channel words <paramref name="text"/> opens, with what follows its one
    /// space (the whole line when no space does) and whether a space did: <c>/invite</c> reports a miss only then.</summary>
    public static ChatAction Action(string text, out string arg, out bool spaced)
    {
        arg = ""; spaced = false;
        if (string.IsNullOrEmpty(text)) return ChatAction.None;
        RustParsedCommand r = RustHost.ChatParseCommand(text);
        ChatAction act = r.Channel switch { 6 => ChatAction.Console, 7 => ChatAction.Invite, 8 => ChatAction.Accept, _ => ChatAction.None };
        if (act == ChatAction.None) return act;
        arg = r.RestLen == 0 ? "" : text.Substring((int)r.RestStart, (int)r.RestLen);
        spaced = r.HasTarget != 0;
        return act;
    }

    /// <summary>Map a leading <c>/token</c> to a send channel, an optional quoted tell target, and the
    /// remaining message. <c>/t "Alice" hi</c> → <c>(Tell, "Alice", "hi")</c>;
    /// <c>/s hi</c> → <c>(Shout, null, "hi")</c>; plain text → <c>(null, null, original)</c>.</summary>
    public static (Channel? channel, string? tellTarget, string rest) Parse(string text) => Parse(text, out _, out _);

    /// <summary>As <see cref="Parse(string)"/>, and whether the command names its target by PLAYER name
    /// (<c>/tp</c>, <c>/tellplayer</c>) where <c>/t</c>, <c>/tell</c> and <c>/o</c> name a character.</summary>
    public static (Channel? channel, string? tellTarget, string rest) Parse(string text, out bool tellByPlayer)
        => Parse(text, out tellByPlayer, out _);

    /// <summary>As <see cref="Parse(string, out bool)"/>, and whether the target is left for the server to look up
    /// (<c>/o</c>). A tell's target and message split as vanilla's <c>ParseChatString</c> splits them: a quoted
    /// target or a first word, nothing trimmed; <paramref name="text"/> with a tell command and no target sends
    /// nothing, so its rest is empty. The target is non-null whenever one was typed, the empty one too.</summary>
    public static (Channel? channel, string? tellTarget, string rest) Parse(string text, out bool tellByPlayer, out bool tellByServer)
    {
        tellByPlayer = tellByServer = false;
        if (string.IsNullOrEmpty(text)) return (null, null, text);
        RustParsedCommand r = RustHost.ChatParseCommand(text);
        tellByPlayer = r.TargetByPlayer != 0;
        tellByServer = r.TargetByServer != 0;
        Channel? ch = r.Channel switch
        {
            0 => Channel.Talk,
            1 => Channel.Whisper,
            2 => Channel.Shout,
            3 => Channel.Party,
            4 => Channel.DM,
            5 => Channel.Tell,
            _ => null,
        };
        if (ch is null) return (null, null, text);
        string? target = r.HasTarget != 0 ? text.Substring((int)r.TargetStart, (int)r.TargetLen) : null;
        string rest = r.RestLen == 0 ? "" : text.Substring((int)r.RestStart, (int)r.RestLen);
        return (ch, target, rest);
    }

    /// <summary>Detect vanilla's leading <c>##</c> console-command prefix (<c>CGuiInGameChatPrompt::ParseChatString</c>)
    /// and return the command payload after <c>##</c> (empty string for bare <c>##</c>).</summary>
    public static bool TryParseConsole(string text, out string command)
    {
        if (!string.IsNullOrEmpty(text) && RustHost.ChatParseConsole(text, out int start, out int len))
        {
            command = len == 0 ? "" : text.Substring(start, len);
            return true;
        }
        command = "";
        return false;
    }

    /// <summary>Off-device proof of the command grammar (surfaces in run-demo's cx.log).</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        check.Expect(Parse("/s hi") == (Channel.Shout, null, "hi"), "shout with message");
        check.Expect(Parse("/s") == (Channel.Shout, null, "/s"), "a bare command sends the whole line on its channel, as vanilla does");
        check.Expect(Parse("/s ") == (Channel.Shout, null, ""), "a command and its space send an empty message, as vanilla does");
        check.Expect(Parse("/tk hi") == (Channel.Talk, null, "hi") && Parse("/talk hi") == (Channel.Talk, null, "hi"), "/tk and /talk say it aloud");
        check.Expect(Parse("/W  Hello") == (Channel.Whisper, null, " Hello"), "case-insensitive, and only the one space after the command is dropped, as vanilla drops it");
        check.Expect(Parse("/p lets go") == (Channel.Party, null, "lets go"), "party");
        check.Expect(Parse("/party lets go") == ((Channel?)null, null, "/party lets go") && Parse("/shout x") == ((Channel?)null, null, "/shout x")
                     && Parse("/whisper x") == ((Channel?)null, null, "/whisper x"), "vanilla has no long word for party, shout or whisper: they go out as typed");
        check.Expect(Parse("/dm secret") == (Channel.DM, null, "secret"), "dm with a message sends it on DM, as vanilla does");
        check.Expect(Parse("/DM  secret") == (Channel.DM, null, " secret"), "dm is case-insensitive");
        check.Expect(Parse("/dm") == (Channel.DM, null, "/dm"), "bare dm sends the line on the DM channel, as vanilla does");
        check.Expect(Parse("/dm ") == (Channel.DM, null, ""), "dm and its space send an empty DM message");
        check.Expect(Parse("/o") == (Channel.Tell, "", "/o"), "bare /o sends the line to an empty name, as vanilla does");
        check.Expect(Parse("/tell") == (Channel.Tell, null, ""), "a bare tell word sends nothing");
        check.Expect(Action("/d dm_god", out string arg, out bool spaced) == ChatAction.Console && arg == "dm_god", "/d is the console word");
        check.Expect(Action("/invite Jane Bond", out arg, out spaced) == ChatAction.Invite && arg == "Jane Bond" && spaced, "/invite takes the rest of the line as a character name, unquoted");
        check.Expect(Action("/invite", out arg, out spaced) == ChatAction.Invite && arg == "/invite" && !spaced, "a bare /invite looks up the line itself and reports no miss");
        check.Expect(Action("/ACCEPT", out arg, out spaced) == ChatAction.Accept, "/accept, in any case");
        check.Expect(Action("/s hi", out arg, out spaced) == ChatAction.None && Action("hi", out arg, out spaced) == ChatAction.None
                     && Parse("/invite Bob") == ((Channel?)null, null, "/invite Bob"), "a channel word is no action, and an action is no channel");
        check.Expect(Parse("/o Bob hi there") == (Channel.Tell, "Bob", "hi there"), "/o names its target unquoted, as vanilla does");
        check.Expect(Parse("/o \"A B\" hey") == (Channel.Tell, "A B", "hey"), "/o takes a quoted target too");
        check.Expect(Parse("/o Bob") == (Channel.Tell, "", "Bob"), "/o with no space after its word sends the word to an empty name, as vanilla does");
        check.Expect(Parse("/o Bob hi", out _, out bool byServer) == (Channel.Tell, "Bob", "hi") && byServer, "/o leaves its target to the server");
        check.Expect(Parse("/t Bob hi", out _, out byServer) == (Channel.Tell, "Bob", "hi") && !byServer, "/t looks its target up on the client");
        check.Expect(Parse("hello") == (null, null, "hello"), "plain text untouched");
        check.Expect(Parse("/unknown x") == (null, null, "/unknown x"), "unknown slash sent verbatim");
        check.Expect(Parse("") == (null, null, ""), "empty");

        // Tell with quoted target
        check.Expect(Parse("/t \"Alice\" hi") == (Channel.Tell, "Alice", "hi"), "tell with quoted target");
        check.Expect(Parse("/tp \"Bob\"") == (Channel.Tell, "Bob", ""), "tell target, no message");
        check.Expect(Parse("/tell \"A B\" hey") == (Channel.Tell, "A B", "hey"), "tell target with space");
        check.Expect(Parse("/t Bob hi there") == (Channel.Tell, "Bob", "hi there"), "an unquoted target is the first word, as vanilla reads it");
        check.Expect(Parse("/t hi") == (Channel.Tell, null, ""), "a lone word after /t is a target with no message: nothing to send");
        check.Expect(Parse("/t \"Bob hi") == (Channel.Tell, null, ""), "an unclosed quote sends nothing");
        check.Expect(Parse("/t \"\" hi") == (Channel.Tell, "", "hi"), "empty quotes are an empty target, looked up like any other");
        check.Expect(Parse("/t \"Bob\"hi") == (Channel.Tell, "Bob", "hi"), "the message starts right after the closing quote");
        check.Expect(Parse("/t \"Bob\"  hi") == (Channel.Tell, "Bob", " hi"), "only one space after the closing quote is skipped");
        check.Expect(Parse("/tp \"Bob\" hi", out bool byPlayer) == (Channel.Tell, "Bob", "hi") && byPlayer, "/tp names a player");
        check.Expect(Parse("/TELLPLAYER \"Bob\" hi", out byPlayer) == (Channel.Tell, "Bob", "hi") && byPlayer, "/tellplayer names a player");
        check.Expect(Parse("/t \"Bob\" hi", out byPlayer) == (Channel.Tell, "Bob", "hi") && !byPlayer, "/t names a character");
        check.Expect(Parse("/o Bob hi", out byPlayer) == (Channel.Tell, "Bob", "hi") && !byPlayer, "/o names a character");
        check.Expect(Parse("/s hi", out byPlayer) == (Channel.Shout, null, "hi") && !byPlayer, "no tell, no player name");

        // Vanilla ## console prefix (CGuiInGameChatPrompt::ParseChatString)
        check.Expect(TryParseConsole("##DebugMode 1", out string cc) && cc == "DebugMode 1", "## extracts console command");
        check.Expect(TryParseConsole("## DebugMode 1", out cc) && cc == " DebugMode 1", "## preserves space after prefix for FuncInterp");
        check.Expect(TryParseConsole("##", out cc) && cc == "", "bare ## matches with empty payload");
        check.Expect(TryParseConsole("###foo", out cc) && cc == "#foo", "### strips only the leading ##");
        check.Expect(!TryParseConsole("#DebugMode 1", out cc) && cc == "", "single # is not a console command");
        check.Expect(!TryParseConsole(" ##DebugMode 1", out cc) && cc == "", "leading space before ## is plain chat");
        check.Expect(!TryParseConsole("/s ##DebugMode 1", out cc) && cc == "", "slash before ## is not a console command");
        check.Expect(!TryParseConsole("", out cc) && cc == "", "empty string is not a console command");

        log.Info(check.Ok ? "ChatCommands.SelfCheck PASS" : "ChatCommands.SelfCheck had FAILURES");
    }
}
