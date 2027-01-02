using System;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>One small deferred frame for the goldens: the surfaces, the visibility record and the lights written
/// by hand, then the shipped froxel build, walk and film dispatches over them. Every block term is a literal set
/// here, never a knob, so the user's own <c>cx.cfg</c> cannot move the answer.</summary>
internal sealed class DeferredRigScene
{
    /// <summary>Floats per light in <see cref="Lights"/>: position and radius, then colour and the slot word.</summary>
    internal const int LightFloats = 8;

    internal int W, H;
    internal Matrix4x4 View, Proj;
    internal Vector3 Eye;
    internal float Near, Far;
    internal float[] Lights = [];
    internal RigPixel[] Pixels = [];
    /// <summary>One <c>ext1</c> per ownership slot: rgb the sheen colour, w its roughness.</summary>
    internal Vector4[] Sheen = [];
    /// <summary>The sheen one ownership slot's pixels hold of their own on the frame's left half, each as <see cref="Sheen"/> has it;
    /// a roughness below 0 is none, one past 2 a mark as skin, whose numbers the rest then is, and one past 3 a mark as strands:
    /// their strength, perceptual roughness, turn from +x as a share of a whole one, and past the 3 the second band's strength. Empty = a
    /// frame that keeps no such target.</summary>
    internal Vector4[] Cloth = [];
    /// <summary>The walk is the one that lights skin and strands, whether or not the scene has any. With a mark it always is.</summary>
    internal bool KindWalk;
    internal bool Marked(float from) => Array.Exists(Cloth, c => c.W >= from && c.W < from + 1f);
    /// <summary>The walk reads each pixel's own froxel, through the forward stages' loop, rather than its tile's list.</summary>
    internal bool NoTiles;
    /// <summary>Shadow-casting cube slots in use, each at its light's position.</summary>
    internal CubeCaster[] Cubes = [];
    /// <summary>A content author's <c>cx_deferred_cs</c> text standing in for the shipped walk; null = the shipped one.</summary>
    internal string? WalkOverride;
    /// <summary>Set by the run: the walk it drew with was <see cref="WalkOverride"/>'s, not the shipped stage it falls back to.</summary>
    internal bool WalkFromContent;
    /// <summary>The walk built without wave lockstep, as a device whose subgroups offer no ballot builds it.</summary>
    internal bool NoWave;
    /// <summary>The walk built with wave lockstep where this device offers ballot (<c>light.deferredwave 1</c>).</summary>
    internal bool Wave;
    /// <summary>Set by the run: the period line's counters -- pixels the walk lit, the entries they walked, the most one walked.</summary>
    internal (uint Pixels, uint Sum, uint Most) Walked;
    /// <summary>One part opacity per ownership slot (the record's <c>rot.w</c>); a slot past the end draws opaque.</summary>
    internal float[] PartAlpha = [];
    /// <summary>The stock point-light curve alone: no near-field core, no subsurface leak, no wrap of either kind.</summary>
    internal bool Plain;
    /// <summary>What the lightmap says of each ownership slot; none = every slot unbaked.</summary>
    internal RigChart[] Charts = [];
    /// <summary>The creatures under the cube slots' lights. A slot's map of movers is dark all over, so where a creature's
    /// shadow falls is what its sphere alone says.</summary>
    internal RigMover[] Movers = [];
    /// <summary>The froxel table built by the shipped light grid (<c>cx_alloy::light_grid</c>, its begin and record as
    /// a frame calls them) into its own table, rather than dispatched here into the rig's.</summary>
    internal bool RustGrid;
}

/// <summary>One slot's record as <c>CxChart</c> reads it: the rect on its page (page, u, v, scale), then the set numbers of the
/// four lights whose movers it has a share for.</summary>
[StructLayout(LayoutKind.Sequential)]
internal readonly record struct RigChart(Vector4 Rec, Vector4 Pick);

/// <summary>A creature's sphere (xyz, radius) and the cube slot whose light it stands in.</summary>
internal readonly record struct RigMover(int Slot, Vector4 Ball);

/// <summary>One pixel of a rig scene, in the order <c>CxRigPixel</c> reads it: the <c>CxGbuf</c> fields the twin packs,
/// the record texel's four slots and visibilities, then how far the frame depth sits past the record's (a share).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RigPixel
{
    public float Flags;
    public Vector3 N;
    public float Rough, Spec, Fresnel, Coat, CoatRough;
    public Vector3 SpecC;
    public float Slot, SpecT;
    public Vector3 DiffT;
    public float LmLum;
    public Vector4 LmMover;
    public float ViewDepth;
    public Vector3 LmShare;
    public Vector4 SurfFade, ShSlots, ShVis;
    public float Skew;
    public Vector3 AmbT;
}

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Froxel grid the rig builds its table with, at <see cref="DeferredRigScene"/>'s size: three columns, so a
    /// froxel edge falls inside a 16-pixel tile as it does on a real screen.</summary>
    private const int RigGridX = 3, RigGridY = 1, RigGridZ = 24;

    /// <summary>The fill stage's push block, <c>CxRigFill</c>: the rig's size and the two projection depth-row
    /// terms its frame depth comes from.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct RigFillPush
    {
        public int W, H;
        public float Pzz, Pzw;
    }

    /// <summary>The fill stage: each pixel's <c>CxGbuf</c> packed by the library's own <c>CxGbufPack</c>, its frame
    /// depth from the projection's depth row, and at each even pixel the record texel it heads.</summary>
    private static string RigFillText()
        => "#version 460 core\nlayout(local_size_x = 8, local_size_y = 8) in;\n"
         + "struct CxRigPixel { float flags, nx, ny, nz, rough, spec, fresnel, coat, coatRough, specCr, specCg, specCb, slot, specT,"
         + " diffTr, diffTg, diffTb, lmLum, lmMover0, lmMover1, lmMover2, lmMover3, viewDepth, lmShareR, lmShareG, lmShareB,"
         + " fadeX, fadeY, fadeZ, fadeW, sl0, sl1, sl2, sl3, vis0, vis1, vis2, vis3, skew, ambTr, ambTg, ambTb; };\n"
         // uLmPages gates the lightmap samplers, which the fill never reaches: a const 0 folds them out
         + ShaderSource.Get("cx_chartbuf.glsl").Replace("uniform int uLmPages;", "const int uLmPages = 0;", StringComparison.Ordinal)
         + ShaderSource.Get("cx_gbuf.glsl") + ShaderSource.Get("cx_shrec.glsl")
         + $"layout(std430, binding = {SsboSlots.GoldenIn}) readonly buffer CxRigPixels {{ CxRigPixel uPx[]; }};\n"
         + $"layout(std430, binding = {SsboSlots.GoldenOut}) readonly buffer CxRigCloth {{ vec4 uCloth[]; }};\n" + """
           layout(rgba32ui, binding = 0) uniform writeonly uimage2D uG0;
           layout(rgba32ui, binding = 1) uniform writeonly uimage2D uG1;
           layout(rg32ui, binding = 2) uniform writeonly uimage2D uG2;
           layout(r32f, binding = 3) uniform writeonly image2D uDepthOut;
           layout(rgba8, binding = 4) uniform writeonly image2D uVisOut;
           layout(rg32ui, binding = 5) uniform writeonly uimage2D uKeyOut;
           layout(r32ui, binding = 6) uniform writeonly uimage2D uG3;
           layout(push_constant) uniform CxRigFill { int uW, uH; float uPzz, uPzw; };
           void main()
           {
               ivec2 p = ivec2(gl_GlobalInvocationID.xy);
               if (p.x >= uW || p.y >= uH) return;
               CxRigPixel r = uPx[p.y * uW + p.x];
               CxGbuf g;
               g.flags = uint(r.flags);
               g.N = vec3(r.nx, r.ny, r.nz);
               g.rough = r.rough; g.spec = r.spec; g.fresnel = r.fresnel;
               g.coat = r.coat; g.coatRough = r.coatRough;
               g.specC = vec3(r.specCr, r.specCg, r.specCb);
               g.slot = int(r.slot);
               g.specT = r.specT;
               g.diffT = vec3(r.diffTr, r.diffTg, r.diffTb);
               g.lmLum = r.lmLum;
               g.lmTexel = 0.0;
               g.lmMover = vec4(r.lmMover0, r.lmMover1, r.lmMover2, r.lmMover3);
               g.lmPick = vec4(-1.0);
               g.viewDepth = r.viewDepth;
               g.lmShare = vec3(r.lmShareR, r.lmShareG, r.lmShareB);
               g.surfFade = vec4(r.fadeX, r.fadeY, r.fadeZ, r.fadeW);
               g.ambT = vec3(r.ambTr, r.ambTg, r.ambTb);
               uvec4 w0, w1; uvec2 w2;
               CxGbufPack(g, w0, w1, w2);
               imageStore(uG0, p, w0);
               imageStore(uG1, p, w1);
               imageStore(uG2, p, uvec4(w2, 0u, 0u));
               vec4 cloth = g.slot < uCloth.length() && p.x < uW / 2 ? uCloth[g.slot] : vec4(-1.0);
               vec3 along = normalize(vec3(1.0, 0.0, 0.0) - g.N * g.N.x);
               float turn = cloth.z * 6.2831853;
               uint own = cloth.w >= 3.0 ? CxGbStrandPack(CxGbNormalPack(g.N), CxGbStrand(cos(turn) * along + sin(turn) * cross(g.N, along),
                                                                                          cloth.x, cloth.y * cloth.y, cloth.w - 3.0))
                        : cloth.w >= 2.0 ? CxGbMarkPack(CX_GB_LAYER_SKIN, cloth.xyz)
                        : cloth.w >= 0.0 ? CxGbClothPack(cloth.rgb, cloth.w) : CX_GB_LAYER_NONE;
               imageStore(uG3, p, uvec4(CxGbWaterPack(0.4) | own));
               float d = g.viewDepth > 0.0 ? uPzw / (g.viewDepth * (1.0 + r.skew)) - uPzz : 0.0;
               imageStore(uDepthOut, p, vec4(d));
               if ((p.x & 1) == 0 && (p.y & 1) == 0)
               {
                   ivec4 sl = ivec4(r.sl0, r.sl1, r.sl2, r.sl3);
                   imageStore(uVisOut, p >> 1, vec4(r.vis0, r.vis1, r.vis2, r.vis3));
                   imageStore(uKeyOut, p >> 1, uvec4(CxShPackSlots(sl), g.viewDepth > 0.0 ? CxShPackKey(g.viewDepth, g.N) : 0u, 0u, 0u));
               }
           }
           """;

    /// <summary>The device resources one rig run holds, destroyed together.</summary>
    private sealed class RigFrame
    {
        public ImageId G0, G1, G2, G3, Depth, Vis, Key, Hdr, Rec;
        public BufferId Lights, Counts, Idx, Movers, Stats, Draws, Cloth, Chart, Pass, Def, LooseWalk, LooseFilm, LooseBuild, ZeroUbo, Read;
        /// <summary>The froxel table the walk reads: the rig's own, or the light grid's, which the grid keeps.</summary>
        public BufferId WalkCounts, WalkIdx, WalkMovers;
        public ImageId Tex2D, TexU2D, Tex2DArray, Depth2DArray, TexCube, TexCubeArray, DepthCubeArray, Tex3D;
        /// <summary>The half-size share the mover debt answers with, and its lights' map of movers: null in a scene with none.</summary>
        public ImageId Debt, MoverCubes;
        public SamplerId Linear, Shadow;

        public void Destroy(VkBackend vk)
        {
            foreach (ImageId i in (ReadOnlySpan<ImageId>)[G0, G1, G2, G3, Depth, Vis, Key, Hdr, Rec, Tex2D, TexU2D, Tex2DArray,
                                                          Depth2DArray, TexCube, TexCubeArray, DepthCubeArray, Tex3D, Debt, MoverCubes]) vk.Destroy(i);
            foreach (BufferId b in (ReadOnlySpan<BufferId>)[Lights, Counts, Idx, Movers, Stats, Draws, Cloth, Chart, Pass, Def,
                                                            LooseWalk, LooseFilm, LooseBuild, ZeroUbo, Read]) vk.Destroy(b);
        }
    }

    /// <summary>The scene's walk: slot <paramref name="slot"/>, over the scene's own text of it where it has one.</summary>
    private static VkDefStage? RigWalk(VkBackend vk, byte slot, DeferredRigScene sc)
    {
        Func<string, ushort, byte[]?>? saved = ShaderResource.FreshLooseOverride;
        try
        {
            if (sc.WalkOverride is { } text)
                ShaderResource.FreshLooseOverride = (r, type) => type == ShaderResource.ResTypeShd && r == DeferredLights.ShdCs ? Encoding.UTF8.GetBytes(text) : null;
            VkDefStage? walk = VkDefOwned(vk, RustHost.PassDeferred, slot);
            sc.WalkFromContent = sc.WalkOverride != null && walk is { External: true };
            return walk;
        }
        finally { ShaderResource.FreshLooseOverride = saved; }
    }

    /// <summary>The scene's HDR target after the walk and the film pass, as RGBA halves widened to floats, row by
    /// row from the top; null (logged) when a stage or a resource was refused.</summary>
    internal static float[]? DeferredRig(VkBackend vk, DeferredRigScene sc, ExtenderLog log)
    {
        bool wave = sc.Wave && !sc.NoWave && vk.WaveOps;
        bool kinds = sc.KindWalk || sc.Marked(2f) || sc.Marked(3f);
        VkDefStage? walk = RigWalk(vk, kinds ? wave ? RustHost.DefSlotKindWave : RustHost.DefSlotKind : wave ? RustHost.DefSlotWave : RustHost.DefSlotWalk, sc);
        VkDefStage? film = VkDefOwned(vk, RustHost.PassDeferred, wave ? RustHost.DefSlotWaveFilm : RustHost.DefSlotFilm);
        VkDefStage? build = VkDefOwned(vk, RustHost.PassLightGrid, RustHost.LightGridSlotCluster);
        PipelineId fill = vk.CreateCompute(RigFillText(), "rig fill");
        var f = new RigFrame();
        float[]? got = null;
        try
        {
            if (walk == null || film == null || build == null || fill.IsNull || !RigMake(vk, sc, f)) return null;
            got = RigRun(vk, sc, f, walk, film, build, fill, log);
        }
        finally
        {
            f.Destroy(vk);
            vk.Destroy(fill);
            foreach (VkDefStage? s in (ReadOnlySpan<VkDefStage?>)[walk, film, build])
                if (s != null) vk.Destroy(s.Pipe);
        }
        return got;
    }

    /// <summary>Every image and buffer of one run, the light records and draw records uploaded. False when one
    /// was refused.</summary>
    private static bool RigMake(VkBackend vk, DeferredRigScene sc, RigFrame f)
    {
        int w = sc.W, h = sc.H, rw = (w + 1) / 2, rh = (h + 1) / 2;
        const ImageUse both = ImageUse.Storage | ImageUse.Sampled;
        f.G0 = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba32Ui, w, h, 1, 1, 1, 1, both, "rig g0"));
        f.G1 = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba32Ui, w, h, 1, 1, 1, 1, both, "rig g1"));
        f.G2 = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg32Ui, w, h, 1, 1, 1, 1, both, "rig g2"));
        f.G3 = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R32Ui, w, h, 1, 1, 1, 1, both, "rig g3"));
        f.Depth = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R32F, w, h, 1, 1, 1, 1, both, "rig depth"));
        f.Vis = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, rw, rh, 1, 1, 1, 1, both, "rig shadow record"));
        f.Key = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg32Ui, rw, rh, 1, 1, 1, 1, both, "rig shadow key"));
        f.Hdr = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, w, h, 1, 1, 1, 1, both | ImageUse.CopySrc | ImageUse.CopyDst, "rig hdr"));
        f.Rec = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba32Ui, w, h, 1, 1, 1, 1, both, "rig light record"));
        int clusters = RigGridX * RigGridY * RigGridZ;
        f.Lights = RigBuffer(vk, MemoryMarshal.AsBytes(sc.Lights.AsSpan()), BufferUse.Storage, "rig lights");
        f.Counts = vk.CreateBuffer(new BufferDesc(clusters * AlloyLights.ClusterHeadWords * sizeof(uint), BufferUse.Storage, MemoryKind.Device, "rig froxel heads"));
        f.Idx = vk.CreateBuffer(new BufferDesc((long)clusters * AlloyLights.ClusterCap * sizeof(uint), BufferUse.Storage, MemoryKind.Device, "rig froxel lists"));
        f.Movers = sc.Movers.Length > 0 ? RigBuffer(vk, MemoryMarshal.AsBytes(RigBalls(sc)), BufferUse.Storage, "rig movers")
                 : vk.CreateBuffer(new BufferDesc(CasterPass.MaxCubes * CasterPass.DynSpheres * 16, BufferUse.Storage, MemoryKind.Device, "rig movers"));
        f.Stats = vk.CreateBuffer(new BufferDesc(VkDefStatsWords * sizeof(uint), BufferUse.Storage | BufferUse.CopySrc,
                                                 MemoryKind.Device, "rig stats"));
        int slots = Math.Max(sc.Sheen.Length, 1);
        slots = Math.Max(slots, sc.PartAlpha.Length);
        var draws = new DrawRecordBlock[slots];
        for (int i = 0; i < slots; i++) draws[i].Alpha = i < sc.PartAlpha.Length ? sc.PartAlpha[i] : 1f;
        for (int i = 0; i < sc.Sheen.Length; i++) draws[i].Ext.Ext1 = sc.Sheen[i];
        f.Draws = RigBuffer(vk, MemoryMarshal.AsBytes(draws.AsSpan()), BufferUse.Storage, "rig draws");
        f.Cloth = RigBuffer(vk, MemoryMarshal.AsBytes((sc.Cloth.Length > 0 ? sc.Cloth : [-Vector4.One]).AsSpan()), BufferUse.Storage, "rig cloth");
        f.Chart = sc.Charts.Length > 0 ? RigBuffer(vk, MemoryMarshal.AsBytes(sc.Charts.AsSpan()), BufferUse.Storage, "rig chart")
                : vk.CreateBuffer(new BufferDesc(slots * LightmapBake.RecFloats * sizeof(float) * 2, BufferUse.Storage, MemoryKind.Device, "rig chart"));
        f.Pass = vk.CreateBuffer(new BufferDesc(PassBytes, BufferUse.Uniform, MemoryKind.Upload, "rig pass block"));
        f.Def = vk.CreateBuffer(new BufferDesc(Std140.BlockBytes<DeferredBlock>(), BufferUse.Uniform, MemoryKind.Upload, "rig deferred block"));
        f.ZeroUbo = vk.CreateBuffer(new BufferDesc(ZeroUboBytes, BufferUse.Uniform, MemoryKind.Device, "rig zero block"));
        f.Read = vk.CreateBuffer(new BufferDesc((long)w * h * 8, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "rig hdr read"));
        f.Linear = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Clamp));
        f.Shadow = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Clamp, GlDepth.NearerOrEqual));
        f.Tex2D = VkStandIn(vk, ImageKind.Tex2D, Format.Rgba8, 1, "rig 2D");
        f.TexU2D = VkStandIn(vk, ImageKind.Tex2D, Format.Rgba32Ui, 1, "rig uint 2D");
        f.Tex2DArray = VkStandIn(vk, ImageKind.Tex2DArray, Format.Rgba8, 1, "rig 2D array");
        f.Tex3D = VkStandIn(vk, ImageKind.Tex3D, Format.Rgba8, 1, "rig 3D");
        f.TexCube = VkStandIn(vk, ImageKind.Cube, Format.Rgba8, 6, "rig cube");
        f.TexCubeArray = VkStandIn(vk, ImageKind.CubeArray, Format.Rgba8, 6, "rig cube array");
        f.Depth2DArray = VkStandIn(vk, ImageKind.Tex2DArray, Format.D32F, 1, "rig shadow array");
        f.DepthCubeArray = VkStandIn(vk, ImageKind.CubeArray, Format.D32F, 6, "rig shadow cube array");
        return !(f.G0.IsNull || f.G1.IsNull || f.G2.IsNull || f.G3.IsNull || f.Cloth.IsNull || f.Depth.IsNull || f.Vis.IsNull || f.Key.IsNull || f.Hdr.IsNull
                 || f.Rec.IsNull || f.Lights.IsNull || f.Counts.IsNull || f.Idx.IsNull || f.Movers.IsNull || f.Stats.IsNull
                 || f.Draws.IsNull || f.Chart.IsNull || f.Pass.IsNull || f.Def.IsNull || f.ZeroUbo.IsNull || f.Read.IsNull
                 || f.Linear.IsNull || f.Shadow.IsNull || f.Tex2D.IsNull || f.TexU2D.IsNull || f.Tex2DArray.IsNull
                 || f.Tex3D.IsNull || f.TexCube.IsNull || f.TexCubeArray.IsNull || f.Depth2DArray.IsNull || f.DepthCubeArray.IsNull);
    }

    /// <summary>A device buffer of <paramref name="bytes"/>, filled; at least one word so an empty scene still binds.</summary>
    private static BufferId RigBuffer(VkBackend vk, ReadOnlySpan<byte> bytes, BufferUse use, string label)
    {
        BufferId b = vk.CreateBuffer(new BufferDesc(Math.Max(bytes.Length, 16), use | BufferUse.CopyDst, MemoryKind.Device, label));
        if (b.IsNull) return b;
        var cl = new CommandList(label, Math.Max(bytes.Length, 16) + 4096);
        cl.ZeroBuffer(b);
        if (bytes.Length > 0) cl.UpdateBuffer(b, 0, bytes);
        if (vk.Submit(cl)) return b;
        vk.Destroy(b);
        return default;
    }

    /// <summary>The fill, the froxel build, the walk and the film pass in one submit, then the HDR target read back.</summary>
    private static float[]? RigRun(VkBackend vk, DeferredRigScene sc, RigFrame f, VkDefStage walk, VkDefStage film,
                                   VkDefStage build, PipelineId fill, ExtenderLog log)
    {
        int w = sc.W, h = sc.H, lights = sc.Lights.Length / DeferredRigScene.LightFloats;
        Matrix4x4 vp = sc.View * sc.Proj;
        if (!Matrix4x4.Invert(vp, out Matrix4x4 invVp)) return null;
        RigBlocks(sc, invVp, out byte[] pass, out byte[] def);
        f.LooseWalk = RigLoose(vk, walk, sc, lights, w);
        f.LooseFilm = RigLoose(vk, film, sc, lights, w);
        f.LooseBuild = RigLoose(vk, build, sc, lights, w);
        BufferId cases = RigBuffer(vk, MemoryMarshal.AsBytes(sc.Pixels.AsSpan()), BufferUse.Storage, "rig pixels");
        if (cases.IsNull || f.LooseWalk.IsNull || f.LooseFilm.IsNull || f.LooseBuild.IsNull) { vk.Destroy(cases); return null; }
        var cl = new CommandList("rig frame", 1 << 20, log);
        cl.UpdateBuffer(f.Pass, 0, pass);
        cl.UpdateBuffer(f.Def, 0, def);
        cl.ClearImage(f.Hdr);
        cl.ZeroBuffer(f.Stats);

        RigFill(cl, sc, f, fill, cases);
        (f.WalkCounts, f.WalkIdx, f.WalkMovers) = (f.Counts, f.Idx, f.Movers);
        if (sc.RustGrid)
        {
            if (!RigRustGrid(vk, cl, f, lights, log)) { vk.Destroy(cases); return null; }
        }
        else
        {
            cl.SetPipeline(build.Pipe);
            cl.BindSet(0, new BindSet([new BufferBinding(UboSlots.Loose, f.LooseBuild)],
                [new BufferBinding(SsboSlots.Lights, f.Lights), new BufferBinding(SsboSlots.ClusterCount, f.Counts),
                 new BufferBinding(SsboSlots.ClusterIdx, f.Idx), new BufferBinding(SsboSlots.Movers, f.Movers),
                 new BufferBinding(SsboSlots.LightStats, f.Stats)], default, default));
            cl.Dispatch((RigGridX * RigGridY * RigGridZ + AlloyLights.GroupSize - 1) / AlloyLights.GroupSize);
        }

        cl.ReadImages([f.G0, f.G1, f.G2, f.G3, f.Depth, f.Vis, f.Key]);
        cl.SetPipeline(walk.Pipe);
        RigBind(cl, walk, f, f.LooseWalk);
        cl.Dispatch((w + VkDefGroup - 1) / VkDefGroup, (h + VkDefGroup - 1) / VkDefGroup);
        cl.SetPipeline(film.Pipe);
        RigBind(cl, film, f, f.LooseFilm);
        cl.Dispatch((w + VkDefGroup - 1) / VkDefGroup, (h + VkDefGroup - 1) / VkDefGroup);
        cl.CopyImageToBuffer(new CopyToBufferCmd(f.Hdr, new ImageRegion(0, 0, 0, 0), w, h, f.Read, 0));
        var halves = new Half[w * h * 4];
        var stats = new uint[VkDefStatsWords];
        bool ok = vk.Submit(cl) && vk.ReadBack(f.Read, MemoryMarshal.AsBytes(halves.AsSpan()))
                  && vk.ReadBack(f.Stats, MemoryMarshal.AsBytes(stats.AsSpan()));
        sc.Walked = (stats[VkDefWalkWord], stats[VkDefWalkWord + 1], stats[VkDefWalkWord + 2]);
        vk.Destroy(cases);
        if (!ok) return null;
        var px = new float[halves.Length];
        for (int i = 0; i < px.Length; i++) px[i] = (float)halves[i];
        log.Info($"AlloyRenderer: rig frame {w}x{h}, {lights} lights, {sc.Cubes.Length} shadow cubes"
               + (sc.WalkOverride != null ? ", the walk from a content override" : ""));
        return px;
    }

    /// <summary>The scene's surfaces into the G-buffer, the frame depth and the shadow record.</summary>
    private static void RigFill(CommandList cl, DeferredRigScene sc, RigFrame f, PipelineId fill, BufferId cases)
    {
        cl.SetPipeline(fill);
        cl.BindSet(0, new BindSet(default, [new BufferBinding(SsboSlots.GoldenIn, cases), new BufferBinding(SsboSlots.GoldenOut, f.Cloth),
                                              new BufferBinding(SsboSlots.Chart, f.Chart)],
            default, [new ImageBinding(0, f.G0), new ImageBinding(1, f.G1), new ImageBinding(2, f.G2), new ImageBinding(3, f.Depth),
                      new ImageBinding(4, f.Vis), new ImageBinding(5, f.Key), new ImageBinding(6, f.G3)]));
        var fp = new RigFillPush { W = sc.W, H = sc.H, Pzz = sc.Proj.M33, Pzw = sc.Proj.M43 };
        cl.PushConstants(0, MemoryMarshal.AsBytes(new ReadOnlySpan<RigFillPush>(in fp)));
        cl.Dispatch((sc.W + 7) / 8, (sc.H + 7) / 8);
    }

    /// <summary>The light grid's table, volume and stages on <paramref name="vk"/> destroyed, after a golden's frames
    /// through <see cref="DeferredRigScene.RustGrid"/>: the next frame makes them again.</summary>
    internal static void RigGridRelease(VkBackend vk)
    {
        VkClusterDropPrograms(vk);
        RustAlloyLightGridOut o;
        RustHost.cxrs_alloy_light_grid_release(vk.Handle, &o);
        _vkcl.Grid = o.View;
    }

    /// <summary>No mover spheres, at the length a frame sends: the rig's scenes have no moving caster.</summary>
    private static readonly float[] RigSpheres = new float[CasterPass.MaxCubes * CasterPass.DynSpheres * 4];

    /// <summary>The froxel build through the light grid's begin and record, as a frame calls them, at the table size a
    /// frame asks for, over the rig's records and its build block; the walk then reads the grid's table. False
    /// (logged) when the grid recorded nothing.</summary>
    private static bool RigRustGrid(VkBackend vk, CommandList cl, RigFrame f, int lights, ExtenderLog log)
    {
        var g = new RustAlloyClusterFrame
        {
            Clusters = AlloyLights.Clusters, HeadWords = AlloyLights.ClusterHeadWords, Cap = AlloyLights.ClusterCap,
            Group = AlloyLights.GroupSize, MoverFloats = RigSpheres.Length,
            GridX = RigGridX, GridY = RigGridY, GridZ = RigGridZ, Lights = lights, Ran = 1,
        };
        // a generation no frame sends, so the zeros go up whatever a frame sent before
        if (VkClusterBegin(vk, VkClusterOn(vk), ref g) == null
            || !VkClusterRecord(cl, new BufferBinding(UboSlots.Loose, f.LooseBuild), f.Lights, RigSpheres, int.MinValue))
        {
            log.Info("AlloyRenderer: rig frame -- the light grid recorded no froxel build");
            return false;
        }
        (f.WalkCounts, f.WalkIdx, f.WalkMovers) = (_vkcl.Grid.Counts, _vkcl.Grid.Idx, _vkcl.Grid.Movers);
        return true;
    }

    /// <summary>The pass block and the deferred block, every term a literal of this rig.</summary>
    private static void RigBlocks(DeferredRigScene sc, in Matrix4x4 invVp, out byte[] pass, out byte[] def)
    {
        int w = sc.W, h = sc.H, lights = sc.Lights.Length / DeferredRigScene.LightFloats;
        var pb = default(PassBlock);
        for (int i = 0; i < sc.Cubes.Length; i++) { pb.Light[i] = sc.Cubes[i]; pb.Fade[i].Value = 1f; }
        foreach (RigMover m in sc.Movers) pb.DynPage[m.Slot].Value = 1f;
        if (sc.Movers.Length > 0) pb.LocalPlane = new Vector2(0.3f, 1f / 512f);
        pb.LocalSoft = new Vector4(2f, 0f, 0f, 4f);
        pb.LocalFloor = 0.1f;
        pb.Ambient = new Vector3(0.2f);
        pb.Tile = new Vector4(0f, 0f, (float)w / RigGridX, (float)h / RigGridY);
        pb.GridX = RigGridX; pb.GridY = RigGridY; pb.GridZ = RigGridZ;
        pb.Reach = 0.8f;
        pb.Falloff = new Vector3(1f, 0.15f, 1f);
        pb.Wrap = 1f;
        pb.Z = new Vector2(sc.Near, sc.Far);
        pb.Hot = new Vector2(0.3f, 0.2f);
        pb.Sss = new Vector2(0.2f, 0.25f);
        pb.WrapN = 0.05f;
        pb.DayDim = 1f;
        if (sc.Plain) { pb.Hot = Vector2.Zero; pb.Sss = Vector2.Zero; pb.Wrap = 0f; pb.WrapN = 0f; }
        pb.Relevance = new Vector2(0.01f, 0.02f);
        pb.Bounds = 1f;
        pb.ShBudget = 4f;
        pb.LightFloor = 0.0003f;
        pass = new byte[PassBytes];
        MemoryMarshal.Write(pass, in pb);

        var b = new DeferredBlock
        {
            InvVp = invVp, Proj = sc.Proj, View = sc.View, EyePos = sc.Eye, Tiles = VkDefTiles(!sc.NoTiles, true, lights),
            Rect = new Int4(0, 0, w, h), ShSize = new Int2((w + 1) / 2, (h + 1) / 2), LightCount = lights, ShRes = 2,
            Layers = new Int4(sc.Cloth.Length > 0 ? 1 : 0, sc.Marked(2f) ? 1 : 0, sc.Marked(3f) ? 1 : 0, 0),
        };
        def = new byte[Std140.BlockBytes<DeferredBlock>()];
        MemoryMarshal.Write(def, in b);
    }

    /// <summary>Stage <paramref name="st"/>'s loose block filled with the rig's literals, on a buffer of its own.</summary>
    private static BufferId RigLoose(VkBackend vk, VkDefStage st, DeferredRigScene sc, int lights, int w)
    {
        byte[] loose = new FixtureBlock(st.Members, st.BlockBytes)
            .Set("uLocalCubes", sc.Cubes.Length)
            .Set("uMaterial", 1f, 0.5f, 1f, 0f)
            .Set("uLightOcc", [1f, GlossyRough])
            .Set("uLmMovers", 0)
            .Set("uView", sc.View)
            .Set("uGrid", [RigGridX, RigGridY, RigGridZ])
            .Set("uProjXY", [sc.Proj.M11, sc.Proj.M22])
            .Set("uZ", [sc.Near, sc.Far])
            .Set("uLightCount", lights)
            .Set("uReach", 0.8f)
            .Set("uLightFloor", [0.0003f, 1f])
            .Set("uBinCap", 0)
            .Set("uAtten", [0f, 0f])
            .Set("uHot", [0f, 0f])
            .Set("uRel", [0.01f, 0.8f])
            .Set("uPad", [2f / w, 2f / sc.H])
            .Set("uTally", 0)
            .Set("uWalkCount", 1)
            .SetEach("uSlotLight", RigSlotLights(sc))
            .Bytes;
        return RigBuffer(vk, loose, BufferUse.Uniform, "rig loose");
    }

    /// <summary>A deferred stage's set 0 over the rig's frame: the same routing as Rust's (<c>cx_alloy::deferred::plan</c>), onto
    /// the rig's own resources and stand-ins.</summary>
    private static void RigBind(CommandList cl, VkDefStage st, RigFrame f, BufferId loose)
    {
        Span<BufferBinding> ubo = stackalloc BufferBinding[(int)UboSlots.Budget];
        Span<BufferBinding> ssbo = stackalloc BufferBinding[(int)SsboSlots.Budget];
        Span<ImageBinding> sampled = stackalloc ImageBinding[48];
        Span<ImageBinding> images = stackalloc ImageBinding[8];
        int nu = 0, ns = 0, nt = 0, ni = 0;
        foreach (VkOpaque o in st.Opaques)
        {
            if (o.Set != 0) continue;
            switch (o.Kind)
            {
                case VkBindKind.UniformBlock:
                    ubo[nu++] = new BufferBinding(o.Binding, o.Binding == UboSlots.Loose ? loose
                        : o.Binding == UboSlots.Pass ? f.Pass : o.Binding == UboSlots.Deferred ? f.Def : f.ZeroUbo);
                    break;
                case VkBindKind.StorageBlock:
                    ssbo[ns++] = new BufferBinding(o.Binding, o.Binding switch
                    {
                        SsboSlots.Draw => f.Draws,
                        SsboSlots.Lights => f.Lights,
                        SsboSlots.ClusterCount => f.WalkCounts,
                        SsboSlots.ClusterIdx => f.WalkIdx,
                        SsboSlots.Movers => f.WalkMovers,
                        SsboSlots.Chart => f.Chart,
                        _ => f.Stats,
                    });
                    break;
                case VkBindKind.StorageImage:
                    images[ni++] = new ImageBinding(o.Binding, o.Name == "uMoverOccOut" ? f.Debt : o.Binding == 0 ? f.Hdr : f.Rec, default, 0);
                    break;
                default:
                    sampled[nt++] = o.Binding switch
                    {
                        TextureSlots.Gbuf0 => new ImageBinding(o.Binding, f.G0),
                        TextureSlots.Gbuf1 => new ImageBinding(o.Binding, f.G1),
                        TextureSlots.Gbuf2 => new ImageBinding(o.Binding, f.G2),
                        TextureSlots.Gbuf3 => new ImageBinding(o.Binding, f.G3),
                        TextureSlots.GbufDepth => new ImageBinding(o.Binding, f.Depth),
                        TextureSlots.ShadowVis => new ImageBinding(o.Binding, f.Vis),
                        TextureSlots.ShadowKey => new ImageBinding(o.Binding, f.Key),
                        _ => o.Type switch
                        {
                            "usampler2D" => new ImageBinding(o.Binding, f.TexU2D),
                            "sampler2DArray" => new ImageBinding(o.Binding, f.Tex2DArray, f.Linear),
                            "sampler2DArrayShadow" => new ImageBinding(o.Binding, f.Depth2DArray, f.Shadow),
                            "samplerCube" => new ImageBinding(o.Binding, f.TexCube, f.Linear),
                            "samplerCubeArray" => new ImageBinding(o.Binding, f.DepthCubeArray, f.Linear),
                            "samplerCubeArrayShadow" => new ImageBinding(o.Binding, o.Name == "uLocalDynShadow" && !f.MoverCubes.IsNull ? f.MoverCubes : f.DepthCubeArray, f.Shadow),
                            "sampler3D" => new ImageBinding(o.Binding, f.Tex3D, f.Linear),
                            _ => new ImageBinding(o.Binding, f.Tex2D, f.Linear),
                        },
                    };
                    break;
            }
        }
        cl.BindSet(0, new BindSet(ubo[..nu], ssbo[..ns], sampled[..nt], images[..ni]));
    }
}
