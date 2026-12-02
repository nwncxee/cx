using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The shipped <c>cx_airdustup</c> upsample of the marched air run on the device over chosen blocks: a floor
/// blends its four blocks, a pillar takes none of the wall's air behind it, and a post nearer than every block takes
/// the nearest one in depth, and ground a low eye sees at a slant shades as smoothly as the air over it. Oracle: the light
/// and keep each case should land on, worked out by hand, and the air marched at each pixel's own depth.</summary>
internal static partial class GpuGolden
{
    private static void AirDustUpSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        string src = ShaderSource.Get(AirScene.DustUpFs + ".glsl");
        string fn = Function(src, "vec4 CxAirUp("), edge = Declaration(src, "CX_AIR_EDGE");
        check.Expect(fn.Length > 0 && edge.Length > 0, "air dust up: cx_airdustup declares CxAirUp and CX_AIR_EDGE");
        if (fn.Length == 0 || edge.Length == 0) return;
        PipelineId pipe = vk.CreateCompute(Version + "layout(local_size_x = 1) in;\n" + CaseBlocks(UpIn, 4) + $"#define CX_AIR_DIV {AirScene.DustDiv}\n" + edge + fn + """
            vec4 T(uint at) { return vec4(uIn[at], uIn[at + 1u], uIn[at + 2u], uIn[at + 3u]); }
            void main()
            {
                uint i = gl_WorkGroupID.x * uint(CX_GOLD_IN), o = gl_WorkGroupID.x * uint(CX_GOLD_OUT);
                vec4 c = CxAirUp(uIn[i], T(i + 1u), vec2(uIn[i + 5u], uIn[i + 6u]), vec2(uIn[i + 7u], uIn[i + 8u]), T(i + 9u), T(i + 13u), T(i + 17u), T(i + 21u));
                uOut[o] = c.r; uOut[o + 1u] = c.g; uOut[o + 2u] = c.b; uOut[o + 3u] = c.a;
            }
            """, "golden air dust up");
        check.Expect(!pipe.IsNull, "air dust up: the stage compiles (a refusal is logged above)");
        if (pipe.IsNull) return;
        float[] hand =
        [
            0.1f, 0.1f, 0.1f, 0.1f, 0.1f, 0f, 0f, 0.25f, 0.5f,
            0.2f, 0f, 0f, 0.5f, 0.6f, 0f, 0f, 0.5f, 0.2f, 0f, 0f, 0.5f, 0.6f, 0f, 0f, 0.5f,
            0.2f, 0.2f, 0.1f, 0.2f, 0.1f, 0f, 0f, 0.9f, 0.5f,
            0f, 0f, 0f, 1f, 0.5f, 0.5f, 0.5f, 0.2f, 0f, 0f, 0f, 1f, 0.5f, 0.5f, 0.5f, 0.2f,
            0.3f, 0.1f, 0.12f, 0.1f, 0.1f, 0f, 0f, 0.5f, 0.5f,
            0.5f, 0.5f, 0.5f, 0.2f, 0.1f, 0.1f, 0.1f, 0.8f, 0.5f, 0.5f, 0.5f, 0.2f, 0.5f, 0.5f, 0.5f, 0.2f,
        ];
        float[] cases = [.. hand, .. SlantCases()];
        int n = cases.Length / UpIn;
        float[]? got = RunCases(vk, log, pipe, n, cases, n * 4, "golden air dust up");
        vk.Destroy(pipe);
        check.Expect(got != null, "air dust up: the stage was refused (logged above)");
        if (got == null) return;
        ReadOnlySpan<Vector4> air = MemoryMarshal.Cast<float, Vector4>(got.AsSpan());
        static bool Near(Vector4 c, float r, float a) => MathF.Abs(c.X - r) < 1e-4f && MathF.Abs(c.W - a) < 1e-4f;
        check.Expect(Near(air[0], 0.3f, 0.5f), $"air dust up: a floor reads {air[0]} (want light 0.3, keep 0.5: three parts left, one part right)");
        check.Expect(Near(air[1], 0f, 1f), $"air dust up: a pillar before a dusty wall reads {air[1]} (want light 0, keep 1: none of the wall's air)");
        check.Expect(Near(air[2], 0.1f, 0.8f), $"air dust up: a post nearer than every block reads {air[2]} (want light 0.1, keep 0.8: the nearest block in depth)");
        SlantSmooth(check, air[(hand.Length / UpIn)..]);
    }

    /// <summary>The floats of one CxAirUp case: the pixel's depth, its blocks' four, its depth's slope, its place across
    /// the blocks and the four blocks' light and keep.</summary>
    private const int UpIn = 25;

    /// <summary>The eye's height over the ground and the focal length, pixels, of the slant sweep: a player crouched
    /// low looking along the ground, and the pixel rows below the horizon it sweeps, 9 m to 27 m off.</summary>
    private const float SlantEye = 0.5f, SlantFocal = 935f;
    private const int SlantFrom = 17, SlantTo = 52;

    /// <summary>The most a pixel of the slant may stray from the air at its own depth, as a share of the step between the
    /// rows of blocks around it: a 4-pixel stair strays half.</summary>
    private const float SlantStray = 0.1f;

    private static float SlantDepth(float row) => SlantEye * SlantFocal / row;

    /// <summary>The air marched to ground d metres off: light rising and keep falling with distance.</summary>
    private static Vector2 SlantAir(float d) => new(0.4f * (1f - MathF.Exp(-d / 30f)), MathF.Exp(-d / 30f));

    private static float Reversed(float d) => 0.1f / d;

    /// <summary>One case per pixel row of flat ground below the horizon, as cx_airdustup's main hands them over: the
    /// blocks' rows at their middle pixels, the slope the smaller of the depth's two one-sided steps.</summary>
    private static float[] SlantCases()
    {
        var c = new System.Collections.Generic.List<float>();
        for (int r = SlantFrom; r <= SlantTo; r++)
        {
            float u = (r - AirScene.DustDiv / 2) / (float)AirScene.DustDiv;
            int b = (int)MathF.Floor(u);
            float near = b * AirScene.DustDiv + AirScene.DustDiv / 2, far = near + AirScene.DustDiv;
            float z = Reversed(SlantDepth(r)), up = Reversed(SlantDepth(r + 1)) - z, down = z - Reversed(SlantDepth(r - 1));
            float za = Reversed(SlantDepth(near)), zb = Reversed(SlantDepth(far));
            Vector2 a = SlantAir(SlantDepth(near)), bb = SlantAir(SlantDepth(far));
            c.AddRange([z, za, za, zb, zb, 0f, MathF.Abs(up) < MathF.Abs(down) ? up : down, 0.5f, u - b,
                        a.X, 0f, 0f, a.Y, a.X, 0f, 0f, a.Y, bb.X, 0f, 0f, bb.Y, bb.X, 0f, 0f, bb.Y]);
        }
        return c.ToArray();
    }

    // Given flat ground a low eye sees at a slant, the air marched at each block's middle
    // When each pixel row between two rows of blocks takes its air
    // Then the ground shades smoothly: each row lands near the air at its own depth, with no 4-pixel stairs.
    private static void SlantSmooth(Checker check, ReadOnlySpan<Vector4> air)
    {
        float worst = 0f;
        int at = SlantFrom;
        for (int r = SlantFrom; r <= SlantTo; r++)
        {
            int b = (int)MathF.Floor((r - AirScene.DustDiv / 2) / (float)AirScene.DustDiv);
            float near = b * AirScene.DustDiv + AirScene.DustDiv / 2;
            float step = MathF.Abs(SlantAir(SlantDepth(near + AirScene.DustDiv)).X - SlantAir(SlantDepth(near)).X);
            float stray = MathF.Abs(air[r - SlantFrom].X - SlantAir(SlantDepth(r)).X) / step;
            if (stray > worst) (worst, at) = (stray, r);
        }
        check.Expect(worst <= SlantStray,
            $"air dust up: ground at a slant {SlantDepth(at):F1} m off strays {worst:P0} of a block row's step from its own depth's air (want {SlantStray:P0} at most: no stairs)");
    }
}
