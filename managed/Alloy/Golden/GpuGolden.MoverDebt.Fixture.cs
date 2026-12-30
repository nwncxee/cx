using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>A texel of the mover debt's target: the share of its baked light the surface owes, and how far off it is.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private readonly record struct RigDebt(Half Owed, Half ViewDepth);

    /// <summary>The share of its baked light that each half-size pixel (y, x) of the scene owes the creatures' shadows: the
    /// shipped mover debt stage over the rig's G-buffer. Null (logged) when a stage or a resource was refused.</summary>
    internal static float[,]? MoverDebtRig(VkBackend vk, DeferredRigScene sc, ExtenderLog log)
    {
        VkDefStage? debt = VkDefOwned(vk, RustHost.PassDeferred, RustHost.DefSlotDebt);
        PipelineId fill = vk.CreateCompute(RigFillText(), "rig fill");
        var f = new RigFrame();
        BufferId cases = default, loose = default;
        try
        {
            if (debt == null || fill.IsNull || !Matrix4x4.Invert(sc.View * sc.Proj, out Matrix4x4 invVp)
                || !RigMake(vk, sc, f) || !RigMoverTargets(vk, sc, f)) return null;
            cases = RigBuffer(vk, MemoryMarshal.AsBytes(sc.Pixels.AsSpan()), BufferUse.Storage, "rig pixels");
            loose = RigLoose(vk, debt, sc, sc.Lights.Length / DeferredRigScene.LightFloats, sc.W);
            if (cases.IsNull || loose.IsNull) return null;
            RigBlocks(sc, invVp, out byte[] pass, out byte[] def);
            (f.WalkCounts, f.WalkIdx, f.WalkMovers) = (f.Counts, f.Idx, f.Movers);
            int hw = (sc.W + 1) / 2, hh = (sc.H + 1) / 2;
            var cl = new CommandList("rig mover debt", 1 << 20, log);
            cl.UpdateBuffer(f.Pass, 0, pass);
            cl.UpdateBuffer(f.Def, 0, def);
            RigFill(cl, sc, f, fill, cases);
            cl.ReadImages([f.G0, f.G1, f.G2, f.Depth]);
            cl.SetPipeline(debt.Pipe);
            RigBind(cl, debt, f, loose);
            cl.Dispatch((hw + VkDefGroup - 1) / VkDefGroup, (hh + VkDefGroup - 1) / VkDefGroup);
            cl.CopyImageToBuffer(new CopyToBufferCmd(f.Debt, new ImageRegion(0, 0, 0, 0), hw, hh, f.Read, 0));
            var texels = new RigDebt[hw * hh];
            if (!vk.Submit(cl) || !vk.ReadBack(f.Read, MemoryMarshal.AsBytes(texels.AsSpan()))) return null;
            var owed = new float[hh, hw];
            for (int i = 0; i < texels.Length; i++) owed[i / hw, i % hw] = (float)texels[i].Owed;
            return owed;
        }
        finally
        {
            vk.Destroy(cases);
            vk.Destroy(loose);
            f.Destroy(vk);
            vk.Destroy(fill);
            if (debt != null) vk.Destroy(debt.Pipe);
        }
    }

    /// <summary>The mover debt's half-size target, and a map of movers that is dark in every direction.</summary>
    private static bool RigMoverTargets(VkBackend vk, DeferredRigScene sc, RigFrame f)
    {
        f.Debt = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg16F, (sc.W + 1) / 2, (sc.H + 1) / 2, 1, 1, 1, 1,
                                              ImageUse.Storage | ImageUse.CopySrc, "rig mover debt"));
        f.MoverCubes = vk.CreateImage(new ImageDesc(ImageKind.CubeArray, Format.D32F, 1, 1, 1, 1, 1, 1, ImageUse.Sampled | ImageUse.CopyDst, "rig mover cubes"));
        if (f.Debt.IsNull || f.MoverCubes.IsNull) return false;
        float dark = 0f;
        for (int face = 0; face < 6; face++) vk.Upload(f.MoverCubes, 0, face, MemoryMarshal.AsBytes(new ReadOnlySpan<float>(in dark)));
        return true;
    }

    /// <summary>The creatures' spheres as a frame sends them: each slot's run from its first, ended by a negative radius.</summary>
    private static Vector4[] RigBalls(DeferredRigScene sc)
    {
        var balls = new Vector4[CasterPass.MaxCubes * CasterPass.DynSpheres];
        balls.AsSpan().Fill(new Vector4(0f, 0f, 0f, -1f));
        var n = new int[CasterPass.MaxCubes];
        foreach (RigMover m in sc.Movers) balls[m.Slot * CasterPass.DynSpheres + n[m.Slot]++] = m.Ball;
        return balls;
    }

    /// <summary>The record index of the static light in each cube slot, by the slot words of the scene's lights; -1 for none.</summary>
    private static float[] RigSlotLights(DeferredRigScene sc)
    {
        var table = new float[CasterPass.MaxCubes];
        table.AsSpan().Fill(-1f);
        for (int i = 0; i * DeferredRigScene.LightFloats < sc.Lights.Length; i++)
        {
            float word = sc.Lights[i * DeferredRigScene.LightFloats + 7];
            if (word >= AlloyLights.LightStatic) table[(int)(word - AlloyLights.LightStatic) % (int)AlloyLights.LightSetStride] = i;
        }
        return table;
    }
}
