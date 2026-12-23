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
    /// <summary>A Vulkan air graphics layer's program and records; Rust makes its pipeline.</summary>
    private sealed class VkAirGfxSlot
    {
        public VkProg? Prog;
        public bool Failed;
        public BufferId Buf;
        public long Cap;
    }

    /// <summary>All Vulkan resources, buffers and pass-order state for the air pass.</summary>
    private sealed class VkAirState
    {
        public VkBackend? Dev;
        public BufferId Def;
        public VkDefStage? Dust;
        public VkProg? DustUpProg;
        public bool DustFailed;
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

        int ribbonCount = wantRibbons && VkAirEnsureGfx(vk, s.Ribbons, ProgEffect.AirRibbons, "vk air ribbons", log)
            ? AirScene.PackRibbons(s.RibbonData) : 0;
        int partCount = 0;
        if (wantParts && VkAirEnsureGfx(vk, s.Parts, ProgEffect.AirParticles, "vk air particles", log))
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
    /// particles move on clock <paramref name="now"/>. <paramref name="laid"/> says the dust was recorded. What the
    /// arena had no room for sits out; false when the device refused the recording.</summary>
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

        int arena0 = c.ArenaUsed;
        BufferBinding* ub = stackalloc BufferBinding[2 * (int)UboSlots.Budget], sb = stackalloc BufferBinding[2 * (int)SsboSlots.Budget];
        ImageBinding* tb = stackalloc ImageBinding[2 * (int)VkBackend.SampledSlots], ib = stackalloc ImageBinding[2 * (int)VkBackend.ImageSlots];
        var room = new VkSetRoom(ub, sb, tb, ib);
        RustAlloyFogBindSet march = room[0], lift = room[1];
        var at = new RustAlloyStaged { Loose = -1, Pass = -1 };
        if (dust && !VkAirDustDispatch(s, windDir, boundsXY, depthTex, viewport, near, far, &march, out at))
        {
            VkSitsOut(VkSit.AirDust, arena0);
            if (ribbonCount == 0 && partCount == 0) return true;
            dust = false;
            at.Pass = -1;
        }

        var f = new RustAlloyAirFrame
        {
            Color = c.Hdr, React = react, Depth = c.Depth, W = w, H = h,
            DepthClear = WorldDepth.Clear, Compare = (byte)WorldDepth.NearerOrEqual,
            DepthCopied = c.DepthRead.IsNull ? (byte)0 : (byte)1,
        };
        var reads = default(RustAlloyReads);
        if (ribbonCount > 0 || partCount > 0)
        {
            RustAlloyAirTerms t = VkAirTerms(in view, in proj, now, viewport, near, far, out RustAlloyFeatTerms feat);
            if (ribbonCount > 0)
                VkAirStageGfx(vk, s.Ribbons, SsboSlots.AirRibbons, in t, &feat, ref at.Pass, AirScene.RibbonSegs * 2, ribbonCount, ref reads, out f.Ribbons);
            if (partCount > 0) VkAirStageGfx(vk, s.Parts, SsboSlots.AirParts, in t, &feat, ref at.Pass, 4, partCount, ref reads, out f.Parts);
        }
        if (dust)
        {
            VkProg up = s.DustUpProg!;
            f.DustW = s.DustW; f.DustH = s.DustH;
            f.UpProg = VkRustProg(vk, up);
            f.UpReact = up.React ? (byte)1 : (byte)0;
            f.Read0 = s.DustLo; f.Read1 = s.DustDepth; f.Read2 = depthTex;
            VkAirLiftOwn(s, up, depthTex, ref lift);
            reads.Add(in up.Reads);
        }
        int engine = (reads.Ubo & 1u << (int)VkUboKind.Engine) != 0 ? VkEngine() : -1;
        VkRustBinds(c, in reads, at.Pass, engine, c.Slots, out RustAlloyFrameBinds binds);

        RustAlloyAirOut o;
        byte rec = RustHost.cxrs_alloy_air_record(vk.Handle, &f, dust ? &march : null, dust ? &lift : null, &binds, arena0, &o);
        if (rec != RustHost.PassRecorded)
        {
            // a block staged for this call that no upload carried is staged again by its next reader
            VkArenaAbandon(arena0);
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
            s.Dust = VkDefLoaded(vk, RustHost.PassAir, RustHost.AirSlotDust);
            if (s.DustUpProg == null)
            {
                s.DustUpProg = VkGet(vk, ProgEffect.AirDustUp);
                if (s.DustUpProg is VkProg up && VkRustProg(vk, up) == 0) { VkProgFree(vk, up); s.DustUpProg = null; }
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

    private static bool VkAirEnsureGfx(VkBackend vk, VkAirGfxSlot g, ProgEffect id, string label, ExtenderLog log)
    {
        if (g.Prog != null) return true;
        if (g.Failed) return false;
        VkProg? p = VkGet(vk, id);
        if (p != null)
        {
            // Rust makes the pipeline the first frame it draws (cx_alloy::air's draw state)
            if (VkRustProg(vk, p) != 0) { g.Prog = p; return true; }
            VkProgFree(vk, p);
        }
        g.Failed = true;
        log.Always($"AlloyRenderer: {label} did NOT build (logged above) -- skipped on this device");
        return false;
    }

    /// <summary>Device check helper for golden verification: builds an air graphics program and destroys it cleanly.</summary>
    internal static bool VkAirGfxBuildCheck(VkBackend vk, ProgEffect id)
    {
        VkProg? p = VkGet(vk, id);
        VkProgFree(vk, p);
        return p != null;
    }

    /// <summary>What the air's two lists share, on clock <paramref name="now"/>; the pass block is staged for the view.</summary>
    private static RustAlloyAirTerms VkAirTerms(in Matrix4x4 view, in Matrix4x4 proj, float now, int* viewport, float near, float far,
                                                out RustAlloyFeatTerms feat)
    {
        StagePass(viewport, near, far);
        FeatureTerms(viewport[2], viewport[3], out feat);
        feat.Now = now;
        return new RustAlloyAirTerms
        {
            View = view, Proj = proj, Material = MaterialModel, RibbonTint = AirScene.RibbonTint,
            LightOcc = new Vector2(Lighting.HiddenLights.V ? 1f : 0f, GlossyRough), LocalMedia = 1f, SunMedia = 1f,
            LmMovers = LightmapBake.MoverMode, Cubes = PassCubes, Indoors = (AirScene.On() ? AirScene.Indoors : FrameInputs.Interior) ? 1 : 0,
            Soft = !_vkc.DepthRead.IsNull ? 1 : 0,
        };
    }

    /// <summary>A list's loose block staged and its draw <paramref name="d"/> filled for Rust, its reads added to
    /// <paramref name="reads"/>; a block that did not fit leaves the list out.</summary>
    private static void VkAirStageGfx(VkBackend vk, VkAirGfxSlot g, uint ssboBinding, in RustAlloyAirTerms t, RustAlloyFeatTerms* feat,
                                      ref int pass, int vertsPerInst, int instCount, ref RustAlloyReads reads, out RustAlloyAirDraw d)
    {
        d = default;
        VkProg p = g.Prog!;
        int loose = VkEffect(p, in t, feat);
        if (pass < 0) pass = VkArenaPass();
        if (loose < 0 || pass < 0)
        {
            d.LooseAt = -1;
            RustHost.cxrs_alloy_arena_sits(_vkc.ArenaKey, VkSit.Air);
            return;
        }
        d = new RustAlloyAirDraw
        {
            Prog = VkRustProg(vk, p), Storage = new BufferBinding(ssboBinding, g.Buf), LooseAt = loose, LooseLen = p.BlockBytes,
            Verts = vertsPerInst, Insts = instCount, React = p.React ? (byte)1 : (byte)0,
        };
        reads.Add(in p.Reads);
    }

    /// <summary>The dust's march: its block and the pass block staged, and its set over the air's own field, noise, depth and
    /// images. False as <see cref="VkEffectDispatch"/>.</summary>
    private static bool VkAirDustDispatch(VkAirState s, in Vector4 windDir, in Vector4 boundsXY, ImageId depthTex, int* viewport, float near, float far,
                                          RustAlloyFogBindSet* set, out RustAlloyStaged at)
    {
        VkDefStage st = s.Dust!;
        StagePass(viewport, near, far);
        var t = new RustAlloyAirDustTerms
        {
            Material = MaterialModel, WindDir = windDir, PlaceTint = AirScene.GroundTint, BoundsXY = boundsXY,
            Tiles = new Int3(AirScene.DarkW, AirScene.DarkH, AirScene.DarkOutside ? 1 : 0), LightOcc = new Vector2(Lighting.HiddenLights.V ? 1f : 0f, GlossyRough),
            LocalMedia = 1f, SunMedia = 1f, LmMovers = LightmapBake.MoverMode, Cubes = PassCubes,
        };
        AirScene.DarkRows.CopyTo(t.Hidden);
        RustAlloyFeatTerms feat = default;
        if (st.Fogs) FogTerms(ref feat);
        Span<ImageBinding> sampled = stackalloc ImageBinding[2], images = stackalloc ImageBinding[2];
        int nt = 0, ni = 0;
        foreach (ref readonly RustAlloyPlanEntry e in st.Declared.AsSpan())
            if (e.Class == RustAlloyPlanEntry.Image && ni < images.Length) images[ni++] = new ImageBinding(e.Binding, e.Binding == 1 ? s.DustDepth : s.DustLo);
            else if (e.Class != RustAlloyPlanEntry.Sampled || nt >= sampled.Length) continue;
            else if (st.Opaques[e.Decl].Name == "uAirNoise") sampled[nt++] = new ImageBinding(e.Binding, s.AirNoise, s.AirNoiseSamp);
            else if (e.Binding == TextureSlots.GbufDepth) sampled[nt++] = new ImageBinding(e.Binding, depthTex);
        VkDispatchFrame(in st.Reads, default, out RustAlloyDispatchFrame frame);
        return VkEffectDispatch(st, in t, true, in frame.Binds, [new(SsboSlots.Air, s.Air)], sampled[..nt], images[..ni], set, out at,
                                st.Fogs ? &feat : null, [new(UboSlots.Deferred, s.Def)]);
    }

    /// <summary>What the lift <paramref name="up"/> binds of its own, by slot, into <paramref name="own"/>'s arrays: the march's block and
    /// images, the scene depth, and the maps it takes by name.</summary>
    private static void VkAirLiftOwn(VkAirState s, VkProg up, ImageId depthTex, ref RustAlloyFogBindSet own)
    {
        SamplerId raw = _vkc.Raw;
        int nt = 0, ni = 0;
        foreach (ref readonly RustAlloyPlanEntry e in up.Plan.AsSpan())
        {
            if (e.Class != RustAlloyPlanEntry.Sampled) continue;
            string name = up.Opaques[e.Decl].Name;
            ImageId img = name == "uAirDust" ? s.DustLo : name == "uAirDepth" ? s.DustDepth
                        : name == "uGbDepth" || e.Binding == TextureSlots.GbufDepth ? depthTex : default;
            if (!img.IsNull) own.Sampled[nt++] = new ImageBinding(e.Binding, img, raw);
        }
        VkRustOwn(up, _vkc, own.SampledRoom, ref nt, own.ImagesRoom, ref ni);
        own.Uniforms[0] = new BufferBinding(UboSlots.Deferred, s.Def);
        (own.Nu, own.Ns, own.Nt, own.Ni) = (1, 0, (uint)nt, (uint)ni);
    }
}
