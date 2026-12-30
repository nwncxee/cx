using System;
using System.Collections.Generic;
using System.Globalization;
using CX.Framework;

using CX.Ui;

namespace CX.Services.Chat.Core;

/// <summary>
/// The per-window chat state as key/value pairs: rect, toggles, input side, send channel, look (animation,
/// outline, timestamps, background opacity and shape) and the ordered tab list with each tab's text filters, one <see cref="WindowConfig"/> per window. Window
/// keys use <c>w&lt;N&gt;.</c> prefixes, tab keys <c>w&lt;N&gt;.t&lt;M&gt;.</c>; the pairs live in the <c>chat</c>
/// group's Hidden bag (<see cref="ChatKnobs.Windows"/>). Pure, so <see cref="SelfCheck"/> round-trips it off-device.
/// </summary>
public sealed class ChatConfig
{
    /// <summary>Per-window configs, indexed by window number. Index 0 = Main. Empty on a fresh config (the
    /// shell's hardcoded defaults apply).</summary>
    public readonly List<WindowConfig> Windows = new();

    /// <summary>How many retired per-window colour keys the file carried. They are dropped on read and never
    /// written back; the shell logs the count once, so an old <c>cx.cfg</c> is ignored rather than fatal.</summary>
    public int RetiredColorKeys;

    /// <summary>Key prefix of the retired per-window colour overrides, as an old <c>cx.cfg</c> still spells it.</summary>
    private const string RetiredColorPrefix = "col.";

    /// <summary>Tab field prefix of a per-channel text filter: <c>w&lt;N&gt;.t&lt;M&gt;.filter.&lt;channel flag, hex&gt;</c> =
    /// <c>&lt;kind&gt;:&lt;text&gt;</c>, the kind one of <see cref="FilterKindNames"/>, with <see cref="FilterNameSuffix"/>
    /// after it when the filter reads the speaker's name too.</summary>
    private const string FilterPrefix = "filter.";

    /// <summary>A filter kind's name in the file, indexed by <see cref="FilterKind"/>.</summary>
    private static readonly string[] FilterKindNames = { "regex", "starts", "contains", "ends" };

    private const string FilterNameSuffix = "+name";

    /// <summary>An input mode's and a pane's name in the file, indexed by <see cref="InputMode"/> and <see cref="ChatPane"/>.</summary>
    private static readonly string[] InputModeNames = { "typing", "attached", "bar" }, PaneNames = { "whole", "left", "right" };
    private const string GameLookName = "game";

    /// <summary>Split a filter's file value <c>&lt;kind&gt;[+name]:&lt;text&gt;</c>; false when it names no kind or holds no text.</summary>
    private static bool TryReadFilter(string val, out FilterKind kind, out bool withName, out string pattern)
    {
        kind = default; withName = false; pattern = "";
        int colon = val.IndexOf(':');
        if (colon < 0) return false;
        string head = val[..colon];
        withName = head.EndsWith(FilterNameSuffix, StringComparison.Ordinal);
        if (withName) head = head[..^FilterNameSuffix.Length];
        int k = Array.IndexOf(FilterKindNames, head);
        if (k < 0) return false;
        kind = (FilterKind)k;
        pattern = val[(colon + 1)..].Trim();
        return pattern.Length > 0;
    }

    // ponytail: 64 windows/tabs is well past any sane use; caps a hand-edited w999999.x=5 from OOMing.
    private const int MaxIndex = 64;

    /// <summary>Get or create the <see cref="WindowConfig"/> at <paramref name="i"/>, filling gaps with
    /// default instances. Returns null for out-of-range indices (corrupt-file guard).</summary>
    private WindowConfig? EnsureWindow(int i)
    {
        if (i < 0 || i >= MaxIndex) return null;
        while (Windows.Count <= i) Windows.Add(new WindowConfig());
        return Windows[i];
    }

    /// <summary>Every persisted pair, in window order.</summary>
    public List<KeyValuePair<string, string>> Pairs()
    {
        var ci = CultureInfo.InvariantCulture;
        var o = new List<KeyValuePair<string, string>>();
        void Put(string k, string v) => o.Add(new KeyValuePair<string, string>(k, v));
        for (int wi = 0; wi < Windows.Count; wi++)
        {
            var w = Windows[wi];
            string p = "w" + wi.ToString(ci) + ".";
            Put(p + "x", w.X.ToString(ci)); Put(p + "y", w.Y.ToString(ci));
            Put(p + "w", w.W.ToString(ci)); Put(p + "h", w.H.ToString(ci));
            Put(p + "toggles", w.Toggles.ToString(ci));
            Put(p + "inputtop", w.InputOnTop ? "1" : "0");
            Put(p + "sendch", w.SendChannel.ToString(ci));
            if (w.AnimEnabled is bool ae) Put(p + "anim", ae ? "1" : "0");
            if (w.HoldSec is float hs) Put(p + "hold", hs.ToString(ci));
            if (w.FadeSec is float fs) Put(p + "fade", fs.ToString(ci));
            if (w.TauMs is float tm) Put(p + "tau", tm.ToString(ci));
            if (w.Outline is int ol) Put(p + "outline", ol.ToString(CultureInfo.InvariantCulture));
            if (w.FontPx is int fp && fp > 0) Put(p + "font", fp.ToString(ci));
            if (w.Typeface is { Length: > 0 } tfn) Put(p + "typeface", tfn.Replace("\n", "").Replace("\r", ""));
            if (w.Weight is int fw and > 0) Put(p + "weight", fw.ToString(ci));
            if (w.Style is int fst and > 0) Put(p + "style", fst.ToString(ci));
            if (w.Scale is float sc) Put(p + "scale", sc.ToString(ci));
            if (w.TimeFormat is int tf) Put(p + "tsfmt", tf.ToString(ci));
            if (w.TimeSource is int ts) Put(p + "tssrc", ts.ToString(ci));
            if (w.Align is int al) Put(p + "align", al.ToString(ci));
            if (w.BgMode is int bgm) Put(p + "bgmode", bgm.ToString(ci));
            if (w.BgOpacity is float bgo) Put(p + "bgopacity", bgo.ToString(ci));
            if (w.BgAngle is float ba) Put(p + "bgangle", ba.ToString(ci));
            if (w.BgStart is float bs) Put(p + "bgstart", bs.ToString(ci));
            if (w.BgEnd is float be) Put(p + "bgend", be.ToString(ci));
            if (w.AutoHideHeader is bool ahh) Put(p + "autohide", ahh ? "1" : "0");
            if (w.AutoHideFrame is bool ahf) Put(p + "autohideframe", ahf ? "1" : "0");
            if (w.Locked is bool lk) Put(p + "locked", lk ? "1" : "0");
            if (w.TellsHere is bool th) Put(p + "tellshere", th ? "1" : "0");
            if (w.ClickThrough) Put(p + "clickthrough", "1");
            if (w.AboveNui) Put(p + "abovenui", "1");
            if (w.GameLook) Put(p + "look", GameLookName);
            if (w.InputMode != InputMode.Typing) Put(p + "inputmode", InputModeNames[(int)w.InputMode]);
            if (w.Pane is ChatPane pane) Put(p + "pane", PaneNames[(int)pane]);
            if (w.PaneH > 0f) Put(p + "paneh", w.PaneH.ToString(ci));
            if (w.Anchor is int am && am > 0 && am <= (int)UiAnchorMode.BottomRight)
                Put(p + "anchor", UiAnchor.ModeToKey((UiAnchorMode)am));
            if (w.AnchorPoint is byte ap && ap <= RustHost.UiAnchorBottomRight
                && w.AnchorX is float ax && w.AnchorY is float ay
                && float.IsFinite(ax) && float.IsFinite(ay))
            {
                Put(p + "ap", UiAnchor.PointToKey(ap));
                Put(p + "ax", ax.ToString(ci));
                Put(p + "ay", ay.ToString(ci));
            }
            for (int ti = 0; ti < w.Tabs.Count; ti++)
            {
                var (label, mask) = w.Tabs[ti];
                string tp = p + "t" + ti.ToString(ci) + ".";
                Put(tp + "label", label.Replace("\n", "").Replace("\r", ""));
                Put(tp + "mask", mask.ToString("x8", ci));
            }
            foreach (var (tab, bit, kind, withName, pattern) in w.Filters)
                if ((uint)kind < (uint)FilterKindNames.Length)
                    Put(p + "t" + tab.ToString(ci) + "." + FilterPrefix + bit.ToString("x", ci),
                        FilterKindNames[(int)kind] + (withName ? FilterNameSuffix : "") + ":" + pattern.Replace("\n", "").Replace("\r", ""));
        }
        return o;
    }

    /// <summary>Build from pairs. Unknown keys are ignored (forward-compat); a bad value keeps the default.</summary>
    public static ChatConfig From(IEnumerable<KeyValuePair<string, string>> pairs)
    {
        var c = new ChatConfig();
        foreach (var kv in pairs) c.Apply(kv.Key, kv.Value);
        return c;
    }

    /// <summary>Route a <c>w&lt;N&gt;.*</c> key to the right window/tab slot.</summary>
    private void Apply(string key, string val)
    {
        var ci = CultureInfo.InvariantCulture;
        if (key.Length < 2 || key[0] != 'w' || !char.IsDigit(key[1])) return;
        int dot1 = key.IndexOf('.');
        if (dot1 <= 1) return;
        if (!int.TryParse(key.Substring(1, dot1 - 1), out int wi)) return;
        var w = EnsureWindow(wi);
        if (w == null) return;
        string rest = key.Substring(dot1 + 1);

        // Tab key: t<M>.field
        if (rest.Length > 1 && rest[0] == 't' && char.IsDigit(rest[1]))
        {
            int dot2 = rest.IndexOf('.');
            if (dot2 <= 1) return;
            if (!int.TryParse(rest.Substring(1, dot2 - 1), out int ti)) return;
            if (ti < 0 || ti >= MaxIndex) return;
            string field = rest.Substring(dot2 + 1);
            if (field.StartsWith(FilterPrefix, StringComparison.Ordinal))
            {
                // A filter alone creates no tab: it waits for the tab its index names.
                if (TryReadFilter(val, out FilterKind fkind, out bool fname, out string ftext)
                    && uint.TryParse(field.AsSpan(FilterPrefix.Length), NumberStyles.HexNumber, ci, out uint fbit))
                    w.Filters.Add((ti, fbit, fkind, fname, ftext));
                return;
            }
            if (field != "label" && field != "mask") return;
            while (w.Tabs.Count <= ti) w.Tabs.Add(("", 0xffffffff));
            var (label, mask) = w.Tabs[ti];
            switch (field)
            {
                case "label": w.Tabs[ti] = (val, mask); break;
                case "mask":
                    if (uint.TryParse(val, NumberStyles.HexNumber, ci, out uint m)) w.Tabs[ti] = (label, m);
                    break;
            }
            return;
        }

        if (rest.StartsWith(RetiredColorPrefix, StringComparison.Ordinal)) { RetiredColorKeys++; return; }

        switch (rest)
        {
            case "x": if (float.TryParse(val, ci, out float x)) w.X = x; break;
            case "y": if (float.TryParse(val, ci, out float y)) w.Y = y; break;
            case "w": if (float.TryParse(val, ci, out float wv)) w.W = wv; break;
            case "h": if (float.TryParse(val, ci, out float h)) w.H = h; break;
            case "toggles": if (uint.TryParse(val, out uint tg)) w.Toggles = tg; break;
            case "inputtop": w.InputOnTop = val != "0"; break;
            case "sendch": if (int.TryParse(val, out int sc) && sc >= 0 && sc <= 5) w.SendChannel = sc; break;
            case "anim": w.AnimEnabled = val != "0"; break;
            case "hold": if (float.TryParse(val, ci, out float hold)) w.HoldSec = hold; break;
            case "fade": if (float.TryParse(val, ci, out float fade)) w.FadeSec = fade; break;
            case "tau": if (float.TryParse(val, ci, out float tau)) w.TauMs = tau; break;
            case "outline": if (int.TryParse(val, out int ol)) w.Outline = Math.Clamp(ol, 0, 2); break;   // the old toggle's 1/0 is thin/off
            case "font": if (int.TryParse(val, out int fp)) w.FontPx = fp; break;
            case "typeface":
                if (FontRegistry.Migrate(val) is var (family, weight, style)) { w.Typeface = family; w.Weight ??= weight; w.Style ??= style; }
                else w.Typeface = val;
                break;
            case "weight": if (int.TryParse(val, out int fwv)) w.Weight = fwv; break;
            case "style": if (int.TryParse(val, out int fsv)) w.Style = fsv; break;
            case "scale": if (float.TryParse(val, ci, out float scv) && float.IsFinite(scv)) w.Scale = scv; break;
            case "tsfmt": if (int.TryParse(val, out int f)) w.TimeFormat = f; break;
            case "tssrc": if (int.TryParse(val, out int s)) w.TimeSource = s; break;
            case "align": if (int.TryParse(val, out int a)) w.Align = a; break;
            case "bgmode": if (int.TryParse(val, out int bgm) && bgm >= 0 && bgm <= 3) w.BgMode = bgm; break;
            case "bgopacity": if (float.TryParse(val, ci, out float bgo) && float.IsFinite(bgo)) w.BgOpacity = bgo; break;
            case "bgangle": if (float.TryParse(val, ci, out float ba)) w.BgAngle = ba; break;
            case "bgstart": if (float.TryParse(val, ci, out float bs)) w.BgStart = bs; break;
            case "bgend": if (float.TryParse(val, ci, out float be)) w.BgEnd = be; break;
            case "autohide": w.AutoHideHeader = val != "0"; break;
            case "autohideframe": w.AutoHideFrame = val != "0"; break;
            case "locked": w.Locked = val != "0"; break;
            case "tellshere": w.TellsHere = val != "0"; break;
            case "clickthrough": w.ClickThrough = wi > 0 && val != "0"; break;
            case "abovenui": w.AboveNui = val != "0"; break;
            case "look": w.GameLook = val == GameLookName; break;
            case "inputmode": if (wi == 0) w.InputMode = (InputMode)Math.Max(0, Array.IndexOf(InputModeNames, val)); break;
            case "pane": if (Array.IndexOf(PaneNames, val) is >= 0 and int pn) w.Pane = (ChatPane)pn; break;
            case "paneh": if (float.TryParse(val, ci, out float phv) && float.IsFinite(phv)) w.PaneH = Math.Clamp(phv, 0f, WindowPlacement.RectMax); break;
            case "anchor":
                if (UiAnchor.TryParseMode(val, out UiAnchorMode amode)) w.Anchor = (int)amode;
                else if (int.TryParse(val, out int ai) && ai >= 0 && ai <= (int)UiAnchorMode.BottomRight) w.Anchor = ai;
                break;
            case "ap":
                if (UiAnchor.TryParsePoint(val, out byte apt)) w.AnchorPoint = apt;
                break;
            case "ax":
                if (float.TryParse(val, ci, out float axv) && float.IsFinite(axv)) w.AnchorX = axv;
                break;
            case "ay":
                if (float.TryParse(val, ci, out float ayv) && float.IsFinite(ayv)) w.AnchorY = ayv;
                break;
        }
    }

    /// <summary>Off-device proof of the pair round-trip and the edge cases.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        static ChatConfig Text(string t)
        {
            var l = new List<KeyValuePair<string, string>>();
            ConfigFile.ForEachPair(t, (k, v) => l.Add(new KeyValuePair<string, string>(k, v)));
            return From(l);
        }

        // ---- round-trip: per-window settings + tabs ----
        var a = new ChatConfig();
        var w0 = a.EnsureWindow(0)!;
        w0.X = 150; w0.Y = 120; w0.W = 400; w0.H = 300; w0.Toggles = 5;
        w0.InputOnTop = true; w0.SendChannel = 2;
        w0.AnimEnabled = false; w0.HoldSec = 42f; w0.FadeSec = 3f; w0.TauMs = 90f;
        w0.Outline = 2; w0.TimeFormat = (int)TsFormat.Hour12; w0.TimeSource = (int)TsSource.Game;
        w0.FontPx = 14; w0.Typeface = "DejaVu Serif"; w0.Scale = 1.25f;
        w0.Align = (int)TextAlign.Center;
        w0.BgMode = (int)BgMode.Linear; w0.BgOpacity = 1f; w0.BgAngle = 45f; w0.BgEnd = 0.75f;
        w0.AutoHideHeader = false;
        w0.Locked = true;
        w0.TellsHere = true;
        w0.Tabs.Add(("All channels", 0xffffffff));
        w0.Tabs.Add(("mask=test", 0x00000040));
        w0.Filters.Add((1, 0x080, FilterKind.Regex, false, "^Experience Gained: \\d+ = [a-z]"));
        w0.Filters.Add((1, 0x001, FilterKind.EndsWith, true, "a:b"));

        var b = From(a.Pairs());
        check.Expect(b.Windows.Count >= 1, "window 0 present");
        var bw0 = b.Windows[0];
        check.Expect(bw0.X == 150 && bw0.Y == 120 && bw0.W == 400 && bw0.H == 300, "window rect round-trips");
        check.Expect(bw0.Toggles == 5, "window toggles round-trip");
        check.Expect(bw0.InputOnTop, "window input side round-trips");
        check.Expect(bw0.SendChannel == 2, "window send channel round-trips");
        check.Expect(bw0.AnimEnabled == false && bw0.HoldSec == 42f && bw0.FadeSec == 3f && bw0.TauMs == 90f, "per-window anim round-trips");
        check.Expect(bw0.Outline == 2, "per-window outline level round-trips");
        check.Expect(bw0.FontPx == 14 && bw0.Typeface == "DejaVu Serif" && bw0.Scale == 1.25f, "per-window font and chrome scale round-trip");
        check.Expect(bw0.TimeFormat == (int)TsFormat.Hour12 && bw0.TimeSource == (int)TsSource.Game, "per-window ts round-trips");
        check.Expect(bw0.Align == (int)TextAlign.Center, "per-window align round-trips");
        check.Expect(bw0.BgMode == (int)BgMode.Linear && bw0.BgOpacity == 1f && bw0.BgAngle == 45f && bw0.BgEnd == 0.75f && bw0.BgStart == null, "per-window bgmode/opacity/angle/stops round-trip");
        check.Expect(bw0.AutoHideHeader == false, "per-window autohide round-trips");
        check.Expect(bw0.Locked == true, "per-window locked round-trips");
        check.Expect(bw0.TellsHere == true, "per-window tellshere round-trips");
        check.Expect(From(new[] { new KeyValuePair<string, string>("w0.clickthrough", "1"), new KeyValuePair<string, string>("w1.clickthrough", "1") })
                     is { } ct && !ct.Windows[0].ClickThrough && ct.Windows[1].ClickThrough, "a hand-edited click-through on Main is refused, window 2 keeps it");
        check.Expect(bw0.Tabs.Count == 2, "two tabs round-trip");
        check.Expect(bw0.Tabs[0].Label == "All channels" && bw0.Tabs[0].Mask == 0xffffffff, "tab 0 round-trips (label with space)");
        check.Expect(bw0.Tabs[1].Label == "mask=test" && bw0.Tabs[1].Mask == 0x00000040, "tab 1 round-trips (label with =)");
        check.Expect(a.Pairs().TrueForAll(kv => kv.Key.StartsWith("w0.")), "every pair sits under its window prefix");
        check.Expect(a.Pairs().Exists(kv => kv.Key == "w0.t1.filter.80" && kv.Value == "regex:^Experience Gained: \\d+ = [a-z]"), "a text filter is written under its tab, keyed by its channel flag, its kind in front");
        check.Expect(bw0.Filters.Count == 2 && bw0.Filters[0] == (1, 0x080u, FilterKind.Regex, false, "^Experience Gained: \\d+ = [a-z]"), "a text filter round-trips (pattern with spaces, = and a backslash)");
        check.Expect(a.Pairs().Exists(kv => kv.Key == "w0.t1.filter.1" && kv.Value == "ends+name:a:b") && bw0.Filters[1] == (1, 0x001u, FilterKind.EndsWith, true, "a:b"),
          "a plain filter round-trips with its kind and its reading of the name, a colon in its text kept");
        var fl = Text("w0.t0.label=XP\nw0.t0.mask=00000080\nw0.t0.filter.80=  starts: Experience  \nw0.t0.filter.zz=contains:x\nw0.t0.filter.40=contains:\nw0.t0.filter.20=gold\nw0.t0.filter.10=fuzzy:gold\nw0.t3.filter.1=regex:orphan\n");
        check.Expect(fl.Windows[0].Tabs.Count == 1 && fl.Windows[0].Filters.Count == 2 && fl.Windows[0].Filters[0] == (0, 0x080u, FilterKind.StartsWith, false, "Experience"),
          "a filter is read from the file; a bad channel flag, an empty text or a value naming no kind is dropped, and a filter creates no tab");
        var flWin = new ChatLayout(new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff) }));
        ChatService.ApplyConfig(flWin, fl);
        check.Expect(flWin.Main.Tabs.Count == 1 && flWin.Main.Tabs[0].Filters?.Of(0x080) is { Valid: true, Kind: FilterKind.StartsWith, Pattern: "Experience" },
          "a loaded filter lands on its tab; one naming no tab is ignored");
        flWin.Main.Tabs[0].Filters = TabFilters.With(flWin.Main.Tabs[0].Filters, 0x001, FilterKind.Regex, true, "");
        var saved = ChatService.BuildConfig(flWin).Windows[0].Filters;
        check.Expect(saved.Count == 1 && saved[0] == (0, 0x080u, FilterKind.StartsWith, false, "Experience"), "a tab's filter is saved back; a kind picked with no text yet is not");

        // Nullable fields: absent = null (new windows get hardcoded defaults, not stale zeros).
        var a2 = new ChatConfig();
        var w1 = a2.EnsureWindow(0)!;
        w1.X = 100; w1.Y = 100; w1.W = 400; w1.H = 300;
        var b2 = From(a2.Pairs());
        check.Expect(b2.Windows[0].AnimEnabled == null, "unset anim stays null after round-trip");
        check.Expect(b2.Windows[0].HoldSec == null, "unset hold stays null after round-trip");
        check.Expect(b2.Windows[0].FontPx == null && b2.Windows[0].Typeface == null && b2.Windows[0].Scale == null, "unset font and scale stay null after round-trip");
        check.Expect(b2.Windows[0].Locked == null, "unset locked stays null after round-trip");
        check.Expect(b2.Windows[0].BgMode == null, "unset bgmode stays null after round-trip");
        check.Expect(b2.Windows[0].BgOpacity == null, "unset bgopacity stays null after round-trip");
        check.Expect(b2.Windows[0].TellsHere == null, "unset tellshere stays null after round-trip");

        // ---- corrupt/blank values keep defaults ----
        var g = Text("w0.toggles=\nw0.h=oops\nw0.x=\nw0.sendch=99\nw0.bgopacity=oops\n");
        check.Expect(g.Windows.Count >= 1, "corrupt keys still create window slot");
        check.Expect(g.Windows[0].Toggles == (ChatToggle.Timestamp | ChatToggle.MessageBody | ChatToggle.Portrait), "bad toggles keeps default");
        check.Expect(g.Windows[0].H == 0f && g.Windows[0].X == 0f, "bad numeric keeps default (0)");
        check.Expect(g.Windows[0].SendChannel == 0, "out-of-range sendch keeps default");
        check.Expect(g.Windows[0].BgOpacity == null, "bad bgopacity stays null");
        check.Expect(Text("w0.bgopacity=NaN\n").Windows[0].BgOpacity == null && Text("w0.bgopacity=Infinity\n").Windows[0].BgOpacity == null,
                     "non-finite bgopacity stays null");
        var clampHi = new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff) });
        Text("w0.bgopacity=1.5\n").Windows[0].ApplyTo(clampHi);
        var clampLo = new ChatWindow(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff) });
        Text("w0.bgopacity=-0.2\n").Windows[0].ApplyTo(clampLo);
        check.Expect(clampHi.BgOpacity == 1f && clampLo.BgOpacity == 0f, "out-of-range bgopacity clamps to [0, 1] on ApplyTo");

        // ---- unknown keys ignored (forward-compat); no bare legacy keys ----
        var u = Text("w0.t0.zork=1\nw3.x=10\nbogus=1\nw0.x=50\nx=7\nfont=24\n");
        check.Expect(u.Windows.Count >= 4 && u.Windows[3].X == 10, "sparse window index created");
        check.Expect(u.Windows[0].X == 50, "known key alongside unknown parses fine");
        check.Expect(u.Windows[0].Tabs.Count == 0, "unknown tab field does not create phantom tabs");

        // ---- retired per-window colour keys: counted, dropped, never written back ----
        var rc = Text($"w0.{RetiredColorPrefix}bg=112233ff\nw0.{RetiredColorPrefix}accent=ffffffff\nw0.x=12\n");
        check.Expect(rc.RetiredColorKeys == 2, "both retired colour lines are counted");
        check.Expect(rc.Windows.Count == 1 && rc.Windows[0].X == 12f, "a retired colour line does not stop the rest of the window parsing");
        check.Expect(rc.Pairs().TrueForAll(kv => !kv.Key.Contains(RetiredColorPrefix)), "no colour key is written back");

        // ---- index cap ----
        var cap = Text("w100.x=5\n");
        check.Expect(cap.Windows.Count == 0, "over-cap window index rejected");

        // ---- newline in label stripped on write ----
        var nl = new ChatConfig();
        var nlw = nl.EnsureWindow(0)!;
        nlw.Tabs.Add(("line\none", 1));
        check.Expect(nl.Pairs().TrueForAll(kv => !kv.Value.Contains('\n')), "newline stripped from label on write");
        var nlr = From(nl.Pairs());
        check.Expect(nlr.Windows[0].Tabs[0].Label == "lineone", "stripped label round-trips");

        // ---- retired pin/kept tab fields from an older cx.cfg are ignored and never written back ----
        var legacy = Text("w0.t0.label=All\nw0.t0.mask=ffffffff\nw0.t1.pin=Alice\nw0.t1.kept=1\n");
        check.Expect(legacy.Windows[0].Tabs.Count == 1, "legacy pin/kept fields alone do not create a phantom tab");
        check.Expect(legacy.Pairs().TrueForAll(kv => !kv.Key.EndsWith(".pin") && !kv.Key.EndsWith(".kept")), "pin and kept keys are never written back");

        // ---- anchor fields round-trip, corrupt values drop safely, legacy omits anchor ----
        var ac = new ChatConfig();
        var aw = ac.EnsureWindow(0)!;
        aw.X = 0f; aw.Y = 780f; aw.W = 520f; aw.H = 300f;
        aw.Anchor = (int)UiAnchorMode.BottomLeft;
        aw.AnchorPoint = RustHost.UiAnchorBottomLeft;
        aw.AnchorX = 12f; aw.AnchorY = -24f;
        var ab = From(ac.Pairs());
        var abw = ab.Windows[0];
        check.Expect(abw.Anchor == (int)UiAnchorMode.BottomLeft && abw.AnchorPoint == RustHost.UiAnchorBottomLeft
                     && abw.AnchorX == 12f && abw.AnchorY == -24f,
            "chat window anchor mode, point, and offsets round-trip");
        var badAnchor = Text("w0.anchor=bogus\nw0.ap=nope\nw0.ax=NaN\nw0.ay=oops\n");
        check.Expect(badAnchor.Windows[0].Anchor == null && badAnchor.Windows[0].AnchorPoint == null
                     && badAnchor.Windows[0].AnchorX == null && badAnchor.Windows[0].AnchorY == null,
            "corrupt anchor keys are ignored safely");
        var legAnchor = Text("w0.x=0\nw0.y=780\nw0.w=520\nw0.h=300\n");
        check.Expect(legAnchor.Windows[0].Anchor == null && legAnchor.Windows[0].AnchorPoint == null,
            "legacy chat config without anchor fields loads cleanly");

        log.Info(check.Ok ? "ChatConfig.SelfCheck: passed" : "ChatConfig.SelfCheck: FAILED");
    }
}
