using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

internal static partial class GpuGolden
{
    private const int WadeGoldN = 256;

    /// <summary>What one wading run left on the ripple clipmap: the tallest ripple, the densest foam, how far
    /// from the wader's path any visible foam lies, and the tallest ripple more than a metre up and down stream of
    /// where the current has carried the start point.</summary>
    private readonly record struct WadeResult(bool Ok, float MaxH, float MaxFoam, float FoamSpread, float UpH, float DownH);

    /// <summary>One texel of the ripple clipmap <c>uFlSim</c>, as <c>cx_flrip_cs</c> writes it.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct RipTexel
    {
        public Half H, Vh, Foam, Energy;
    }

    /// <summary>GPU golden running the shipped <c>cx_flrip_cs</c> on a calm 64 m pond with one creature wading
    /// knee-deep along +X at several speeds. A walk must ripple and lay no foam; a run must lay thin foam that
    /// stays on the path and is gone seconds after the runner stops (the pond is open water, where foam lasts longest); a sprint must lay more, and no speed may
    /// stack the wake past the bow hump. Ankle-deep, a runner's footfalls must still hit the water. In a river, the ring
    /// off a body dropped in and drifting with the current must stand as tall downstream as upstream. <paramref name="pond"/> is the block the Navier-Stokes golden builds.</summary>
    private static void FluidWadeCase(VkBackend vk, Checker check, ExtenderLog log, BufferId fluidUbo, BufferId impUbo,
                                      BufferId readBuf, ImageId obsImg, ImageId flowImg, ImageId zeroImg, ImageId velImg,
                                      SamplerId linearClamp, FluidBlock pond)
    {
        VkProgramText ripT = VkGlsl.TranslateCompute(ShaderSource.Get(FluidWater.ShdRipCs + ".glsl"), RustHost.ProgUnits(RustHost.ProgUnitsWorld));
        check.Expect(ripT.Error == null, $"FluidWade golden shader translates: {ripT.Error}");
        if (ripT.Error != null) return;

        const ImageUse simUse = ImageUse.Storage | ImageUse.Sampled | ImageUse.CopyDst | ImageUse.CopySrc;
        PipelineId ripPipe = vk.CreateCompute(ripT.Cs, "gold flrip");
        ImageId simA = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, WadeGoldN, WadeGoldN, 1, 1, 1, 1, simUse, "gold flrip sim a"));
        ImageId simB = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, WadeGoldN, WadeGoldN, 1, 1, 1, 1, simUse, "gold flrip sim b"));
        // Splashes are off, so the shader touches neither buffer; the pipeline still needs both bound.
        BufferId parts = vk.CreateBuffer(new BufferDesc(4096, BufferUse.Storage | BufferUse.CopyDst, MemoryKind.Device, "gold flrip parts"));
        BufferId cmd = vk.CreateBuffer(new BufferDesc(4096, BufferUse.Storage | BufferUse.CopyDst, MemoryKind.Device, "gold flrip cmd"));
        try
        {
            if (ripPipe.IsNull || simA.IsNull || simB.IsNull || parts.IsNull || cmd.IsNull)
            {
                check.Expect(false, "FluidWade golden GPU resources allocated");
                return;
            }
            int uboBytes = Marshal.SizeOf<FluidBlock>();
            const float dt = 1f / 60f, pathY = 32f, cell = 64f / WadeGoldN;

            WadeResult Run(float speed, int moveSteps, int restSteps, float feetZ = -0.6f, float current = 0f, float sink = 0f)
            {
                var uboArr = new byte[uboBytes];
                ImageId rd = simA, wr = simB;
                for (int step = 0; step < moveSteps + restSteps; step++)
                {
                    FluidBlock blk = pond;
                    blk.Time.Y = step * dt;
                    // A negative turbulence is river mode: the current runs whatever the basin's openness.
                    if (current > 0f) blk.River = new Vector4(current, 0f, -1f, 1f);
                    if (step < moveSteps)
                    {
                        blk.Counts.X = 1;
                        blk.MoverPos[0] = new Vector4(20f + speed * dt * step, pathY, feetZ, 0.42f);
                        blk.MoverVel[0] = new Vector4(speed, 0f, -sink, 1f);
                    }
                    MemoryMarshal.Write(uboArr, in blk);
                    var cl = new CommandList($"gold flrip step {step}", 1 << 14, log);
                    if (step == 0)
                    {
                        cl.ClearImage(simA);
                        cl.ClearImage(simB);
                        cl.ZeroBuffer(impUbo);
                        cl.ZeroBuffer(parts);
                        cl.ZeroBuffer(cmd);
                        cl.ReadImages([simA]);
                    }
                    cl.UpdateBuffer(fluidUbo, 0, uboArr);
                    Span<BufferBinding> ubos = stackalloc BufferBinding[4];
                    Span<BufferBinding> ssbos = stackalloc BufferBinding[2];
                    Span<ImageBinding> sampled = stackalloc ImageBinding[8];
                    Span<ImageBinding> images = stackalloc ImageBinding[1];
                    int nu = 0, ns = 0, nt = 0, ni = 0;
                    foreach (VkOpaque o in ripT.Opaques)
                    {
                        if (o.Set != 0) continue;
                        switch (o.Kind)
                        {
                            case VkBindKind.UniformBlock:
                                ubos[nu++] = o.Binding == UboSlots.Fluid
                                    ? new BufferBinding(o.Binding, fluidUbo, 0, uboBytes)
                                    : new BufferBinding(o.Binding, impUbo);
                                break;
                            case VkBindKind.StorageBlock:
                                ssbos[ns++] = new BufferBinding(o.Binding, o.Binding == SsboSlots.FluidParts ? parts : cmd);
                                break;
                            case VkBindKind.Sampled:
                                ImageId img = o.Name == "uFlSim" ? rd
                                            : o.Name == "uFlObstacle" ? obsImg
                                            : o.Name == "uFlFlowField" ? flowImg
                                            : o.Name == "uFlVel" ? velImg
                                            : zeroImg;
                                sampled[nt++] = new ImageBinding(o.Binding, img, linearClamp);
                                break;
                            case VkBindKind.StorageImage:
                                images[ni++] = new ImageBinding(o.Binding, wr);
                                break;
                        }
                    }
                    cl.SetPipeline(ripPipe);
                    cl.BindSet(0, new BindSet(ubos[..nu], ssbos[..ns], sampled[..nt], images[..ni]));
                    cl.Dispatch(WadeGoldN / 16, WadeGoldN / 16);
                    cl.ReadImages([wr]);
                    if (step == moveSteps + restSteps - 1)
                        cl.CopyImageToBuffer(new CopyToBufferCmd(wr, new ImageRegion(0, 0, 0, 0), WadeGoldN, WadeGoldN, readBuf, 0));
                    if (!vk.Submit(cl)) return default;
                    (rd, wr) = (wr, rd);
                }

                var sim = new RipTexel[WadeGoldN * WadeGoldN];
                if (!vk.ReadBack(readBuf, MemoryMarshal.AsBytes(sim.AsSpan()))) return default;
                float maxH = 0f, maxFoam = 0f, spread = 0f, upH = 0f, downH = 0f;
                // cx_flrip_cs carries ripples at 0.8 of the current.
                float carriedX = 20f + 0.8f * current * dt * (moveSteps + restSteps);
                for (int y = 0; y < WadeGoldN; y++)
                {
                    for (int x = 0; x < WadeGoldN; x++)
                    {
                        int texelAt = y * WadeGoldN + x;
                        RipTexel t = sim[texelAt];
                        float h = (float)t.H, foam = (float)t.Foam;
                        if (!float.IsFinite(h) || !float.IsFinite(foam)) return default;
                        maxH = MathF.Max(maxH, MathF.Abs(h));
                        maxFoam = MathF.Max(maxFoam, foam);
                        float downstream = (x + 0.5f) * cell - carriedX;
                        if (downstream < -1f) upH = MathF.Max(upH, MathF.Abs(h));
                        else if (downstream > 1f) downH = MathF.Max(downH, MathF.Abs(h));
                        if (foam > 0.05f) spread = MathF.Max(spread, MathF.Abs((y + 0.5f) * cell - pathY));
                    }
                }
                return new WadeResult(true, maxH, maxFoam, spread, upH, downH);
            }

            WadeResult walk = Run(1.6f, 180, 0);
            WadeResult run = Run(4.2f, 150, 0);
            WadeResult rested = Run(4.2f, 150, 180);
            WadeResult sprint = Run(7.0f, 120, 0);
            WadeResult shallows = Run(4.2f, 150, 0, feetZ: -0.05f);
            WadeResult shallowWalk = Run(1.6f, 180, 0, feetZ: -0.05f);
            WadeResult stillDrop = Run(0f, 6, 114, feetZ: -0.05f, sink: 2f);
            WadeResult riverDrop = Run(1.5f, 6, 114, feetZ: -0.05f, current: 1.5f, sink: 2f);
            if (!walk.Ok || !run.Ok || !rested.Ok || !sprint.Ok || !shallows.Ok || !shallowWalk.Ok || !stillDrop.Ok || !riverDrop.Ok)
            {
                check.Expect(false, "FluidWade golden GPU runs succeeded");
                return;
            }
            check.Expect(walk.MaxH > 0.004f && walk.MaxFoam < 0.01f,
                $"FluidWade walk: ripples and no foam (h={walk.MaxH:F3}, foam={walk.MaxFoam:F3})");
            check.Expect(run.MaxFoam > 0.05f && run.MaxFoam < 0.6f && run.FoamSpread < 1.5f && run.MaxH > walk.MaxH,
                $"FluidWade run: thin foam that stays on the path (h={run.MaxH:F3}, foam={run.MaxFoam:F3}, spread={run.FoamSpread:F2} m)");
            check.Expect(rested.MaxFoam < 0.03f,
                $"FluidWade rest: foam is gone 3 s after the runner stops, even on open water (foam={rested.MaxFoam:F3}, ran at {run.MaxFoam:F3})");
            check.Expect(sprint.MaxFoam > run.MaxFoam && sprint.MaxFoam < 0.8f && sprint.FoamSpread < 1.5f,
                $"FluidWade sprint: more foam, still on the path (foam={sprint.MaxFoam:F3}, spread={sprint.FoamSpread:F2} m)");
            check.Expect(walk.MaxH < 0.25f && run.MaxH < 0.25f && sprint.MaxH < 0.25f && shallows.MaxH < 0.25f,
                $"FluidWade: no speed stacks the wake past the bow hump (walk={walk.MaxH:F3}, run={run.MaxH:F3}, sprint={sprint.MaxH:F3}, shallows={shallows.MaxH:F3})");
            check.Expect(shallows.MaxFoam > 0.1f && shallows.MaxFoam < 0.6f && shallows.MaxH > 0.004f && shallows.FoamSpread < 1.5f
                      && shallowWalk.MaxFoam < 0.01f,
                $"FluidWade shallows: a runner's footfalls slap ankle-deep water white, a walker's do not (run foam={shallows.MaxFoam:F3}, h={shallows.MaxH:F3}, spread={shallows.FoamSpread:F2} m; walk foam={shallowWalk.MaxFoam:F3})");
            check.Expect(riverDrop.UpH > 0.0005f && riverDrop.DownH > 0.0005f
                      && riverDrop.UpH < 1.25f * riverDrop.DownH && riverDrop.DownH < 1.25f * riverDrop.UpH
                      && riverDrop.UpH < 1.25f * stillDrop.UpH,
                $"FluidWade river: a current carries a ring and feeds neither side of it (upstream={riverDrop.UpH * 1000f:F2} mm, downstream={riverDrop.DownH * 1000f:F2} mm; still water {stillDrop.UpH * 1000f:F2} / {stillDrop.DownH * 1000f:F2} mm)");
            log.Info($"GpuGolden FluidWade: walk h={walk.MaxH:F3} foam={walk.MaxFoam:F3}; run h={run.MaxH:F3} foam={run.MaxFoam:F3} spread={run.FoamSpread:F2}; rested foam={rested.MaxFoam:F3}; sprint h={sprint.MaxH:F3} foam={sprint.MaxFoam:F3}; shallows h={shallows.MaxH:F3} foam={shallows.MaxFoam:F3}; river ring up={riverDrop.UpH * 1000f:F2} mm down={riverDrop.DownH * 1000f:F2} mm (still {stillDrop.UpH * 1000f:F2} / {stillDrop.DownH * 1000f:F2})");
        }
        finally
        {
            vk.Destroy(ripPipe); vk.Destroy(simA); vk.Destroy(simB); vk.Destroy(parts); vk.Destroy(cmd);
        }
    }
}
