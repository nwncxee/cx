using System;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// A pipeline library's lifetime: Vulkan keeps a library in use for as long as a pipeline linked from it is, so the
/// libraries of a pipeline whose stages were destroyed stay until the pipeline goes. NVIDIA's Linux driver faults
/// binding such a pipeline otherwise. Oracle: the backend's own count of the libraries a pipeline holds, and the
/// fixture's answer worked by hand before and after the stages go.
/// </summary>
internal static partial class GpuGolden
{
    private static void PipelineLibraryLifetimeSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        if (!vk.Libraries) { check.Skip("this device has no graphics pipeline library: a library's lifetime cannot be checked here"); return; }
        if (!BlendStages(vk, log, out ShaderId vs, out ShaderId fs)) { check.Expect(false, "the library lifetime golden's stages were refused (logged above)"); return; }
        bool held = vk.UnderHold;
        vk.UnderHold = false;
        PipelineId pipe = BlendPipeline(vk, vs, fs, "golden library lifetime", Format.Rgba16F, BlendFactor.One, BlendFactor.One);
        check.Expect(!pipe.IsNull, "the library lifetime golden's pipeline was refused (logged above)");
        if (pipe.IsNull) { vk.Destroy(vs); vk.Destroy(fs); vk.UnderHold = held; return; }
        float before = BlendRed(vk, log, pipe, Format.Rgba16F, "golden library lifetime");
        // the stages go while the pipeline, linked and then optimised from their libraries, stays
        vk.Destroy(vs); vk.Destroy(fs);
        check.Expect(vk.LibrariesHeldBy(pipe) == 4, $"a linked pipeline whose stages were destroyed still holds its 4 libraries: {vk.LibrariesHeldBy(pipe)}");
        int waited = 0;
        while (!vk.Optimised(pipe) && waited < OptimisedWaitMs)
        {
            vk.SwapOptimised();
            if (vk.Optimised(pipe)) break;
            BlockingWait.Sleep(5, "the library lifetime golden waits for the worker's optimised pipeline");
            waited += 5;
        }
        check.Expect(vk.Optimised(pipe), $"the worker's optimised pipeline took over within {OptimisedWaitMs} ms");
        check.Expect(vk.LibrariesHeldBy(pipe) == 4, $"...and the optimised pipeline holds the same 4 libraries: {vk.LibrariesHeldBy(pipe)}");
        float after = BlendRed(vk, log, pipe, Format.Rgba16F, "golden library lifetime");
        check.Expect(MathF.Abs(before - 0.75f) < 1e-3f && after == before,
            $"the pipeline draws the same without its stages: {after} after, {before} before, by hand 0.75 (one plus one)");
        int alive = vk.LibrariesAlive;
        vk.Destroy(pipe);
        check.Expect(vk.LibrariesAlive == alive - 2,
            $"the two stage libraries go with the last pipeline linked from them: {vk.LibrariesAlive} alive, {alive} before");
        vk.UnderHold = held;
    }
}
