using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;
using Vortice.ShaderCompiler;

namespace CX.Alloy;

/// <summary>
/// Once-per-pixel deferred OIT foliage lighting (CX-786): exercises the shipped <c>LitOitFoliage</c> 4-attachment
/// pipeline (<see cref="OitPass.FoliageAttachments"/>), <c>cx_oitfol_cs</c> (scalar and <c>CX_WALK_WAVE 1</c>),
/// and <c>cx_oitresolve_cs</c> on Vulkan. Oracle: independent analytical sun + point-light + ambient + OIT
/// weighted-mean and display-space compositing equations.
/// </summary>
internal static partial class GpuGolden
{
    private static void OitFoliageSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        AlloyRenderer.OitFoliageGpuSelfCheck(vk, check, log);
    }
}

public sealed unsafe partial class AlloyRenderer
{
    private readonly struct OitFolCase(
        Vector4 bg, Vector4 preAccum, float reveal, Vector4 folAlbedo, Vector4 folNormal,
        bool displayBlend, bool wave)
    {
        public readonly Vector4 Bg = bg, PreAccum = preAccum, FolAlbedo = folAlbedo, FolNormal = folNormal;
        public readonly float Reveal = reveal;
        public readonly bool DisplayBlend = displayBlend, Wave = wave;
    }

    internal static void OitFoliageGpuSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        // 1. Verify shipped LitOitFoliage compiles and links a 4-attachment VkTargets.OitFoliage pipeline.
        VkProgramText folProgTxt = VkPrograms.Text(VkPrograms.Id.LitOitFoliage, log, embeddedOnly: true);
        check.Expect(folProgTxt.Error == null && folProgTxt.Fs.Contains("oFolAlbedo", StringComparison.Ordinal),
                     $"LitOitFoliage translated cleanly ({folProgTxt.Error ?? "ok"})");
        if (folProgTxt.Error != null) return;

        byte[]? folVsSpv = VulkanToolchain.Compile(VkBackend.Translate(folProgTxt.Vs), "golden fol vs", ShaderKind.VertexShader, out string fve);
        byte[]? folFsSpv = VulkanToolchain.Compile(VkBackend.Translate(folProgTxt.Fs), "golden fol fs", ShaderKind.FragmentShader, out string ffe);
        ShaderId folVs = folVsSpv == null ? default : vk.CreateShader(ShaderStage.Vertex, folVsSpv, "golden fol vs");
        ShaderId folFs = folFsSpv == null ? default : vk.CreateShader(ShaderStage.Fragment, folFsSpv, "golden fol fs");
        PipelineId folGfxPipe = default;
        if (!folVs.IsNull && !folFs.IsNull)
        {
            var pd = new PipelineDesc
            {
                Vs = folVs, Fs = folFs, Topo = Topology.Triangles,
                Raster = new RasterState(CullMode.None),
                Depth = new DepthState(true, false, WorldDepth.NearerOrEqual),
                Label = "golden oit foliage accum",
            };
            pd.Targets.Depth = Format.D32F;
            pd.Targets.Samples = 1;
            OitPass.FoliageAttachments(ref pd, isFoliageWriter: true);
            folGfxPipe = vk.CreatePipeline(in pd);
        }
        check.Expect(!folGfxPipe.IsNull, $"LitOitFoliage 4-attachment pipeline built ({(folVsSpv == null ? fve : folFsSpv == null ? ffe : vk.LastFault)})");
        vk.Destroy(folGfxPipe);
        vk.Destroy(folFs);
        vk.Destroy(folVs);

        // 2. Build shipped cx_oitfol_cs (scalar + optional wave lockstep) and cx_oitresolve_cs.
        VkDefStage? folScalar = VkDefBuild(vk, ShdOitFolCs, null, "golden oitfol scalar", log, null, out _);
        VkDefStage? folWave = vk.WaveOps ? VkDefBuild(vk, ShdOitFolCs, VkDefWave, "golden oitfol wave", log, null, out _) : null;
        int resGroup = VkHdrSpaceGroupFor(vk.Caps.MaxComputeInvocations);
        string resSrc = ShaderStages.WithDefine(ShaderResource.Tokens(ShaderSource.Get("cx_oitresolve_cs.glsl")),
                                                $"CX_OITRESOLVE_GROUP {resGroup}");
        PipelineId resCs = vk.CreateCompute(resSrc, "golden oitfol resolve cs");
        if (folScalar == null || resCs.IsNull || (vk.WaveOps && folWave == null))
        {
            check.Expect(false, $"OIT foliage compute stages refused to build ({vk.LastFault})");
            VkDefStageFree(vk, ref folScalar);
            VkDefStageFree(vk, ref folWave);
            vk.Destroy(resCs);
            return;
        }

        const int side = 15;
        const float near = 0.5f, far = 100f;
        const float depthScale = 1f / 16f;
        const float folRough = 0.55f, folSpec = 0.04f, folMidGrey = 0.2176f;

        // Camera at (0, 0, 10) looking straight down -Z toward origin, +Y up:
        // pixel center reconstructs worldPos = (0, 0, 10 - viewDepth) with V = (0, 0, 1).
        var eye = new Vector3(0f, 0f, 10f);
        Matrix4x4 view = Matrix4x4.CreateLookAt(eye, new Vector3(0f, 0f, 0f), new Vector3(0f, 1f, 0f));
        Matrix4x4 glProj = Matrix4x4.CreatePerspectiveFieldOfView(MathF.PI * 0.5f, 1f, near, far);
        Matrix4x4 proj = WorldDepth.Fold(glProj);
        Matrix4x4 vp = view * proj;
        Matrix4x4.Invert(vp, out Matrix4x4 invVp);

        // One static point light at (0, 0, 5), radius 10, linear colour (0.5, 0.25, 0.0) -> encoded to sRGB for uLights.
        var lightPos = new Vector3(0f, 0f, 5f);
        const float lightR = 10f;
        var lightLin = new Vector3(0.5f, 0.25f, 0.0f);
        float invG = 1f / AlloyLights.SrgbGamma;
        float[] lights =
        [
            lightPos.X, lightPos.Y, lightPos.Z, lightR,
            MathF.Pow(lightLin.X, invG), MathF.Pow(lightLin.Y, invG), MathF.Pow(lightLin.Z, invG), -1f,
        ];
        var sunDif = new Vector3(0.8f, 0.7f, 0.6f);
        var areaAmb = new Vector3(0.2f, 0.25f, 0.3f);

        // Independent analytical oracle matching bare-matte foliage lighting (N = V = sunDir = +Z).
        Vector3 AnalyticalLit(Vector3 albedo, float viewDepth)
        {
            float kd = 1f - folSpec; // cxFresnel = 0 -> mix(spec, spec, sqrt(rough)) = spec
            float worldZ = eye.Z - viewDepth;
            // Point light at (0, 0, 5) above the surface at (0, 0, worldZ): L = +Z, N.L = 1
            float dz = lightPos.Z - worldZ;
            float f2 = (dz * dz) / (lightR * lightR);
            float att = f2 < 1f ? (1f - f2) / (1f + f2) : 0f;
            Vector3 point = lightLin * att;
            Vector3 total = (areaAmb + sunDif + point) * kd;
            float specC = MathF.Min(1f, MathF.Max(albedo.X, MathF.Max(albedo.Y, albedo.Z)) / folMidGrey);
            // N = V = L = +Z -> CxSpecLobe * CxSpecBase = 0.25 * spec / rough^2
            float specGain = 0.25f * folSpec / (folRough * folRough);
            Vector3 specLight = sunDif * (specC * specGain);
            return albedo * total + specLight;
        }

        // Allocate test images and stand-ins.
        ImageId hdr = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, side, side, 1, 1, 1, 1,
                                                   ImageUse.ColorTarget | ImageUse.Storage | ImageUse.CopySrc, "golden fol hdr"));
        ImageId accum = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, side, side, 1, 1, 1, 1,
                                                     ImageUse.ColorTarget | ImageUse.Sampled | ImageUse.Storage, "golden fol accum"));
        ImageId reveal = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R16F, side, side, 1, 1, 1, 1,
                                                      ImageUse.ColorTarget | ImageUse.Sampled, "golden fol reveal"));
        ImageId folAlb = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, side, side, 1, 1, 1, 1,
                                                      ImageUse.ColorTarget | ImageUse.Sampled, "golden fol alb"));
        ImageId folNrm = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, side, side, 1, 1, 1, 1,
                                                      ImageUse.ColorTarget | ImageUse.Sampled, "golden fol nrm"));
        BufferId lightBuf = RigBuffer(vk, MemoryMarshal.AsBytes(lights.AsSpan()), BufferUse.Storage, "golden fol lights");
        BufferId zeroSsbo = RigBuffer(vk, new byte[64], BufferUse.Storage, "golden fol zero ssbo");
        BufferId zeroUbo = vk.CreateBuffer(new BufferDesc(ZeroUboBytes, BufferUse.Uniform, MemoryKind.Device, "golden fol zero ubo"));
        BufferId passBuf = vk.CreateBuffer(new BufferDesc(PassBytes, BufferUse.Uniform, MemoryKind.Upload, "golden fol pass"));
        BufferId defBuf = vk.CreateBuffer(new BufferDesc(Std140.BlockBytes<DeferredBlock>(), BufferUse.Uniform, MemoryKind.Upload, "golden fol def"));
        BufferId readBuf = vk.CreateBuffer(new BufferDesc(side * side * 8, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden fol read"));
        SamplerId raw = vk.CreateSampler(new SamplerDesc(Filter.Nearest, Filter.Nearest, MipMode.None, Wrap.Clamp));
        SamplerId linear = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Clamp));
        SamplerId shadow = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Clamp, GlDepth.NearerOrEqual));
        ImageId t2 = VkStandIn(vk, ImageKind.Tex2D, Format.Rgba8, 1, "golden fol 2d");
        ImageId t3 = VkStandIn(vk, ImageKind.Tex3D, Format.Rgba8, 1, "golden fol 3d");
        ImageId td2a = VkStandIn(vk, ImageKind.Tex2DArray, Format.D32F, 1, "golden fol d2a");
        ImageId tdca = VkStandIn(vk, ImageKind.CubeArray, Format.D32F, 6, "golden fol dca");

        Vector4? RunCase(in OitFolCase c, string label)
        {
            VkDefStage st = c.Wave ? folWave! : folScalar;
            var pb = default(PassBlock);
            pb.Ambient = areaAmb;
            pb.Diffuse = sunDif;
            pb.Dir = new Vector3(0f, 0f, 1f);
            pb.Falloff = new Vector3(1f, 1f, 1f);
            pb.Z = new Vector2(near, far);
            pb.DayDim = 1f;
            pb.Bounds = 1f;
            byte[] passBytes = new byte[PassBytes];
            MemoryMarshal.Write(passBytes, in pb);

            var db = new DeferredBlock
            {
                InvVp = invVp, Proj = proj, View = view, EyePos = eye,
                Rect = new Int4(0, 0, side, side), LightCount = 1, Tiles = 2,
            };
            byte[] defBytes = new byte[Std140.BlockBytes<DeferredBlock>()];
            MemoryMarshal.Write(defBytes, in db);

            Array.Clear(st.Block);
            LooseBlock.Capture(st.Members, st.Block);
            try
            {
                LooseBlock.Set(st.L.Cubes, 0);
                LooseBlock.Set(st.L.Material, 0f, 0f, 0f, 0f);
                LooseBlock.Set(st.L.LightOcc, [0f, GlossyRough]);
                LooseBlock.Set(st.L.LightVolMap, Vector4.Zero);
                LooseBlock.Set(st.L.LightVolLive, 0);
                LooseBlock.Set(st.L.SunMedia, 0f);
                LooseBlock.Set(st.L.DisplayBlend, c.DisplayBlend ? 1 : 0);
            }
            finally { LooseBlock.EndCapture(); }
            BufferId looseBuf = RigBuffer(vk, st.Block, BufferUse.Uniform, "golden fol loose");
            if (looseBuf.IsNull) return null;

            var cl = new CommandList(label, 1 << 16, log);
            cl.UpdateBuffer(passBuf, 0, passBytes);
            cl.UpdateBuffer(defBuf, 0, defBytes);

            // Seed HDR background and OIT targets via LoadOp.Clear (zero custom GLSL).
            ReadOnlySpan<ColorAttachment> seedAt =
            [
                new(hdr, 0, 0, LoadOp.Clear, StoreOp.Store, c.Bg),
                new(accum, 0, 0, LoadOp.Clear, StoreOp.Store, c.PreAccum),
                new(reveal, 0, 0, LoadOp.Clear, StoreOp.Store, new Vector4(c.Reveal, 0f, 0f, 0f)),
                new(folAlb, 0, 0, LoadOp.Clear, StoreOp.Store, c.FolAlbedo),
                new(folNrm, 0, 0, LoadOp.Clear, StoreOp.Store, c.FolNormal),
            ];
            cl.BeginRenderPass(new RenderPassDesc(seedAt));
            cl.EndRenderPass();
            cl.ReadImages([folAlb, folNrm]);

            // Bind and dispatch shipped cx_oitfol_cs.
            Span<BufferBinding> ubos = stackalloc BufferBinding[(int)UboSlots.Budget];
            Span<BufferBinding> ssbos = stackalloc BufferBinding[(int)SsboSlots.Budget];
            Span<ImageBinding> sampled = stackalloc ImageBinding[(int)VkBackend.SampledSlots];
            Span<ImageBinding> images = stackalloc ImageBinding[(int)VkBackend.ImageSlots];
            int nu = 0, ns = 0, nt = 0, ni = 0;
            foreach (VkOpaque o in st.Opaques)
            {
                if (o.Set != 0) continue;
                switch (o.Kind)
                {
                    case VkBindKind.UniformBlock:
                        BufferId ub = o.Binding switch
                        {
                            UboSlots.Loose => looseBuf,
                            UboSlots.Pass => passBuf,
                            UboSlots.Deferred => defBuf,
                            _ => zeroUbo,
                        };
                        ubos[nu++] = new BufferBinding(o.Binding, ub);
                        break;
                    case VkBindKind.StorageBlock:
                        ssbos[ns++] = new BufferBinding(o.Binding, o.Binding == SsboSlots.Lights ? lightBuf : zeroSsbo);
                        break;
                    case VkBindKind.StorageImage:
                        images[ni++] = new ImageBinding(o.Binding, accum);
                        break;
                    case VkBindKind.Sampled:
                        if (o.Name == "uFolAlbedo") sampled[nt++] = new ImageBinding(o.Binding, folAlb, raw);
                        else if (o.Name == "uFolNormal") sampled[nt++] = new ImageBinding(o.Binding, folNrm, raw);
                        else if (o.Type.Contains("CubeArray", StringComparison.Ordinal))
                            sampled[nt++] = new ImageBinding(o.Binding, tdca, o.Type.Contains("Shadow", StringComparison.Ordinal) ? shadow : linear);
                        else if (o.Type.Contains("2DArray", StringComparison.Ordinal))
                            sampled[nt++] = new ImageBinding(o.Binding, td2a, o.Type.Contains("Shadow", StringComparison.Ordinal) ? shadow : linear);
                        else if (o.Type.Contains("3D", StringComparison.Ordinal))
                            sampled[nt++] = new ImageBinding(o.Binding, t3, linear);
                        else
                            sampled[nt++] = new ImageBinding(o.Binding, t2, linear);
                        break;
                }
            }
            cl.SetPipeline(st.Pipe);
            cl.BindSet(0, new BindSet(ubos[..nu], ssbos[..ns], sampled[..nt], images[..ni]));
            cl.Dispatch((side + VkDefGroup - 1) / VkDefGroup, (side + VkDefGroup - 1) / VkDefGroup);

            // Resolve through shipped cx_oitresolve_cs.
            cl.ReadImages([accum, reveal]);
            cl.SetPipeline(resCs);
            cl.BindSet(0, new BindSet(default, default, [new ImageBinding(0, accum, raw), new ImageBinding(1, reveal, raw)],
                                      [new ImageBinding(0, hdr)]));
            var push = new VkOitResolvePush { DisplayBlend = c.DisplayBlend ? 1 : 0 };
            cl.PushConstants(0, MemoryMarshal.AsBytes(new ReadOnlySpan<VkOitResolvePush>(in push)));
            cl.Dispatch((side + resGroup - 1) / resGroup, (side + resGroup - 1) / resGroup);

            cl.CopyImageToBuffer(new CopyToBufferCmd(hdr, new ImageRegion(0, 0, 0, 0), side, side, readBuf, 0));
            var halves = new Half[side * side * 4];
            bool ok = vk.Submit(cl) && vk.ReadBack(readBuf, MemoryMarshal.AsBytes(halves.AsSpan()));
            vk.Destroy(looseBuf);
            if (!ok) return null;
            // Read exact center pixel (7, 7) of the 15x15 target: cxPixel = (7.5, 7.5) -> ndc = (0, 0) -> V = +Z exactly.
            int idx = (7 * side + 7) * 4;
            return new Vector4((float)halves[idx], (float)halves[idx + 1], (float)halves[idx + 2], (float)halves[idx + 3]);
        }

        if (!(hdr.IsNull || accum.IsNull || reveal.IsNull || folAlb.IsNull || folNrm.IsNull || lightBuf.IsNull
              || zeroSsbo.IsNull || zeroUbo.IsNull || passBuf.IsNull || defBuf.IsNull || readBuf.IsNull
              || raw.IsNull || linear.IsNull || shadow.IsNull || t2.IsNull || t3.IsNull || td2a.IsNull || tdca.IsNull))
        {
            static void FolNear(Checker c, string label, float got, float want, double tol)
                => c.Expect(MathF.Abs(got - want) <= tol, $"{label}: got {got:F5}, want {want:F5} (tol {tol:G3})");
            var bg = new Vector4(0.10f, 0.15f, 0.25f, 1f);

            // Case 1: Single foliage layer (albedo=(0.2, 0.5, 0.15), z=8.0 -> worldZ=2.0, 3 m under lamp, alpha=0.5, w=4).
            var alb1 = new Vector3(0.20f, 0.50f, 0.15f);
            const float z1 = 8.0f, w1 = 4.0f, rev1 = 0.5f;
            Vector3 lit1 = AnalyticalLit(alb1, z1);
            Vector3 want1 = lit1 * (1f - rev1) + new Vector3(bg.X, bg.Y, bg.Z) * rev1;
            Vector4? got1 = RunCase(new OitFolCase(bg, Vector4.Zero, rev1,
                                                   new Vector4(alb1 * w1, w1),
                                                   new Vector4(0f, 0f, w1, z1 * depthScale * w1),
                                                   displayBlend: false, wave: false), "golden oitfol single");
            check.Expect(got1.HasValue, "OIT foliage single-layer readback succeeded");
            if (got1 is Vector4 r1)
            {
                FolNear(check, "oitfol single R", r1.X, want1.X, 4e-3);
                FolNear(check, "oitfol single G", r1.Y, want1.Y, 4e-3);
                FolNear(check, "oitfol single B", r1.Z, want1.Z, 4e-3);
            }

            // Case 2: Two overlapping foliage layers accumulated into uFolAlbedo/uFolNormal, lit once at weighted average.
            var alb2 = new Vector3(0.40f, 0.30f, 0.10f);
            const float z2 = 6.0f, w2 = 2.0f, rev2 = 0.25f;
            float wTot = w1 + w2;
            Vector3 albAvg = (alb1 * w1 + alb2 * w2) / wTot;
            float zAvg = (z1 * w1 + z2 * w2) / wTot;
            Vector3 litAvg = AnalyticalLit(albAvg, zAvg);
            Vector3 want2 = litAvg * (1f - rev2) + new Vector3(bg.X, bg.Y, bg.Z) * rev2;
            Vector4? got2 = RunCase(new OitFolCase(bg, Vector4.Zero, rev2,
                                                   new Vector4(alb1 * w1 + alb2 * w2, wTot),
                                                   new Vector4(0f, 0f, wTot, (z1 * w1 + z2 * w2) * depthScale),
                                                   displayBlend: false, wave: false), "golden oitfol multi");
            check.Expect(got2.HasValue, "OIT foliage multi-layer readback succeeded");
            if (got2 is Vector4 r2)
            {
                FolNear(check, "oitfol multi R", r2.X, want2.X, 4e-3);
                FolNear(check, "oitfol multi G", r2.Y, want2.Y, 4e-3);
                FolNear(check, "oitfol multi B", r2.Z, want2.Z, 4e-3);
            }

            // Case 3: Mixed forward + foliage pixel: forward layer already in uAccum must combine with lit foliage.
            var fwdCol = new Vector3(0.9f, 0.1f, 0.2f);
            const float wFwd = 3.0f, rev3 = 0.25f;
            Vector3 mixMean = (fwdCol * wFwd + lit1 * w1) / (wFwd + w1);
            Vector3 want3 = mixMean * (1f - rev3) + new Vector3(bg.X, bg.Y, bg.Z) * rev3;
            Vector4? got3 = RunCase(new OitFolCase(bg, new Vector4(fwdCol * wFwd, wFwd), rev3,
                                                   new Vector4(alb1 * w1, w1),
                                                   new Vector4(0f, 0f, w1, z1 * depthScale * w1),
                                                   displayBlend: false, wave: false), "golden oitfol mixed");
            check.Expect(got3.HasValue, "OIT foliage mixed forward+foliage readback succeeded");
            if (got3 is Vector4 r3)
            {
                FolNear(check, "oitfol mixed R", r3.X, want3.X, 4e-3);
                FolNear(check, "oitfol mixed G", r3.Y, want3.Y, 4e-3);
                FolNear(check, "oitfol mixed B", r3.Z, want3.Z, 4e-3);
            }

            // Case 4: Empty foliage pixel (uFolAlbedo == 0) must leave forward uAccum untouched.
            Vector3 want4 = fwdCol * (1f - rev1) + new Vector3(bg.X, bg.Y, bg.Z) * rev1;
            Vector4? got4 = RunCase(new OitFolCase(bg, new Vector4(fwdCol * wFwd, wFwd), rev1,
                                                   Vector4.Zero, Vector4.Zero,
                                                   displayBlend: false, wave: false), "golden oitfol empty");
            check.Expect(got4.HasValue, "OIT foliage empty-pixel readback succeeded");
            if (got4 is Vector4 r4)
            {
                FolNear(check, "oitfol empty R", r4.X, want4.X, 4e-3);
                FolNear(check, "oitfol empty G", r4.Y, want4.Y, 4e-3);
                FolNear(check, "oitfol empty B", r4.Z, want4.Z, 4e-3);
            }

            // Case 5: Display-space blend (uDisplayBlend = 1) + wave-lockstep parity when vk.WaveOps is supported.
            static float Enc(float x) => MathF.Pow(MathF.Max(x, 0f), 1f / AlloyLights.SrgbGamma);
            static float Dec(float x) => MathF.Pow(MathF.Max(x, 0f), AlloyLights.SrgbGamma);
            var want5 = new Vector3(
                Dec(Enc(lit1.X) * (1f - rev1) + Enc(bg.X) * rev1),
                Dec(Enc(lit1.Y) * (1f - rev1) + Enc(bg.Y) * rev1),
                Dec(Enc(lit1.Z) * (1f - rev1) + Enc(bg.Z) * rev1));
            Vector4? got5 = RunCase(new OitFolCase(bg, Vector4.Zero, rev1,
                                                   new Vector4(alb1 * w1, w1),
                                                   new Vector4(0f, 0f, w1, z1 * depthScale * w1),
                                                   displayBlend: true, wave: false), "golden oitfol display");
            check.Expect(got5.HasValue, "OIT foliage display-blend readback succeeded");
            if (got5 is Vector4 r5)
            {
                FolNear(check, "oitfol display R", r5.X, want5.X, 4e-3);
                FolNear(check, "oitfol display G", r5.Y, want5.Y, 4e-3);
                FolNear(check, "oitfol display B", r5.Z, want5.Z, 4e-3);
            }

            if (vk.WaveOps && folWave != null && got1 is Vector4 s1)
            {
                Vector4? gotW = RunCase(new OitFolCase(bg, Vector4.Zero, rev1,
                                                       new Vector4(alb1 * w1, w1),
                                                       new Vector4(0f, 0f, w1, z1 * depthScale * w1),
                                                       displayBlend: false, wave: true), "golden oitfol wave");
                check.Expect(gotW.HasValue, "OIT foliage wave-lockstep readback succeeded");
                if (gotW is Vector4 rw)
                {
                    FolNear(check, "oitfol wave vs scalar R", rw.X, s1.X, 1e-3);
                    FolNear(check, "oitfol wave vs scalar G", rw.Y, s1.Y, 1e-3);
                    FolNear(check, "oitfol wave vs scalar B", rw.Z, s1.Z, 1e-3);
                }
            }
            if (got1 is Vector4 v1 && got3 is Vector4 v3)
                log.Info(FormattableString.Invariant(
                    $"GpuGolden: OIT foliage single ({v1.X:F3},{v1.Y:F3},{v1.Z:F3}), mixed ({v3.X:F3},{v3.Y:F3},{v3.Z:F3})"));
        }
        else
        {
            check.Expect(false, $"OIT foliage golden resources refused to allocate ({vk.LastFault})");
        }

        vk.Destroy(tdca); vk.Destroy(td2a); vk.Destroy(t3); vk.Destroy(t2);
        vk.Destroy(shadow); vk.Destroy(linear); vk.Destroy(raw);
        vk.Destroy(readBuf); vk.Destroy(defBuf); vk.Destroy(passBuf);
        vk.Destroy(zeroUbo); vk.Destroy(zeroSsbo); vk.Destroy(lightBuf);
        vk.Destroy(folNrm); vk.Destroy(folAlb); vk.Destroy(reveal); vk.Destroy(accum); vk.Destroy(hdr);
        vk.Destroy(resCs);
        VkDefStageFree(vk, ref folWave);
        VkDefStageFree(vk, ref folScalar);
    }
}
