using System.Numerics;
using CX.Framework;

namespace CX.Alloy;

/// <summary>What the snow is like in this area, the same for every player in it: the two patterns its drifts lie in and
/// the mix between them, how far it has turned from powder to crust, and the wind that laid it.</summary>
internal static unsafe partial class Weather
{
    /// <summary>The drift patterns of the day that ends and the day that begins, and how far the one has become the other.</summary>
    internal static uint SnowSeedA => 0;
    internal static uint SnowSeedB => 0;
    internal static float SnowSeedMix => 0f;
    /// <summary>The area's own offset into the tiling patterns, in metres.</summary>
    internal static Vector2 SnowOffset => default;
    /// <summary>0 = powder, 1 = crust that breaks into lumps.</summary>
    internal static float SnowCrust => 0f;
    /// <summary>The heading of the wind that laid the drifts, in radians.</summary>
    internal static float SnowWindAngle => 0f;
    /// <summary>How clear roads are kept: 0 = buried like the field beside them, 1 = the road always shows.</summary>
    internal static float SnowRoadClear => SnowRoads.V;
}
