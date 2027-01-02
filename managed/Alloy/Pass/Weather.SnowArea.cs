using System;
using System.Numerics;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>What the snow is like in this area, the same for every player in it: how much of it the ground heads for, the
/// two patterns its drifts lie in and the mix between them, how far it has turned from powder to crust, and the wind that
/// laid it. Rust works it out (<c>snow_area</c>) from the area's resref and the module date; the content's
/// <c>cx_snow.2da</c> and the server's <c>snow.*</c> lines may direct any of it.</summary>
internal static unsafe partial class Weather
{
    /// <summary>The optional table of the content's wishes, and the prefix of the server's.</summary>
    private const string SnowTable = "cx_snow", SnowPrefix = "snow.";

    /// <summary>What directs the snow here: whether the server's lines are listened for, and the content edge the table was
    /// read at.</summary>
    private sealed class SnowWishesState
    {
        public long ContentEdge = long.MinValue;
        public bool Registered;
    }
    private static readonly SnowWishesState _snowWishes = new();

    /// <summary>This client's view of the area's snow.</summary>
    private sealed class SnowAreaState
    {
        public RustSnowAreaNow Now = new() { Roads = 1f };
        /// <summary>Self-checks: the area and date asked about in place of the game's.</summary>
        public (string Area, RustSnowDate Date)? StandIn;
    }
    private static SnowAreaState _snowArea = new();

    /// <summary>The drift patterns of the day that ends and the day that begins, and how far the one has become the other.</summary>
    internal static uint SnowSeedA => _snowArea.Now.SeedA;
    internal static uint SnowSeedB => _snowArea.Now.SeedB;
    internal static float SnowSeedMix => _snowArea.Now.Mix;
    /// <summary>The area's own offset into the tiling patterns, in metres.</summary>
    internal static Vector2 SnowOffset => _snowArea.Now.Offset;
    /// <summary>0 = powder, 1 = crust that breaks into lumps.</summary>
    internal static float SnowCrust => _snowArea.Now.Crust;
    /// <summary>The heading of the wind that laid the drifts, in radians from east towards north: between the two patterns,
    /// and each pattern's own, which stays put for as long as the pattern shows.</summary>
    internal static float SnowWindAngle => _snowArea.Now.Wind;
    internal static float SnowWindA => _snowArea.Now.WindA;
    internal static float SnowWindB => _snowArea.Now.WindB;
    /// <summary>How clear roads are kept: 0 = buried like the field beside them, 1 = the road always shows.</summary>
    internal static float SnowRoadClear => _snowArea.Now.Roads * SnowRoads.V;
    /// <summary>The cover the ground heads for, 0..1; 0 where nothing keeps snow on it.</summary>
    internal static float SnowTarget => _snowArea.Now.Cover;

    private static string SnowAreaStats()
    {
        ref readonly RustSnowAreaNow n = ref _snowArea.Now;
        return n.Lies == 0 ? "" : $" of {n.Cover:F2}{(n.Told != 0 ? " (held)" : "")} drifts {n.SeedA:x8}/{n.SeedB:x8} at {n.Mix:F2} crust {n.Crust:F2} roads {n.Roads:F2}";
    }

    /// <summary>The server's side, once: the capability and the <c>snow.*</c> policy lines.</summary>
    private static void InstallSnowArea()
    {
        if (_snowWishes.Registered) return;
        _snowWishes.Registered = true;
        Capabilities.Register("snow", 1, static () => !_off && Enabled.V && AlloyGate.Capable && !AlloyGate.OptedOut);
        ServerPolicy.Handle(SnowPrefix, SetSnowLine, RustHost.SnowAreaRelease, static () => $"snow: {RustHost.cxrs_snow_area_held()} line(s)");
        ServerPolicy.Quiet(SnowPrefix);
        ServerPolicy.OnClear(static () => RustHost.SnowAreaRelease(""));
    }

    private static bool SetSnowLine(string rest, string value)
    {
        string key = SnowPrefix + rest;
        if (RustHost.SnowAreaLine(key, value) is not { } why) return true;
        PolicyRefusals.Add(RefusalKind.Property, key, value, why);
        return false;
    }

    /// <summary>Read <c>cx_snow.2da</c> again when the resource set has changed (a module entered or left, an NWSync manifest
    /// swapped), once an edge whatever comes of it. A steady frame is one compare.</summary>
    private static void SyncSnowTable()
    {
        long edge = NwSyncReader.ContentEdge * 2 + (GameGate.InModule ? 1 : 0);
        if (edge == _snowWishes.ContentEdge) return;
        _snowWishes.ContentEdge = edge;
        byte[]? raw = Db.TexRegistry.ReadResourceBytes(SnowTable, ResTypes.TwoDa, out string? why);
        int rows = RustHost.SnowAreaLoad(raw ?? []);
        if (raw != null) _log?.Info($"Weather: {SnowTable}.2da directs the snow with {rows} row(s)");
        else if (why != null) _log?.Info($"Weather: {SnowTable}.2da would not read ({why}): the snow is automatic");
    }

    /// <summary>The area's snow this frame. The date is the game's own copy, which the server sends with every area and on
    /// every change. It counts whole hours; how far the hour has run differs from client to client, so it is not asked with.</summary>
    private static ref readonly RustSnowAreaNow TickSnowArea(float dt, bool snowing, bool settle)
    {
        SnowAreaState s = _snowArea;
        var ask = new RustSnowAreaIn
        {
            Dt = dt, MeltSec = MeltSec.V, Ground = _snow, Snowing = snowing ? (byte)1 : (byte)0,
            Indoors = FrameInputs.Interior ? (byte)1 : (byte)0, Settle = settle ? (byte)1 : (byte)0,
        };
        if (s.StandIn is { } stand) (ask.Area, ask.Date) = (ResRef.Of(stand.Area), stand.Date);
        else
        {
            SyncSnowTable();
            CNWCArea area = SceneInputs.CurrentArea();
            if (!area.IsNull)
                fixed (byte* name = area.Resref) ask.Area = ResRef.Of(name);
            ask.Tileset = ResRef.Of(_tileset);
            ShaderExposedRuntimeData rt = AlloyRenderer.Rt;
            if (!rt.IsNull) ask.Date = new RustSnowDate { Year = rt.ModuleYear, Month = rt.ModuleMonth, Day = rt.ModuleDay, Hour = rt.ModuleHour };
        }
        fixed (RustSnowAreaNow* now = &s.Now) RustHost.cxrs_snow_area_tick(&ask, now);
        return ref s.Now;
    }
}
