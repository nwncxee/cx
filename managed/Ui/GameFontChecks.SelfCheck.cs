using CX.Framework;
using static CX.Ui.FontRegistryApprovedExamples;

namespace CX.Ui;

/// <summary>The game's own fonts as <c>default</c> and as the font of its chat, over stand-ins: the game's cannot ship with
/// the check, so DejaVu Sans Condensed plays <c>fnt_default</c> and its bold <c>fnt_default_hr</c>. Oracle: the fixtures' own
/// name tables, and the literals written here.</summary>
internal static class GameFontChecks
{
    private const string Plain = "DejaVuSansCondensed.ttf", Large = "DejaVuSansCondensed-Bold.ttf";
    private const string PlainName = "DejaVu Sans Condensed", LargeName = "DejaVu Sans Condensed Bold";

    /// <summary>Runs <paramref name="body"/> as after a content scan that found the named fixtures under the game's two
    /// resrefs, and puts the registry back as before any scan.</summary>
    private static bool WithGameFonts(string? plain, string? large, Func<bool> body)
    {
        Scan(plain, large);
        try { return body(); }
        finally { FontRegistry.UseLargeChat(true); Scan(null, null); }
    }

    private static void Scan(string? plain, string? large)
    {
        FontRegistry.UseGameFonts(plain == null ? null : Fixture(plain), large == null ? null : Fixture(large));
        FontRegistry.Bind(FontRegistry.DefaultName);
    }

    private static string? Default() => FullNameOf(FontRegistry.DefaultName);

    /// <summary>What a window set to the game's chat font draws in now.</summary>
    private static string? ChatFont() => FullNameOf(FontRegistry.FaceKey(FontRegistry.ChatName, FontRegistry.Regular, FontRegistry.StyleNormal));

    internal static void SelfCheck(Checker check, string dir)
    {
        FontCatalog noto = FontCatalog.Scan(null, new[] { Path.Combine(dir, "narrow") });

        Example(check, "default is DejaVu Sans until the content is read, then the game's font, then DejaVu Sans when it leaves", () =>
            Default() == "DejaVu Sans" && WithGameFonts(Plain, Large, () => Default() == PlainName) && Default() == "DejaVu Sans");

        Example(check, "the bold, light and slanted faces of default stay DejaVu Sans's beside the game's font", () => WithGameFonts(Plain, Large, () =>
            FullNameOf(FontRegistry.FaceKey(FontRegistry.DefaultName, 700, FontRegistry.StyleNormal)) == "DejaVu Sans Bold"
            && FullNameOf(FontRegistry.FaceKey(FontRegistry.DefaultName, 200, FontRegistry.StyleNormal)) == "DejaVu Sans ExtraLight"
            && FullNameOf(FontRegistry.FaceKey(FontRegistry.DefaultName, 400, FontRegistry.StyleItalic)) == "DejaVu Sans Oblique"));

        Example(check, "a game font the bake refuses leaves default on DejaVu Sans", () => WithGameFonts(Plain, Large, () =>
        {
            FontRegistry.Refuse(FontRegistry.DefaultName);
            return FontRegistry.Bind(FontRegistry.DefaultName) && Default() == "DejaVu Sans";
        }));

        Example(check, "the game's chat font follows its Large Font option, and so does its size", () => WithGameFonts(Plain, Large, () =>
        {
            bool on = ChatFont() == LargeName && FontRegistry.StockChatPx == 16;
            bool moved = FontRegistry.UseLargeChat(false) && !FontRegistry.UseLargeChat(false);
            return on && moved && ChatFont() == PlainName && FontRegistry.StockChatPx == 14
                && FontRegistry.UseLargeChat(true) && ChatFont() == LargeName;
        }));

        Example(check, "with one of the two fonts the game's chat font is that one; with neither, or a refused one, default's", () =>
            WithGameFonts(Plain, null, () => ChatFont() == PlainName) && WithGameFonts(null, Large, () => ChatFont() == LargeName)
            && ChatFont() == "DejaVu Sans"
            && WithGameFonts(null, Large, () =>
            {
                FontRegistry.Refuse(FontRegistry.FaceKey(FontRegistry.ChatName, FontRegistry.Regular, FontRegistry.StyleNormal));
                return ChatFont() == "DejaVu Sans";
            }));

        Example(check, "every Typeface list offers the game's chat font by its label, second, once the content is read", () => WithFonts(noto, FontCatalog.Empty, () =>
        {
            Knob<string> row = Window("cx-fontcheck-chatname").Typeface;
            bool offers(Knob<string> k) => k.Choices.Length > 1 && k.Choices[0] == FontRegistry.DefaultName && k.Choices[1] == "Game chat font";
            return !offers(row) && WithGameFonts(Plain, Large, () => offers(row) && offers(UiKnobs.Typeface)
                && FontRegistry.Names[1] == FontRegistry.ChatName && FontRegistry.Labels[1] == FontRegistry.ChatLabel) && !offers(row);
        }));

        Example(check, "the game's chat font has no weight or style rows", () => WithGameFonts(Plain, Large, () =>
            WithUi(FontRegistry.ChatName, 700, FontRegistry.StyleItalic, () =>
                !UiKnobs.FontWeight!.ShowIf!() && !UiKnobs.FontStyle!.ShowIf!() && FullNameOf(FontRegistry.UiFace()) == LargeName)));

        Example(check, "a saved game chat font waits for the content", () =>
            UiKnobs.Typeface.TryParse(FontRegistry.ChatName, out string v) && v == FontRegistry.ChatName);

        Example(check, "DejaVu Sans is a choice with no such font installed, and draws the files CX ships", () => WithFonts(noto, FontCatalog.Empty, () =>
            WithGameFonts(Plain, Large, () =>
                UiKnobs.Typeface.Choices.Count(n => n == "DejaVu Sans") == 1
                && ReferenceEquals(FontRegistry.Bytes(FontRegistry.FaceKey("DejaVu Sans", 400, FontRegistry.StyleNormal)), FontRegistry.Bytes(FontRegistry.EmbeddedName))
                && FullNameOf(FontRegistry.FaceKey("DejaVu Sans", 700, FontRegistry.StyleNormal)) == "DejaVu Sans Bold"
                && FullNameOf(FontRegistry.FaceKey("DejaVu Sans", 400, FontRegistry.StyleItalic)) == "DejaVu Sans Oblique")));

        foreach (int cp in new[] { 0x2018, 0x2019, 0x201C, 0x201D, 0x201E, 0x2022, 0x2026, 0x20AC, 0x2122 })
            check.Expect(Array.Exists(TextRig.Ranges, r => !r.icon && cp >= r.lo && cp <= r.hi), $"U+{cp:X4} is drawn as text");
    }
}
