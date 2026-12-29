using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// A texture index past what the device seats reads the empty texture, one inside reads its texture, and the
/// map-slot stand-in (<see cref="OwnedTextures.NullTid"/>) reads opaque black <c>(0, 0, 0, 1)</c> so custom shaders
/// sampling an unset or missing map's alpha (e.g. <c>fs_plt_hair</c>) do not discard the whole part. Oracle: a white
/// texel uploaded here by hand, the backend's zero texel, and OpenGL's unbound <c>GL_TEXTURE_2D</c> sample.
/// </summary>
internal static partial class GpuGolden
{
    private const string BindlessPastCs = """
        #version 460 core
        #extension GL_ARB_bindless_texture : require
        layout(local_size_x = 1) in;
        """;

    private const string BindlessPastBody = """
        void main()
        {
            vec4 inside = textureLod(sampler2D(uvec2(floatBitsToUint(uIn[0]), 0u)), vec2(0.5), 0.0);
            vec4 past = textureLod(sampler2D(uvec2(floatBitsToUint(uIn[1]), 0u)), vec2(0.5), 0.0);
            vec4 mapNull = textureLod(sampler2D(uvec2(floatBitsToUint(uIn[2]), 0u)), vec2(0.5), 0.0);
            for (int i = 0; i < 4; i++) { uOut[i] = inside[i]; uOut[4 + i] = past[i]; uOut[8 + i] = mapNull[i]; }
        }
        """;

    private static void BindlessPastSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        ImageId white = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, 1, 1, 1, 1, 1, 1, ImageUse.Sampled | ImageUse.CopyDst, "golden bindless white"));
        bool up = !white.IsNull && vk.Upload(white, 0, 0, [255, 255, 255, 255]);
        BindlessHandle h = up ? vk.Bindless(white, default) : default;
        VkProgramText t = RustHost.GlslCompute(BindlessPastCs + "\n" + CaseBlocks(3, 12) + BindlessPastBody, new Dictionary<string, uint>());
        check.Expect(t.Error == null, $"the bindless golden translates ({t.Error})");
        PipelineId pipe = t.Error == null ? vk.CreateCompute(t.Cs, "golden bindless past") : default;
        VkTextures.DeviceForCheck(vk);
        OwnedTextures.ContextLost();
        try
        {
            int nullTid = OwnedTextures.StandInTidOn(vk, StandIn.Black);
            uint nullIdx = nullTid > 0 ? VkTextures.Index(nullTid) : 0u;
            check.Expect(nullTid > 0 && OwnedTextures.StandInName(StandIn.Black) == nullTid && nullIdx != 0,
                         $"OwnedTextures.NullTid did not mint a bindless map stand-in (tid={nullTid}, idx={nullIdx})");
            // Given a texture index past what the GPU seats and the map-slot stand-in NullTid
            // When a stage samples them
            // Then both read opaque black (0, 0, 0, 1) matching OpenGL's unbound GL_TEXTURE_2D
            float[]? got = pipe.IsNull || h.Value == 0 || nullIdx == 0 ? null
                         : RunCases(vk, log, pipe, 1,
                                    [BitConverter.UInt32BitsToSingle((uint)h.Value),
                                     BitConverter.UInt32BitsToSingle(vk.BindlessCap + 7),
                                     BitConverter.UInt32BitsToSingle(nullIdx)],
                                    12, "golden bindless past");
            check.Expect(got != null, "the bindless golden's texture, pipeline or readback was refused (logged above)");
            if (got != null)
            {
                check.Expect(got[0] == 1 && got[1] == 1 && got[2] == 1 && got[3] == 1, $"an index inside the table reads its white texel ({got[0]}, {got[1]}, {got[2]}, {got[3]})");
                check.Expect(got[4] == 0 && got[5] == 0 && got[6] == 0 && got[7] == 1, $"an index past the table reads the zero texel, opaque black ({got[4]}, {got[5]}, {got[6]}, {got[7]})");
                check.Expect(got[8] == 0 && got[9] == 0 && got[10] == 0 && got[11] == 1,
                             $"OwnedTextures.NullTid did not sample opaque black (0, 0, 0, 1) ({got[8]}, {got[9]}, {got[10]}, {got[11]})");
            }
            if (nullTid > 0) VkTextures.Forget((uint)nullTid);
        }
        finally
        {
            OwnedTextures.ContextLost();
            VkTextures.DeviceForCheck(null);
            if (h.Value != 0) vk.Unbind(h);
            vk.Destroy(pipe); vk.Destroy(white);
        }
    }
}
