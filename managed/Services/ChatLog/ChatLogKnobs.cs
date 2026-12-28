using System;
using CX.Framework;
using CX.Ui;

namespace CX.Services.ChatLog;

/// <summary>The <c>chatlog</c> knob group: session chat log rotator, retention, and in-game browser window.
/// Every knob here stays strictly player-local — none opt into server holds.</summary>
internal static class ChatLogKnobs
{
    internal sealed class CallbacksState
    {
        public Action? OnOpenRequested;
        public Action? OnOpenFolderRequested;
        public Action? OnCopyRequested;
        public Action? OnConfigChanged;
    }

    internal static readonly CallbacksState Callbacks = new();

    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, Combat, Areas, AboveNui;
    internal static readonly KnobButton OpenBrowser, OpenFolder, CopyExisting;
    internal static readonly Knob<string> Key, Layout, Split, Dir;
    internal static readonly Knob<int> MaxMb, KeepDays, MaxTotalMb;
    internal static readonly Knob<float> Scale, Opacity;
    internal static readonly WindowPlacement Placement;
    internal static readonly Knob<float> X, Y, W, H;
    internal static readonly Knob<bool> Placed;

    static ChatLogKnobs()
    {
        G = KnobGroup.Declare("chatlog", "Interface", "Chat",
            master: "Enable chat log rotator",
            masterHelp: "Records every chat session to dated plain-text logs (both CX format for the in-game browser and legacy NWN format for DMs and external tools).",
            masterDefault: true, masterChanged: NotifyConfigChanged, order: 214, title: "Chat logging");
        Enabled = G.Master!;

        OpenBrowser = G.Button("open", "Open Log Browser (/logs)", () => Callbacks.OnOpenRequested?.Invoke(), Tier.User,
            help: "Opens the in-game chat log browser to search, filter, and copy live or archived sessions.");
        OpenFolder = G.Button("folder", "Open Logs Folder", () => Callbacks.OnOpenFolderRequested?.Invoke(), Tier.User,
            help: "Opens your chat logs folder in your file manager and copies its path to the clipboard.");
        Dir = G.Text("dir", "Save logs to folder", "",
            help: "Full path of a folder of your own for chat logs, for example D:\\NWN Logs. The log browser reads that folder too. Empty, or reset with the dot next to it, uses the game's logs folder, which also takes over while yours cannot be written to.",
            changed: NotifyConfigChanged).Share(Sharing.Never);
        CopyExisting = G.Button("copyold", "Copy existing logs there", () => Callbacks.OnCopyRequested?.Invoke(), Tier.User,
            help: "Copies the chat logs in the game's logs folder into the folder above, so the log browser shows them. The originals stay where they are, and logs already copied are skipped.");
        CopyExisting.Enabled = static () => Dir!.V.Length > 0;
        Key = G.KeyBind("key", "Log Browser hotkey",
            help: "Key or modifier chord to open or close the in-game chat log browser (works with vanilla chat too).",
            changed: NotifyConfigChanged, chords: true);
        Layout = G.Dropdown("layout", "Folder layout", new[] { "server", "server_char", "flat" }, "server",
            new[] { "By server", "By server & character", "Flat" },
            help: "How rotated session log files are organized inside the chat logs folder.",
            changed: NotifyConfigChanged);
        Split = G.Dropdown("split", "New file per", new[] { "session", "daily", "daily_all" }, "session",
            new[] { "Session", "Day", "Day, all characters" },
            help: "Session starts a file at each login. Day keeps one file per character and day. Day, all characters keeps one file per server and day whatever your character is called, and notes the name at each login.",
            changed: NotifyConfigChanged);
        Combat = G.Toggle("combat", "Log combat & feedback", true,
            help: "Includes combat rolls and system feedback lines in saved log files. Turn off for RP-only files.",
            changed: NotifyConfigChanged);
        Areas = G.Toggle("areas", "Log area transitions", true,
            help: "Inserts area-change dividers into CX logs for easier navigation (legacy NWN logs stay untouched).",
            changed: NotifyConfigChanged);

        MaxMb = G.Slider("maxmb", "Max file size (MB)", 0, 512, 16, 512, " MB", Tier.Advanced,
            help: "Maximum size per log file before rolling to a new part (0 = unlimited). Default 512 MB.",
            changed: NotifyConfigChanged);
        // The two that delete logs stay with the player who set them: a pasted setup must not remove anything.
        KeepDays = G.Dropdown("keepdays", "Auto-delete after", new[] { 0, 7, 30, 90, 180, 365 }, 0,
            new[] { "Forever", "7 days", "30 days", "90 days", "180 days", "1 year" }, tier: Tier.Advanced,
            help: "Automatically deletes archived logs older than this. Forever keeps every session.",
            changed: NotifyConfigChanged).Share(Sharing.Never);
        MaxTotalMb = G.Dropdown("maxtotalmb", "Total archive cap", new[] { 0, 256, 512, 1024, 2048, 4096 }, 0,
            new[] { "Unlimited", "256 MB", "512 MB", "1 GB", "2 GB", "4 GB" }, tier: Tier.Advanced,
            help: "Deletes oldest archived logs when total chat log storage exceeds this cap.",
            changed: NotifyConfigChanged).Share(Sharing.Never);
        Scale = G.Slider("scale", "Browser scale", 0.75f, 2f, 0.05f, 1f, "x", Tier.Advanced,
            help: "Scales the in-game chat log browser window.");
        Opacity = G.Slider("opacity", "Browser opacity", 0.25f, 1f, 0.05f, 0.96f, "", Tier.Advanced,
            help: "Background opacity of the in-game chat log browser window.");
        AboveNui = G.Toggle("abovenui", Window.AboveNuiLabel, false, Tier.Advanced, help: Window.AboveNuiHelp);

        Placement = new WindowPlacement(G, sized: true, defaultW: 1360f, defaultH: 860f, minW: 640f, minH: 420f);
        X = Placement.X; Y = Placement.Y; W = Placement.W!; H = Placement.H!; Placed = Placement.Placed;
    }

    private static void NotifyConfigChanged() => Callbacks.OnConfigChanged?.Invoke();
}
