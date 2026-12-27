using System;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// GPU golden for the layered shadow caster loop (pass 41, <c>cx_alloy::caster</c>): one chunk of two views into a
/// two-layer depth array, its batches staged in the bake's tables and recorded through <c>VkRecordChunk</c> with the
/// real layered depth programs. The second view mirrors the first, so each layer must be the other mirrored; a solid
/// column, a masked column cut by a checker and a content column with no twin draw, and the blended content column
/// with no twin, an idle batch, a masked batch past the cut blocks and a batch with no arena format sit out.
/// </summary>
internal static partial class GpuGolden
{
    private static void CasterLayeredSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        CasterPass.LayeredFixtureFrame[]? rs = CasterPass.VkLayeredFixture(vk, log, out string why);
        check.Expect(rs != null, $"the layered caster fixture recorded ({why})");
        if (rs == null) return;
        for (int k = 0; k < rs.Length; k++) CasterLayeredInvariants(check, rs[k], k == 0 ? "first" : "second");
        bool same = true;
        for (int l = 0; l < rs[0].Layers.Length; l++) same &= rs[0].Layers[l].AsSpan().SequenceEqual(rs[1].Layers[l]);
        check.Expect(same, "the layered caster loop's second recording, over built pipelines, bakes what its first did");
    }

    private static void CasterLayeredInvariants(Checker check, CasterPass.LayeredFixtureFrame f, string what)
    {
        const int side = CasterPass.LayeredFixtureSide, col = side / 4;
        check.Expect(f.Drawn == CasterPass.LayeredFixtureDrawn && f.Skipped == CasterPass.LayeredFixtureSkipped,
                     $"the {what} layered recording drew {CasterPass.LayeredFixtureDrawn} batches and sat {CasterPass.LayeredFixtureSkipped} out (drew {f.Drawn}, sat out {f.Skipped})");
        float[] l0 = f.Layers[0], l1 = f.Layers[1];
        float solid = CasterPass.LayeredFixtureDepth(0), mask = CasterPass.LayeredFixtureDepth(1), twinless = CasterPass.LayeredFixtureDepth(2);
        int solidOk = 0, holes = 0, cut = 0, stray = 0, twinOk = 0, blank = 0, mirrored = 0;
        for (int y = 0; y < side; y++)
        {
            ReadOnlySpan<float> r0 = l0.AsSpan(y * side, side), r1 = l1.AsSpan(y * side, side);
            for (int x = 0; x < side; x++)
            {
                float d = r0[x];
                if (MathF.Abs(r1[side - 1 - x] - d) <= 1e-6f) mirrored++;
                switch (x / col)
                {
                    case 0: if (MathF.Abs(d - solid) <= 1e-4f) solidOk++; break;
                    case 1:
                        if (d == GlDepth.Clear) holes++;
                        else if (MathF.Abs(d - mask) <= 1e-4f) cut++;
                        else stray++;
                        break;
                    case 2: if (MathF.Abs(d - twinless) <= 1e-4f) twinOk++; break;
                    default: if (d == GlDepth.Clear) blank++; break;
                }
            }
        }
        int area = col * side;
        check.Expect(solidOk == area, $"the {what} layered solid column baked at its own depth everywhere, under an idle batch nearer ({solidOk}/{area})");
        check.Expect(cut == area / 2 && holes == area / 2 && stray == 0,
                     $"the {what} layered masked column is cut by its checker and nothing else, its kept texels' low alpha dithering none away, under a masked batch past the cut blocks ({cut} drawn, {holes} holes, {stray} stray)");
        check.Expect(twinOk == area, $"the {what} layered content column with no twin baked solid, under a batch with no format ({twinOk}/{area})");
        check.Expect(blank == area, $"the {what} layered blended content column with no twin sat out ({blank}/{area} clear)");
        check.Expect(mirrored == side * side, $"the {what} layered second view baked the first mirrored into layer 1 ({mirrored}/{side * side})");
    }
}
