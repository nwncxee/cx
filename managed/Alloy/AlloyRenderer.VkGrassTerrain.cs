using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The colour of the ground from above, which the blades of <see cref="GrassField"/> take theirs from: the tile's own texture was
/// painted to be seen, and a field in another green covers it up. A tile's grass grows on its walkmesh, which has no texture, so
/// the opaque static world around the eye is drawn from above into a small map (<c>cx_ground_f</c>), the height of what it shows
/// in alpha, and <c>cx_grasstuft_c</c> looks up each tuft's root there. It is drawn again when the eye has moved on, and now and
/// then where it lies (<see cref="RustHost.P18EnvGrassTerrainNext"/>).
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    [DeviceState]
    private sealed class VkGrassTerrainState
    {
        public VkBackend? Dev;
        public VkProg? Prog;
        public bool Failed, Live;
        /// <summary>The capture's draw lists, gathered as the fluid water's are.</summary>
        public readonly VkFluidWaterState Gather = new();
        public ImageId Colour, Depth;
        /// <summary>The grass's area the map was drawn in.</summary>
        public long Epoch = -1;
    }

    private static VkGrassTerrainState _vkGrassTerrain = new();

    /// <summary>The map's texels a side.</summary>
    private const int TerrainTexels = 512;

    /// <summary><c>cx_alloy::world::kind</c>'s capture of the ground's colour.</summary>
    private const byte WorldKindGroundColour = 35;

    private static void VkGrassTerrainDropPrograms(VkBackend vk)
    {
        VkGrassTerrainState s = _vkGrassTerrain;
        if (s.Dev != vk) return;
        VkProgFree(vk, s.Prog);
        s.Prog = null;
        s.Failed = false;
    }

    /// <summary>The map and its program, made on first ask. False when one was refused (said once): the blades keep the colour of
    /// the grass's own art.</summary>
    private static bool VkGrassTerrainEnsure(VkBackend vk, ExtenderLog log)
    {
        VkGrassTerrainState s = _vkGrassTerrain;
        if (s.Dev != vk)
        {
            _vkGrassTerrain = s = new VkGrassTerrainState { Dev = vk };
            s.Gather.Dev = vk;
            GrassField.VkTerrain = default;
        }
        if (s.Failed) return false;
        const int n = TerrainTexels;
        s.Prog ??= VkGet(vk, ProgId.GroundColour);
        if (s.Colour.IsNull)
            s.Colour = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, n, n, 1, 1, 1, 1, ImageUse.ColorTarget | ImageUse.Sampled, PipeFeatures.Grass + "ground colour"));
        if (s.Depth.IsNull)
            s.Depth = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.D32F, n, n, 1, 1, 1, 1, ImageUse.DepthTarget, PipeFeatures.Grass + "ground colour depth"));
        if (s.Prog != null && !s.Colour.IsNull && !s.Depth.IsNull) return true;
        s.Failed = true;
        log.Always("AlloyRenderer: the map of the ground's colour was REFUSED (logged above) -- the grass keeps the colour of its own art");
        return false;
    }

    /// <summary>The map this frame's blades read, drawn into <paramref name="cl"/> first when it is due; null when there is none or
    /// nothing reads it.</summary>
    private static ImageId VkGrassTerrain(VkBackend vk, CommandList cl, VkColourState c, in GrassField.VkFrame f, ExtenderLog log)
    {
        ref RustP18GrassTerrain map = ref GrassField.VkTerrain;
        if (!GrassField.VkWantsTerrain(in f) || !VkGrassTerrainEnsure(vk, log))
        {
            map = default;
            return default;
        }
        VkGrassTerrainState s = _vkGrassTerrain;
        if (s.Epoch != GrassField.VkEpoch) (s.Epoch, map) = (GrassField.VkEpoch, default);
        RustP18GrassTerrain next = map;
        if (RustHost.P18EnvGrassTerrainNext(ref next, EyePos, _frameSeq, TerrainTexels) && VkGrassTerrainDraw(vk, cl, c, s, in next)) map = next;
        if (map.Draws == 0) return default;
        if (!s.Live)
        {
            s.Live = true;
            log.Always($"AlloyRenderer: the grass takes the ground's colour -- {TerrainTexels}px over {map.Side:0} m around the eye");
        }
        return s.Colour;
    }

    /// <summary>The static opaque world under <paramref name="at"/> from above. False when nothing is there yet, or a part of the
    /// draw was refused or is still being built: the map is owed again, and the last one lies where it was.</summary>
    private static bool VkGrassTerrainDraw(VkBackend vk, CommandList cl, VkColourState c, VkGrassTerrainState s, in RustP18GrassTerrain at)
    {
        VkFluidWaterState g = s.Gather;
        Span<int> count = stackalloc int[MeshArena.Formats], start = stackalloc int[MeshArena.Formats], none = stackalloc int[MeshArena.Formats];
        Span<int> noneAt = stackalloc int[MeshArena.Formats], noneAt2 = stackalloc int[MeshArena.Formats];
        count.Clear(); none.Clear();
        VkFluidEnsureObsStaticCands(g);
        int n = 0;
        VkFluidCollectStaticCandSlice(g, 0, g.Area.Current.ObsCandOpaqueEnd, isCutout: false, at.At.X, at.At.X + at.Side, at.At.Y, at.At.Y + at.Side,
                                      ref n, count, sheets: true);
        if (n == 0 || !VkFluidObsOrder(vk, cl, g, n, n, n, count, none, none, start, noneAt, noneAt2)) return false;
        Matrix4x4 vp = MakeObsOrthoVp(at.At.X, at.At.Y, at.Side, at.At.Z, at.At.Z + at.Deep);
        int* view = stackalloc int[4] { 0, 0, TerrainTexels, TerrainTexels };
        int arena0 = c.ArenaUsed;
        int builds = LoadProgress.BuildsSoFar;
        ulong prog = VkRustProg(vk, s.Prog!);
        VkWorldBegin(WorldKindGroundColour);
        VkWorldOwnDraws(g.ObsOrderCount, g.ObsOrderOff, g.ObsOrderBase);
        if (prog == 0 || !VkWorldBind(_vkWorld, c, s.Prog!, prog, 0, in vp, view, 0f, 0f))
        {
            VkWorldAbandon(arena0);
            return false;
        }
        var push = new VkBatchPush { AlphaCut = -1f };
        for (int f = 0; f < count.Length; f++)
            if (count[f] > 0)
                VkWorldRun(f, start[f], count[f], g.ObsSlots, new DepthState(true, true, WorldDepth.NearerOrEqual), new RasterState(CullMode.None),
                           VkTargets.Mask, in push);
        cl.BeginLabel("ground colour"u8);
        ReadOnlySpan<ColorAttachment> colors = [new(s.Colour, 0, 0, LoadOp.Clear, StoreOp.Store, default)];
        bool drawn = VkWorldFlush(cl, c, arena0, colors, new DepthAttachment(s.Depth, 0, 0, LoadOp.Clear, StoreOp.Store, WorldDepth.Clear),
                                  TerrainTexels, TerrainTexels, indirect: false, phase: 0, writesDepth: false)
                     && LoadProgress.BuildsSoFar == builds;
        cl.ReadImages([s.Colour]);
        cl.EndLabel();
        return drawn;
    }
}
