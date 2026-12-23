using System;
using System.Collections.Generic;
using System.Linq;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

internal static partial class GpuGolden
{
    private const int EngLayGroups = 256, EngLayHead = 6;

    /// <summary>The <c>CxEngine</c> block read back member by member in the layout this device has it in and in std140, which
    /// is the other's fallback, and what reading it costs in each. Turns red when the layout in force is not what the device
    /// enabled, or when the text, the staged bytes and the buffer's size do not agree on one. Oracle: the values staged, summed
    /// on the CPU. The times are logged and held to nothing.</summary>
    private static void EngineLayoutSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        check.Expect(VulkanToolchain.ScalarBlocks == vk.HasScalarBlocks,
            $"the engine block is scalar ({VulkanToolchain.ScalarBlocks}) just where the device enabled it ({vk.HasScalarBlocks})");

        var b = new EngineBlockPacked();
        b.Proj.M23 = 11f; b.ViewInv.M41 = 12f;
        b.Tail.Mouse.Y = 13; b.Tail.WindCount = 14; b.Tail.Frame = 15; b.Tail.WeatherDensity = 16f;
        double sum = 0;
        for (int i = 0; i < AlloyRenderer.MaxWindUniforms; i++)
        {
            b.Pos[i].Z = i; b.Radius[i] = i + 1; b.Duration[i] = i + 2; b.Intensity[i] = i + 3; b.Remaining[i] = i + 4;
            sum += (i + 1) * (i + 2.0 * (i + 1) + 3.0 * (i + 2) + 4.0 * (i + 3) + 5.0 * (i + 4));
        }
        // each invocation walks the lanes from a place of its own, so none of it is one value for the whole dispatch
        string src = Version + "layout(local_size_x = 64) in;\n" + ShaderSource.Get("cx_envblk.glsl") + CaseBlocks(1, 1) + $$"""
            void main()
            {
                uint g = gl_GlobalInvocationID.x;
                float s = 0.0;
                for (uint i = 0u; i < 128u; i++)
                {
                    uint j = (i + g) & 127u;
                    s += float(j + 1u) * (uWindPos[j].z + 2.0 * uWindRadius[j] + 3.0 * uWindDuration[j] + 4.0 * uWindIntensity[j] + 5.0 * uWindRemain[j]);
                }
                uOut[{{EngLayHead}} + g] = s;
                if (g != 0u) return;
                uOut[0] = uEngProj[1][2]; uOut[1] = uEngViewInv[3][0]; uOut[2] = float(uMouse.y);
                uOut[3] = float(uWindCount); uOut[4] = float(uSceneFrame); uOut[5] = uWeatherDensity;
            }
            """;

        bool was = VulkanToolchain.ScalarBlocks;
        bool[] layouts = vk.HasScalarBlocks ? [false, true] : [false];
        var made = new (PipelineId Pipe, BufferId Ubo, double Ms, int Frames, int Bytes)[layouts.Length];
        const int Outs = EngLayHead + 64 * EngLayGroups;
        BufferId outs = vk.CreateBuffer(new BufferDesc(Outs * sizeof(float), BufferUse.Storage | BufferUse.CopySrc, MemoryKind.Device, "golden engine layout out"));
        try
        {
            for (int l = 0; l < layouts.Length; l++)
            {
                VulkanToolchain.ScalarBlocks = layouts[l];
                string what = $"the engine block in {(layouts[l] ? "scalar" : "std140")} layout";
                VkProgramText t = RustHost.GlslCompute(src, new Dictionary<string, uint>());
                string why = t.Error ?? "";
                byte[]? spirv = t.Error != null ? null : VulkanToolchain.Compile(t.Cs, "golden engine layout", ShaderStage.Compute, out why);
                check.Expect(spirv != null, $"{what}: the stage compiles ({why})");
                if (spirv == null) return;
                ref var m = ref made[l];
                m.Bytes = AlloyRenderer.EngineBytes;
                m.Pipe = vk.CreateCompute(spirv, "golden engine layout");
                m.Ubo = vk.CreateBuffer(new BufferDesc(m.Bytes, BufferUse.Uniform | BufferUse.CopyDst, MemoryKind.Device, "golden engine layout block"));
                float[]? got = !m.Pipe.IsNull && EngineBlockUpload(vk, m.Ubo, in b)
                    ? RunCases(vk, log, m.Pipe, EngLayGroups, [0f], Outs, "golden engine layout", ubos: [new BufferBinding(UboSlots.Engine, m.Ubo)]) : null;
                check.Expect(got != null && got.AsSpan(0, EngLayHead).SequenceEqual([11f, 12f, 13f, 14f, 15f, 16f]) && got.Skip(EngLayHead).All(v => v == (float)sum),
                    $"{what}: a stage reads what was staged ({(got == null ? "it did not run" : string.Join(' ', got.Take(EngLayHead + 1)))}, want 11 to 16 and {sum})");
            }
            // turn about, so that a clock that climbs meanwhile favours neither
            bool timed = vk.TimeFrame;
            for (int round = 0; round < 8; round++)
                for (int l = 0; l < layouts.Length; l++)
                {
                    vk.TakeGpuMs(out _);
                    vk.TimeFrame = true;
                    for (int i = 0; i < 4; i++) { EngLayFrame(vk, log, made[l].Pipe, made[l].Ubo, outs); vk.FrameTimed(); vk.WaitSubmitted(); }
                    vk.TimeFrame = timed;
                    double ms = vk.TakeGpuMs(out int n);
                    if (round == 0) continue;   // the first is the pipelines' own warming
                    made[l].Ms += ms * n; made[l].Frames += n;
                }
            for (int l = 0; l < layouts.Length; l++)
                log.Always(FormattableString.Invariant($"GpuGolden: the engine block in {(layouts[l] ? "scalar" : "std140")} layout, {made[l].Bytes} B: {made[l].Ms / Math.Max(made[l].Frames, 1):F4} ms GPU a dispatch over {made[l].Frames}")
                         + (layouts[l] == was ? " (the one in force)" : ""));
        }
        finally
        {
            VulkanToolchain.ScalarBlocks = was;
            foreach (var m in made) { vk.Destroy(m.Pipe); vk.Destroy(m.Ubo); }
            vk.Destroy(outs);
        }
    }

    private static void EngLayFrame(VkBackend vk, ExtenderLog log, PipelineId pipe, BufferId ubo, BufferId outs)
    {
        var cl = new CommandList("golden engine layout", 1 << 12, log);
        cl.SetPipeline(pipe);
        cl.BindSet(0, new BindSet([new BufferBinding(UboSlots.Engine, ubo)], [new BufferBinding(SsboSlots.GoldenOut, outs)], default, default));
        cl.Dispatch(EngLayGroups);
        vk.Submit(cl);
    }
}
