using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The water cover golden's fixture: two water planes of the unit quad, one face-on and one turned away, laid
/// in the cover's own ordered table as <see cref="VkWaterCover"/> lays the frame's, and stamped by
/// <see cref="VkWaterCoverRecord"/> into layer 1 of a two-layer GL-depth array under a top-down orthographic cover
/// view, each layer cleared to its own depth first. Both layers are read back.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The fixture array's side, in texels, and the world units its view spans.</summary>
    internal const int WaterCoverFixtureSide = 16;

    /// <summary>The cover view: the eye at this height looking down -z, its near and far planes as distances.</summary>
    internal const float WaterCoverFixtureEye = 10f, WaterCoverFixtureNear = 1f, WaterCoverFixtureFar = 11f;

    /// <summary>What each layer is cleared to before the cover stamps layer <see cref="WaterCoverFixtureLayer"/>.</summary>
    internal static readonly float[] WaterCoverFixtureClear = [GlDepth.Clear, 0.85f];
    internal const int WaterCoverFixtureLayer = 1;

    /// <summary>The planes, in table order: x0..x1 at height z, the view's full height tall. The second runs x1 to x0,
    /// so the camera sees its back.</summary>
    internal static readonly (float X0, float X1, float Z)[] WaterCoverFixturePlan = [(-8f, 0f, 1f), (4f, -4f, 3f)];

    /// <summary>The first owned slot the fixture takes, clear of the world fixture's.</summary>
    private const int WaterCoverFixtureSlot = 1240;

    /// <summary>One recording: each layer's depth, row-major.</summary>
    internal sealed class WaterCoverFixtureFrame
    {
        public readonly float[][] Layers = [new float[WaterCoverFixtureSide * WaterCoverFixtureSide], new float[WaterCoverFixtureSide * WaterCoverFixtureSide]];
    }

    /// <summary>The fixture recorded twice, the second over the pipelines the first built; null (with
    /// <paramref name="why"/>) when a step was refused. The slots, the record cap and the arena are back when it returns.</summary>
    internal static WaterCoverFixtureFrame[]? VkWaterCoverFixture(VkBackend vk, ExtenderLog log, out string why)
    {
        why = "";
        const int side = WaterCoverFixtureSide, layers = 2;
        int n = WaterCoverFixturePlan.Length;
        if (_capturing) { why = "a capture is running"; return null; }
        int range = 0, capWas = _recOwnCap;
        var placed = new bool[n];
        BufferId rb = default;
        ImageId depth = default;
        try
        {
            if (!VkFixtureEnsure(vk, side, side, log) || !MeshArena.ResetForCheck()) { why = "the colour pass or the arena refused"; return null; }
            range = MeshArena.AcquireRaw(WorldFixtureContent, MeshArena.Fmt.Static, 4, WorldFixtureQuad(), WorldFixtureIdx, 6,
                                         null, 0, null, 0, Vector3.Zero, new Vector3(1f, 1f, 0f));
            if (range <= 0) { why = "the arena refused the quad"; return null; }
            MeshArena.VkPumpForCheck(vk);
            MeshArena.FakeResidentForCheck(MeshArena.Fmt.Static);
            if (!MeshArena.Draw(range, 0, out int baseVertex, out nint off, out int count, out _)) { why = "the quad did not publish"; return null; }

            VkWaterState w = _vkWater;
            if (w.Dev != vk) _vkWater = w = new VkWaterState { Dev = vk, View = w.View, Proj = w.Proj };
            if (w.CoverOrderSlot.Length < n)
            {
                w.CoverOrderSlot = new int[64]; w.CoverOrderCount = new int[64]; w.CoverOrderOff = new nint[64]; w.CoverOrderBase = new int[64];
            }
            _recOwnCap = Math.Max(_recOwnCap, WaterCoverFixtureSlot + n);
            for (int d = 0; d < n; d++)
            {
                (float x0, float x1, float z) = WaterCoverFixturePlan[d];
                Matrix4x4 model = Matrix4x4.CreateScale(x1 - x0, 24f, 1f) * Matrix4x4.CreateTranslation(x0, -12f, z);
                placed[d] = PlaceFixture(WaterCoverFixtureSlot + d, 0, d, model);
                if (!placed[d]) { why = $"slot {WaterCoverFixtureSlot + d} is taken"; return null; }
                WorldFixtureRecord(WaterCoverFixtureSlot + d, 0, model, 0);
                w.CoverOrderSlot[d] = WaterCoverFixtureSlot + d;
                w.CoverOrderCount[d] = count; w.CoverOrderOff[d] = off; w.CoverOrderBase[d] = baseVertex;
            }
            Span<int> fmtCount = stackalloc int[MeshArena.Formats];
            fmtCount[(int)MeshArena.Fmt.Static] = n;

            long px = (long)side * side;
            rb = vk.CreateBuffer(new BufferDesc(px * layers * sizeof(float), BufferUse.CopyDst, MemoryKind.Readback, "golden water cover readback"));
            depth = vk.CreateImage(new ImageDesc(ImageKind.Tex2DArray, Format.D32F, side, side, 1, 1, layers, 1,
                                                 ImageUse.DepthTarget | ImageUse.Sampled | ImageUse.CopySrc | ImageUse.CopyDst, "golden water cover"));
            if (rb.IsNull || depth.IsNull) { why = "the target or its readback was refused"; return null; }
            Matrix4x4 view = Matrix4x4.CreateLookAt(new Vector3(0f, 0f, WaterCoverFixtureEye), Vector3.Zero, Vector3.UnitY);
            // GL's orthographic projection: clip z runs -1 at the near plane to 1 at the far
            const float nr = WaterCoverFixtureNear, fr = WaterCoverFixtureFar;
            var proj = new Matrix4x4 { M11 = 2f / side, M22 = 2f / side, M33 = 2f / (nr - fr), M43 = (nr + fr) / (nr - fr), M44 = 1f };
            Matrix4x4 coverVp = view * proj;

            var frames = new WaterCoverFixtureFrame[2];
            for (int pass = 0; pass < frames.Length; pass++)
            {
                var f = new WaterCoverFixtureFrame();
                var cl = new CommandList("golden water cover frame", 1 << 21, log);
                if (!VkFixtureFrame(vk, cl)) { why = "the frame's uploads were refused"; return null; }
                for (int l = 0; l < layers; l++) cl.ClearDepthLayers(new ClearDepthCmd(depth, l, 1, WaterCoverFixtureClear[l]));
                if (!VkWaterCoverRecord(vk, cl, w, fmtCount, n, depth, WaterCoverFixtureLayer, side, in coverVp))
                {
                    why = "the cover's recording was refused";
                    return null;
                }
                for (int l = 0; l < layers; l++)
                    cl.CopyImageToBuffer(new CopyToBufferCmd(depth, new ImageRegion(0, 0, 0, l), side, side, rb, l * px * sizeof(float)));
                var bytes = new byte[px * layers * sizeof(float)];
                if (!vk.Submit(cl) || !vk.ReadBack(rb, bytes)) { why = "the recording or its readback was refused"; return null; }
                for (int l = 0; l < layers; l++)
                    MemoryMarshal.Cast<byte, float>(bytes.AsSpan((int)(l * px * sizeof(float)), (int)px * sizeof(float))).CopyTo(f.Layers[l]);
                frames[pass] = f;
            }
            return frames;
        }
        finally
        {
            _vkWorld.Collecting = false;
            vk.WaitSubmitted();
            vk.Destroy(rb); vk.Destroy(depth);
            for (int d = 0; d < n; d++)
                if (placed[d]) ClearFixture(WaterCoverFixtureSlot + d);
            _recOwnCap = capWas;
            if (range > 0) MeshArena.Release(range);
            MeshArena.FrameEdgeForCheck();
            MeshArena.VkForgetForCheck();
            MeshArena.ResetForCheck();
            _vkc.DirtyAll = true;
        }
    }
}
