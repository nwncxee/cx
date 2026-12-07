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
        G = KnobGroup.Declare("nui", "Interface", "Windows & text", master: "Enable CX NUI fixes",
            masterHelp: "Speed and usability fixes for the windows servers build with NUI. Off, they behave exactly as in the stock client.",
            order: 204, title: "NUI windows");
        Enabled = G.Master!.AllowServer();
        Cull = G.Toggle("cull", "Skip widgets scrolled out of view", true, Tier.ChatOnly,
            help: "Rows of a NUI list that are outside its visible area are not processed each frame, so long lists stay smooth. Nothing on screen changes.").AllowServer();
        Solve = G.Toggle("solve", "Faster layout solving", true, Tier.ChatOnly,
            help: "Windows with long lists open and refresh much faster. Every element lands exactly where the stock client puts it.").AllowServer();
        SolveCheck = G.Toggle("solvecheck", "Check the fast layout solve", false, Tier.ChatOnly,
            help: "Solves the stock way as well and compares the fast path's bookkeeping at every step. A mismatch turns the fast solve off and says so. Slow.");
        Explain = G.Toggle("explain", "Explain broken layouts", true, Tier.Advanced,
            help: "When a server's window cannot lay out, it lists the rules that contradict each other and the elements they belong to, instead of only \"The constraint can not be satisfied.\"").AllowServer();
        HitDebug = G.Toggle("hitdebug", "Log the NUI element under the pointer", false, Tier.Advanced,
            help: "Writes a line to cx.log each time the pointer moves onto another element of a NUI window: its id, list row and rectangle. For people building windows.");
        Cards = G.Toggle("cards", "Rich cards on NUI elements", true,
            help: "A server can declare a card for a NUI element, such as an item's details, and it shows beside the element while the pointer rests on it. Off, the server's plain tooltip is all you get.").AllowServer();
        CardFile = G.Text("cardfile", "Card test file", "", Tier.ChatOnly,
            help: "For people building cards: a file of policy lines (card.<key>=...) read when the game starts, as if a server had sent them.");
        CardLateFile = G.Text("cardlatefile", "Card test file, late", "", Tier.ChatOnly,
            help: "For people building cards: a second file of policy lines, applied after the delay below, as a slow server's later lines would arrive.");
        CardLateSec = G.Slider("cardlatesec", "Card test file, delay", 0, 600, 1, 0, "s", Tier.ChatOnly,
            help: "For people building cards: seconds after the card file is read that the late file is applied.");
        CardForce = G.Text("cardforce", "Card test key", "", Tier.ChatOnly,
            help: "For people building cards: shows this key's cards as if the pointer rested on an element with that id, with no pointer needed.");
        Smooth = G.Toggle("smooth", "Smooth scrolling", true,
            help: "The mouse wheel glides a NUI list to its new position instead of jumping there.").AllowServer();
        AutoHide = G.Toggle("autohide", "Hide scrollbars with nothing to scroll", true,
            help: "A NUI list whose content fits shows no scrollbar, instead of a full-length one that does nothing.").AllowServer();
        HoverBars = G.Toggle("hoverbars", "Show scrollbars only under the mouse", false, Tier.Advanced,
            help: "A NUI list's scrollbar fades out while the pointer is elsewhere and back in when it is over the list. Text boxes keep theirs.").AllowServer();
        Thumb = G.Slider("thumb", "Shortest scrollbar handle", 0f, 4f, 0.5f, 2f, "\u00d7 its width", Tier.Advanced,
            help: "A long list's scrollbar handle never gets shorter than this, so it cannot shrink out of sight. 0 = stock.").AllowServer();
        PolicyProbe = G.Text("policyprobe", "policyprobe", "", Tier.ChatOnly,
            help: "Debug: window render properties as key=value;key=value (a window's id, then the property), read under whatever a server sends. For trying the keys without a server.");
        ColorTokens = G.Toggle("colortokens", "Color tokens in NUI text", true, Tier.Advanced,
            help: "A server's NUI text shows its colour tokens as colour, the way the game's own windows do. Off, the tokens show as the stock client shows them.").AllowServer();
        ItemIcons = G.Toggle("itemicons", "Item icons in NUI windows", true,
            help: "A server's NUI window can show an item's own icon in its real colours, as the inventory does. Off, those images show the stock error sprite.").AllowServer();
        ModelView = G.Toggle("modelview", "Live models in NUI windows", true, Tier.Advanced,
            help: "A server's NUI window can show a character as a live, animated model, as the character screen does. Off, those images stay empty.").AllowServer();
        HeldImage = G.Toggle("heldimage", "Show what the server says you are holding", true,
            help: "When a server's NUI window says you picked something up, its image follows the pointer until you place it. Off, nothing follows the pointer.").AllowServer();
        Drag = G.Toggle("drag", "Drag items in server windows", true, Tier.Advanced,
            help: "Hold the mouse button on an item in a server's window and drop it where you want it. Off, a press is a click: you click the item, then click where it goes.").AllowServer();
        CxJson = G.Toggle("cxjson", "Settings inside a server's windows", true, Tier.Advanced,
            help: "A server's NUI window can carry CX settings in its own JSON: a card, a live model, a themed frame. Off, those members are ignored and the window is the stock one.").AllowServer();
        HeldProbe = G.Text("heldprobe", "heldprobe", "", Tier.ChatOnly, Effect.Restart,
            help: "Debug: hold this image as if the server had sent it, at the first NUI draw 50 s after boot.");
    }
}
