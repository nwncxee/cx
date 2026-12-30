using CX.Framework;
using CX.Ui;
using CX.Services.Setup;

namespace CX.Services.Spellbook;

/// <summary>The <c>spellbook</c> knob group: CX Spellbook window, NWN2-style Quickcast widget,
/// configurable multi-page Spell Radial, contextual target filtering, and per-character loadouts.</summary>
internal static class SpellbookKnobs
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, AboveNui, Placed, Sounds, Anim;
    internal static readonly Knob<bool> QuickcastEnabled, QuickcastReadyOnly, QuickcastCompact, QuickcastGrowBottom, QuickcastAscending, QuickcastClickThrough, QuickcastLocked, QuickcastRightSelf, QuickcastIsland, QcPlaced, QcOpen;
    internal static readonly Knob<int> IslandGrow, IslandPerLine;
    internal static readonly Knob<bool> RadialEnabled;
    internal static readonly Knob<string> QuickcastKey, QuickcastContext, QuickcastAnchor, RadialKey, RadialContext, BuffKey;
    internal static readonly Knob<float> Size, Opacity, X, Y, QcX, QcY, QcW, QcH, QuickcastOpacity, RadialRadius;
    internal static readonly TextStyle Text;
    internal static readonly WindowPlacement BookPlacement, QuickcastPlacement, IslandPlacement;

    internal static readonly int[] IslandGrowValues =
        { RustHost.IslandGrowAuto, RustHost.IslandGrowDownRight, RustHost.IslandGrowDownLeft, RustHost.IslandGrowUpRight, RustHost.IslandGrowUpLeft };
    internal static readonly string[] IslandGrowNames = { "Auto", "Down and right", "Down and left", "Up and right", "Up and left" };

    /// <summary>Per-character persisted bags in <c>cx.cfg</c>, keyed by <see cref="SpellbookStore.IdentityKey"/>.</summary>
    internal static readonly KnobBag MemLoadouts, RadialProfiles, RadialPages, Exclusions, BuffSeqs, BuffActive, BuffKeys;
    /// <summary>Which keys have had older builds' per-port entries copied to them (<see cref="SpellbookStore.IdentityKey"/>).</summary>
    internal static readonly KnobBag Migrated;

    internal const string ContextOff = "off", ContextDim = "dim", ContextHide = "hide", ContextHighlight = "highlight";

    static SpellbookKnobs()
    {
        G = KnobGroup.Declare("spellbook", "Interface", "Spellbook",
            master: "Enable CX spellbook & casting",
            masterHelp: "Replaces the stock spellbook with a searchable spellbook and memorization loadouts, plus optional Quickcast widget and Spell Radial.",
            masterDefault: false, masterChanged: SpellbookService.MasterChanged, order: 244, title: "Spellbook & casting");
        Enabled = G.Master!.Ladder(SetupKnobs.Interface, false, false, true).AllowServer();

        G.Section("General");
        Size = G.Slider("size", "Window scale", 0.75f, 3f, 0.05f, 1f, "x",
            help: "Scales the spellbook, Quickcast widget, and Spell Radial relative to your UI size.",
            changed: SpellbookService.Relayout).AllowServer();
        Opacity = G.Slider("opacity", "Background opacity", 0.25f, 1f, 0.05f, 0.97f, "", Tier.Advanced,
            help: "Background opacity of the spellbook and spell radial windows.").AllowServer();
        Sounds = G.Toggle("sounds", "UI sound effects", true,
            help: "Plays audio feedback when hovering wedges, switching pages, assigning slots, and casting.").AllowServer();
        Anim = G.Toggle("anim", "Smooth animations", true, Tier.Advanced,
            help: "Animates radial opening, hover highlights, and cast pulses.").AllowServer();
        AboveNui = G.Toggle("abovenui", Window.AboveNuiLabel, false, help: Window.AboveNuiHelp).AllowServer();

        G.Section("Quickcast widget");
        QuickcastEnabled = G.Toggle("quickcast", "Enable Quickcast widget", true,
            help: "Shows a floating bar of ready spells grouped by level with remaining uses. Right-click spells to examine, assign, or hide.",
            changed: SpellbookService.Relayout).AllowServer();
        QuickcastKey = G.KeyBind("qckey", "Toggle Quickcast key",
            help: "Key or modifier+mouse chord to show or hide the Quickcast widget (for example, Shift+Q or Mouse4).",
            changed: SpellbookService.Relayout, chords: true).AllowServer();
        QuickcastContext = G.Dropdown("qccontext", "Target filter",
            new[] { ContextOff, ContextDim, ContextHide }, ContextOff,
            new[] { "Off", "Dim incompatible", "Hide incompatible" },
            help: "Dims or hides spells that cannot be cast on your hovered or selected target.").AllowServer();
        QuickcastReadyOnly = G.Toggle("qcreadyonly", "Ready spells only", true,
            help: "Hides spells with zero casts remaining from the Quickcast widget.").AllowServer();
        QuickcastIsland = G.Toggle("qcisland", "Island mode", false,
            help: "Quickcast stops being a window: it has no frame or fixed size, takes only the space its spells need, and grows from one corner as spells come and go. Drag the strip on it to move it.",
            changed: SpellbookService.Relayout).AllowServer();
        IslandGrow = G.Dropdown("qcgrow", "Island grows toward", IslandGrowValues, RustHost.IslandGrowAuto, IslandGrowNames,
            help: "Which way the island grows from its corner. Auto grows away from the nearest side of the screen.",
            changed: SpellbookService.IslandGrowChanged).AllowServer();
        IslandPerLine = G.Slider("qcperline", "Island icons per line", 0, 32, 1, 8, "",
            help: "How many icons of one spell level sit side by side before the level starts another line. 0 keeps every level on one line for as long as the screen has room. Applies to the icon grid.").AllowServer();
        QuickcastCompact = G.Toggle("qccompact", "Compact icon grid", true,
            help: "Displays spells as a compact grid of icons instead of labelled rows.",
            changed: SpellbookService.Relayout).AllowServer();
        QuickcastGrowBottom = G.Toggle("qcgrowbottom", "Grow spells from bottom", false,
            help: "Anchors spells to the bottom of the Quickcast widget so they grow upward without changing spell level order.",
            changed: SpellbookService.Relayout).AllowServer();
        QuickcastAscending = G.Toggle("qcascending", "Lowest spell level first", false,
            help: "Lists spell levels from cantrips down to level 9 instead of from level 9 down to cantrips.").AllowServer();
        QuickcastClickThrough = G.Toggle("qcclickthrough", "Click-through non-spells", false,
            help: "Passes clicks, hover, and scroll through empty Quickcast space and headers so only spells (and active controls) capture the pointer.").AllowServer();
        QuickcastRightSelf = G.Toggle("qcrightself", "Right-click casts on self", false,
            help: "Right-clicking a Quickcast spell casts it on yourself at once. Hold Shift while right-clicking to open the spell's menu instead.").AllowServer();
        QuickcastLocked = G.Toggle("qclock", "Lock Quickcast position", false,
            help: "Prevents accidentally moving or closing the Quickcast widget.").AllowServer();
        IslandGrow.ShowIf = static () => QuickcastIsland.V;
        IslandPerLine.ShowIf = static () => QuickcastIsland.V && QuickcastCompact.V;
        QuickcastGrowBottom.ShowIf = static () => !QuickcastIsland.V;
        QuickcastOpacity = G.Slider("qcopacity", "Background opacity", 0f, 1f, 0.05f, 0.90f, "",
            help: "Transparency of the Quickcast background (0 is fully transparent, 1 is solid).").AllowServer();
        QuickcastAnchor = G.Dropdown("qcanchor", "Anchor point", UiAnchor.ModeKeys, UiAnchor.ModeAuto, UiAnchor.ModeLabels,
            tier: Tier.Advanced, help: UiAnchor.AnchorHelp, changed: SpellbookService.ReanchorQuickcast).AllowServer();

        G.Section("Spell radial");
        RadialEnabled = G.Toggle("radial", "Enable Spell Radial", true,
            help: "Adds a customizable multi-page casting wheel supporting mouse-flick selection and 1-8 hotkeys.",
            changed: SpellbookService.Relayout).AllowServer();
        RadialKey = G.KeyBind("radkey", "Open Spell Radial key",
            help: "Key or modifier+mouse chord to open the Spell Radial at your cursor (for example, Shift+Mouse1 or R).",
            changed: SpellbookService.Relayout, chords: true).AllowServer();
        RadialContext = G.Dropdown("radcontext", "Target awareness",
            new[] { ContextOff, ContextDim, ContextHighlight }, ContextDim,
            new[] { "Off", "Dim incompatible", "Highlight recommended" },
            help: "Dims incompatible spells or highlights recommended ones based on your current target.").AllowServer();
        RadialRadius = G.Slider("radradius", "Wheel radius", 90f, 220f, 5f, 135f, "px",
            help: "Outer size of the Spell Radial wheel, in pixels.",
            changed: SpellbookService.Relayout).AllowServer();

        G.Section("Auto-buff");
        BuffKey = G.KeyBind("buffkey", "Run buff sequence key",
            help: "Key or modifier+mouse chord that runs the buff sequence selected on the spellbook's Buffs tab, or stops it while it runs.",
            changed: SpellbookService.Relayout, chords: true).AllowServer();

        G.Section("Text");
        Text = new TextStyle(G, "the spellbook", sized: false, changed: SpellbookService.Relayout, tier: Tier.ChatOnly);

        BookPlacement = new WindowPlacement(G);
        X = BookPlacement.X; Y = BookPlacement.Y; Placed = BookPlacement.Placed;
        QuickcastPlacement = new WindowPlacement(G, prefix: "qc", sized: true, defaultW: 260f, defaultH: 400f, minW: 50f, minH: 50f, anchor: QuickcastAnchor);
        IslandPlacement = new WindowPlacement(G, prefix: "qi", anchor: QuickcastAnchor);
        QcX = QuickcastPlacement.X; QcY = QuickcastPlacement.Y; QcW = QuickcastPlacement.W!; QcH = QuickcastPlacement.H!; QcPlaced = QuickcastPlacement.Placed;
        QcOpen = G.Toggle("qcopen", "qcopen", false, Tier.Hidden);

        MemLoadouts = G.Bag("ml");
        RadialProfiles = G.Bag("rp");
        RadialPages = G.Bag("rn");
        Exclusions = G.Bag("ex");
        BuffSeqs = G.Bag("bs");
        BuffActive = G.Bag("ba");
        BuffKeys = G.Bag("bk");
        Migrated = G.Bag("mg");
    }
}
