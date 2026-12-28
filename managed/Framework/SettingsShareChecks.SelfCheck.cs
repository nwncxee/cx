using System;
using System.Collections.Generic;
using System.IO;

namespace CX.Framework;

/// <summary>A copied setup brings a changed one back exactly, a paste replaces the parts taken and nothing
/// private, and a refused paste changes nothing. Runs over groups of its own, never the player's settings. Oracle:
/// the values, keys and lines written here by hand.</summary>
internal static class SettingsShareChecks
{
    /// <summary>A group shaped like the real ones: a preset with a member, rows of each tier, a window's place, and
    /// a shared and a private bag.</summary>
    private sealed class Fixture
    {
        public readonly KnobGroup G = Group("cxshare");
        public readonly KnobGroup Own = Group("cxown");
        public readonly Knob<int> Member, Preset;
        public readonly Knob<float> Extent;
        public readonly Knob<string> Folder, Place, Chat, State, Tool;
        public readonly KnobBag Windows, PerCharacter;

        public Fixture()
        {
            Own.OwnSurface = true;
            Preset = G.Dropdown("preset", "Preset", new[] { 0, 1, 2 }, 1, help: "x");
            Member = G.Slider("member", "Member", 0, 100, 1, 0, help: "x").Ladder(Preset, 10, 20, 30);
            Extent = G.Slider("size", "Size", 0.5f, 2f, 0.1f, 1f, tier: Tier.Advanced);
            Folder = G.Text("folder", "Folder", "", help: "x").Share(Sharing.Never);
            Place = G.Text("place", "Place", "", Tier.Hidden).Share(Sharing.Always);
            Chat = G.Text("debug", "Debug", "", Tier.ChatOnly);
            State = G.Text("state", "State", "", Tier.Hidden);
            Tool = Own.Text("tool", "Tool", "", help: "x");
            Windows = G.Bag("w");
            Windows.Shared = true;
            PerCharacter = G.Bag("zc");
        }

        public KnobGroup[] Groups => [G, Own];

        /// <summary>The shared values on one line, the member's as the player sees it.</summary>
        public string Shared => $"{Preset.V} {Member.V} {Extent.Format()} [{Place.V}] {Bag(Windows)}";
        public string Private => $"[{Folder.V}] [{Chat.V}] [{State.V}] [{Tool.V}] {Bag(PerCharacter)}";

        private static string Bag(KnobBag b)
        {
            var lines = new List<string>();
            foreach (var kv in b.Pairs) lines.Add(kv.Key + "=" + kv.Value);
            lines.Sort(StringComparer.Ordinal);
            return string.Join(",", lines);
        }

    }

    private static KnobGroup Group(string name, string category = "Test")
        => new(name, category, "Test", null, null, true, Effect.Live, null, null, "", register: false);

    /// <summary>Read a text and take every part of it, or <paramref name="parts"/>.</summary>
    private static SettingsShare.Outcome Replace(KnobGroup[] groups, string text, string backup, SetupParts parts = SetupParts.All)
        => SettingsShare.Read(groups, text, out SettingsShare.Reading read) is string refused
            ? new(refused) : SettingsShare.Replace(groups, read, parts, backup);

    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void Run(ExtenderLog log)
    {
        var check = new Checker(log);
        string dir = Path.Combine(Path.GetTempPath(), $"cx-share-check-{Environment.ProcessId}-{Guid.NewGuid():N}");
        try
        {
            RoundTripAndUndo(check, Path.Combine(dir, "a.cfg"));
            Refusals(check, dir);
            OddLines(check, Path.Combine(dir, "c.cfg"));
            PartsAlone(check, Path.Combine(dir, "d.cfg"));
        }
        finally
        {
            try { if (Directory.Exists(dir)) Directory.Delete(dir, recursive: true); }
            catch (Exception) { }
        }
        RealRegistry(check);
        log.Info(check.Ok ? "SettingsShareChecks.SelfCheck: passed" : "SettingsShareChecks.SelfCheck: FAILED");
    }

    private static void RoundTripAndUndo(Checker check, string backup)
    {
        var f = new Fixture();
        f.Preset.Set(2); f.Member.Set(77); f.Place.Set("br 4 5");
        f.Folder.Set("/mine"); f.Chat.Set("d"); f.State.Set("s"); f.Tool.Set("t");
        f.Windows.Replace([new("w0.x", "60"), new("w0.t0.label", "All = all")]);
        f.PerCharacter.Replace([new("zc.hero", "1")]);
        const string setup = "2 77 1 [br 4 5] w0.t0.label=All = all,w0.x=60";
        const string own = "[/mine] [d] [s] [t] zc.hero=1";
        check.Expect(f.Shared == setup && f.Private == own, $"the fixture holds the first setup: {f.Shared} / {f.Private}");

        string copied = SettingsShare.Compose(f.Groups, out int lines);
        string[] want = ["cxshare.member=77", "cxshare.place=br 4 5", "cxshare.preset=2", "cxshare.w0.t0.label=All = all", "cxshare.w0.x=60"];
        string[] body = copied.Split('\n', StringSplitOptions.RemoveEmptyEntries)[1..^1];
        check.Expect(lines == 5 && body.AsSpan().SequenceEqual(want), $"the copy holds the shared settings off their default and nothing private: {string.Join(" ; ", body)}");

        // Another setup: a setting the copy does not mention, and none of its windows.
        f.Preset.Set(0); f.Extent.Set(1.5f); f.Place.Reset(); f.Windows.Replace([new("w1.x", "9")]);
        const string other = "0 10 1.5 [] w1.x=9";
        check.Expect(f.Shared == other, $"the fixture holds the second setup: {f.Shared}");

        SettingsShare.Outcome o = Replace(f.Groups, copied, backup);
        check.Expect(o == new SettingsShare.Outcome(null, Changed: 5), $"preset, member, size, place and windows changed: {o}");
        check.Expect(f.Shared == setup, $"the paste brings the first setup back, a preset's member keeping its own value: {f.Shared}");
        check.Expect(f.Private == own, $"...and leaves what is private alone: {f.Private}");

        o = Replace(f.Groups, File.ReadAllText(backup), backup);
        check.Expect(o.Refused == null && f.Shared == other, $"the saved setup undoes the paste: {f.Shared}");
        o = Replace(f.Groups, File.ReadAllText(backup), backup);
        check.Expect(o.Refused == null && f.Shared == setup, $"...and the undo can be undone: {f.Shared}");
    }

    private static void Refusals(Checker check, string dir)
    {
        var f = new Fixture();
        f.Extent.Set(1.5f); f.Windows.Replace([new("w0.x", "60")]);
        string was = f.Shared, copied = SettingsShare.Compose(f.Groups, out _);
        f.Extent.Set(2f);
        was = f.Shared;

        string backup = Path.Combine(dir, "b.cfg");
        foreach ((string what, string text) in new[]
        {
            ("a text cut short", copied[..(copied.LastIndexOf('#'))]),
            ("a text without its first line", copied[(copied.IndexOf('\n') + 1)..]),
            ("a text with no setting", "hello = there"),
            ("private settings only", "cxshare.folder=/theirs\ncxown.tool=x\ncxshare.zc.hero=2"),
            ("a text far too long", copied + new string('x', 300_000)),
        })
        {
            SettingsShare.Outcome o = Replace(f.Groups, text, backup);
            check.Expect(o.Refused != null && f.Shared == was && !File.Exists(backup), $"{what} is refused and changes nothing: {o}");
        }

        string blocked = Path.Combine(dir, "blocked");
        Directory.CreateDirectory(blocked);
        check.Expect(Replace(f.Groups, copied, blocked).Refused != null && f.Shared == was,
            "a setup that cannot be saved first is not replaced");
    }

    private static void OddLines(Checker check, string backup)
    {
        var f = new Fixture();
        f.Extent.Set(1.5f); f.Folder.Set("/mine");
        SettingsShare.Outcome o = Replace(f.Groups,
            "# cx.cfg -- written by CX\ncxshare.size=wide\ncxshare.folder=/theirs\ncxshare.gone=1\nCXSHARE.PRESET=2\n", backup);
        check.Expect(o == new SettingsShare.Outcome(null, Changed: 3, Unused: 3),
            $"a cx.cfg pastes too: preset, its member and size changed, three lines not used: {o}");
        check.Expect(f.Preset.V == 2 && f.Member.V == 30 && f.Extent.V == 1f && f.Folder.V == "/mine",
            $"a value that is none falls to the default: {f.Shared} {f.Private}");
    }

    /// <summary>Taking one part of a text leaves every other part as it was, and the undo brings back all of it.</summary>
    private static void PartsAlone(Checker check, string backup)
    {
        KnobGroup gfx = Group("cxgfx", "Graphics"), ui = Group("cxui", "Interface"), cam = Group("cxcam", "Camera"), snd = Group("cxsnd", "Audio");
        Knob<int> level = gfx.Slider("level", "Level", 0, 9, 1, 1, help: "x"), fog = gfx.Slider("fog", "Fog", 0, 9, 1, 1, help: "x");
        Knob<int> font = ui.Slider("font", "Font", 0, 9, 1, 1, help: "x");
        Knob<string> place = ui.Text("place", "Place", "", Tier.Hidden).Share(Sharing.Always), key = ui.KeyBind("key", "Key", help: "x", def: "K");
        KnobBag chat = ui.Bag("w");
        chat.Shared = true;
        Knob<int> turn = cam.Slider("turn", "Turn", 0, 9, 1, 1, help: "x"), volume = snd.Slider("volume", "Volume", 0, 9, 1, 1, help: "x");
        KnobGroup[] groups = [gfx, ui, cam, snd];
        string Now() => $"{level.V}{fog.V} {font.V} [{place.V}] {string.Join(",", chat.Pairs)} {key.V} {turn.V} {volume.V}";

        fog.Set(5); font.Set(5); place.Set("mine"); chat.Replace([new("w0.x", "5")]); key.Set("M"); turn.Set(5); volume.Set(5);
        const string mine = "15 5 [mine] [w0.x, 5] M 5 5";
        const string text = "cxgfx.level=7\ncxui.font=7\ncxui.place=theirs\ncxui.w0.x=7\ncxui.w0.y=7\ncxui.key=T\ncxcam.turn=7\n";
        foreach ((SetupParts part, int named, string after) in new[]
        {
            (SetupParts.Graphics, 1, "71 5 [mine] [w0.x, 5] M 5 5"),
            (SetupParts.Interface, 1, "15 7 [mine] [w0.x, 5] M 5 5"),
            (SetupParts.Windows, 1, "15 5 [theirs] [w0.x, 5] M 5 5"),
            (SetupParts.Chat, 2, "15 5 [mine] [w0.x, 7],[w0.y, 7] M 5 5"),
            (SetupParts.Keys, 1, "15 5 [mine] [w0.x, 5] T 5 5"),
            (SetupParts.Controls, 1, "15 5 [mine] [w0.x, 5] M 7 5"),
            (SetupParts.Sound, 0, "15 5 [mine] [w0.x, 5] M 5 1"),
            (SetupParts.Graphics | SetupParts.Keys, 2, "71 5 [mine] [w0.x, 5] T 5 5"),
        })
        {
            check.Expect(SettingsShare.Read(groups, text, out SettingsShare.Reading read) == null && Now() == mine, $"{part}: reading a text changes nothing: {Now()}");
            int found = 0;
            bool differs = false;
            foreach (SetupParts one in Enum.GetValues<SetupParts>())
                if (one != SetupParts.All && (one & part) != 0)
                {
                    SettingsShare.PartPreview p = SettingsShare.Preview(groups, read, one);
                    (found, differs) = (found + p.Named, differs | p.Differs);
                }
            check.Expect(found == named && differs, $"{part}: the text names {named} of its settings, and taking it changes something: {found} {differs}");
            check.Expect(SettingsShare.Replace(groups, read, part, backup).Refused == null && Now() == after, $"{part} alone is taken: {Now()}");
            check.Expect(Replace(groups, File.ReadAllText(backup), backup).Refused == null && Now() == mine, $"{part}: the undo brings the whole setup back: {Now()}");
        }
        check.Expect(SettingsShare.Read(groups, SettingsShare.Compose(groups, out _), out SettingsShare.Reading same) == null
                     && !SettingsShare.Preview(groups, same, SetupParts.Graphics).Differs && !SettingsShare.Preview(groups, same, SetupParts.Chat).Differs
                     && !SettingsShare.Preview(groups, same, SetupParts.Sound).Differs, "one's own setup offers no part to take");
    }

    /// <summary>What the real registry lets out: a row, a window's place and the chat windows, and none of the keys
    /// that name a folder, a server or a character, run a command, delete a file or turn a protection off.</summary>
    private static void RealRegistry(Checker check)
    {
        foreach (string key in new[] { "ui.typeface", "snippets.enabled", "quality.preset", "ui.settingsx", "ui.nativepos", "chat.voicebottom" })
            check.Expect(KnobGroup.Find(key) is { Shared: true }, $"{key} is part of a copied setup");
        foreach (string key in new[] { "chatlog.dir", "chatlog.keepdays", "chatlog.maxtotalmb", "about.updates", "about.updatefound",
                                       "general.hookdebug", "workshop.dev_watch",
                                       "snippets.list", "general.commands", "chat.histsave", "perf.net_uncompress_guard" })
            check.Expect(KnobGroup.Find(key) is { Shared: false }, $"{key} stays out of a copied setup");
        foreach ((string key, SetupParts part) in new[]
        {
            ("quality.preset", SetupParts.Graphics), ("shadow.enabled", SetupParts.Graphics), ("ui.typeface", SetupParts.Interface),
            ("ui.nativepos", SetupParts.Windows), ("chat.voicebottom", SetupParts.Windows), ("quickbar.keys", SetupParts.Keys),
            ("interact.key", SetupParts.Keys), ("tabtarget.enabled", SetupParts.Controls), ("photo.enabled", SetupParts.Controls),
            ("sound.enabled", SetupParts.Sound), ("perf.enabled", SetupParts.General), ("halos.enabled", SetupParts.General),
        })
            check.Expect(KnobGroup.Find(key) is { } k && SettingsShare.PartOf(k) == part, $"{key} is pasted with {part}");
        foreach (KnobGroup g in KnobGroup.All)
        {
            foreach (Knob k in g.Knobs)
                if (k.Shared && k.Driver is { } d) check.Expect(SettingsShare.PartOf(k) == SettingsShare.PartOf(d), $"{k.Key} is pasted with {d.Key}, the preset that moves it");
            foreach (Knob k in g.Knobs)
                if (k is Knob<TextList>) check.Expect(!k.Shared, $"{k.Key}: a list of the player's own lines is no part of a copied setup");
            foreach (KnobBag b in g.Bags)
                check.Expect(b.Shared == (b.KeyPrefix == "chat.w"), $"{b.KeyPrefix}*: only the chat windows are a shared bag");
        }
    }
}
