// The furrow a body ploughs between its footfalls while wading deep snow, pressed into CX's footprint field.
using System.Numerics;

namespace CX.Plugins.Snow;

internal static unsafe class Wade
{
    /// <summary>Creatures remembered at once, direct-mapped by id: a bucket that changes hands forgets its stride.</summary>
    internal const int Buckets = 64;
    /// <summary>Snow deeper than this is waded, not walked: a body ploughs a furrow between its footfalls.</summary>
    internal const float MinM = 0.04f;
    /// <summary>Two footfalls further apart than this in space or time are not one stride: no furrow joins them.</summary>
    internal const float GapM = 3f, GapSec = 1.5f;
    /// <summary>A furrow's half-width as a multiple of the stamp's widest lobe, and its depth at the deepest wading:
    /// a share of the layer, under the print's own full carve so the prints still read inside it.</summary>
    internal const float Width = 3.5f, DepthMax = 0.8f;
    /// <summary>The layer depth at which the furrow reaches its full depth.</summary>
    internal const float FullM = 0.15f;
    /// <summary>A furrow's width lost to its wander (share), and the wander's scale (per metre).</summary>
    private const float FurrowWander = 0.3f, FurrowWanderPerM = 1.3f;
    /// <summary>Metres a furrow's wall juts in or out, and the jut's scale: clumps of kicked snow.</summary>
    private const float FurrowRagM = 0.07f, FurrowRagPerM = 9f;
    /// <summary>The floor's unevenness as a share of the depth, and its scale.</summary>
    internal const float FurrowLumps = 0.35f;
    private const float FurrowLumpPerM = 4f;
    /// <summary>The share of the half-width the wall slopes over: the rest is trampled floor.</summary>
    private const float FurrowWall = 0.45f;
    /// <summary>Metres the drawn box is padded past a furrow's banks.</summary>
    internal const float BoundsPadM = 0.10f;

    /// <summary>Each recent creature's last footfall: who holds the bucket, where its body stood and when.</summary>
    internal sealed class StrideState
    {
        public readonly uint[] Id = new uint[Buckets];
        public readonly Vector2[] Last = new Vector2[Buckets];
        public readonly float[] At = new float[Buckets];
        public readonly bool[] Has = new bool[Buckets];
    }

    /// <summary>Files creature <paramref name="id"/>'s footfall at <paramref name="body"/>; true with the stride's start
    /// in <paramref name="from"/> when it and the last one make one stride under open sky.</summary>
    internal static bool Step(StrideState s, uint id, Vector2 body, float now, bool open, out Vector2 from)
    {
        int bit = (int)(id % Buckets);
        bool had = s.Id[bit] == id && s.Has[bit];
        from = s.Last[bit];
        bool joins = open && had && now - s.At[bit] < GapSec && Vector2.Distance(from, body) < GapM;
        s.Id[bit] = id;
        s.Last[bit] = body;
        s.At[bit] = now;
        s.Has[bit] = true;
        return joins;
    }

    /// <summary>The furrow's half-width: as wide as the widest lobe times <see cref="Width"/>, or the widest-set foot's
    /// reach, so a four-legged stance digs its full span.</summary>
    internal static float HalfWidth(float wide, float span) => MathF.Max(wide * Width, span);

    /// <summary>The furrow's depth in a layer <paramref name="layer"/> deep, as a share of it; 0 under wading depth.</summary>
    internal static float DepthIn(float layer) => layer < MinM ? 0f : DepthMax * Math.Clamp((layer - MinM) / (FullM - MinM), 0.3f, 1f);

    /// <summary>A furrow from <paramref name="a"/> to <paramref name="b"/>: a channel <paramref name="halfWidth"/> either side
    /// of the path, <paramref name="depth"/> deep at its middle and rounded to nothing at its banks. Each texel of the
    /// field (<paramref name="tpm"/> a metre) is handed to <paramref name="press"/> with its depth.</summary>
    internal static void Furrow(Vector2 a, Vector2 b, float halfWidth, float depth, float tpm, delegate*<int, int, float, void> press)
    {
        Vector2 ab = b - a;
        float len2 = MathF.Max(ab.LengthSquared(), 1e-8f);
        int x0 = (int)MathF.Floor((MathF.Min(a.X, b.X) - halfWidth) * tpm), x1 = (int)MathF.Ceiling((MathF.Max(a.X, b.X) + halfWidth) * tpm);
        int y0 = (int)MathF.Floor((MathF.Min(a.Y, b.Y) - halfWidth) * tpm), y1 = (int)MathF.Ceiling((MathF.Max(a.Y, b.Y) + halfWidth) * tpm);
        for (int gy = y0; gy <= y1; gy++)
        for (int gx = x0; gx <= x1; gx++)
        {
            Vector2 p = new((gx + 0.5f) / tpm, (gy + 0.5f) / tpm);
            float s = Math.Clamp(Vector2.Dot(p - a, ab) / len2, 0f, 1f);
            // world-anchored noise, so strides join: the width wanders, the walls are ragged, the floor is lumpy
            float wide = halfWidth * (1f - FurrowWander * Lumps(p * FurrowWanderPerM));
            float across = (Vector2.Distance(p, a + ab * s) + FurrowRagM * (Lumps(p * FurrowRagPerM) - 0.5f)) / wide;
            float wall = Math.Clamp((1f - across) / FurrowWall, 0f, 1f);
            float floor = 1f - FurrowLumps * Lumps(p * FurrowLumpPerM + new Vector2(17.3f, 5.1f));
            float d = depth * floor * wall * wall * (3f - 2f * wall);
            if (d > 0.01f) press(gx, gy, d);
        }
    }

    /// <summary>Smooth value noise at <paramref name="p"/>, 0..1, on the integer lattice.</summary>
    internal static float Lumps(Vector2 p)
    {
        int x = (int)MathF.Floor(p.X), y = (int)MathF.Floor(p.Y);
        float fx = p.X - x, fy = p.Y - y;
        fx = fx * fx * (3f - 2f * fx); fy = fy * fy * (3f - 2f * fy);
        float a = Corner(x, y), b = Corner(x + 1, y), c = Corner(x, y + 1), d = Corner(x + 1, y + 1);
        return a + (b - a) * fx + (c - a) * fy + (a - b - c + d) * fx * fy;
    }

    private static float Corner(int x, int y) => (Hash((uint)x * 0x8da6b343u ^ (uint)y * 0xd8163841u) >> 8) * (1f / 16777216f);

    /// <summary>The integer hash CX's grass scatters with, so the furrow's noise is what it was inside CX.</summary>
    private static uint Hash(uint x)
    {
        x ^= x >> 16; x *= 0x7feb352d; x ^= x >> 15; x *= 0x846ca68b; x ^= x >> 16;
        return x;
    }
}
