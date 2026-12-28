using CX.Framework;

namespace CX.Services.Update;

/// <summary>The settings the release notice keeps, declared on one group: the About group in a session.</summary>
internal sealed class UpdateKnobs
{
    /// <summary>The consent answers: not yet answered, yes, no.</summary>
    public const string Ask = "ask", Yes = "yes", No = "no";

    /// <summary>The cx.cfg key of the newest release a session found: the host's first line reads it before any knob binds.</summary>
    public const string FoundKey = "about.updatefound";

    public readonly KnobGroup Group;
    public readonly Knob<string> Consent, Found, Seen, Muted;
    public readonly KnobButton Copy, CopySum, Mute;
    /// <summary>The notice the buttons act on; set by the notice that owns these knobs this launch.</summary>
    public UpdateNotice? Owner;

    private UpdateKnobs(KnobGroup g)
    {
        Group = g;
        g.Section("Updates");
        Consent = g.Dropdown("updates", "Check for CX updates", [Ask, Yes, No], Ask, ["Not answered yet", "Yes", "No"],
                             help: "Checks once per launch if a newer CX release is out and shows a badge on the main-menu gear icon. Never downloads or installs anything automatically.").Share(Sharing.Never);
        Consent.Changed = () => Owner?.ConsentChanged();
        Found = g.Text("updatefound", "updatefound", "", Tier.Hidden);
        Seen = g.Text("updateseen", "updateseen", "", Tier.Hidden);
        Muted = g.Text("updatemute", "updatemute", "", Tier.Hidden);
        Copy = g.Button("updatecopy", "Copy download link", () => Owner?.Copy(), help: "Copies the CX releases page URL to your clipboard.");
        Copy.Note = () => Owner?.Notice is { } n ? n.Version + " is out." + Knob.NoteBreak + string.Join(Knob.NoteBreak, n.Changes) : null;
        CopySum = g.Button("updatesum", "Copy checksum", () => Owner?.CopySum(), help: "Copies the SHA-256 checksum for this release's zip file.");
        CopySum.Note = () => Owner?.Sum is { } s ? s.Zip + Knob.NoteBreak + s.Sum : null;
        CopySum.ShowIf = () => Owner?.Sum != null;
        Mute = g.Button("updatemute1", "Don't tell me about this release", () => Owner?.Mute(),
                        help: "Hides the update badge and notice until a newer release comes out.");
        Mute.Caption = () => Owner?.Notice is { } n ? "Don't tell me about " + n.Version : Mute.Label;
        Copy.ShowIf = Mute.ShowIf = () => Owner?.Notice != null;
        g.Viewed = () => Owner?.Viewed();
    }

    /// <summary>Declare the notice's knobs on <paramref name="g"/>.</summary>
    public static UpdateKnobs Declare(KnobGroup g) => new(g);
}
