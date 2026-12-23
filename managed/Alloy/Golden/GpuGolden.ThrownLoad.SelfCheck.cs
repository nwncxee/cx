using System;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

internal static partial class GpuGolden
{
    /// <summary>A load whose resource chain throws leaves nothing behind on the device: turns red when the pipeline or the program
    /// made before the exception came back is nobody's. Oracle: a freed place is the next one handed out.</summary>
    private static void ThrownLoadSelfCheck(VkBackend vk, Checker check)
    {
        const uint Place = 0xfffff;   // not-an-offset: the slot bits of a pipeline's id
        uint Owned() => SlotPrograms.Owned(vk, RustHost.PassSsr, RustHost.SsrSlotMip).Pipe & Place;
        uint OwnedOnce() { ProgLoaded p = SlotPrograms.Owned(vk, RustHost.PassSsr, RustHost.SsrSlotMip); vk.Destroy(new PipelineId(p.Pipe)); return p.Pipe & Place; }
        uint GotOnce() { ulong h = SlotPrograms.Get(vk, (uint)ProgId.SkyDome).Handle; RustHost.ProgFree(vk.Handle, h); return (uint)h; }
        bool Throws(Action load)
        {
            var saved = ShaderResource.FreshLooseOverride;
            ShaderResource.FreshLooseOverride = static (_, _) => throw new InvalidOperationException("self-check");
            try { load(); return false; }
            catch (InvalidOperationException) { return true; }
            finally { ShaderResource.FreshLooseOverride = saved; }
        }
        uint pipe = OwnedOnce(), program = GotOnce();
        check.Expect(pipe != 0 && program != 0, "the two programs load on this device");
        check.Expect(Throws(() => Owned()) && OwnedOnce() == pipe, "a pipeline made by a load that threw is destroyed");
        check.Expect(Throws(() => SlotPrograms.Get(vk, (uint)ProgId.SkyDome)) && GotOnce() == program, "a program made by a load that threw is freed");
    }
}
