using System.Numerics;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>The bimodal snow shelter field: three compute passes downsample the 2048^2 cover map to 512^2
/// <c>(d_top, d_bot, f_open, 0)</c> and run a separable 1D bimodal Gaussian blur so roof edges, multi-height
/// overhangs, and leaf-cutout tree canopies feather smoothly at 4 texelFetches per fragment without Chebyshev
/// variance collapse or 8-tap cutout aliasing. Shares the snapshot-depth unit (14), re-bound at every lit
/// and grass program bind; the OIT accumulate takes that unit back, so blended draws fall back safely.</summary>
internal static unsafe partial class Weather
{
    /// <summary>Metres of depth separation that splits overhead roofs/canopies from ground beneath them.</summary>
    private const float SnowGapM = 0.75f;
    /// <summary>Soft depth transition thickness (metres) around <c>d_top</c> and <c>d_bot</c>, strictly below
    /// <see cref="SnowBaseLiftM"/> so open ground and roof tops read exact 1.0.</summary>
    private const float SnowSoftZM = 0.22f;
    /// <summary>How far above a surface (metres) the sky over it is asked for: over the grass, the crops and the flowers that stand on the
    /// ground, which shelter none of it, or each would leave a bare patch the shape of itself.</summary>
    private const float SnowBaseLiftM = 0.65f;
    /// <summary>Additional vertical slope compensation per tan(slope) proportional to blur sigma.</summary>
    private const float SnowSlopeLiftScale = 1.15f;
    /// <summary>Maps <see cref="CoverSoft"/> (metres feather) to separable Gaussian sigma (metres).</summary>
    private const float SnowSigmaShare = 0.65f, SnowSigmaMinM = 0.20f;
    private const int SnowFieldMax = 512;

    internal static int EsmBakes;
    /// <summary>The cover map's side at its last bake: what a knob-driven shelter re-bake sizes the cache by.</summary>
    private static int _coverMapSize;

    /// <summary>Per lit / grass program bind: the bimodal snow field parameters on its unit (0 = none).
    /// Under OIT the unit is NOT touched: the pass bound the opaque depth there and the list program's early-Z
    /// fetches it by pixel -- a top-down map in its place discards in a screen-glued shape. Those draws take
    /// the live fallback test.</summary>
    internal static Vector4 EsmTerms(bool oit)
    {
        bool on = !oit && EsmOk && Cover.V && CasterPass.CoverFresh;
        return new Vector4(_vks.SnowSoftZ, _vks.SnowBaseLift, on ? 1f : 0f, _vks.SnowSlopeLift);
    }

    /// <summary>What the grass's scatter goes by to stand a tuft in the snow: the cover and how uneven it lies, the area's terms
    /// (<c>cx_wx_snowmap.glsl</c>) with the count of the maps its ground has had, and the shelter field it is open to the sky by. Two equal ones bury a tuft as deep, so the crust
    /// and the wind, which bury nothing and change all the time, are left out; all nothing while no snow lies.</summary>
    internal readonly record struct GrassSnow(Vector2 Lies, Vector4 Area, Vector4 MapXf, int Map, Vector4 Form, Vector4 CoverEsm, int Bake, bool Noise);

    internal static GrassSnow GrassSnowNow()
        => SnowShown <= 0f ? default
         : new(new Vector2(SnowShown, SnowVary.V), new Vector4(SnowOffset, 0f, 0f), SnowMapXf, _ground.Sent,
               new Vector4(0f, SnowRoadClear, SnowCoverM, SnowSheetLive ? 1f : 0f), EsmTerms(false), _vks.FilteredBake, _vks.NoiseDone);

    /// <summary>The cover map is gone with its bake (area edge, flush failure): so is the snow field.</summary>
    internal static void EsmRelease() { _vks.EsmValid = false; _vks.FilteredBake = -1; ShelterRelease(); }

    /// <summary>A plain-depth copy of this cover bake is held, on whichever backend draws.</summary>
    private static bool CoverDepthOk => _vks.EsmValid;
}
