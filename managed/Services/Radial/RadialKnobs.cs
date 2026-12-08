using CX.Framework;
using CX.Ui;

namespace CX.Services.Radial;

/// <summary>The <c>radial</c> group (ADR 0025): the master, on by default, that hands right-click menus to CX's dropdown.
/// The look rows are read per frame by the draw (swatches are RRGGBBAA; <see cref="Opacity"/> multiplies every alpha);
/// <see cref="Layout"/> is the layout bag <see cref="RadialPins"/> owns.</summary>
internal static class RadialKnobs
{
    internal const string ModeCascade = "cascade", ModeDrill = "drill";
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, Lock, Anim;
    internal static readonly Knob<int> Dwell, AnimMs;
    internal static readonly Knob<float> Opacity;
    /// <summary>The whole menu's size over the UI scale, as the inventory Size is; 1 draws it as the UI scale alone does.</summary>
    internal static readonly Knob<float> MenuSize;
    internal static readonly Knob<string> Mode;
    /// <summary>The menu's own text size / typeface / outline (<c>radial.font</c>, <c>radial.typeface</c>, <c>radial.outline</c>).</summary>
    internal static readonly TextStyle Font;
    internal static readonly KnobBag Layout;

    static RadialKnobs()
    {
        G = KnobGroup.Declare("radial", "Interface", "Radial Menu", master: "Enable CX radial menu", masterDefault: true,
            masterHelp: "Replaces the game's circular right-click menu with a fast, customizable dropdown menu. Off uses the stock radial menu.",
            order: 235, title: "Radial menu",
            header: "Drag items to reorder or promote them to the top menu; right-click any item to edit, hide, or reset it.");
        Enabled = G.Master!.AllowServer();

        G.Section("Behavior");
        Mode = G.Dropdown("mode", "Submenu style", new[] { ModeCascade, ModeDrill }, ModeCascade, new[] { "Cascade beside the row", "Drill down in place" },
            help: "Cascade opens submenus beside the hovered item. Drill down replaces the list in place with a Back item at the top.").AllowServer();
        Lock = G.Toggle("lock", "Lock menu layout", false,
            help: "Prevents accidentally dragging items or opening the right-click edit menu. Turn off to customize again.").AllowServer();
        Dwell = G.Slider("dwell", "Submenu hover delay", 0, 600, 10, (int)CascadeMenu.DefaultDwellMs, "ms", Tier.Advanced,
            help: "In Cascade mode, how long to hover an item before its submenu opens (0 opens immediately).").AllowServer();

        G.Section("Appearance");
        Opacity = G.Slider("opacity", "Menu opacity", 0.2f, 1f, 0.05f, 1f,
            help: "Transparency of the radial menu. Menu colours follow Interface » Theme & Fonts.").AllowServer();
        MenuSize = G.Slider("size", "Menu scale", 0.75f, 3f, 0.05f, 1f, "x",
            help: "Scales rows, icons, and text relative to your UI size. Automatically shrinks if needed to fit on screen.").AllowServer();
        Anim = G.Toggle("anim", "Open animation", true,
            help: "Smoothly fades and slides menu lists in as they open.").AllowServer();
        AnimMs = G.Slider("animms", "Animation duration", 40, 400, 10, 120, "ms", Tier.Advanced,
            help: "How long menu lists take to animate open.").AllowServer();

        G.Section("Text");
        Font = new TextStyle(G, "the menu", tier: Tier.ChatOnly);
        Layout = G.Bag("p");
    }
}
