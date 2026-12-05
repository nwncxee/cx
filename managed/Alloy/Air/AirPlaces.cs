using System;
using System.Collections.Generic;
using CX.Services.Sound;

namespace CX.Alloy;

/// <summary>What an area offers the place resolver: its tileset, its ARE flags and each tile's corner and edge terrain.</summary>
internal readonly record struct AreaFeatures(string Tileset, uint Flags, List<string[]> Corners, List<string[]> Edges)
{
    /// <summary>The features of an area with <paramref name="tileset"/>, its flags and its tiles' terrain.</summary>
    internal static AreaFeatures Of(string tileset, uint flags, List<string[]> corners, List<string[]> edges)
        => new(tileset, flags, corners, edges);
}

/// <summary>The tileset-to-place rows in force: the code's defaults with a content table's rows merged over them.</summary>
internal sealed class AirPlaceTableState
{
    internal readonly Dictionary<string, string> Rows = new(StringComparer.OrdinalIgnoreCase);
}

/// <summary>Reads an area's place from its features, a builder's held <c>air.place</c> and the tileset table.</summary>
internal static class AirPlaces
{
    /// <summary>The place each stock tileset takes whatever its tiles hold; a <c>winter</c> row marks the set winter and
    /// lets its features pick the place.</summary>
    private static readonly (string Tileset, string Place)[] Defaults =
    {
        ("tcn01", "city"), ("tcm02", "city"),
        ("ttd01", "desert"), ("tti01", "frost"), ("tii01", "ash"), ("tds01", "swamp"), ("tss13", "coastal"),
        ("tin01", "none"), ("tni01", "none"), ("tic01", "none"), ("tni02", "none"), ("twc03", "none"),
        ("tsw01", "none"), ("dag01", "none"),
        ("trs02", "winter"),
    };

    /// <summary>The terrain whose share of the tiles makes an outdoor area a forest.</summary>
    private static readonly string[] TreeCorners = { "trees", "forest" };

    /// <summary>Terrain corner tags that automatically identify desert, swamp/marsh, and lava/volcanic areas.</summary>
    private static readonly string[] DesertCorners = { "desert" },
                                     SwampCorners = { "swamp", "marsh", "bog", "mire" },
                                     LavaCorners = { "lava" };

    /// <summary>The edges that put water beside an outdoor area as surely as a water corner does.</summary>
    private static readonly string[] WaterEdges = { "stream", "river", "dock", "sandbank" };

    private static AirPlaceTableState _table = Table(null);

    /// <summary>The look an area with <paramref name="f"/> takes: the place a held <c>air.place</c> names, else the
    /// table's row for its tileset, else the place its features give it.</summary>
    internal static AirLook Resolve(in AreaFeatures f)
    {
        bool indoor = SoundScene.Indoor(f.Flags);
        bool cave = SoundScene.Material(f.Flags) == SoundScene.CaveRock;
        bool water = !indoor && (AnyOf(f.Corners, ["water"]) || AnyOf(f.Edges, WaterEdges));
        string? row = _table.Rows.TryGetValue(f.Tileset, out string? r) ? r : null;
        bool winter = row == "winter" || AnyOf(f.Corners, ["snow"]);
        AirPlace place = Held() ?? Named(row) ?? Featured(f, indoor);
        return new AirLook(place, winter, water, cave);
    }

    /// <summary>Stock subterranean/crypt/cave tilesets that still take the crypt look even if a builder omitted the
    /// area's underground or natural flag (checked after lava corners so lava dungeons still resolve to ash).</summary>
    private static readonly HashSet<string> CryptTilesets = new(StringComparer.OrdinalIgnoreCase)
    {
        "tdc01", "tde01", "tdm01", "tdr01", "tdt01", "tdb01", "tdi01", "ttu01",
    };

    /// <summary>The place an area's own features give it: lava tiles take ash; underground, natural (cave), or stock
    /// dungeon/crypt interiors take crypt while artificial above-ground interiors (including custom and non-tileset
    /// houses/libraries) take none; outdoors a forest/desert/swamp when at least half its tiles hold that terrain,
    /// else a meadow.</summary>
    private static AirPlace Featured(in AreaFeatures f, bool indoor)
    {
        if (AnyOf(f.Corners, LavaCorners)) return AirPlace.Ash;
        if (indoor)
        {
            bool undergroundOrNatural = (f.Flags & (SoundScene.FlagUnderground | SoundScene.FlagNatural)) != 0;
            return undergroundOrNatural || CryptTilesets.Contains(f.Tileset) ? AirPlace.Crypt : AirPlace.None;
        }
        int count = f.Corners.Count;
        if (count == 0) return AirPlace.Meadow;
        int trees = 0, deserts = 0, swamps = 0;
        foreach (string[] tile in f.Corners)
        {
            if (Treed(tile)) trees++;
            if (Holds(tile, DesertCorners)) deserts++;
            if (Holds(tile, SwampCorners)) swamps++;
        }
        if (trees * 2 >= count) return AirPlace.Forest;
        if (deserts * 2 >= count) return AirPlace.Desert;
        if (swamps * 2 >= count) return AirPlace.Swamp;
        return AirPlace.Meadow;
    }

    /// <summary>Does a tile whose corners are <paramref name="corners"/> hold trees?</summary>
    internal static bool Treed(string[] corners) => Holds(corners, TreeCorners);

    /// <summary>Does any tile in <paramref name="tiles"/> hold one of <paramref name="terrains"/>?</summary>
    private static bool AnyOf(List<string[]> tiles, string[] terrains)
    {
        foreach (string[] tile in tiles)
            if (Holds(tile, terrains)) return true;
        return false;
    }

    /// <summary>Does <paramref name="tile"/> hold one of <paramref name="terrains"/>?</summary>
    private static bool Holds(string[] tile, string[] terrains)
    {
        foreach (string t in tile)
            foreach (string want in terrains)
                if (Is(t, want)) return true;
        return false;
    }

    /// <summary>Is <paramref name="name"/> the terrain <paramref name="want"/>? A raised one ends in <c>+</c>, and the
    /// .set keeps its own case.</summary>
    private static bool Is(string? name, string want)
    {
        if (string.IsNullOrEmpty(name)) return false;
        ReadOnlySpan<char> n = name.AsSpan();
        if (n[^1] == '+') n = n[..^1];
        return n.Equals(want, StringComparison.OrdinalIgnoreCase);
    }

    /// <summary>The place a server or area hold of <c>air.place</c> names; null when none is held or it holds <c>auto</c>.
    /// The player's own value never picks one.</summary>
    private static AirPlace? Held() => !Air.Place.Enforced ? null : Named(Air.Place.V);

    /// <summary>The place <paramref name="name"/> names; null for no name, <c>winter</c>, <c>auto</c> or one unknown.</summary>
    private static AirPlace? Named(string? name)
    {
        foreach ((string n, AirPlace place) in Kinds) if (n == name) return place;
        return null;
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
    internal static void Load(IEnumerable<(string Tileset, string Place)>? rows) => _table = Table(rows);

    /// <summary>The defaults with <paramref name="rows"/> merged over them; a row naming no place is dropped.</summary>
    private static AirPlaceTableState Table(IEnumerable<(string Tileset, string Place)>? rows)
    {
        var s = new AirPlaceTableState();
        foreach ((string set, string place) in Defaults) s.Rows[set] = place;
        if (rows == null) return s;
        foreach ((string set, string place) in rows)
        {
            string p = place.ToLowerInvariant();
            if (p == "winter" || Named(p) != null) s.Rows[set] = p;
        }
        return s;
    }
}
