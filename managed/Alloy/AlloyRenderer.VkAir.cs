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
    /// <summary>Shared program, buffer and loose-uniform state for a Vulkan air graphics layer; Rust makes its
    /// pipeline.</summary>
    private sealed class VkAirGfxSlot
    {
        public VkProg? Prog;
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

        /// <summary>The march's and the lift's set-0 bindings, filled each frame for Rust to bind.</summary>
        public readonly BufferBinding[] MarchUbo = new BufferBinding[8], MarchSsbo = new BufferBinding[12];
        public readonly ImageBinding[] MarchSampled = new ImageBinding[32], MarchImages = new ImageBinding[4];
        public readonly BufferBinding[] LiftUbo = new BufferBinding[4], LiftSsbo = new BufferBinding[4];
        public readonly ImageBinding[] LiftSampled = new ImageBinding[8];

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
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassAir);
        VkProgFree(vk, s.DustUpProg); s.DustUpProg = null;
        s.DustFailed = false;
        VkProgFree(vk, s.Parts.Prog); s.Parts.Prog = null;
        s.Parts.Failed = false;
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
        if (!VkAirRecord(cl, s, c, c.React, dust, ribbonCount, partCount, in blk, in windDir,
                         GroundMist.ActiveBoundsXY, TexStream.Clock, in view, in proj, viewport, near, far, out bool laid))
            return false;
        if (laid) VkAirMark();
        return true;
    }

    /// <summary>The air pass's recording, once <paramref name="s"/>'s stages stand and its records are packed: the scene
    /// depth copied for the stages to sample, the records and the dust's deferred block uploaded, the loose blocks
    /// staged, then Rust records the rest (<c>cx_alloy::air</c>): the dust marched at a quarter of the frame and lifted
    /// onto the scene colour, then the ribbons and the particles over it, all in one render pass over the scene colour,
    /// <paramref name="react"/> and the scene depth. The dust is clipped to <paramref name="boundsXY"/> and the
    /// particles move on clock <paramref name="now"/>. <paramref name="laid"/> says the dust was recorded. False when a
    /// block did not fit the arena or the device refused the recording.</summary>
    private static bool VkAirRecord(CommandList cl, VkAirState s, VkColourState c, ImageId react, bool dust,
                                    int ribbonCount, int partCount, in DeferredBlock blk, in Vector4 windDir,
                                    Vector4 boundsXY, float now, in Matrix4x4 view, in Matrix4x4 proj, int* viewport, float near, float far,
                                    out bool laid)
    {
        laid = false;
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

        var f = new RustAlloyAirFrame
        {
            Color = c.Hdr, React = react, Depth = c.Depth, W = w, H = h,
            DepthClear = WorldDepth.Clear, Compare = (byte)WorldDepth.NearerOrEqual,
            DepthCopied = c.DepthRead.IsNull ? (byte)0 : (byte)1,
        };
        var reads = default(VkRustReads);
        if (ribbonCount > 0)
            VkAirStageGfx(vk, s.Ribbons, c, SsboSlots.AirRibbons, in view, in proj, now, viewport, near, far, ref pass,
                          AirScene.RibbonSegs * 2, ribbonCount, ref reads, out f.Ribbons);
        if (partCount > 0)
            VkAirStageGfx(vk, s.Parts, c, SsboSlots.AirParts, in view, in proj, now, viewport, near, far, ref pass, 4, partCount,
                          ref reads, out f.Parts);
        (int Nu, int Ns, int Nt, int Ni) march = default;
        (int Nu, int Ns, int Nt) lift = default;
        if (dust)
        {
            VkProg up = s.DustUpProg!;
            f.DustW = s.DustW; f.DustH = s.DustH;
            f.UpProg = VkRustProg(vk, up);
            f.UpReact = up.React ? (byte)1 : (byte)0;
            f.Read0 = s.DustLo; f.Read1 = s.DustDepth; f.Read2 = depthTex;
            march = VkAirBindCompute(s, c, s.Dust!, s.DustLo, depthTex, looseDust, pass);
            lift = VkAirBindDustUp(s, c, up, depthTex);
        }
        int engine = (reads.Ubo & 1u << (int)VkUboKind.Engine) != 0 ? VkEngine() : -1;
        VkRustBinds(c, in reads, pass, engine, c.Slots, out RustAlloyFrameBinds binds);

        RustAlloyAirOut o;
        byte rec;
        fixed (byte* pa = c.ArenaBytes)
        fixed (BufferBinding* mu = s.MarchUbo, ms = s.MarchSsbo, lu = s.LiftUbo, ls = s.LiftSsbo)
        fixed (ImageBinding* mt = s.MarchSampled, mi = s.MarchImages, lt = s.LiftSampled)
        {
            var ms0 = new RustAlloyFogBindSet
            {
                Uniforms = mu, Storage = ms, Sampled = mt, StorageImages = mi,
                Nu = (uint)march.Nu, Ns = (uint)march.Ns, Nt = (uint)march.Nt, Ni = (uint)march.Ni,
            };
            var ls0 = new RustAlloyFogBindSet
            {
                Uniforms = lu, Storage = ls, Sampled = lt, Nu = (uint)lift.Nu, Ns = (uint)lift.Ns, Nt = (uint)lift.Nt,
            };
            var arena = new RustAlloyArena { Bytes = pa, Cap = ArenaCap, From = arena0, Used = c.ArenaUsed, Align = c.Align, Buffer = c.Arena };
            rec = RustHost.cxrs_alloy_air_record(vk.Handle, &f, dust ? &ms0 : null, dust ? &ls0 : null, &binds, &arena, &o);
            c.ArenaUsed = arena.Used;
        }
        if (rec != RustHost.PassRecorded)
        {
            // a block staged for this call that no upload carried is staged again by its next reader
            if (c.PassAt >= arena0) c.PassAt = -1;
            if (c.EngineAt >= arena0) c.EngineAt = -1;
            // the march was dropped under the stage (a fixture's load, a new device): built again next frame
            if (rec == RustHost.PassNeedPrograms) VkDefStageFree(vk, ref s.Dust);
            return rec != RustHost.PassFailed;
        }
        cl.AppendRust(o.Bytes);
        laid = o.Dust != 0;
        if (laid)
        {
            VkBindTally.Count(VkBindBy.Compute);
            VkBindTally.Count(VkBindBy.Post);
        }
        if (o.Drawn > 0)
        {
            c.WorldPasses++;
            int lists = o.Drawn - (laid ? 1 : 0);
            if (lists > 0) VkBindTally.Count(VkBindBy.Effects, lists);
        }
        return true;
    }

    private static bool VkAirEnsureDust(VkBackend vk, VkAirState s, int w, int h, ExtenderLog log)
    {
        if (s.DustFailed) return false;
        if (s.Dust == null)
        {
            // the march's pipeline is Rust's (pass 56); the lift's program is handed over and Rust makes its pipeline
            nint dev = vk.Handle;
            bool Load(byte[] spirv, bool last)
            {
                fixed (byte* p = spirv)
                    return RustHost.cxrs_alloy_program_load(dev, RustHost.PassAir, RustHost.AirSlotDust, p, (nuint)spirv.Length, null, 0,
                                                            last ? (byte)1 : (byte)0) == 0;
            }
            s.Dust = VkDefBuild(vk, AirScene.ShdCs, VkAirDiv, "vk air dust", log, ShaderResource.Override(AirScene.ShdCs, log), out _,
                                default, Load);
            if (s.DustUpProg == null)
            {
                s.DustUpProg = VkAirBuildGfx(vk, "cx_fullscreen_v", AirScene.DustUpFs, "vk air dust up", log, VkAirDiv);
                if (s.DustUpProg is VkProg up && VkRustProg(vk, up) == 0) { VkProgFree(vk, up); s.DustUpProg = null; }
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
        if (s.Dust != null && s.DustUpProg != null && !s.Air.IsNull
            && !s.DustLo.IsNull && !s.DustDepth.IsNull && !s.AirNoise.IsNull && !s.AirNoiseSamp.IsNull) return true;
        VkDefStageFree(vk, ref s.Dust);
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassAir);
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
            // Rust makes the pipeline the first frame it draws (cx_alloy::air's draw state)
            if (VkRustProg(vk, p) != 0) { g.Prog = p; return true; }
            VkProgFree(vk, p);
        }
        g.Failed = true;
        log.Always($"AlloyRenderer: {label} did NOT build (logged above) -- skipped on this device");
        return false;
    }

    private static VkProg? VkAirBuildGfx(VkBackend vk, string vs, string fs, string label, ExtenderLog log, string? fsDefine = null)
        => VkBuild(vk, VkAirGfxText(vs, fs, fsDefine), label, false, log);

    /// <summary>An air pass's draw program from the embedded stages <paramref name="vs"/> and <paramref name="fs"/>.</summary>
    private static VkProgramText VkAirGfxText(string vs, string fs, string? fsDefine = null)
    {
        string fsSrc = ShaderSource.Get(fs + ".glsl");
        return VkPrograms.Own(ShaderSource.Get(vs + ".glsl"), fsDefine == null ? fsSrc : ShaderStages.WithDefine(fsSrc, fsDefine));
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

    /// <summary>A list's loose block staged and its draw <paramref name="d"/> filled for Rust, its reads added to
    /// <paramref name="reads"/>; a block that did not fit leaves the list out.</summary>
    private static void VkAirStageGfx(VkBackend vk, VkAirGfxSlot g, VkColourState c, uint ssboBinding, in Matrix4x4 view,
                                      in Matrix4x4 proj, float now, int* viewport, float near, float far, ref int pass,
                                      int vertsPerInst, int instCount, ref VkRustReads reads, out RustAlloyAirDraw d)
    {
        d = default;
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
        if (loose < 0 || pass < 0) { d.LooseAt = -1; return; }
        d = new RustAlloyAirDraw
        {
            Prog = VkRustProg(vk, p), Storage = new BufferBinding(ssboBinding, g.Buf), LooseAt = loose, LooseLen = p.Block.Length,
            Verts = vertsPerInst, Insts = instCount, React = p.React ? (byte)1 : (byte)0,
        };
        VkRustRead(p, ref reads);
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

    /// <summary>The lift's set-0 bindings into <paramref name="s"/>'s lift lists; their counts.</summary>
    private static (int Nu, int Ns, int Nt) VkAirBindDustUp(VkAirState s, VkColourState c, VkProg p, ImageId depthTex)
    {
        BufferBinding[] ubo = s.LiftUbo, ssbo = s.LiftSsbo;
        ImageBinding[] sampled = s.LiftSampled;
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
        return (nu, ns, nt);
    }

    /// <summary>The march's set-0 bindings into <paramref name="s"/>'s march lists; their counts.</summary>
    private static (int Nu, int Ns, int Nt, int Ni) VkAirBindCompute(VkAirState s, VkColourState c, VkDefStage st, ImageId img0,
                                                                    ImageId depthTex, int loose, int pass)
    {
        BufferId lights = VkDeferredLights();
        BufferBinding[] ubo = s.MarchUbo, ssbo = s.MarchSsbo;
        ImageBinding[] sampled = s.MarchSampled, images = s.MarchImages;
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
        return (nu, ns, nt, ni);
    }
}
