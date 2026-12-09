using System;
using System.Diagnostics;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The air pass (<c>air</c>) on Vulkan: independent of <see cref="VkDeferred"/> so ground dust, mist, curling wind
/// ribbons and air particles run in any area, with zero point lights or with deferred lighting disabled.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Shared program, pipeline, buffer and loose-uniform state for a Vulkan air graphics layer.</summary>
    private sealed class VkAirGfxSlot
    {
        public VkProg? Prog;
        public PipelineId Pipe;
        public bool Failed;
        public BufferId Buf;
        public long Cap;
        public int ViewLoc = -1, ProjLoc = -1, IndoorsLoc = -1, SoftOnLoc = -1, RibbonTintLoc = -1;
        public int CubesLoc = -1, LocalMediaLoc = -1, SunMediaLoc = -1;
        public int MaterialLoc = -1, LightOccLoc = -1, LmMoversLoc = -1;
        public FeatLoc Feat;
    }

    /// <summary>All Vulkan resources, buffers and pass-order state for the air pass.</summary>
    private sealed class VkAirState
    {
        public VkBackend? Dev;
        public BufferId Def;
        public VkDefStage? Dust;
        public VkProg? DustUpProg;
        public PipelineId DustUpPipe;
        public bool DustFailed;
        public int AirWindDirLoc = -1, AirPlaceTintLoc = -1, DustLocalMediaLoc = -1;
        public int AirHiddenLoc = -1, AirTilesLoc = -1, AirBoundsXYLoc = -1;
        public int AirWaveCountLoc = -1, AirWavePosLoc = -1, AirWaveParamLoc = -1, AirWaveTintLoc = -1;
        public int AirWaveReachALoc = -1, AirWaveReachBLoc = -1;
        public int AirWakeCountLoc = -1, AirWakeStartLoc = -1, AirWakeEndLoc = -1, AirWakeTintLoc = -1;
        public BufferId Air;
        public readonly byte[] AirBytes = new byte[GroundMist.PackedBytes];
        public int AirGen = int.MinValue, AirPlanesGen = int.MinValue;
        public long AirLastPackTicks;
        public ImageId AirNoise;
        public SamplerId AirNoiseSamp;

        public ImageId DustLo, DustDepth;
        public int DustW, DustH;

        public CommandList? Side;
        public readonly VkAirGfxSlot Parts = new();
        public readonly VkAirGfxSlot Ribbons = new();
        public readonly AirPartRec[] PartData = new AirPartRec[AirScene.MaxPackedParts];
        public readonly AirRibbonSeg[] RibbonData = new AirRibbonSeg[AirScene.MaxRibbonSegs];
        public readonly Vector4[] WavePos = new Vector4[AirScene.MaxWaves];
        public readonly Vector4[] WaveParam = new Vector4[AirScene.MaxWaves];
        public readonly Vector4[] WaveTint = new Vector4[AirScene.MaxWaves];
        public readonly Vector4[] WaveReachA = new Vector4[AirScene.MaxWaves];
        public readonly Vector4[] WaveReachB = new Vector4[AirScene.MaxWaves];
        public readonly Vector4[] WakeStart = new Vector4[AirScene.MaxWakes];
        public readonly Vector4[] WakeEnd = new Vector4[AirScene.MaxWakes];
        public readonly Vector4[] WakeTint = new Vector4[AirScene.MaxWakes];

        public int AirAt = -1;
        public bool AirToldOrder, AirToldUnder;
    }

    private static VkAirState _vkAir = new();
    private static readonly long AirPackIntervalTicks = Math.Max(Stopwatch.Frequency / 15, 1L);

    /// <summary>Drop all compiled Vulkan air pass programs and pipelines on <paramref name="vk"/> while preserving buffers, noise and dust images.</summary>
    private static void VkAirDropPrograms(VkBackend vk)
    {
        VkAirState s = _vkAir;
        if (s.Dev != vk) return;
        VkDefStageFree(vk, ref s.Dust);
        vk.Destroy(s.DustUpPipe); s.DustUpPipe = default;
        VkProgFree(vk, s.DustUpProg); s.DustUpProg = null;
        s.DustFailed = false;
        vk.Destroy(s.Parts.Pipe); s.Parts.Pipe = default;
        VkProgFree(vk, s.Parts.Prog); s.Parts.Prog = null;
        s.Parts.Failed = false;
        vk.Destroy(s.Ribbons.Pipe); s.Ribbons.Pipe = default;
        VkProgFree(vk, s.Ribbons.Prog); s.Ribbons.Prog = null;
        s.Ribbons.Failed = false;
    }

    /// <summary>The define giving both dust stages the block size the pass allocates the dust image at.</summary>
    internal static readonly string VkAirDiv = $"CX_AIR_DIV {AirScene.DustDiv}";

    /// <summary>Run the complete air pass into <paramref name="cl"/> after the world passes finish.</summary>
    private static bool VkAirPass(VkBackend vk, CommandList cl, VkColourState c, in Matrix4x4 vp,
                                  in Matrix4x4 view, in Matrix4x4 proj, int* viewport, float near, float far,
                                  ExtenderLog log)
    {
        VkAirState s = _vkAir;
        if (s.Dev != vk) _vkAir = s = new VkAirState { Dev = vk };
        int w = viewport[2], h = viewport[3];
        bool wantDust = AirScene.Lies;
        bool wantParts = AirScene.HasParticles;
        bool wantRibbons = AirScene.HasRibbons;
        if (_capturing || w <= 0 || h <= 0 || (!wantDust && !wantParts && !wantRibbons))
            return true;
        if (!Matrix4x4.Invert(vp, out Matrix4x4 invVp) || !Matrix4x4.Invert(view, out Matrix4x4 camToWorld)) return true;
        Vector3 eye = camToWorld.Translation;
        if (s.Def.IsNull)
        {
            s.Def = vk.CreateBuffer(new BufferDesc(Std140.BlockBytes<DeferredBlock>(), BufferUse.Uniform,
                                                   MemoryKind.Upload, "vk air deferred block"));
            if (s.Def.IsNull) return true;
        }

        bool dust = wantDust && VkAirEnsureDust(vk, s, w, h, log);

        int ribbonCount = wantRibbons && VkAirEnsureGfx(vk, s.Ribbons, AirScene.RibbonVs, AirScene.RibbonFs, "vk air ribbons", log)
            ? AirScene.PackRibbons(s.RibbonData) : 0;
        int partCount = wantParts && VkAirEnsureGfx(vk, s.Parts, AirScene.PartVs, AirScene.PartFs, "vk air particles", log)
            ? AirScene.PackAllParticles(s.PartData) : 0;

        if (!dust && ribbonCount == 0 && partCount == 0) return true;

        VkCopyDepth(cl, c);
        ImageId depthTex = !c.DepthRead.IsNull ? c.DepthRead : c.Depth;
        if (!c.DepthRead.IsNull) cl.ReadImages([c.DepthRead]);

        if (ribbonCount > 0)
        {
            ReadOnlySpan<byte> rBytes = MemoryMarshal.AsBytes(s.RibbonData.AsSpan(0, ribbonCount * AirScene.RibbonSegs));
            if (!HeldBuffer.Doubled(vk, ref s.Ribbons.Buf, ref s.Ribbons.Cap, Math.Max(rBytes.Length, 64), BufferUse.Storage, MemoryKind.Upload, "vk air ribbons"))
                ribbonCount = 0;
            else cl.UpdateBuffer(s.Ribbons.Buf, 0, rBytes);
        }
        if (partCount > 0)
        {
            ReadOnlySpan<byte> pBytes = MemoryMarshal.AsBytes(s.PartData.AsSpan(0, partCount));
            if (!HeldBuffer.Doubled(vk, ref s.Parts.Buf, ref s.Parts.Cap, Math.Max(pBytes.Length, 64), BufferUse.Storage, MemoryKind.Upload, "vk air particles"))
                partCount = 0;
            else cl.UpdateBuffer(s.Parts.Buf, 0, pBytes);
        }
        if (dust)
        {
            int lights = VkDeferredLights().IsNull ? 0 : AlloyLights.UploadedLights;
            var blk = new DeferredBlock
            {
                Rect = new Int4(viewport[0], viewport[1], w, h),
                InvVp = invVp,
                Proj = proj,
                View = view,
                EyePos = eye,
                LightCount = lights,
                Tiles = VkDefTiles(Lighting.DeferredTiles.V, !VkClusterCounts.IsNull, lights),
                ShSize = default,
                ShRes = 0,
            };
            Span<byte> blkBytes = stackalloc byte[Std140.BlockBytes<DeferredBlock>()];
            blkBytes.Clear();
            MemoryMarshal.Write(blkBytes, in blk);
            cl.UpdateBuffer(s.Def, 0, blkBytes);

            Span<GroundMist.AirSlice> cellSlices = stackalloc GroundMist.AirSlice[GroundMist.AirBandMax];
            Span<GroundMist.AirSlice> planeSlices = stackalloc GroundMist.AirSlice[GroundMist.AirBandMax];
            long nowTicks = Stopwatch.GetTimestamp();
            bool throttle = s.AirLastPackTicks != 0 && (nowTicks - s.AirLastPackTicks) < AirPackIntervalTicks;
            if (GroundMist.Pack(ref s.AirGen, ref s.AirPlanesGen, s.AirBytes, throttle,
                                cellSlices, out int cellSliceN, planeSlices, out int planeSliceN))
            {
                s.AirLastPackTicks = nowTicks;
                if (cellSliceN == 1 && planeSliceN == 1
                    && cellSlices[0].Offset == GroundMist.Head && cellSlices[0].Length == GroundMist.PlanesAt - GroundMist.Head
                    && planeSlices[0].Offset == GroundMist.PlanesAt && planeSlices[0].Length == GroundMist.PackedBytes - GroundMist.PlanesAt)
                {
                    cl.UpdateBuffer(s.Air, 0, s.AirBytes);
                }
                else if (cellSliceN == 1 && planeSliceN == 0
                         && cellSlices[0].Offset == GroundMist.Head && cellSlices[0].Length == GroundMist.PlanesAt - GroundMist.Head)
                {
                    cl.UpdateBuffer(s.Air, 0, s.AirBytes.AsSpan(0, GroundMist.PlanesAt));
                }
                else
                {
                    cl.UpdateBuffer(s.Air, 0, s.AirBytes.AsSpan(0, GroundMist.Head));
                    for (int k = 0; k < cellSliceN; k++)
                        cl.UpdateBuffer(s.Air, cellSlices[k].Offset, s.AirBytes.AsSpan(cellSlices[k].Offset, cellSlices[k].Length));
                    for (int k = 0; k < planeSliceN; k++)
                        cl.UpdateBuffer(s.Air, planeSlices[k].Offset, s.AirBytes.AsSpan(planeSlices[k].Offset, planeSlices[k].Length));
                }
            }
            else
            {
                GroundMist.PackWind(s.AirBytes);
                cl.UpdateBuffer(s.Air, GroundMist.WindAt, s.AirBytes.AsSpan(GroundMist.WindAt, 16));
            }
        }

        int arena0 = c.ArenaUsed, pass = -1, looseDust = -1;
        if (dust)
        {
            Vector2 wdir = AirScene.WindDir.LengthSquared() > 1e-4f ? AirScene.WindDir : Vector2.UnitX;
            var windDir = new Vector4(wdir.X, wdir.Y, AirScene.WindSpeed, AirScene.GustUniform.W);
            if (!VkAirDustBlocks(s, s.Dust!, windDir, viewport, near, far, out looseDust, ref pass))
                return false;
        }

        s.Side ??= new CommandList("vulkan air", 1 << 12, log);
        CommandList side = s.Side;
        side.Reset();
        side.SetViewport(0, 0, w, h);
        bool drew = false;
        if (dust)
        {
            side.SetPipeline(s.DustUpPipe);
            VkAirBindDustUp(side, s, c, s.DustUpProg!, depthTex);
            side.Draw(3);
            drew = true;
        }
        if (ribbonCount > 0)
        {
            drew |= VkAirDrawGfx(side, s.Ribbons, c, SsboSlots.AirRibbons, in view, in proj, viewport, near, far, ref pass,
                                 AirScene.RibbonSegs * 2, ribbonCount);
        }
        if (partCount > 0)
        {
            drew |= VkAirDrawGfx(side, s.Parts, c, SsboSlots.AirParts, in view, in proj, viewport, near, far, ref pass,
                                 4, partCount);
        }
        int len = (c.ArenaUsed - arena0 + 3) & ~3;
        if (len > 0) cl.UpdateBuffer(c.Arena, arena0, c.ArenaBytes.AsSpan(arena0, Math.Min(len, ArenaCap - arena0)));

        if (dust)
        {
            cl.BeginLabel("air dust"u8);
            cl.SetPipeline(s.Dust!.Pipe);
            VkAirBindCompute(cl, s, c, s.Dust, s.DustLo, depthTex, looseDust, pass);
            cl.Dispatch((s.DustW + VkDefGroup - 1) / VkDefGroup, (s.DustH + VkDefGroup - 1) / VkDefGroup);
            cl.EndLabel();
        }

        if (drew)
        {
            cl.BeginLabel("air gfx"u8);
            if (dust) cl.ReadImages(c.DepthRead.IsNull ? [s.DustLo, s.DustDepth, depthTex] : [s.DustLo, s.DustDepth]);
            ReadOnlySpan<ColorAttachment> colors = [new(c.Hdr, 0, 0, LoadOp.Load, StoreOp.Store, default), VkReactiveAttach(c)];
            var depth = new DepthAttachment(c.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear);
            VkFlushPass(cl, side, c.ArenaUsed, new RenderPassDesc(colors, depth), writesDepth: false);
            cl.EndLabel();
        }

        if (dust) VkAirMark();
        return true;
    }

    private static bool VkAirEnsureDust(VkBackend vk, VkAirState s, int w, int h, ExtenderLog log)
    {
        if (s.DustFailed) return false;
        if (s.Dust == null)
        {
            s.Dust = VkDefBuild(vk, AirScene.ShdCs, VkAirDiv, "vk air dust", log);
            s.DustUpProg = VkAirBuildGfx(vk, "cx_fullscreen_v", AirScene.DustUpFs, "vk air dust up", log, VkAirDiv);
            if (s.DustUpProg is VkProg up)
            {
                var d = new PipelineDesc
                {
                    Vs = up.Vs, Fs = up.Fs, Topo = Topology.Triangles,
                    Raster = new RasterState(CullMode.None),
                    Depth = new DepthState(false, false),
                    Label = "vk air dust up",
                };
                d.Targets.ColorCount = 2;
                d.Targets.Colors[0] = Format.Rgba16F;
                d.Targets.Colors[1] = Format.R8;
                d.Targets.Depth = Format.D32F;
                d.Targets.Samples = 1;
                d.Blend[0] = new AttachmentBlend(true, BlendFactor.One, BlendFactor.SrcAlpha, BlendFactor.Zero, BlendFactor.One);
                d.Blend[1] = ReactiveBlend(up);
                s.DustUpPipe = vk.CreatePipeline(in d);
            }
            if (s.Dust != null)
            {
                LooseBlock.Resolve(s.Dust.Names, () =>
                {
                    s.AirWindDirLoc = LooseBlock.Loc("uAirWindDir");
                    s.AirPlaceTintLoc = LooseBlock.Loc("uAirPlaceTint");
                    s.DustLocalMediaLoc = LooseBlock.Loc("uLocalMedia");
                    s.AirHiddenLoc = LooseBlock.Loc("uAirHidden");
                    s.AirTilesLoc = LooseBlock.Loc("uAirTiles");
                    s.AirBoundsXYLoc = LooseBlock.Loc("uAirBoundsXY");
                    s.AirWaveCountLoc = LooseBlock.Loc("uAirWaveCount");
                    s.AirWavePosLoc = LooseBlock.Loc("uAirWavePos");
                    s.AirWaveParamLoc = LooseBlock.Loc("uAirWaveParam");
                    s.AirWaveTintLoc = LooseBlock.Loc("uAirWaveTint");
                    s.AirWaveReachALoc = LooseBlock.Loc("uAirWaveReachA");
                    s.AirWaveReachBLoc = LooseBlock.Loc("uAirWaveReachB");
                    s.AirWakeCountLoc = LooseBlock.Loc("uAirWakeCount");
                    s.AirWakeStartLoc = LooseBlock.Loc("uAirWakeStart");
                    s.AirWakeEndLoc = LooseBlock.Loc("uAirWakeEnd");
                    s.AirWakeTintLoc = LooseBlock.Loc("uAirWakeTint");
                });
            }
            if (s.Air.IsNull) s.Air = vk.CreateBuffer(new BufferDesc(GroundMist.PackedBytes, BufferUse.Storage, MemoryKind.Device, "vk air field"));
            if (s.AirNoise.IsNull)
            {
                s.AirNoise = vk.CreateImage(new ImageDesc(ImageKind.Tex3D, Format.Rg8, AirNoise.Side, AirNoise.Side, AirNoise.Side, 1, 1, 1,
                                                          ImageUse.Sampled | ImageUse.CopyDst, "vk air noise"));
                if (!s.AirNoise.IsNull) vk.Upload(s.AirNoise, 0, 0, AirNoise.RgBytes);
            }
            if (s.AirNoiseSamp.IsNull) s.AirNoiseSamp = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Repeat));
        }
        int lw = (w + AirScene.DustDiv - 1) / AirScene.DustDiv, lh = (h + AirScene.DustDiv - 1) / AirScene.DustDiv;
        if (s.Dust != null && (s.DustLo.IsNull || s.DustW != lw || s.DustH != lh))
        {
            vk.Destroy(s.DustLo);
            vk.Destroy(s.DustDepth);
            s.DustLo = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, lw, lh, 1, 1, 1, 1,
                                                    ImageUse.Storage | ImageUse.Sampled, "vk air dust blocks"));
            s.DustDepth = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg32F, lw, lh, 1, 1, 1, 1,
                                                       ImageUse.Storage | ImageUse.Sampled, "vk air dust depth"));
            s.DustW = lw; s.DustH = lh;
        }
        if (s.Dust != null && s.DustUpProg != null && !s.DustUpPipe.IsNull && !s.Air.IsNull
            && !s.DustLo.IsNull && !s.DustDepth.IsNull && !s.AirNoise.IsNull && !s.AirNoiseSamp.IsNull) return true;
        VkDefStageFree(vk, ref s.Dust);
        vk.Destroy(s.DustUpPipe); s.DustUpPipe = default;
        VkProgFree(vk, s.DustUpProg); s.DustUpProg = null;
        s.DustFailed = true;
        log.Always("AlloyRenderer: the air's dust stages did NOT build (logged above) -- no dust shows on this device");
        return false;
    }

    private static bool VkAirEnsureGfx(VkBackend vk, VkAirGfxSlot g, string vs, string fs, string label, ExtenderLog log)
    {
        if (g.Prog != null) return true;
        if (g.Failed) return false;
        VkProg? p = VkAirBuildGfx(vk, vs, fs, label, log);
        if (p != null)
        {
            LooseBlock.Resolve(p.Names, () =>
            {
                g.ViewLoc = LooseBlock.Loc("uView");
                g.ProjLoc = LooseBlock.Loc("uProj");
                g.IndoorsLoc = LooseBlock.Loc("uIndoors");
                g.SoftOnLoc = LooseBlock.Loc("uSoftOn");
                g.RibbonTintLoc = LooseBlock.Loc("uAirRibbonTint");
                g.CubesLoc = LooseBlock.Loc("uLocalCubes");
                g.LocalMediaLoc = LooseBlock.Loc("uLocalMedia");
                g.SunMediaLoc = LooseBlock.Loc("uSunMedia");
                g.MaterialLoc = LooseBlock.Loc("uMaterial");
                g.LightOccLoc = LooseBlock.Loc("uLightOcc");
                g.LmMoversLoc = LooseBlock.Loc("uLmMovers");
                g.Feat = Programs.FeatLocs();
            });
            var d = new PipelineDesc
            {
                Vs = p.Vs, Fs = p.Fs, Topo = Topology.TriangleStrip,
                Raster = new RasterState(CullMode.None),
                Depth = new DepthState(true, false, WorldDepth.NearerOrEqual),
                Label = label,
            };
            d.Targets.ColorCount = 2;
            d.Targets.Colors[0] = Format.Rgba16F;
            d.Targets.Colors[1] = Format.R8;
            d.Targets.Depth = Format.D32F;
            d.Targets.Samples = 1;
            d.Blend[0] = new AttachmentBlend(true, BlendFactor.One, BlendFactor.OneMinusSrcAlpha, BlendFactor.One, BlendFactor.OneMinusSrcAlpha);
            d.Blend[1] = ReactiveBlend(p);
            g.Pipe = vk.CreatePipeline(in d);
            if (!g.Pipe.IsNull) { g.Prog = p; return true; }
            VkProgFree(vk, p);
        }
        g.Failed = true;
        log.Always($"AlloyRenderer: {label} did NOT build (logged above) -- skipped on this device");
        return false;
    }

    private static VkProg? VkAirBuildGfx(VkBackend vk, string vs, string fs, string label, ExtenderLog log, string? fsDefine = null)
        => VkBuild(vk, VkAirGfxText(vs, fs, fsDefine), label, false, log);

    /// <summary>An air graphics program's stages (<paramref name="fsDefine"/> on the fragment stage) translated for Vulkan.</summary>
    internal static VkProgramText VkAirGfxText(string vs, string fs, string? fsDefine = null)
    {
        string fsSrc = ShaderSource.Get(fs + ".glsl");
        if (fsDefine != null) fsSrc = ShaderStages.WithDefine(fsSrc, fsDefine);
        return WorldDepth.Translate(ShaderResource.Tokens(ShaderSource.Get(vs + ".glsl")), ShaderResource.Tokens(fsSrc), VkPrograms.Units);
    }

    /// <summary>Device check helper for golden verification: builds an air graphics program and destroys it cleanly.</summary>
    internal static bool VkAirGfxBuildCheck(VkBackend vk, string vs, string fs, string label, ExtenderLog log, string? fsDefine = null)
    {
        VkProg? p = VkAirBuildGfx(vk, vs, fs, label, log, fsDefine);
        if (p == null) return false;
        vk.Destroy(p.Vs);
        vk.Destroy(p.Fs);
        return true;
    }

    private static bool VkAirDrawGfx(CommandList side, VkAirGfxSlot g, VkColourState c, uint ssboBinding, in Matrix4x4 view, in Matrix4x4 proj,
                                     int* viewport, float near, float far, ref int pass, int vertsPerInst, int instCount)
    {
        VkProg p = g.Prog!;
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
            BindPass(g.CubesLoc, viewport, near, far);
            UploadFeatureTerms(g.Feat, viewport);
            UploadMaterialModel(g.MaterialLoc);
            LooseBlock.Set(g.LightOccLoc, [Lighting.HiddenLights.V ? 1f : 0f, GlossyRough]);
            LooseBlock.Set(g.LmMoversLoc, LightmapBake.MoverMode);
            LooseBlock.Set(g.ViewLoc, view);
            LooseBlock.Set(g.ProjLoc, proj);
            LooseBlock.Set(g.IndoorsLoc, AirScene.Indoors ? 1 : 0);
            LooseBlock.Set(g.SoftOnLoc, !c.DepthRead.IsNull ? 1 : 0);
            if (g.RibbonTintLoc >= 0) LooseBlock.Set(g.RibbonTintLoc, AirScene.RibbonTint);
            LooseBlock.Set(g.LocalMediaLoc, 1f);
            LooseBlock.Set(g.SunMediaLoc, 1f);
        }
        finally { LooseBlock.EndCapture(); }
        int loose = VkArena(p.Block);
        if (pass < 0) pass = VkArenaPass();
        if (loose < 0 || pass < 0) return false;

        side.SetPipeline(g.Pipe);
        Span<BufferBinding> extra = [new BufferBinding(ssboBinding, g.Buf)];
        VkBindSet(side, p, c, loose, pass, c.Slots, 0, default, extra, default, VkBindBy.Effects);
        side.Draw(vertsPerInst, instCount, 0, 0);
        return true;
    }

    private static bool VkAirDustBlocks(VkAirState s, VkDefStage st, in Vector4 windDir,
                                        int* viewport, float near, float far, out int loose, ref int pass)
    {
        Array.Clear(st.Block);
        LooseBlock.Capture(st.Members, st.Block);
        try
        {
            BindPass(st.L.Cubes, viewport, near, far);
            UploadMaterialModel(st.L.Material);
            LooseBlock.Set(st.L.LightOcc, [Lighting.HiddenLights.V ? 1f : 0f, GlossyRough]);
            LooseBlock.Set(st.L.LmMovers, LightmapBake.MoverMode);
            if (st.L.Feat.Fog >= 0) UploadFog(st.L.Feat);
            LooseBlock.Set(st.L.SunMedia, 1f);
            LooseBlock.Set(s.DustLocalMediaLoc, 1f);
            LooseBlock.Set(s.AirWindDirLoc, in windDir);
            LooseBlock.Set(s.AirPlaceTintLoc, AirScene.GroundTint);
            LooseBlock.SetEach(s.AirHiddenLoc, AirScene.DarkRows);
            LooseBlock.Set(s.AirTilesLoc, AirScene.DarkW, AirScene.DarkH, AirScene.DarkOutside ? 1 : 0);
            LooseBlock.Set(s.AirBoundsXYLoc, GroundMist.ActiveBoundsXY);
            int waveCount = AirScene.PackWaves(s.WavePos, s.WaveParam, s.WaveTint, s.WaveReachA, s.WaveReachB);
            LooseBlock.Set(s.AirWaveCountLoc, waveCount);
            if (waveCount > 0)
            {
                LooseBlock.SetEach(s.AirWavePosLoc, 4, MemoryMarshal.Cast<Vector4, float>(s.WavePos.AsSpan(0, waveCount)));
                LooseBlock.SetEach(s.AirWaveParamLoc, 4, MemoryMarshal.Cast<Vector4, float>(s.WaveParam.AsSpan(0, waveCount)));
                LooseBlock.SetEach(s.AirWaveTintLoc, 4, MemoryMarshal.Cast<Vector4, float>(s.WaveTint.AsSpan(0, waveCount)));
                LooseBlock.SetEach(s.AirWaveReachALoc, 4, MemoryMarshal.Cast<Vector4, float>(s.WaveReachA.AsSpan(0, waveCount)));
                LooseBlock.SetEach(s.AirWaveReachBLoc, 4, MemoryMarshal.Cast<Vector4, float>(s.WaveReachB.AsSpan(0, waveCount)));
            }
            int wakeCount = AirScene.PackWakes(s.WakeStart, s.WakeEnd, s.WakeTint);
            LooseBlock.Set(s.AirWakeCountLoc, wakeCount);
            if (wakeCount > 0)
            {
                LooseBlock.SetEach(s.AirWakeStartLoc, 4, MemoryMarshal.Cast<Vector4, float>(s.WakeStart.AsSpan(0, wakeCount)));
                LooseBlock.SetEach(s.AirWakeEndLoc, 4, MemoryMarshal.Cast<Vector4, float>(s.WakeEnd.AsSpan(0, wakeCount)));
                LooseBlock.SetEach(s.AirWakeTintLoc, 4, MemoryMarshal.Cast<Vector4, float>(s.WakeTint.AsSpan(0, wakeCount)));
            }
        }
        finally { LooseBlock.EndCapture(); }
        loose = VkArena(st.Block);
        if (pass < 0) pass = VkArenaPass();
        return loose >= 0 && pass >= 0;
    }

    private static void VkAirBindDustUp(CommandList side, VkAirState s, VkColourState c, VkProg p, ImageId depthTex)
    {
        Span<BufferBinding> ubo = stackalloc BufferBinding[4];
        Span<BufferBinding> ssbo = stackalloc BufferBinding[4];
        Span<ImageBinding> sampled = stackalloc ImageBinding[8];
        int nu = 0, ns = 0, nt = 0;
        foreach (VkOpaque o in p.Opaques)
        {
            if (o.Set != 0) continue;
            switch (o.Kind)
            {
                case VkBindKind.UniformBlock:
                    ubo[nu++] = o.Binding == UboSlots.Deferred
                        ? new BufferBinding(o.Binding, s.Def)
                        : new BufferBinding(o.Binding, c.ZeroUbo);
                    break;
                case VkBindKind.StorageBlock:
                    ssbo[ns++] = new BufferBinding(o.Binding, c.ZeroSsbo);
                    break;
                default:
                    sampled[nt++] = o.Name == "uAirDust" ? new ImageBinding(o.Binding, s.DustLo, c.Raw)
                                 : o.Name == "uAirDepth" ? new ImageBinding(o.Binding, s.DustDepth, c.Raw)
                                 : (o.Name == "uGbDepth" || o.Binding == TextureSlots.GbufDepth) ? new ImageBinding(o.Binding, depthTex, c.Raw)
                                 : VkSampled(o, c, 0);
                    break;
            }
        }
        VkBindTally.Count(VkBindBy.Post);
        side.BindSet(0, new BindSet(ubo[..nu], ssbo[..ns], sampled[..nt], default));
    }

    private static void VkAirBindCompute(CommandList cl, VkAirState s, VkColourState c, VkDefStage st, ImageId img0,
                                         ImageId depthTex, int loose, int pass)
    {
        BufferId lights = VkDeferredLights();
        Span<BufferBinding> ubo = stackalloc BufferBinding[8];
        Span<BufferBinding> ssbo = stackalloc BufferBinding[12];
        Span<ImageBinding> sampled = stackalloc ImageBinding[32];
        Span<ImageBinding> images = stackalloc ImageBinding[4];
        int nu = 0, ns = 0, nt = 0, ni = 0;
        foreach (VkOpaque o in st.Opaques)
        {
            if (o.Set != 0) continue;
            switch (o.Kind)
            {
                case VkBindKind.UniformBlock:
                    ubo[nu++] = o.Binding == UboSlots.Loose ? new BufferBinding(o.Binding, c.Arena, loose, st.Block.Length)
                              : o.Binding == UboSlots.Pass ? new BufferBinding(o.Binding, c.Arena, pass, PassBytes)
                              : o.Binding == UboSlots.Deferred ? new BufferBinding(o.Binding, s.Def)
                              : new BufferBinding(o.Binding, c.ZeroUbo);
                    break;
                case VkBindKind.StorageBlock:
                    ssbo[ns++] = new BufferBinding(o.Binding, o.Binding switch
                    {
                        SsboSlots.Lights when !lights.IsNull => lights,
                        SsboSlots.ClusterCount or SsboSlots.ClusterIdx or SsboSlots.Movers
                            => VkLitTable(o.Binding, _capturing, lights, VkClusterCounts, VkClusterIdx, VkMovers) ?? c.ZeroSsbo,
                        SsboSlots.Air when !s.Air.IsNull => s.Air,
                        _ => c.ZeroSsbo,
                    });
                    break;
                case VkBindKind.StorageImage:
                    images[ni++] = new ImageBinding(o.Binding, o.Binding == 1 ? s.DustDepth : img0, default, 0);
                    break;
                default:
                    sampled[nt++] = o.Name == "uAirNoise" ? new ImageBinding(o.Binding, s.AirNoise, s.AirNoiseSamp)
                                 : o.Binding == TextureSlots.GbufDepth ? new ImageBinding(o.Binding, depthTex)
                                 : VkSampled(o, c, 0);
                    break;
            }
        }
        VkBindTally.Count(VkBindBy.Compute);
        cl.BindSet(0, new BindSet(ubo[..nu], ssbo[..ns], sampled[..nt], images[..ni]));
    }
}
