using System;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The froxel build on Vulkan: the same stage GL dispatches, over the same light records and the same
/// terms that build sent, into this device's own cluster table. It is the list the deferred record writer picks
/// its shadow candidates from, so without it that record is empty and every deferred light goes unshadowed. The
/// pipeline, the table, the dispatch and when the table is this frame's are the Rust pass's
/// (<c>cx_alloy::light_grid</c>); this shim compiles the stage, keeps its reflection, writes its block and fills its
/// bindings.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The build's reflection on one device, replaced whole with the device.</summary>
    private sealed class VkClusterState
    {
        public VkBackend? Dev;
        public VkDefStage? Build;
        /// <summary>The light grid's ids as its last call answered them (the table, the spheres, the volume), so a lit
        /// pass reads them without a call.</summary>
        public RustAlloyLightGridView Grid;
    }

    private static VkClusterState _vkcl = new();

    /// <summary>The build's state for <paramref name="vk"/>, started over when the device is a new one.</summary>
    private static VkClusterState VkClusterOn(VkBackend vk)
    {
        VkClusterState c = _vkcl;
        if (c.Dev != vk) _vkcl = c = new VkClusterState { Dev = vk };
        return c;
    }

    /// <summary>Drop the compiled froxel build stage on <paramref name="vk"/> (a shader reload) while preserving the
    /// table, and lift a stand-down.</summary>
    private static void VkClusterDropPrograms(VkBackend vk)
    {
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassLightGrid);
        VkClusterState c = _vkcl;
        if (c.Dev != vk) return;
        c.Build = null;
    }

    /// <summary>The froxel table this frame, or a null id when the build did not run.</summary>
    private static BufferId VkClusterCounts => _vkcl.Grid.Fresh != 0 ? _vkcl.Grid.Counts : default;
    private static BufferId VkClusterIdx => _vkcl.Grid.Fresh != 0 ? _vkcl.Grid.Idx : default;
    private static BufferId VkMovers => _vkcl.Grid.Movers;

    /// <summary>The buffer a colour-pass stage walks its lights from at storage <paramref name="binding"/>, or null to leave
    /// it on the stand-in: a binding that is no light table, a frame with no froxel table, or a capture, whose view is not the one binned.</summary>
    internal static BufferId? VkLitTable(uint binding, bool capturing, BufferId lights, BufferId counts, BufferId idx, BufferId movers)
    {
        if (capturing || counts.IsNull) return null;
        return binding switch
        {
            SsboSlots.Lights when !lights.IsNull => lights,
            SsboSlots.ClusterCount => counts,
            SsboSlots.ClusterIdx when !idx.IsNull => idx,
            SsboSlots.Movers when !movers.IsNull => movers,
            _ => null,
        };
    }

    /// <summary>The build into <paramref name="cl"/>, ahead of everything that reads a froxel list. Records nothing
    /// (and leaves the readers on the stand-in) when the GL rig did not build this frame -- a probe capture, a
    /// stood-down rig -- or when the device refused the stage.</summary>
    internal static void VkClusterBuild(VkBackend vk, CommandList cl, ExtenderLog log)
    {
        VkClusterState c = VkClusterOn(vk);
        AlloyLights.BuildTerms t = AlloyLights.Terms;
        float[] spheres = CasterPass.CubeDynSphere;
        var f = new RustAlloyClusterFrame
        {
            Clusters = AlloyLights.Clusters, HeadWords = AlloyLights.ClusterHeadWords, Cap = AlloyLights.ClusterCap,
            Group = AlloyLights.GroupSize, MoverFloats = spheres.Length,
            GridX = t.GridX, GridY = t.GridY, GridZ = t.GridZ, Lights = t.LightCount,
            Ran = t.Ran && AlloyLights.Ready ? (byte)1 : (byte)0,
        };
        VkDefStage? b = VkClusterBegin(vk, c, ref f, log);
        if (b == null) return;
        // the records the build bins, uploaded here rather than at the deferred pass: this dispatch is the first
        // reader of them in the frame, and a bind of a buffer that does not exist yet faults the whole recording
        if (!VkDefLights(vk, cl, System.Runtime.InteropServices.MemoryMarshal.AsBytes(AlloyLights.Staged),
                         AlloyLights.UploadGen, log)
            || VkDeferredLights().IsNull) return;
        VkColourState s = _vkc;
        int arena0 = s.ArenaUsed;
        Array.Clear(b.Block);
        LooseBlock.Capture(b.Members, b.Block);
        try
        {
            LooseBlock.Set(b.L.View, in t.View);
            LooseBlock.Set(b.L.Grid, (ReadOnlySpan<int>)[t.GridX, t.GridY, t.GridZ]);
            LooseBlock.Set(b.L.ProjXY, (ReadOnlySpan<float>)[t.ProjX, t.ProjY]);
            LooseBlock.Set(b.L.Z, (ReadOnlySpan<float>)[t.Near, t.Far]);
            LooseBlock.Set(b.L.LightCount, t.LightCount);
            LooseBlock.Set(b.L.Reach, t.Reach);
            LooseBlock.Set(b.L.LightFloor, (ReadOnlySpan<float>)[t.Floor, t.Gain]);
            LooseBlock.Set(b.L.LightFar, t.LightFar);
            LooseBlock.Set(b.L.BinCap, t.BinCap);
            LooseBlock.Set(b.L.VolLive, t.VolLive);
            LooseBlock.Set(b.L.Atten, (ReadOnlySpan<float>)[t.AttenX, t.AttenY]);
            LooseBlock.Set(b.L.Hot, (ReadOnlySpan<float>)[t.HotX, t.HotY]);
            LooseBlock.Set(b.L.Rel, (ReadOnlySpan<float>)[t.RelX, t.RelY]);
            LooseBlock.Set(b.L.Pad, (ReadOnlySpan<float>)[t.PadX, t.PadY]);
            LooseBlock.Set(b.L.Tally, t.Tally);
            // the dyn-page table the hot partition reads, one float a cube slot -- an ARRAY member, so each element
            // goes at the block's own stride rather than packed against its neighbour
            LooseBlock.SetEach(b.L.DynPage, CasterPass.CubeDynPage.AsSpan(0, CasterPass.MaxCubes));
        }
        finally { LooseBlock.EndCapture(); }
        int loose = VkArena(b.Block);
        if (loose < 0) return;
        int len = (s.ArenaUsed - arena0 + 3) & ~3;
        if (len > 0) cl.UpdateBuffer(s.Arena, arena0, s.ArenaBytes.AsSpan(arena0, Math.Min(len, ArenaCap - arena0)));
        VkClusterRecord(cl, new BufferBinding(VkGlsl.LooseBinding, s.Arena, loose, b.Block.Length), VkDeferredLights(),
                        spheres, CasterPass.CubeDynSphereGen);
    }

    /// <summary>The light grid's begin for <paramref name="f"/>, with the stage loaded and room made as it asks: the
    /// build's reflection when the table is ready to record, else null (nothing to record this frame).</summary>
    private static VkDefStage? VkClusterBegin(VkBackend vk, VkClusterState c, ref RustAlloyClusterFrame f, ExtenderLog log)
    {
        RustAlloyLightGridOut o;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; ; round++)
        {
            if (round == VkFogMaxRounds) return null;
            f.LastTry = lastTry ? (byte)1 : (byte)0;
            byte st;
            fixed (RustAlloyClusterFrame* pf = &f) st = RustHost.cxrs_alloy_light_grid_cluster_begin(vk.Handle, pf, &o);
            _vkcl.Grid = o.View;
            if (st == RustHost.PassReady) break;
            if (st == RustHost.PassNeedPrograms) VkClusterLoad(vk, c, log);
            else if (st != RustHost.PassNeedRoom
                     || !vk.MakeRoom((long)f.Clusters * f.Cap * sizeof(uint), ref evictions, ref lastTry))
                return null;
        }
        if (c.Build == null)
        {
            // Rust holds a pipeline this device's reflection lost: both are made again next frame
            RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassLightGrid);
        }
        return c.Build;
    }

    /// <summary>The build a ready begin left pending, into <paramref name="cl"/>: the block at <paramref name="ubo"/>,
    /// the records in <paramref name="lights"/>, the table the begin answered; false when nothing was recorded.</summary>
    private static bool VkClusterRecord(CommandList cl, BufferBinding ubo, BufferId lights, float[] spheres, int spheresGen)
    {
        RustAlloyLightGridView v = _vkcl.Grid;
        ReadOnlySpan<BufferBinding> ssbo =
        [
            new(SsboSlots.Lights, lights), new(SsboSlots.ClusterCount, v.Counts),
            new(SsboSlots.ClusterIdx, v.Idx), new(SsboSlots.Movers, v.Movers), new(SsboSlots.LightStats, v.Stats),
        ];
        RustAlloyLightGridOut o;
        byte rec;
        fixed (BufferBinding* ps = ssbo)
        fixed (float* pm = spheres)
        {
            var set = new RustAlloyFogBindSet { Uniforms = &ubo, Storage = ps, Nu = 1, Ns = (uint)ssbo.Length };
            rec = RustHost.cxrs_alloy_light_grid_cluster_record(&set, pm, spheres.Length, spheresGen, &o);
        }
        _vkcl.Grid = o.View;
        if (rec != RustHost.PassRecorded) return false;
        cl.AppendRust(o.Bytes);
        VkBindTally.Count(VkBindBy.Compute);
        return true;
    }

    /// <summary>The build stage Rust asked for, compiled and handed over with its reflection kept here: it ends loaded
    /// or refused, so the next begin does not ask again. Cold: once per device and shader reload.</summary>
    private static void VkClusterLoad(VkBackend vk, VkClusterState c, ExtenderLog log)
    {
        c.Build = VkDefBuild(vk, AlloyLights.ShdClusterCs, null, "vk froxel build", log,
                             ShaderResource.Override(AlloyLights.ShdClusterCs, log), out _, default,
                             (spirv, last) => VkLightGridLoad(vk, RustHost.LightGridSlotCluster, spirv, last));
        if (c.Build == null) VkLightGridLoad(vk, RustHost.LightGridSlotCluster, [], true);
        vk.WakeLinkerIfQueued();   // a pipeline linked from libraries left its optimised link queued
    }

    /// <summary>One light-grid stage's SPIR-V to Rust; <paramref name="last"/>: no other text to try, so a refusal is final.</summary>
    private static bool VkLightGridLoad(VkBackend vk, byte slot, byte[] spirv, bool last)
    {
        fixed (byte* p = spirv)
            return RustHost.cxrs_alloy_program_load(vk.Handle, RustHost.PassLightGrid, slot, p, (nuint)spirv.Length, null, 0,
                                                    last ? (byte)1 : (byte)0) == 0;
    }
}
