using System;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// The world pass (pass 40) against its own invariants: the fixture scene of <see cref="AlloyRenderer.VkWorldFixture"/>
/// -- opaque, keyhole, cutout, coverage-tail and split-wash batches -- recorded through the depth prepass and the
/// G-buffer pass off the frame's draw order and off cull-shaped indirect lists, which must agree bit for bit on the
/// scene depth and on every G-buffer lane and vis-ID the scene covers, draw every batch, skip none, and show the
/// cutout's holes and the overlap's nearer quad. Both recordings matched VkBatch's C# body bit for bit before it
/// stopped recording these passes. The decal pass (the same pass, its decal kind) then takes the opaque pair as ground
/// decals on their own prepassed surfaces: both recordings must fill the layer over the pair and nowhere else, and
/// agree on it bit for bit; the layer and the passes before it matched VkBatch's C# decal recording bit for bit. Last
/// the mover sweep (its mover kind, from the sweep's own command buffer) draws the opaque pair and the cutout as movers
/// under a camera that moved: each must carry the parallax of its depth, the cutout none through its holes, the keyhole
/// batch none at all, both recordings bit for bit alike.
/// </summary>
internal static partial class GpuGolden
{
    private static void WorldPassSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        AlloyRenderer.WorldFixtureFrame?[]? rs = AlloyRenderer.VkWorldFixture(vk, log, [new(), new(Indirect: true)], out string why);
        check.Expect(rs != null, $"world golden: the fixture recorded ({why})");
        if (rs == null) return;
        WorldPassInvariants(check, rs[0]!, "direct");
        WorldPassInvariants(check, rs[1]!, "indirect");
        WorldPassSame(check, rs[0]!, rs[1]!, "direct", "indirect");
        WorldDecalInvariants(check, rs[0]!, "direct");
        WorldDecalInvariants(check, rs[1]!, "indirect");
        WorldDecalSame(check, rs[0]!, rs[1]!);
        WorldMoverInvariants(check, rs[0]!, "direct");
        WorldMoverInvariants(check, rs[1]!, "indirect");
        WorldMoverSame(check, rs[0]!, rs[1]!);
    }

    /// <summary>The velocity a still surface at depth z shows when the camera moved: the camera stood
    /// <see cref="AlloyRenderer.WorldFixtureCameraWas"/> to the right, so the surface stood that far left of it, which
    /// at z's distance is a shift of that much over the half-width of the view there, in pixels.</summary>
    private static float WorldMoverParallax(float z)
        => -AlloyRenderer.WorldFixtureCameraWas / (10f - z) * 0.5f * AlloyRenderer.WorldFixtureSide;

    /// <summary>The mover sweep: its three movers drawn, the opaque pair's columns moving with their own parallax (the
    /// nearer quad more), the cutout's column moving on its solid texels and still through its holes (an EQUAL test
    /// against the depth behind them), and the keyhole batch, no mover, left at rest.</summary>
    private static void WorldMoverInvariants(Checker check, AlloyRenderer.WorldFixtureFrame f, string what)
    {
        const int side = AlloyRenderer.WorldFixtureSide;
        check.Expect(f.MoverDrawn == AlloyRenderer.WorldFixtureMovers.Length,
                     $"world golden {what}: the mover sweep drew its {AlloyRenderer.WorldFixtureMovers.Length} movers (drew {f.MoverDrawn})");
        int row = side / 2 * side;
        ReadOnlySpan<float> px = [-8f, -3.5f], pz = [0f, 2f];
        for (int k = 0; k < px.Length; k++)
        {
            System.Numerics.Vector2 v = f.Vel[row + WorldPassColumn(px[k], pz[k])];
            float want = WorldMoverParallax(pz[k]);
            check.Expect(MathF.Abs(v.X - want) < 0.01f && MathF.Abs(v.Y) < 0.01f,
                         $"world golden {what}: the {(k == 0 ? "far" : "near")} quad moves with its parallax ({v.X}, {v.Y}; want {want}, 0)");
        }
        System.Numerics.Vector2 still = f.Vel[row + WorldPassColumn(-0.5f, 0.5f)];
        check.Expect(still == System.Numerics.Vector2.Zero, $"world golden {what}: the keyhole batch is no mover ({still.X}, {still.Y})");
        int col = WorldPassColumn(1.75f, 1f), moving = 0, rest = 0, other = 0;
        float cut = WorldMoverParallax(1f);
        for (int at = col; at < f.Vel.Length; at += side)
        {
            System.Numerics.Vector2 v = f.Vel[at];
            if (v == System.Numerics.Vector2.Zero) rest++;
            else if (MathF.Abs(v.X - cut) < 0.01f && MathF.Abs(v.Y) < 0.01f) moving++;
            else other++;
        }
        check.Expect(moving > 0 && rest > 0 && other == 0,
                     $"world golden {what}: the cutout moves on its texels and not through its holes ({moving} moving, {rest} at rest, {other} else)");
    }

    private static void WorldMoverSame(Checker check, AlloyRenderer.WorldFixtureFrame a, AlloyRenderer.WorldFixtureFrame b)
    {
        int differ = 0;
        for (int i = 0; i < a.Vel.Length; i++)
            if (BitConverter.SingleToUInt32Bits(a.Vel[i].X) != BitConverter.SingleToUInt32Bits(b.Vel[i].X)
                || BitConverter.SingleToUInt32Bits(a.Vel[i].Y) != BitConverter.SingleToUInt32Bits(b.Vel[i].Y))
                differ++;
        check.Expect(differ == 0, $"world golden: direct and indirect mover velocities agree ({differ} pixels differ)");
    }

    /// <summary>The decal layer over the opaque pair: live, both draws drawn, a decal at each quad's column with its
    /// view depth (the far quad's deeper than the near one's), and none over the keyhole batch or the cutout.</summary>
    private static void WorldDecalInvariants(Checker check, AlloyRenderer.WorldFixtureFrame f, string what)
    {
        const int side = AlloyRenderer.WorldFixtureSide;
        check.Expect(f.DecalLive && f.DecalDrawn == 2, $"world golden {what}: the decal layer went live over both draws (live {f.DecalLive}, drawn {f.DecalDrawn})");
        if (!f.DecalLive) return;
        int row = side / 2 * side;
        int far = row + WorldPassColumn(-8f, 0f), near = row + WorldPassColumn(-3.5f, 2f);
        // the layer's alpha is what of the surface shows through, cleared to 1: an opaque decal leaves 0
        check.Expect(f.DecalA[far] < 0.01f && f.DecalA[near] < 0.01f,
                     $"world golden {what}: the layer covers both quads of the pair (alpha {f.DecalA[far]} far, {f.DecalA[near]} near)");
        check.Expect(f.DecalZ[near] > 0f && f.DecalZ[near] < f.DecalZ[far] && f.DecalZ[far] < DecalLayer.NoDecal,
                     $"world golden {what}: the surface pair holds each quad's view depth (near {f.DecalZ[near]}, far {f.DecalZ[far]})");
        ReadOnlySpan<float> ox = [-0.5f, 2.5f], oz = [0.5f, 1f];
        for (int k = 0; k < ox.Length; k++)
        {
            int at = row + WorldPassColumn(ox[k], oz[k]);
            check.Expect(f.DecalA[at] == 1f && f.DecalZ[at] == DecalLayer.NoDecal,
                         $"world golden {what}: no decal over batch {k + 1} (alpha {f.DecalA[at]}, depth {f.DecalZ[at]})");
        }
    }

    private static void WorldDecalSame(Checker check, AlloyRenderer.WorldFixtureFrame a, AlloyRenderer.WorldFixtureFrame b)
    {
        int differ = 0;
        for (int i = 0; i < a.DecalA.Length; i++)
            if (BitConverter.SingleToUInt32Bits(a.DecalA[i]) != BitConverter.SingleToUInt32Bits(b.DecalA[i])
                || BitConverter.SingleToUInt32Bits(a.DecalZ[i]) != BitConverter.SingleToUInt32Bits(b.DecalZ[i]))
                differ++;
        check.Expect(differ == 0, $"world golden: direct and indirect decal layers agree ({differ} pixels differ)");
    }

    /// <summary>The fixture's column for x at depth z: the camera at z = 10 with a 90 degree field of view.</summary>
    private static int WorldPassColumn(float x, float z)
        => (int)((x / (10f - z) * 0.5f + 0.5f) * AlloyRenderer.WorldFixtureSide);

    private static void WorldPassInvariants(Checker check, AlloyRenderer.WorldFixtureFrame f, string what)
    {
        const int side = AlloyRenderer.WorldFixtureSide;
        // the prepass draws the batches ahead of the coverage tail (four draws), the G-buffer pass all six
        check.Expect(f.Drawn == AlloyRenderer.WorldFixtureDrawN + 4 && f.Skipped == 0,
                     $"world golden {what}: every draw drawn, none skipped (drawn {f.Drawn}, skipped {f.Skipped})");
        // the plain and feature sweeps take the opaque and cut batches; the coverage tail (its edge is a coverage
        // mask, not a depth one) and the wash stay out of the prepass
        for (int g = 0; g < AlloyRenderer.WorldFixtureGroups; g++)
            check.Expect(f.Prepassed[g] == (g < AlloyRenderer.WorldFixtureA2c), $"world golden {what}: batch {g} prepassed is {f.Prepassed[g]}");
        // the overlap x -6..-5: the nearer quad (z 2) over the farther (z 0), both nearer than the clear
        ReadOnlySpan<float> mid = f.DepthRow(side / 2);
        float far = mid[WorldPassColumn(-8f, 0f)], near = mid[WorldPassColumn(-5.5f, 2f)];
        check.Expect(far > WorldDepth.Clear && near > far, $"world golden {what}: the nearer quad holds the overlap ({near} over {far})");
        // each batch's column: covered somewhere; the cutout's also open somewhere
        ReadOnlySpan<float> cx = [-3.5f, -0.5f, 2.5f, 5.5f, 8.25f], cz = [2f, 0.5f, 1f, 0.5f, 0f];
        for (int g = 0; g < cx.Length; g++)
        {
            int col = WorldPassColumn(cx[g], cz[g]), hit = 0;
            for (int y = 0; y < side; y++)
                if (f.DepthRow(y)[col] > WorldDepth.Clear) hit++;
            check.Expect(hit > 0, $"world golden {what}: batch {g} covers column {col} ({hit} px)");
            if (g == AlloyRenderer.WorldFixtureCutout)
                check.Expect(hit < side, $"world golden {what}: the cutout shows the clear through its holes ({hit} of {side} px covered)");
        }
    }

    /// <summary>Do two recordings agree: depth everywhere, and the HDR target, the G-buffer lanes and the vis-ID on every
    /// pixel the scene covers (the G-buffer loads as don't-care, so an uncovered pixel holds nothing either wrote).</summary>
    private static void WorldPassSame(Checker check, AlloyRenderer.WorldFixtureFrame a, AlloyRenderer.WorldFixtureFrame b, string an, string bn)
    {
        (int depth, int lane, int hdr, int first) = WorldPassDiffer(a, b);
        check.Expect(depth == 0 && lane == 0 && hdr == 0,
                     $"world golden: {an} and {bn} agree (pixels differing: depth {depth}, G-buffer or vis-ID {lane}, HDR {hdr}; first at {first})");
        check.Expect(a.Drawn == b.Drawn && a.Skipped == b.Skipped && a.Prepassed.AsSpan().SequenceEqual(b.Prepassed),
                     $"world golden: {an} and {bn} count alike (drawn {a.Drawn}/{b.Drawn}, skipped {a.Skipped}/{b.Skipped})");
    }

    /// <summary>The pixels in which two recordings differ by a bit: in depth, and where the scene covers them in the G-buffer's lanes or
    /// the vis-ID and in the HDR target; the first of them, or -1.</summary>
    private static (int Depth, int Lane, int Hdr, int First) WorldPassDiffer(AlloyRenderer.WorldFixtureFrame a, AlloyRenderer.WorldFixtureFrame b)
    {
        int depth = 0, lane = 0, hdr = 0, first = -1;
        for (int i = 0; i < a.Depth.Length; i++)
        {
            bool z = BitConverter.SingleToUInt32Bits(a.Depth[i]) != BitConverter.SingleToUInt32Bits(b.Depth[i]);
            bool covered = a.Depth[i] > WorldDepth.Clear, g = covered && a.Lanes[i] != b.Lanes[i], c = covered && a.Hdr[i] != b.Hdr[i];
            if (z) depth++;
            if (g) lane++;
            if (c) hdr++;
            if (first < 0 && (z || g || c)) first = i;
        }
        return (depth, lane, hdr, first);
    }
}
