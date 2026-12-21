using System;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// The particle pass's groups through the world pass's particle kinds (<see cref="AlloyRenderer.VkPartFixture"/>): a
/// punch-through group, two blended groups and an additive one, each a direct plain batch over the record and order
/// buffers with its own loose block, cut and cull. Across the band they cover, the scene layer must show the solid
/// punch-through quad (and its depth) over the blended quad behind it, nothing where the punch-through quad falls under
/// its cut, the blended quad by its alpha where nothing nearer stands, and only the front face of the culling group; the
/// glow layer the additive quad added by its alpha wherever the punch-through quad does not hide it; the reactive mask
/// every layer's share stacked; the velocity target the last quad the scene depth kept. Above the band nothing is touched.
/// Every target matched the C# particle recording (its side list, a pipeline per class) bit for bit before the particles
/// stopped recording through it.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>One column run of the fixture's band: what each target must hold there. HDR, velocity and glow are the
    /// targets' words, red lowest.</summary>
    private readonly record struct ParticlePassRun(int X0, int X1, string What, ulong Hdr, float Depth, uint Vel, uint Glow, byte React);

    private static readonly ParticlePassRun[] ParticlePassRuns =
    [
        new(0, 8, "the punch-through quad over the quads behind it", 0x3c00_0000_0000_3c00UL, 0.3f, 0x0000_3c00u, 0u, 255),
        new(8, 12, "the blended quad under the additive one", 0x3400_3400_0000_0000UL, 0f, 0x3c00_3c00u, 0x3f00_7f7fu, 191),
        new(12, 16, "the cut quad, leaving the additive one alone", 0UL, 0f, 0x3c00_3c00u, 0x3f00_7f7fu, 127),
        new(16, 24, "the culling group's front face", 0x3400_3800_0000_3800UL, 0f, 0x0000_3c00u, 0u, 127),
        new(24, 32, "the culling group's back face, culled", 0UL, 0f, 0u, 0u, 0),
    ];

    private static void ParticlePassSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        // Given smoke, sparks and leaves in front of the camera
        // When Alloy draws the particles and writes their motion
        // Then they look, glow and move as they did when the extender recorded them in C#
        AlloyRenderer.PartFixtureFrame? f = AlloyRenderer.VkPartFixture(vk, log, out string why);
        check.Expect(f != null, $"particle golden: the fixture recorded through the world pass ({why})");
        if (f == null) return;
        const int side = AlloyRenderer.PartFixtureSide;
        foreach (ParticlePassRun r in ParticlePassRuns)
        {
            int bad = 0;
            string first = "";
            for (int y = side / 4 + 1; y < side * 3 / 4 - 1; y++)
                for (int x = r.X0; x < r.X1; x++)
                {
                    int i = y * side + x;
                    if (f.Hdr[i] == r.Hdr && MathF.Abs(f.Depth[i] - r.Depth) < 1e-6f && f.Vel[i] == r.Vel && f.Glow[i] == r.Glow
                        && f.React[i] == r.React) continue;
                    if (bad++ == 0)
                        first = $"({x}, {y}): hdr {f.Hdr[i]:x16}, depth {f.Depth[i]}, velocity {f.Vel[i]:x8}, glow {f.Glow[i]:x8}, "
                              + $"reactive {f.React[i]}";
                }
            check.Expect(bad == 0, $"particle golden: {bad} pixels of {r.What} are wrong, first {first}; want hdr {r.Hdr:x16}, "
                                 + $"depth {r.Depth}, velocity {r.Vel:x8}, glow {r.Glow:x8}, reactive {r.React}");
        }
        int touched = 0;
        for (int i = 0; i < side * (side / 4 - 1); i++)
            if (f.Hdr[i] != 0 || f.Depth[i] != 0f || f.Vel[i] != 0 || f.Glow[i] != 0 || f.React[i] != 0) touched++;
        check.Expect(touched == 0, $"particle golden: {touched} pixels above the band were drawn");
    }
}
