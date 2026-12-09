// /snowcheck: the layer's pure logic, as its self-check ran inside CX. Oracles: heights, shares and rects written out by hand.
using System.Diagnostics;
using System.Numerics;

namespace CX.Plugins.Snow;

internal static unsafe class Checks
{
    private const int Side = 40;
    /// <summary>The footprint field's texels per metre in CX (1024 over 12.8 m): the furrow check's grid.</summary>
    private const float TrackTpm = 1024f / 12.8f;

    private sealed class CheckState
    {
        public readonly List<string> Failed = [];
        public int Passed;
        public readonly Dictionary<(int, int), float> Pressed = [];
    }

    private static readonly CheckState _c = new();

    private static void Expect(bool ok, string what)
    {
        if (ok) _c.Passed++;
        else _c.Failed.Add(what);
    }

    private static int Texel(int x, int y, int w = Side) => y * w + x;

    /// <summary>Runs every check on state of its own (the live layer is untouched); the reply line.</summary>
    internal static string Run()
    {
        _c.Failed.Clear();
        _c.Passed = 0;
        RasterAndSettle();
        Rings();
        Fill();
        Furrow();
        Stages();
        return _c.Failed.Count == 0 ? $"snowcheck: passed ({_c.Passed} checks)"
            : $"snowcheck: FAILED {_c.Failed.Count} of {_c.Passed + _c.Failed.Count}: {string.Join("; ", _c.Failed)}";
    }

    /// <summary>The raster takes a face's plane where it is highest and keeps to its cell; the settle fills empty texels
    /// and thins the depth toward ground snow does not lie on; the lift follows a hump and ignores a wall top.</summary>
    private static void RasterAndSettle()
    {
        const int W = Side, Hh = Side;
        var height = new float[W * Hh];
        var snow = new byte[W * Hh];
        Array.Fill(height, float.NegativeInfinity);
        var cell = new Vector4(0f, 0f, 10f, 10f);
        // a ramp from z 0 at x 0 to z 1 at x 10, snow on it
        Layer.Raster(height, snow, W, Hh, 0f, 0f, 4f, [new(0f, 0f, 0f), new(10f, 0f, 1f), new(10f, 10f, 1f)], true, cell);
        Layer.Raster(height, snow, W, Hh, 0f, 0f, 4f, [new(0f, 0f, 0f), new(10f, 10f, 1f), new(0f, 10f, 0f)], true, cell);
        int mid = 20 * W + 20;
        Expect(MathF.Abs(height[mid] - (20.5f / 4f) / 10f) < 1e-4f && snow[mid] == 1, $"a texel takes its face's plane ({height[mid]:F4})");
        // a stone slab 0.5 m above the left half, no snow
        Layer.Raster(height, snow, W, Hh, 0f, 0f, 4f, [new(0f, 0f, 0.5f), new(5f, 0f, 0.5f), new(5f, 10f, 0.5f)], false, cell);
        int under = 2 * W + 18;
        Expect(MathF.Abs(height[under] - 0.5f) < 1e-4f && snow[under] == 0, "a higher face takes the texel, and its no-snow with it");
        // a face reaching past its cell paints none of the next one
        Layer.Raster(height, snow, W, Hh, 0f, 0f, 4f, [new(0f, 0f, 9f), new(10f, 0f, 9f), new(0f, 10f, 9f)], true, new Vector4(0f, 0f, 2f, 2f));
        Expect(height[Texel(12, 3)] < 9f && height[Texel(3, 3)] == 9f, "a face is clipped to its walkmesh cell");
        var pairs = new GroundTexel[W * Hh];
        var hole = new float[W * Hh];
        var none = new byte[W * Hh];
        Array.Fill(hole, float.NegativeInfinity);
        hole[0] = 2f;
        Layer.Settle(hole, none, W, Hh, 3f, pairs);
        Expect(pairs[Texel(5, 5)].Z == 2f, "an empty texel takes a neighbour's height, never minus infinity");
        var flat = new float[W * Hh];
        var lies = new byte[W * Hh];
        Array.Fill(lies, (byte)1);
        lies[Texel(20, 20)] = 0;
        Layer.Settle(flat, lies, W, Hh, 3f, pairs);
        float at0 = pairs[Texel(20, 20)].Share, at1 = pairs[Texel(21, 20)].Share, at2 = pairs[Texel(22, 20)].Share, far = pairs[Texel(30, 20)].Share;
        Expect(at0 == 0f && at1 > 0f && at1 < at2 && at2 < 1f && far == 1f,
            $"the depth thins toward ground snow does not lie on ({at0:F2} {at1:F2} {at2:F2} {far:F2})");
        const int LW = 9;
        var walk = new float[LW * LW];
        var shown = new float[LW * LW];
        Array.Fill(walk, 1f);
        Array.Fill(shown, 0.5f);
        int hump = Texel(4, 4, LW);
        shown[hump] = 1.3f;                                // one hump a little over the walkmesh
        shown[0] = 1f + Layer.TileRiseM + 0.1f;            // a wall top, far over it
        Layer.Lift(walk, shown, LW, LW);
        float crest = walk[hump], beside = walk[Texel(5, 4, LW)], away = walk[Texel(8, 4, LW)];
        Expect(crest > 1.15f && beside > 1f && beside < crest && away == 1f && walk[0] == 1f,
            $"a hump lifts the snow and its slope fades out over texels, not in one step; a wall top lifts nothing ({crest:F3} {beside:F3} {away:F3})");
        Expect((Layer.SnowSurfaces & (1UL << 19)) != 0 && (Layer.SnowSurfaces & (1UL << 3)) != 0 && (Layer.SnowSurfaces & (1UL << 1)) != 0
               && (Layer.SnowSurfaces & (1UL << 6)) == 0 && (Layer.SnowSurfaces & (1UL << 17)) == 0 && (Layer.SnowSurfaces & (1UL << 7)) == 0,
            "snow lies on snow, grass and dirt, never on water, deep water or nonwalkable ground");
    }

    /// <summary>Each ring leaves out the finer one as whole quads of its own, inside its own side.</summary>
    private static void Rings()
    {
        var at = new Vector2(103.3f, 51.7f);
        for (int k = 1; k < Layer.Rings; k++)
        {
            (Vector4 fine, _) = Layer.Ring(at, k - 1);
            (Vector4 g, Vector4 h) = Layer.Ring(at, k);
            float c = Layer.CellOf(k);
            Expect(fine.X == h.X && fine.Y == h.Y && MathF.Abs(h.Z - h.X - Layer.CellsOf(k - 1) * Layer.CellOf(k - 1)) < 1e-4f
                   && MathF.Abs((h.X - g.X) / c - MathF.Round((h.X - g.X) / c)) < 1e-3f
                   && MathF.Abs((h.Z - h.X) / c - MathF.Round((h.Z - h.X) / c)) < 1e-3f
                   && h.X > g.X && h.Z < g.X + Layer.CellsOf(k) * c,
                $"ring {k} leaves out ring {k - 1} as whole quads of its own, inside its own side");
        }
    }

    /// <summary>The layer builds over minutes, arrives settled, melts, and follows the server's depth: at once near an
    /// arrival, over seconds after it, never past it.</summary>
    private static void Fill()
    {
        var f = new Layer.FillState();
        Layer.Accumulate(f, 60f, true, 1f, 1f / 900f, false, 1200f);
        Expect(f.Fill > 0f && f.Fill < 0.25f, $"a minute of snowfall builds a fraction of the depth, not all of it ({f.Fill:F3})");
        Layer.Accumulate(f, 0.1f, true, 1f, 1f / 900f, true, 1200f);
        Expect(f.Fill == 1f, "snow already falling at the area edge arrives at full depth");
        Layer.Accumulate(f, 1000f, false, 0f, 1f / 900f, false, 1200f);
        Expect(f.Fill == 0f, "the layer melts away once the snow stops");
        long t0 = Stopwatch.GetTimestamp();
        f.SnapTicks = t0;
        Layer.FollowServer(f, 0.1f, 12f, t0);
        Expect(MathF.Abs(f.ServerM - 0.12f) < 1e-6f, "the server's depth is there at once when the player enters");
        Layer.FollowServer(f, 0.1f, 0f, t0 + (long)(Stopwatch.Frequency * (Layer.ServerSnapSec - 10f)));
        Expect(f.ServerM == 0f, "a server depth that lands after the load still snaps: the last area's snow does not linger");
        Layer.FollowServer(f, 0.1f, 12f, t0);
        long later = t0 + (long)(Stopwatch.Frequency * (Layer.ServerSnapSec + 1f));
        Layer.FollowServer(f, 1f, 13f, later);
        Expect(f.ServerM > 0.12f && f.ServerM < 0.13f, "a centimetre more snow builds over seconds, not in a frame");
        Layer.FollowServer(f, 100f, 13f, later);
        Expect(MathF.Abs(f.ServerM - 0.13f) < 1e-6f, "the drawn depth settles on the server's and does not overshoot it");
        Expect(Layer.Depth(f, true, 13f, 1f, 15f, 1f) == f.ServerM && Layer.Depth(f, false, 13f, 1f, 15f, 1f) == 0f
               && MathF.Abs(Layer.Depth(new Layer.FillState { Fill = 1f }, true, -1f, 0.5f, 20f, 1f) - 0.1f) < 1e-6f,
            "the server's depth stands in for the local one; off, there is no layer; the local depth follows the cover shown");
        Expect(Layer.GrassBuried(Layer.MinLayerM) == 0f && Layer.GrassBuried(Layer.GrassBuryM) == 1f, "a layer buries the grass from the thinnest drawn to 10 cm");
    }

    private static void Record(int gx, int gy, float d)
    {
        (int, int) k = (gx, gy);
        _c.Pressed[k] = MathF.Max(_c.Pressed.GetValueOrDefault(k), d);
    }

    private static float PressedAt(Vector2 p) => _c.Pressed.GetValueOrDefault(((int)MathF.Floor(p.X * TrackTpm), (int)MathF.Floor(p.Y * TrackTpm)));

    /// <summary>A furrow is its lumpy depth along the path, worn to nothing at its banks, and ends where the stride does;
    /// two footfalls make a stride only close in space and time, under open sky.</summary>
    private static void Furrow()
    {
        _c.Pressed.Clear();
        Vector2 a = new(2f, 2f), b = new(3f, 2f);
        Wade.Furrow(a, b, 0.12f, 0.6f, TrackTpm, &Record);
        float mid = PressedAt(new Vector2(2.5f, 2f));
        Expect(mid > 0.6f * (1f - Wade.FurrowLumps) - 0.05f && mid <= 0.6f + 0.01f && PressedAt(new Vector2(2.5f, 2.2f)) == 0f
               && PressedAt(new Vector2(3.3f, 2f)) == 0f,
            $"a furrow is its lumpy depth along the path, worn to nothing at its banks, and ends where the stride does ({mid:F2})");
        var s = new Wade.StrideState();
        bool first = Wade.Step(s, 7, a, 1f, true, out _);
        bool joined = Wade.Step(s, 7, b, 1.5f, true, out Vector2 from);
        bool late = Wade.Step(s, 7, a, 1.5f + Wade.GapSec + 0.1f, true, out _);
        bool roofed = Wade.Step(s, 7, b, 1.6f + Wade.GapSec, false, out _);
        Expect(!first && joined && from == a && !late && !roofed, "two footfalls make a stride only when close in space and time, under open sky");
        Expect(Wade.DepthIn(Wade.MinM - 0.01f) == 0f && Wade.DepthIn(Wade.FullM) == Wade.DepthMax && Wade.HalfWidth(0.05f, 0.4f) == 0.4f,
            "shallow snow is walked, not waded; deep snow takes the full furrow; a wide stance ploughs its span");
    }

    /// <summary>The stages handed to cx.pass carry no include of the plugin's own, and declare what the record sets.</summary>
    private static void Stages()
    {
        string vs = Glsl.Stage("snow_vs.glsl"), fs = Glsl.Stage("snow_fs.glsl");
        Expect(vs.Length > 0 && fs.Length > 0 && !vs.Contains("#include \"snow_", StringComparison.Ordinal) && !fs.Contains("#include \"snow_", StringComparison.Ordinal),
            "both stages load and their snow_* includes are spliced");
        Expect(vs.Contains("uniform vec4 uSnowGrid;", StringComparison.Ordinal) && vs.Contains("uniform sampler2D uSnowGround;", StringComparison.Ordinal)
               && fs.Contains("uniform vec4 uSnowDepthP;", StringComparison.Ordinal) && !vs.Contains("layout(binding", StringComparison.Ordinal),
            "the stages declare the rings' uniforms and the ground map's sampler, with no unit of their own");
    }
}
