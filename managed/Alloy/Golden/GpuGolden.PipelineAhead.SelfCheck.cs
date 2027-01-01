using System;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Pipelines asked for ahead of their draw: a worker compiles a stage once, and from then on a pipeline of it is there at the
/// first ask, whatever it draws into. Built whole by a worker instead, the second would be asked for again while the driver
/// compiles the same stage anew, seconds for a lit one. Oracle: what the backend answers to a single ask, its count of the
/// libraries a pipeline holds, and the fixture's answers worked by hand.
/// </summary>
internal static partial class GpuGolden
{
    private static void PipelineAheadSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        if (!vk.Libraries) { check.Skip("this device has no graphics pipeline library: a pipeline asked for ahead is built whole here"); return; }
        if (!BlendStages(vk, log, out ShaderId vs, out ShaderId fs)) { check.Expect(false, "the ahead golden's stages were refused (logged above)"); return; }
        bool held = vk.UnderHold;
        vk.UnderHold = false;
        vk.PipelinePeriod();
        PipelineDesc plus = BlendDesc(vs, fs, "golden ahead", Format.Rgba16F, BlendFactor.One, BlendFactor.One),
                     over = BlendDesc(vs, fs, "golden ahead", Format.Rgba8, BlendFactor.SrcAlpha, BlendFactor.OneMinusSrcAlpha);
        VkStatus early = vk.CreatePipelineAsync(plus, out PipelineId first), beside = vk.CreatePipelineAsync(over, out PipelineId second);
        check.Expect(early == VkStatus.NotYet && first.IsNull, $"no pipeline is linked before a worker has compiled the stages: {early}");
        // the worker may be done with them between the two asks; what comes then is linked from its parts, which the count of the frame's own below says
        check.Expect(beside == (second.IsNull ? VkStatus.NotYet : VkStatus.Ok), $"the other, asked for beside it, comes when they are there and not before: {beside}");
        if (!second.IsNull) vk.Destroy(second);
        for (int i = 0; i < 2000 && vk.CreatePipelineAsync(plus, out first).AskAgain(); i++)
            BlockingWait.Sleep(5, "the ahead golden waits for the worker's parts");
        VkStatus then = vk.CreatePipelineAsync(over, out second);
        check.Expect(!first.IsNull && then == VkStatus.Ok, $"the first pipeline comes, and with it one into other targets, blended another way, at one ask: {then}");
        check.Expect(vk.LibrariesHeldBy(first) == 4 && vk.LibrariesHeldBy(second) == 4,
            $"both are linked from the worker's libraries: {vk.LibrariesHeldBy(first)} and {vk.LibrariesHeldBy(second)} held, 4 each");
        string line = vk.PipelinePeriod();
        check.Expect(TallyCount(line) == 0, $"the frame built neither: \"{line}\"");
        float sum = BlendRed(vk, log, first, Format.Rgba16F, "golden ahead sum"), mix = BlendRed(vk, log, second, Format.Rgba8, "golden ahead mix");
        check.Expect(MathF.Abs(sum - 0.75f) < 1e-3f && MathF.Abs(mix - 0.375f) < 1.5f / 255,
            $"they draw {sum} and {mix}, by hand 0.75 (one plus one) and 0.375 (half of 0.5 over half of 0.25)");
        vk.Destroy(first); vk.Destroy(second); vk.Destroy(vs); vk.Destroy(fs);
        vk.UnderHold = held;
    }
}
