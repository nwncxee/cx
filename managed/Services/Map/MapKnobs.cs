using CX.Framework;
using CX.Ui;

namespace CX.Services.Map;

/// <summary>The <c>map</c> knob group: CX full area map, MMO-style persistent circular/square HUD minimap,
/// tile-discovery wavefront choreography, and quality-of-life overlays.</summary>
internal static class MapKnobs
{
    internal const string ShapeCircle = "circle", ShapeSquare = "square";
    internal const string LabelBelow = "below", LabelAbove = "above";
    internal const string ClockLocal = "local", ClockServer = "server", ClockModule = "module", ClockOff = "off";
    internal const string AnimWave = "wave", AnimFade = "fade", AnimOff = "off";
    private const float RectMax = 16384f;

    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, Minimap, Rotate, Lock, ClickThrough;
    internal static readonly Knob<bool> Coords, Transitions, Trail, Grid, EdgeIndicators, ClickWalk, AboveNui;
    internal static readonly Knob<string> Shape, LabelPos, Clock, Anim, MinimapKey;
    internal static readonly Knob<float> MinimapSize, MinimapZoom, Opacity, MoveFade;
    internal static readonly TextStyle Text;

    // Hidden persisted window geometry & drawer state
    internal static readonly Knob<float> X, Y, W, H, MmX, MmY, FullZoom;
    internal static readonly Knob<bool> Placed, MmPlaced, Sidebar;

    static MapKnobs()
    {
        G = KnobGroup.Declare("map", "Interface", "Map",
            master: "Custom area map & minimap",
            masterHelp: "Replaces the stock area map with a resizable, smooth-zooming map, a persistent MMO-style circular or square minimap, tile discovery animations, and a full multiline map-pin editor.",
            masterDefault: false, masterChanged: MapService.MasterChanged, order: 246, title: "Area map & minimap");
        Enabled = G.Master!.AllowServer();

        G.Section("Minimap");
        Minimap = G.Toggle("minimap", "Show persistent minimap", true,
            help: "Keeps a compact MMO-style minimap open on your HUD while in-game.").AllowServerDisableOnly();
        Shape = G.Dropdown("shape", "Minimap shape",
            new[] { ShapeCircle, ShapeSquare }, ShapeCircle,
            new[] { "Circle", "Square" },
            help: "Draws the persistent minimap as a circular compass bezel or a clean square frame.").AllowServer();
        LabelPos = G.Dropdown("label", "Minimap label position",
            new[] { LabelBelow, LabelAbove }, LabelBelow,
            new[] { "Below", "Above" },
            help: "Places the area name, coordinates, and clock bar below or above the persistent minimap.",
            changed: MapService.Relayout).AllowServer();
        Rotate = G.Toggle("rotate", "Rotate minimap with camera", false,
            help: "Rotates the minimap so the direction your camera faces is always up, with orbiting N/E/S/W compass markers.").AllowServer();
        MinimapSize = G.Slider("minimapsize", "Minimap size", 140f, 360f, 10f, 210f, "px",
            help: "Diameter (circle) or width (square) of the persistent minimap, in design pixels.",
            changed: MapService.Relayout).AllowServer();
        MinimapZoom = G.Slider("minimapzoom", "Minimap zoom", 1.0f, 8.0f, 0.25f, 3.0f, "x",
            help: "Scale of the persistent minimap in pixels per metre. Also adjustable with the mouse wheel over the minimap.").AllowServer();
        Opacity = G.Slider("opacity", "Minimap opacity", 0.25f, 1.0f, 0.05f, 0.92f, "",
            help: "Overall opacity of the persistent minimap when idle.").AllowServer();
        MoveFade = G.Slider("movefade", "Opacity while moving", 0.25f, 1.0f, 0.05f, 0.85f, "", Tier.Advanced,
            help: "Multiplier applied to minimap opacity while your character is moving, returning to full opacity when hovered.").AllowServer();
        Lock = G.Toggle("lock", "Lock minimap position", false,
            help: "Prevents accidentally dragging or resizing the persistent minimap.");
        ClickThrough = G.Toggle("clickthrough", "Click-through minimap", false, Tier.Advanced,
            help: "Lets mouse clicks pass through the minimap to the 3D world. Hold Alt to temporarily interact with the minimap.");
        MinimapKey = G.KeyBind("minimapkey", "Toggle minimap key",
            help: "Optional key or modifier+mouse chord to quickly show or hide the persistent minimap.",
            changed: MapService.RefreshKeys, chords: true);

        G.Section("Display & animations");
        Anim = G.Dropdown("anim", "Tile discovery animation",
            new[] { AnimWave, AnimFade, AnimOff }, AnimWave,
            new[] { "Wavefront", "Soft fade", "Off" },
            help: "Animates newly discovered tiles with an organic radial wavefront and golden shimmer, a gentle fade, or instant reveal.").AllowServer();
        Coords = G.Toggle("coords", "Show coordinates", true,
            help: "Displays player and cursor world coordinates and tile indices on the map and minimap.").AllowServerDisableOnly();
        Clock = G.Dropdown("clock", "Minimap clock",
            new[] { ClockLocal, ClockServer, ClockModule, ClockOff }, ClockLocal,
            new[] { "Local time", "Server time", "Module time", "Off" },
            parse: ParseClock,
            help: "Clock shown on the minimap: your local system time (default), server-pushed time with automatic timescale progression (falls back to module time), NWN module time, or off.").AllowServer();
        Transitions = G.Toggle("transitions", "Show explored transitions", true,
            help: "Marks doors and triggers with area transitions once their tile has been explored.").AllowServerDisableOnly();
        Trail = G.Toggle("trail", "Show breadcrumb trail", false,
            help: "Draws a fading trail of your recent footsteps within the current area.").AllowServerDisableOnly();
        Grid = G.Toggle("grid", "Show tile grid", false, Tier.Advanced,
            help: "Draws subtle 10-metre tile boundaries over explored tiles on the full map.").AllowServer();
        EdgeIndicators = G.Toggle("edgeindicators", "Off-screen rim indicators", true, Tier.Advanced,
            help: "Shows directional pips along the minimap border pointing toward off-screen party members and server markers.").AllowServer();
        ClickWalk = G.Toggle("clickwalk", "Ctrl+Click to walk on map", true, Tier.Advanced,
            help: "Allows Ctrl+Clicking (or right-click Walk Here) on the map to walk toward that point.").AllowServerDisableOnly();
        AboveNui = G.Toggle("abovenui", Window.AboveNuiLabel, false, help: Window.AboveNuiHelp).AllowServer();

        G.Section("Text");
        Text = new TextStyle(G, "the area map", sized: false, changed: MapService.Relayout, tier: Tier.ChatOnly);

        X = G.Slider("x", "x", 0f, RectMax, 1f, 0f, tier: Tier.Hidden);
        Y = G.Slider("y", "y", 0f, RectMax, 1f, 0f, tier: Tier.Hidden);
        W = G.Slider("w", "w", 360f, RectMax, 1f, 700f, tier: Tier.Hidden);
        H = G.Slider("h", "h", 300f, RectMax, 1f, 540f, tier: Tier.Hidden);
        Placed = G.Toggle("placed", "placed", false, Tier.Hidden);
        MmX = G.Slider("mm_x", "mm_x", 0f, RectMax, 1f, 0f, tier: Tier.Hidden);
        MmY = G.Slider("mm_y", "mm_y", 0f, RectMax, 1f, 0f, tier: Tier.Hidden);
        MmPlaced = G.Toggle("mm_placed", "mm_placed", false, Tier.Hidden);
        Sidebar = G.Toggle("sidebar", "sidebar", false, Tier.Hidden);
        FullZoom = G.Slider("zoom", "zoom", 0f, 16f, 0.1f, 0f, tier: Tier.Hidden);
    }

    internal static (bool Ok, string Value) ParseClock(string raw)
    {
        string s = (raw ?? "").Trim().ToLowerInvariant();
        return s switch
        {
            ClockLocal or "local time" or "1" or "true" or "on" or "yes" => (true, ClockLocal),
            ClockServer or "server time" => (true, ClockServer),
            ClockModule or "module time" or "game" or "in-game" => (true, ClockModule),
            ClockOff or "0" or "false" or "no" or "none" => (true, ClockOff),
            _ => (false, ClockLocal),
        };
    }

    internal static byte AnimStyleByte => Anim.V switch
    {
        AnimOff => 0,
        AnimFade => 1,
        _ => 2,
    };
}
