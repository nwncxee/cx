using CX.Framework;
using CX.Ui;

namespace CX.Services.Spellbook;

/// <summary>The <c>spellbook</c> knob group: CX Spellbook window, NWN2-style Quickcast widget,
/// configurable multi-page Spell Radial, contextual target filtering, and per-character loadouts.</summary>
internal static class SpellbookKnobs
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, AboveNui, Placed, Sounds, Anim;
    internal static readonly Knob<bool> QuickcastEnabled, QuickcastReadyOnly, QuickcastCompact, QuickcastLocked, QcPlaced, QcOpen;
    internal static readonly Knob<bool> RadialEnabled;
    internal static readonly Knob<string> QuickcastKey, QuickcastContext, RadialKey, RadialContext;
    internal static readonly Knob<float> Size, X, Y, QcX, QcY, QcW, QcH, QuickcastOpacity, RadialRadius;
    internal static readonly TextStyle Text;

    /// <summary>Per-(server, character) persisted bags in <c>cx.cfg</c>.</summary>
    internal static readonly KnobBag MemLoadouts, RadialProfiles, RadialPages, Exclusions;

    internal const string ContextOff = "off", ContextDim = "dim", ContextHide = "hide", ContextHighlight = "highlight";
    private const float RectMax = 16384f;

    static SpellbookKnobs()
    {
        G = KnobGroup.Declare("spellbook", "Interface", "Spellbook",
            master: "Enable the Spellbook & casting tools",
            masterHelp: "Replaces the stock spellbook with a sharp, globally searchable spellbook with memorization loadouts, plus optional NWN2-style Quickcast widget and configurable multi-page Spell Radial.",
            masterDefault: false, masterChanged: SpellbookService.MasterChanged, order: 244, title: "Spellbook");
        Enabled = G.Master!.AllowServer();

        Size = G.Slider("size", "Size", 0.75f, 3f, 0.05f, 1f, "x",
            help: "Scale over the UI font scale for the spellbook, quickcast, and spell radial.",
            changed: SpellbookService.Relayout).AllowServer();
        AboveNui = G.Toggle("abovenui", Window.AboveNuiLabel, false, help: Window.AboveNuiHelp).AllowServer();
        Sounds = G.Toggle("sounds", "UI sound effects", true,
            help: "Play crisp GUI audio cues on hover sweep, page switch, assignment, and cast.").AllowServer();
        Anim = G.Toggle("anim", "Smooth animations", true,
            help: "Fast tactile command-center animations for radial bloom, hover spring, and cast pulse.").AllowServer();

        G.Section("Quickcast widget");
        QuickcastEnabled = G.Toggle("quickcast", "Enable Quickcast widget", true,
            help: "Floating NWN2-style quickcast widget showing currently castable spells grouped by level with remaining uses. Right-click spells to examine, add to radial, or hide.",
            changed: SpellbookService.Relayout).AllowServer();
        QuickcastKey = G.KeyBind("qckey", "Toggle Quickcast",
            help: "Key or modifier+mouse chord to show or hide the Quickcast widget (e.g. Shift+Q, Mouse4).",
            changed: SpellbookService.Relayout, chords: true).AllowServer();
        QuickcastContext = G.Dropdown("qccontext", "Contextual target filter",
            new[] { ContextOff, ContextDim, ContextHide }, ContextOff,
            new[] { "Off", "Dim incompatible", "Hide incompatible" },
            help: "Optional: dim or hide spells incompatible with your hovered or locked target.").AllowServer();
        QuickcastReadyOnly = G.Toggle("qcreadyonly", "Ready spells only", true,
            help: "Hide spells with 0 casts remaining in the Quickcast widget.").AllowServer();
        QuickcastCompact = G.Toggle("qccompact", "Compact icon grid", true,
            help: "Show spells as a dense icon grid instead of labelled rows.",
            changed: SpellbookService.Relayout).AllowServer();
        QuickcastLocked = G.Toggle("qclock", "Lock Quickcast window", false,
            help: "Prevents accidentally dragging or closing the Quickcast widget.").AllowServer();
        QuickcastOpacity = G.Slider("qcopacity", "Background opacity", 0f, 1f, 0.05f, 0.90f, "",
            help: "Background opacity of the Quickcast widget (0 = transparent background, 1 = opaque).").AllowServer();

        G.Section("Spell radial");
        RadialEnabled = G.Toggle("radial", "Enable Spell Radial", true,
            help: "Dedicated pie-ring spellcasting radial with custom pages, infinite-sector mouse flick casting, and 1-8 keybind casting.",
            changed: SpellbookService.Relayout).AllowServer();
        RadialKey = G.KeyBind("radkey", "Open Spell Radial",
            help: "Key or modifier+mouse chord to open the Spell Radial at the cursor (e.g. Shift+Mouse1, Shift+Mouse3, Mouse4, R).",
            changed: SpellbookService.Relayout, chords: true).AllowServer();
        RadialContext = G.Dropdown("radcontext", "Radial target awareness",
            new[] { ContextOff, ContextDim, ContextHighlight }, ContextDim,
            new[] { "Off", "Dim incompatible", "Highlight recommended" },
            help: "Dim incompatible wedges or highlight recommended ones based on your hovered/locked target.").AllowServer();
        RadialRadius = G.Slider("radradius", "Radial radius", 90f, 220f, 5f, 135f, "px",
            help: "Outer radius of the Spell Radial ring in design pixels.",
            changed: SpellbookService.Relayout).AllowServer();

        G.Section("Text");
        Text = new TextStyle(G, "the spellbook", sized: false, changed: SpellbookService.Relayout, tier: Tier.ChatOnly);

        X = G.Slider("x", "x", 0f, RectMax, 1f, 0f, tier: Tier.Hidden);
        Y = G.Slider("y", "y", 0f, RectMax, 1f, 0f, tier: Tier.Hidden);
        Placed = G.Toggle("placed", "placed", false, Tier.Hidden);
        QcX = G.Slider("qcx", "qcx", 0f, RectMax, 1f, 0f, tier: Tier.Hidden);
        QcY = G.Slider("qcy", "qcy", 0f, RectMax, 1f, 0f, tier: Tier.Hidden);
        QcW = G.Slider("qcw", "qcw", 120f, RectMax, 1f, 260f, tier: Tier.Hidden);
        QcH = G.Slider("qch", "qch", 120f, RectMax, 1f, 400f, tier: Tier.Hidden);
        QcPlaced = G.Toggle("qcplaced", "qcplaced", false, Tier.Hidden);
        QcOpen = G.Toggle("qcopen", "qcopen", false, Tier.Hidden);

        MemLoadouts = G.Bag("ml");
        RadialProfiles = G.Bag("rp");
        RadialPages = G.Bag("rn");
        Exclusions = G.Bag("ex");
    }
}
