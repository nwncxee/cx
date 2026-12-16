using System;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The air's noise: a tiling 3D Rg8 field, made once at start — channel R holds 4-octave periodic fBM blended
/// with billowing ridge detail for misty wisps, and channel G holds a decorrelated 3D domain-warp field.</summary>
internal static class AirNoise
{
    /// <summary>The texels along each side of the field; it tiles in all three.</summary>
    internal const int Side = 32;

    /// <summary>Channel R (primary noise), one byte per texel, x fastest then y then z, 0..255.</summary>
    internal static readonly byte[] Bytes;

    /// <summary>Channel G (decorrelated multi-octave domain-warp &amp; wisp ridge field), one byte per texel, 0..255.</summary>
    internal static readonly byte[] WarpBytes;

    /// <summary>Interleaved Rg8 upload bytes ([R, G] pairs) for the 32x32x32 3D texture.</summary>
    internal static readonly byte[] RgBytes;

    static AirNoise()
    {
        const int vol = Side * Side * Side;
        Bytes = new byte[vol];
        WarpBytes = new byte[vol];
        RgBytes = new byte[vol * 2];
        RustHost.P19TailsAirNoiseBuildAll(Bytes, WarpBytes, RgBytes);
    }

    /// <summary>The primary channel at (u, v, w), read as the device's linear filter with repeat reads it: 0..1.</summary>
    internal static float Sample(float u, float v, float w) => SampleField(Bytes, u, v, w);

    /// <summary>The warp channel at (u, v, w), read as the device's linear filter with repeat reads it: 0..1.</summary>
    internal static float SampleWarp(float u, float v, float w) => SampleField(WarpBytes, u, v, w);

    private static float SampleField(byte[] field, float u, float v, float w)
        => RustHost.P19TailsAirNoiseSample(field, u, v, w);
}
