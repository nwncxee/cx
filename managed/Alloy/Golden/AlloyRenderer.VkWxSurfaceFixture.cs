using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The weather surface golden's fixture: the surface maps' stages recorded the way the live frame records them,
/// over images of the fixture's own -- a two-layer sun array cleared to two depths, its second layer copied out and
/// filtered into the snow field, then the noise tile's top level and one ripple tile. The snow field, the noise tile and
/// the ripple tile are read back.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The fixture's cover map side, in texels; the snow field takes the same side.</summary>
    internal const int WxSurfaceFixtureSide = 64;

    /// <summary>What one recording wrote: the snow field (four floats a texel), the noise tile's top level and the ripple
    /// tile (half-float words).</summary>
    internal sealed class WxSurfaceFixtureFrame
    {
        public float[] Esm = [];
        public ulong[] Noise = [];
        public uint[] Ripple = [];
    }

    /// <summary>The fixture recorded with the surface stages. Null (with <paramref name="why"/>) when a step was
    /// refused.</summary>
    internal static WxSurfaceFixtureFrame? VkWxSurfaceFixture(VkBackend vk, ExtenderLog log, out string why)
    {
        why = "";
        const int n = WxSurfaceFixtureSide;
        if (_capturing) { why = "a capture is running"; return null; }
        var s = new VkWxSurfState { Dev = vk };
        ImageId sun = default;
        BufferId rb = default;
        try
        {
            if (!VkFixtureEnsure(vk, n, n, log)) { why = "the colour pass refused"; return null; }
            if (!VkWxsEnsure(vk, s, log)) { why = "a surface stage was refused"; return null; }
            int es = Weather.EsmSizeFor(n), nn = Weather.NoiseSizeVk, rs = Weather.RippleSizeVk;
            VkWxCoverImages(vk, s, n, es, ImageUse.CopySrc, log);
            sun = vk.CreateImage(new ImageDesc(ImageKind.Tex2DArray, Format.D32F, n, n, 1, 1, 2, 1,
                                               ImageUse.Sampled | ImageUse.DepthTarget | ImageUse.CopySrc | ImageUse.CopyDst,
                                               "golden weather sun array"));
            s.NoiseTex = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, nn, nn, 1, 1, 1, 1,
                                                      ImageUse.Sampled | ImageUse.Storage | ImageUse.CopySrc, "golden weather noise tile"));
            s.RipTex = VkWxImage(vk, Format.Rg16F, rs, ImageUse.Storage | ImageUse.CopySrc, "golden weather ripple tile");
            long esmBytes = (long)es * es * 16, noiseBytes = (long)nn * nn * 8, ripBytes = (long)rs * rs * 4;
            rb = vk.CreateBuffer(new BufferDesc(esmBytes + noiseBytes + ripBytes, BufferUse.CopyDst, MemoryKind.Readback,
                                                "golden weather surface readback"));
            if (sun.IsNull || s.CoverDepth.IsNull || s.Esm0.IsNull || s.NoiseTex.IsNull || s.RipTex.IsNull || rb.IsNull)
            {
                why = "a fixture resource was refused";
                return null;
            }
            var cl = new CommandList("golden weather surface", 1 << 16, log);
            if (!VkFixtureFrame(vk, cl)) { why = "the frame's uploads were refused"; return null; }
            cl.ClearDepthLayers(new ClearDepthCmd(sun, 0, 1, 0.25f));
            cl.ClearDepthLayers(new ClearDepthCmd(sun, 1, 1, 0.6f));
            if (!VkWxFilterRecord(cl, s, sun, 1, n, es) || !VkWxNoiseRecord(cl, s, nn) || !VkWxStep(cl, s, RustHost.WxSlotRipple, s.Rip!, Weather.Ripple(1f), s.RipTex, default, rs, rs)
                || !VkWxFlush(cl, s))
            {
                why = "the recording was refused";
                return null;
            }
            cl.CopyImageToBuffer(new CopyToBufferCmd(s.Esm1, new ImageRegion(0, 0, 0, 0), es, es, rb, 0));
            cl.CopyImageToBuffer(new CopyToBufferCmd(s.NoiseTex, new ImageRegion(0, 0, 0, 0), nn, nn, rb, esmBytes));
            cl.CopyImageToBuffer(new CopyToBufferCmd(s.RipTex, new ImageRegion(0, 0, 0, 0), rs, rs, rb, esmBytes + noiseBytes));
            var bytes = new byte[esmBytes + noiseBytes + ripBytes];
            if (!vk.Submit(cl)) { why = "the submit was refused"; return null; }
            if (!vk.ReadBack(rb, bytes)) { why = "the readback was refused"; return null; }
            return new WxSurfaceFixtureFrame
            {
                Esm = MemoryMarshal.Cast<byte, float>(bytes.AsSpan(0, (int)esmBytes)).ToArray(),
                Noise = MemoryMarshal.Cast<byte, ulong>(bytes.AsSpan((int)esmBytes, (int)noiseBytes)).ToArray(),
                Ripple = MemoryMarshal.Cast<byte, uint>(bytes.AsSpan((int)(esmBytes + noiseBytes), (int)ripBytes)).ToArray(),
            };
        }
        finally
        {
            vk.WaitSubmitted();
            vk.Destroy(sun); vk.Destroy(rb);
            VkWxsFixtureFree(vk, s);
            _vkc.DirtyAll = true;
        }
    }

    /// <summary>The fixture's own stages and maps.</summary>
    private static void VkWxsFixtureFree(VkBackend vk, VkWxSurfState s)
    {
        VkDefStageFree(vk, ref s.Scat);
        VkDefStageFree(vk, ref s.Int);
        VkDefStageFree(vk, ref s.Shel);
        VkDefStageFree(vk, ref s.Noise);
        VkDefStageFree(vk, ref s.Rip);
        VkDefStageFree(vk, ref s.SnowDn);
        VkDefStageFree(vk, ref s.SnowBlur);
        VkDefStageFree(vk, ref s.Clump);
        vk.Destroy(s.CoverDepth); vk.Destroy(s.Esm0); vk.Destroy(s.Esm1); vk.Destroy(s.NoiseTex); vk.Destroy(s.RipTex);
        vk.Destroy(s.Clamp); vk.Destroy(s.NearClamp); vk.Destroy(s.Tile); vk.Destroy(s.Print);
    }
}
