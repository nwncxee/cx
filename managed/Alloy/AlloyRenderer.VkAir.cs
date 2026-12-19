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
        public BufferId Air;
        public readonly byte[] AirBytes = new byte[GroundMist.PackedBytes];
        public byte[]? AirSent;
        public bool AirSentValid;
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

        public int AirAt = -1;
        public bool AirToldOrder, AirToldUnder;
    }

    private static VkAirState _vkAir = new();
    private static readonly long AirPackIntervalTicks = Math.Max(Stopwatch.Frequency / 10, 1L);
    private const int AirRowBytes = GroundMist.Side * GroundMist.CellBytes;
    private const float AirDustEps = 0.003f, AirMistEps = 0.004f, AirTopEps = 0.02f;

    /// <summary>True when any column in <paramref name="curRow"/> differs from the last uploaded
    /// <paramref name="sentRow"/> by a visually noticeable amount (or crosses zero / changes floor).</summary>
    private static bool AirRowChanged(ReadOnlySpan<byte> curRow, ReadOnlySpan<byte> sentRow)
    {
        if (curRow.SequenceEqual(sentRow)) return false;
        ReadOnlySpan<GroundMist.Cell> cur = MemoryMarshal.Cast<byte, GroundMist.Cell>(curRow);
        ReadOnlySpan<GroundMist.Cell> sent = MemoryMarshal.Cast<byte, GroundMist.Cell>(sentRow);
        for (int x = 0; x < cur.Length; x++)
        {
            GroundMist.Cell a = cur[x], b = sent[x];
            if (a.Floor != b.Floor) return true;
            if ((a.Dust == 0f) != (b.Dust == 0f) || MathF.Abs(a.Dust - b.Dust) > AirDustEps) return true;
            if ((a.Mist == 0f) != (b.Mist == 0f) || MathF.Abs(a.Mist - b.Mist) > AirMistEps) return true;
            if ((a.Dust > 0f || b.Dust > 0f) && MathF.Abs(a.Top - b.Top) > AirTopEps) return true;
        }
        return false;
    }

    /// <summary>Pack and upload the ground-mist / air field SSBO, filtering out sub-visible row decay against the
    /// last transmitted bytes so steady-state updates send only the rows creatures or wind visibly disturbed.</summary>
    private static void VkAirUploadField(CommandList cl, VkAirState s)
    {
        Span<GroundMist.AirSlice> cellSlices = stackalloc GroundMist.AirSlice[GroundMist.AirBandMax];
        Span<GroundMist.AirSlice> planeSlices = stackalloc GroundMist.AirSlice[GroundMist.AirBandMax];
        long nowTicks = Stopwatch.GetTimestamp();
        bool throttle = s.AirLastPackTicks != 0 && (nowTicks - s.AirLastPackTicks) < AirPackIntervalTicks;
        if (!GroundMist.Pack(ref s.AirGen, ref s.AirPlanesGen, s.AirBytes, throttle,
                             cellSlices, out int cellSliceN, planeSlices, out int planeSliceN))
        {
            GroundMist.PackWind(s.AirBytes);
            ReadOnlySpan<byte> wind = s.AirBytes.AsSpan(GroundMist.WindAt, 16);
            if (!s.AirSentValid || !wind.SequenceEqual(s.AirSent!.AsSpan(GroundMist.WindAt, 16)))
            {
                cl.UpdateBuffer(s.Air, GroundMist.WindAt, wind);
                if (s.AirSentValid) wind.CopyTo(s.AirSent!.AsSpan(GroundMist.WindAt, 16));
            }
            return;
        }
        s.AirLastPackTicks = nowTicks;
        byte[] sent = s.AirSent ??= new byte[GroundMist.PlanesAt];
        bool fullCells = cellSliceN == 1 && cellSlices[0].Offset == GroundMist.Head
                         && cellSlices[0].Length == GroundMist.PlanesAt - GroundMist.Head;
        bool fullPlanes = planeSliceN == 1 && planeSlices[0].Offset == GroundMist.PlanesAt
                          && planeSlices[0].Length == GroundMist.PackedBytes - GroundMist.PlanesAt;
        if (fullCells && fullPlanes)
        {
            cl.UpdateBuffer(s.Air, 0, s.AirBytes);
            s.AirBytes.AsSpan(0, GroundMist.PlanesAt).CopyTo(sent);
            s.AirSentValid = true;
            return;
        }
        if (cellSliceN == 0 && planeSliceN == 0)
        {
            cl.UpdateBuffer(s.Air, 0, s.AirBytes.AsSpan(0, GroundMist.Head));
            s.AirBytes.AsSpan(0, GroundMist.Head).CopyTo(sent);
            s.AirSentValid = false;
            return;
        }
        if (!s.AirSentValid)
        {
            // Seed the full cell region onto the GPU before arming delta filtering so un-sliced rows never
            // leave stale GPU bytes masked by a freshly copied CPU shadow.
            cl.UpdateBuffer(s.Air, 0, s.AirBytes.AsSpan(0, GroundMist.PlanesAt));
            for (int k = 0; k < planeSliceN; k++)
                cl.UpdateBuffer(s.Air, planeSlices[k].Offset, s.AirBytes.AsSpan(planeSlices[k].Offset, planeSlices[k].Length));
            s.AirBytes.AsSpan(0, GroundMist.PlanesAt).CopyTo(sent);
            s.AirSentValid = true;
            return;
        }

        bool headPending = !s.AirBytes.AsSpan(0, GroundMist.Head).SequenceEqual(sent.AsSpan(0, GroundMist.Head));
        int runStart = -1, runEnd = -1, nextRow = 0;
        for (int k = 0; k < cellSliceN; k++)
        {
            int slOff = cellSlices[k].Offset - GroundMist.Head;
            int slEnd = slOff + cellSlices[k].Length;
            int r0 = Math.Max(slOff / AirRowBytes, nextRow);
            int r1 = Math.Min((slEnd + AirRowBytes - 1) / AirRowBytes - 1, GroundMist.Side - 1);
            for (int r = r0; r <= r1; r++)
            {
                int off = GroundMist.Head + r * AirRowBytes;
                if (!AirRowChanged(s.AirBytes.AsSpan(off, AirRowBytes), sent.AsSpan(off, AirRowBytes))) continue;
                if (runStart < 0)
                {
                    if (headPending && r > 0)
                    {
                        VkAirFlushHead(cl, s, sent);
                        headPending = false;
                    }
                    runStart = runEnd = r;
                }
                else if (r <= runEnd + 2) { runEnd = r; }
                else
                {
                    int startOff = headPending && runStart == 0 ? 0 : GroundMist.Head + runStart * AirRowBytes;
                    if (startOff == 0) headPending = false;
                    int endOff = GroundMist.Head + (runEnd + 1) * AirRowBytes;
                    ReadOnlySpan<byte> chunk = s.AirBytes.AsSpan(startOff, endOff - startOff);
                    cl.UpdateBuffer(s.Air, startOff, chunk);
                    chunk.CopyTo(sent.AsSpan(startOff, endOff - startOff));
                    runStart = runEnd = r;
                }
            }
            if (r1 >= nextRow) nextRow = r1 + 1;
        }
        if (runStart >= 0)
        {
            int startOff = headPending && runStart == 0 ? 0 : GroundMist.Head + runStart * AirRowBytes;
            if (startOff == 0) headPending = false;
            int endOff = GroundMist.Head + (runEnd + 1) * AirRowBytes;
            ReadOnlySpan<byte> chunk = s.AirBytes.AsSpan(startOff, endOff - startOff);
            cl.UpdateBuffer(s.Air, startOff, chunk);
            chunk.CopyTo(sent.AsSpan(startOff, endOff - startOff));
        }
        if (headPending) VkAirFlushHead(cl, s, sent);
        for (int k = 0; k < planeSliceN; k++)
            cl.UpdateBuffer(s.Air, planeSlices[k].Offset, s.AirBytes.AsSpan(planeSlices[k].Offset, planeSlices[k].Length));
    }

    private static void VkAirFlushHead(CommandList cl, VkAirState s, byte[] sent)
    {
        if (s.AirBytes.AsSpan(0, GroundMist.WindAt).SequenceEqual(sent.AsSpan(0, GroundMist.WindAt)))
        {
            ReadOnlySpan<byte> wind = s.AirBytes.AsSpan(GroundMist.WindAt, 16);
            cl.UpdateBuffer(s.Air, GroundMist.WindAt, wind);
            wind.CopyTo(sent.AsSpan(GroundMist.WindAt, 16));
        }
        else
        {
            ReadOnlySpan<byte> head = s.AirBytes.AsSpan(0, GroundMist.Head);
            cl.UpdateBuffer(s.Air, 0, head);
            head.CopyTo(sent.AsSpan(0, GroundMist.Head));
        }
    }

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
    private static readonly string VkAirDiv = $"CX_AIR_DIV {AirScene.DustDiv}";

    /// <summary>Run the complete air pass into <paramref name="cl"/> after the world passes finish.</summary>
    private static bool VkAirPass(VkBackend vk, CommandList cl, VkColourState c, in Matrix4x4 vp,
                                  in Matrix4x4 view, in Matrix4x4 proj, int* viewport, float near, float far,
                                  ExtenderLog log)
    {
        VkAirState s = _vkAir;
        if (s.Dev != vk) _vkAir = s = new VkAirState { Dev = vk };
        int w = viewport[2], h = viewport[3];
        bool wantDust = AirScene.Lies;
        bool wantParts = AirScene.HasParticles || Weather.HasFootDustParticles;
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
        int partCount = 0;
        if (wantParts && VkAirEnsureGfx(vk, s.Parts, AirScene.PartVs, AirScene.PartFs, "vk air particles", log))
        {
            if (AirScene.HasParticles) partCount += AirScene.PackAllParticles(s.PartData);
            if (Weather.HasFootDustParticles && partCount < s.PartData.Length)
                partCount += Weather.PackFootDustParticles(s.PartData.AsSpan(partCount));
        }

        if (!dust && ribbonCount == 0 && partCount == 0) return true;

        if (dust) VkAirUploadField(cl, s);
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
        Vector2 wdir = AirScene.WindDir.LengthSquared() > 1e-4f ? AirScene.WindDir : Vector2.UnitX;
        var windDir = new Vector4(wdir.X, wdir.Y, AirScene.WindSpeed, AirScene.GustUniform.W);
        if (!VkAirRecord(cl, s, c, VkReactiveAttach(c), dust, ribbonCount, partCount, in blk, in windDir,
                         GroundMist.ActiveBoundsXY, TexStream.Clock, in view, in proj, viewport, near, far, log))
            return false;
        if (dust) VkAirMark();
        return true;
    }

    /// <summary>The air pass's recording, once <paramref name="s"/>'s stages stand and its records are packed: the scene
    /// depth copied for the stages to sample, the records and the dust's deferred block uploaded, the dust marched at
    /// a quarter of the frame and lifted onto the scene colour, then the ribbons and the particles over it, all in
    /// one render pass over the scene colour, <paramref name="react"/> and the scene depth. The dust is clipped to
    /// <paramref name="boundsXY"/> and the particles move on clock <paramref name="now"/>. False when a block did not
    /// fit the arena.</summary>
    private static bool VkAirRecord(CommandList cl, VkAirState s, VkColourState c, in ColorAttachment react, bool dust,
                                    int ribbonCount, int partCount, in DeferredBlock blk, in Vector4 windDir,
                                    Vector4 boundsXY, float now, in Matrix4x4 view, in Matrix4x4 proj, int* viewport, float near, float far, ExtenderLog log)
    {
        VkBackend vk = s.Dev!;
        int w = viewport[2], h = viewport[3];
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
            Span<byte> blkBytes = stackalloc byte[Std140.BlockBytes<DeferredBlock>()];
            blkBytes.Clear();
            MemoryMarshal.Write(blkBytes, in blk);
            cl.UpdateBuffer(s.Def, 0, blkBytes);
        }

        int arena0 = c.ArenaUsed, pass = -1, looseDust = -1;
        if (dust && !VkAirDustBlocks(s, s.Dust!, windDir, boundsXY, viewport, near, far, out looseDust, ref pass))
            return false;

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
            drew |= VkAirDrawGfx(side, s.Ribbons, c, SsboSlots.AirRibbons, in view, in proj, now, viewport, near, far, ref pass,
                                 AirScene.RibbonSegs * 2, ribbonCount);
        }
        if (partCount > 0)
        {
            drew |= VkAirDrawGfx(side, s.Parts, c, SsboSlots.AirParts, in view, in proj, now, viewport, near, far, ref pass,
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
            ReadOnlySpan<ColorAttachment> colors = [new(c.Hdr, 0, 0, LoadOp.Load, StoreOp.Store, default), react];
            var depth = new DepthAttachment(c.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear);
            VkFlushPass(cl, side, c.ArenaUsed, new RenderPassDesc(colors, depth), writesDepth: false);
            cl.EndLabel();
        }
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
    {
        string fsSrc = ShaderSource.Get(fs + ".glsl");
        if (fsDefine != null) fsSrc = ShaderStages.WithDefine(fsSrc, fsDefine);
        VkProgramText t = WorldDepth.Translate(ShaderResource.Tokens(ShaderSource.Get(vs + ".glsl")),
                                               ShaderResource.Tokens(fsSrc), VkPrograms.Units);
        return VkBuild(vk, t, label, false, log);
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
                                     float now, int* viewport, float near, float far, ref int pass, int vertsPerInst, int instCount)
    {
        VkProg p = g.Prog!;
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
            BindPass(g.CubesLoc, viewport, near, far);
            UploadFeatureTerms(g.Feat, viewport);
            LooseBlock.Set(g.Feat.Now, now);
            UploadMaterialModel(g.MaterialLoc);
            LooseBlock.Set(g.LightOccLoc, [Lighting.HiddenLights.V ? 1f : 0f, GlossyRough]);
            LooseBlock.Set(g.LmMoversLoc, LightmapBake.MoverMode);
            LooseBlock.Set(g.ViewLoc, view);
            LooseBlock.Set(g.ProjLoc, proj);
            LooseBlock.Set(g.IndoorsLoc, (AirScene.On() ? AirScene.Indoors : FrameInputs.Interior) ? 1 : 0);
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

    private static bool VkAirDustBlocks(VkAirState s, VkDefStage st, in Vector4 windDir, in Vector4 boundsXY,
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
            LooseBlock.Set(s.AirBoundsXYLoc, in boundsXY);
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
                              : o.Binding == UboSlots.Impulses && !c.Impulses.IsNull ? new BufferBinding(o.Binding, c.Impulses)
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
