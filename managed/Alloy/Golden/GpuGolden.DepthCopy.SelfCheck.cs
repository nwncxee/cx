using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The scene depth's copy holds the depth that was drawn, bit for bit, when the copy follows a compute dispatch as
/// the frame's does (the colour cull runs just ahead of it). NVIDIA's driver left tiles of garbage in a copy into shared
/// memory there, which ambient occlusion showed as blocks on the ground. Oracle: the drawn image itself, each texel of both
/// sampled and compared in compute.</summary>
internal static partial class GpuGolden
{
    /// <summary>A size whose depth is small enough for the allocator to place among other images: a larger one gets
    /// memory of its own, where the fault never showed.</summary>
    private const int DepCopyW = 896, DepCopyH = 504;
    private const int DepCopyRounds = 3, DepCopyGroup = 8, DepCopyWalls = 12;

    /// <summary>What the compute stages write: the texels that differ, the texels a surface covers, and the word the
    /// dispatch ahead of the copy sets.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private readonly record struct DepCopyCount(uint Wrong, uint Drawn, uint Busy, uint Pad);

    private const string DepCopyFs = Version + "void main() { }\n";

    /// <summary>Any dispatch does; this one touches neither image.</summary>
    private const string DepCopyBusyCs = Version + """
        layout(local_size_x = 1) in;
        layout(std430, binding = 8) buffer CxReadbackOut { uint uOut[]; };
        void main() { uOut[2] = 1u; }
        """;

    private const string DepCopyCompareCs = Version + """
        layout(local_size_x = 8, local_size_y = 8) in;
        layout(binding = 0) uniform sampler2D uDrawn;
        layout(binding = 1) uniform sampler2D uCopied;
        layout(std430, binding = 8) buffer CxReadbackOut { uint uOut[]; };
        void main()
        {
            ivec2 p = ivec2(gl_GlobalInvocationID.xy);
            if (any(greaterThanEqual(p, textureSize(uDrawn, 0)))) return;
            float drawn = texelFetch(uDrawn, p, 0).r, copied = texelFetch(uCopied, p, 0).r;
            if (floatBitsToUint(drawn) != floatBitsToUint(copied)) atomicAdd(uOut[0], 1u);
            if (drawn > 0.0) atomicAdd(uOut[1], 1u);
        }
        """;

    private static void DepthCopySelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        byte[]? vs = VulkanToolchain.Compile(CopVs, "golden depth copy vs", ShaderStage.Vertex, out string vsErr);
        byte[]? fs = VulkanToolchain.Compile(DepCopyFs, "golden depth copy fs", ShaderStage.Fragment, out string fsErr);
        ShaderId v = vs == null ? default : vk.CreateShader(ShaderStage.Vertex, vs, "golden depth copy vs");
        ShaderId f = fs == null ? default : vk.CreateShader(ShaderStage.Fragment, fs, "golden depth copy fs");
        PipelineId draw = default;
        if (!v.IsNull && !f.IsNull)
        {
            var pd = new PipelineDesc
            {
                Vs = v, Fs = f, Topo = Topology.Triangles, Raster = new RasterState(CullMode.None),
                Depth = new DepthState(true, true, WorldDepth.NearerOrEqual), Label = "golden depth copy",
            };
            pd.Targets.Depth = Format.D32F;
            pd.Targets.Samples = 1;
            draw = vk.CreatePipeline(in pd);
        }
        PipelineId busy = vk.CreateCompute(DepCopyBusyCs, "golden depth copy busy");
        PipelineId compare = vk.CreateCompute(DepCopyCompareCs, "golden depth copy compare");
        try
        {
            check.Expect(!draw.IsNull && !busy.IsNull && !compare.IsNull, $"depth copy: the stages build for the device {vsErr}{fsErr}");
            if (draw.IsNull || busy.IsNull || compare.IsNull) return;
            // the scene's copy sits in memory it shares, the water's in an alias group's
            foreach ((string where, string? alias) in new[] { ("shared memory", (string?)null), ("an alias group", "golden depth copy lane") })
                DepCopyRun(vk, check, log, draw, busy, compare, where, alias);
        }
        finally
        {
            vk.Destroy(compare); vk.Destroy(busy); vk.Destroy(draw); vk.Destroy(f); vk.Destroy(v);
        }
    }

    /// <summary><see cref="DepCopyRounds"/> frames of a floor and walls drawn, a dispatch, and the copy into
    /// <paramref name="where"/>, each held to the drawn depth.</summary>
    private static void DepCopyRun(VkBackend vk, Checker check, ExtenderLog log, PipelineId draw, PipelineId busy, PipelineId compare,
                                   string where, string? alias)
    {
        const int W = DepCopyW, H = DepCopyH;
        ImageId drawn = PostImage(vk, Format.D32F, W, H, ImageUse.DepthTarget | ImageUse.Sampled | ImageUse.CopySrc, "golden depth copy drawn");
        ImageId copied = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.D32F, W, H, 1, 1, 1, 1,
                                                      ImageUse.DepthTarget | ImageUse.Sampled | ImageUse.CopyDst, "golden depth copy", alias));
        int bytes = Marshal.SizeOf<DepCopyCount>();
        BufferId count = vk.CreateBuffer(new BufferDesc(bytes, BufferUse.Storage | BufferUse.CopySrc | BufferUse.CopyDst, MemoryKind.Device, "golden depth copy count"));
        try
        {
            check.Expect(!drawn.IsNull && !copied.IsNull && !count.IsNull, $"depth copy: the images in {where} were made");
            if (drawn.IsNull || copied.IsNull || count.IsNull) return;
            var got = new byte[bytes];
            for (int round = 0; round < DepCopyRounds; round++)
            {
                var cl = new CommandList("golden depth copy", 1 << 14, log);
                cl.UpdateBuffer(count, 0, new byte[bytes]);
                DepCopyDraw(cl, draw, drawn, round);
                cl.SetPipeline(busy);
                cl.BindSet(0, new BindSet(default, [new BufferBinding(SsboSlots.ReadbackOut, count)], default, default));
                cl.Dispatch(1, 1);
                new DepthSnapshot().Take(cl, drawn, copied, W, H);
                cl.ReadImages([drawn, copied]);
                cl.SetPipeline(compare);
                cl.BindSet(0, new BindSet(default, [new BufferBinding(SsboSlots.ReadbackOut, count)],
                                          [new ImageBinding(0, drawn), new ImageBinding(1, copied)], default));
                cl.Dispatch((W + DepCopyGroup - 1) / DepCopyGroup, (H + DepCopyGroup - 1) / DepCopyGroup);
                bool ran = vk.Submit(cl) && vk.ReadBack(count, got);
                check.Expect(ran, $"depth copy: frame {round} into {where} was refused (logged above)");
                if (!ran) return;
                DepCopyCount n = MemoryMarshal.Read<DepCopyCount>(got);
                check.Expect(n.Busy == 1 && n.Drawn > W * H / 4, $"depth copy: frame {round} dispatched ahead of the copy and drew {n.Drawn} of {W * H} texels");
                check.Expect(n.Wrong == 0, $"depth copy: frame {round} into {where} holds the drawn depth, {n.Wrong} of {W * H} texels differ");
            }
        }
        finally
        {
            vk.Destroy(count); vk.Destroy(copied); vk.Destroy(drawn);
        }
    }

    /// <summary>A floor running away from the camera, with leaning walls on it: the depth a frame's prepass leaves.</summary>
    private static void DepCopyDraw(CommandList cl, PipelineId draw, ImageId depth, int round)
    {
        var eye = new Vector3(0f, round * 0.21f, 1.7f);
        Matrix4x4 view = Matrix4x4.CreateLookAt(eye, eye + new Vector3(0.1f, 1f, -0.12f), Vector3.UnitZ);
        Matrix4x4 vp = WorldDepth.Fold(view * Matrix4x4.CreatePerspectiveFieldOfView(1f, (float)DepCopyW / DepCopyH, 0.1f, 200f));
        cl.BeginRenderPass(new RenderPassDesc(default, new DepthAttachment(depth, 0, 0, LoadOp.Clear, StoreOp.Store, WorldDepth.Clear)));
        cl.SetViewport(0, 0, DepCopyW, DepCopyH);
        cl.SetScissor(0, 0, DepCopyW, DepCopyH);
        cl.SetPipeline(draw);
        for (int n = 0; n <= DepCopyWalls; n++)
        {
            CopPush push = n == 0
                ? new CopPush { Vp = vp, U = new(400f, 0f, 0f, -200f), V = new(0f, 400f, 0f, -200f) }
                : new CopPush { Vp = vp, U = new(0.9f, 0.3f * (n % 3), 0f, -6f + n), V = new(0.1f, 0.2f, 1.3f, 4f + n * 1.7f) };
            cl.PushConstants(0, MemoryMarshal.AsBytes(new ReadOnlySpan<CopPush>(in push)));
            cl.Draw(6);
        }
        cl.EndRenderPass();
    }
}
