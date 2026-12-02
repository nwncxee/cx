using System;

namespace CX.Alloy;

/// <summary>The air's noise: a tiling 3D field of smooth value noise, made once at start, that the dust stage samples
/// to break the mist into patches and its edges into a ragged line. Its own trilinear read stands in for the device's.</summary>
internal static class AirNoise
{
    /// <summary>The texels along each side of the field; it tiles in all three.</summary>
    internal const int Side = 32;

    /// <summary>The lattice cells along a side of each octave and each octave's weight: every period divides
    /// <see cref="Side"/>, so the sum tiles.</summary>
    private static readonly (int Cells, float Weight)[] Octaves = [(4, 0.55f), (8, 0.3f), (16, 0.15f)];

    /// <summary>The field, one byte a texel, x fastest then y then z, stretched over 0..255.</summary>
    internal static readonly byte[] Bytes = Make();

    private static byte[] Make()
    {
        var sum = new float[Side * Side * Side];
        foreach ((int cells, float weight) in Octaves)
            for (int z = 0; z < Side; z++)
                for (int y = 0; y < Side; y++)
                    for (int x = 0; x < Side; x++)
                    {
                        int at = (z * Side + y) * Side + x;
                        sum[at] += weight * Smooth(cells, x, y, z);
                    }
        float lo = float.MaxValue, hi = float.MinValue;
        foreach (float v in sum) (lo, hi) = (MathF.Min(lo, v), MathF.Max(hi, v));
        var bytes = new byte[sum.Length];
        for (int i = 0; i < sum.Length; i++) bytes[i] = (byte)MathF.Round((sum[i] - lo) / (hi - lo) * 255f);
        return bytes;
    }

    /// <summary>One octave of <paramref name="cells"/> lattice cells a side at texel (x, y, z): its corners' values
    /// blended along each axis by smoothstep.</summary>
    private static float Smooth(int cells, int x, int y, int z)
    {
        float per = (float)Side / cells, fx = x / per, fy = y / per, fz = z / per;
        int ix = (int)fx, iy = (int)fy, iz = (int)fz;
        float u = Ease(fx - ix), v = Ease(fy - iy), w = Ease(fz - iz);
        float Corner(int i, int j, int k) => Lattice(cells, (ix + i) % cells, (iy + j) % cells, (iz + k) % cells);
        float x00 = Lerp(Corner(0, 0, 0), Corner(1, 0, 0), u), x10 = Lerp(Corner(0, 1, 0), Corner(1, 1, 0), u);
        float x01 = Lerp(Corner(0, 0, 1), Corner(1, 0, 1), u), x11 = Lerp(Corner(0, 1, 1), Corner(1, 1, 1), u);
        return Lerp(Lerp(x00, x10, v), Lerp(x01, x11, v), w);
    }

    private static float Ease(float t) => t * t * (3f - 2f * t);

    private static float Lerp(float a, float b, float t) => a + (b - a) * t;

    /// <summary>The value 0..1 at lattice point (i, j, k) of an octave of <paramref name="cells"/>: an integer hash.</summary>
    private static float Lattice(int cells, int i, int j, int k)
    {
        uint h = (uint)(i * 73856093) ^ (uint)(j * 19349663) ^ (uint)(k * 83492791) ^ (uint)(cells * 2654435761u);
        h ^= h >> 16; h *= 0x7feb352d; h ^= h >> 15; h *= 0x846ca68b; h ^= h >> 16;
        return (h & 0xffffff) / (float)0xffffff;
    }

    /// <summary>The field at (u, v, w), one a tile, read as the device's linear filter with repeat reads it: 0..1.</summary>
    internal static float Sample(float u, float v, float w)
    {
        (int x0, int x1, float fx) = Axis(u);
        (int y0, int y1, float fy) = Axis(v);
        (int z0, int z1, float fz) = Axis(w);
        static float At(int x, int y, int z)
        {
            int at = (z * Side + y) * Side + x;
            return Bytes[at] / 255f;
        }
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
