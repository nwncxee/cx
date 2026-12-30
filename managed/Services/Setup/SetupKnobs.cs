using CX.Framework;

namespace CX.Services.Setup;

/// <summary>
/// The <c>setup</c> group: how much of the interface and of the camera is CX's, as two drivers the feature masters
/// ladder on (<see cref="Knob{T}.Ladder"/>), and how far the player got with the setup window. A master that follows a
/// driver takes its default from the choice, so <c>cx.cfg</c> keeps the choice and what the player changed from it,
/// and a feature a later release adds stays off for a player who asked for the game's own interface.
/// </summary>
internal static partial class SetupKnobs
{
    internal const string Original = "original", Familiar = "familiar", Full = "full", Cx = "cx";
    /// <summary><see cref="Stage"/>: the window was never offered here; a first run that has not chosen yet; done.</summary>
    internal const int NotOffered = 0, FirstRun = 1, Done = 2;

    internal static readonly KnobGroup G;
    /// <summary>Rung order of every interface member: original, familiar, full. Familiar is what CX ships.</summary>
    internal static readonly Knob<string> Interface;
    /// <summary>Rung order of every camera member: original, CX.</summary>
    internal static readonly Knob<string> Camera;
    internal static readonly Knob<int> Stage;

    /// <summary>What the undo button last answered, shown under it.</summary>
    private sealed class SaidState { public string? Undo; }

    private static readonly SaidState _said = new();

    static SetupKnobs()
    {
        G = KnobGroup.Declare("setup", "General", "General", order: 99, title: "CX setup");
        KnobButton again = G.Button("again", "Set up CX again", SetupService.OpenAgain,
            help: "Opens the window that asks how much CX should change. Your present setup is saved before a new one is set.");
        again.PanelOnly = true;   // it opens over the main menu, where there is no chat
        again.Enabled = static () => GameGate.AtMainMenu;
        again.Note = static () => GameGate.AtMainMenu ? null : "Leave to the main menu to use this.";
        KnobButton undo = G.Button("undo", "Bring back my earlier setup", static () =>
        {
            _said.Undo = SetupService.BringBack();
            KnobGroup.Log?.Info($"setup: undo: {_said.Undo}");
        }, help: "Brings back the setup you had before you last used that window. Press it again to swap back.", confirm: true);
        undo.PanelOnly = true;
        undo.ShowIf = static () => SettingsShare.Saved(SetupService.BackupName);
        undo.Note = static () => _said.Undo;
        Stage = G.Slider("stage", "stage", NotOffered, Done, 1, NotOffered, tier: Tier.Hidden).Share(Sharing.Never);
        G.Place("Interface", "Windows & HUD", 199, "Interface style");
        Interface = G.Dropdown("interface", "Interface style", new[] { Original, Familiar, Full }, Familiar,
            new[] { "The game's own", "CX, familiar layout", "CX, everything" },
            help: "Sets which CX windows are on. The game's own turns all of them off, also those a later version adds. "
                + "Familiar layout keeps the game's inventory, spellbook, map and quickbar. Everything replaces those too. "
                + "Choosing one resets the on/off switch of every CX window.");
        Interface.WholeSetup = true;
        G.Place("Camera", "All modes", 299, "Camera style");
        Camera = G.Dropdown("camera", "Camera style", new[] { Original, Cx }, Cx, new[] { "The game's own", "CX" },
            help: "Turns the CX camera on or off in Chase, Top-down and Driving at once. Each mode's own page has its switch too.");
        Camera.WholeSetup = true;
        G.Place();
    }

    /// <summary>Once per boot, before the first frame: a client that had no <c>cx.cfg</c> is a first run until the
    /// player chooses, also when they quit before that.</summary>
    internal static void MarkFirstRun(bool existed)
    {
        if (!existed && Stage.V == NotOffered) Stage.Set(FirstRun);
    }
}
