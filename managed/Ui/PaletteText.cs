using System;
using System.Collections.Generic;
using System.Text;
using CX.Framework;

namespace CX.Ui;

/// <summary>The palette file a player shares or a server ships (<c>cxpal_&lt;id&gt;</c>): <c>key=value</c> lines,
/// <c>#</c> comments. <c>name</c> is the label, <c>base</c> a built-in palette the unnamed roles come from (slate when
/// absent), and every other key is a lowercase <see cref="Role"/> with a <c>#RRGGBB</c> or <c>#RRGGBBAA</c> colour.</summary>
public static class PaletteText
{
    /// <summary>A role's row label in the custom palette editor, index-aligned with <see cref="Role"/>.</summary>
    public static readonly string[] Labels =
    {
        "Window", "Window border", "Title bar", "Category column", "Submenu column", "Column divider", "Selected category",
        "Accent", "Accent, bright", "Input box", "Selection", "Text", "Text, secondary", "Text, faint", "Grip and icons",
        "Highlight text", "Switch off", "Control frame", "Control frame, dim", "Scroll track", "List", "Master row",
        "Notice strip", "Notice strip border", "Warning", "Disabled", "Badge frame", "Good",
    };

    /// <summary>A file's palette over its base (<c>rrggbbaa</c> per role); false (with <paramref name="error"/>) on the first
    /// bad line, so a broken file is refused whole rather than half-applied.</summary>
    public static bool TryParse(string text, Func<string, uint[]?> baseOf, out string label, out uint[] rgba, out string error)
    {
        label = ""; error = "";
        rgba = (uint[])(baseOf("slate") ?? throw new InvalidOperationException("slate is built in")).Clone();
        var set = new List<(int, uint)>();
        int n = 0;
        foreach (string raw in text.Split('\n'))
        {
            n++;
            byte[] utf8 = Encoding.UTF8.GetBytes(raw);
            RustParsedPaletteLine p = RustHost.UiChromeParsePaletteLine(utf8);
            switch (p.Kind)
            {
                case RustHost.PalLineEmpty:
                    continue;
                case RustHost.PalLineErrNoEq:
                    error = $"line {n}: not key=value";
                    return false;
                case RustHost.PalLineName:
                {
                    string val = Encoding.UTF8.GetString(utf8, (int)p.ValStart, (int)(p.ValEnd - p.ValStart));
                    int cap = RustHost.UiChromeClampLabelLen(val.Length);
                    label = val.Length > cap ? val[..cap] : val;
                    continue;
                }
                case RustHost.PalLineBase:
                {
                    string val = Encoding.UTF8.GetString(utf8, (int)p.ValStart, (int)(p.ValEnd - p.ValStart));
                    uint[]? b = baseOf(val.ToLowerInvariant());
                    if (b == null) { error = $"line {n}: no built-in palette '{val}'"; return false; }
                    rgba = (uint[])b.Clone();
                    continue;
                }
                case RustHost.PalLineErrBadRole:
                {
                    string key = Encoding.UTF8.GetString(utf8, (int)p.KeyStart, (int)(p.KeyEnd - p.KeyStart)).ToLowerInvariant();
                    error = $"line {n}: '{key}' is not a colour role";
                    return false;
                }
                case RustHost.PalLineErrBadHex:
                {
                    string val = Encoding.UTF8.GetString(utf8, (int)p.ValStart, (int)(p.ValEnd - p.ValStart));
                    error = $"line {n}: '{val}' is not #RRGGBB or #RRGGBBAA";
                    return false;
                }
                case RustHost.PalLineRole:
                    set.Add((p.RoleIdx, p.Rgba));
                    break;
            }
        }
        foreach (var (roleIdx, c) in set) _ = RustHost.UiChromeApplyPaletteSlot(rgba, roleIdx, c);
        return true;
    }

    /// <summary>The palette as a shareable file: every role written out (<c>#rrggbb</c> when opaque, <c>#rrggbbaa</c> when
    /// translucent), so it reads the same against any base.</summary>
    public static string Format(string label, uint[] rgba)
    {
        var sb = new StringBuilder("# CX palette: save as cxpal_<id>.txt in override/, or ship it in a hak or NWSync.\n");
        sb.Append("name=").Append(label).Append('\n');
        foreach (Role r in Enum.GetValues<Role>())
            sb.Append(RustHost.UiChromeFormatPaletteRoleLine((int)r, rgba[(int)r]));
        return sb.ToString();
    }

    /// <summary>Off-device. Oracle: hand-written palette files and the colours they name -- a role overrides the
    /// base (<c>#RRGGBB</c> opaque, <c>#RRGGBBAA</c> translucent), unnamed roles keep it, a bad line refuses the file,
    /// and a formatted palette parses back to itself.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        static uint[]? Base(string id) => id switch
        {
            "slate" => Fill(0x111111ffu), "ember" => Fill(0x222222ffu), _ => null,
        };
        static uint[] Fill(uint c) { var a = new uint[Enum.GetValues<Role>().Length]; Array.Fill(a, c); return a; }
        check.Expect(Labels.Length == Enum.GetValues<Role>().Length, "every role has a label");
        check.Expect(TryParse("# mine\nname=Dusk\naccent=#ff8000\n", Base, out string l, out uint[] p, out _)
                     && l == "Dusk" && p[(int)Role.Accent] == 0xff8000ffu && p[(int)Role.Tx] == 0x111111ffu, "a role overrides slate; #RRGGBB is opaque and the rest stay");
        check.Expect(TryParse("base=ember\nTX = #010203\n", Base, out _, out p, out _)
                     && p[(int)Role.Tx] == 0x010203ffu && p[(int)Role.Accent] == 0x222222ffu, "base picks the fallback; keys are case-blind");
        check.Expect(TryParse("accent=#ff800080\npanelbg=#00000000\n", Base, out _, out p, out _)
                     && p[(int)Role.Accent] == 0xff800080u && p[(int)Role.PanelBg] == 0x00000000u && p[(int)Role.Tx] == 0x111111ffu,
                     "#RRGGBBAA parses with exact alpha while unnamed roles keep base");
        foreach (string bad in new[] { "accent=#fff\n", "accent=#ff80001\n", "accent=#ff8000123\n", "accent=ff8000\n" })
            check.Expect(!TryParse(bad, Base, out _, out _, out string e1) && e1.StartsWith("line 1"), $"malformed colour '{bad.Trim()}' is refused");
        check.Expect(!TryParse("name=x\nsparkle=#ffffff\n", Base, out _, out _, out string e2) && e2.StartsWith("line 2"), "an unknown role is refused");
        check.Expect(!TryParse("base=neon\n", Base, out _, out _, out _), "an unknown base is refused");
        check.Expect(!TryParse("accent\n", Base, out _, out _, out _), "a line without = is refused");
        var round = Fill(0x0a0b0c80u); round[(int)Role.Warn] = 0xd9a35affu; round[(int)Role.Border] = 0x00000000u;
        string txt = Format("Round", round);
        check.Expect(txt.Contains("warn=#d9a35a\n", StringComparison.Ordinal)
                     && txt.Contains("panelbg=#0a0b0c80\n", StringComparison.Ordinal)
                     && txt.Contains("border=#00000000\n", StringComparison.Ordinal),
                     "Format writes #rrggbb when opaque and #rrggbbaa when translucent");
        check.Expect(TryParse(txt, Base, out l, out p, out _) && l == "Round"
                     && p[(int)Role.Warn] == 0xd9a35affu && p[(int)Role.PanelBg] == 0x0a0b0c80u && p[(int)Role.Border] == 0x00000000u,
                     "a formatted palette parses back to itself");
        log.Info(check.Ok ? "PaletteText.SelfCheck: passed" : "PaletteText.SelfCheck: FAILED");
    }
}
