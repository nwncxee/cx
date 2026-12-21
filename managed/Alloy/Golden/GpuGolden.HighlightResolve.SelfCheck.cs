using System;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The highlight mask's resolve over frames: the shipped <c>CxHlResolve</c> fed a jittered edge, a covered pixel and
/// an edge that moved away; and E23, which failed while the history moved with the camera alone: a creature walking
/// across a still view, in one row. Oracle: hand-written swing and coverage limits, against one frame's mask swinging
/// 0 to 1, and the walker's own coverage of each texel worked out by hand, against the same creature standing.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>The walk's row, its walker's width and stride, in render texels, and its frames.</summary>
    private const int WalkRow = 64, WalkFrames = 16;
    private const float WalkFrom = 6f, WalkWide = 16f, WalkStride = 2f;

    /// <summary>A tenth of a texel: how much further from its own coverage, summed along the row, the walker may resolve
    /// than the same creature standing still. Moved with the camera alone it was 1.8 texels off, a texel behind the creature.</summary>
    private const float WalkTol = 0.1f;

    /// <summary>E23: the resolve run over a row in which a walker moves with the frame's velocity under the jitter, through the
    /// shipped <c>CxHlNearer</c>, <c>CxHlPrev</c> and <c>CxHlResolve</c>.</summary>
    private static void HighlightWalkSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        string src = ShaderSource.Get("cx_hiliteres_f.glsl");
        string nearer = Function(src, "vec3 CxHlNearer("), prev = Function(src, "vec2 CxHlPrev("), resolve = Function(src, "vec4 CxHlResolve(");
        check.Expect(nearer.Length > 0 && prev.Length > 0 && resolve.Length > 0, "cx_hiliteres_f declares CxHlNearer, CxHlPrev and CxHlResolve");
        if (nearer.Length == 0 || prev.Length == 0 || resolve.Length == 0) return;
        PipelineId pipe = vk.CreateCompute(Version + "layout(local_size_x = 1) in;\n" + CaseBlocks(2, 1) + nearer + prev + resolve + $$"""
            const int N = {{WalkRow}};
            bool Covered(float x, float a) { return x >= a && x < a + {{WalkWide}}; }
            void main()
            {
                uint c = gl_WorkGroupID.x;
                float keep = uIn[c * uint(CX_GOLD_IN)], stride = uIn[c * uint(CX_GOLD_IN) + 1u], hist[N], next[N], cur[N], dep[N], vel[N];
                for (int x = 0; x < N; x++) hist[x] = 0.0;
                float a = {{WalkFrom}};
                for (int f = 0; f < {{WalkFrames}}; f++)
                {
                    a = {{WalkFrom}} + stride * float(f);
                    float j = fract(float(f) * 0.618034) - 0.5;
                    for (int x = 0; x < N; x++)
                    {
                        cur[x] = Covered(float(x) + 0.5 - j, a) ? 1.0 : 0.0;
                        dep[x] = cur[x] > 0.0 ? 0.5 : 0.1;
                        vel[x] = cur[x] > 0.0 ? -stride : 0.0;
                    }
                    for (int x = 0; x < N; x++)
                    {
                        float lo = cur[x], hi = cur[x];
                        vec3 near = vec3(-1.0, 0.0, 0.0);
                        for (int k = max(x - 1, 0); k <= min(x + 1, N - 1); k++)
                        {
                            lo = min(lo, cur[k]); hi = max(hi, cur[k]);
                            near = CxHlNearer(near, dep[k], vec2(vel[k], 0.0));
                        }
                        float p = CxHlPrev(vec2((float(x) + 0.5) / float(N), 0.5), near.yz, vec2(1.0 / float(N))).x * float(N) - 0.5;
                        int i0 = int(floor(p));
                        float t = p - float(i0);
                        float h = mix(hist[clamp(i0, 0, N - 1)], hist[clamp(i0 + 1, 0, N - 1)], t);
                        next[x] = CxHlResolve(vec4(h), vec4(cur[x]), vec4(lo), vec4(hi), f == 0 ? 0.0 : keep).a;
                    }
                    for (int x = 0; x < N; x++) hist[x] = next[x];
                }
                float off = 0.0;
                for (int x = 0; x < N; x++)
                    off += abs(hist[x] - clamp(min(float(x + 1), a + {{WalkWide}}) - max(float(x), a), 0.0, 1.0));
                uOut[c * uint(CX_GOLD_OUT)] = off;
            }
            """, "golden highlight walk");
        float keep = RustHost.cxrs_alloy_highlight_keep();
        float[]? got = pipe.IsNull ? null : RunCases(vk, log, pipe, 2, [keep, WalkStride, keep, 0f], 2, "golden highlight walk");
        vk.Destroy(pipe);
        check.Expect(got != null, "the highlight walk stage was refused (logged above)");
        if (got == null) return;
        log.Info(FormattableString.Invariant($"GpuGolden: highlight walk, the resolved walker is off its own coverage by {got[0]:F3} texels along the row, standing {got[1]:F3}"));
        // Given an outline highlight on a creature, under FSR or TAA
        // When the creature walks across a still view
        // Then its outline stays on it, and leaves no trail behind it
        check.Expect(got[0] <= got[1] + WalkTol,
                     FormattableString.Invariant($"E23: a walking creature's resolved mask is off its own coverage by {got[0]:F3} texels, standing {got[1]:F3} (at most {WalkTol} more)"));
    }

    private static void HighlightResolveSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        string fn = Function(ShaderSource.Get("cx_hiliteres_f.glsl"), "vec4 CxHlResolve(");
        check.Expect(fn.Length > 0, "cx_hiliteres_f declares CxHlResolve");
        if (fn.Length == 0) return;
        const int Frames = 32, Tail = 8;
        PipelineId pipe = vk.CreateCompute(Version + "layout(local_size_x = 1) in;\n" + CaseBlocks(1, Tail) + fn + $$"""
            void main()
            {
                uint i = gl_WorkGroupID.x, o = i * uint(CX_GOLD_OUT);
                float keep = uIn[i];
                vec4 hist = vec4(i == 2u ? 1.0 : 0.5);
                for (int f = 0; f < {{Frames}}; f++)
                {
                    vec4 cur = i == 0u ? vec4(fract(float(f) * 0.618034)) : vec4(i == 1u ? 1.0 : 0.0);
                    vec4 lo = i == 0u ? vec4(0.0) : cur, hi = i == 0u ? vec4(1.0) : cur;
                    hist = CxHlResolve(hist, cur, lo, hi, keep);
                    if (f >= {{Frames - Tail}}) uOut[o + uint(f - {{Frames - Tail}})] = hist.a;
                }
            }
            """, "golden highlight resolve");
        float k = RustHost.cxrs_alloy_highlight_keep();
        float[]? got = pipe.IsNull ? null : RunCases(vk, log, pipe, 3, [k, k, k], 3 * Tail, "golden highlight resolve");
        vk.Destroy(pipe);
        check.Expect(got != null, "the highlight resolve stage was refused (logged above)");
        if (got == null) return;

        ReadOnlySpan<float> edge = got.AsSpan(0, Tail), covered = got.AsSpan(Tail, Tail), moved = got.AsSpan(2 * Tail, Tail);
        float low = 1f, high = 0f;
        foreach (float v in edge) { low = MathF.Min(low, v); high = MathF.Max(high, v); }
        check.Expect(high - low < 0.3f && high > 0.2f && low < 0.8f,
                     FormattableString.Invariant($"a jittered outline edge swings {high - low:F3} once resolved; one frame's mask swings up to 1"));
        check.Expect(covered[0] == 1f, FormattableString.Invariant($"a covered pixel reads fully covered ({covered[0]:F3})"));
        check.Expect(moved[0] == 0f, FormattableString.Invariant($"an edge that moved away leaves no coverage behind ({moved[0]:F3})"));
    }
}
