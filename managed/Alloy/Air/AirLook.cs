using System;

namespace CX.Alloy;

/// <summary>A layer of what hangs in the air; a place's look is a set of them.</summary>
[Flags]
internal enum AirLayer
{
    None = 0, Dust = 1, NightMist = 2, Motes = 4, Pollen = 8, Haze = 16, Leaves = 64,
    Sand = 128, Frost = 256, Embers = 512, Spores = 1024, Spray = 2048,
    /// <summary>The layers that lie on the ground and move with the air grid.</summary>
    Lying = Dust | NightMist,
}

/// <summary>The kind of place an area's air reads as.</summary>
internal enum AirPlace { None, Crypt, City, Forest, Meadow, Desert, Frost, Ash, Swamp, Coastal }

/// <summary>An area's air: its place and what about it changes the layers (snow, water close by, a cave).</summary>
internal readonly record struct AirLook(AirPlace Place, bool Winter, bool Water, bool Cave)
{
    /// <summary>The layers this look hangs in the air by day or by night: night mist gathers by water over a meadow,
    /// forest or coastal area and stays all day in a swamp (never in a city), pollen floats over a meadow by day and
    /// leaves fall in a forest, and snow stops both.</summary>
    internal AirLayer Layers(bool night)
    {
        AirLayer own = Place switch
        {
            AirPlace.Crypt => AirLayer.Dust | AirLayer.Motes,
            AirPlace.Meadow => night || Winter ? AirLayer.None : AirLayer.Pollen,
            AirPlace.Forest => AirLayer.Haze | (Winter ? AirLayer.None : AirLayer.Leaves),
            AirPlace.Desert => AirLayer.Dust | AirLayer.Sand,
            AirPlace.Frost => AirLayer.Dust | AirLayer.Frost,
            AirPlace.Ash => AirLayer.Dust | AirLayer.Embers,
            AirPlace.Swamp => AirLayer.NightMist | AirLayer.Spores,
            AirPlace.Coastal => AirLayer.Dust | AirLayer.Spray,
            _ => AirLayer.None,
        };
        bool open = Place is AirPlace.Meadow or AirPlace.Forest or AirPlace.Coastal;
        return own | (night && Water && open ? AirLayer.NightMist : AirLayer.None);
    }
}

/// <summary>One particle of a layer: where it is and how it moves, in metres and metres a second.</summary>
internal readonly record struct AirParticle(System.Numerics.Vector3 Pos, System.Numerics.Vector3 Vel);

/// <summary>A gust front crossing the air: whether one is passing, how strong it is and which way it runs.</summary>
internal readonly record struct AirFront(bool Live, float Strength, System.Numerics.Vector2 Dir);
