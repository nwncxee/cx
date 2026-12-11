using CX.Framework;
using CX.Ui;

namespace CX.Services.Workshop;

/// <summary>Settings for the multi-source Mod &amp; Asset Manager, Dev tier precedence, and live hot-reload watchdog.</summary>
internal static class WorkshopKnobs
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled;
    internal static readonly KnobButton Manage;
    internal static readonly KnobButton Refresh;
    internal static readonly Knob<int> Priority;
    internal static readonly Knob<int> DevPriority;
    internal static readonly Knob<bool> Recursive;
    internal static readonly Knob<bool> DevWatch;
    internal static readonly Knob<bool> DevReloadToast;
    internal static readonly Knob<bool> Metadata;
    internal static readonly Knob<string> Path;
    internal static readonly Knob<float> Scale;
    internal static readonly Knob<float> Opacity;
    internal static readonly WindowPlacement Placement;

    static WorkshopKnobs()
    {
        G = KnobGroup.Declare(
            "workshop",
            "General",
            "Mod & Asset Manager",
            master: "Enable CX Mod & Asset Manager",
            masterHelp: "Mounts Steam Workshop, override/, mods/, userpatch.ini, development/ (.hak/.erf & folders), and linked git/dev repos with per-profile load order, dependency validation, and live dev hot-reload. Off, the stock client handles mounts.",
            masterDefault: true,
            masterEffect: Effect.Restart,
            order: 105);
        G.OwnSurface = true;
        Enabled = G.Master!;
        Manage = G.Button(
            "manage",
            "Open Mod & Asset Manager... (/mods)",
            WorkshopService.OpenManager,
            Tier.User,
            help: "Opens the Mod & Asset Manager (also via /mods when general.commands is enabled) to manage Override and Development packages, switch profiles, resolve overlaps, link external folders, and monitor live hot-reloads.");
        Refresh = G.Button(
            "refresh",
            "Refresh all mod sources",
            WorkshopService.RefreshNow,
            Tier.User,
            help: "Re-scans Steam Workshop, override/, mods/, userpatch.ini, development/, and linked folders. Both Development and Override visual assets reload live even in-module; 2DA/TLK changes apply on next module load.");
        Priority = G.Dropdown(
            "priority",
            "Workshop/Mods vs local override",
            new[] { 0, 1 },
            0,
            new[] { "Below local override", "Above local override (stock)" },
            tier: Tier.User,
            effect: Effect.Live,
            changed: WorkshopService.PushConfig,
            help: "Controls whether loose files directly in local override/ win over Override-tier packages (default) or packages override loose files as in the stock client.");
        DevPriority = G.Dropdown(
            "dev_priority",
            "Dev packages vs development/ root",
            new[] { 0, 1 },
            0,
            new[] { "Below development/ root", "Above development/ root" },
            tier: Tier.User,
            effect: Effect.Live,
            changed: WorkshopService.PushConfig,
            help: "Controls whether loose files directly in development/ win over managed Dev packages (70M band) or managed Dev packages beat development/ (71M+ band). Both always outrank Override and server NWSync/HAKs.");
        Recursive = G.Toggle(
            "recursive",
            "Scan nested asset subfolders",
            true,
            Tier.Advanced,
            Effect.Live,
            changed: WorkshopService.PushConfig,
            help: "Indexes files placed inside nested subfolders of mod packages and git repositories while ignoring .git, node_modules, and editor swap files.");
        DevWatch = G.Toggle(
            "dev_watch",
            "Live hot-reload in development/ & linked Dev folders",
            false,
            Tier.User,
            Effect.Live,
            changed: WorkshopService.PushConfig,
            help: "Automatically detects edited textures, materials, shaders (.shd), models, fonts, and 2DAs in active Development-tier packages and reloads GPU/engine caches live.");
        DevReloadToast = G.Toggle(
            "dev_reload_toast",
            "Show HUD toast on asset hot-reload",
            true,
            Tier.User,
            Effect.Live,
            help: "Shows a brief HUD notice whenever Development assets are hot-reloaded.");
        Metadata = G.Toggle(
            "metadata",
            "Fetch Steam Workshop names",
            false,
            Tier.Advanced,
            Effect.Live,
            changed: WorkshopService.OnMetadataKnobChanged,
            help: "Fetches mod titles and descriptions from the Steam Workshop web API for Workshop items not yet cached in cx-mods.cfg.");
        Path = G.Text(
            "path",
            "Custom Steam Workshop folder",
            "",
            Tier.Advanced,
            Effect.Restart,
            help: "Optional path to a Steam root, steamapps folder, or workshop content/704450 folder. Leave blank for automatic discovery.");
        Scale = G.Slider(
            "scale",
            "Window scale",
            0.75f,
            2f,
            0.05f,
            1f,
            "x",
            help: "Scales the Mod & Asset Manager window relative to the game's UI scale.").AllowServer();
        Opacity = G.Slider(
            "opacity",
            "Background opacity",
            0.25f,
            1f,
            0.05f,
            0.97f,
            "",
            help: "Background opacity of the Mod & Asset Manager window.").AllowServer();
        Placement = new WindowPlacement(G);
    }

    internal static bool UiEnabled() => Enabled.V;
    internal static bool UiEnabledPending() => Enabled.V != Enabled.Boot;
    internal static string UiPath() => Path.V;
    internal static void RestorePathForCheck(string value) => Path.V = value;
    internal static bool UiPathPending() => !string.Equals(Path.V, Path.Boot, System.StringComparison.Ordinal);
}
