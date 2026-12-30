using CX.Framework;
using CX.Ui;
using CX.Services.Setup;

namespace CX.Services.ActionQueue;

/// <summary>The <c>actionqueue</c> group: the CX action queue panel, its own entry under Interface. Rust
/// (<c>cx_host::services::hud::action_queue</c>) reads mode, direction, size, max, wrap, overflow, history, the animation
/// rows, estimates and hidestock by name; <c>preview</c> reaches it through <c>cxrs_actionqueue_set_preview</c>; the rest
/// belong to the C# window (<see cref="ActionQueueService"/>): how it draws, where it sits and what a click sounds like.</summary>
internal static class ActionQueueKnobs
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled;
    internal static readonly Knob<bool> Preview;
    internal static readonly Knob<int> Mode;
    internal static readonly Knob<int> Direction;
    internal static readonly Knob<int> IconPx;
    internal static readonly Knob<int> Backdrop;
    internal static readonly Knob<bool> Estimates;
    internal static readonly Knob<bool> ShowIds;
    internal static readonly Knob<int> Wrap;
    internal static readonly Knob<int> Max;
    internal static readonly Knob<int> Overflow;
    internal static readonly Knob<int> History;
    internal static readonly HudPanelKnobs.Motion Motion;
    internal static readonly TextStyle Text;
    internal static readonly Knob<bool> Sounds;
    internal static readonly Knob<bool> Locked;
    internal static readonly Knob<bool> AboveNui;
    internal static readonly Knob<string> Key;
    internal static readonly Knob<bool> HideStock;
    internal static readonly Knob<string> Anchor;
    internal static readonly WindowPlacement Placement;

    static ActionQueueKnobs()
    {
        G = KnobGroup.Declare("actionqueue", "Interface", "Action Queue", master: "Enable CX action queue",
            masterHelp: "Replaces the action queue with a CX panel that names each action, its spell and target, how far away the target is, and how long similar actions took before.",
            masterDefault: false, order: 224, title: "Action queue");
        Enabled = G.Master!.Ladder(SetupKnobs.Interface, false, false, true);

        G.Section("Display");
        Preview = HudPanelKnobs.Preview(G, "queue of actions", "actions.2da and the spell table");
        Mode = G.Dropdown("mode", "Display", new[] { 0, 1, 2, 3 }, 0,
            new[] { "Icon strip", "List", "Focus", "Ticker" },
            help: "Icon strip: a row of icons. List: one line per action with its name, target and timing. Focus: the current action large, the queue small. Ticker: one line of text. Right-click the panel to switch.");
        Direction = HudPanelKnobs.Direction(G,
            "Where queued actions go from the current one. The panel grows away from where you placed it, and a wrapped line starts back at that side. List and Ticker run down (Right, Down) or up (Left, Up).");
        IconPx = HudPanelKnobs.IconSize(G, "Size of the current action's icon before UI scale. The active effects panel uses the same size by default.");
        Backdrop = G.Dropdown("backdrop", "Background", new[] { 0, 1, 2 }, 1,
            new[] { "None", "Subtle", "Panel" },
            help: "None draws the icons and text alone. Subtle lays a faint shade behind them. Panel draws a full CX panel frame.");
        Estimates = G.Toggle("estimates", "Show time estimates", true,
            help: "Shows how long the current action has run and, once an action of the same kind has finished before, about how long it has left (marked ~). Estimates are learned this session; the server never sends durations.");
        ShowIds = G.Toggle("showids", "Show raw ids", false, Tier.Advanced,
            help: "Adds the engine's action kind, spell row and target object id to each row's tooltip, for reporting bugs and checking content.");

        G.Section("Wrapping and overflow");
        Wrap = G.Slider("wrap", "Actions per line", 0, 32, 1, 0, "",
            help: "How many actions sit on one line before a new line starts, in Icon strip and List. 0 keeps one line. Focus and Ticker ignore it.");
        Wrap.ShowIf = static () => Mode.V <= 1;
        Max = G.Slider("max", "Actions shown", 0, 64, 1, 10, "",
            help: "How many queued actions are in view at once, counted one by one: 4 shows four however many sit on a line. 0 shows as many as fit. The panel never runs past the screen or under the quickbar, so it shows fewer when they don't fit. What happens to the rest is the next row. Grow has no limit but the screen, and Ticker shows one, so this hides under them.");
        Overflow = HudPanelKnobs.Overflow(G, RustHost.HudOverflowCount,
            "What the panel does with actions past \"Actions shown\" or past what fits on the screen. Grow: shows them all, wrapping into new lines, until the screen (short of the quickbar) is full, then counts the rest like Count. Fade + scroll: a window you scroll with the mouse wheel over the panel, fading the edge row that has more beyond it. Pages: a page at a time, with a 2/3 indicator under the panel you click or turn with the wheel. Count: a +N badge under the panel. Ticker shows one action at a time: Fade + scroll and Pages step through the rest, Grow counts them like Count.");
        Max.ShowIf = static () => Overflow.V != RustHost.HudOverflowGrow && Mode.V != RustHost.AqModeTicker;
        History = G.Slider("history", "Finished actions kept", 0, 32, 1, 5, "", Tier.Advanced,
            help: "How many finished or cancelled actions stay visible, faded, under the queue after it moves on, in List. Hover one to see how it ended. They hide while the queue is longer than \"Actions shown\" and scrolls or pages, so the list keeps one place, and they are the first to go when the screen runs out of room. 0 keeps none.");

        Motion = HudPanelKnobs.Animation(G, "the action queue", 220, 320, 300);

        G.Section("Text");
        Text = new TextStyle(G, "the CX action queue", outline: 1);

        G.Section("Behaviour");
        Sounds = G.Toggle("sounds", "Click sounds", true,
            help: "Plays the interface click when you cancel an action or pick from the panel's menu.");
        Locked = G.Toggle("locked", "Lock position", false,
            help: "Hides the drag strip above the panel so you don't move it by accident. Right-click the panel to unlock.");
        AboveNui = G.Toggle("abovenui", Window.AboveNuiLabel, false,
            help: Window.AboveNuiHelp);
        Key = G.KeyBind("key", "Show or hide key", help: "A key that hides the panel for this session and shows it again. While it is hidden the game's own queue comes back.",
            chords: true);
        HideStock = G.Toggle("hidestock", "Hide the game's action queue", true, Tier.Advanced,
            help: "Hides the engine's own action queue while the CX panel is drawing. It comes back within a second of the CX panel stopping.");
        Anchor = HudPanelKnobs.Anchor(G, ActionQueueService.Reanchor);
        G.Button("resetpos", "Reset position", ActionQueueService.ResetPosition,
            help: "Puts the panel back where it sits until you move it: just above the middle of the screen, or at the top left when Window layout is Like the game.");

        G.Section("Learned timings");
        G.Button("forget", "Forget learned timings", ActionQueueService.ForgetLearned, confirm: true,
            help: "Drops every duration learned this session. Estimates come back as actions finish again.");

        Placement = new WindowPlacement(G, anchor: Anchor);
    }
}
