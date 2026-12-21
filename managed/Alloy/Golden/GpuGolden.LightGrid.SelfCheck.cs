using System;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// The light grid's froxel build (<c>cx_alloy::light_grid</c>) under the deferred walk. Oracles: the rig's own
/// build of the same stage, dispatched by hand as the C# pass recorded it, for the same frame; and the deferred
/// walk's recorded frames, golden data, for the grid's table alone.
/// </summary>
internal static partial class GpuGolden
{
    private static void LightGridSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        // Given a stone wall lit by 40 overlapping lamps of mixed colours and reach, 8 of them casting shadows
        // When the light grid builds the froxel table the walk reads
        // Then every pixel matches the frame the hand-recorded build gives
        float[]? own = DwFrame(vk, check, log, DwWall(), "light grid: the wall over the rig's own build");
        DeferredRigScene wall = DwWall();
        wall.RustGrid = true;
        float[]? grid = DwFrame(vk, check, log, wall, "light grid: the wall over the grid's build");
        if (own != null && grid != null) LgSame(check, log, own, grid);

        // Given the table the grid kept from that frame
        // When the next frame builds over it
        // Then the walk still draws the recorded wall
        DeferredRigScene again = DwWall();
        again.RustGrid = true;
        DwMatch(vk, check, log, "wall", again, "E3 stone wall under 40 lamps, over the table the light grid kept");

        // Given 130 lamps all reaching one patch of floor
        // When the light grid builds the table
        // Then no lamp that the recording lights there goes dark
        DeferredRigScene crowd = DwCrowd();
        crowd.RustGrid = true;
        DwMatch(vk, check, log, "crowd", crowd, "E7 130 lamps on one patch, the light grid's table", brighter: true);

        AlloyRenderer.RigGridRelease(vk);
    }

    /// <summary>Every colour channel of <paramref name="grid"/> within the deferred walk goldens' bound of
    /// <paramref name="own"/>: the lists' order is the atomics', so the sums may round apart.</summary>
    private static void LgSame(Checker check, ExtenderLog log, float[] own, float[] grid)
    {
        int bad = 0, lit = 0;
        float worst = 0f;
        for (int i = 0; i < own.Length; i++)
        {
            if ((i & 3) == 3) continue;
            if (own[i] > DwAbs) lit++;
            float tol = DwRel * MathF.Max(MathF.Abs(own[i]), MathF.Abs(grid[i])) + DwAbs;
            if (MathF.Abs(own[i] - grid[i]) <= tol) continue;
            bad++;
            worst = MathF.Max(worst, MathF.Abs(own[i] - grid[i]));
        }
        log.Info($"GpuGolden: light grid, {bad} channel(s) off the rig's own build, worst {worst:G4}, {lit} lit");
        check.Expect(lit > own.Length / 8, $"light grid: the wall is lit ({lit} channel(s)), so the comparison means something");
        check.Expect(bad == 0, $"light grid: {bad} channel(s) off the frame the hand-recorded build gives, worst {worst:G4}");
    }
}
