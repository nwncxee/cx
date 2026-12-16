using CX.Framework;

namespace CX.Services.Chat.Core;

/// <summary>
/// Parses a leading channel slash-command off a submitted line. Pure -- text in, (channel, rest) out, no
/// native refs -- so it self-checks off-device. The channel tokens are vanilla's ParseChatString's. A bare
/// <c>/dm</c> is sent as-is, since servers run their own DM command under that name. Any other slash is sent as-is.
/// </summary>
public static class ChatCommands
{
    /// <summary>Map a leading <c>/token</c> to a send channel, an optional quoted tell target, and the
    /// remaining message. <c>/t "Alice" hi</c> → <c>(Tell, "Alice", "hi")</c>;
    /// <c>/s hi</c> → <c>(Shout, null, "hi")</c>; plain text → <c>(null, null, original)</c>.</summary>
    // ponytail: /t takes a quoted target only (the portrait-click prefill); /o's unquoted first word is vanilla's own grammar
    public static (Channel? channel, string? tellTarget, string rest) Parse(string text) => Parse(text, out _);

    /// <summary>As <see cref="Parse(string)"/>, and whether the command names its target by PLAYER name
    /// (<c>/tp</c>, <c>/tellplayer</c>) where <c>/t</c>, <c>/tell</c> and <c>/o</c> name a character.</summary>
    public static (Channel? channel, string? tellTarget, string rest) Parse(string text, out bool tellByPlayer)
    {
        tellByPlayer = false;
        if (string.IsNullOrEmpty(text)) return (null, null, text);
        RustParsedCommand r = RustHost.ChatParseCommand(text);
        tellByPlayer = r.TargetByPlayer != 0;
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
        check.Expect(Parse("/s") == (Channel.Shout, null, ""), "bare switch, no message");
        check.Expect(Parse("/W  Hello") == (Channel.Whisper, null, "Hello"), "case-insensitive + trimmed rest");
        check.Expect(Parse("/party lets go") == (Channel.Party, null, "lets go"), "long alias");
        check.Expect(Parse("/dm secret") == (Channel.DM, null, "secret"), "dm with a message sends it on DM, as vanilla does");
        check.Expect(Parse("/DM  secret") == (Channel.DM, null, "secret"), "dm is case-insensitive");
        check.Expect(Parse("/dm") == ((Channel?)null, null, "/dm"), "bare dm passes through whole, for the server's own /dm command");
        check.Expect(Parse("/dm ") == ((Channel?)null, null, "/dm "), "dm with no message passes through too");
        check.Expect(Parse("/o Bob hi there") == (Channel.Tell, "Bob", "hi there"), "/o names its target unquoted, as vanilla does");
        check.Expect(Parse("/o \"A B\" hey") == (Channel.Tell, "A B", "hey"), "/o takes a quoted target too");
        check.Expect(Parse("/o Bob") == (Channel.Tell, "Bob", ""), "/o target, no message");
        check.Expect(Parse("hello") == (null, null, "hello"), "plain text untouched");
        check.Expect(Parse("/unknown x") == (null, null, "/unknown x"), "unknown slash sent verbatim");
        check.Expect(Parse("") == (null, null, ""), "empty");

        // Tell with quoted target
        check.Expect(Parse("/t \"Alice\" hi") == (Channel.Tell, "Alice", "hi"), "tell with quoted target");
        check.Expect(Parse("/tp \"Bob\"") == (Channel.Tell, "Bob", ""), "tell target, no message");
        check.Expect(Parse("/tell \"A B\" hey") == (Channel.Tell, "A B", "hey"), "tell target with space");
        check.Expect(Parse("/t hi") == (Channel.Tell, null, "hi"), "tell without quotes = no target");
        check.Expect(Parse("/t \"\" hi") == (Channel.Tell, null, "\"\" hi"), "empty quotes = no target (close at 1, not >1)");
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
