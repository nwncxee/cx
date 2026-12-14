using CX.Framework;

namespace CX.Services.Chat.Core;

/// <summary>
/// Roleplay markup of the line being typed: <c>*emotes*</c>, <c>"speech"</c> and <c>((out of character))</c>,
/// one class per UTF-16 char in a single left-to-right scan. Pure Core (no native refs, no allocation) so the
/// renderer can classify per keystroke. An unclosed marker deliberately colours to the end of the line: the
/// player sees the forgotten closing <c>*</c> before pressing Enter instead of after the server echoes it.
/// </summary>
public static class InputMarkup
{
    /// <summary>The classes <see cref="Classify"/> writes; the renderer maps each to a colour.</summary>
    public const byte Plain = 0, Emote = 1, Speech = 2, Ooc = 3;

    /// <summary>Classify every UTF-16 char of <paramref name="text"/> into <paramref name="cls"/>, which must be
    /// at least <c>text.Length</c> long. Inside an emote a <c>"</c> does not switch, inside speech a <c>*</c> does
    /// not, and inside OOC nothing does; a leading slash-command token (plus a tell's quoted target) stays
    /// <see cref="Plain"/> so the command itself is never painted as markup.</summary>
    public static void Classify(string text, Span<byte> cls) => RustHost.ChatClassifyMarkup(text, cls);

    /// <summary>Off-device proof of the markup grammar (surfaces in run-demo's cx.log).</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        static string Classes(string text)
        {
            Span<byte> cls = new byte[text.Length];
            Classify(text, cls);
            var sb = new System.Text.StringBuilder(text.Length);
            for (int i = 0; i < text.Length; i++) sb.Append((char)('0' + cls[i]));
            return sb.ToString();
        }

        check.Expect(Classes("*nods* \"Hi.\" ((brb))") == "11111102222203333333", "emote, speech and OOC segments, markers included");
        check.Expect(Classes("*nods") == "11111", "unclosed emote colours to the end of the line");
        check.Expect(Classes("\"hi") == "222", "unclosed speech colours to the end of the line");
        check.Expect(Classes("((brb") == "33333", "unclosed OOC colours to the end of the line");
        check.Expect(Classes("*says \"hi\" loud*") == "1111111111111111", "a quote inside an emote does not switch");
        check.Expect(Classes("\"a *b* c\"") == "222222222", "an asterisk inside speech does not switch");
        check.Expect(Classes("((a *b* \"c\"))") == "3333333333333", "nothing switches inside OOC");
        check.Expect(Classes("/t \"Bob\" *waves*") == "0000000001111111", "tell command and quoted target stay plain, the emote colours");
        check.Expect(Classes("/s hello") == "00000000", "a plain command line is plain");
        check.Expect(Classes("/s *waves*") == "0001111111", "an emote after a command token still colours");
        check.Expect(Classes("/t hi \"x\"") == "000000222", "tell without a quoted target: the quote is speech");
        check.Expect(Classes("##SetVar \"foo\" *bar* ((baz))") == "0000000000000000000000000000", "console command line stays plain");
        check.Expect(Classes("#*nods*") == "0111111", "single # is not a console command; emote still colours");
        check.Expect(Classes("") == "", "empty string");

        log.Info(check.Ok ? "InputMarkup.SelfCheck PASS" : "InputMarkup.SelfCheck had FAILURES");
    }
}
