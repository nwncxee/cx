using System;
using System.Runtime.InteropServices;

namespace CX.Alloy;

/// <summary>The air's noise: a tiling 3D Rg8 field, made once at start — channel R holds 4-octave periodic fBM blended
/// with billowing ridge detail for misty wisps, and channel G holds a decorrelated 3D domain-warp field.</summary>
internal static class AirNoise
{
    [StructLayout(LayoutKind.Sequential)]
    private readonly record struct Texel(byte R, byte G);
    /// <summary>The texels along each side of the field; it tiles in all three.</summary>
    internal const int Side = 32;

    /// <summary>Three octaves on R matching the air oracle, and four octaves with wispy ridge crests on G.</summary>
    private static readonly (int Cells, float Weight)[] Octaves = [(4, 0.55f), (8, 0.3f), (16, 0.15f)];
    private static readonly (int Cells, float Weight)[] WarpOctaves = [(4, 0.48f), (8, 0.28f), (16, 0.16f), (32, 0.08f)];

    /// <summary>Channel R (primary noise), one byte per texel, x fastest then y then z, 0..255.</summary>
    internal static readonly byte[] Bytes = MakePrimary();

    /// <summary>Channel G (decorrelated multi-octave domain-warp &amp; wisp ridge field), one byte per texel, 0..255.</summary>
    internal static readonly byte[] WarpBytes = MakeWarp();

    /// <summary>Interleaved Rg8 upload bytes ([R, G] pairs) for the 32x32x32 3D texture.</summary>
    internal static readonly byte[] RgBytes = Interleave(Bytes, WarpBytes);

    private static byte[] MakePrimary()
    {
        var sum = new float[Side * Side * Side];
        foreach ((int cells, float weight) in Octaves)
            Accumulate(sum, cells, weight, 0u);
        return Normalize(sum);
    }

    private static byte[] MakeWarp()
    {
        var sum = new float[Side * Side * Side];
        foreach ((int cells, float weight) in WarpOctaves)
            Accumulate(sum, cells, weight, 0x9E3779B9u);
        // Blend smooth fBM with soft ridge crests so GPU mist breaks into organic billowing wisps.
        for (int i = 0; i < sum.Length; i++)
        {
            float v = sum[i];
            float ridge = 1f - MathF.Abs(2f * v - 1f);
            sum[i] = v * 0.72f + ridge * 0.28f;
        }
        return Normalize(sum);
    }

    private static int Idx(int x, int y, int z) => (z * Side + y) * Side + x;

    private static void Accumulate(float[] sum, int cells, float weight, uint seedSalt)
    {
        for (int z = 0; z < Side; z++)
            for (int y = 0; y < Side; y++)
                for (int x = 0; x < Side; x++)
                    sum[Idx(x, y, z)] += weight * Smooth(cells, x, y, z, seedSalt);
    }

    private static byte[] Normalize(float[] sum)
    {
        float lo = float.MaxValue, hi = float.MinValue;
        foreach (float v in sum) (lo, hi) = (MathF.Min(lo, v), MathF.Max(hi, v));
        float span = MathF.Max(hi - lo, 1e-6f);
        var bytes = new byte[sum.Length];
        for (int i = 0; i < sum.Length; i++) bytes[i] = (byte)MathF.Round((sum[i] - lo) / span * 255f);
        return bytes;
    }

    private static byte[] Interleave(byte[] r, byte[] g)
    {
        var rg = new byte[r.Length * 2];
        Span<Texel> texels = MemoryMarshal.Cast<byte, Texel>(rg.AsSpan());
        for (int i = 0; i < r.Length; i++) texels[i] = new Texel(r[i], g[i]);
        return rg;
    }

    /// <summary>One octave of <paramref name="cells"/> lattice cells a side at texel (x, y, z): corners blended by smoothstep.</summary>
    private static float Smooth(int cells, int x, int y, int z, uint seedSalt)
    {
        float per = (float)Side / cells, fx = x / per, fy = y / per, fz = z / per;
        int ix = (int)fx, iy = (int)fy, iz = (int)fz;
        float u = Ease(fx - ix), v = Ease(fy - iy), w = Ease(fz - iz);
        float Corner(int i, int j, int k) => Lattice(cells, (ix + i) % cells, (iy + j) % cells, (iz + k) % cells, seedSalt);
        float x00 = Lerp(Corner(0, 0, 0), Corner(1, 0, 0), u), x10 = Lerp(Corner(0, 1, 0), Corner(1, 1, 0), u);
        float x01 = Lerp(Corner(0, 0, 1), Corner(1, 0, 1), u), x11 = Lerp(Corner(0, 1, 1), Corner(1, 1, 1), u);
        return Lerp(Lerp(x00, x10, v), Lerp(x01, x11, v), w);
    }

    private static float Ease(float t) => t * t * (3f - 2f * t);

    private static float Lerp(float a, float b, float t) => a + (b - a) * t;

    /// <summary>The value 0..1 at lattice point (i, j, k) of an octave of <paramref name="cells"/>: an integer hash.</summary>
    private static float Lattice(int cells, int i, int j, int k, uint seedSalt)
    {
        uint h = (uint)(i * 73856093) ^ (uint)(j * 19349663) ^ (uint)(k * 83492791) ^ (uint)(cells * 2654435761u) ^ seedSalt;
        h ^= h >> 16; h *= 0x7feb352d; h ^= h >> 15; h *= 0x846ca68b; h ^= h >> 16;
        return (h & 0xffffff) / (float)0xffffff;
    }

    /// <summary>The primary channel at (u, v, w), read as the device's linear filter with repeat reads it: 0..1.</summary>
    internal static float Sample(float u, float v, float w) => SampleField(Bytes, u, v, w);

    /// <summary>The warp channel at (u, v, w), read as the device's linear filter with repeat reads it: 0..1.</summary>
    internal static float SampleWarp(float u, float v, float w) => SampleField(WarpBytes, u, v, w);

    private static float SampleField(byte[] field, float u, float v, float w)
    {
        (int x0, int x1, float fx) = Axis(u);
        (int y0, int y1, float fy) = Axis(v);
        (int z0, int z1, float fz) = Axis(w);
        float At(int x, int y, int z) => field[Idx(x, y, z)] / 255f;
        float a = Lerp(Lerp(At(x0, y0, z0), At(x1, y0, z0), fx), Lerp(At(x0, y1, z0), At(x1, y1, z0), fx), fy);
        float b = Lerp(Lerp(At(x0, y0, z1), At(x1, y0, z1), fx), Lerp(At(x0, y1, z1), At(x1, y1, z1), fx), fy);
        return Lerp(a, b, fz);
    }

    /// <summary>The two texels a coordinate falls between along one axis, wrapped, and how far from the first.</summary>
    private static (int A, int B, float F) Axis(float t)
    {
        float s = t * Side - 0.5f, f = MathF.Floor(s);
        int a = (int)f % Side;
        if (a < 0) a += Side;
        return (a, (a + 1) % Side, s - f);
    }
}
