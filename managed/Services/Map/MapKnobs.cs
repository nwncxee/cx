using CX.Framework;
using CX.Ui;
using CX.Services.Setup;

namespace CX.Services.Map;

/// <summary>The <c>map</c> knob group: CX full area map, MMO-style persistent circular/square HUD minimap,
/// tile-discovery wavefront choreography, and quality-of-life overlays.</summary>
internal static class MapKnobs
{
    internal const string ShapeCircle = "circle", ShapeSquare = "square", ShapeClock = "clock";
    internal const string LabelBelow = "below", LabelAbove = "above";
    internal const string ClockLocal = "local", ClockServer = "server", ClockModule = "module", ClockOff = "off";
    internal const string AnimWave = "wave", AnimFade = "fade", AnimOff = "off";

    internal const float MinimapZoomMax = 8.0f;

    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, Minimap, Rotate, WithinArea, Lock, ClickThrough;
    internal static readonly Knob<bool> Coords, Trail, Grid, CameraCone, EdgeIndicators, ClickWalk, AboveNui;
    internal static readonly Knob<string> Shape, LabelPos, Clock, Anim, MinimapKey, MinimapAnchor;
    internal static readonly Knob<float> MinimapSize, MinimapZoom, Opacity, MoveFade, Scale, FullOpacity;
    internal static readonly TextStyle Text;

    // Hidden persisted window geometry & drawer state
    internal static readonly WindowPlacement FullPlacement, MinimapPlacement;
    internal static readonly Knob<float> X, Y, W, H, MmX, MmY, FullZoom;
    internal static readonly Knob<bool> Placed, MmPlaced, Sidebar;

    static MapKnobs()
    {
        G = KnobGroup.Declare("map", "Interface", "Map",
            master: "Custom area map & minimap",
            masterHelp: "Replaces the stock area map with a resizable, smooth-zooming map, a persistent MMO-style circular or square minimap, tile discovery animations, and a full multiline map-pin editor.",
            masterDefault: false, masterChanged: MapService.MasterChanged, order: 246, title: "Area map & minimap");
        Enabled = G.Master!.Ladder(SetupKnobs.Interface, false, false, true).AllowServer();

        G.Section("Minimap");
        Minimap = G.Toggle("minimap", "Show persistent minimap", true,
            help: "Keeps a compact MMO-style minimap open on your HUD while in-game. Starts off when Window layout is Like the game.")
            .Ladder(SetupKnobs.Layout, true, false).AllowServerDisableOnly();
        Shape = G.Dropdown("shape", "Minimap shape",
            new[] { ShapeCircle, ShapeSquare, ShapeClock }, ShapeCircle,
            new[] { "Circle", "Square", "Clock only" },
            help: "Draws the persistent minimap as a circular compass bezel or a clean square frame. Clock only leaves the map out and keeps a small clock you can drag anywhere.",
            changed: MapService.Relayout).AllowServer();
        LabelPos = G.Dropdown("label", "Minimap label position",
            new[] { LabelBelow, LabelAbove }, LabelBelow,
            new[] { "Below", "Above" },
            help: "Places the area name, coordinates, and clock bar below or above the persistent minimap.",
            changed: MapService.Relayout).AllowServer();
        Rotate = G.Toggle("rotate", "Rotate minimap with camera", false,
            help: "Rotates the minimap so the direction your camera faces is always up, with orbiting N/E/S/W compass markers.").AllowServer();
        WithinArea = G.Toggle("withinarea", "Keep minimap inside the area", false,
            help: "Stops the minimap at the area's edges instead of always centering on your character, and centers an area that fits. Zoom all the way out to see the whole area.").AllowServer();
        MinimapSize = G.Slider("minimapsize", "Minimap size", 140f, 360f, 10f, 210f, "px",
            help: "Diameter (circle) or width (square) of the persistent minimap, in design pixels.",
            changed: MapService.Relayout).AllowServer();
        MinimapZoom = G.Slider("minimapzoom", "Minimap zoom", 0.25f, MinimapZoomMax, 0.25f, 3.0f, "x",
            help: "Scale of the persistent minimap in pixels per metre. Also adjustable with the mouse wheel over the minimap.").AllowServer();
        Opacity = G.Slider("opacity", "Minimap opacity", 0.25f, 1.0f, 0.05f, 0.92f, "", Tier.Advanced,
            help: "Overall opacity of the persistent minimap when idle.").AllowServer();
        MoveFade = G.Slider("movefade", "Opacity while moving", 0.25f, 1.0f, 0.05f, 0.85f, "", Tier.Advanced,
            help: "Multiplier applied to minimap opacity while your character is moving, returning to full opacity when hovered.").AllowServer();
        Lock = G.Toggle("lock", "Lock minimap position", false,
            help: "Prevents accidentally dragging or resizing the persistent minimap.");
        ClickThrough = G.Toggle("clickthrough", "Click-through minimap", false, Tier.Advanced,
            help: "Lets mouse clicks pass through the minimap to the 3D world. Hold Alt to temporarily interact with the minimap.");
        MinimapAnchor = G.Dropdown("mm_anchor", "Minimap anchor", UiAnchor.ModeKeys, UiAnchor.ModeAuto, UiAnchor.ModeLabels,
            tier: Tier.Advanced, help: UiAnchor.AnchorHelp, changed: MapService.ReanchorMinimap).AllowServer();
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
        Trail = G.Toggle("trail", "Show breadcrumb trail", false,
            help: "Draws a fading trail of your recent footsteps within the current area.").AllowServerDisableOnly();
        CameraCone = G.Toggle("cameracone", "Show camera view cone", true,
            help: "Draws the camera's field-of-view cone on the full area map.").AllowServer();
        Grid = G.Toggle("grid", "Show tile grid", false, Tier.Advanced,
            help: "Draws subtle 10-metre tile boundaries over explored tiles on the full map.").AllowServer();
        EdgeIndicators = G.Toggle("edgeindicators", "Off-screen rim indicators", true, Tier.Advanced,
            help: "Shows directional pips along the minimap border pointing toward off-screen party members and server markers.").AllowServer();
        ClickWalk = G.Toggle("clickwalk", "Ctrl+Click to walk on map", true, Tier.Advanced,
            help: "Allows Ctrl+Clicking (or right-click Walk Here) on the map to walk toward that point.").AllowServerDisableOnly();
        AboveNui = G.Toggle("abovenui", Window.AboveNuiLabel, false,
            help: "Applies to the full area map: draws it over the server's NUI windows and takes the clicks where they overlap. Off, a NUI window covers it. The persistent minimap always stays behind native and CX panels.").AllowServer();
        Scale = G.Slider("scale", "Full map scale", 0.75f, 2f, 0.05f, 1f, "x",
            help: "Scales the full area map window chrome and controls relative to the game's UI scale.",
            changed: MapService.Relayout).AllowServer();
        FullOpacity = G.Slider("fullopacity", "Full map opacity", 0.25f, 1f, 0.05f, 0.97f, "", Tier.Advanced,
            help: "Background opacity of the full area map and pin editor windows.").AllowServer();

        static bool MinimapOn() => Minimap.V;
        Shape.ShowIf = MinimapOn;
        LabelPos.ShowIf = MinimapOn;
        Rotate.ShowIf = MinimapOn;
        WithinArea.ShowIf = MinimapOn;
        MinimapSize.ShowIf = MinimapOn;
        MinimapZoom.ShowIf = MinimapOn;
        Opacity.ShowIf = MinimapOn;
        MoveFade.ShowIf = MinimapOn;
        Lock.ShowIf = MinimapOn;
        ClickThrough.ShowIf = MinimapOn;
        Clock.ShowIf = MinimapOn;
        EdgeIndicators.ShowIf = MinimapOn;
        MinimapAnchor.ShowIf = MinimapOn;

        G.Section("Text");
        Text = new TextStyle(G, "the area map", sized: false, changed: MapService.Relayout, tier: Tier.ChatOnly);

        FullPlacement = new WindowPlacement(G, sized: true, defaultW: 700f, defaultH: 540f, minW: 380f, minH: 300f);
        X = FullPlacement.X; Y = FullPlacement.Y; W = FullPlacement.W!; H = FullPlacement.H!; Placed = FullPlacement.Placed;
        MinimapPlacement = new WindowPlacement(G, prefix: "mm_", anchor: MinimapAnchor);
        MmX = MinimapPlacement.X; MmY = MinimapPlacement.Y; MmPlaced = MinimapPlacement.Placed;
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
