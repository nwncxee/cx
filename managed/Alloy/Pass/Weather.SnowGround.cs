using System.Numerics;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The snow terms the lit stage reads past the cover itself (<c>cx_wx_snowmap.glsl</c>): the area's patterns, the
/// map of what the snow lies on, and how it breaks up.</summary>
internal static unsafe partial class Weather
{
    /// <summary>The snow map's origin, its uv per metre and whether it is held.</summary>
    private static Vector4 SnowMapXf => default;

    /// <summary>Whether the near snow surface draws this frame, in which case the ground below it keeps no prints.</summary>
    internal static bool SnowSheetLive => false;

    private static void SnowTerms(ref RustAlloyLitTerms t, bool on)
    {
        if (!on) return;
        t.SnowArea = new Vector4(SnowOffset, SnowCrust, SnowWindAngle);
        t.SnowMapXf = SnowMapXf;
        t.SnowForm = new Vector4(SnowClumps, SnowRoadClear, SnowCoverM, SnowSheetLive ? 1f : 0f);
    }

    /// <summary>How strongly disturbed snow breaks into lumps, 0..1.</summary>
    private static float SnowClumps => 1f;
    /// <summary>Metres of snow at full cover.</summary>
    internal static float SnowCoverM => 0.10f;
}
