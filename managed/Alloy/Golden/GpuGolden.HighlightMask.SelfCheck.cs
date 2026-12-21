using System;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// The highlight mask (the world pass, its highlight-mask kind) over the world golden's scene: the near quad, the far
/// quad it half hides and the cut quad highlighted, each its own root, off the frame's draw order and off cull-shaped
/// indirect lists. Oracle: the quads' columns worked out from the camera by hand -- the far quad's colour only where the
/// near one does not cover it, though the near one is drawn first; the cut quad's only on its solid texels, where the
/// scene depth holds it; nothing anywhere else -- and both recordings bit for bit alike. Both matched the C# recording
/// (its own render pass, one indexed draw a highlighted draw) bit for bit before it was deleted.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>The mask's words: red, green, blue at full alpha, and the clear.</summary>
    private const uint MaskRed = 0xff0000ffu, MaskGreen = 0xff00ff00u, MaskBlue = 0xffff0000u; // not-an-offset: RGBA8 pixel words

    private static void HighlightMaskSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        ReadOnlySpan<bool> modes = [false, true];
        AlloyRenderer.WorldFixtureFrame?[]? rs = AlloyRenderer.VkWorldFixture(vk, log, modes, out string why, mask: true);
        check.Expect(rs != null, $"highlight mask golden: the fixture recorded ({why})");
        if (rs == null) return;
        HighlightMaskInvariants(check, rs[0]!, "direct");
        HighlightMaskInvariants(check, rs[1]!, "indirect");
        GlowOccluderInvariants(check, rs[0]!, "direct");
        GlowOccluderInvariants(check, rs[1]!, "indirect");
        int differ = 0;
        for (int i = 0; i < rs[0]!.Mask.Length; i++)
            if (rs[0]!.Mask[i] != rs[1]!.Mask[i] || rs[0]!.Occluder[i] != rs[1]!.Occluder[i]) differ++;
        check.Expect(differ == 0, $"highlight mask golden: direct and indirect agree bit for bit ({differ} pixels differ)");
    }

    /// <summary>The glow occluder over the same scene. Oracle: a solid quad and the cut quad's solid texels hide the glow
    /// whole; the wash, half transparent and drawn twice, hides 1 - 0.5 x 0.5 of it on its solid texels and none in its
    /// gaps; bare columns hide none.</summary>
    private static void GlowOccluderInvariants(Checker check, AlloyRenderer.WorldFixtureFrame f, string what)
    {
        const int side = AlloyRenderer.WorldFixtureSide;
        const float once = 1f - AlloyRenderer.WorldFixtureWashAlpha;
        int twice = (int)MathF.Round(255f * (1f - once * once));
        int wrong = 0, wash = 0, gaps = 0, first = -1;
        for (int y = 0; y < side; y++)
            for (int x = 0; x < side; x++)
            {
                int i = y * side + x, a = (int)(f.Occluder[i] >> 24);
                bool solid = MaskInside(x, -9f, -5f, 0f) || MaskInside(x, -6f, -2f, 2f);
                bool cut = MaskInside(x, 1f, 4f, 1f), thin = MaskInside(x, 7f, 9.5f, 0f);
                bool bare = x < 3 || (x > 24 && x < 35);
                bool held = Math.Abs(a - twice) <= 1;
                bool ok = solid ? a == 255 : cut ? a == (f.Depth[i] != WorldDepth.Clear ? 255 : 0) : thin ? held || a == 0 : !bare || a == 0;
                if (thin && held) wash++;
                if (thin && a == 0) gaps++;
                if (!ok) { wrong++; if (first < 0) first = i; }
            }
        check.Expect(wrong == 0, $"glow occluder golden {what}: solid surfaces hide the glow whole and a blended one by its alpha ({wrong} wrong, "
                                 + $"first at {first % side},{first / side}: {(first < 0 ? 0u : f.Occluder[first]):x8})");
        check.Expect(wash > 0 && gaps > 0, $"glow occluder golden {what}: the wash hides {twice}/255 on its solid texels and nothing in its gaps "
                                          + $"({wash} hidden, {gaps} gaps)");
    }

    /// <summary>Column <paramref name="c"/>'s centre lies strictly inside world x span <paramref name="x0"/>..
    /// <paramref name="x1"/> at depth <paramref name="z"/> by a column's margin.</summary>
    private static bool MaskInside(int c, float x0, float x1, float z)
        => c + 0.5f > MaskColumn(x0, z) + 1f && c + 0.5f < MaskColumn(x1, z) - 1f;

    /// <summary>Where world x <paramref name="x"/> at depth <paramref name="z"/> falls across the view, in columns: the camera
    /// stands at z 10 with a quarter turn of view.</summary>
    private static float MaskColumn(float x, float z) => (x / (10f - z) + 1f) * 0.5f * AlloyRenderer.WorldFixtureSide;

    private static void HighlightMaskInvariants(Checker check, AlloyRenderer.WorldFixtureFrame f, string what)
    {
        const int side = AlloyRenderer.WorldFixtureSide;
        int wrong = 0, blue = 0, holes = 0, first = -1;
        for (int y = 0; y < side; y++)
            for (int x = 0; x < side; x++)
            {
                int i = y * side + x;
                uint got = f.Mask[i];
                bool near = MaskInside(x, -6f, -2f, 2f), far = MaskInside(x, -9f, -5f, 0f) && x + 0.5f < MaskColumn(-6f, 2f) - 1f;
                bool cut = MaskInside(x, 1f, 4f, 1f);
                // the columns at no span's edge: what the quads leave bare
                bool bare = x < 3 || (x > 24 && x < 35) || x > 46;
                bool ok = near ? got == MaskGreen
                        : far ? got == MaskRed
                        : cut ? got == (f.Depth[i] != WorldDepth.Clear ? MaskBlue : 0u)
                        : !bare || got == 0u;
                if (cut && got == MaskBlue) blue++;
                if (cut && got == 0u) holes++;
                if (!ok) { wrong++; if (first < 0) first = i; }
            }
        check.Expect(wrong == 0, $"highlight mask golden {what}: each quad its root's colour where it is the nearest, nothing elsewhere "
                                 + $"({wrong} wrong, first at {first % side},{first / side}: {(first < 0 ? 0u : f.Mask[first]):x8})");
        check.Expect(blue > 0 && holes > 0, $"highlight mask golden {what}: the cut quad shows on its solid texels and not through its holes "
                                            + $"({blue} solid, {holes} holes)");
    }
}
