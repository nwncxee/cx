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
/// <see cref="AlloyLights.Volume"/>'s. Any refusal keeps every light in the walk.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The fill stage's resref, and its <c>local_size</c> per axis.</summary>
    internal const string ShdLightVol = "cx_lightvol_c";
    private const int LightVolGroup = 8;

    /// <summary>The volume and its fill stage on one device, replaced whole with the device.</summary>
    private sealed class VkLightVolState
    {
        public VkBackend? Dev;
        public VkDefStage? Fill;
        public int MapLoc = -1, RangeLoc = -1;
        public bool Tried;
        public ImageId Image;
        public int W, H, D;
        /// <summary>The grid size the device refused, not asked for again until the size changes.</summary>
        public (int W, int H, int D) Refused;
        /// <summary>The image holds <see cref="Key"/>'s texels.</summary>
        public bool Filled;
        public AlloyLights.VolumeKey Key;
        public int Moves, Fills;
        public bool Live;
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
             : $"{v.Baked} tile light(s) baked into a {v.Width}x{v.Height}x{v.Depth} volume at {v.Cell:F2} m, {v.Live} walked, {_vkLightVol.Fills} fill(s)";
    }

    /// <summary>Drop the compiled fill stage on <paramref name="vk"/>; the volume and its texels stay.</summary>
    private static void VkLightVolDropPrograms(VkBackend vk)
    {
        VkLightVolState s = _vkLightVol;
        if (s.Dev != vk) return;
        VkDefStageFree(vk, ref s.Fill);
        s.Tried = false;
    }

    /// <summary>Whether this frame's walk may leave <paramref name="v"/>'s baked lights out: there are some, and the stage
    /// and an image of the grid's size stand. <paramref name="fill"/> is true when the texels have to be written first.</summary>
    private static bool VkLightVolReady(VkBackend vk, in RustLightVolumeOut v, ExtenderLog log, out bool fill)
    {
        fill = false;
        VkLightVolState s = _vkLightVol;
        if (s.Dev != vk) _vkLightVol = s = new VkLightVolState { Dev = vk };
        if (v.Baked <= 0)
        {
            if (!s.Image.IsNull)
            {
                vk.Destroy(s.Image);
                s.Image = default;
                s.W = s.H = s.D = 0;
                s.Filled = false;
            }
            return false;
        }
        if (!s.Tried)
        {
            s.Tried = true;
            s.Fill = VkDefBuild(vk, ShdLightVol, null, "vk light volume fill", log);
            if (s.Fill == null)
                log.Always("AlloyRenderer: the light volume's fill stage did NOT build (logged above) -- every tile light is walked");
            else
            {
                VkLightVolState f = s;
                LooseBlock.Resolve(s.Fill.Names, () =>
                {
                    f.MapLoc = LooseBlock.Loc("uLvMap");
                    f.RangeLoc = LooseBlock.Loc("uLvRange");
                });
            }
        }
        if (s.Fill == null) return false;
        (int W, int H, int D) size = (v.Width, v.Height, v.Depth);
        if (s.Image.IsNull || (s.W, s.H, s.D) != size)
        {
            if (s.Refused == size) return false;
            vk.Destroy(s.Image);
            s.Filled = false;
            s.Image = vk.CreateImage(new ImageDesc(ImageKind.Tex3D, Format.Rgba16F, size.W, size.H, size.D, 1, 1, 1,
                                                   ImageUse.Sampled | ImageUse.Storage, "vk light volume"));
            (s.W, s.H, s.D) = size;
            if (s.Image.IsNull)
            {
                s.Refused = size;
                log.Always($"AlloyRenderer: a {size.W}x{size.H}x{size.D} light volume was REFUSED (logged above) -- every tile light is walked");
                return false;
            }
        }
        if (vk.MovedBack(ref s.Moves, s.Image)) s.Filled = false;
        fill = !s.Filled || s.Key != AlloyLights.VolumeTerms;
        return true;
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
        if (!s.Filled || s.Image.IsNull || !Lighting.BlendVolume.V) return;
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
    private static void VkLightVolFill(CommandList cl, in RustLightVolumeOut v, int loose, int pass, BufferId slots, ExtenderLog log)
    {
        VkLightVolState s = _vkLightVol;
        cl.BeginLabel("light volume"u8);
        cl.SetPipeline(s.Fill!.Pipe);
        VkDefBindSet(cl, s.Fill, s.Image, default, loose, pass, slots, depthOn: false);
        cl.Dispatch((v.Width + LightVolGroup - 1) / LightVolGroup, (v.Height + LightVolGroup - 1) / LightVolGroup,
                    (v.Depth + LightVolGroup - 1) / LightVolGroup);
        ReadOnlySpan<ImageId> img = [s.Image];
        cl.ReadImages(img);
        cl.EndLabel();
        s.Filled = true;
        s.Key = AlloyLights.VolumeTerms;
        s.Fills++;
        if (s.Live) return;
        s.Live = true;
        log.Always($"AlloyRenderer: the light volume is LIVE -- {VkLightVolStats()}");
    }
}
