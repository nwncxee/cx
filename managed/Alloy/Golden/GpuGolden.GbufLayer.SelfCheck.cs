using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The G-buffer's last word: the standing water beside the pixel's own layer, packed and read back at the precision the
/// deferred spec states for each.</summary>
internal static partial class GpuGolden
{
    /// <summary>A cloth layer and the water over it. The sheen's colour is linear, its roughness perceptual.</summary>
    private readonly record struct LayerCase(float R, float G, float B, float Rough, float Water);

    /// <summary>A sheen of its own, one black and mirror-smooth, each at its ceiling, and values no lane can hold.</summary>
    private static readonly LayerCase[] LayerCases =
    [
        new(0.35f, 0.2f, 0.04f, 0.42f, 0.3f), new(0f, 0f, 0f, 0f, 0f), new(1f, 1f, 1f, 1f, 1f), new(4f, -2f, 0.5f, 7f, -3f),
        new(float.NaN, float.NaN, float.NaN, float.NaN, 0.6f),
    ];

    /// <summary>The record's sheen the same pixel has: what a word of no kind has to give back to the bit.</summary>
    private static readonly float[] LayerRecord = [0.123456789f, 0.7f, 3.5f, -1f];

    /// <summary>Floats in and out per case: the layer and the water in; what cloth reads as, its water and kind, then the same
    /// for a word of the water alone; then what skin and a strand with the same numbers read as, their water and the sheen left to
    /// them; last the marks of <see cref="MarkDigits"/>.</summary>
    private const int LayerIn = 9, LayerOut = 12 + 2 * 6 + 1;

    /// <summary>What a record's last number marks its draw as, a digit for each of -1, 0.5, 1, 2, 2.99, 3 and 3.99: sheens, skin,
    /// strands.</summary>
    private const float MarkDigits = 2233f;

    /// <summary>Oracle: <see cref="LayerCases"/> and <see cref="LayerRecord"/>, hand-written; the subject is the shipped <c>cx_gbuf</c>.</summary>
    private static void GbufLayerSelfCheck(VkBackend vk, Checker check, ExtenderLog log, string chart)
    {
        string src = Version + "layout(local_size_x = 1) in;\n" + chart + ShaderSource.Get("cx_gbuf.glsl")
                   + CaseBlocks(LayerIn, LayerOut) + """
                     void main()
                     {
                         int b = int(gl_WorkGroupID.x) * CX_GOLD_IN, o = int(gl_WorkGroupID.x) * CX_GOLD_OUT;
                         vec4 own = vec4(uIn[b + 5], uIn[b + 6], uIn[b + 7], uIn[b + 8]);
                         uint water = CxGbWaterPack(uIn[b + 4]);
                         uint w[2] = uint[2](CxGbClothPack(vec3(uIn[b], uIn[b + 1], uIn[b + 2]), uIn[b + 3]) | water, water);
                         for (int k = 0; k < 2; k++, o += 6)
                         {
                             vec4 s = CxGbClothOf(w[k], own);
                             uOut[o] = s.r; uOut[o + 1] = s.g; uOut[o + 2] = s.b; uOut[o + 3] = s.a;
                             uOut[o + 4] = CxGbWater(w[k]); uOut[o + 5] = float((w[k] >> 8u) & 3u);
                         }
                         for (uint k = CX_GB_LAYER_SKIN; k <= CX_GB_LAYER_STRAND; k++, o += 6)
                         {
                             uint m = CxGbMarkPack(k, vec3(uIn[b], uIn[b + 1], uIn[b + 2])) | water;
                             vec3 v;
                             vec4 s = CxGbClothOf(m, own);
                             uOut[o] = float(CxGbMarkOf(m, v)) - 10.0 * float(CxGbMarkOf(w[0], v) + CxGbMarkOf(w[1], v));
                             CxGbMarkOf(m, v);
                             uOut[o + 1] = v.x; uOut[o + 2] = v.y; uOut[o + 3] = v.z;
                             uOut[o + 4] = CxGbWater(m); uOut[o + 5] = max(s.r, max(s.g, s.b));
                         }
                         float says[7] = float[7](-1.0, 0.5, 1.0, 2.0, 2.99, 3.0, 3.99);
                         float digits = 0.0;
                         for (int k = 0; k < 7; k++) digits = digits * 10.0 + float(CxGbMark(vec4(own.rgb, says[k])));
                         uOut[o] = digits;
                     }
                     """;
        PipelineId pipe = vk.CreateCompute(src, "golden gbuf layer");
        check.Expect(!pipe.IsNull, "the G-buffer layer golden's stage builds for the device");
        if (pipe.IsNull) return;
        int n = LayerCases.Length;
        var flat = new float[n * LayerIn];
        for (int k = 0; k < n; k++)
        {
            LayerCase c = LayerCases[k];
            ReadOnlySpan<float> row = [c.R, c.G, c.B, c.Rough, c.Water, .. LayerRecord];
            row.CopyTo(flat.AsSpan(k * LayerIn));
        }
        float[]? got = RunCases(vk, log, pipe, n, flat, n * LayerOut, "golden gbuf layer", []);
        check.Expect(got != null, "the G-buffer layer golden dispatches and reads back");
        for (int k = 0; got != null && k < n; k++) LayerJudge(check, $"gbuf layer {k}", LayerCases[k], got.AsSpan(k * LayerOut, LayerOut));
        vk.Destroy(pipe);
        GbufStrandSelfCheck(vk, check, log, chart);
    }

    /// <summary>Normals the strands' axes are hard on: both poles, walls, whose height is a rounding error, and either side of them, then a few more.</summary>
    private static readonly Vector3[] StrandNormals =
    [
        new(0f, 0f, 1f), new(0f, 0f, -1f), new(1f, 0f, 0f), new(0f, -1f, 0f), new(0.6f, 0.8f, 0f), new(-0.6f, 0.8f, 1e-6f), new(-0.28f, -0.96f, -1e-6f),
        new(0.6f, -0.8f, 1e-3f), new(0.6f, -0.8f, -1e-3f), new(1e-5f, -1e-5f, -1f), new(0.3f, 0.5f, 0.8f), new(-0.7f, 0.2f, -0.4f),
    ];

    /// <summary>Strands all the way round each of <see cref="StrandNormals"/>, packed beside the normal and read back. Oracle: the direction itself, which is square to the
    /// normal and turned by hand, and the spec's steps: half of 360 / 512 degrees, and what the normal's own rounding tips it by.</summary>
    private static void GbufStrandSelfCheck(VkBackend vk, Checker check, ExtenderLog log, string chart)
    {
        const int Turns = 48, In = 10, Out = 8;
        string src = Version + "layout(local_size_x = 1) in;\n" + chart + ShaderSource.Get("cx_gbuf.glsl") + CaseBlocks(In, Out) + """
                     void main()
                     {
                         int b = int(gl_WorkGroupID.x) * CX_GOLD_IN, o = int(gl_WorkGroupID.x) * CX_GOLD_OUT;
                         uint n = CxGbNormalPack(vec3(uIn[b], uIn[b + 1], uIn[b + 2]));
                         uint w = CxGbStrandPack(n, CxGbStrand(vec3(uIn[b + 3], uIn[b + 4], uIn[b + 5]), uIn[b + 6], uIn[b + 7], uIn[b + 8])) | CxGbWaterPack(uIn[b + 9]);
                         // the walk packs the normal it read again, and the axes have to come out the same
                         CxGbStrand s = CxGbStrandOf(w, CxGbNormalPack(CxGbNormalOf(n)));
                         uOut[o] = s.dir.x; uOut[o + 1] = s.dir.y; uOut[o + 2] = s.dir.z; uOut[o + 3] = s.strength; uOut[o + 4] = s.rough; uOut[o + 5] = s.second;
                         uOut[o + 6] = CxGbWater(w);
                         uOut[o + 7] = CxGbStrandOf(CxGbClothPack(vec3(1.0), 1.0), n).strength + CxGbStrandOf(0u, n).strength + CxGbClothOf(w, vec4(0.0, 0.0, 0.0, -1.0)).a;
                     }
                     """;
        PipelineId pipe = vk.CreateCompute(src, "golden gbuf strand");
        check.Expect(!pipe.IsNull, "the G-buffer strand golden's stage builds for the device");
        if (pipe.IsNull) return;
        int cases = StrandNormals.Length * Turns;
        var flat = new float[cases * In];
        var dirs = new Vector3[cases];
        for (int k = 0; k < cases; k++)
        {
            Vector3 n = Vector3.Normalize(StrandNormals[k / Turns]), side = Vector3.Normalize(Vector3.Cross(MathF.Abs(n.Y) < 0.9f ? Vector3.UnitY : Vector3.UnitX, n));
            float a = k % Turns * MathF.Tau / Turns, share = k % Turns / (Turns - 1f);
            dirs[k] = MathF.Cos(a) * side + MathF.Sin(a) * Vector3.Cross(n, side);
            ReadOnlySpan<float> row = [n.X, n.Y, n.Z, dirs[k].X, dirs[k].Y, dirs[k].Z, share, share * share, 1f - share, share];
            row.CopyTo(flat.AsSpan(k * In));
        }
        float[]? got = RunCases(vk, log, pipe, cases, flat, cases * Out, "golden gbuf strand", []);
        check.Expect(got != null, "the G-buffer strand golden dispatches and reads back");
        double worst = 0;
        for (int k = 0; got != null && k < cases; k++)
        {
            ReadOnlySpan<float> r = got.AsSpan(k * Out, Out);
            double off = Angle(r[..3], dirs[k]), share = k % Turns / (Turns - 1.0);
            worst = Math.Max(worst, off);
            string tag = $"gbuf strand {k % Turns} around {StrandNormals[k / Turns]}";
            check.Expect(off <= 180.0 / 512 + NormalDeg, $"{tag}: it runs {off:F3} degrees off");
            Near(check, $"{tag}: the strength", r[3], share, 0.5 / 15 + 1e-6);
            Near(check, $"{tag}: the roughness", Math.Sqrt(r[4]), Math.Max(share, 0.25), 0.75 * 0.5 / 63 + 1e-5);
            Near(check, $"{tag}: the second band", r[5], 1 - share, 0.5 / 7 + 1e-6);
            Near(check, $"{tag}: the water", r[6], share, 0.5 / 255 + 1e-6);
            check.Expect(r[7] == -1f, $"{tag}: a word of another kind has no strands, and strands no sheen (got {r[7]})");
        }
        log.Info($"GpuGolden: gbuf strands, {cases} cases, direction within {worst:F3} degrees");
        vk.Destroy(pipe);
    }

    private static void LayerJudge(Checker check, string tag, in LayerCase c, ReadOnlySpan<float> r)
    {
        static float Held(float v) => Math.Clamp(v, 0f, 1f);
        check.Expect(r[5] == 1f && r[11] == 0f, $"{tag}: a packed cloth reads as cloth, and the water alone as no layer (got {r[5]:F0}, {r[11]:F0})");
        foreach (int at in (ReadOnlySpan<int>)[4, 10]) Near(check, $"{tag}: the water", r[at], Held(c.Water), 0.5 / 255 + 1e-6);
        for (int k = 0; k < 2; k++)
        {
            ReadOnlySpan<float> mark = r.Slice(12 + 6 * k, 6);
            check.Expect(mark[0] == 2 + k && mark[5] == 0f, $"{tag}: a marked pixel reads as its kind and has no sheen (got {mark[0]:F0}, {mark[5]})");
            Near(check, $"{tag}: a marked pixel's water", mark[4], Held(c.Water), 0.5 / 255 + 1e-6);
            ReadOnlySpan<float> says = [c.R, c.G, c.B];
            for (int i = 0; i < 3; i++)
            {
                bool any = float.IsNaN(says[i]);
                Near(check, $"{tag}: kind {2 + k}, number {i}", mark[1 + i], any ? 0.5 : Held(says[i]), any ? 0.5 : 0.5 / 127 + 1e-6);
            }
        }
        check.Expect(r[24] == MarkDigits, $"{tag}: a record's last number says what marks it (got {r[24]:F0})");
        check.Expect(r[6..10].SequenceEqual(LayerRecord), $"{tag}: a word of no kind leaves the record's sheen as it was (got {r[6]}, {r[7]}, {r[8]}, {r[9]})");
        if (float.IsNaN(c.R))
        {
            check.Expect(r[0] is >= 0f and <= 1f && r[1] is >= 0f and <= 1f && r[2] is >= 0f and <= 1f && r[3] is >= 0f and <= 1f,
                         $"{tag}: a layer of no number stays inside its own bits (got {r[0]}, {r[1]}, {r[2]}, {r[3]})");
            return;
        }
        ReadOnlySpan<float> want = [c.R, c.G, c.B];
        for (int i = 0; i < 3; i++)
            Near(check, $"{tag}: the sheen's root, channel {i}", MathF.Sqrt(r[i]), MathF.Sqrt(Held(want[i])), 0.5 / 31 + 1e-6);
        Near(check, $"{tag}: the sheen's roughness", r[3], Held(c.Rough), 0.5 / 127 + 1e-6);
    }
}
