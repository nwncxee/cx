using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;
using Vortice.ShaderCompiler;

namespace CX.Alloy;

/// <summary>
/// GPU golden for <see cref="ContentVariant.CasterLayer"/> shadow casting on blended skinned meshes whose alpha lives
/// in a non-diffuse texture (<c>texUnit2.b</c>) while <c>texUnit0</c> is an opaque <see cref="Format.Rg8"/> PLT and
/// the material also carries an environment map. Verifies both post-lighting and pre-lighting alpha writers, bone
/// skinning, ordered Bayer dithering (<c>uCastDither = 1</c>), and binary cutout fallback (<c>uCastDither = 0</c>).
/// </summary>
internal static partial class GpuGolden
{
    [StructLayout(LayoutKind.Sequential)]
    private struct ContentCasterVert
    {
        public Vector3 Pos, Nrm;
        public Vector2 Uv, Chart;
        public uint BoneIdx;
        public Vector4 BoneW;
        public uint Tan, Paint;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct ContentCasterView
    {
        public Matrix4x4 Vp;
        public Vector4 A, B, C, D;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct ContentCasterPush
    {
        public int DrawBase;
        public float AlphaCut;
        public int SsaoOn;
        public float AoDirect;
        public int Decal;
        public int Solid;
        public int OitGob;
        public float Pull;
    }

    private static void ContentCasterSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        RunContentCasterCase(vk, check, log, "cx_fixcasttex2b", "post-lighting texUnit2.b");
        RunContentCasterCase(vk, check, log, "cx_fixcastpre", "pre-lighting texUnit2.b");
    }

    private static BufferId CasterBuffer(VkBackend vk, ReadOnlySpan<byte> bytes, BufferUse use, string label)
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

    private static ImageId CasterStandIn(VkBackend vk, ImageKind kind, Format fmt, int layers, string label)
    {
        bool depth = fmt == Format.D32F;
        ImageUse use = ImageUse.Sampled | (depth ? ImageUse.DepthTarget : ImageUse.CopyDst);
        ImageId img = vk.CreateImage(new ImageDesc(kind, fmt, 1, 1, 1, 1, layers, 1, use, label));
        if (img.IsNull) return img;
        if (depth)
        {
            var cl = new CommandList(label, 1 << 12);
            for (int l = 0; l < layers; l++)
            {
                cl.BeginRenderPass(new RenderPassDesc(default, CasterPass.VkDepthClearForCheck(img, l)));
                cl.EndRenderPass();
            }
            cl.ReadImages([img]);
            if (vk.Submit(cl)) return img;
        }
        else
        {
            Span<byte> zero = stackalloc byte[16];
            int bpp = fmt == Format.Rgba32Ui ? 16 : 4;
            bool ok = true;
            for (int l = 0; l < layers && ok; l++) ok = vk.Upload(img, 0, l, zero[..bpp]);
            if (ok) return img;
        }
        vk.Destroy(img);
        return default;
    }

    private static void RunContentCasterCase(VkBackend vk, Checker check, ExtenderLog log, string fsName, string label)
    {
        (string litVs, string litFs) = VkPrograms.LitPair(log);
        ContentStage.Result translated = ContentStage.Translate(fsName, true, ContentStage.FixtureText,
            AlloyRenderer.ContentEnvFs, AlloyRenderer.VanillaEnvDefs, "", 8193, 37);
        check.Expect(translated.Refused == null, $"content caster ({label}): ContentStage translated ({translated.Refused})");
        if (translated.Refused != null) return;
        string open = ShaderSource.LibMark + ContentPrograms.FsLib + "\n";
        string close = ShaderSource.EndMark + ContentPrograms.FsLib + "\n";
        int a = litFs.IndexOf(open, StringComparison.Ordinal);
        int b = a < 0 ? -1 : litFs.IndexOf(close, a, StringComparison.Ordinal);
        check.Expect(b > a, $"content caster ({label}): lit stage carries content fragment region");
        if (b <= a) return;
        string fsHost = string.Concat(litFs.AsSpan(0, a), translated.Host, litFs.AsSpan(b + close.Length));

        string? castVs = null, castFs = null;
        foreach (var (_, tv, tf, slot) in ContentPrograms.Twins(litVs, fsHost, forwardOnly: false, ownDepth: true))
            if (slot == 4) { castVs = tv; castFs = tf; break; }
        check.Expect(castVs != null && castFs != null, $"content caster ({label}): Twins produced layered caster pair");
        if (castVs == null || castFs == null) return;

        VkProgramText text = VkPrograms.ContentTranslate(castVs, castFs, ContentVariant.CasterLayer, -1, -1, $"golden caster {fsName}", log);
        check.Expect(text.Error == null, $"content caster ({label}): translation succeeded ({text.Error})");
        if (text.Error != null) return;

        byte[]? vsSpv = VulkanToolchain.Compile(VkBackend.Translate(text.Vs), $"golden {fsName} vs", ShaderKind.VertexShader, out string ve);
        byte[]? fsSpv = VulkanToolchain.Compile(VkBackend.Translate(text.Fs), $"golden {fsName} fs", ShaderKind.FragmentShader, out string fe);
        check.Expect(vsSpv != null && fsSpv != null, $"content caster ({label}): SPIR-V compiled ({(vsSpv == null ? ve : fe)})");
        if (vsSpv == null || fsSpv == null) return;

        int looseBytes = 16;
        int ditherOff = -1;
        if (LooseBlock.Layout(text, vsSpv, fsSpv) is { } looseLayout)
        {
            looseBytes = Math.Max(looseLayout.Bytes, 16);
            foreach (LooseBlock.Member m in looseLayout.Members)
                if (m.Name == "uCastDither") { ditherOff = m.Offset; break; }
        }
        check.Expect(ditherOff >= 0, $"content caster ({label}): reflected loose block carries uCastDither");

        const int Side = 32;
        ShaderId vs = vk.CreateShader(ShaderStage.Vertex, vsSpv!, $"golden {fsName} vs");
        ShaderId fs = vk.CreateShader(ShaderStage.Fragment, fsSpv!, $"golden {fsName} fs");
        VertexLayoutId layout = vk.CreateVertexLayout(MeshArena.VkLayout(MeshArena.Fmt.Skinned));
        PipelineId pipe = !vs.IsNull && !fs.IsNull && !layout.IsNull
            ? CasterPass.VkCreateContentCasterPipeForCheck(vk, vs, fs, layout, $"golden {fsName}")
            : default;

        // Mesh sits at x in [-2, 0]; bone 0 translates +1 along X so only a properly skinned draw lands on [-1, 1].
        ContentCasterVert V(float x, float y, float u, float v) => new()
        {
            Pos = new Vector3(x, y, 0.25f), Nrm = Vector3.UnitZ, Uv = new Vector2(u, v),
            BoneIdx = 0u, BoneW = new Vector4(1f, 0f, 0f, 0f), Paint = 0xffffffffu,
        };
        ContentCasterVert[] verts =
        [
            V(-2f, -1f, 0f, 0f), V(0f, -1f, 1f, 0f), V(0f, 1f, 1f, 1f),
            V(-2f, -1f, 0f, 0f), V(0f, 1f, 1f, 1f), V(-2f, 1f, 0f, 1f),
        ];
        BufferId vbo = CasterBuffer(vk, MemoryMarshal.AsBytes(verts.AsSpan()), BufferUse.Vertex, $"golden {fsName} vbo");
        Matrix4x4 bone0 = Matrix4x4.CreateTranslation(1f, 0f, 0f);
        BufferId bones = CasterBuffer(vk, MemoryMarshal.AsBytes(new ReadOnlySpan<Matrix4x4>(in bone0)), BufferUse.Storage, $"golden {fsName} bones");
        // Set CX_SLOT_ENV (64) and CX_SLOT_SPEC (2) on the record so env-mapped hair still reads texUnit2.b.
        var rec = new DrawRecordBlock
        {
            Model = Matrix4x4.Identity,
            Cos = 1f, Sin = 0f, Alpha = 1f,
            DifR = 1f, DifG = 1f, DifB = 1f,
            Slots = 64 | 2,
            FeatX = (float)ShaderFeature.Content0,
            FeatY = 0f,
        };
        BufferId draws = CasterBuffer(vk, MemoryMarshal.AsBytes(new ReadOnlySpan<DrawRecordBlock>(in rec)), BufferUse.Storage, $"golden {fsName} draw");
        var view = new ContentCasterView { Vp = Matrix4x4.Identity, C = new Vector4(0f, 0f, 0f, 0f) };
        BufferId views = CasterBuffer(vk, MemoryMarshal.AsBytes(new ReadOnlySpan<ContentCasterView>(in view)), BufferUse.Storage, $"golden {fsName} views");

        // texUnit0 = opaque RG8 (exact PLT format where .a always samples as 1.0); texUnit2 = 4-strip RGBA8 with
        // blue channel 0, 38 (~0.15), 128 (~0.50), 255 (1.0) across x in [0..31].
        SamplerId nearest = vk.CreateSampler(new SamplerDesc(Filter.Nearest, Filter.Nearest, MipMode.None, Wrap.Clamp));
        SamplerId linear = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Clamp));
        SamplerId shadowSamp = CasterPass.VkShadowSamplerForCheck(vk);
        ImageId tex0 = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg8, 4, 4, 1, 1, 1, 1, ImageUse.Sampled | ImageUse.CopyDst, $"golden {fsName} rg8"));
        ImageId tex2 = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, Side, Side, 1, 1, 1, 1, ImageUse.Sampled | ImageUse.CopyDst, $"golden {fsName} tex2"));
        var rg8Bytes = new byte[4 * 4 * 2];
        Array.Fill(rg8Bytes, (byte)255);
        var tex2Rgba = new uint[Side * Side];
        ReadOnlySpan<uint> stripPx = [0xff00ffffu, 0xff26ffffu, 0xff80ffffu, 0xffffffffu];
        for (int y = 0; y < Side; y++)
        {
            Span<uint> row = tex2Rgba.AsSpan(y * Side, Side);
            for (int x = 0; x < Side; x++) row[x] = stripPx[x / 8];
        }
        bool uploaded = !tex0.IsNull && !tex2.IsNull
                        && vk.Upload(tex0, 0, 0, rg8Bytes)
                        && vk.Upload(tex2, 0, 0, MemoryMarshal.AsBytes(tex2Rgba.AsSpan()));

        BindlessHandle h0 = uploaded && !nearest.IsNull ? vk.Bindless(tex0, nearest) : default;
        BindlessHandle h2 = uploaded && !nearest.IsNull ? vk.Bindless(tex2, nearest) : default;
        uint[] texH = new uint[8];
        texH[0] = (uint)h0.Value;
        texH[2] = (uint)h2.Value;
        BufferId texHBuf = CasterBuffer(vk, MemoryMarshal.AsBytes(texH.AsSpan()), BufferUse.Storage, $"golden {fsName} texH");

        BufferId looseBuf = vk.CreateBuffer(new BufferDesc(looseBytes, BufferUse.Uniform | BufferUse.CopyDst, MemoryKind.Device, $"golden {fsName} loose"));
        BufferId zeroUbo = CasterBuffer(vk, new byte[256], BufferUse.Uniform, $"golden {fsName} zubo");
        BufferId zeroSsbo = CasterBuffer(vk, new byte[256], BufferUse.Storage, $"golden {fsName} zssbo");
        ImageId depth = vk.CreateImage(new ImageDesc(ImageKind.Tex2DArray, Format.D32F, Side, Side, 1, 1, 1, 1,
            ImageUse.DepthTarget | ImageUse.CopySrc, $"golden {fsName} depth"));
        BufferId readBuf = vk.CreateBuffer(new BufferDesc(Side * Side * sizeof(float), BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, $"golden {fsName} read"));

        ImageId st2D = CasterStandIn(vk, ImageKind.Tex2D, Format.Rgba8, 1, $"golden {fsName} s2d");
        ImageId stImg = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, 1, 1, 1, 1, 1, 1,
            ImageUse.Storage | ImageUse.Sampled | ImageUse.CopyDst, $"golden {fsName} simg"));
        ImageId stU2D = CasterStandIn(vk, ImageKind.Tex2D, Format.Rgba32Ui, 1, $"golden {fsName} su2d");
        ImageId st2DA = CasterStandIn(vk, ImageKind.Tex2DArray, Format.Rgba8, 1, $"golden {fsName} s2da");
        ImageId st3D = CasterStandIn(vk, ImageKind.Tex3D, Format.Rgba8, 1, $"golden {fsName} s3d");
        ImageId stCube = CasterStandIn(vk, ImageKind.Cube, Format.Rgba8, 6, $"golden {fsName} scube");
        ImageId stD2DA = CasterStandIn(vk, ImageKind.Tex2DArray, Format.D32F, 1, $"golden {fsName} sd2da");
        ImageId stDCA = CasterStandIn(vk, ImageKind.CubeArray, Format.D32F, 6, $"golden {fsName} sdca");

        try
        {
            bool ready = !pipe.IsNull && !vbo.IsNull && !bones.IsNull && !draws.IsNull && !views.IsNull
                         && !texHBuf.IsNull && !looseBuf.IsNull && !zeroUbo.IsNull && !zeroSsbo.IsNull
                         && !depth.IsNull && !readBuf.IsNull && h0.Value != 0 && h2.Value != 0;
            check.Expect(ready, $"content caster ({label}): Vulkan test resources built");
            if (!ready) return;

            float[]? RunPass(int dither)
            {
                var loose = new byte[looseBytes];
                if (ditherOff >= 0 && ditherOff + sizeof(int) <= loose.Length)
                    MemoryMarshal.Write(loose.AsSpan(ditherOff), dither);

                Span<BufferBinding> ubos = stackalloc BufferBinding[(int)UboSlots.Budget];
                Span<BufferBinding> ssbos = stackalloc BufferBinding[(int)SsboSlots.Budget];
                Span<ImageBinding> samp = stackalloc ImageBinding[(int)VkBackend.SampledSlots];
                Span<ImageBinding> imgs = stackalloc ImageBinding[(int)VkBackend.ImageSlots];
                int nu = 0, ns = 0, nt = 0, ni = 0;
                ulong seenSamp = 0;
                foreach (VkOpaque o in text.Opaques)
                {
                    if (o.Set != 0) continue;
                    switch (o.Kind)
                    {
                        case VkBindKind.UniformBlock when nu < ubos.Length:
                            ubos[nu++] = new BufferBinding(o.Binding, o.Binding == UboSlots.Loose ? looseBuf : zeroUbo);
                            break;
                        case VkBindKind.StorageBlock when ns < ssbos.Length:
                            BufferId b = o.Binding switch
                            {
                                SsboSlots.Draw => draws,
                                SsboSlots.Bones => bones,
                                SsboSlots.TexH => texHBuf,
                                SsboSlots.ViewTbl => views,
                                _ => zeroSsbo,
                            };
                            ssbos[ns++] = new BufferBinding(o.Binding, b);
                            break;
                        case VkBindKind.StorageImage when ni < imgs.Length:
                            imgs[ni++] = new ImageBinding(o.Binding, stImg, default, 0);
                            break;
                        case VkBindKind.Sampled when nt < samp.Length:
                            if (o.Binding < 64 && (seenSamp & (1ul << (int)o.Binding)) != 0) continue;
                            if (o.Binding < 64) seenSamp |= 1ul << (int)o.Binding;
                            samp[nt++] = o.Type switch
                            {
                                "usampler2D" => new ImageBinding(o.Binding, stU2D),
                                "sampler2DArray" => new ImageBinding(o.Binding, st2DA, linear),
                                "sampler2DArrayShadow" => new ImageBinding(o.Binding, stD2DA, shadowSamp),
                                "samplerCube" => new ImageBinding(o.Binding, stCube, linear),
                                "samplerCubeArray" => new ImageBinding(o.Binding, stDCA, linear),
                                "samplerCubeArrayShadow" => new ImageBinding(o.Binding, stDCA, shadowSamp),
                                "sampler3D" => new ImageBinding(o.Binding, st3D, linear),
                                _ => new ImageBinding(o.Binding, st2D, linear),
                            };
                            break;
                    }
                }

                var cl = new CommandList($"golden {fsName} d{dither}", 1 << 16, log);
                cl.UpdateBuffer(looseBuf, 0, loose);
                cl.BeginRenderPass(new RenderPassDesc(default, CasterPass.VkDepthClearForCheck(depth, 0)));
                cl.SetViewport(0, 0, Side, Side);
                cl.SetScissor(0, 0, Side, Side);
                cl.SetPipeline(pipe);
                cl.BindVertexBuffer(vbo);
                cl.BindSet(0, new BindSet(ubos[..nu], ssbos[..ns], samp[..nt], imgs[..ni]));
                var push = new ContentCasterPush { AlphaCut = 0.2f };
                cl.PushConstants(0, MemoryMarshal.AsBytes(new ReadOnlySpan<ContentCasterPush>(in push)));
                cl.Draw(verts.Length);
                cl.EndRenderPass();
                cl.CopyImageToBuffer(new CopyToBufferCmd(depth, new ImageRegion(0, 0, 0, 0), Side, Side, readBuf, 0));
                var got = new float[Side * Side];
                return vk.Submit(cl) && vk.ReadBack(readBuf, MemoryMarshal.AsBytes(got.AsSpan())) ? got : null;
            }

            static int[] StripHits(float[] depths)
            {
                var hits = new int[4];
                for (int y = 0; y < Side; y++)
                {
                    ReadOnlySpan<float> row = depths.AsSpan(y * Side, Side);
                    for (int x = 0; x < Side; x++)
                        if (row[x] < 0.99f) hits[x / 8]++;
                }
                return hits;
            }

            int[] hd = [], hb = [];
            float[]? dithered = RunPass(dither: 1);
            check.Expect(dithered != null, $"content caster ({label}): dithered depth pass read back ({vk.LastFault})");
            if (dithered != null)
            {
                hd = StripHits(dithered);
                check.Expect(hd[0] == 0 && hd[1] > 0 && hd[1] < 96 && hd[2] >= 96 && hd[2] <= 160 && hd[3] == 256,
                             $"content caster ({label}, dither=1): strip hits ({hd[0]}, {hd[1]}, {hd[2]}, {hd[3]}) != (0, 1..95, 96..160, 256)");
            }

            float[]? binary = RunPass(dither: 0);
            check.Expect(binary != null, $"content caster ({label}): binary cutout depth pass read back ({vk.LastFault})");
            if (binary != null)
            {
                hb = StripHits(binary);
                check.Expect(hb[0] == 0 && hb[1] == 0 && hb[2] == 256 && hb[3] == 256,
                             $"content caster ({label}, dither=0): strip hits ({hb[0]}, {hb[1]}, {hb[2]}, {hb[3]}) != (0, 0, 256, 256)");
            }
            if (hd.Length == 4 && hb.Length == 4)
                log.Info($"GpuGolden: content caster ({label}), dither=({hd[0]},{hd[1]},{hd[2]},{hd[3]}) binary=({hb[0]},{hb[1]},{hb[2]},{hb[3]})");
        }
        finally
        {
            if (h0.Value != 0) vk.Unbind(h0);
            if (h2.Value != 0) vk.Unbind(h2);
            vk.Destroy(st2D); vk.Destroy(stImg); vk.Destroy(stU2D); vk.Destroy(st2DA); vk.Destroy(st3D);
            vk.Destroy(stCube); vk.Destroy(stD2DA); vk.Destroy(stDCA);
            vk.Destroy(readBuf); vk.Destroy(depth); vk.Destroy(zeroSsbo); vk.Destroy(zeroUbo); vk.Destroy(looseBuf);
            vk.Destroy(texHBuf); vk.Destroy(tex2); vk.Destroy(tex0);
            vk.Destroy(shadowSamp); vk.Destroy(linear); vk.Destroy(nearest);
            vk.Destroy(views); vk.Destroy(draws); vk.Destroy(bones); vk.Destroy(vbo);
            vk.Destroy(pipe); vk.Destroy(fs); vk.Destroy(vs);
        }
    }
}
