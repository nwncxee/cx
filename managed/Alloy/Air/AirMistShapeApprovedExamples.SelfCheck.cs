using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;
using static CX.Alloy.AirDustMarch;
using static CX.Alloy.AirFixture;
using static CX.Alloy.MistFixture;

namespace CX.Alloy;

/// <summary>The shape the air lies in over the ground, through the dust stage's march over the field the air uploads:
/// it hugs a slope, lies in drifting patches with an uneven top, and lies on water rather than its bed. Oracle: the
/// ground the fixture lays, and the wind's own speed.</summary>
internal static class AirMistShapeApprovedExamples
{
    /// <summary>The rise of a 60-degree slope per metre across it.</summary>
    private static readonly float Rise = MathF.Sqrt(3f);

    /// <summary>The most the dust's base may stand off the slope, and the most the dust over a metre may stray from
    /// the column's own, as a share.</summary>
    private const float Hug = 0.05f, Even = 0.2f;

    /// <summary>The step the air's column is summed and scanned in, metres.</summary>
    private const float Dz = 0.01f;

    /// <summary>The seconds the wind blows, and the farthest a pattern is looked for along it, metres.</summary>
    private const float Blow = 5f, Search = 10f;

    /// <summary>The line across the water the patches are read along, its step, and the least a still pattern's
    /// variance may be before it counts as no pattern.</summary>
    private const float Span = 30f, Along = 0.25f, NoPattern = 1e-8f;

    /// <summary>The water's surface and its bed below it.</summary>
    private const float Surface = 0f, Bed = -1.5f;

    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AirMistShapeApprovedExamples.SelfCheck");
        using var switches = AirFixture.Switches.Force();
        DriftsDownwind(check);
        LiesInPatches(check);
        HugsTheSlope(check);
        LiesOnTheWater(check);
        log.Info(check.Ok ? "AirMistShapeApprovedExamples.SelfCheck: passed" : "AirMistShapeApprovedExamples.SelfCheck: FAILED");
        return check.Ok;
    }

    // Given settled night mist over open water
    // When the wind blows for 5 s
    // Then its thicker and thinner patches move downwind, further in a strong wind than a weak one, and in still air
    // they barely move.
    private static void DriftsDownwind(Checker check)
    {
        float still = Shift(Vector2.Zero), weak = Shift(Weak), strong = Shift(Strong);
        check.Expect(!float.IsNaN(still + weak + strong) && strong > weak && weak > 0.5f && MathF.Abs(still) < 0.3f,
            $"E179 over {Blow} s the mist's patches move {strong:F2} m in a strong wind, {weak:F2} m in a weak one and {still:F2} m in still air (want strong past weak past 0.5 m, still under 0.3 m; NaN: no pattern)");
    }

    // Given night mist settled over open water in a meadow
    // When it is drawn
    // Then it lies in patches, some at least twice as thick as others, and its top rises and falls by 0.3 m or more.
    private static void LiesInPatches(Checker check)
    {
        Enter(WetMeadow, Ground(40f, 1f, (_, _) => 0f, (_, _) => MistFixture.Water), 0f, true);
        Go(Gather, Vector2.Zero);
        Field f = Packed(1f);
        float thin = float.MaxValue, thick = 0f, low = float.MaxValue, high = 0f;
        for (float x = -Span; x <= Span; x += 2f)
            for (float y = -Span; y <= Span; y += 2f)
            {
                float col = Column(f, x, y, Surface, true), top = Top(f, x, y, Surface);
                (thin, thick, low, high) = (MathF.Min(thin, col), MathF.Max(thick, col), MathF.Min(low, top), MathF.Max(high, top));
            }
        check.Expect(thick > 0f && thick >= 2f * thin && high - low >= 0.3f,
            $"E182 the mist's column runs {thin:F3} to {thick:F3} and its top {low:F2} m to {high:F2} m (want the thickest twice the thinnest, the top 0.3 m apart)");
    }

    // Given crypt dust over a hillside that climbs 60 degrees, one slope with no ledge in it
    // When the air lays its dust over the slope
    // Then the dust starts within a few centimetres of the ground everywhere on it, and as much lies over each part of
    // a column as over the next: no terraces, no stripes where the columns meet.
    private static void HugsTheSlope(Checker check)
    {
        Enter(Crypt, Ground(40f, 1f, (x, _) => x < 0f ? Rise * x : 0f, (_, _) => Stone), 0f, false);
        Go(3f, Vector2.Zero);
        Field f = Packed(0f);
        float off = 0f, lo = float.MaxValue, hi = 0f, at = 0f;
        for (float x = -6f; x <= -2f; x += 0.1f)
            for (float y = -2f; y <= 2f; y += 0.7f)
            {
                float g = Rise * x, own = f.Cell((int)MathF.Floor(x - f.Head.X), (int)MathF.Floor(y - f.Head.Y)).Dust;
                if (own <= 0f) { lo = 0f; continue; }
                float b = Base(f, x, y, g);
                if (MathF.Abs(b - g) > off) (off, at) = (MathF.Abs(b - g), x);
                float share = Column(f, x, y, g, false) / own;
                (lo, hi) = (MathF.Min(lo, share), MathF.Max(hi, share));
            }
        check.Expect(hi > 0f && off <= Hug && hi - lo <= 2f * Even,
            $"E183 on the slope the dust starts up to {off:F3} m off the ground (at x {at:F1}) and lies {lo:P0} to {hi:P0} of its column's own (want {Hug} m at most, within {Even:P0} either way)");
    }

    // Given night mist over a pool whose water stands 1.5 m over its walkable bed
    // When the mist is drawn
    // Then it lies on the water's surface: some just over the water, none down by the bed, and its base within a few
    // centimetres of the surface.
    private static void LiesOnTheWater(Checker check)
    {
        Lay(Ground(40f, 1f, (_, _) => Bed, (_, _) => MistFixture.Water), new Vector3(0f, 0f, Bed), true, 0f);
        GroundMist.TakeWater(Sheet(-40f, -40f, 40f, 40f, Surface), Matrix4x4.Identity);
        GroundMist.Follow(new Vector3(0f, 0f, Bed));
        AirScene.Enter(WetMeadow, true);
        Go(Gather, Vector2.Zero);
        Field f = Packed(0f);
        float over = f.At(new Vector3(0.3f, 0.3f, Surface + 0.05f), Bed).Mist, under = f.At(new Vector3(0.3f, 0.3f, Bed + 1f), Bed).Mist;
        float b = Base(f, 0.3f, 0.3f, Surface, Bed - 0.5f, Bed);
        check.Expect(over > 0f && under == 0f && MathF.Abs(b - Surface) <= Hug,
            $"E184 the mist reads {over:F4} 5 cm over the water and {under:F4} by the bed, its base at {b:F3} m (want some, none, the surface at {Surface} m within {Hug} m)");
    }

    /// <summary>How far the night mist's patches over open water move in <see cref="Blow"/> seconds of
    /// <paramref name="wind"/>, metres downwind along x; NaN when it lies in no pattern to follow.</summary>
    private static float Shift(Vector2 wind)
    {
        Enter(WetMeadow, Ground(40f, 1f, (_, _) => 0f, (_, _) => MistFixture.Water), 0f, true);
        Go(Gather, Vector2.Zero);
        float[] was = Line(Packed(1f));
        Go(Blow, wind);
        float[] now = Line(Packed(1f));
        int reach = (int)(Search / Along), best = 0;
        float bestR = float.MinValue;
        for (int k = -reach; k <= reach; k++)
        {
            float r = Correlation(was, now, k);
            if (float.IsNaN(r)) return float.NaN;
            if (r > bestR) (bestR, best) = (r, k);
        }
        return best * Along;
    }

    /// <summary>The mist's column along y = 0 from -<see cref="Span"/> to <see cref="Span"/>, a value each <see cref="Along"/>.</summary>
    private static float[] Line(Field f)
    {
        var line = new float[(int)(2f * Span / Along) + 1];
        for (int i = 0; i < line.Length; i++) line[i] = Column(f, -Span + i * Along, 0f, Surface, true);
        return line;
    }

    /// <summary>The correlation of <paramref name="a"/> with <paramref name="b"/> moved <paramref name="k"/> places on, over
    /// where they overlap, each less its mean; NaN when either holds no pattern.</summary>
    private static float Correlation(float[] a, float[] b, int k)
    {
        int lo = Math.Max(0, -k), hi = Math.Min(a.Length, b.Length - k);
        float ma = 0f, mb = 0f;
        for (int i = lo; i < hi; i++) { ma += a[i]; mb += b[i + k]; }
        ma /= hi - lo; mb /= hi - lo;
        float ab = 0f, aa = 0f, bb = 0f;
        for (int i = lo; i < hi; i++)
        {
            float da = a[i] - ma, db = b[i + k] - mb;
            ab += da * db; aa += da * da; bb += db * db;
        }
        if (aa / (hi - lo) < NoPattern * ma * ma || bb / (hi - lo) < NoPattern * mb * mb || aa <= 0f || bb <= 0f) return float.NaN;
        return ab / MathF.Sqrt(aa * bb);
    }

    /// <summary>The field the air uploads, its patches thickened by <paramref name="lumps"/> of the stage's own.</summary>
    internal static Field Packed(float lumps)
    {
        int gen = int.MinValue;
        GroundMist.Pack(ref gen, Sent);
        return new Field(Sent, lumps);
    }

    /// <summary>The mist (or the dust) over (<paramref name="x"/>, <paramref name="y"/>) summed up its column from the
    /// ground at <paramref name="g"/>, on a ray that ends there.</summary>
    internal static float Column(Field f, float x, float y, float g, bool mist)
    {
        float sum = 0f;
        for (float z = g - 0.5f + Dz / 2f; z < g + 3f; z += Dz)
        {
            (float dust, float m) = f.At(new Vector3(x, y, z), g);
            sum += (mist ? m : dust) * Dz;
        }
        return sum;
    }

    /// <summary>The highest height over (<paramref name="x"/>, <paramref name="y"/>) any mist reaches.</summary>
    private static float Top(Field f, float x, float y, float g)
    {
        for (float z = g + 3f; z > g - 0.5f; z -= Dz)
            if (f.At(new Vector3(x, y, z), g).Mist > 0f) return z;
        return float.NaN;
    }

    /// <summary>The lowest height over (<paramref name="x"/>, <paramref name="y"/>) where air starts, scanned up from
    /// half a metre under <paramref name="g"/>, on a ray that ends at the ground.</summary>
    private static float Base(Field f, float x, float y, float g) => Base(f, x, y, g, g - 0.5f, g);

    private static float Base(Field f, float x, float y, float g, float from, float end)
    {
        for (float z = from; z < g + 1f; z += Dz)
        {
            (float dust, float mist) = f.At(new Vector3(x, y, z), end);
            if (dust + mist > 0f) return z;
        }
        return float.NaN;
    }

    /// <summary>A sheet of water's surface over x0..x1, y0..y1 at height <paramref name="z"/>, two triangles as a
    /// tile's water model draws it.</summary>
    internal static MeshDef Sheet(float x0, float y0, float x1, float y1, float z) => new()
    {
        Positions = [new(x0, y0, z), new(x1, y0, z), new(x1, y1, z), new(x0, y1, z)],
        Indices = [0, 1, 2, 0, 2, 3],
    };
}
