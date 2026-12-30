using CX.Framework;
using CX.Ui;
using CX.Services.Setup;

namespace CX.Services.Effects;

/// <summary>The <c>activeeffects</c> group: the CX active effects panel, its own entry under Interface. Rust
/// (<c>cx_host::services::hud::effects</c>) reads mode, sort, direction, size, wrap, max, overflow, the animation rows,
/// pulsems, estimates, linger and hidestock by name; <see cref="Hidden"/> reaches it through
/// <c>cxrs_effects_set_hidden</c> whenever the text changes and <c>preview</c> through <c>cxrs_effects_set_preview</c>.
/// The rest belong to the C# window (<see cref="EffectsService"/>).</summary>
internal static class EffectsKnobs
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled;
    internal static readonly Knob<bool> Preview;
    internal static readonly Knob<int> Mode;
    internal static readonly Knob<int> Sort;
    internal static readonly Knob<int> Direction;
    internal static readonly Knob<int> IconPx;
    internal static readonly Knob<int> Backdrop;
    internal static readonly Knob<bool> Estimates;
    internal static readonly Knob<bool> ShowIds;
    internal static readonly Knob<int> Wrap;
    internal static readonly Knob<int> Max;
    internal static readonly Knob<int> Overflow;
    internal static readonly HudPanelKnobs.Motion Motion;
    internal static readonly Knob<int> PulseMs;
    internal static readonly TextStyle Text;
    internal static readonly Knob<bool> Sounds;
    internal static readonly Knob<bool> Locked;
    internal static readonly Knob<bool> AboveNui;
    internal static readonly Knob<string> Key;
    internal static readonly Knob<int> Linger;
    internal static readonly Knob<string> Hidden;
    internal static readonly Knob<bool> HideStock;
    internal static readonly Knob<string> Anchor;
    internal static readonly WindowPlacement Placement;

    static EffectsKnobs()
    {
        G = KnobGroup.Declare("activeeffects", "Interface", "Effects List", master: "Enable CX effects panel",
            masterHelp: "Replaces the effect icons with a CX panel that names each effect, shows how long it has been on you, and learns roughly how long it lasts.",
            masterDefault: false, order: 226, title: "Effects list");
        Enabled = G.Master!.Ladder(SetupKnobs.Interface, false, false, true);

        G.Section("Display");
        Preview = HudPanelKnobs.Preview(G, "set of effects", "effecticons.2da");
        Mode = G.Dropdown("mode", "Display", new[] { 0, 1, 2, 3 }, 0,
            new[] { "Icons", "List", "Bars", "Text" },
            help: "Icons: a grid of icons. List: icon, name and timing per line. Bars: a line per effect with a bar for the time it has left. Text: compact names only. Right-click the panel to switch.");
        Sort = G.Dropdown("sort", "Order", new[] { 0, 1, 2, 3 }, 0,
            new[] { "Oldest first", "Newest first", "By name", "Expiring first" },
            help: "Expiring first puts effects with the least estimated time left first, then flashing ones (the game flashes an effect that is about to run out).");
        Direction = HudPanelKnobs.Direction(G,
            "Where each next effect goes from the panel's corner. The panel grows away from where you placed it, and a wrapped line starts back at that side.")
            .Ladder(SetupKnobs.Layout, RustHost.HudDirRight, RustHost.HudDirLeft);
        IconPx = HudPanelKnobs.IconSize(G, "Size of each effect icon before UI scale. The action queue uses the same size by default.");
        Backdrop = G.Dropdown("backdrop", "Background", new[] { 0, 1, 2 }, 1,
            new[] { "None", "Subtle", "Panel" },
            help: "None draws the icons and text alone. Subtle lays a faint shade behind them. Panel draws a full CX panel frame.");
        Estimates = G.Toggle("estimates", "Show time estimates", true,
            help: "Shows about how long an effect has left (marked ~) once the same effect has run out before this session. The server sends no durations, so these are learned.");
        ShowIds = G.Toggle("showids", "Show raw ids", false, Tier.Advanced,
            help: "Adds the effecticons.2da row of each effect to its tooltip, for hiding it by number or reporting content bugs.");

        G.Section("Wrapping and overflow");
        Wrap = G.Slider("wrap", "Effects per line", 0, 32, 1, 8, "",
            help: "How many effects sit on one line before a new line starts. In Icons the lines stack; in List, Bars and Text they become columns side by side. 0 keeps one line. A line never runs past the screen: it holds fewer when they don't fit.");
        Max = G.Slider("max", "Effects shown", 0, 64, 1, 0, "",
            help: "How many effects are in view at once, counted one by one: 4 shows four however many sit on a line. 0 shows as many as fit. The panel never runs past the screen or under the quickbar, so it shows fewer when they don't fit. What happens to the rest is the next row. Grow has no limit but the screen, so this hides under it.");
        Overflow = HudPanelKnobs.Overflow(G, RustHost.HudOverflowGrow,
            "What the panel does with effects past \"Effects shown\" or past what fits on the screen. Grow: shows them all, wrapping into new lines, until the screen (short of the quickbar) is full, then counts the rest like Count. Fade + scroll: a window you scroll with the mouse wheel over the panel, fading the edge line that has more beyond it. Pages: a page at a time, with a 2/3 indicator under the panel you click or turn with the wheel. Count: a +N badge under the panel.");
        Max.ShowIf = static () => Overflow.V != RustHost.HudOverflowGrow;

        Motion = HudPanelKnobs.Animation(G, "the effects panel", 260, 300, 350);
        PulseMs = G.Slider("pulsems", "Expiring pulse", 0, HudPanelKnobs.MaxPulseMs, 50, 900, "ms",
            help: "How long one beat of the glow on an effect the game is flashing (about to run out) takes. Lower is faster; 0 turns the pulse off and holds the glow steady.");

        G.Section("Text");
        Text = new TextStyle(G, "the CX effects panel", outline: 1);

        G.Section("Behaviour");
        Sounds = G.Toggle("sounds", "Click sounds", true,
            help: "Plays the interface click when you click an effect or pick from the panel's menu.");
        Locked = G.Toggle("locked", "Lock position", false,
            help: "Hides the drag strip above the panel so you don't move it by accident. Right-click the panel to unlock.");
        AboveNui = G.Toggle("abovenui", Window.AboveNuiLabel, false,
            help: Window.AboveNuiHelp);
        Key = G.KeyBind("key", "Show or hide key", help: "A key that hides the panel for this session and shows it again. While it is hidden the game's own effect icons come back.",
            chords: true);
        Linger = G.Slider("linger", "Keep expired effects", 0, 10000, 250, 2000, "ms", Tier.Advanced,
            help: "How long an effect that ran out stays faded in the panel. 0 removes it at once.");
        Hidden = G.Text("hidden", "Hidden effect icons", "", Tier.Advanced, changed: EffectsService.HiddenChanged,
            help: "effecticons.2da row numbers to leave out of the panel, separated by commas or spaces. Right-click an effect and pick Hide to add it here.");
        HideStock = G.Toggle("hidestock", "Hide the game's effect icons", true, Tier.Advanced,
            help: "Hides the engine's own effect icons while the CX panel is drawing. They come back within a second of the CX panel stopping.");
        Anchor = HudPanelKnobs.Anchor(G, EffectsService.Reanchor);
        G.Button("resetpos", "Reset position", EffectsService.ResetPosition,
            help: "Puts the panel back where it sits until you move it: just below the middle of the screen, or beside your portrait when Window layout is Like the game.");

        G.Section("Learned timings");
        G.Button("forget", "Forget learned timings", EffectsService.ForgetLearned, confirm: true,
            help: "Drops every lifetime and warning lead learned this session. Estimates come back as effects run out again.");

        Placement = new WindowPlacement(G, anchor: Anchor);
    }
}
