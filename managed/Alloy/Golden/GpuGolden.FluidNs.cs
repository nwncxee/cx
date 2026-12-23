using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

internal static partial class GpuGolden
{
    private const int NsGoldN = FluidWater.NsGridSize;
    private const int NsGoldObsN = 512;
    private const int NsGoldGroup = 16;

    /// <summary>GPU golden running the real shipped 128x128 2D incompressible Navier-Stokes compute pipeline
    /// (<c>cx_flns_adv_cs</c>, <c>cx_flns_div_cs</c>, <c>cx_flns_sor_cs</c>, <c>cx_flns_prj_cs</c>) across four
    /// physics scenarios (circular pier wake shedding, a wader that must stir no current, a plunge jet, exact
    /// integer clipmap shift, and elevation-cliff isolation), then <c>cx_flrip_cs</c> for what a wader does do.</summary>
    private static void FluidNsSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        VkProgramText advT = VkGlsl.TranslateCompute(ShaderSource.Get(FluidWater.ShdNsAdvCs + ".glsl"), RustHost.ProgUnits(RustHost.ProgUnitsWorld));
        VkProgramText divT = VkGlsl.TranslateCompute(ShaderSource.Get(FluidWater.ShdNsDivCs + ".glsl"), RustHost.ProgUnits(RustHost.ProgUnitsWorld));
        VkProgramText sorT = VkGlsl.TranslateCompute(ShaderSource.Get(FluidWater.ShdNsSorCs + ".glsl"), RustHost.ProgUnits(RustHost.ProgUnitsWorld));
        VkProgramText prjT = VkGlsl.TranslateCompute(ShaderSource.Get(FluidWater.ShdNsPrjCs + ".glsl"), RustHost.ProgUnits(RustHost.ProgUnitsWorld));
        if (advT.Error != null || divT.Error != null || sorT.Error != null || prjT.Error != null)
        {
            check.Expect(false, $"FluidNs golden shaders translate: adv={advT.Error} div={divT.Error} sor={sorT.Error} prj={prjT.Error}");
            return;
        }

        PipelineId advPipe = default, divPipe = default, sorPipe = default, prjPipe = default;
        ImageId velA = default, velB = default, divImg = default, presA = default, presB = default;
        ImageId obsImg = default, flowImg = default;
        ImageId oceanC0Img = default, oceanC0NImg = default, oceanC1Img = default;
        BufferId fluidUbo = default, impUbo = default, readBuf = default;
        SamplerId linearClamp = default, rawSmp = default;

        try
        {
            advPipe = vk.CreateCompute(advT.Cs, "gold flns adv");
            divPipe = vk.CreateCompute(divT.Cs, "gold flns div");
            sorPipe = vk.CreateCompute(sorT.Cs, "gold flns sor");
            prjPipe = vk.CreateCompute(prjT.Cs, "gold flns prj");
            if (advPipe.IsNull || divPipe.IsNull || sorPipe.IsNull || prjPipe.IsNull)
            {
                check.Expect(false, "FluidNs golden compute pipelines created");
                return;
            }

            const ImageUse nsUse = ImageUse.Storage | ImageUse.Sampled | ImageUse.CopyDst | ImageUse.CopySrc;
            velA = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, NsGoldN, NsGoldN, 1, 1, 1, 1, nsUse, "gold flns vel a"));
            velB = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, NsGoldN, NsGoldN, 1, 1, 1, 1, nsUse, "gold flns vel b"));
            divImg = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg32F, NsGoldN, NsGoldN, 1, 1, 1, 1, nsUse, "gold flns div"));
            presA = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg32F, NsGoldN, NsGoldN, 1, 1, 1, 1, nsUse, "gold flns pres a"));
            presB = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg32F, NsGoldN, NsGoldN, 1, 1, 1, 1, nsUse, "gold flns pres b"));
            obsImg = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, NsGoldObsN, NsGoldObsN, 1, 1, 1, 1, ImageUse.Sampled | ImageUse.CopyDst, "gold flns obs"));
            flowImg = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, NsGoldN, NsGoldN, 1, 1, 1, 1, ImageUse.Sampled | ImageUse.CopyDst, "gold flns flow"));
            oceanC0Img = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, 1, 1, 1, 1, 1, 1, ImageUse.Sampled | ImageUse.CopyDst, "gold flns c0"));
            oceanC0NImg = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, 1, 1, 1, 1, 1, 1, ImageUse.Sampled | ImageUse.CopyDst, "gold flns c0n"));
            oceanC1Img = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, 1, 1, 1, 1, 1, 1, ImageUse.Sampled | ImageUse.CopyDst, "gold flns c1"));

            int uboBytes = Marshal.SizeOf<FluidBlock>();
            fluidUbo = vk.CreateBuffer(new BufferDesc(uboBytes, BufferUse.Uniform | BufferUse.CopyDst, MemoryKind.Device, "gold flns ubo"));
            impUbo = vk.CreateBuffer(new BufferDesc(4096, BufferUse.Uniform | BufferUse.CopyDst, MemoryKind.Device, "gold flns zero imp"));
            int readBytes = NsGoldN * NsGoldN * 4 * sizeof(ushort);
            readBuf = vk.CreateBuffer(new BufferDesc(readBytes, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "gold flns readback"));
            linearClamp = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Clamp));
            rawSmp = vk.CreateSampler(new SamplerDesc(Filter.Nearest, Filter.Nearest, MipMode.None, Wrap.Clamp));
            if (velA.IsNull || velB.IsNull || divImg.IsNull || presA.IsNull || presB.IsNull
                || obsImg.IsNull || flowImg.IsNull || oceanC0Img.IsNull || oceanC0NImg.IsNull || oceanC1Img.IsNull
                || fluidUbo.IsNull || impUbo.IsNull || readBuf.IsNull
                || linearClamp.IsNull || rawSmp.IsNull)
            {
                check.Expect(false, "FluidNs golden GPU resources allocated");
                return;
            }

            // Helper to bind a single NS compute stage using its reflected opaques.
            void BindStage(CommandList cl, List<VkOpaque> opaques, ImageId readVel, ImageId readPres, ImageId readDiv,
                           ImageId img0, ImageId img1 = default)
            {
                Span<BufferBinding> ubos = stackalloc BufferBinding[4];
                Span<ImageBinding> sampled = stackalloc ImageBinding[6];
                Span<ImageBinding> images = stackalloc ImageBinding[4];
                int nu = 0, nt = 0, ni = 0;
                foreach (VkOpaque o in opaques)
                {
                    if (o.Set != 0) continue;
                    switch (o.Kind)
                    {
                        case VkBindKind.UniformBlock:
                            ubos[nu++] = o.Binding == UboSlots.Fluid
                                ? new BufferBinding(o.Binding, fluidUbo, 0, uboBytes)
                                : new BufferBinding(o.Binding, impUbo);
                            break;
                        case VkBindKind.Sampled:
                            if (o.Name == "uFlVel") sampled[nt++] = new ImageBinding(o.Binding, readVel, linearClamp);
                            else if (o.Name == "uFlObstacle") sampled[nt++] = new ImageBinding(o.Binding, obsImg, linearClamp);
                            else if (o.Name == "uFlFlowField") sampled[nt++] = new ImageBinding(o.Binding, flowImg, linearClamp);
                            else if (o.Name == "uFlOceanC0") sampled[nt++] = new ImageBinding(o.Binding, oceanC0Img, linearClamp);
                            else if (o.Name == "uFlOceanC0N") sampled[nt++] = new ImageBinding(o.Binding, oceanC0NImg, linearClamp);
                            else if (o.Name == "uFlOceanC1") sampled[nt++] = new ImageBinding(o.Binding, oceanC1Img, linearClamp);
                            else if (o.Name == "uFlNsPres") sampled[nt++] = new ImageBinding(o.Binding, readPres, rawSmp);
                            else if (o.Name == "uFlNsDiv") sampled[nt++] = new ImageBinding(o.Binding, readDiv, rawSmp);
                            break;
                        case VkBindKind.StorageImage:
                            images[ni++] = new ImageBinding(o.Binding, o.Binding == 0 ? img0 : img1);
                            break;
                    }
                }
                cl.BindSet(0, new BindSet(ubos[..nu], default, sampled[..nt], images[..ni]));
            }

            void UploadFlow(Vector2 dir)
            {
                var flow = new Half[NsGoldN * NsGoldN * 4];
                Half hx = (Half)dir.X, hy = (Half)dir.Y, hz = (Half)1f, ha = (Half)1f;
                for (int i = 0; i < NsGoldN * NsGoldN; i++)
                {
                    int b = i * 4;
                    flow[b] = hx; flow[b + 1] = hy; flow[b + 2] = hz; flow[b + 3] = ha;
                }
                vk.Upload(flowImg, 0, 0, MemoryMarshal.AsBytes(flow.AsSpan()));
            }

            void UploadOceanTexel(Vector4 c0, Vector4 c0n, Vector4 c1)
            {
                Half[] t0 = [(Half)c0.X, (Half)c0.Y, (Half)c0.Z, (Half)c0.W];
                Half[] t0n = [(Half)c0n.X, (Half)c0n.Y, (Half)c0n.Z, (Half)c0n.W];
                Half[] t1 = [(Half)c1.X, (Half)c1.Y, (Half)c1.Z, (Half)c1.W];
                vk.Upload(oceanC0Img, 0, 0, MemoryMarshal.AsBytes(t0.AsSpan()));
                vk.Upload(oceanC0NImg, 0, 0, MemoryMarshal.AsBytes(t0n.AsSpan()));
                vk.Upload(oceanC1Img, 0, 0, MemoryMarshal.AsBytes(t1.AsSpan()));
            }
            UploadOceanTexel(Vector4.Zero, Vector4.Zero, Vector4.Zero);

            FluidBlock MakeBlock(float spanM, float dt, Vector2 shift, int flags, Vector4 river)
            {
                return new FluidBlock
                {
                    Origin = new Vector4(0f, 0f, spanM, 1f / spanM),
                    Time = new Vector4(dt, 0f, spanM / 256f, 0f),
                    Shift = new Vector4(shift.X, shift.Y, 256f, 1f / 256f),
                    Wind = new Vector4(1f, 0f, 0f, 1f),
                    Look = new Vector4(1f, 1f, 1f, 1f),
                    Counts = new Int4 { X = 0, Y = 0, Z = flags, W = 1 },
                    Ocean = new Vector4(48f, 9f, 1.15f, 0f),
                    ObsBounds = new Vector4(0f, 0f, spanM, 1f / spanM),
                    River = river,
                };
            }

            bool RunSteps(in FluidBlock baseBlk, int steps, int sorSweeps, bool clearFirst, out float[] velOut)
            {
                velOut = new float[NsGoldN * NsGoldN * 4];
                var uboBytesArr = new byte[uboBytes];
                int groups = NsGoldN / NsGoldGroup;
                int presPing = 0;
                for (int step = 0; step < steps; step++)
                {
                    FluidBlock blk = baseBlk;
                    if (step > 0)
                    {
                        blk.Counts.Z &= ~FluidWater.FlagReset;
                        blk.Shift.X = 0f;
                        blk.Shift.Y = 0f;
                    }
                    MemoryMarshal.Write(uboBytesArr, in blk);
                    var cl = new CommandList($"gold flns step {step}", 1 << 16, log);
                    if (clearFirst && step == 0)
                    {
                        cl.ClearImage(velA);
                        cl.ClearImage(velB);
                        cl.ClearImage(divImg);
                        cl.ClearImage(presA);
                        cl.ClearImage(presB);
                        cl.ZeroBuffer(impUbo);
                        cl.ReadImages([velA, presA]);
                    }
                    else if (step == 0)
                    {
                        cl.ReadImages([velA, presA]);
                    }
                    cl.UpdateBuffer(fluidUbo, 0, uboBytesArr);

                    ImageId pPrev = presPing == 0 ? presA : presB;
                    ImageId pSeed = presPing == 0 ? presB : presA;

                    cl.SetPipeline(advPipe);
                    BindStage(cl, advT.Opaques, velA, pPrev, divImg, velB);
                    cl.Dispatch(groups, groups);
                    cl.ReadImages([velB]);

                    cl.SetPipeline(divPipe);
                    BindStage(cl, divT.Opaques, velB, pPrev, divImg, divImg, pSeed);
                    cl.Dispatch(groups, groups);
                    presPing ^= 1;
                    cl.ReadImages([divImg, pSeed]);

                    cl.SetPipeline(sorPipe);
                    for (int k = 0; k < sorSweeps * 2; k++)
                    {
                        ImageId pRd = presPing == 0 ? presA : presB;
                        ImageId pWr = presPing == 0 ? presB : presA;
                        BindStage(cl, sorT.Opaques, velB, pRd, divImg, pWr);
                        cl.Dispatch(groups, groups);
                        cl.ReadImages([pWr]);
                        presPing ^= 1;
                    }

                    ImageId pFinal = presPing == 0 ? presA : presB;
                    cl.SetPipeline(prjPipe);
                    BindStage(cl, prjT.Opaques, velB, pFinal, divImg, velA);
                    cl.Dispatch(groups, groups);
                    cl.ReadImages([velA]);

                    if (step == steps - 1)
                        cl.CopyImageToBuffer(new CopyToBufferCmd(velA, new ImageRegion(0, 0, 0, 0), NsGoldN, NsGoldN, readBuf, 0));
                    if (!vk.Submit(cl)) return false;
                }

                var rawHalf = new Half[NsGoldN * NsGoldN * 4];
                if (!vk.ReadBack(readBuf, MemoryMarshal.AsBytes(rawHalf.AsSpan()))) return false;
                for (int i = 0; i < rawHalf.Length; i++) velOut[i] = (float)rawHalf[i];
                return true;
            }

            // ---- Case 1: River past circular pier (r = 2.5 m at (32, 32) in 64 m box, inflow (+1.8, 0)) ----
            const float span = 64f;
            const float dx = span / NsGoldN;
            var obsData = new Half[NsGoldObsN * NsGoldObsN * 4];
            for (int y = 0; y < NsGoldObsN; y++)
            {
                float wy = (y + 0.5f) * (span / NsGoldObsN);
                for (int x = 0; x < NsGoldObsN; x++)
                {
                    float wx = (x + 0.5f) * (span / NsGoldObsN);
                    float dist = MathF.Sqrt((wx - 32f) * (wx - 32f) + (wy - 32f) * (wy - 32f));
                    int b = (y * NsGoldObsN + x) * 4;
                    if (dist < 2.5f)
                    {
                        obsData[b] = (Half)2f; obsData[b + 1] = (Half)0f; obsData[b + 2] = (Half)0f; obsData[b + 3] = (Half)(-1f);
                    }
                    else
                    {
                        float wallEdge = Math.Clamp(1f - (dist - 2.5f) / 1.5f, 0f, 1f);
                        obsData[b] = (Half)0f; obsData[b + 1] = (Half)0f; obsData[b + 2] = (Half)0f; obsData[b + 3] = (Half)wallEdge;
                    }
                }
            }
            vk.Upload(obsImg, 0, 0, MemoryMarshal.AsBytes(obsData.AsSpan()));
            UploadFlow(new Vector2(1f, 0f));

            FluidBlock pierBlk = MakeBlock(span, 1f / 60f, Vector2.Zero, FluidWater.FlagReset | FluidWater.FlagObsReady,
                                           new Vector4(1.8f, 0f, 1f, 1f));
            if (!RunSteps(in pierBlk, steps: 36, sorSweeps: 10, clearFirst: true, out float[] pierVel))
            {
                check.Expect(false, "FluidNs Case 1 GPU run succeeded");
                return;
            }

            bool allFinite = true;
            float maxSpd = 0f, maxOmega = 0f;
            bool dryZero = true;
            double divSum = 0;
            int divCnt = 0;
            float upperPeakNegW = 0f, lowerPeakPosW = 0f;
            float upperShoulderUy = 0f, lowerShoulderUy = 0f;
            int upShCnt = 0, loShCnt = 0;
            for (int y = 0; y < NsGoldN; y++)
            {
                float wy = (y + 0.5f) * dx;
                for (int x = 0; x < NsGoldN; x++)
                {
                    float wx = (x + 0.5f) * dx;
                    int b = (y * NsGoldN + x) * 4;
                    float ux = pierVel[b], uy = pierVel[b + 1], om = pierVel[b + 2], wet = pierVel[b + 3];
                    if (!float.IsFinite(ux) || !float.IsFinite(uy) || !float.IsFinite(om) || !float.IsFinite(wet))
                        allFinite = false;
                    maxSpd = MathF.Max(maxSpd, MathF.Sqrt(ux * ux + uy * uy));
                    maxOmega = MathF.Max(maxOmega, MathF.Abs(om));
                    float dist = MathF.Sqrt((wx - 32f) * (wx - 32f) + (wy - 32f) * (wy - 32f));
                    if (dist < 2.0f && (MathF.Abs(ux) > 1e-4f || MathF.Abs(uy) > 1e-4f || MathF.Abs(om) > 1e-4f || wet > 0.5f))
                        dryZero = false;
                    if (wx >= 28.5f && wx <= 30.8f && wy >= 32.6f && wy <= 35.2f && wet > 0.5f)
                    {
                        upperShoulderUy += uy;
                        upShCnt++;
                    }
                    if (wx >= 28.5f && wx <= 30.8f && wy >= 28.8f && wy <= 31.4f && wet > 0.5f)
                    {
                        lowerShoulderUy += uy;
                        loShCnt++;
                    }
                    if (wx >= 34.0f && wx <= 39.0f && wy >= 32.6f && wy <= 36.0f && wet > 0.5f)
                        upperPeakNegW = MathF.Min(upperPeakNegW, om);
                    if (wx >= 34.0f && wx <= 39.0f && wy >= 28.0f && wy <= 31.4f && wet > 0.5f)
                        lowerPeakPosW = MathF.Max(lowerPeakPosW, om);

                    if (x > 2 && x < NsGoldN - 3 && y > 2 && y < NsGoldN - 3 && wet > 0.5f)
                    {
                        int bL = (y * NsGoldN + (x - 1)) * 4;
                        int bR = (y * NsGoldN + (x + 1)) * 4;
                        int bD = ((y - 1) * NsGoldN + x) * 4;
                        int bU = ((y + 1) * NsGoldN + x) * 4;
                        if (pierVel[bL + 3] > 0.5f && pierVel[bR + 3] > 0.5f && pierVel[bD + 3] > 0.5f && pierVel[bU + 3] > 0.5f)
                        {
                            float d = ((pierVel[bR] - pierVel[bL]) + (pierVel[bU + 1] - pierVel[bD + 1])) / (2f * dx);
                            divSum += Math.Abs(d);
                            divCnt++;
                        }
                    }
                }
            }
            float meanDiv = divCnt > 0 ? (float)(divSum / divCnt) : 99f;
            float avgUpUy = upShCnt > 0 ? upperShoulderUy / upShCnt : 0f;
            float avgLoUy = loShCnt > 0 ? lowerShoulderUy / loShCnt : 0f;
            check.Expect(allFinite && maxSpd <= 6.02f && maxOmega <= 12.02f,
                $"FluidNs pier: finite & bounded (maxSpd={maxSpd:F2}, maxOmega={maxOmega:F2})");
            check.Expect(dryZero, "FluidNs pier: dry interior stays strictly zero and wet=0");
            check.Expect(avgUpUy > 0.1f && avgLoUy < -0.1f,
                $"FluidNs pier: upstream deflection outward (upUy={avgUpUy:F2}, loUy={avgLoUy:F2})");
            check.Expect(meanDiv < 0.25f,
                $"FluidNs pier: low interior divergence (mean|div|={meanDiv:F3} s^-1)");
            check.Expect(upperPeakNegW < -0.25f && lowerPeakPosW > 0.25f,
                $"FluidNs pier: counter-rotating wake vorticity (upper={upperPeakNegW:F2}, lower={lowerPeakPosW:F2})");

            // ---- Case 2: Calm pond + moving wader ----
            for (int i = 0; i < NsGoldObsN * NsGoldObsN; i++)
            {
                int b = i * 4;
                obsData[b] = (Half)0f; obsData[b + 1] = (Half)0f; obsData[b + 2] = (Half)1f; obsData[b + 3] = (Half)0f;
            }
            vk.Upload(obsImg, 0, 0, MemoryMarshal.AsBytes(obsData.AsSpan()));
            FluidBlock moverBlk = MakeBlock(span, 1f / 60f, Vector2.Zero, FluidWater.FlagReset | FluidWater.FlagObsReady, Vector4.Zero);
            moverBlk.Counts.X = 1;
            moverBlk.MoverPos[0] = new Vector4(32f, 32f, 0f, 0.6f);
            moverBlk.MoverVel[0] = new Vector4(2.5f, 0f, 0f, 1.0f);
            if (!RunSteps(in moverBlk, steps: 12, sorSweeps: 8, clearFirst: true, out float[] moverVel))
            {
                check.Expect(false, "FluidNs Case 2 GPU run succeeded");
                return;
            }

            // A wader is a free-surface disturbance (cx_flrip_cs): it must leave this solver's water still, or its push
            // becomes a whirlpool that 2D flow keeps for seconds.
            float wadeMaxSpd = 0f, wadeMaxW = 0f;
            foreach (Vector4 cellVel in MemoryMarshal.Cast<float, Vector4>(moverVel))
            {
                wadeMaxSpd = MathF.Max(wadeMaxSpd, MathF.Sqrt(cellVel.X * cellVel.X + cellVel.Y * cellVel.Y));
                wadeMaxW = MathF.Max(wadeMaxW, MathF.Abs(cellVel.Z));
            }
            check.Expect(wadeMaxSpd < 1e-3f && wadeMaxW < 1e-3f,
                $"FluidNs mover: a wader stirs no current and no vorticity (maxSpd={wadeMaxSpd:F5}, maxW={wadeMaxW:F5})");

            // ---- Case 2b: Waterfall plunge jet (line x = 32, y = 31..33, pushing +X) in the same calm pond ----
            FluidBlock jetBlk = MakeBlock(span, 1f / 60f, Vector2.Zero, FluidWater.FlagReset | FluidWater.FlagObsReady, Vector4.Zero);
            jetBlk.FallCtrl.X = 1;
            jetBlk.FallSeg[0] = new Vector4(32f, 31f, 32f, 33f);
            jetBlk.FallMeta[0] = new Vector4(2f, 0f, 1f, 0f);
            if (!RunSteps(in jetBlk, steps: 12, sorSweeps: 8, clearFirst: true, out float[] jetVel))
            {
                check.Expect(false, "FluidNs Case 2b GPU run succeeded");
                return;
            }
            ReadOnlySpan<Vector4> jet = MemoryMarshal.Cast<float, Vector4>(jetVel);
            float centerUx = 0f, peakSpdX = -1f;
            int peakX = -1;
            for (int y = 0; y < NsGoldN; y++)
            {
                float wy = (y + 0.5f) * dx;
                for (int x = 0; x < NsGoldN; x++)
                {
                    float wx = (x + 0.5f) * dx;
                    int cellAt = y * NsGoldN + x;
                    float ux = jet[cellAt].X;
                    if (MathF.Abs(wx - 32f) < 0.6f && MathF.Abs(wy - 32f) < 0.6f)
                        centerUx = MathF.Max(centerUx, ux);
                    if (ux > peakSpdX) { peakSpdX = ux; peakX = x; }
                }
            }
            const int cornerAt = 4 * NsGoldN + 4;
            Vector4 corner = jet[cornerAt];
            float cornerSpd = MathF.Sqrt(corner.X * corner.X + corner.Y * corner.Y);
            check.Expect(centerUx > 0.1f && cornerSpd < 1e-3f,
                $"FluidNs jet: a plunge jet drives the pool outward (ux={centerUx:F2}, corner={cornerSpd:F5})");

            // ---- Case 3: Exact integer clipmap shift (sim_shift = (8, 0) on 256 -> nsShift = (8, 0) on 256) ----
            FluidBlock shiftBlk = MakeBlock(span, 1f / 60f, new Vector2(8f, 0f), FluidWater.FlagObsReady, Vector4.Zero);
            if (!RunSteps(in shiftBlk, steps: 1, sorSweeps: 8, clearFirst: false, out float[] shiftedVel))
            {
                check.Expect(false, "FluidNs Case 3 GPU run succeeded");
                return;
            }
            float shPeakXVal = -1f;
            int shPeakX = -1;
            bool shiftClean = true;
            for (int y = 0; y < NsGoldN; y++)
            {
                for (int x = 0; x < NsGoldN; x++)
                {
                    int b = (y * NsGoldN + x) * 4;
                    if (!float.IsFinite(shiftedVel[b]) || !float.IsFinite(shiftedVel[b + 1]) || shiftedVel[b + 3] < 0.5f)
                        shiftClean = false;
                    if (shiftedVel[b] > shPeakXVal) { shPeakXVal = shiftedVel[b]; shPeakX = x; }
                }
            }
            check.Expect(shiftClean && Math.Abs((peakX - shPeakX) - 8) <= 1,
                $"FluidNs shift: jet peak shifted -8 cells (before={peakX}, after={shPeakX}, clean={shiftClean})");

            // ---- Case 4: 4 m elevation cliff isolation (x < 32 at z = 4.0, x >= 32 at z = 0.0) ----
            for (int y = 0; y < NsGoldObsN; y++)
            {
                for (int x = 0; x < NsGoldObsN; x++)
                {
                    float wx = (x + 0.5f) * (span / NsGoldObsN);
                    float z = wx < 32f ? 4.0f : 0.0f;
                    int b = (y * NsGoldObsN + x) * 4;
                    obsData[b] = (Half)z; obsData[b + 1] = (Half)0f; obsData[b + 2] = (Half)0.5f; obsData[b + 3] = (Half)0f;
                }
            }
            vk.Upload(obsImg, 0, 0, MemoryMarshal.AsBytes(obsData.AsSpan()));
            FluidBlock cliffBlk = MakeBlock(span, 1f / 60f, Vector2.Zero, FluidWater.FlagReset | FluidWater.FlagObsReady, Vector4.Zero);
            // A plunge jet on the upper terrace (its pool at z = 4.0) pushes that water toward the cliff edge.
            cliffBlk.FallCtrl.X = 1;
            cliffBlk.FallSeg[0] = new Vector4(29f, 31f, 29f, 33f);
            cliffBlk.FallMeta[0] = new Vector4(6f, 4f, 1f, 0f);
            if (!RunSteps(in cliffBlk, steps: 16, sorSweeps: 8, clearFirst: true, out float[] cliffVel))
            {
                check.Expect(false, "FluidNs Case 4 GPU run succeeded");
                return;
            }
            float upperMaxUx = 0f, lowerMaxLeakUx = 0f;
            for (int y = 0; y < NsGoldN; y++)
            {
                float wy = (y + 0.5f) * dx;
                if (wy < 30.5f || wy > 33.5f) continue;
                for (int x = 0; x < NsGoldN; x++)
                {
                    float wx = (x + 0.5f) * dx;
                    int b = (y * NsGoldN + x) * 4;
                    float ux = MathF.Abs(cliffVel[b]);
                    if (wx >= 28.0f && wx <= 31.2f) upperMaxUx = MathF.Max(upperMaxUx, ux);
                    else if (wx >= 32.0f && wx <= 33.5f) lowerMaxLeakUx = MathF.Max(lowerMaxLeakUx, ux);
                }
            }
            check.Expect(upperMaxUx > 0.1f && lowerMaxLeakUx < 0.05f,
                $"FluidNs cliff: upper terrace isolated from lower pool (upper={upperMaxUx:F2}, lowerLeak={lowerMaxLeakUx:F4})");

            // ---- Case 5: Harbor wave-slap deflection & corner eddy around an L-shaped dock (x>=32 && y>=32) ----
            for (int y = 0; y < NsGoldObsN; y++)
            {
                float wy = (y + 0.5f) * (span / NsGoldObsN);
                for (int x = 0; x < NsGoldObsN; x++)
                {
                    float wx = (x + 0.5f) * (span / NsGoldObsN);
                    int b = (y * NsGoldObsN + x) * 4;
                    if (wx >= 32f && wy >= 32f)
                    {
                        obsData[b] = (Half)2f; obsData[b + 1] = (Half)0f; obsData[b + 2] = (Half)0f; obsData[b + 3] = (Half)(-1f);
                    }
                    else
                    {
                        float dxD = MathF.Max(32f - wx, 0f);
                        float dyD = MathF.Max(32f - wy, 0f);
                        float distDock = MathF.Sqrt(dxD * dxD + dyD * dyD);
                        float wallEdge = Math.Clamp(1f - distDock / 2.0f, 0f, 1f);
                        Vector2 n = distDock > 1e-4f ? new Vector2(-dxD / distDock, -dyD / distDock) : new Vector2(-1f, 0f);
                        float angEnc = MathF.Atan2(n.Y, n.X) + 4f;
                        obsData[b] = (Half)0f; obsData[b + 1] = (Half)angEnc; obsData[b + 2] = (Half)0.85f; obsData[b + 3] = (Half)wallEdge;
                    }
                }
            }
            vk.Upload(obsImg, 0, 0, MemoryMarshal.AsBytes(obsData.AsSpan()));
            UploadOceanTexel(new Vector4(0f, 0f, 0.22f, 0f), new Vector4(0f, 0f, 0.8f, 0f), new Vector4(0f, 0f, 0f, 0.45f));
            FluidBlock cornerBlk = MakeBlock(span, 1f / 60f, Vector2.Zero,
                                             FluidWater.FlagReset | FluidWater.FlagFftReady | FluidWater.FlagObsReady, Vector4.Zero);
            if (!RunSteps(in cornerBlk, steps: 16, sorSweeps: 10, clearFirst: true, out float[] cornerVel))
            {
                check.Expect(false, "FluidNs Case 5 GPU run succeeded");
                return;
            }
            bool cornerFinite = true, dockZero = true;
            float maxLatUy = 0f, maxCornerW = 0f;
            for (int y = 0; y < NsGoldN; y++)
            {
                float wy = (y + 0.5f) * dx;
                for (int x = 0; x < NsGoldN; x++)
                {
                    float wx = (x + 0.5f) * dx;
                    int b = (y * NsGoldN + x) * 4;
                    float ux = cornerVel[b], uy = cornerVel[b + 1], om = cornerVel[b + 2], wet = cornerVel[b + 3];
                    if (!float.IsFinite(ux) || !float.IsFinite(uy) || !float.IsFinite(om)) cornerFinite = false;
                    if (wx >= 32.5f && wy >= 32.5f && (MathF.Abs(ux) > 1e-4f || MathF.Abs(uy) > 1e-4f || wet > 0.5f)) dockZero = false;
                    if (wx >= 30.0f && wx <= 31.8f && wy >= 30.5f && wy <= 36.5f && wet > 0.5f)
                        maxLatUy = MathF.Max(maxLatUy, MathF.Abs(uy));
                    if (wx >= 29.5f && wx <= 34.5f && wy >= 29.5f && wy <= 34.5f && wet > 0.5f)
                        maxCornerW = MathF.Max(maxCornerW, MathF.Abs(om));
                }
            }
            check.Expect(cornerFinite && dockZero && maxLatUy > 0.15f && maxCornerW > 0.25f,
                $"FluidNs corner: wave slap deflects & sheds eddy (latUy={maxLatUy:F2}, maxW={maxCornerW:F2}, dockZero={dockZero})");

            // ---- Case 6: cx_flbob_cs 5-point wave height & slope probe + calm mode suppression ----
            VkProgramText bobT = VkGlsl.TranslateCompute(ShaderSource.Get(FluidWater.ShdBobCs + ".glsl"), RustHost.ProgUnits(RustHost.ProgUnitsWorld));
            check.Expect(bobT.Error == null, $"FluidBob golden shader translates: {bobT.Error}");
            if (bobT.Error == null)
            {
                PipelineId bobPipe = vk.CreateCompute(bobT.Cs, "gold flbob");
                ImageId simImg = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, 64, 64, 1, 1, 1, 1,
                                                              ImageUse.Sampled | ImageUse.CopyDst, "gold flbob sim"));
                const int bobBytes = FluidWater.MaxBuoyancyObjects * 16;
                BufferId bobIn = vk.CreateBuffer(new BufferDesc(bobBytes, BufferUse.Storage | BufferUse.CopyDst, MemoryKind.Device, "gold flbob in"));
                BufferId bobOut = vk.CreateBuffer(new BufferDesc(bobBytes, BufferUse.Storage | BufferUse.CopySrc, MemoryKind.Device, "gold flbob out"));
                BufferId bobRead = vk.CreateBuffer(new BufferDesc(bobBytes, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "gold flbob read"));
                try
                {
                    if (!bobPipe.IsNull && !simImg.IsNull && !bobIn.IsNull && !bobOut.IsNull && !bobRead.IsNull)
                    {
                        // Tilted plane h(x,y) = 0.2 + 0.05*(x - 32) - 0.03*(y - 32) in uFlSim
                        var simData = new Half[64 * 64 * 4];
                        for (int y = 0; y < 64; y++)
                        {
                            float wy = (y + 0.5f) * (span / 64f);
                            for (int x = 0; x < 64; x++)
                            {
                                float wx = (x + 0.5f) * (span / 64f);
                                float h = 0.2f + 0.05f * (wx - 32f) - 0.03f * (wy - 32f);
                                int b = (y * 64 + x) * 4;
                                simData[b] = (Half)h;
                            }
                        }
                        vk.Upload(simImg, 0, 0, MemoryMarshal.AsBytes(simData.AsSpan()));
                        UploadOceanTexel(new Vector4(0f, 0f, 0.5f, 0f), Vector4.Zero, Vector4.Zero);

                        var reqs = new Vector4[FluidWater.MaxBuoyancyObjects];
                        reqs[0] = new Vector4(32f, 32f, 1.0f, 2f); // flMode=1 (calm: FFT suppressed, reads sim only)
                        reqs[1] = new Vector4(32f, 32f, 1.0f, 4f); // flMode=3 (ocean: reads sim + FFT c0.z=0.5)
                        FluidBlock bobBlk = MakeBlock(span, 1f / 60f, Vector2.Zero, FluidWater.FlagFftReady, Vector4.Zero);
                        var bobUboArr = new byte[uboBytes];
                        MemoryMarshal.Write(bobUboArr, in bobBlk);

                        var bcl = new CommandList("gold flbob", 1 << 14, log);
                        bcl.UpdateBuffer(fluidUbo, 0, bobUboArr);
                        bcl.UpdateBuffer(bobIn, 0, MemoryMarshal.AsBytes(reqs.AsSpan()));
                        Span<BufferBinding> ubos = stackalloc BufferBinding[1];
                        Span<BufferBinding> ssbos = stackalloc BufferBinding[2];
                        Span<ImageBinding> sampled = stackalloc ImageBinding[4];
                        int nu = 0, ns = 0, nt = 0;
                        foreach (VkOpaque o in bobT.Opaques)
                        {
                            if (o.Set != 0) continue;
                            if (o.Kind == VkBindKind.UniformBlock && o.Binding == UboSlots.Fluid)
                                ubos[nu++] = new BufferBinding(o.Binding, fluidUbo, 0, uboBytes);
                            else if (o.Kind == VkBindKind.StorageBlock)
                                ssbos[ns++] = o.Binding == SsboSlots.FluidBobIn
                                    ? new BufferBinding(o.Binding, bobIn)
                                    : new BufferBinding(o.Binding, bobOut);
                            else if (o.Kind == VkBindKind.Sampled)
                            {
                                ImageId img = o.Name == "uFlOceanC0" ? oceanC0Img
                                            : o.Name == "uFlOceanC1" ? oceanC1Img
                                            : o.Name == "uFlSim" ? simImg
                                            : obsImg;
                                sampled[nt++] = new ImageBinding(o.Binding, img, linearClamp);
                            }
                        }
                        bcl.SetPipeline(bobPipe);
                        bcl.BindSet(0, new BindSet(ubos[..nu], ssbos[..ns], sampled[..nt], default));
                        bcl.Dispatch(2);
                        bcl.CopyBuffer(new CopyBufferCmd(bobOut, 0, bobRead, 0, 32));
                        if (vk.Submit(bcl))
                        {
                            Span<Vector4> res = stackalloc Vector4[2];
                            if (vk.ReadBack(bobRead, MemoryMarshal.AsBytes(res)))
                            {
                                Vector4 calm = res[0], ocean = res[1];
                                check.Expect(MathF.Abs(calm.X - 0.2f) < 0.03f
                                          && MathF.Abs(calm.Y - 0.05f) < 0.02f
                                          && MathF.Abs(calm.Z + 0.03f) < 0.02f
                                          && MathF.Abs(ocean.X - 0.7f) < 0.04f,
                                    $"FluidBob probe: calm=({calm.X:F3},{calm.Y:F3},{calm.Z:F3}), ocean={ocean.X:F3}");
                            }
                        }

                        // Dry-hull obstacle wet-collar probe (FlagFftReady | FlagObsReady):
                        // - Open harbor [16..48]^2 (B=0.90) with a 6x6m dry static ship hull [29..35]^2
                        // - Enclosed calm fountain [6..14]^2 (B=0.0) with a 2x2m dry static prop [9..11]^2
                        // - Dry land around (56, 56), >8m from any wet texel
                        for (int y = 0; y < NsGoldObsN; y++)
                        {
                            float wy = (y + 0.5f) * (span / NsGoldObsN);
                            for (int x = 0; x < NsGoldObsN; x++)
                            {
                                float wx = (x + 0.5f) * (span / NsGoldObsN);
                                int b = (y * NsGoldObsN + x) * 4;
                                bool inHarbor = wx >= 16f && wx <= 48f && wy >= 16f && wy <= 48f;
                                bool inShipHull = wx >= 29f && wx <= 35f && wy >= 29f && wy <= 35f;
                                bool inFountain = wx >= 6f && wx <= 14f && wy >= 6f && wy <= 14f;
                                bool inFountainProp = wx >= 9f && wx <= 11f && wy >= 9f && wy <= 11f;
                                if (inHarbor && !inShipHull)
                                {
                                    obsData[b] = (Half)0f; obsData[b + 1] = (Half)0f; obsData[b + 2] = (Half)0.90f; obsData[b + 3] = (Half)0f;
                                }
                                else if (inFountain && !inFountainProp)
                                {
                                    obsData[b] = (Half)0f; obsData[b + 1] = (Half)0f; obsData[b + 2] = (Half)0f; obsData[b + 3] = (Half)0f;
                                }
                                else
                                {
                                    obsData[b] = (Half)1f; obsData[b + 1] = (Half)0f; obsData[b + 2] = (Half)0f; obsData[b + 3] = (Half)(-1f);
                                }
                            }
                        }
                        vk.Upload(obsImg, 0, 0, MemoryMarshal.AsBytes(obsData.AsSpan()));

                        // Zero sim height inside the dry ship interior [30..34]^2 (matching cx_flrip_cs).
                        for (int y = 0; y < 64; y++)
                        {
                            float wy = (y + 0.5f) * (span / 64f);
                            for (int x = 0; x < 64; x++)
                            {
                                float wx = (x + 0.5f) * (span / 64f);
                                bool dryInterior = wx >= 30f && wx <= 34f && wy >= 30f && wy <= 34f;
                                float h = dryInterior ? 0f : (0.2f + 0.05f * (wx - 32f) - 0.03f * (wy - 32f));
                                int b = (y * 64 + x) * 4;
                                simData[b] = (Half)h;
                            }
                        }
                        vk.Upload(simImg, 0, 0, MemoryMarshal.AsBytes(simData.AsSpan()));

                        Array.Clear(reqs, 0, reqs.Length);
                        reqs[0] = new Vector4(32f, 32f, 3.0f, 1f); // auto static ship in open harbor dry hull
                        reqs[1] = new Vector4(10f, 10f, 1.0f, 1f); // auto dry prop in enclosed calm fountain
                        reqs[2] = new Vector4(56f, 56f, 1.5f, 1f); // auto dry prop deep on dry land
                        reqs[3] = new Vector4(32f, 32f, 3.0f, 2f); // calm static ship in open harbor dry hull
                        FluidBlock bobObsBlk = MakeBlock(span, 1f / 60f, Vector2.Zero,
                                                         FluidWater.FlagFftReady | FluidWater.FlagObsReady, Vector4.Zero);
                        MemoryMarshal.Write(bobUboArr, in bobObsBlk);

                        var bcl2 = new CommandList("gold flbob obs", 1 << 14, log);
                        bcl2.UpdateBuffer(fluidUbo, 0, bobUboArr);
                        bcl2.UpdateBuffer(bobIn, 0, MemoryMarshal.AsBytes(reqs.AsSpan()));
                        bcl2.SetPipeline(bobPipe);
                        bcl2.BindSet(0, new BindSet(ubos[..nu], ssbos[..ns], sampled[..nt], default));
                        bcl2.Dispatch(2);
                        bcl2.CopyBuffer(new CopyBufferCmd(bobOut, 0, bobRead, 0, 64));
                        if (vk.Submit(bcl2))
                        {
                            Span<Vector4> resObs = stackalloc Vector4[4];
                            if (vk.ReadBack(bobRead, MemoryMarshal.AsBytes(resObs)))
                            {
                                Vector4 shipAuto = resObs[0], fntAuto = resObs[1], landAuto = resObs[2], shipCalm = resObs[3];
                                check.Expect(shipAuto.W > 0.75f && shipAuto.X > 0.55f
                                          && shipAuto.Y > 0.015f && shipAuto.Z < -0.005f,
                                    $"FluidBob dry ship auto recovers harbor openness & collar ripples: ({shipAuto.X:F3},{shipAuto.Y:F3},{shipAuto.Z:F3},open={shipAuto.W:F3})");
                                check.Expect(fntAuto.W < 0.05f,
                                    $"FluidBob dry prop in enclosed calm fountain stays suppressed (open={fntAuto.W:F3}, dispZ={fntAuto.X:F3})");
                                check.Expect(landAuto.W < 0.01f && MathF.Abs(landAuto.X) < 0.01f,
                                    $"FluidBob dry prop deep on land returns zero (open={landAuto.W:F3}, dispZ={landAuto.X:F3})");
                                check.Expect(shipCalm.W < 0.01f && shipCalm.X > 0.10f && shipCalm.X < 0.35f,
                                    $"FluidBob dry ship calm suppresses FFT while reading collar ripples (open={shipCalm.W:F3}, dispZ={shipCalm.X:F3})");
                            }
                        }
                    }
                }
                finally
                {
                    vk.Destroy(bobPipe); vk.Destroy(simImg);
                    vk.Destroy(bobIn); vk.Destroy(bobOut); vk.Destroy(bobRead);
                }
            }

            // ---- Case 7: cx_flrip_cs wading wake in a calm pond, across speeds ----
            for (int i = 0; i < NsGoldObsN * NsGoldObsN; i++)
            {
                int b = i * 4;
                obsData[b] = (Half)0f; obsData[b + 1] = (Half)0f; obsData[b + 2] = (Half)1f; obsData[b + 3] = (Half)0f;
            }
            vk.Upload(obsImg, 0, 0, MemoryMarshal.AsBytes(obsData.AsSpan()));
            UploadOceanTexel(Vector4.Zero, Vector4.Zero, Vector4.Zero);
            FluidWadeCase(vk, check, log, fluidUbo, impUbo, readBuf, obsImg, flowImg, oceanC0Img, velA, linearClamp,
                          MakeBlock(span, 1f / 60f, Vector2.Zero, FluidWater.FlagObsReady, Vector4.Zero));
        }
        finally
        {
            vk.Destroy(advPipe); vk.Destroy(divPipe); vk.Destroy(sorPipe); vk.Destroy(prjPipe);
            vk.Destroy(velA); vk.Destroy(velB); vk.Destroy(divImg); vk.Destroy(presA); vk.Destroy(presB);
            vk.Destroy(obsImg); vk.Destroy(flowImg);
            vk.Destroy(oceanC0Img); vk.Destroy(oceanC0NImg); vk.Destroy(oceanC1Img);
            vk.Destroy(fluidUbo); vk.Destroy(impUbo); vk.Destroy(readBuf);
            vk.Destroy(linearClamp); vk.Destroy(rawSmp);
        }
    }
}
