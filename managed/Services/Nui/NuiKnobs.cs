using CX.Framework;

namespace CX.Services.Nui;

/// <summary>The <c>nui</c> group, declared through <see cref="CX.Ui.UiCategory.Declare"/>: speed and usability fixes
/// for server-built NUI windows -- the off-screen skip (<see cref="Cull"/>), the <c>@item:</c> images
/// (<see cref="ItemIcons"/>), the scrollbars (<see cref="Smooth"/>, <see cref="Thumb"/>, <see cref="AutoHide"/>,
/// <see cref="HoverBars"/>), the layout solve (<see cref="Solve"/>, <see cref="SolveCheck"/>, <see cref="Explain"/>).</summary>
internal static class NuiKnobs
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, Cull, ItemIcons, ModelView, Smooth, AutoHide, HoverBars, Solve, SolveCheck, Explain, HitDebug, Cards, HeldImage, Drag, CxJson, ColorTokens;
    internal static readonly Knob<string> CardFile, CardLateFile, CardForce, HeldProbe;
    internal static readonly Knob<int> CardLateSec;
    internal static readonly Knob<float> Thumb;
    internal static readonly Knob<string> PolicyProbe;

    static NuiKnobs()
    {
        G = KnobGroup.Declare("nui", "Interface", "Server Windows (NUI)", master: "Improve server windows (NUI)",
            masterHelp: "Enables smoother scrolling, faster list performance, and richer server-built UI features. Off uses stock NUI behavior.",
            order: 250, title: "Server windows (NUI)");
        Enabled = G.Master!.AllowServer();

        G.Section("Scrolling");
        Smooth = G.Toggle("smooth", "Smooth scrolling", true,
            help: "Mouse wheel glides smoothly through server window lists instead of jumping abruptly.").AllowServer();
        AutoHide = G.Toggle("autohide", "Hide unused scrollbars", true,
            help: "Hides scrollbars on lists whose content already fits without scrolling.").AllowServer();
        HoverBars = G.Toggle("hoverbars", "Show scrollbars on hover", false, Tier.Advanced,
            help: "Fades list scrollbars out until your pointer moves over the list. Text boxes keep their scrollbars.").AllowServer();
        Thumb = G.Slider("thumb", "Minimum scrollbar handle", 0f, 4f, 0.5f, 2f, "\u00d7 its width", Tier.Advanced,
            help: "Minimum length of a scrollbar handle on long lists so it stays easy to grab. Set to 0 for stock sizing.").AllowServer();

        G.Section("Server features");
        Cards = G.Toggle("cards", "Rich hover cards", true,
            help: "Shows detailed pop-up cards (such as item info) when hovering elements on servers that support them. Off shows plain tooltips only.").AllowServer();
        ItemIcons = G.Toggle("itemicons", "Item icons in server windows", true,
            help: "Displays actual item icons with their true colours in server windows instead of placeholder graphics.").AllowServer();
        HeldImage = G.Toggle("heldimage", "Held-item cursor image", true,
            help: "Shows the icon of an item picked up in a server window attached to your cursor until you place it.").AllowServer();
        ColorTokens = G.Toggle("colortokens", "Coloured text tokens", true, Tier.Advanced,
            help: "Renders NWN colour codes inside server window text instead of showing raw symbols.").AllowServer();
        Drag = G.Toggle("drag", "Drag-and-drop items", true, Tier.Advanced,
            help: "Lets you click and drag items inside server windows. Off switches back to click-to-pick-up and click-to-place.").AllowServer();
        ModelView = G.Toggle("modelview", "Live 3D character models", true, Tier.Advanced,
            help: "Allows server windows to display live animated 3D character models, like on the character sheet.").AllowServer().NeedsAlloy();
        CxJson = G.Toggle("cxjson", "Extended CX window features", true, Tier.Advanced,
            help: "Allows servers to embed CX enhancements like cards, live models, and themed frames directly in their windows.").AllowServer();

        G.Section("Layout tools");
        Explain = G.Toggle("explain", "Explain layout errors", true, Tier.Advanced,
            help: "When a server window has conflicting layout rules, lists the exact elements involved instead of a generic error.").AllowServer();
        HitDebug = G.Toggle("hitdebug", "Log hovered UI element", false, Tier.Advanced,
            help: "Logs the element ID, list row, and bounds to cx.log whenever your pointer moves over a server window. Helpful for UI builders.");

        Cull = G.Toggle("cull", "Skip widgets scrolled out of view", true, Tier.ChatOnly,
            help: "Rows of a NUI list that are outside its visible area are not processed each frame, so long lists stay smooth. Nothing on screen changes.").AllowServer();
        Solve = G.Toggle("solve", "Faster layout solving", true, Tier.ChatOnly,
            help: "Windows with long lists open and refresh much faster. Every element lands exactly where the stock client puts it.").AllowServer();
        SolveCheck = G.Toggle("solvecheck", "Check the fast layout solve", false, Tier.ChatOnly,
            help: "Solves the stock way as well and compares the fast path's bookkeeping at every step. A mismatch turns the fast solve off and says so. Slow.");
        CardFile = G.Text("cardfile", "Card test file", "", Tier.ChatOnly,
            help: "For people building cards: a file of policy lines (card.<key>=...) read when the game starts, as if a server had sent them.");
        CardLateFile = G.Text("cardlatefile", "Card test file, late", "", Tier.ChatOnly,
            help: "For people building cards: a second file of policy lines, applied after the delay below, as a slow server's later lines would arrive.");
        CardLateSec = G.Slider("cardlatesec", "Card test file, delay", 0, 600, 1, 0, "s", Tier.ChatOnly,
            help: "For people building cards: seconds after the card file is read that the late file is applied.");
        CardForce = G.Text("cardforce", "Card test key", "", Tier.ChatOnly,
            help: "For people building cards: shows this key's cards as if the pointer rested on an element with that id, with no pointer needed.");
        PolicyProbe = G.Text("policyprobe", "policyprobe", "", Tier.ChatOnly,
            help: "Debug: window render properties as key=value;key=value (a window's id, then the property), read under whatever a server sends. For trying the keys without a server.");
        HeldProbe = G.Text("heldprobe", "heldprobe", "", Tier.ChatOnly, Effect.Restart,
            help: "Debug: hold this image as if the server had sent it, at the first NUI draw 50 s after boot.");
    }
}
