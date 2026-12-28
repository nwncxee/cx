using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace CX.Framework;

/// <summary>
/// A player's setup as text: copied to the clipboard to share or keep, and pasted to replace the setup in use. It
/// holds what <see cref="Knob.Shared"/> and <see cref="KnobBag.Shared"/> let out, in <c>cx.cfg</c>'s own format
/// (<c>cx_core::framework::settings_share</c>). A paste is a whole setup: a shared setting it does not name returns
/// to its default. The setup it replaces is saved first, so it can be undone. Cold: a button press.
/// </summary>
internal static class SettingsShare
{
    /// <summary>The setup the last paste replaced, beside <c>cx.cfg</c>.</summary>
    internal const string BackupName = "cx-before-paste.cfg";

    /// <summary>Raised after a paste or an undo changed the settings: windows laid out from saved state re-read it.</summary>
    internal static event Action? Applied;

    private sealed class ShareState
    {
        /// <summary>The button pressed last and what came of it, shown under its row.</summary>
        public string Pressed = "", Said = "";
    }

    private static readonly ShareState _state = new();

    /// <summary>What a paste did, or the reason in <paramref name="Refused"/> why it changed nothing.</summary>
    internal readonly record struct Outcome(string? Refused, int Changed = 0, int Unused = 0, int Restart = 0);

    /// <summary>Declare the three buttons on <paramref name="g"/>.</summary>
    internal static void Declare(KnobGroup g)
    {
        g.Section("Share or back up your setup");
        Button("copysetup", "Copy my setup", CopySetup, confirm: false,
            "Copies your settings, keys, window positions and chat windows as text, to send to a friend or keep as a backup. "
            + "Folders, text shortcuts and whatever is saved per character stay out.");
        Button("pastesetup", "Paste a setup", PasteSetup, confirm: true,
            "Replaces your setup with the one on the clipboard. What the text leaves out goes back to its default.");
        Button("undopaste", "Undo the last paste", UndoPaste, confirm: true,
            "Brings back the setup from before the last paste. Press it again to swap back.")
            .ShowIf = static () => BackupPath() is string p && File.Exists(p);
        g.Section("");

        KnobButton Button(string key, string label, Func<string> press, bool confirm, string help)
        {
            KnobButton b = g.Button(key, label, () =>
            {
                (_state.Pressed, _state.Said) = (key, press());
                KnobGroup.Log?.Info($"setup: {key}: {_state.Said}");
            }, help: help, confirm: confirm);
            b.PanelOnly = true;   // the answer is the row's note, which chat does not show
            b.Note = () => _state.Pressed == key ? _state.Said : null;
            return b;
        }
    }

    /// <summary>Where the replaced setup is kept, or null off-device, where <c>cx.cfg</c>'s folder is the real user's.</summary>
    private static string? BackupPath()
        => EngineLink.InClient() && Path.GetDirectoryName(Settings.Path) is { Length: > 0 } dir ? Path.Combine(dir, BackupName) : null;

    private static string CopySetup()
    {
        string text = Compose(KnobGroup.All, out int count);
        return CX.Ui.SelectableText.Copy(text)
            ? $"Copied: {Count(count, "line")} that differ from the defaults."
            : "The clipboard refused the copy.";
    }

    private static string PasteSetup()
        => CX.Ui.SelectableText.Paste() is string text ? Use(text, "Setup pasted") : "The clipboard holds no text.";

    private static string UndoPaste()
    {
        if (BackupPath() is not string path) return "There is no paste to undo.";
        string text;
        try { text = File.ReadAllText(path); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return $"Could not read {BackupName}: {e.Message}"; }
        return Use(text, "Your earlier setup is back");
    }

    private static string Use(string text, string done)
    {
        if (BackupPath() is not string backup) return "Settings can only be replaced in the game.";
        Outcome o = Replace(KnobGroup.All, text, backup);
        if (o.Refused != null) return o.Refused;
        Applied?.Invoke();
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

    /// <summary>Replace the shared settings of <paramref name="groups"/> with <paramref name="text"/>'s, after saving
    /// the present ones to <paramref name="backupPath"/>. Changes nothing when the text is refused or the save fails.</summary>
    internal static Outcome Replace(IReadOnlyList<KnobGroup> groups, string text, string backupPath)
    {
        Knob[] knobs = SharedKnobs(groups).ToArray();
        KnobBag[] bags = SharedBags(groups).ToArray();
        ShareVerdict verdict = RustHost.SettingsShareTake(text, knobs.Select(k => k.Key).ToList(), bags.Select(b => b.KeyPrefix).ToList(),
            [.. Settings.RetiredInto], out Dictionary<string, string> taken, out int unused);
        switch (verdict)
        {
            case ShareVerdict.Whole: break;
            case ShareVerdict.Cut: return new("Nothing changed: the text is incomplete. Copy it again from its first line to its last.");
            case ShareVerdict.TooLong: return new("Nothing changed: the text is too long to be a CX setup.");
            default: return new("Nothing changed: the text holds no CX settings.");
        }
        if (!KnobFile.TryWriteAtomically(backupPath, Compose(groups, out _), allowRetry: false, out string? error))
            return new($"Nothing changed: your present setup could not be saved first ({error}).");

        string[] before = Array.ConvertAll(knobs, k => k.FormatStored());
        // A preset before the settings it moves, so what the text says of those stands.
        foreach (Knob k in knobs.OrderBy(LadderDepth))
        {
            string? want = taken.GetValueOrDefault(k.Key);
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
        foreach (KnobBag b in bags)
        {
            var pairs = new List<KeyValuePair<string, string>>();
            foreach (var kv in taken)
                if (b.Owns(kv.Key)) pairs.Add(new(kv.Key[(b.Group.Name.Length + 1)..], kv.Value));
            if (SelfCheckGuard.DescribePairDiff(b.KeyPrefix, b.Pairs, pairs.ToArray()) == null) continue;
            b.Replace(pairs);
            changed++;
        }
        return new(null, changed, unused, restart);
    }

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
