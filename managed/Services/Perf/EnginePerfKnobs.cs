using CX.Framework;

namespace CX.Services.Perf;

/// <summary>The <c>perf</c> knob group controlling Tier 1 &amp; Tier 2 Rust engine CPU accelerations.</summary>
internal static class EnginePerfKnobs
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled;

    // Tier 1: C2DA, ResMan / NWSync / ERF, Client AI leaves, TLK
    internal static readonly Knob<bool> TwoDa;
    internal static readonly Knob<bool> ResMan;
    internal static readonly Knob<bool> ResManOverride;
    internal static readonly Knob<bool> ResManIndex;
    internal static readonly Knob<bool> ResManNwSync;
    internal static readonly Knob<bool> ResManEncap;
    internal static readonly Knob<bool> AiLookAt;
    internal static readonly Knob<int> AiLookAtStride;
    internal static readonly Knob<bool> AiNoLine;
    internal static readonly Knob<bool> AiSetWind;
    internal static readonly Knob<bool> Tlk;

    // Tier 2: Object table, GFF index, Walkmesh / Area load, Net CRC / Uncompress, GUI picking & bubbles
    internal static readonly Knob<bool> ObjTable;
    internal static readonly Knob<bool> GffIndex;
    internal static readonly Knob<bool> WalkmeshGrid;
    internal static readonly Knob<bool> AabbIterative;
    internal static readonly Knob<bool> DeferMapIcons;
    internal static readonly Knob<bool> BorderIndex;
    internal static readonly Knob<bool> NetCrc;
    internal static readonly Knob<bool> NetUncompressGuard;
    internal static readonly Knob<bool> GuiHitMemo;
    internal static readonly Knob<bool> GuiFeedbackMemo;
    internal static readonly Knob<int> GuiFeedbackTtlMs;
    internal static readonly Knob<bool> GuiBubbleSweep;

    static EnginePerfKnobs()
    {
        G = KnobGroup.Declare("perf", "General", "Performance",
            master: "CPU optimizations",
            masterDefault: false,
            masterEffect: Effect.Restart,
            masterHelp: "Enables faster client-side CPU paths for data loading, world updates, and UI responsiveness. Off leaves default client paths untouched.",
            order: 107,
            title: "CPU optimizations");
        Enabled = G.Master!;

        G.Section("Data & Resources");
        TwoDa = G.Toggle("twoda", "Table lookup optimization", true, Tier.Advanced,
            help: "Speeds up repeated game data table lookups.");
        ResMan = G.Toggle("resman", "Resource loading optimizations", true, Tier.Advanced,
            help: "Master live toggle for client resource loading optimizations.");
        ResManOverride = G.Toggle("resman_override", "Override lookup fast path", true, Tier.Advanced,
            help: "Reduces overhead when checking for resource overrides.");
        ResManIndex = G.Toggle("resman_index", "Resource index optimization", true, Tier.Advanced,
            help: "Speeds up lookups across mounted game resources.");
        ResManNwSync = G.Toggle("resman_nwsync", "NWSync read optimization", true, Tier.Advanced,
            help: "Reduces per-read overhead when loading NWSync assets.");
        ResManEncap = G.Toggle("resman_encap", "Archive read optimization", true, Tier.Advanced,
            help: "Speeds up reads from encapsulated resource archives.");
        Tlk = G.Toggle("tlk", "String table optimization", true, Tier.Advanced,
            help: "Speeds up repeated text and string-table lookups.",
            changed: RustHost.PerfEngineRefreshKnobs);
        ObjTable = G.Toggle("obj_table", "Object lookup optimization", true, Tier.Advanced,
            help: "Speeds up client game-object lookups.",
            changed: RustHost.PerfEngineRefreshKnobs);
        GffIndex = G.Toggle("gff_index", "Structured data optimization", true, Tier.Advanced,
            help: "Speeds up repeated structured game-data lookups.",
            changed: RustHost.PerfEngineRefreshKnobs);

        G.Section("World & AI");
        AiLookAt = G.Toggle("ai_lookat", "Creature look-at optimization", true, Tier.Advanced,
            help: "Reduces CPU work spent on nearby creature look-at updates.");
        AiLookAtStride = G.Slider("ai_lookat_stride", "Look-at update interval", 1, 32, 1, 8, " frames", Tier.Advanced,
            help: "Update interval in frames for distant idle creatures (1 = every frame).");
        AiNoLine = G.Toggle("ai_noline", "Movement check optimization", true, Tier.Advanced,
            help: "Speeds up creature line-of-movement checks in crowded areas.");
        AiSetWind = G.Toggle("ai_setwind", "Wind update optimization", true, Tier.Advanced,
            help: "Reduces redundant per-object wind state updates.");
        WalkmeshGrid = G.Toggle("walkmesh_grid", "Walkmesh query optimization", true, Tier.Advanced,
            help: "Speeds up terrain and walkmesh height queries.");
        AabbIterative = G.Toggle("aabb_iterative", "Line-of-sight optimization", true, Tier.Advanced,
            help: "Uses a streamlined walkmesh line-of-sight traversal.");
        DeferMapIcons = G.Toggle("defer_map_icons", "Deferred map icons", true, Tier.Advanced,
            help: "Defers minimap icon setup during area loads until needed.");
        BorderIndex = G.Toggle("border_index", "Area border optimization", true, Tier.Advanced,
            help: "Speeds up area border setup during area transitions.");

        G.Section("Network & UI");
        NetCrc = G.Toggle("net_crc", "Network checksum optimization", true, Tier.Advanced,
            help: "Speeds up network packet checksum work.");
        NetUncompressGuard = G.Toggle("net_uncompress_guard", "Compressed frame pre-check", true, Tier.Advanced,
            help: "Adds lightweight checks on compressed network frames.").Share(Sharing.Never);   // a stranger's setup must not turn a check on network data off
        GuiHitMemo = G.Toggle("gui_hit_memo", "UI hit-test caching", true, Tier.Advanced,
            help: "Reduces repeated UI hit-test work within a frame.");
        GuiFeedbackMemo = G.Toggle("gui_feedback_memo", "Hover pick caching", true, Tier.Advanced,
            help: "Briefly caches stationary cursor world picks.");
        GuiFeedbackTtlMs = G.Slider("gui_feedback_ttl_ms", "Hover pick cache window", 0, 100, 2, 16, " ms", Tier.Advanced,
            help: "How long a stationary hover pick may be reused (0 disables caching).");
        GuiBubbleSweep = G.Toggle("gui_bubble_sweep", "Floating bubble optimization", true, Tier.Advanced,
            help: "Speeds up layout when many chat or feedback bubbles are onscreen.");

        G.Status = RustHost.PerfEngineStatus;
    }
}
