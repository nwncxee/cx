using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace CX.Framework;

/// <summary>The parts of a setup a paste can take one by one.</summary>
[Flags]
internal enum SetupParts : byte
{
    None = 0, Graphics = 1, Interface = 2, Windows = 4, Chat = 8, Keys = 16, Controls = 32, Sound = 64, General = 128,
    All = 255,
}

/// <summary>
/// A player's setup as text: copied to the clipboard to share or keep, and pasted to replace the setup in use. It
/// holds what <see cref="Knob.Shared"/> and <see cref="KnobBag.Shared"/> let out, in <c>cx.cfg</c>'s own format
/// (<c>cx_core::framework::settings_share</c>). The player picks which <see cref="SetupParts"/> of a pasted text
/// to take; a part taken is replaced whole, a shared setting of it the text does not name returning to its default. The setup it replaces is saved first, so it can be undone. Cold: a button press.
/// </summary>
internal static class SettingsShare
{
    /// <summary>The setup the last paste replaced, beside <c>cx.cfg</c>.</summary>
    internal const string BackupName = "cx-before-paste.cfg";

    /// <summary>Raised with the parts a paste or an undo replaced: windows laid out from saved state re-read it.</summary>
    internal static event Action<SetupParts>? Applied;

    private sealed class ShareState
    {
        /// <summary>The button pressed last and what came of it, shown under its row.</summary>
        public string Pressed = "", Said = "";
        /// <summary>The pasted text waiting for the player's pick of parts, or null.</summary>
        public Reading? Pending;
        /// <summary>One row per part, shown while <see cref="Pending"/> would change it.</summary>
        public readonly List<PartRow> Rows = [];
    }

    private sealed record PartRow(SetupParts Part, Knob<bool> Take)
    {
        public PartPreview Preview;
        public bool Shown => _state.Pending != null && Preview.Differs;
    }

    /// <summary>A text read and found whole: its shared settings by key, and how many of its lines are none.</summary>
    internal sealed record Reading(Dictionary<string, string> Taken, int Unused);

    /// <summary>What a text holds for one part: how many of its settings it names, and whether taking the part would
    /// change anything.</summary>
    internal readonly record struct PartPreview(int Named, bool Differs);

    private static readonly ShareState _state = new();

    /// <summary>What a paste did, or the reason in <paramref name="Refused"/> why it changed nothing.</summary>
    internal readonly record struct Outcome(string? Refused, int Changed = 0, int Unused = 0, int Restart = 0);

    /// <summary>Declare the buttons on <paramref name="g"/>, and the part rows a paste opens.</summary>
    internal static void Declare(KnobGroup g)
    {
        g.Section("Share or back up your setup");
        Button("copysetup", "Copy my setup", CopySetup, confirm: false,
            "Copies your settings, keys, window positions and chat windows as text, to send to a friend or keep as a backup. "
            + "Folders, text shortcuts and whatever is saved per character stay out.");
        Button("pastesetup", "Paste a setup", PasteSetup, confirm: false,
            "Reads the setup on the clipboard and lets you pick which parts to take from it. Nothing changes until you confirm.");
        Part(SetupParts.Graphics, "pastegraphics", "Graphics", "Renderer, quality, lighting, shadows, weather and effects.");
        Part(SetupParts.Interface, "pasteinterface", "Interface options", "Theme, fonts, and the options of the quickbar, chat, map and other windows.");
        Part(SetupParts.Windows, "pastewindows", "Window positions", "Where windows and panels sit, and their size.");
        Part(SetupParts.Chat, "pastechat", "Chat windows", "Chat windows with their place, tabs and text filters.");
        Part(SetupParts.Keys, "pastekeys", "Keys", "Every key you can bind in CX.");
        Part(SetupParts.Controls, "pastecontrols", "Camera and controls", "Camera modes, targeting and interaction.");
        Part(SetupParts.Sound, "pastesound", "Sound", "Volumes, output and Steam Audio.");
        Part(SetupParts.General, "pastegeneral", "General", "Performance, character animations and light halos.");
        KnobButton use = Button("usesetup", "Use these parts", UseChosen, confirm: false,
            "Replaces the parts switched on above. Undo the last paste brings your setup back.", answerUnder: "pastesetup");
        use.ShowIf = static () => _state.Pending != null;
        use.Enabled = static () => Chosen() != SetupParts.None;
        Button("cancelpaste", "Cancel", CancelPaste, confirm: false, "Leaves your setup as it is.")
            .ShowIf = static () => _state.Pending != null;
        Button("undopaste", "Undo the last paste", UndoPaste, confirm: true,
            "Brings back the setup from before the last paste. Press it again to swap back.")
            .ShowIf = static () => Saved(BackupName);
        g.Section("");

        void Part(SetupParts part, string key, string label, string help)
        {
            var row = new PartRow(part, g.Toggle(key, label, true, help: help).Session());
            row.Take.ShowIf = () => row.Shown;
            row.Take.Note = () => row.Preview.Named == 0
                ? "Not in the text: on puts it back to its defaults."
                : $"In the text: {Count(row.Preview.Named, "setting")}.";
            _state.Rows.Add(row);
        }

        KnobButton Button(string key, string label, Func<string> press, bool confirm, string help, string? answerUnder = null)
        {
            KnobButton b = g.Button(key, label, () =>
            {
                (_state.Pressed, _state.Said) = (answerUnder ?? key, press());   // its own row may be gone by then
                KnobGroup.Log?.Info($"setup: {key}: {_state.Said}");
            }, help: help, confirm: confirm);
            b.PanelOnly = true;   // the answer is the row's note, which chat does not show
            b.Note = () => _state.Pressed == key ? _state.Said : null;
            return b;
        }
    }

    /// <summary>Where the replaced setup is kept, or null off-device, where <c>cx.cfg</c>'s folder is the real user's.</summary>
    private static string? BackupPath(string name = BackupName)
        => EngineLink.InClient() && Path.GetDirectoryName(Settings.Path) is { Length: > 0 } dir ? Path.Combine(dir, name) : null;

    /// <summary>Save the present setup as <paramref name="name"/> beside <c>cx.cfg</c>: null, or why it could not be.</summary>
    internal static string? Save(string name)
    {
        if (BackupPath(name) is not string path) return "only in the game";
        return KnobFile.TryWriteAtomically(path, Compose(KnobGroup.All, out _), allowRetry: false, out string? error) ? null : error ?? "";
    }

    /// <summary>Whether <see cref="Save"/> or <see cref="SwapBack"/> left a setup under <paramref name="name"/>.</summary>
    internal static bool Saved(string name) => BackupPath(name) is string p && File.Exists(p);

    /// <summary>Bring back the whole setup saved as <paramref name="name"/> and save the present one there, so a second
    /// time swaps back. Answers what it did, from <paramref name="done"/>, or why nothing changed.</summary>
    internal static string SwapBack(string name, string done)
    {
        if (BackupPath(name) is not string path || !File.Exists(path)) return "There is no earlier setup to bring back.";
        string text;
        try { text = File.ReadAllText(path); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return $"Could not read {name}: {e.Message}"; }
        return Read(KnobGroup.All, text, out Reading read) ?? Use(read, SetupParts.All, done, name);
    }

    private static string CopySetup()
    {
        string text = Compose(KnobGroup.All, out int count);
        return CX.Ui.SelectableText.Copy(text)
            ? $"Copied: {Count(count, "line")} that differ from the defaults."
            : "The clipboard refused the copy.";
    }

    /// <summary>Reads the clipboard once: what the player picks from is what was read here, whatever is copied since.</summary>
    private static string PasteSetup()
    {
        _state.Pending = null;
        if (CX.Ui.SelectableText.Paste() is not string text) return "The clipboard holds no text.";
        IReadOnlyList<KnobGroup> groups = KnobGroup.All;
        if (Read(groups, text, out Reading read) is string refused) return refused;
        bool any = false;
        foreach (PartRow row in _state.Rows)
        {
            row.Preview = Preview(groups, read, row.Part);
            row.Take.Set(row.Preview.Named > 0);
            any |= row.Preview.Differs;
        }
        if (!any) return "Nothing to change: this is the setup you have.";
        _state.Pending = read;
        return "Switch off the parts you don't want, then press Use these parts. In a part you use, whatever the text leaves out goes back to its default.";
    }

    private static SetupParts Chosen()
    {
        var parts = SetupParts.None;
        foreach (PartRow row in _state.Rows)
            if (row.Shown && row.Take.V) parts |= row.Part;
        return parts;
    }

    private static string UseChosen()
    {
        if (_state.Pending is not { } read) return "";
        string said = Use(read, Chosen(), "Setup pasted");
        _state.Pending = null;
        return said;
    }

    private static string CancelPaste()
    {
        _state.Pending = null;
        return "";
    }

    private static string UndoPaste()
    {
        _state.Pending = null;
        return SwapBack(BackupName, "Your earlier setup is back");
    }

    private static string Use(Reading read, SetupParts parts, string done, string backupName = BackupName)
    {
        if (BackupPath(backupName) is not string backup) return "Settings can only be replaced in the game.";
        Outcome o = Replace(KnobGroup.All, read, parts, backup);
        if (o.Refused != null) return o.Refused;
        Applied?.Invoke(parts);
        string said = $"{done}: {Count(o.Changed, "setting")} changed.";
        if (o.Restart > 0) said += $" {Count(o.Restart, "change")} will show after a restart.";
        if (o.Unused > 0) said += $" {Count(o.Unused, "line")} not used: private, unknown to this version, or not a valid value.";
        return said;
    }

    private static string Count(int n, string what) => n == 1 ? $"1 {what}" : $"{n} {what}s";

    /// <summary>The setup of <paramref name="groups"/> as text: every shared setting that is off its default.</summary>
    internal static string Compose(IReadOnlyList<KnobGroup> groups, out int count)
    {
        var offDefault = new List<(string Key, string Value)>();
        var bagPairs = new List<(string Key, string Value)>();
        foreach (Knob k in SharedKnobs(groups))
            if (!k.StoredIsDefault) offDefault.Add((k.Key, k.FormatStored()));
        foreach (KnobBag b in SharedBags(groups))
            foreach (var kv in b.Pairs) bagPairs.Add((b.Group.Name + "." + kv.Key, kv.Value));
        return RustHost.SettingsShareCompose(offDefault, bagPairs, out count);
    }

    /// <summary>The part a shared setting belongs to: a window's place, a key, else its panel category.</summary>
    internal static SetupParts PartOf(Knob k)
    {
        if (k.Sharing == Sharing.Always) return SetupParts.Windows;
        if (k.Kind == KnobKind.Key || k.BindsKey != null) return SetupParts.Keys;
        return k.EffectiveCategory switch
        {
            "Graphics" => SetupParts.Graphics,
            "Interface" => SetupParts.Interface,
            "Camera" or "Controls" => SetupParts.Controls,
            "Audio" => SetupParts.Sound,
            _ => SetupParts.General,
        };
    }

    /// <summary>Read <paramref name="text"/> against the shared settings of <paramref name="groups"/>, changing nothing.
    /// Returns why the text is refused, or null.</summary>
    internal static string? Read(IReadOnlyList<KnobGroup> groups, string text, out Reading read)
    {
        ShareVerdict verdict = RustHost.SettingsShareTake(text, SharedKnobs(groups).Select(k => k.Key).ToList(),
            SharedBags(groups).Select(b => b.KeyPrefix).ToList(), [.. Settings.RetiredInto], out Dictionary<string, string> taken, out int unused);
        read = new(taken, unused);
        return verdict switch
        {
            ShareVerdict.Whole => null,
            ShareVerdict.Cut => "Nothing changed: the text is incomplete. Copy it again from its first line to its last.",
            ShareVerdict.TooLong => "Nothing changed: the text is too long to be a CX setup.",
            _ => "Nothing changed: the text holds no CX settings.",
        };
    }

    /// <summary>What <paramref name="read"/> holds for <paramref name="part"/>, against the settings now.</summary>
    internal static PartPreview Preview(IReadOnlyList<KnobGroup> groups, Reading read, SetupParts part)
    {
        int named = 0;
        bool differs = false;
        foreach (Knob k in SharedKnobs(groups).Where(k => PartOf(k) == part))
        {
            string? want = read.Taken.GetValueOrDefault(k.Key);
            if (want != null) named++;
            differs |= want == null ? !k.StoredIsDefault : want != k.FormatStored();
        }
        if (part == SetupParts.Chat)
            foreach (KnobBag b in SharedBags(groups))
            {
                KeyValuePair<string, string>[] pairs = PairsFor(b, read);
                named += pairs.Length;
                differs |= SelfCheckGuard.DescribePairDiff(b.KeyPrefix, b.Pairs, pairs) != null;
            }
        return new(named, differs);
    }

    /// <summary>Replace the <paramref name="parts"/> of <paramref name="groups"/>' shared settings with those of
    /// <paramref name="read"/>, after saving the whole present setup to <paramref name="backupPath"/>. Changes nothing
    /// when that save fails.</summary>
    internal static Outcome Replace(IReadOnlyList<KnobGroup> groups, Reading read, SetupParts parts, string backupPath)
    {
        Knob[] knobs = SharedKnobs(groups).Where(k => (PartOf(k) & parts) != 0).ToArray();
        int unused = read.Unused;
        if (!KnobFile.TryWriteAtomically(backupPath, Compose(groups, out _), allowRetry: false, out string? error))
            return new($"Nothing changed: your present setup could not be saved first ({error}).");

        string[] before = Array.ConvertAll(knobs, k => k.FormatStored());
        // A preset before the settings it moves, so what the text says of those stands.
        foreach (Knob k in knobs.OrderBy(LadderDepth))
        {
            string? want = read.Taken.GetValueOrDefault(k.Key);
            if (want == null ? k.StoredIsDefault : want == k.FormatStored()) continue;
            if (want != null && k.Parse(want)) continue;
            if (want != null) unused++;
            if (!k.StoredIsDefault) k.Reset();
        }
        int changed = 0, restart = 0;
        for (int i = 0; i < knobs.Length; i++)
        {
            if (knobs[i].FormatStored() == before[i]) continue;
            changed++;
            if (knobs[i].Effect == Effect.Restart && knobs[i].BootMoved) restart++;
        }
        // Last: a feature saving its state from a knob's change must not write over what the text brought.
        if ((parts & SetupParts.Chat) != 0)
            foreach (KnobBag b in SharedBags(groups))
            {
                KeyValuePair<string, string>[] pairs = PairsFor(b, read);
                if (SelfCheckGuard.DescribePairDiff(b.KeyPrefix, b.Pairs, pairs) == null) continue;
                b.Replace(pairs);
                changed++;
            }
        return new(null, changed, unused, restart);
    }

    private static KeyValuePair<string, string>[] PairsFor(KnobBag b, Reading read)
        => read.Taken.Where(kv => b.Owns(kv.Key))
            .Select(kv => new KeyValuePair<string, string>(kv.Key[(b.Group.Name.Length + 1)..], kv.Value)).ToArray();

    private static IEnumerable<Knob> SharedKnobs(IReadOnlyList<KnobGroup> groups)
        => groups.SelectMany(g => g.Knobs).Where(k => k.Shared);

    private static IEnumerable<KnobBag> SharedBags(IReadOnlyList<KnobGroup> groups)
        => groups.SelectMany(g => g.Bags).Where(b => b.Shared);

    private static int LadderDepth(Knob k)
    {
        int depth = 0;
        for (Knob? d = k.Driver; d != null; d = d.Driver) depth++;
        return depth;
    }
}
