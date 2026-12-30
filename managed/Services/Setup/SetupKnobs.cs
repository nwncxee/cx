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
    internal const string Original = "original", Basic = "basic", Full = "full", Cx = "cx", Native = "native";
    /// <summary><see cref="Stage"/>: the window was never offered here; a first run that has not chosen yet; done.</summary>
    internal const int NotOffered = 0, FirstRun = 1, Done = 2;

    internal static readonly KnobGroup G;
    /// <summary>Rung order of every interface member: original, basic, full. Basic is what CX ships.</summary>
    internal static readonly Knob<string> Interface;
    /// <summary>Where a CX window is until the player moves it. Rung order of every member: CX's own, the game's.</summary>
    internal static readonly Knob<string> Layout;
    /// <summary>Rung order of every camera member: original, CX.</summary>
    internal static readonly Knob<string> Camera;
    internal static readonly Knob<int> Stage;

    /// <summary>What the undo button last answered, shown under it.</summary>
    private sealed class SaidState { public string? Undo; }

    private static readonly SaidState _said = new();

    /// <summary>CX's windows start where the game has its own.</summary>
    internal static bool LikeGame => Layout.V == Native;

    static SetupKnobs()
    {
        G = KnobGroup.Declare("setup", "General", "General", order: 99, title: "CX setup");
        KnobButton again = G.Button("again", "Set up CX again", SetupService.OpenAgain,
            help: "Opens the welcome window again, so you can pick another setup. CX saves the one you have first.");
        again.PanelOnly = true;   // it opens over the main menu, where there is no chat
        again.Enabled = static () => GameGate.AtMainMenu;
        again.Note = static () => GameGate.AtMainMenu ? null : "Leave to the main menu to use this.";
        KnobButton undo = G.Button("undo", "Bring back my earlier setup", static () =>
        {
            _said.Undo = SetupService.BringBack();
            KnobGroup.Log?.Info($"setup: undo: {_said.Undo}");
        }, help: "Goes back to the setup you had before you last picked a new one. Press it again to swap back.", confirm: true);
        undo.PanelOnly = true;
        undo.ShowIf = static () => SettingsShare.Saved(SetupService.BackupName);
        undo.Note = static () => _said.Undo;
        Stage = G.Slider("stage", "stage", NotOffered, Done, 1, NotOffered, tier: Tier.Hidden).Share(Sharing.Never);
        G.Place("Interface", "Windows & HUD", 199, "Interface style");
        Interface = G.Dropdown("interface", "Interface style", new[] { Original, Basic, Full }, Basic,
            new[] { "The game's own", "CX, basic", "CX, everything" },
            help: "Sets which CX windows are on. The game's own turns all of them off, also those a later version adds. "
                + "Basic keeps the game's inventory, spellbook, map and quickbar. Everything replaces those too. "
                + "Choosing one resets the on/off switch of every CX window.");
        Interface.WholeSetup = true;
        Layout = G.Dropdown("layout", "Window layout", new[] { Cx, Native }, Cx, new[] { "CX's own", "Like the game" },
            help: "Where CX's windows are until you move them. Like the game: conversations, the inventory, spellbook and map open at the top left, "
                + "actions queue there too, effects show beside your portrait, and there is no minimap. CX's own: windows open in the middle of the screen, "
                + "with actions and effects around it. Windows you have moved stay where they are until you put them back.",
            changed: static () => { Map.MapService.Relayout(); Dialog.DialogService.Relayout(); });
        Layout.WholeSetup = true;
        G.Button("putback", "Put all windows back", SetupLayout.PutWindowsBack, confirm: true,
            help: "Puts all of CX's windows and the game's own panels back in place, and the chat back to two windows. With Like the game, the quickbar also goes back to one row of wide slots at 1x scale.");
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
