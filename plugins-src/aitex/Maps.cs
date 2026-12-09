// The derived maps: a normal map from the AI model, and the height and roughness maps worked out from it.
using static CX.Plugins.Aitex.Pixels;

namespace CX.Plugins.Aitex;

/// <summary>
/// A normal map derived from a diffuse that has none, through DeepBump (<see cref="Ai.RunNormals"/>), read in feathered
/// half-overlapping tiles so no seam is left at a tile edge; then the height field it describes (a Poisson solve) and a
/// roughness map from its bumpiness and the colour.
/// </summary>
internal static class Maps
{
    /// <summary>The model's fixed tile, read at half-tile steps and feathered.</summary>
    private const int NormalTile = 256, NormalStep = NormalTile / 2;
    /// <summary>Gauss-Seidel sweeps of the height solve: at the coarse level, then at full size from its upsample.</summary>
    private const int HeightCoarseSweeps = 300, HeightFineSweeps = 40, HeightCoarseSide = 128;
    /// <summary>The roughness map's terms: a base, how far bumps and darkness push it, and its range.</summary>
    private const float RoughBase = 0.32f, RoughBump = 4f, RoughDark = 0.25f, RoughLo = 0.28f, RoughHi = 0.9f;

    /// <summary>RGBA8 <paramref name="src"/>'s normal map, RGBA8 with x, y, z in RGB and green pointing down the image as
    /// the shader's frame reads it; null when the model is off or a tile failed.</summary>
    internal static byte[]? Normals(byte[] src, int w, int h, bool wrap)
    {
        const int t = NormalTile;
        float[] input = new float[t * t], output = new float[3 * t * t];
        float[] sum = new float[w * h * 4];
        for (int ty = -NormalStep; ty < h; ty += NormalStep)
            for (int tx = -NormalStep; tx < w; tx += NormalStep)
            {
                // the model reads brightness as height
                for (int y = 0; y < t; y++)
                {
                    int sy = Edge(ty + y, h, wrap);
                    for (int x = 0; x < t; x++)
                    {
                        int o = At(Edge(tx + x, w, wrap), sy, w, 0);
                        input[Ai.Plane(0, x, y, t)] = (src[o] + src[o + 1] + src[o + 2]) / (3f * 255f);
                    }
                }
                if (!Ai.RunNormals(input, t, output)) return null;
                for (int y = 0; y < t; y++)
                {
                    int oy = ty + y;
                    if (!wrap && (oy < 0 || oy >= h)) continue;
                    oy = Edge(oy, h, true);
                    float wy = Feather(y);
                    for (int x = 0; x < t; x++)
                    {
                        int ox = tx + x;
                        if (!wrap && (ox < 0 || ox >= w)) continue;
                        ox = Edge(ox, w, true);
                        float k = wy * Feather(x);
                        for (int c = 0; c < 3; c++) sum[At(ox, oy, w, c)] += k * (output[Ai.Plane(c, x, y, t)] * 2f - 1f);
                    }
                }
            }
        return Encode(sum);
    }

    /// <summary>Summed tile normals as RGBA8: OpenGL green flipped, each normalised.</summary>
    internal static byte[] Encode(float[] sum)
    {
        byte[] dst = new byte[sum.Length];
        for (int p = 0; p < sum.Length; p += 4)
        {
            float nx = sum[p], ny = -sum[p + 1], nz = MathF.Max(sum[p + 2], 1e-3f);
            float len = MathF.Sqrt(nx * nx + ny * ny + nz * nz);
            dst[p] = NormalByte(nx / len); dst[p + 1] = NormalByte(ny / len); dst[p + 2] = NormalByte(nz / len);
            dst[p + 3] = 255;
        }
        return dst;
    }

    /// <summary>A tent across the tile, so overlapping tiles cross-fade; the sum is normalised, so its scale does not matter.</summary>
    private static float Feather(int i) => MathF.Max(1f - MathF.Abs((i + 0.5f) / NormalStep - 1f), 1e-3f);

    private static byte NormalByte(float v) => (byte)Math.Clamp(v * 127.5f + 128f, 0f, 255f);

    /// <summary>The height field RGBA8 normal map <paramref name="nrm"/> describes, white at its top: the slopes integrated by
    /// a Poisson solve, coarse first and then refined at full size, wrapping where the texture tiles.</summary>
    internal static byte[] Height(byte[] nrm, int w, int h, bool wrap)
    {
        byte[] coarse = nrm;
        int cw = w, ch = h;
        while (Math.Max(cw, ch) > HeightCoarseSide) coarse = Halve(coarse, cw, ch, out cw, out ch);
        float[] hc = new float[cw * ch];
        Solve(hc, Divergence(coarse, cw, ch, wrap), cw, ch, wrap, HeightCoarseSweeps);
        // the coarse answer up to full size as the start, in texel units of the finer grid
        float[] hf = new float[w * h];
        float k = (float)w / cw;
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
                hf[Ix(x, y, w)] = hc[Ix(Math.Min(x * cw / w, cw - 1), Math.Min(y * ch / h, ch - 1), cw)] * k;
        Solve(hf, Divergence(nrm, w, h, wrap), w, h, wrap, HeightFineSweeps);
        // to 0..1 over the 1st..99th percentile, so one deep pit does not flatten the rest
        float[] sorted = (float[])hf.Clone();
        Array.Sort(sorted);
        float lo = sorted[sorted.Length / 100], hi = sorted[sorted.Length - 1 - sorted.Length / 100];
        float span = MathF.Max(hi - lo, 1e-4f);
        byte[] dst = new byte[w * h * 4];
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
            {
                byte v = (byte)Math.Clamp((hf[Ix(x, y, w)] - lo) / span * 255f + 0.5f, 0f, 255f);
                dst[At(x, y, w, 0)] = v; dst[At(x, y, w, 1)] = v; dst[At(x, y, w, 2)] = v; dst[At(x, y, w, 3)] = 255;
            }
        return dst;
    }

    /// <summary>A roughness map from the derived normals and the colour: bumpy, creviced texels matte, smooth and bright ones
    /// glossier -- worn stone and plaster against polished flags and fittings -- between <see cref="RoughLo"/> and <see cref="RoughHi"/>.</summary>
    internal static byte[] Rough(byte[] nrm, byte[] alb, int w, int h, bool wrap)
    {
        byte[] dst = new byte[w * h * 4];
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
            {
                float bump = 0f;
                for (int dy = -1; dy <= 1; dy++)
                    for (int dx = -1; dx <= 1; dx++)
                        bump += 1f - (nrm[At(Edge(x + dx, w, wrap), Edge(y + dy, h, wrap), w, 2)] / 127.5f - 1f);
                bump /= 9f;
                int o = At(x, y, w, 0);
                float lum = (0.2126f * alb[o] + 0.7152f * alb[o + 1] + 0.0722f * alb[o + 2]) / 255f;
                float r = Math.Clamp(RoughBase + RoughBump * bump + RoughDark * (1f - lum), RoughLo, RoughHi);
                byte v = (byte)(r * 255f + 0.5f);
                dst[o] = v; dst[o + 1] = v; dst[o + 2] = v; dst[o + 3] = 255;
            }
        return dst;
    }

    /// <summary>The divergence of the height gradient a normal map encodes: dh/du = -nx/nz, dh/dv = -ny/nz (green points down
    /// the image, as the shader's frame reads it).</summary>
    private static float[] Divergence(byte[] nrm, int w, int h, bool wrap)
    {
        float[] gx = new float[w * h], gy = new float[w * h], div = new float[w * h];
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
            {
                float nx = nrm[At(x, y, w, 0)] / 127.5f - 1f, ny = nrm[At(x, y, w, 1)] / 127.5f - 1f;
                float nz = MathF.Max(nrm[At(x, y, w, 2)] / 127.5f - 1f, 0.2f);
                gx[Ix(x, y, w)] = -nx / nz; gy[Ix(x, y, w)] = -ny / nz;
            }
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
                div[Ix(x, y, w)] = gx[Ix(x, y, w)] - gx[Ix(Edge(x - 1, w, wrap), y, w)] + gy[Ix(x, y, w)] - gy[Ix(x, Edge(y - 1, h, wrap), w)];
        return div;
    }

    /// <summary><paramref name="sweeps"/> Gauss-Seidel passes of the Poisson equation (the Laplacian of h is <paramref name="div"/>).</summary>
    private static void Solve(float[] hgt, float[] div, int w, int h, bool wrap, int sweeps)
    {
        for (int it = 0; it < sweeps; it++)
            for (int y = 0; y < h; y++)
            {
                int yu = Edge(y - 1, h, wrap), yd = Edge(y + 1, h, wrap);
                for (int x = 0; x < w; x++)
                {
                    float sum = hgt[Ix(Edge(x - 1, w, wrap), y, w)] + hgt[Ix(Edge(x + 1, w, wrap), y, w)]
                              + hgt[Ix(x, yu, w)] + hgt[Ix(x, yd, w)];
                    hgt[Ix(x, y, w)] = (sum - div[Ix(x, y, w)]) * 0.25f;
                }
            }
    }
}
