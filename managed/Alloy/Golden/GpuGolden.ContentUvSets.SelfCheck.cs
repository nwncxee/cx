using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// GPU golden verifying that translated content vertex stages read authored UV sets 1..3 (<c>vTcIn1..3</c>) from
/// <see cref="MeshArena.Fmt.StaticUv"/> (distinct from UV0) and read <c>(0, 0)</c> on <see cref="MeshArena.Fmt.Static"/>
/// (matching vanilla GL's disabled-attribute default), including when <c>FeatW</c> also carries the dangly sign.
/// </summary>
internal static partial class GpuGolden
{
    [StructLayout(LayoutKind.Sequential)]
    private struct StaticVert
    {
        public Vector3 Pos, Nrm;
        public Vector2 Uv, Chart;
        public uint Tan, Paint;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct StaticUvVert
    {
        public Vector3 Pos, Nrm;
        public Vector2 Uv, Chart;
        public Vector2 Uv1, Uv2, Uv3;
        public uint Tan, Paint;
    }

    private const string UvSetsProbeVs =
        "#define SHADER_TYPE 1\n"
      + "#include \"inc_standard\"\n"
      + "attribute vec2 vTcIn1;\n"
      + "attribute vec2 vTcIn2;\n"
      + "attribute vec2 vTcIn3;\n"
      + "varying vec3 vUvProbe;\n"
      + "void main()\n"
      + "{\n"
      + "    vUvProbe = vec3(vTcIn1.x, vTcIn2.x, vTcIn3.x);\n"
      + "    ApplyStandardShader();\n"
      + "}\n";

    private const string UvSetsProbeFs =
        "#version 460 core\n"
      + "in vec3 vUvProbe;\n"
      + "layout(location = 0) out vec4 oColor;\n"
      + "void main() { oColor = vec4(vUvProbe, 1.0); }\n";

    private static void ContentUvSetsSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        string litVs = SlotPrograms.Gl(ProgEffect.ContentLit, log).Vs;
        ContentStage.Result vsTr = ContentStage.Translate("cx_golduv_vs", false,
            n => n == "cx_golduv_vs" ? UvSetsProbeVs : null,
            AlloyRenderer.ContentEnvVs, "", AlloyRenderer.OwnedLitVs, 8193, 37);
        check.Expect(vsTr.Refused == null, $"content uv sets: ContentStage translated VS ({vsTr.Refused})");
        if (vsTr.Refused != null) return;

        string open = ShaderSource.LibMark + "cx_host_v\n";
        string close = ShaderSource.EndMark + "cx_host_v\n";
        int a = litVs.IndexOf(open, StringComparison.Ordinal);
        int b = a < 0 ? -1 : litVs.IndexOf(close, a, StringComparison.Ordinal);
        check.Expect(b > a, "content uv sets: lit vertex stage carries content vertex host region");
        if (b <= a) return;

        string vsHost = ShaderStages.AfterVersion(
            string.Concat(litVs.AsSpan(0, a), vsTr.Host, litVs.AsSpan(b + close.Length)),
            "#define CX_BINDLESS 1\n#extension GL_ARB_bindless_texture : require\n");
        VkProgramText text = RustHost.GlslPair(VanillaShader.Finish(ShaderSource.Lib(vsHost, log, "golden content uv sets"), log, "golden content uv sets"), UvSetsProbeFs,
                                                 RustHost.ProgUnits(RustHost.ProgUnitsWorld), glDepth: false, pull: true, exact: true);
        check.Expect(text.Error == null, $"content uv sets: the pair translated ({text.Error})");
        if (text.Error != null) return;

        byte[]? vsSpv = VulkanToolchain.Compile(VkBackend.Translate(text.Vs), "golden uvsets vs", ShaderStage.Vertex, out string ve);
        byte[]? fsSpv = VulkanToolchain.Compile(VkBackend.Translate(text.Fs), "golden uvsets fs", ShaderStage.Fragment, out string fe);
        check.Expect(vsSpv != null && fsSpv != null, $"content uv sets: SPIR-V compiled ({(vsSpv == null ? ve : fe)})");
        if (vsSpv == null || fsSpv == null) return;

        int looseBytes = 64, vpOff = -1, capOff = -1;
        if (ProgramChecks.Layout(text, vsSpv, fsSpv) is { } looseLayout)
        {
            looseBytes = Math.Max(looseLayout.Bytes, 64);
            foreach (LooseBlock.Member m in looseLayout.Members)
            {
                if (m.Name == "uVP") vpOff = m.Offset;
                else if (m.Name == "uCapture") capOff = m.Offset;
            }
        }
        check.Expect(vpOff >= 0, "content uv sets: loose block exposes uVP");

        ShaderId vs = vk.CreateShader(ShaderStage.Vertex, vsSpv!, "golden uvsets vs");
        ShaderId fs = vk.CreateShader(ShaderStage.Fragment, fsSpv!, "golden uvsets fs");
        VertexLayoutId layUv = vk.CreateVertexLayout(MeshArena.VkLayout(MeshArena.Fmt.StaticUv));
        VertexLayoutId layPlain = vk.CreateVertexLayout(MeshArena.VkLayout(MeshArena.Fmt.Static));

        PipelineId MakePipe(VertexLayoutId lay, string lbl)
        {
            var pd = new PipelineDesc
            {
                Vs = vs, Fs = fs, Layout = lay, Topo = Topology.Triangles,
                Raster = new RasterState(CullMode.None),
                Depth = new DepthState(false, false, CompareOp.Always),
                Label = lbl,
            };
            pd.Targets.ColorCount = 1; pd.Targets.Colors[0] = Format.Rgba8;
            pd.Targets.Depth = Format.Unknown; pd.Targets.Samples = 1;
            return vk.CreatePipeline(pd);
        }

        PipelineId pipeUv = !vs.IsNull && !fs.IsNull && !layUv.IsNull ? MakePipe(layUv, "golden uvsets staticuv") : default;
        PipelineId pipePlain = !vs.IsNull && !fs.IsNull && !layPlain.IsNull ? MakePipe(layPlain, "golden uvsets static") : default;

        StaticUvVert UvV(float x, float y) => new()
        {
            Pos = new Vector3(x, y, 0.25f), Nrm = Vector3.UnitZ,
            Uv = new Vector2(0.90f, 0.90f),
            Uv1 = new Vector2(0.25f, 0.0f),
            Uv2 = new Vector2(0.50f, 0.0f),
            Uv3 = new Vector2(0.75f, 0.0f),
            Paint = MeshArena.PaintDefault,
        };
        StaticVert PlainV(float x, float y) => new()
        {
            Pos = new Vector3(x, y, 0.25f), Nrm = Vector3.UnitZ,
            Uv = new Vector2(0.90f, 0.90f),
            Paint = MeshArena.PaintDefault,
        };
        StaticUvVert[] uvTri = [UvV(-1f, -1f), UvV(3f, -1f), UvV(-1f, 3f)];
        StaticVert[] plainTri = [PlainV(-1f, -1f), PlainV(3f, -1f), PlainV(-1f, 3f)];

        BufferId vbUv = CasterBuffer(vk, MemoryMarshal.AsBytes(uvTri.AsSpan()), BufferUse.Vertex, "golden uvsets vbuv");
        BufferId vbPlain = CasterBuffer(vk, MemoryMarshal.AsBytes(plainTri.AsSpan()), BufferUse.Vertex, "golden uvsets vbplain");
        int[] drawIdx = [0];
        BufferId idxBuf = CasterBuffer(vk, MemoryMarshal.AsBytes(drawIdx.AsSpan()), BufferUse.Storage, "golden uvsets didx");
        BufferId drawBuf = vk.CreateBuffer(new BufferDesc(Marshal.SizeOf<DrawRecordBlock>(), BufferUse.Storage | BufferUse.CopyDst, MemoryKind.Device, "golden uvsets draw"));
        BufferId looseBuf = vk.CreateBuffer(new BufferDesc(looseBytes, BufferUse.Uniform | BufferUse.CopyDst, MemoryKind.Device, "golden uvsets loose"));
        BufferId zeroUbo = CasterBuffer(vk, new byte[256], BufferUse.Uniform, "golden uvsets zubo");
        BufferId zeroSsbo = CasterBuffer(vk, new byte[256], BufferUse.Storage, "golden uvsets zssbo");
        ImageId col = PostImage(vk, Format.Rgba8, BlendSide, BlendSide, ImageUse.ColorTarget | ImageUse.CopySrc, "golden uvsets col");
        BufferId readBuf = vk.CreateBuffer(new BufferDesc(BlendSide * BlendSide * 4, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden uvsets read"));

        try
        {
            bool ready = !pipeUv.IsNull && !pipePlain.IsNull && !vbUv.IsNull && !vbPlain.IsNull
                         && !idxBuf.IsNull && !drawBuf.IsNull && !looseBuf.IsNull && !zeroUbo.IsNull
                         && !zeroSsbo.IsNull && !col.IsNull && !readBuf.IsNull;
            check.Expect(ready, "content uv sets: Vulkan test resources built");
            if (!ready) return;

            var loose = new byte[looseBytes];
            Matrix4x4 idMat = Matrix4x4.Identity;
            if (vpOff >= 0 && vpOff + 64 <= loose.Length)
                MemoryMarshal.Write(loose.AsSpan(vpOff), in idMat);
            if (capOff >= 0 && capOff + sizeof(int) <= loose.Length)
                MemoryMarshal.Write(loose.AsSpan(capOff), 1);

            Vector3? DrawProbe(PipelineId pipe, BufferId vb, bool dangly, bool uvSets, string tag)
            {
                var rec = new DrawRecordBlock
                {
                    Model = Matrix4x4.Identity,
                    Cos = 1f, Sin = 0f, Alpha = 1f,
                    FeatX = (float)ShaderFeature.Content0,
                    FeatY = -1f,
                    FeatZ = -1f,
                    FeatW = DrawRecordBlock.EncodeFeatW(dangly, uvSets),
                };
                Span<BufferBinding> ubos = stackalloc BufferBinding[(int)UboSlots.Budget];
                Span<BufferBinding> ssbos = stackalloc BufferBinding[(int)SsboSlots.Budget];
                int nu = 0, ns = 0;
                foreach (VkOpaque o in text.Opaques)
                {
                    if (o.Set != 0) continue;
                    if (o.Kind == VkBindKind.UniformBlock && nu < ubos.Length)
                        ubos[nu++] = new BufferBinding(o.Binding, o.Binding == UboSlots.Loose ? looseBuf : zeroUbo);
                    else if (o.Kind == VkBindKind.StorageBlock && ns < ssbos.Length)
                        ssbos[ns++] = new BufferBinding(o.Binding, o.Binding switch
                        {
                            SsboSlots.Draw => drawBuf,
                            SsboSlots.DrawIdx => idxBuf,
                            _ => zeroSsbo,
                        });
                }

                var cl = new CommandList(tag, 1 << 14, log);
                cl.UpdateBuffer(drawBuf, 0, MemoryMarshal.AsBytes(new ReadOnlySpan<DrawRecordBlock>(in rec)));
                cl.UpdateBuffer(looseBuf, 0, loose);
                ReadOnlySpan<ColorAttachment> at = [new ColorAttachment(col, 0, 0, LoadOp.Clear, StoreOp.Store, Vector4.Zero)];
                cl.BeginRenderPass(new RenderPassDesc(at));
                cl.SetViewport(0, 0, BlendSide, BlendSide);
                cl.SetScissor(0, 0, BlendSide, BlendSide);
                cl.SetPipeline(pipe);
                cl.BindVertexBuffer(vb);
                cl.BindSet(0, new BindSet(ubos[..nu], ssbos[..ns], default, default));
                var push = new ContentCasterPush();
                cl.PushConstants(0, MemoryMarshal.AsBytes(new ReadOnlySpan<ContentCasterPush>(in push)));
                cl.Draw(3);
                cl.EndRenderPass();
                if (!vk.Submit(cl) || PostRead(vk, log, col, BlendSide, BlendSide, 4, readBuf) is not { } px) return null;
                return new Vector3(px[0] / 255f, px[1] / 255f, px[2] / 255f);
            }

            Vector3? uvRes = DrawProbe(pipeUv, vbUv, dangly: false, uvSets: true, "golden uvsets staticuv");
            check.Expect(uvRes is { } u
                         && MathF.Abs(u.X - 0.25f) <= 2f / 255f
                         && MathF.Abs(u.Y - 0.50f) <= 2f / 255f
                         && MathF.Abs(u.Z - 0.75f) <= 2f / 255f,
                         $"content uv sets (StaticUv): got {uvRes}, want (0.25, 0.50, 0.75)");

            Vector3? danglyRes = DrawProbe(pipeUv, vbUv, dangly: true, uvSets: true, "golden uvsets dangly");
            check.Expect(DrawRecordBlock.EncodeFeatW(dangly: true, uvSets: true) < 0f
                         && danglyRes is { } d
                         && MathF.Abs(d.X - 0.25f) <= 2f / 255f
                         && MathF.Abs(d.Y - 0.50f) <= 2f / 255f
                         && MathF.Abs(d.Z - 0.75f) <= 2f / 255f,
                         $"content uv sets (dangly StaticUv): got {danglyRes}, want (0.25, 0.50, 0.75)");

            Vector3? plainRes = DrawProbe(pipePlain, vbPlain, dangly: false, uvSets: false, "golden uvsets static");
            check.Expect(plainRes is { } p
                         && MathF.Abs(p.X) <= 1f / 255f
                         && MathF.Abs(p.Y) <= 1f / 255f
                         && MathF.Abs(p.Z) <= 1f / 255f,
                         $"content uv sets (Static, absent UV1..3): got {plainRes}, want (0, 0, 0) not UV0");

            log.Info($"GpuGolden: content uv sets staticUv={uvRes} dangly={danglyRes} static={plainRes}");
        }
        finally
        {
            vk.Destroy(readBuf); vk.Destroy(col); vk.Destroy(zeroSsbo); vk.Destroy(zeroUbo);
            vk.Destroy(looseBuf); vk.Destroy(drawBuf); vk.Destroy(idxBuf);
            vk.Destroy(vbPlain); vk.Destroy(vbUv);
            vk.Destroy(pipePlain); vk.Destroy(pipeUv);
            vk.Destroy(fs); vk.Destroy(vs);
        }
    }
}
