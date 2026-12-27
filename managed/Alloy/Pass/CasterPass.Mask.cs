using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Alloy.Db;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The cutout mask: the mode that says which diffuse earns the alpha-tested depth stage (<see cref="CasterTable.Pass"/>), the
/// threshold each kind of caster is tested at, and the ordered dither its discard steps on.</summary>
public sealed unsafe partial class CasterPass
{
    /// <summary>Masked shadow depth (<c>/shadow mask</c>): 1 = alpha-tested, 0 = the solid program for masked
    /// batches (prices the fetch + discard), -1 = skip them (prices their raster), 2 = alpha-tested only where
    /// the texture's hole fraction reaches <c>/shadow maskholes</c> (a gate, a railing), solid elsewhere (a
    /// leaf card). Default 2.</summary>
    private static int _maskMode => Shadows.Mask.V;
    /// <summary><c>/shadow maskdither N</c>: the shadow-texel block the masked stage's ordered discard
    /// steps on (1 = per texel, the receiver's PCF averages it; 2 = 2x2 clumps read softer but blotchier);
    /// 0 = off. Never per-frame: the maps are cached, and a jittering pattern is a permanent mover.</summary>
    private static int _maskDither => Shadows.MaskDither.V;
    /// <summary>Past this the blocks read as a pattern, not a shadow.</summary>
    internal const int MaskDitherMax = 16;

    /// <summary>The two engine thresholds. Alpha means COVERAGE on everything the engine ships, so the
    /// default is the engine's own 0.2 -- the value its colour pass uses, which is what makes a leaf cast a
    /// leaf. The exception is an env-mapped material, where the diffuse alpha is REFLECTIVITY
    /// (<c>fEnvMapLevel = 1 - alpha</c>): a polished floor at alpha 0.3 is solid and must keep its shadow.</summary>
    private const float CutoutDiscard = 0.2f, EnvAlphaDiscard = 0.02f;

    /// <summary>Which threshold a masked caster tests its mask at, as a KIND rather than the number. The
    /// staging key, the dither and the <c>uEnvAlpha</c> flag each need to know WHICH, and recovering that
    /// from a float equality goes wrong silently the day one of the three values moves or becomes a knob.</summary>
    internal enum CasterCut : byte
    {
        /// <summary>The engine's own <c>fAlphaDiscardValue</c> -- what makes a leaf cast a leaf. Past the cut its alpha is
        /// no opacity: the colour pass draws the texel solid, and a mip's alpha is rescaled to hold the sheet's
        /// coverage at the cut (<see cref="Db.MipChain"/>), which leaves a kept texel just above it. So only the
        /// object's fade dithers it.</summary>
        Cutout = 0,
        /// <summary>Env-mapped: the diffuse alpha is reflectivity, so only empty texels may punch through.</summary>
        EnvAlpha = 1,
        /// <summary>A declared coverage material: the layer's own cut, so the shadow drops exactly the texels
        /// the draw does rather than cutting a hard 0.2 hole out of geometry that draws nearly solid.</summary>
        Coverage = 2,
        /// <summary>The engine's cut on a diffuse whose alpha the colour pass blends by (glass, a soft-alpha body): what
        /// passes the cut dithers on that alpha, and casts a partial shadow.</summary>
        Graded = 3,
        /// <summary>An opaque content caster: no alpha cutout and no dither.</summary>
        Opaque = 4,
        /// <summary>An opaque content caster whose object is faded under 1: no alpha cutout, dithered on record alpha.</summary>
        OpaqueFade = 5,
    }

    /// <summary>The threshold each kind tests at -- the one place a kind becomes a number.</summary>
    internal static float Threshold(CasterCut kind) => kind switch
    {
        CasterCut.Opaque or CasterCut.OpaqueFade => -1f,
        CasterCut.Coverage => CoverageLayer.Cut,
        CasterCut.EnvAlpha => EnvAlphaDiscard,
        _ => CutoutDiscard,
    };

    /// <summary>The ordered-dither block for a batch of this kind. A coverage batch always dithers: the
    /// dither IS how the shadow map carries fractional coverage, so at 0 its cut would stamp a near-solid
    /// silhouette -- strictly worse than the 0.2 one it replaced.</summary>
    internal static int DitherFor(CasterCut kind) => kind switch
    {
        CasterCut.Opaque => 0,
        CasterCut.Coverage => Math.Max(_maskDither, 1),
        _ => _maskDither,
    };

    /// <summary><see cref="DitherFor"/> for a content twin. Its stage dithers on its own alpha times the fade and has no
    /// flag to leave the alpha out, so a hard cut-out takes the binary cut instead.</summary>
    internal static int ContentDitherFor(CasterCut kind) => kind == CasterCut.Cutout ? 0 : DitherFor(kind);
}
