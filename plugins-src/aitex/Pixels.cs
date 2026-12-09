// The classic upscale: RGBA8 and PLT pairs at twice their size, the shared fallback under the AI one.
using System.Runtime.InteropServices;

namespace CX.Plugins.Aitex;

/// <summary>
/// A small texture rebuilt at twice its size: Lanczos-2 with each output clamped to its four nearest source texels (no
/// ringing), wrapping unless the texture clamps so a tiling texture stays seamless, and a light contrast-adaptive sharpen.
/// PLT pairs are rebuilt layer by layer: the layer is an index into the palette rows and never blends.
/// </summary>
internal static class Pixels
{
    /// <summary>How far the sharpen pushes a texel from its four neighbours' mean, at most.</summary>
    internal const float Sharpen = 0.35f;
    /// <summary>Alpha at or above this stays in after the rebuild of a hard cutout.</summary>
    internal const int AlphaIn = 128;

    /// <summary>One PLT texel as CX hands it: intensity, then the palette layer.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Texel { public byte Intensity, Layer; }

    /// <summary>RGBA8 <paramref name="src"/> at twice its size: Lanczos-2, each output clamped to the range of the four
    /// source texels nearest it, then sharpened; <paramref name="hard"/> keeps a cutout's alpha binary.</summary>
    internal static byte[] Upscale2x(byte[] src, int w, int h, bool wrap, bool hard)
    {
        int w2 = w * 2, h2 = h * 2;
        // the two output phases sit a quarter texel either side of a source centre: four taps each, their source
        // columns and rows worked out once (the wrap's modulo stays out of the inner loops)
        Span<float> we = stackalloc float[4], wo = stackalloc float[4];
        Taps(0.75f, we);   // an even output's frac past its left tap
        Taps(0.25f, wo);
        int[][] tx = TapIndex(w2, w, wrap), ty = TapIndex(h2, h, wrap);
        int[] nx = NearIndex(w2, w, wrap), ny = NearIndex(h2, h, wrap);
        float[] mid = new float[w2 * h * 4];
        for (int y = 0; y < h; y++)
        {
            int row = y * w;
            for (int x = 0; x < w2; x++)
            {
                bool even = (x & 1) == 0;
                float k0 = even ? we[0] : wo[0], k1 = even ? we[1] : wo[1], k2 = even ? we[2] : wo[2], k3 = even ? we[3] : wo[3];
                int t0 = At(tx[0][x], row, 1, 0), t1 = At(tx[1][x], row, 1, 0);
                int t2 = At(tx[2][x], row, 1, 0), t3 = At(tx[3][x], row, 1, 0);
                int o = At(x, y, w2, 0);
                for (int c = 0; c < 4; c++)
                    mid[o + c] = k0 * src[t0 + c] + k1 * src[t1 + c] + k2 * src[t2 + c] + k3 * src[t3 + c];
            }
        }
        float[] up = new float[w2 * h2 * 4];
        for (int y = 0; y < h2; y++)
        {
            bool even = (y & 1) == 0;
            float k0 = even ? we[0] : wo[0], k1 = even ? we[1] : wo[1], k2 = even ? we[2] : wo[2], k3 = even ? we[3] : wo[3];
            int r0 = At(0, ty[0][y], w2, 0), r1 = At(0, ty[1][y], w2, 0);
            int r2 = At(0, ty[2][y], w2, 0), r3 = At(0, ty[3][y], w2, 0);
            int sy = y >> 1, syn = ny[y];
            for (int x = 0; x < w2; x++)
            {
                int sx = x >> 1, sxn = nx[x];
                int q = At(x, 0, 0, 0), o = At(x, y, w2, 0);
                int a0 = At(sx, sy, w, 0), b0 = At(sxn, sy, w, 0), d0 = At(sx, syn, w, 0), e0 = At(sxn, syn, w, 0);
                for (int c = 0; c < 4; c++)
                {
                    float s = k0 * mid[r0 + q + c] + k1 * mid[r1 + q + c] + k2 * mid[r2 + q + c] + k3 * mid[r3 + q + c];
                    // the anti-ringing clamp: never past the four source texels this output lies between
                    byte a = src[a0 + c], b = src[b0 + c], d = src[d0 + c], e = src[e0 + c];
                    float lo = Math.Min(Math.Min(a, b), Math.Min(d, e)), hi = Math.Max(Math.Max(a, b), Math.Max(d, e));
                    up[o + c] = Math.Clamp(s, lo, hi);
                }
            }
        }
        byte[] dst = new byte[w2 * h2 * 4];
        int[] xl = new int[w2], xr = new int[w2];
        for (int x = 0; x < w2; x++) { xl[x] = Edge(x - 1, w2, wrap); xr[x] = Edge(x + 1, w2, wrap); }
        for (int y = 0; y < h2; y++)
        {
            int yu = Edge(y - 1, h2, wrap), yd = Edge(y + 1, h2, wrap);
            for (int x = 0; x < w2; x++)
            {
                int o = At(x, y, w2, 0);
                int l = At(xl[x], y, w2, 0), r = At(xr[x], y, w2, 0);
                int u = At(x, yu, w2, 0), dn = At(x, yd, w2, 0);
                for (int c = 0; c < 3; c++)
                {
                    float v = up[o + c], m = 0.25f * (up[l + c] + up[r + c] + up[u + c] + up[dn + c]);
                    // contrast-adaptive: a texel already far from its neighbours is pushed less
                    float ks = Sharpen * (1f - Math.Min(Math.Abs(v - m) / 64f, 1f));
                    dst[o + c] = (byte)Math.Clamp(v + (v - m) * ks + 0.5f, 0f, 255f);
                }
                float al = up[o + 3];
                dst[o + 3] = hard ? (al >= AlphaIn ? (byte)255 : (byte)0) : (byte)Math.Clamp(al + 0.5f, 0f, 255f);
            }
        }
        return dst;
    }

    /// <summary>Per tap, for each of <paramref name="n2"/> outputs, the source index (of <paramref name="n"/>) it reads.</summary>
    private static int[][] TapIndex(int n2, int n, bool wrap)
    {
        int[][] t = [new int[n2], new int[n2], new int[n2], new int[n2]];
        for (int i = 0; i < n2; i++)
        {
            int i0 = (i >> 1) - ((i & 1) == 0 ? 1 : 0);
            for (int k = 0; k < 4; k++) t[k][i] = Edge(i0 - 1 + k, n, wrap);
        }
        return t;
    }

    /// <summary>For each output, the source neighbour on its side of the nearest texel: the clamp's second column or row.</summary>
    private static int[] NearIndex(int n2, int n, bool wrap)
    {
        int[] t = new int[n2];
        for (int i = 0; i < n2; i++) t[i] = Edge((i >> 1) + ((i & 1) == 0 ? -1 : 1), n, wrap);
        return t;
    }

    /// <summary>Lanczos-2 weights for the four taps around a sample <paramref name="frac"/> past the second, normalised.</summary>
    private static void Taps(float frac, Span<float> k)
    {
        float sum = 0f;
        for (int t = 0; t < 4; t++) { k[t] = Lanczos2(t - 1 - frac); sum += k[t]; }
        for (int t = 0; t < 4; t++) k[t] /= sum;
    }

    private static float Lanczos2(float x)
    {
        if (x == 0f) return 1f;
        if (MathF.Abs(x) >= 2f) return 0f;
        float px = MathF.PI * x;
        return 2f * MathF.Sin(px) * MathF.Sin(px / 2f) / (px * px);
    }

    /// <summary>Channel <paramref name="c"/> of texel (<paramref name="x"/>, <paramref name="y"/>) in a <paramref name="w"/>
    /// wide RGBA8 or RGBA float image.</summary>
    internal static int At(int x, int y, int w, int c) => (y * w + x) * 4 + c;

    internal static int Edge(int i, int n, bool wrap) => wrap ? ((i % n) + n) % n : Math.Clamp(i, 0, n - 1);

    /// <summary>Texel (<paramref name="x"/>, <paramref name="y"/>)'s index in a <paramref name="w"/> wide image.</summary>
    internal static int Ix(int x, int y, int w) => y * w + x;

    /// <summary>One box-filtered level below RGBA8 <paramref name="src"/>.</summary>
    internal static byte[] Halve(byte[] src, int w, int h, out int w2, out int h2)
    {
        w2 = Math.Max(w / 2, 1); h2 = Math.Max(h / 2, 1);
        byte[] d = new byte[w2 * h2 * 4];
        for (int y = 0; y < h2; y++)
            for (int x = 0; x < w2; x++)
                for (int c = 0; c < 4; c++)
                {
                    int x0 = Math.Min(x * 2, w - 1), x1 = Math.Min(x * 2 + 1, w - 1);
                    int y0 = Math.Min(y * 2, h - 1), y1 = Math.Min(y * 2 + 1, h - 1);
                    d[At(x, y, w2, c)] = (byte)((src[At(x0, y0, w, c)] + src[At(x1, y0, w, c)]
                                                     + src[At(x0, y1, w, c)] + src[At(x1, y1, w, c)] + 2) >> 2);
                }
        return d;
    }

    /// <summary>PLT pairs at twice their size. Each output takes its nearest source texel's layer, and its intensity is
    /// Lanczos-2 over the taps of that layer alone, clamped to that layer's nearest four source intensities.</summary>
    internal static byte[] PltUp2x(byte[] src, int w, int h, bool wrap)
    {
        Span<Texel> s = MemoryMarshal.Cast<byte, Texel>(src.AsSpan());
        int w2 = w * 2, h2 = h * 2;
        byte[] dst = new byte[w2 * h2 * 2];
        Span<Texel> d = MemoryMarshal.Cast<byte, Texel>(dst.AsSpan());
        Span<float> we = stackalloc float[4], wo = stackalloc float[4];
        Taps(0.75f, we);
        Taps(0.25f, wo);
        int[][] tx = TapIndex(w2, w, wrap), ty = TapIndex(h2, h, wrap);
        int[] nx = NearIndex(w2, w, wrap), ny = NearIndex(h2, h, wrap);
        Span<int> near = stackalloc int[4];
        for (int y = 0; y < h2; y++)
        {
            Span<float> ky = (y & 1) == 0 ? we : wo;
            int sy = y >> 1;
            for (int x = 0; x < w2; x++)
            {
                Span<float> kx = (x & 1) == 0 ? we : wo;
                int sx = x >> 1;
                byte layer = s[Ix(sx, sy, w)].Layer;
                float sum = 0f, wsum = 0f;
                for (int a = 0; a < 4; a++)
                    for (int b = 0; b < 4; b++)
                    {
                        Texel t = s[Ix(tx[b][x], ty[a][y], w)];
                        if (t.Layer != layer) continue;
                        float k = ky[a] * kx[b];
                        sum += k * t.Intensity; wsum += k;
                    }
                float lo = 255f, hi = 0f;
                near[0] = Ix(sx, sy, w); near[1] = Ix(nx[x], sy, w); near[2] = Ix(sx, ny[y], w); near[3] = Ix(nx[x], ny[y], w);
                foreach (int n in near)
                    if (s[n].Layer == layer) { lo = Math.Min(lo, s[n].Intensity); hi = Math.Max(hi, s[n].Intensity); }
                float v = wsum > 1e-4f ? Math.Clamp(sum / wsum, lo, hi) : s[Ix(sx, sy, w)].Intensity;
                d[Ix(x, y, w2)] = new Texel { Intensity = (byte)(v + 0.5f), Layer = layer };
            }
        }
        return dst;
    }

    /// <summary>The AI's grey output at <paramref name="factor"/> as PLT pairs: each texel takes its source texel's layer,
    /// and the AI's intensity only where all nine source neighbours share that layer; at a layer's edge, the classic one.</summary>
    internal static byte[] PltFromAi(byte[] src, int w, int h, bool wrap, byte[] ai, byte[] classic, int factor)
    {
        Span<Texel> s = MemoryMarshal.Cast<byte, Texel>(src.AsSpan());
        Span<Texel> c = MemoryMarshal.Cast<byte, Texel>(classic.AsSpan());
        int wf = w * factor, hf = h * factor;
        byte[] dst = new byte[wf * hf * 2];
        Span<Texel> d = MemoryMarshal.Cast<byte, Texel>(dst.AsSpan());
        for (int y = 0; y < hf; y++)
            for (int x = 0; x < wf; x++)
            {
                int sx = x / factor, sy = y / factor;
                byte layer = s[Ix(sx, sy, w)].Layer;
                bool inside = true;
                for (int dy = -1; dy <= 1 && inside; dy++)
                    for (int dx = -1; dx <= 1 && inside; dx++)
                        inside = s[Ix(Edge(sx + dx, w, wrap), Edge(sy + dy, h, wrap), w)].Layer == layer;
                byte inten = inside ? ai[At(x, y, wf, 0)] : c[Ix(x, y, wf)].Intensity;
                d[Ix(x, y, wf)] = new Texel { Intensity = inten, Layer = layer };
            }
        return dst;
    }

    /// <summary>PLT pairs as an opaque RGBA8 grey image of their intensity: what the AI model reads.</summary>
    internal static byte[] PltGrey(byte[] pairs, int w, int h)
    {
        Span<Texel> s = MemoryMarshal.Cast<byte, Texel>(pairs.AsSpan());
        byte[] rgba = new byte[w * h * 4];
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
            {
                byte v = s[Ix(x, y, w)].Intensity;
                int o = At(x, y, w, 0);
                rgba[o] = v; rgba[o + 1] = v; rgba[o + 2] = v; rgba[o + 3] = 255;
            }
        return rgba;
    }
}
