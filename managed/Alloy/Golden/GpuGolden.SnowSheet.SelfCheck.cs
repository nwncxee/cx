using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// The near snow surface's vertices over a ground made by hand (<see cref="AlloyRenderer.VkSnowSheetFixture"/>): the snow stands
/// as deep as it was asked to on open ground and never deeper than its cap, every vertex that shows snow is on the ground or on
/// the block beside it and not between the two, and there is none under the roof, over the block's edge, on a bag, a rune or a spell's
/// mark, on water or at the rim of the grids. Blood that lies under it shows on top of it.
/// </summary>
internal static partial class GpuGolden
{
    private const int SheetVerts = 127;
    /// <summary>The snow asked for, and how deep it stands on open ground.</summary>
    private const float SheetFullM = 0.1f, SheetOpenM = SheetFullM * AlloyRenderer.SheetFixtureLies;

    private static void SnowSheetSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        // Given level ground with a block, a roof, a bag, a rune, a spell's mark and a pond, under a fall that leans
        // When Alloy works out the near surface over ten centimetres of snow
        // Then it stands over the open ground as deep as it lies there, and is gone wherever it must not be
        AlloyRenderer.SheetFixtureFrame? f = AlloyRenderer.VkSnowSheetFixture(vk, log, SheetFullM, out string why);
        check.Expect(f != null, $"snow surface golden: the fixture recorded ({why})");
        if (f == null) return;
        int shown = 0, between = 0, roof = 0, edge = 0, thing = 0, rim = 0;
        float open = 0f, block = 0f, cap = 0f;
        for (int grid = 0; grid < 2; grid++)
        {
            Vector4 at = f[grid, SheetVerts];
            for (int y = 0; y < SheetVerts; y++)
            for (int x = 0; x < SheetVerts; x++)
            {
                int col = grid * SheetVerts + x;
                Vector4 s = f[col, y];
                if (s.Y <= 0f) continue;
                var p = new Vector2(at.X + x * at.Z, at.Y + y * at.Z);
                shown++;
                cap = MathF.Max(cap, s.Y);
                bool up = MathF.Abs(s.X - AlloyRenderer.SheetFixtureBlockZ) < 2e-3f;
                if (!up && MathF.Abs(s.X) > 2e-3f) between++;
                if (p.Y > AlloyRenderer.SheetFixtureRoofY) roof++;
                // the block stands where the fall that strikes it comes from, which is off to the side of where the map has it
                if (up && p.X < AlloyRenderer.SheetFixtureBlockX - AlloyRenderer.SheetFixtureLean * AlloyRenderer.SheetFixtureBlockZ + at.Z) edge++;
                var bag = new Vector2(AlloyRenderer.SheetFixtureBag.X, AlloyRenderer.SheetFixtureBag.Y);
                if (Vector2.Distance(p, bag) < AlloyRenderer.SheetFixtureBag.W || In(p, AlloyRenderer.SheetFixturePond)
                    || In(p, AlloyRenderer.SheetFixtureRune) || In(p, AlloyRenderer.SheetFixtureSpell)) thing++;
                if (grid == 1 && (x is < 2 or > SheetVerts - 3 || y is < 2 or > SheetVerts - 3)) rim++;
                if (grid == 0 && Vector2.Distance(p, new Vector2(16f, 16f)) < 0.5f) open = MathF.Max(open, MathF.Abs(s.Y - SheetOpenM));
                if (up) block = MathF.Max(block, s.Y);
            }
        }
        log.Always($"GpuGolden: near snow surface {shown} vertices with snow, {cap:F4} m at most, {block:F4} m on the block");
        check.Expect(shown > 4000 && open < 2e-3f, $"snow surface golden: open ground stands {SheetOpenM} m deep ({shown} vertices, off by {open:F4} m)");
        check.Expect(block > 0.05f, $"snow surface golden: the top of the block has snow of its own ({block:F4} m)");
        check.Expect(between == 0, $"snow surface golden: {between} vertices hang between the ground and the block");
        check.Expect(roof == 0, $"snow surface golden: {roof} vertices show snow at the roof");
        check.Expect(edge == 0, $"snow surface golden: {edge} vertices show snow over the block's edge");
        check.Expect(thing == 0, $"snow surface golden: {thing} vertices show snow on the bag, the rune, the spell's mark or the water");
        check.Expect(rim == 0, $"snow surface golden: {rim} vertices end in the air at the grid's rim");

        SheetDrawn(check, f, log);
        SheetSpilt(vk, check, f, log);

        // Given snow four times as deep
        // When Alloy works it out again
        // Then it stands at the cap
        f = AlloyRenderer.VkSnowSheetFixture(vk, log, 0.4f, out why);
        float most = 0f;
        if (f != null)
            for (int y = 0; y < SheetVerts; y++)
            for (int x = 0; x < 2 * SheetVerts; x++) most = MathF.Max(most, f[x, y].Y);
        check.Expect(MathF.Abs(most - 0.25f) < 1e-4f, $"snow surface golden: 0.4 m of snow stands 0.25 m ({most:F4} m; {why})");

        static bool In(Vector2 p, Vector4 box) => p.X > box.X && p.Y > box.Y && p.X < box.Z && p.Y < box.W;
    }

    /// <summary>What <paramref name="f"/> shows at the focus, with blood spilled on the ground under it.</summary>
    private static void SheetSpilt(VkBackend vk, Checker check, AlloyRenderer.SheetFixtureFrame f, ExtenderLog log)
    {
        // Given blood on the ground, and centimetres of snow standing over it
        // When Alloy draws the snow
        // Then it is red on top
        AlloyRenderer.SheetFixtureFrame? red = AlloyRenderer.VkSnowSheetFixture(vk, log, SheetFullM, out string why, SheetOpenM);
        const int mid = AlloyRenderer.WorldFixtureSide / 2 * (AlloyRenderer.WorldFixtureSide + 1);
        float was = Green(f.Lanes[mid].G1X), now = red == null ? 1f : Green(red.Lanes[mid].G1X);
        log.Always($"GpuGolden: near snow surface gives back {was:F2} of green against red, {now:F2} under blood");
        check.Expect(was > 0.8f && now < 0.5f, $"snow surface golden: blood shows on the snow over it (green against red {was:F2}, then {now:F2}; {why})");

        // the light the surface gives back, three mantissas of nine bits that share an exponent
        static float Green(uint word) => (word >> 9 & 511u) / MathF.Max(word & 511u, 1f);
    }

    /// <summary>The surface drawn from straight above: the prepass's depth and the G-buffer's record agree on where it is, both have
    /// it at the height its vertices stand at, and the record is a lit surface's that faces up.</summary>
    private static void SheetDrawn(Checker check, AlloyRenderer.SheetFixtureFrame f, ExtenderLog log)
    {
        const int side = AlloyRenderer.WorldFixtureSide;
        int drawn = 0, apart = 0, dark = 0;
        for (int i = 0; i < f.Depth.Length; i++)
        {
            bool laid = f.Depth[i] > WorldDepth.Clear, lit = (f.Lanes[i].G0X & 1u) != 0;
            if (laid) drawn++;
            if (laid != lit) apart++;
            if (lit && f.Lanes[i].G1X == 0) dark++;
        }
        int mid = side / 2 * side + side / 2;
        Vector4 clip = Vector4.Transform(new Vector4(16f, 16f, SheetOpenM, 1f), f.Vp);
        float far = (float)BitConverter.UInt16BitsToHalf((ushort)f.Lanes[mid].G0Y), want = AlloyRenderer.SheetFixtureEyeZ - SheetOpenM;
        log.Always($"GpuGolden: near snow surface drawn over {drawn} pixels of {f.Depth.Length}, {far:F3} m from the camera at the focus");
        check.Expect(drawn > f.Depth.Length / 2, $"snow surface golden: the surface covers the open ground in view ({drawn} pixels)");
        check.Expect(apart == 0, $"snow surface golden: {apart} pixels have the surface's depth without its record, or the other way about");
        check.Expect(dark == 0, $"snow surface golden: {dark} pixels of snow take no light");
        check.Expect(MathF.Abs(f.Depth[mid] - clip.Z / clip.W) < 1e-4f && MathF.Abs(far - want) < 0.02f,
                     $"snow surface golden: the snow at the focus is drawn where it stands (depth {f.Depth[mid]}, want {clip.Z / clip.W}; {far} m, want {want})");
    }
}
