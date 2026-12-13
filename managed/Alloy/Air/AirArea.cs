using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Services.Anim;

namespace CX.Alloy;

/// <summary>Reads what the air's place resolver needs once an area loads: the area's tileset, flags and tile terrain,
/// and the content's <c>cx_airplace.2da</c> merged over the code's defaults, backed by
/// <c>cx_host::services::alloy_sims::AirAreaRustService</c>.</summary>
public sealed unsafe class AirArea : IExtenderService
{
    private static AirAreaState _s = new();

    /// <summary>The place table's resref and its two columns.</summary>
    private const string Table = "cx_airplace", TilesetColumn = "Tileset", PlaceColumn = "Place";

    /// <summary>Where a tile's trunks stand within it, metres from its low corner.</summary>
    private const float TrunkNear = 2.5f, TrunkFar = 7.5f;

    /// <summary>The features of the area loaded last; empty until one loads.</summary>
    internal static AreaFeatures Features => _s.Features;

    /// <summary>True once at least one area load has populated <see cref="Features"/> (including non-tileset areas).</summary>
    internal static bool HasLoaded => _s.HasLoaded || RustHost.P17AsAirAreaEpochState().HasLoaded != 0;

    /// <summary>Where the trunks of the area loaded last stand on the ground: four on each tile whose corners hold trees.</summary>
    internal static ReadOnlySpan<Vector2> Trunks => _s.Trunks;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _s.Log = log;
        if (!EngineLayout.Require(log, "AirArea", "CNWCArea", "CNWTile", "CNWTileData")
            || !SymbolMap.Require(log, "AirArea", SymbolMap.AreaLoadArea, SymbolMap.TileSetGet, SymbolMap.TileSetGetTileData)) return;
        _s.TableReady = EngineLayout.Require(log, "AirArea", "CNWRules", "CTwoDimArrays", "C2DA")
                        && SymbolMap.Require(log, "AirArea", SymbolMap.Rules, SymbolMap.ExoResMan, SymbolMap.ResManExists,
                                             SymbolMap.TwoDimGetCached2DA, SymbolMap.C2DAGetCExoStringEntry,
                                             SymbolMap.ExoStringInit, SymbolMap.ExoStringDtor);
        _s.Rules = Native.Sym(SymbolMap.Rules);
        _s.ResMan = Native.Sym(SymbolMap.ExoResMan);
        RustHost.P17AsAirAreaSetTableReady(_s.TableReady);
        nint enterCb = (nint)(delegate* unmanaged[Cdecl]<nint, void>)&OnAreaEntered;
        if (!RustHost.P17AsAirAreaInit(hooks, enterCb))
            log.Always("AirArea: the area load did not chain -- every area's air reads as an outdoor meadow with no tileset");
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnAreaEntered(nint areaPtr)
    {
        if (areaPtr != 0) Enter(new CNWCArea((IntPtr)areaPtr));
    }

    /// <summary>Cold, once an area: copy the new area's features and read the place table afresh.</summary>
    private static void Enter(CNWCArea area)
    {
        AirAreaState s = _s;
        IntPtr set = area.TileSet.Ptr;
        string tileset = set != IntPtr.Zero ? Weather.Tileset : string.Empty;
        var corners = new List<string[]>();
        var edges = new List<string[]>();
        var trunks = new List<Vector2>();
        uint count = RustHost.P17AsAirTileCount(area.TileWidth, area.TileHeight);
        CNWTile tiles = area.Tiles;
        if (set != IntPtr.Zero && tiles.Ptr != IntPtr.Zero && count > 0)
        {
            uint tw = (uint)area.TileWidth;
            for (uint i = 0; i < count; i++)
            {
                IntPtr data = new CNWTileSet(set).TileSetGetTileData(tiles[(int)i].Id);
                if (data == IntPtr.Zero) continue;
                string[] named = Names(new CNWTileData(data).Corners);
                corners.Add(named);
                edges.Add(Names(new CNWTileData(data).Edges));
                if (AirPlaces.Treed(named) && RustHost.P17AsAirTileCoords(i, tw, out uint col, out uint row))
                    Seat(trunks, (int)col, (int)row);
            }
        }
        s.Trunks = trunks.ToArray();
        s.Features = AreaFeatures.Of(tileset, area.Flags, corners, edges);
        s.HasLoaded = true;
        RustP17AirTileSummary summary = AirPlaces.Summarize(corners, edges);
        RustHost.P17AsAirAreaCommitEnter(tileset, area.Flags, summary, s.Trunks);
        List<(string, string)>? rows = Rows();
        AirPlaces.Load(rows);
        s.Log?.Info($"AirArea: '{tileset}' flags {area.Flags}, {corners.Count} tile(s), {(rows == null ? "no cx_airplace.2da" : $"cx_airplace.2da with {rows.Count} row(s)")}");
    }

    // ponytail: a tile with one tree corner seats all four whatever its rotation; seat by corner once the tile's orientation is read.
    /// <summary>Seat four trunks on the tile in column <paramref name="x"/>, row <paramref name="y"/>, one in each quarter.</summary>
    private static void Seat(List<Vector2> trunks, int x, int y)
    {
        Vector2 low = new(x * CX.Alloy.Db.TileBuild.TileSize, y * CX.Alloy.Db.TileBuild.TileSize);
        trunks.Add(low + new Vector2(TrunkNear, TrunkNear));
        trunks.Add(low + new Vector2(TrunkFar, TrunkNear));
        trunks.Add(low + new Vector2(TrunkNear, TrunkFar));
        trunks.Add(low + new Vector2(TrunkFar, TrunkFar));
    }

    /// <summary>The text of each of <paramref name="strings"/>.</summary>
    private static string[] Names(Span<ExoStringRec> strings)
    {
        var names = new string[strings.Length];
        for (int i = 0; i < names.Length; i++) names[i] = strings[i].Buf == null ? string.Empty : strings[i].Text;
        return names;
    }

    /// <summary>The content's place table rows, or null when no content supplies <c>cx_airplace.2da</c>; asked of the
    /// resource chain first, because the 2DA cache logs a failed load for a file that is missing.</summary>
    private static List<(string, string)>? Rows()
    {
        AirAreaState s = _s;
        if (!s.TableReady || s.ResMan == IntPtr.Zero || s.Rules == IntPtr.Zero) return null;
        IntPtr resMan = *(IntPtr*)s.ResMan, rules = *(IntPtr*)s.Rules;
        if (resMan == IntPtr.Zero || rules == IntPtr.Zero) return null;
        ResRef name = ResRef.Of(Table);
        if (EngineFn.ResManExists(resMan, &name, ResTypes.TwoDa, null) == 0) return null;
        IntPtr arrays = new CNWRules(rules).TwoDimArrays;
        if (arrays == IntPtr.Zero) return null;
        IntPtr table = new CTwoDimArrays(arrays).Cached(name);
        if (table == IntPtr.Zero) return null;
        var rows = new List<(string, string)>();
        int count = new C2DA(table).Rows;
        for (int r = 0; r < count; r++)
            if (RigMap.Cell(table, r, TilesetColumn) is { } set && RigMap.Cell(table, r, PlaceColumn) is { } place)
                rows.Add((set, place));
        return rows;
    }
}

/// <summary>The lifetime owner: managed handles and the last area's features and trunks.</summary>
internal sealed unsafe class AirAreaState
{
    internal ExtenderLog? Log;
    internal IntPtr Rules, ResMan;
    internal bool TableReady, HasLoaded;
    internal AreaFeatures Features = AreaFeatures.Of(string.Empty, 0, [], []);
    internal Vector2[] Trunks = [];
}
