using System;
using System.Collections.Generic;
using CX.Framework;

namespace CX.Alloy;

/// <summary>What an area offers the place resolver: its tileset, its ARE flags and each tile's corner and edge terrain.</summary>
internal readonly record struct AreaFeatures(string Tileset, uint Flags, List<string[]> Corners, List<string[]> Edges)
{
    /// <summary>The features of an area with <paramref name="tileset"/>, its flags and its tiles' terrain.</summary>
    internal static AreaFeatures Of(string tileset, uint flags, List<string[]> corners, List<string[]> edges)
        => new(tileset, flags, corners, edges);
}

/// <summary>Reads an area's place from its features, a builder's held <c>air.place</c> and the tileset table,
/// backed by Verus-verified parsers &amp; precedence resolution in <c>cx_core::alloy_sims_core</c> and
/// <c>cx_host::services::alloy_sims</c>.</summary>
internal static class AirPlaces
{
    /// <summary>The look an area with <paramref name="f"/> takes: the place a held <c>air.place</c> names, else the
    /// table's row for its tileset, else the place its features give it.</summary>
    internal static AirLook Resolve(in AreaFeatures f)
    {
        RustP17AirTileSummary sum = Summarize(f.Corners, f.Edges);
        RustP17AirLookResult r = RustHost.P17AsAirPlacesResolve(
            f.Tileset, f.Flags, Air.Place.Enforced, Air.Place.V, sum);
        return new AirLook((AirPlace)r.Place, r.Winter != 0, r.Water != 0, r.Cave != 0);
    }

    /// <summary>Aggregate terrain counts and flags from per-tile corner and edge tags using Rust classifiers.</summary>
    internal static RustP17AirTileSummary Summarize(List<string[]> corners, List<string[]> edges)
    {
        var sum = new RustP17AirTileSummary { TileCount = (uint)corners.Count };
        foreach (string[] tile in corners)
        {
            byte tileBits = 0;
            foreach (string t in tile)
                tileBits |= RustHost.P17AsAirClassifyCorner(t);
            if ((tileBits & 1) != 0) sum.TreeTiles++;
            if ((tileBits & 2) != 0) sum.DesertTiles++;
            if ((tileBits & 4) != 0) sum.SwampTiles++;
            if ((tileBits & 8) != 0) sum.HasLava = 1;
            if ((tileBits & 16) != 0) sum.HasWaterCorner = 1;
            if ((tileBits & 32) != 0) sum.HasSnow = 1;
        }
        foreach (string[] tile in edges)
        {
            if (sum.HasWaterEdge != 0) break;
            foreach (string e in tile)
                if (RustHost.P17AsAirIsWaterEdge(e)) { sum.HasWaterEdge = 1; break; }
        }
        return sum;
    }

    /// <summary>Does a tile whose corners are <paramref name="corners"/> hold trees?</summary>
    internal static bool Treed(string[] corners)
    {
        foreach (string t in corners)
            if ((RustHost.P17AsAirClassifyCorner(t) & 1) != 0) return true;
        return false;
    }

    /// <summary>The places <c>air.place</c> can name, by the name it spells them with.</summary>
    internal static readonly (string Name, AirPlace Place)[] Kinds =
    [
        ("none", AirPlace.None), ("crypt", AirPlace.Crypt), ("city", AirPlace.City),
        ("forest", AirPlace.Forest), ("meadow", AirPlace.Meadow),
        ("desert", AirPlace.Desert), ("frost", AirPlace.Frost), ("ash", AirPlace.Ash),
        ("swamp", AirPlace.Swamp), ("coastal", AirPlace.Coastal),
    ];

    /// <summary>Replace the content table's rows, merged over the defaults; null restores the shipped table.</summary>
    internal static void Load(IEnumerable<(string Tileset, string Place)>? rows)
    {
        RustHost.P17AsAirPlacesClearOverrides();
        if (rows == null) return;
        foreach ((string set, string place) in rows)
            RustHost.P17AsAirPlacesPutOverride(set, place);
    }
}
