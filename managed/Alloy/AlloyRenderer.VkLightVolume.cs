using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The light volume on Vulkan (<c>light.tilevolume</c>): a world-space 3D texture of the baked ambient-class lights'
/// summed light, filled by <c>cx_lightvol_c</c> when the set changes and sampled once a pixel by the deferred walk,
/// whose light count then stops before those lights' records. Which lights are in it and the grid it is laid on are
/// <see cref="AlloyLights.Volume"/>'s. Any refusal keeps every light in the walk. The image, its pipeline, when it is
/// made, kept or written again and the fill's dispatch are the Rust pass's (<c>cx_alloy::light_grid</c>); this shim
/// compiles the stage, keeps its reflection, writes its block and fills its bindings.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The fill stage's resref.</summary>
    internal const string ShdLightVol = "cx_lightvol_c";

    /// <summary>The fill stage's reflection on one device, replaced whole with the device; the image as the last
    /// light-grid call answered it, and what this frame's walk read.</summary>
    private sealed class VkLightVolState
    {
        public VkBackend? Dev;
        public VkDefStage? Fill;
        public int MapLoc = -1, RangeLoc = -1;
        /// <summary>The volume the walk samples, mirrored from Rust.</summary>
        public ImageId Image;
        /// <summary>The grid and the walked light count as this frame's deferred walk read them, for the blended lit
        /// stage's walk (<c>uLightVolMap</c>, <c>uLightVolLive</c>); W 0 on a frame whose walk kept every light.</summary>
        public Vector4 FrameMap;
        public int FrameLive;
    }

    private static VkLightVolState _vkLightVol = new();

    /// <summary>The period line's account of the volume.</summary>
    internal static string VkLightVolStats()
    {
        RustLightVolumeOut v = AlloyLights.Volume;
        return v.Baked == 0 ? "no tile light baked"
             : $"{v.Baked} tile light(s) baked into a {v.Width}x{v.Height}x{v.Depth} volume at {v.Cell:F2} m, {v.Live} walked, {_vkcl.Grid.Fills} fill(s)";
    }

    /// <summary>Drop the compiled fill stage on <paramref name="vk"/>; the volume and its texels stay.</summary>
    private static void VkLightVolDropPrograms(VkBackend vk)
    {
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassLightGrid);
        VkLightVolState s = _vkLightVol;
        if (s.Dev != vk) return;
        s.Fill = null;
    }

    /// <summary>Whether this frame's walk may leave <paramref name="v"/>'s baked lights out: there are some, and the stage
    /// and an image of the grid's size stand. <paramref name="fill"/> is true when the texels have to be written first.</summary>
    private static bool VkLightVolReady(VkBackend vk, in RustLightVolumeOut v, ExtenderLog log, out bool fill)
    {
        fill = false;
        VkLightVolState s = _vkLightVol;
        if (s.Dev != vk) _vkLightVol = s = new VkLightVolState { Dev = vk };
        AlloyLights.VolumeKey k = AlloyLights.VolumeTerms;
        var f = new RustAlloyVolumeFrame
        {
            W = v.Width, H = v.Height, D = v.Depth, Live = v.Live, Baked = v.Baked,
            CellBits = BitConverter.SingleToUInt32Bits(v.Cell),
        };
        f.Key[0] = k.Generation;
        f.Key[1] = BitConverter.SingleToUInt32Bits(k.Gain);
        f.Key[2] = BitConverter.SingleToUInt32Bits(k.Pow);
        f.Key[3] = BitConverter.SingleToUInt32Bits(k.Atten.X);
        f.Key[4] = BitConverter.SingleToUInt32Bits(k.Atten.Y);
        f.Key[5] = BitConverter.SingleToUInt32Bits(k.Hot.X);
        f.Key[6] = BitConverter.SingleToUInt32Bits(k.Hot.Y);
        f.Key[7] = BitConverter.SingleToUInt32Bits(k.Reach);
        f.Key[8] = BitConverter.SingleToUInt32Bits(k.Floor);
        f.Key[9] = (uint)k.DayStep;
        RustAlloyLightGridOut o;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; ; round++)
        {
            if (round == VkFogMaxRounds) return false;
            f.LastTry = lastTry ? (byte)1 : (byte)0;
            byte st = RustHost.cxrs_alloy_light_grid_volume(vk.Handle, &f, &o);
            _vkcl.Grid = o.View;
            s.Image = o.View.Volume;
            if (st == RustHost.PassReady) break;
            if (st == RustHost.PassNeedPrograms) VkLightVolLoad(vk, s, log);
            // an Rgba16F texel is 8 bytes
            else if (st != RustHost.PassNeedRoom || !vk.MakeRoom((long)v.Width * v.Height * v.Depth * 8, ref evictions, ref lastTry))
                return false;
        }
        if (s.Fill == null)
        {
            // Rust holds a pipeline this device's reflection lost: both are made again next frame
            RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassLightGrid);
            return false;
        }
        fill = o.Fill != 0;
        return true;
    }

    /// <summary>The fill stage Rust asked for, compiled and handed over with its reflection kept here: it ends loaded
    /// or refused, so the next frame does not ask again. Cold: once per device and shader reload.</summary>
    private static void VkLightVolLoad(VkBackend vk, VkLightVolState s, ExtenderLog log)
    {
        s.Fill = VkDefBuild(vk, ShdLightVol, null, "vk light volume fill", log, ShaderResource.Override(ShdLightVol, log), out _,
                            default, (spirv, last) => VkLightGridLoad(vk, RustHost.LightGridSlotVolume, spirv, last));
        if (s.Fill == null) VkLightGridLoad(vk, RustHost.LightGridSlotVolume, [], true);
        else
        {
            VkLightVolState f = s;
            LooseBlock.Resolve(s.Fill.Names, () =>
            {
                f.MapLoc = LooseBlock.Loc("uLvMap");
                f.RangeLoc = LooseBlock.Loc("uLvRange");
            });
        }
        vk.WakeLinkerIfQueued();   // a pipeline linked from libraries left its optimised link queued
    }

    /// <summary>The fill's loose block and the pass block into the frame's arena. False when the arena is full.</summary>
    private static bool VkLightVolBlocks(in RustLightVolumeOut v, int* viewport, float near, float far, out int loose, ref int pass)
    {
        VkLightVolState s = _vkLightVol;
        VkDefStage st = s.Fill!;
        Array.Clear(st.Block);
        LooseBlock.Capture(st.Members, st.Block);
        try
        {
            BindPass(st.L.Cubes, viewport, near, far);
            LooseBlock.Set(s.MapLoc, VkLightVolMap(in v));
            LooseBlock.Set(s.RangeLoc, v.Live, v.Live + v.Baked);
        }
        finally { LooseBlock.EndCapture(); }
        loose = VkArena(st.Block);
        if (pass < 0) pass = VkArenaPass();
        return loose >= 0 && pass >= 0;
    }

    /// <summary>This frame's deferred walk sampled the volume and stopped before <paramref name="v"/>'s baked lights: the
    /// blended lit stage, drawn after it, does the same unless <c>light.blendvolume</c> is off.</summary>
    private static void VkLightVolWalked(in RustLightVolumeOut v)
    {
        VkLightVolState s = _vkLightVol;
        if (_vkcl.Grid.Filled == 0 || s.Image.IsNull || !Lighting.BlendVolume.V) return;
        s.FrameMap = VkLightVolMap(in v);
        s.FrameLive = v.Live;
    }

    /// <summary>No lit draw recorded from here reads the volume, until the next walk that samples it. The scene's
    /// blended stage is the one reader: a draw recorded outside it (the GUI's models, the next frame's passes ahead of
    /// the walk) would name an image the next walk is free to replace before that draw's list runs.</summary>
    private static void VkLightVolUnwalked()
    {
        _vkLightVol.FrameMap = default;
        _vkLightVol.FrameLive = 0;
    }

    /// <summary>The grid as both stages read it: texel (0, 0, 0)'s world corner, and one over the cell edge.</summary>
    private static Vector4 VkLightVolMap(in RustLightVolumeOut v) => new(v.Origin, 1f / v.Cell);

    /// <summary>Write every texel, ahead of the walk that samples them.</summary>
    private static void VkLightVolFill(CommandList cl, int loose, int pass, BufferId slots)
    {
        VkLightVolState s = _vkLightVol;
        Span<BufferBinding> ubo = stackalloc BufferBinding[(int)UboSlots.Budget];
        Span<BufferBinding> ssbo = stackalloc BufferBinding[(int)SsboSlots.Budget];
        Span<ImageBinding> sampled = stackalloc ImageBinding[(int)VkBackend.SampledSlots];
        Span<ImageBinding> images = stackalloc ImageBinding[(int)VkBackend.ImageSlots];
        (int nu, int ns, int nt, int ni) = VkDefBindFill(s.Fill!, s.Image, default, loose, pass, slots, ubo, ssbo, sampled, images,
                                                         depthOn: false);
        RustAlloyLightGridOut o;
        byte rec;
        fixed (BufferBinding* pu = ubo, ps = ssbo)
        fixed (ImageBinding* pt = sampled, pi = images)
        {
            var set = new RustAlloyFogBindSet { Uniforms = pu, Storage = ps, Sampled = pt, StorageImages = pi,
                                                Nu = (uint)nu, Ns = (uint)ns, Nt = (uint)nt, Ni = (uint)ni };
            rec = RustHost.cxrs_alloy_light_grid_fill(&set, &o);
        }
        _vkcl.Grid = o.View;
        if (rec != RustHost.PassRecorded) return;
        cl.AppendRust(o.Bytes);
        VkBindTally.Count(VkBindBy.Compute);
    }
}
