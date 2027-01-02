using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The G-buffer golden: every lane <c>CxGbufPack</c> writes, read back at the precision the deferred spec states.
/// The ownership test is checked both ways: a record at its own depth, or a coarse fragment's centre on grazing
/// ground, is read; one at a moved depth, behind a cleared G0 or at a silhouette is not. The slot lane is driven
/// to the last ownership slot there is.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>One record to pack and read back. <c>SurfFade</c>'s xyz is the geometric normal, its w the fade.</summary>
    private readonly record struct GbufCase(Vector3 N, int Flags, double ViewDepth, double Rough, double Spec,
                                            double Fresnel, double Coat, double CoatRough, Vector3 SpecC, int Slot,
                                            double SpecT, Vector3 DiffT, double LmLum, Vector4 LmMover,
                                            Vector3 LmShare, Vector4 SurfFade);

    /// <summary>The last ownership slot there is: the slot lane has to reach it, which is why a case asks for it.
    /// A parameter of the fixture, not an expected value -- every lane's oracle is the literal beside it.</summary>
    private static int LastSlot => AlloyRenderer.MaxOwned - 1;

    /// <summary>Hand-written records: everything at or near its floor, everything at its ceiling (the last slot,
    /// every flag, a fade at its maximum), an ordinary oblique surface with tiny weights, and one with negative
    /// and over-range terms the pack has to clamp. Each is the oracle for its own lanes.</summary>
    private static readonly GbufCase[] GbufCases =
    [
        new(new(0, 0, 1), 1, 0.5, 0.02, 0.04, 0, 0, 0, new(0.04f, 0.04f, 0.04f), 0, 1.0,
            new(0.5f, 0.25f, 0.125f), 0, new(0, 0, 0, 0), new(0, 0, 0), new(0, 0, 1, 0)),
        new(new(0, 0, -1), 63, 37.25, 1, 1, 1, 1, 1, new(1, 1, 1), LastSlot, 10.0,
            new(40f, 0.001f, 3f), 12.5, new(1f, 0.5f, 0.25f, 0f), new(55f, 54f, 0f), new(0.6f, 0f, 0.8f, 10f)),
        new(new(0.267f, -0.535f, 0.802f), 7, 900.0, 0.31, 0.6, 0.35, 0.55, 0.02, new(0.9f, 0.3f, 0.004f), 4097, 0.37,
            new(1e-4f, 2e-4f, 3e-4f), 0.0213, new(0.2f, 0.4f, 0.6f, 0.8f), new(0.7f, 0.8f, 0.9f), new(0, 0, -1, 1f)),
        new(new(-0.6f, 0.64f, -0.48f), 41, 3.1, 0.75, 0.11, 0.9, 0.08, 0.3, new(0f, 0.5f, 0.25f), 99999, 0,
            new(0, 0, 0), 300.0, new(0, 1, 0, 1), new(1000f, 1f, 0.01f), new(-0.48f, 0.6f, 0.64f, 4.37f)),
    ];

    /// <summary>Floats in and out per case: the record's lanes in, then everything read back plus the three
    /// ownership answers, the chart's record and the fade.</summary>
    private const int GbufIn = 32, GbufOut = 44;

    /// <summary>The chart record a baked slot gets -- page 2 at (16, 32) with a quarter of a page texel per atlas
    /// texel, picking channels 3, none, 7 and 254 -- and an unbaked one, as the buffer holds them.</summary>
    private static readonly float[] BakedChart = [2f, 16f, 32f, 0.25f, 3f, -1f, 7f, 254f];
    private static readonly float[] UnbakedChart = [-1f, 0f, 0f, 0f, -1f, -1f, -1f, -1f];

    /// <summary>What a baked record reads back as: <c>CxLmTexelWorld</c> is 1 / (8 * 0.25) for
    /// <see cref="BakedChart"/>'s scale, then its four picks -- written out here, not computed from it.</summary>
    private static readonly float[] BakedRead = [0.5f, 3f, -1f, 7f, 254f];
    private static readonly float[] UnbakedRead = [0f, -1f, -1f, -1f, -1f];

    /// <summary>Oracle: <see cref="GbufCases"/>, hand-written records, against the lanes they come back in -- the
    /// subject is the shipped <c>cx_gbuf</c> and <c>cx_chartbuf</c>, which only ever round-trip them. The chart
    /// records and what each reads back are hand-written too, each the other's independent half.</summary>
    private static void GbufSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        // uLmPages gates the lightmap SAMPLERS, which this golden never reaches: a const 0 folds them out
        string chart = ShaderSource.Get("cx_chartbuf.glsl")
            .Replace("uniform int uLmPages;", "const int uLmPages = 0;", StringComparison.Ordinal);
        check.Expect(chart.Contains("const int uLmPages", StringComparison.Ordinal),
            "cx_chartbuf still declares uLmPages as the loose uniform this golden folds out");
        string src = Version + "layout(local_size_x = 1) in;\n" + chart + ShaderSource.Get("cx_gbuf.glsl")
                   + CaseBlocks(GbufIn, GbufOut) + """
                     void main()
                     {
                         int b = int(gl_WorkGroupID.x) * CX_GOLD_IN, o = int(gl_WorkGroupID.x) * CX_GOLD_OUT;
                         CxGbuf g;
                         g.N = normalize(vec3(uIn[b], uIn[b + 1], uIn[b + 2])); g.flags = uint(uIn[b + 3]); g.viewDepth = uIn[b + 4];
                         g.rough = uIn[b + 5]; g.spec = uIn[b + 6]; g.fresnel = uIn[b + 7]; g.coat = uIn[b + 8]; g.coatRough = uIn[b + 9];
                         g.specC = vec3(uIn[b + 10], uIn[b + 11], uIn[b + 12]); g.slot = int(uIn[b + 13]); g.specT = uIn[b + 14];
                         g.diffT = vec3(uIn[b + 15], uIn[b + 16], uIn[b + 17]); g.lmLum = uIn[b + 18];
                         g.lmMover = vec4(uIn[b + 19], uIn[b + 20], uIn[b + 21], uIn[b + 22]);
                         g.lmShare = vec3(uIn[b + 23], uIn[b + 24], uIn[b + 25]);
                         g.surfFade = vec4(normalize(vec3(uIn[b + 26], uIn[b + 27], uIn[b + 28])), uIn[b + 29]);
                         g.ambT = g.lmShare.bgr;
                         uvec4 w0, w1;
                         uvec2 w2;
                         CxGbufPack(g, w0, w1, w2);
                         CxGbuf r, x;
                         bool ok = CxGbufRead(w0, w1, g.viewDepth, 0.0, r);
                         uOut[o + 26] = ok ? 1.0 : 0.0;
                         uOut[o + 27] = CxGbufRead(w0, w1, g.viewDepth * 1.02, 0.0, x) ? 1.0 : 0.0;
                         uOut[o + 28] = CxGbufRead(uvec4(0u), w1, g.viewDepth, 0.0, x) ? 1.0 : 0.0;
                         float f = g.viewDepth / 1.025;
                         uOut[o + 38] = CxGbufRead(w0, w1, f, CxDepthStepSlack(f, f * 1.05, f / 1.05, f, f), x) ? 1.0 : 0.0;
                         uOut[o + 39] = CxGbufRead(w0, w1, f, CxDepthStepSlack(f, f * 3.0, f, f, f), x) ? 1.0 : 0.0;
                         uOut[o + 40] = CxDepthStepSlack(10.0, 10.3, 9.8, 110.0, 9.9);
                         if (!ok) return;
                         uOut[o] = r.N.x; uOut[o + 1] = r.N.y; uOut[o + 2] = r.N.z; uOut[o + 3] = float(r.flags); uOut[o + 4] = r.viewDepth;
                         uOut[o + 5] = r.rough; uOut[o + 6] = r.spec; uOut[o + 7] = r.fresnel; uOut[o + 8] = r.coat; uOut[o + 9] = r.coatRough;
                         uOut[o + 10] = r.specC.r; uOut[o + 11] = r.specC.g; uOut[o + 12] = r.specC.b; uOut[o + 13] = float(r.slot);
                         uOut[o + 14] = r.specT; uOut[o + 15] = r.diffT.r; uOut[o + 16] = r.diffT.g; uOut[o + 17] = r.diffT.b;
                         uOut[o + 18] = r.lmLum; uOut[o + 19] = r.lmMover.x; uOut[o + 20] = r.lmMover.y; uOut[o + 21] = r.lmMover.z;
                         uOut[o + 22] = r.lmMover.w; uOut[o + 23] = r.lmShare.r; uOut[o + 24] = r.lmShare.g; uOut[o + 25] = r.lmShare.b;
                         uOut[o + 29] = r.lmTexel; uOut[o + 30] = r.lmPick.x; uOut[o + 31] = r.lmPick.y; uOut[o + 32] = r.lmPick.z;
                         uOut[o + 33] = r.lmPick.w;
                         CxGbufFade(w2.x, r);
                         vec3 at = CxGbufAmbT(w2.y);
                         uOut[o + 41] = at.r; uOut[o + 42] = at.g; uOut[o + 43] = at.b;
                         uOut[o + 34] = r.surfFade.x; uOut[o + 35] = r.surfFade.y; uOut[o + 36] = r.surfFade.z; uOut[o + 37] = r.surfFade.w;
                     }
                     """;
        PipelineId pipe = vk.CreateCompute(src, "golden gbuf lanes");
        check.Expect(!pipe.IsNull, "the G-buffer golden's stage builds for the device");
        if (!pipe.IsNull)
        {
            BufferId charts = GbufCharts(vk, check, log);
            check.Expect(!charts.IsNull, "the chart buffer the slot lane indexes exists");
            if (!charts.IsNull)
            {
                int n = GbufCases.Length;
                var flat = new float[n * GbufIn];
                for (int k = 0; k < n; k++) GbufRow(GbufCases[k], flat.AsSpan(k * GbufIn, GbufIn));
                float[]? got = RunCases(vk, log, pipe, n, flat, n * GbufOut, "golden gbuf lanes",
                    [new BufferBinding(SsboSlots.Chart, charts)]);
                check.Expect(got != null, "the G-buffer golden dispatches and reads back");
                if (got != null) GbufJudge(check, log, got);
            }
            vk.Destroy(charts);
        }
        vk.Destroy(pipe);
        GbufSanitizeSelfCheck(vk, check, log, chart);
        GbufLayerSelfCheck(vk, check, log, chart);
    }

    /// <summary>Regression golden for NaN and zero normals fed into <c>CxGbufPack</c> and <c>CxShPackKey</c>:
    /// octahedral bit packing must clamp and mask its lanes so degenerate normals cannot corrupt adjacent flags,
    /// fade bytes or half-float depths, and must decode back to a finite unit normal.</summary>
    private static void GbufSanitizeSelfCheck(VkBackend vk, Checker check, ExtenderLog log, string chart)
    {
        string src = Version + "layout(local_size_x = 1) in;\n" + chart
                   + ShaderSource.Get("cx_gbuf.glsl") + ShaderSource.Get("cx_shrec.glsl")
                   + CaseBlocks(10, 14) + """
                     void main()
                     {
                         int b = int(gl_WorkGroupID.x) * CX_GOLD_IN, o = int(gl_WorkGroupID.x) * CX_GOLD_OUT;
                         CxGbuf g;
                         g.N = vec3(uIn[b], uIn[b + 1], uIn[b + 2]);
                         g.flags = uint(uIn[b + 3]);
                         g.viewDepth = uIn[b + 4];
                         g.rough = 0.5; g.spec = 0.3; g.fresnel = 0.5; g.coat = 0.0; g.coatRough = 0.5;
                         g.specC = vec3(0.04); g.slot = 0; g.specT = 1.0; g.diffT = vec3(0.5);
                         g.lmLum = 0.0; g.lmTexel = 0.0; g.lmMover = vec4(0.0); g.lmPick = vec4(-1.0);
                         g.lmShare = vec3(0.0); g.ambT = vec3(0.0);
                         g.surfFade = vec4(uIn[b + 5], uIn[b + 6], uIn[b + 7], uIn[b + 8]);
                         uvec4 w0, w1; uvec2 w2;
                         CxGbufPack(g, w0, w1, w2);
                         CxGbuf r;
                         bool ok = CxGbufRead(w0, w1, g.viewDepth, 0.0, r);
                         CxGbufFade(w2.x, r);
                         uint sk = CxShPackKey(g.viewDepth, g.N);
                         float rd; vec3 rn;
                         CxShUnpackKey(sk, rd, rn);
                         uOut[o] = ok ? 1.0 : 0.0;
                         uOut[o + 1] = float(r.flags);
                         uOut[o + 2] = r.N.x; uOut[o + 3] = r.N.y; uOut[o + 4] = r.N.z;
                         uOut[o + 5] = r.surfFade.x; uOut[o + 6] = r.surfFade.y; uOut[o + 7] = r.surfFade.z; uOut[o + 8] = r.surfFade.w;
                         uOut[o + 9] = rd;
                         uOut[o + 10] = rn.x; uOut[o + 11] = rn.y; uOut[o + 12] = rn.z;
                         uOut[o + 13] = float(w0.x & 255u);
                     }
                     """;
        PipelineId pipe = vk.CreateCompute(src, "golden gbuf sanitize");
        check.Expect(!pipe.IsNull, "gbuf sanitize: stage builds");
        BufferId charts = vk.CreateBuffer(new BufferDesc(LightmapBake.RecFloats * sizeof(float) * 2,
            BufferUse.Storage | BufferUse.CopyDst, MemoryKind.Device, "golden gbuf sanitize chart"));
        if (!pipe.IsNull && !charts.IsNull)
        {
            var cl = new CommandList("golden gbuf sanitize chart", 1024, log);
            cl.ZeroBuffer(charts);
            vk.Submit(cl);
            float[] input =
            [
                float.NaN, float.NaN, float.NaN, 13f, 5.0f, float.NaN, float.NaN, float.NaN, 4.0f, 0f,
                0f,        0f,        0f,        27f, 12.0f, 0f,       0f,        0f,        7.5f, 0f,
            ];
            float[]? got = RunCases(vk, log, pipe, 2, input, 28, "golden gbuf sanitize",
                [new BufferBinding(SsboSlots.Chart, charts)]);
            check.Expect(got != null, "gbuf sanitize: dispatches and reads back");
            if (got != null)
            {
                for (int k = 0; k < 2; k++)
                {
                    ReadOnlySpan<float> r = got.AsSpan(k * 14, 14);
                    float wantFlags = k == 0 ? 13f : 27f;
                    float wantDepth = k == 0 ? 5.0f : 12.0f;
                    float wantFade = k == 0 ? 4.0f : 7.5f;
                    string tag = k == 0 ? "gbuf sanitize NaN" : "gbuf sanitize zero";
                    check.Expect(r[0] == 1f, $"{tag}: record still reads at its own depth");
                    Near(check, $"{tag}: flags uncorrupted", r[1], wantFlags, 0);
                    Near(check, $"{tag}: raw G0 low byte uncorrupted", r[13], wantFlags, 0);
                    check.Expect(float.IsFinite(r[2]) && float.IsFinite(r[3]) && float.IsFinite(r[4])
                                 && Angle(r[2..5], Vector3.UnitZ) <= NormalDeg,
                                 $"{tag}: decoded normal is finite +Z ({r[2]:F4}, {r[3]:F4}, {r[4]:F4})");
                    check.Expect(float.IsFinite(r[5]) && float.IsFinite(r[6]) && float.IsFinite(r[7])
                                 && Angle(r[5..8], Vector3.UnitZ) <= NormalDeg,
                                 $"{tag}: decoded surfFade normal is finite +Z ({r[5]:F4}, {r[6]:F4}, {r[7]:F4})");
                    Near(check, $"{tag}: surfFade.w uncorrupted", r[8], wantFade, 0.5 / 255 * 10.0 + 1e-6);
                    Near(check, $"{tag}: CxShPackKey depth uncorrupted", r[9], wantDepth, wantDepth / 1024);
                    check.Expect(float.IsFinite(r[10]) && float.IsFinite(r[11]) && float.IsFinite(r[12])
                                 && Angle(r[10..13], Vector3.UnitZ) <= 1.0,
                                 $"{tag}: CxShPackKey normal is finite +Z ({r[10]:F4}, {r[11]:F4}, {r[12]:F4})");
                }
            }
        }
        vk.Destroy(charts);
        vk.Destroy(pipe);
    }

    /// <summary>One case's lanes as the stage reads them.</summary>
    private static void GbufRow(in GbufCase c, Span<float> row)
    {
        row[0] = c.N.X; row[1] = c.N.Y; row[2] = c.N.Z;
        row[3] = c.Flags;
        row[4] = (float)c.ViewDepth;
        row[5] = (float)c.Rough; row[6] = (float)c.Spec; row[7] = (float)c.Fresnel;
        row[8] = (float)c.Coat; row[9] = (float)c.CoatRough;
        row[10] = c.SpecC.X; row[11] = c.SpecC.Y; row[12] = c.SpecC.Z;
        row[13] = c.Slot;
        row[14] = (float)c.SpecT;
        row[15] = c.DiffT.X; row[16] = c.DiffT.Y; row[17] = c.DiffT.Z;
        row[18] = (float)c.LmLum;
        row[19] = c.LmMover.X; row[20] = c.LmMover.Y; row[21] = c.LmMover.Z; row[22] = c.LmMover.W;
        row[23] = c.LmShare.X; row[24] = c.LmShare.Y; row[25] = c.LmShare.Z;
        row[26] = c.SurfFade.X; row[27] = c.SurfFade.Y; row[28] = c.SurfFade.Z; row[29] = c.SurfFade.W;
    }

    /// <summary>The chart buffer, every slot's record zero but the ones the cases name: the last slot baked, and
    /// each other case's slot explicitly unbaked. Sized for the whole ownership table, so the slot lane's own
    /// ceiling is a real index into it.</summary>
    private static BufferId GbufCharts(VkBackend vk, Checker check, ExtenderLog log)
    {
        long stride = LightmapBake.RecFloats * sizeof(float);
        BufferId b = vk.CreateBuffer(new BufferDesc(AlloyRenderer.MaxOwned * stride,
            BufferUse.Storage | BufferUse.CopyDst, MemoryKind.Device, "golden gbuf charts"));
        if (b.IsNull) return b;
        var cl = new CommandList("golden gbuf charts", 4096, log);
        cl.ZeroBuffer(b);
        foreach (GbufCase c in GbufCases)
        {
            int slot = c.Slot & GbufSlotMask;
            check.Expect(slot < AlloyRenderer.MaxOwned,
                $"gbuf case slot {c.Slot} folds to {slot}, past the {AlloyRenderer.MaxOwned} records the chart holds");
            if (slot >= AlloyRenderer.MaxOwned) continue;
            float[] rec = slot == LastSlot ? BakedChart : UnbakedChart;
            cl.UpdateBuffer(b, slot * stride, MemoryMarshal.AsBytes(rec.AsSpan()));
        }
        if (vk.Submit(cl)) return b;
        vk.Destroy(b);
        return default;
    }

    /// <summary>The slot lane's width, hand-written from cx_gbuf's CX_GB_SLOT_BITS rather than read out of it: a
    /// slot past the lane comes back folded, and what it folds to is this golden's own answer.</summary>
    private const int GbufSlotMask = (1 << 18) - 1;

    /// <summary>Each lane against the case it came from, at the precision the format gives that lane.</summary>
    private static void GbufJudge(Checker check, ExtenderLog log, float[] got)
    {
        double worstN = 0;
        for (int k = 0; k < GbufCases.Length; k++)
        {
            GbufCase c = GbufCases[k];
            ReadOnlySpan<float> r = got.AsSpan(k * GbufOut, GbufOut);
            string tag = $"gbuf case {k}";
            check.Expect(r[26] == 1f && r[27] == 0f && r[28] == 0f,
                $"{tag}: the record reads at its own depth and not at a moved one or behind a cleared G0 "
              + $"(got {r[26]:F0}, {r[27]:F0}, {r[28]:F0}, want 1, 0, 0)");
            // a 1x2 fragment on grazing ground wrote its centre, 2.5% past this pixel's depth, where a step to
            // either neighbour is about 5%; at a silhouette the far partner's step is not this surface's slope
            check.Expect(r[38] == 1f && r[39] == 0f,
                $"{tag}: a coarse fragment's centre depth reads on grazing ground and not at a silhouette "
              + $"(got {r[38]:F0}, {r[39]:F0}, want 1, 0)");
            Near(check, $"{tag}: the step slack (min 0.3/0.2 across + min 100/0.1 down)", r[40], 0.3, 1e-5);
            if (r[26] != 1f) continue;
            worstN = Math.Max(worstN, Angle(r[..3], c.N));
            check.Expect(Angle(r[..3], c.N) <= NormalDeg, $"{tag}: the normal came back {Angle(r[..3], c.N):F4} deg off");
            Near(check, $"{tag}: flags", r[3], c.Flags, 0);
            Near(check, $"{tag}: viewDepth", r[4], c.ViewDepth, c.ViewDepth / 2048);
            Near(check, $"{tag}: rough", r[5], c.Rough, Unorm8);
            Near(check, $"{tag}: spec", r[6], c.Spec, Unorm8);
            Near(check, $"{tag}: fresnel", r[7], c.Fresnel, Unorm8);
            Near(check, $"{tag}: coat", r[8], c.Coat, 0.5 / 127 + 1e-6);
            Near(check, $"{tag}: coatRough", r[9], c.CoatRough, Sq(c.CoatRough, 127));
            for (int j = 0; j < 3; j++) Near(check, $"{tag}: specC", r[10 + j], c.SpecC[j], Sq(c.SpecC[j], 255));
            Near(check, $"{tag}: slot", r[13], c.Slot & GbufSlotMask, 0);
            Near(check, $"{tag}: specT", r[14], c.SpecT, Math.Abs(c.SpecT) / 2048 + 1e-7);
            Near(check, $"{tag}: lmLum", r[18], c.LmLum, Math.Abs(c.LmLum) / 2048 + 1e-7);
            for (int j = 0; j < 4; j++) Near(check, $"{tag}: lmMover", r[19 + j], c.LmMover[j], Unorm8);
            // the weights go out as shared-exponent RGB: nine mantissa bits against the block's largest channel
            for (int j = 0; j < 3; j++) Near(check, $"{tag}: diffT", r[15 + j], c.DiffT[j], Max(c.DiffT) / 400 + 1e-9);
            for (int j = 0; j < 3; j++) Near(check, $"{tag}: lmShare", r[23 + j], c.LmShare[j], Max(c.LmShare) / 400 + 1e-9);
            // G2.y: the ambient weight, written as the case's lmShare turned round so a lane swap shows
            for (int j = 0; j < 3; j++) Near(check, $"{tag}: ambT", r[41 + j], c.LmShare[2 - j], Max(c.LmShare) / 400 + 1e-9);
            // G2: the fade in 8 bits over [0, 10], and the geometric normal at G0's own precision where there is one
            Near(check, $"{tag}: surfFade", r[37], c.SurfFade.W, 0.5 / 255 * 10.0 + 1e-6);
            if (c.SurfFade.W > 0)
            {
                double ga = Angle(r[34..37], new Vector3(c.SurfFade.X, c.SurfFade.Y, c.SurfFade.Z));
                worstN = Math.Max(worstN, ga);
                check.Expect(ga <= NormalDeg, $"{tag}: the geometric normal came back {ga:F4} deg off");
            }
            float[] want = (c.Slot & GbufSlotMask) == LastSlot ? BakedRead : UnbakedRead;
            check.Expect(r[29..34].SequenceEqual(want),
                $"{tag}: slot {c.Slot & GbufSlotMask}'s chart read back [{string.Join(", ", r[29..34].ToArray())}], "
              + $"want [{string.Join(", ", want)}]");
        }
        log.Info($"GpuGolden: gbuf lanes, {GbufCases.Length} cases, normal within {worstN:F4} deg");
    }

    /// <summary>Half a step of an 8-bit unorm lane, and the degrees an octahedral normal may be off by.</summary>
    private const double Unorm8 = 0.5 / 255 + 1e-6, NormalDeg = 0.06;

    /// <summary>Half a step of a sqrt-encoded unorm lane at <paramref name="steps"/>, which widens toward 0.</summary>
    private static double Sq(double x, int steps) => 2.0 * Math.Sqrt(x) * 0.5 / steps + 0.25 / (steps * (double)steps) + 1e-6;

    /// <summary>The largest of a weight triple, which its shared exponent is fitted to.</summary>
    private static double Max(Vector3 v) => Math.Max(v.X, Math.Max(v.Y, v.Z));

    private static void Near(Checker check, string what, double got, double want, double tol)
        => check.Expect(Math.Abs(got - want) <= tol, $"{what} came back {got:G6} for {want:G6} (tolerance {tol:G3})");

    /// <summary>The angle in degrees between a read-back direction and the case's own, both normalized.</summary>
    private static double Angle(ReadOnlySpan<float> got, Vector3 want)
    {
        double wl = want.Length(), gl = Math.Sqrt(got[0] * (double)got[0] + got[1] * (double)got[1] + got[2] * (double)got[2]);
        if (wl < 1e-9 || gl < 1e-9) return 180.0;
        double d = (got[0] * (double)want.X + got[1] * (double)want.Y + got[2] * (double)want.Z) / (wl * gl);
        return Math.Acos(Math.Clamp(d, -1.0, 1.0)) * 180.0 / Math.PI;
    }
}
