using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The still-frame golden's view: one stand-in of each kind of content the frame draws, sampled at each render
/// texel where the jitter lays it, as a rasteriser draws it, then through the frame's own post tail into a headless screen.
/// Oracle: the same view under SMAA, which draws no jitter.</summary>
internal static partial class GpuGolden
{
    private const int StillDw = 320, StillDh = 180, StillSettle = 24, StillMeasure = 24;

    /// <summary>The horizon row, in display pixels: sky above it.</summary>
    private const float StillHorizon = 50f;

    /// <summary>Where the fireball hangs, and its radius, in display pixels.</summary>
    private const float StillFireX = 60f, StillFireY = 100f, StillFireR = 12f;

    /// <summary>The kinds of content the view holds, each with a stand-in and the part of the screen it is judged on.</summary>
    internal enum StillKind { Wall, Grass, Glow, Sparks, Sky, Creature }

    /// <summary>Each kind as a failure names it.</summary>
    private static readonly string[] StillNames =
        ["the wall", "the grass", "the fireball's glow", "the shower of sparks", "the sky", "the outlined creature"];

    /// <summary>The sparks' centres, in display pixels: each a point too small for one render texel, as a spark is.</summary>
    private static readonly Vector2[] StillSparks =
    [
        new(221.3f, 66.2f), new(233.8f, 71.7f), new(247.1f, 63.4f), new(258.6f, 77.9f), new(270.2f, 68.5f),
        new(284.4f, 74.1f), new(226.9f, 90.3f), new(241.5f, 98.8f), new(255.7f, 92.6f), new(277.3f, 104.2f),
    ];

    /// <summary>The step past which a pixel of a still view flickers: a tenth of the range. FSR 3.1's own upscale moves a still
    /// brick edge by up to 15 levels a frame here, and a layer that keeps its jitter moves its edges by 50 and more.</summary>
    private const float StillFlickerStep = 24f;

    /// <summary>What a run measured once the history settled, kind by kind over every pair of frames: the most pixels that
    /// flickered between two frames, the largest step one pixel took and the largest mean step; and the last frame drawn,
    /// top row first.</summary>
    private sealed class StillRun
    {
        public readonly int[] Flicker = new int[StillNames.Length];
        public readonly float[] Peak = new float[StillNames.Length], Mean = new float[StillNames.Length];
        public Vector3[] Last = [];
    }

    /// <summary>The view's scene colour and depth at a display point; the sparks are added apart, by <see cref="StillSparkAt"/>,
    /// and the fireball lies in the glow layer, by <see cref="StillGlowAt"/>.</summary>
    private static (Vector3 Colour, float Depth) StillSceneAt(float x, float y)
    {
        float cx = (x - 160f) / 16f, cy = (y - 70f) / 34f;
        if (cx * cx + cy * cy <= 1f) return (new Vector3(0.45f, 0.35f, 0.25f), 0.7f);
        if (y < StillHorizon) return (new Vector3(0.25f, 0.45f, 0.85f) * (0.6f + 0.4f * y / StillHorizon), 0f);
        if (x < 120f)
        {
            float wy = y - StillHorizon;
            int row = (int)(wy / 10f);
            float wx = x + (row & 1) * 11f;
            bool mortar = wx % 22f < 2f || wy % 10f < 2f;
            float shade = 0.85f + 0.15f * (((row * 7 + (int)(wx / 22f) * 13) & 7) / 7f);
            return (mortar ? new Vector3(0.75f, 0.72f, 0.66f) : new Vector3(0.55f, 0.22f, 0.12f) * shade, 0.5f);
        }
        if (x >= 200f && y >= 120f)
        {
            float blade = x / 3.3f + 0.15f * MathF.Sin(y * 0.4f);
            return (blade - MathF.Floor(blade) < 0.4f ? new Vector3(0.12f, 0.45f, 0.08f) : new Vector3(0.03f, 0.12f, 0.02f), 0.6f);
        }
        return (new Vector3(0.32f, 0.28f, 0.22f), 0.3f);
    }

    /// <summary>The highlight mask at a display point: the creature's silhouette.</summary>
    private static bool StillMaskAt(float x, float y)
    {
        float cx = (x - 160f) / 16f, cy = (y - 70f) / 34f;
        return cx * cx + cy * cy <= 1f;
    }

    /// <summary>The fireball's glow at a display point, with its centre at <paramref name="fireX"/>: a disc with a soft rim,
    /// as the glow layer holds an additive sprite.</summary>
    private static Vector3 StillGlowAt(float x, float y, float fireX)
    {
        if (float.IsNaN(fireX)) return default;
        float dx = x - fireX, dy = y - StillFireY;
        float g = Math.Clamp((StillFireR - MathF.Sqrt(dx * dx + dy * dy)) / 2.5f, 0f, 1f);
        return new Vector3(1f, 0.55f, 0.15f) * g;
    }

    /// <summary>The sparks' light at a display point: additive sprites with a soft edge, which draw into the glow layer as
    /// every additive particle does.</summary>
    private static Vector3 StillSparkAt(float x, float y)
    {
        float g = 0f;
        foreach (Vector2 s in StillSparks)
            g = MathF.Max(g, Math.Clamp(1f - MathF.Sqrt((x - s.X) * (x - s.X) + (y - s.Y) * (y - s.Y)) / 1.5f, 0f, 1f));
        return new Vector3(1f, 0.8f, 0.4f) * g;
    }

    /// <summary>Is display pixel (<paramref name="x"/>, <paramref name="y"/>) part of <paramref name="kind"/>'s judged region?</summary>
    private static bool StillIn(StillKind kind, int x, int y)
    {
        float px = x + 0.5f, py = y + 0.5f, fx = px - StillFireX, fy = py - StillFireY;
        bool fire = fx * fx + fy * fy <= 16f * 16f;
        return kind switch
        {
            StillKind.Wall => px >= 4f && px < 116f && py >= 54f && py < 176f && fx * fx + fy * fy > 18f * 18f,
            StillKind.Grass => px >= 204f && px < 316f && py >= 124f && py < 176f,
            StillKind.Glow => fire,
            StillKind.Sparks => px >= 212f && px < 296f && py >= 58f && py < 112f,
            StillKind.Sky => py >= 2f && py < 46f && (px < 136f || px >= 184f),
            _ => px >= 136f && px < 184f && py >= 28f && py < 112f,
        };
    }

    /// <summary>The view drawn <see cref="StillSettle"/> + <see cref="StillMeasure"/> frames through the frame's post tail under
    /// anti-aliasing <paramref name="aa"/> at render scale <paramref name="scale"/>, the camera still. <paramref name="rawSparks"/>
    /// lays the sparks over the finished frame at render size with their jitter, as a new pass would; <paramref name="fireStep"/>
    /// moves the fireball that many display pixels a frame once settled, and NaN leaves it out. Null when refused (logged).</summary>
    private static unsafe StillRun? StillDraw(VkBackend vk, Checker check, ExtenderLog log, string aa, float scale,
                                              bool rawSparks = false, float fireStep = 0f)
    {
        string keepAa = Post.Aa.V;
        float keepScale = Post.Scale.V, keepJx = PostChain.JitterX, keepJy = PostChain.JitterY;
        (int W, int H) keepScreen = vk.FrameSize;
        Post.Aa.V = aa; Post.Scale.V = scale;
        int rw = PostChain.RenderSize(StillDw), rh = PostChain.RenderSize(StillDh);
        ImageId hdr = PostImage(vk, Format.Rgba16F, rw, rh, ImageUse.Sampled | ImageUse.CopyDst | ImageUse.ColorTarget | ImageUse.Storage | ImageUse.CopySrc, "golden still colour");
        ImageId depth = PostImage(vk, Format.R32F, rw, rh, ImageUse.Sampled | ImageUse.CopyDst, "golden still depth");
        BufferId rb = vk.CreateBuffer(new BufferDesc(StillDw * StillDh * 4, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden still read"));
        try
        {
            PostStack.StockGettersFixture(true);
            string? why = Fsr.On ? FsrReadyHeld(vk, rw, rh, StillDw, StillDh) : null;
            bool made = why == null && vk.Resize(StillDw, StillDh) && AlloyRenderer.VkFixtureEnsure(vk, rw, rh, log)
                        && !hdr.IsNull && !depth.IsNull && !rb.IsNull;
            check.Expect(made, $"still frame ({aa} at {scale}): {(why ?? "the golden's images and screen were made")} (logged above)");
            if (!made) return null;
            Fsr.Revoke();
            TaaStage.Reset();
            var proj = Matrix4x4.CreatePerspectiveFieldOfView(1f, (float)StillDw / StillDh, 0.5f, 200f);
            Matrix4x4 view = Matrix4x4.Identity;
            int* viewport = stackalloc int[4] { 0, 0, rw, rh };
            int* display = stackalloc int[4] { 0, 0, StillDw, StillDh };
            float sx = (float)StillDw / rw, sy = (float)StillDh / rh;
            var colour = new Half[rw * rh * 4];
            var depths = new float[rw * rh];
            var glow = new byte[rw * rh * 4];
            var react = new byte[rw * rh];
            var mask = new byte[rw * rh * 4];
            var raw = new Vector3[rawSparks ? rw * rh : 0];
            var run = new StillRun();
            bool reacts = Particles.VkFeedsUpscaler(Particles.VkAdd, PostChain.Jittered);
            Vector3[]? prev = null;
            for (int n = 0; n < StillSettle + StillMeasure; n++)
            {
                AlloyRenderer.VkFixtureNextFrame();
                float jx = 0f, jy = 0f;
                if (PostChain.Jittered) PostChain.Jitter(AlloyRenderer.FrameSeq, rw, rh, PostChain.JitterPhases(StillDw), out jx, out jy);
                PostChain.JitterX = jx; PostChain.JitterY = jy;
                float jxPx = jx * rw / 2f, jyPx = jy * rh / 2f;
                float fireX = float.IsNaN(fireStep) ? float.NaN : StillFireX + Math.Max(0, n - StillSettle) * fireStep;
                for (int j = 0; j < rh; j++)
                    for (int i = 0; i < rw; i++)
                    {
                        float x = (i + 0.5f - jxPx) * sx, y = (j + 0.5f - jyPx) * sy;
                        (Vector3 c, float d) = StillSceneAt(x, y);
                        Vector3 spark = d < 0.5f ? StillSparkAt(x, y) : default;
                        Vector3 g = Vector3.Min(StillGlowAt(x, y, fireX) + (rawSparks ? default : spark), Vector3.One);
                        int p = j * rw + i, at = p * 4;
                        if (rawSparks) raw[p] = Vector3.Min(spark, Vector3.One);
                        colour[at] = (Half)c.X; colour[at + 1] = (Half)c.Y; colour[at + 2] = (Half)c.Z; colour[at + 3] = (Half)1f;
                        depths[p] = d;
                        glow[at] = (byte)(g.X * 255f + 0.5f); glow[at + 1] = (byte)(g.Y * 255f + 0.5f); glow[at + 2] = (byte)(g.Z * 255f + 0.5f);
                        glow[at + 3] = (byte)(MathF.Max(g.X, MathF.Max(g.Y, g.Z)) * 255f + 0.5f);
                        float share = MathF.Max(g.X, MathF.Max(g.Y, g.Z));
                        react[p] = reacts ? (byte)(MathF.Min(share * 4f, 0.9f) * 255f + 0.5f) : (byte)0;
                        bool m = StillMaskAt(x, y);
                        mask[at] = m ? (byte)255 : (byte)0; mask[at + 1] = m ? (byte)204 : (byte)0; mask[at + 2] = 0; mask[at + 3] = m ? (byte)255 : (byte)0;
                    }
                if (!vk.Upload(hdr, 0, 0, MemoryMarshal.AsBytes(colour.AsSpan())) || !vk.Upload(depth, 0, 0, MemoryMarshal.AsBytes(depths.AsSpan()))
                    || !AlloyRenderer.VkLayersFixture(vk, glow, react) || !AlloyRenderer.VkMaskFixture(vk, rw, rh, mask, log))
                { check.Expect(false, "still frame: an upload was refused (logged above)"); return null; }
                Matrix4x4 projJ = proj;
                projJ.M31 += jx * proj.M34; projJ.M32 += jy * proj.M34;
                Matrix4x4 vpJ = view * projJ, vpC = view * proj;
                var cl = new CommandList("golden still", 1 << 14, log);
                if (!AlloyRenderer.VkPostTail(vk, cl, hdr, depth, vk.Screen(), &vpJ, &vpC, view, projJ, viewport, display, 0.5f, 200f, log)
                    || !vk.Submit(cl)) { check.Expect(false, "still frame: the post tail was refused (logged above)"); return null; }
                byte[]? got = PostRead(vk, log, vk.Screen(), StillDw, StillDh, 4, rb);
                if (got == null) { check.Expect(false, "still frame: the read-back was refused (logged above)"); return null; }
                Vector3[] now = new Vector3[StillDw * StillDh];
                Vector3[] up = SkyLevels(got);
                for (int y = 0; y < StillDh; y++) Array.Copy(up, (StillDh - 1 - y) * StillDw, now, y * StillDw, StillDw);
                if (rawSparks) StillLayOver(now, raw, rw, rh);
                if (prev != null && n > StillSettle)
                    for (int k = 0; k < StillNames.Length; k++)
                    {
                        float sum = 0f, peak = 0f;
                        int count = 0, flicker = 0;
                        for (int y = 0; y < StillDh; y++)
                            for (int x = 0; x < StillDw; x++)
                            {
                                if (!StillIn((StillKind)k, x, y)) continue;
                                int at = y * StillDw + x;
                                float step = SkyMax(now[at] - prev[at]);
                                sum += step;
                                peak = MathF.Max(peak, step);
                                flicker += step > StillFlickerStep ? 1 : 0;
                                count++;
                            }
                        run.Flicker[k] = Math.Max(run.Flicker[k], flicker);
                        run.Peak[k] = MathF.Max(run.Peak[k], peak);
                        run.Mean[k] = MathF.Max(run.Mean[k], sum / Math.Max(count, 1));
                    }
                prev = now;
            }
            run.Last = prev ?? [];
            return run;
        }
        finally
        {
            PostStack.StockGettersFixture(false);
            AlloyRenderer.VkMaskFixture(vk, 0, 0, default, log);
            if (keepScreen.W > 0) vk.Resize(keepScreen.W, keepScreen.H);
            vk.Destroy(rb); vk.Destroy(depth); vk.Destroy(hdr);
            Post.Aa.V = keepAa; Post.Scale.V = keepScale;
            PostChain.JitterX = keepJx; PostChain.JitterY = keepJy;
        }
    }

    /// <summary>Each kind whose step under <paramref name="run"/> passes its step under <paramref name="smaa"/> by more than
    /// <paramref name="tol"/> levels, named with both steps; empty when every kind holds still as SMAA does.</summary>
    private static string StillVerdict(StillRun run, StillRun smaa, int tol)
    {
        string bad = "";
        for (int k = 0; k < StillNames.Length; k++)
            if (run.Flicker[k] > smaa.Flicker[k] + tol)
                bad += FormattableString.Invariant($"{(bad.Length == 0 ? "" : "; ")}{StillNames[k]} flickers in {run.Flicker[k]} pixels (SMAA {smaa.Flicker[k]})");
        return bad;
    }

    /// <summary>A render-size layer laid over the finished frame, top row first, as a pass that composites it unresolved
    /// lays it: each display pixel adds the layer bilinearly between the four texels around it.</summary>
    private static void StillLayOver(Vector3[] frame, Vector3[] layer, int rw, int rh)
    {
        float tx = (float)rw / StillDw, ty = (float)rh / StillDh;
        for (int y = 0; y < StillDh; y++)
        {
            float v = Math.Clamp((y + 0.5f) * ty - 0.5f, 0f, rh - 1f);
            int j = Math.Min((int)v, rh - 2);
            float fv = v - j;
            ReadOnlySpan<Vector3> near = layer.AsSpan(j * rw, rw), far = layer.AsSpan((j + 1) * rw, rw);
            Span<Vector3> row = frame.AsSpan(y * StillDw, StillDw);
            for (int x = 0; x < StillDw; x++)
            {
                float u = Math.Clamp((x + 0.5f) * tx - 0.5f, 0f, rw - 1f);
                int i = Math.Min((int)u, rw - 2);
                float fu = u - i;
                Vector3 l = Vector3.Lerp(Vector3.Lerp(near[i], near[i + 1], fu), Vector3.Lerp(far[i], far[i + 1], fu), fv);
                row[x] = Vector3.Min(row[x] + l * 255f, new Vector3(255f));
            }
        }
    }

    /// <summary>Every kind's step under <paramref name="run"/>, for the log.</summary>
    private static string StillSteps(StillRun run)
    {
        string s = "";
        for (int k = 0; k < StillNames.Length; k++)
            s += FormattableString.Invariant($"{(k == 0 ? "" : ", ")}{StillNames[k]} {run.Flicker[k]} px (peak {run.Peak[k]:F0}, mean {run.Mean[k]:F2})");
        return s;
    }
}
