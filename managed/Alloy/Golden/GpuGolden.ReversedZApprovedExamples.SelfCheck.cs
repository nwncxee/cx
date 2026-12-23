using System;
using System.Collections.Generic;
using System.Globalization;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The world depth goldens (approved-spec, E2 to E5): flat quads at hand-picked distances drawn through the world's
/// translation, matrix and depth state on the device, which quad won each pixel and its depth read back. Oracles: the
/// distances, pixel columns and GL window depths written by hand; the decoded distances held to the drawn ones.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>The fixture's square target edge in pixels.</summary>
    private const int ZSide = 64;

    /// <summary>The engine camera's own defaults, near 0.1 and a 45 degree view, with a far plane past the 300 m cases.</summary>
    private const float ZNear = 0.1f, ZFar = 500f, ZFovy = 45f;

    /// <summary>One flat quad facing the camera: NDC x from <see cref="X0"/> to <see cref="X1"/>, y from
    /// <see cref="Y0"/> to 1, at <see cref="Dist"/> metres; its id is its 1-based place in the draw.</summary>
    private readonly record struct ZQuad(double X0, double X1, double Dist, double Y0 = -1);

    private static void ReversedZSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        Matrix4x4 proj = WorldDepth.Fold(AlloyCamera.Perspective(ZFovy, 1f, ZNear, ZFar));
        ZFightCase(vk, check, log, proj, 300, "E2");
        ZFightCase(vk, check, log, proj, 5, "E2 boundary");
        ZDistanceCase(vk, check, log, proj);
        ZHakCase(vk, check, log, proj);
        ZGlDepthCase(vk, check, log);
    }

    /// <summary>Pairs E2 draws, each a step further than the last, so no single lucky rounding passes it.</summary>
    private const int ZPairs = 16;

    /// <summary>E2: two full-screen quads 1 cm apart, the nearer drawn first, at <paramref name="dist"/> m and at
    /// <see cref="ZPairs"/> - 1 more places up to 0.6 m past it; every pixel of every pair must keep the nearer.</summary>
    private static void ZFightCase(VkBackend vk, Checker check, ExtenderLog log, Matrix4x4 proj, double dist, string tag)
    {
        // Given two flat surfaces 1 cm apart, 300 m from the camera, at the engine's usual near plane
        // When Alloy draws them
        // Then only the nearer surface shows, on every pixel
        int far = 0;
        for (int k = 0; k < ZPairs; k++)
        {
            double at = dist + k * 0.0371;
            float[]? px = ZDraw(vk, log, [new ZQuad(-1, 1, at), new ZQuad(-1, 1, at + 0.01)], proj, $"golden {tag}");
            check.Expect(px != null, $"{tag}: the depth golden's draw was refused (logged above)");
            if (px == null) return;
            for (int i = 0; i < ZSide * ZSide; i++) if (px[i * 2] != 1f) far++;
        }
        check.Expect(far == 0, $"{tag}: {far} of {ZPairs * ZSide * ZSide} pixels show the farther of two surfaces 1 cm apart at {dist} m");
    }

    /// <summary>E3: quads at 2, 30 and 300 m in the lower half, then a sky dome drawn as the sky pass draws it, collapsed
    /// onto the far plane; the shared decode reads each quad back within 0.1 percent, and the sky pixel at or past the far plane.</summary>
    private static void ZDistanceCase(VkBackend vk, Checker check, ExtenderLog log, Matrix4x4 proj)
    {
        // Given a surface at a known distance from the camera (2 m, 30 m, 300 m)
        // When ambient occlusion, reflections, fog, decals and the deferred lights read the scene's depth
        // Then each reads back that distance, to within 0.1 percent, as it did before the change
        double[] want = [2, 30, 300];
        float[]? px = ZDraw(vk, log, [new ZQuad(-1, -1 / 3.0, want[0], 0), new ZQuad(-1 / 3.0, 1 / 3.0, want[1], 0),
                                      new ZQuad(1 / 3.0, 1, want[2], 0), new ZQuad(-1, 1, 400)], proj, "golden E3", sky: true);
        string fn = ShaderSource.Get("cx_depthlin.glsl");
        check.Expect(fn.Contains("float CxDepthViewZ(float d, mat4 proj)"), "E3: cx_depthlin no longer declares float CxDepthViewZ(float d, mat4 proj)");
        check.Expect(px != null, "E3: the depth golden's draw was refused (logged above)");
        if (px == null || !fn.Contains("float CxDepthViewZ(float d, mat4 proj)")) return;
        int row = ZSide * 3 / 4, skyRow = ZSide / 4;   // framebuffer row 0 is NDC y -1: the quads fill the upper rows
        int skyPx = skyRow * ZSide + ZSide / 2;
        check.Expect(px[skyPx * 2] == 4f, $"E3 boundary: the pixel above the surfaces is quad {px[skyPx * 2]}, not the sky");
        float[] d = [px[(row * ZSide + ZSide / 6) * 2 + 1], px[(row * ZSide + ZSide / 2) * 2 + 1],
                     px[(row * ZSide + ZSide * 5 / 6) * 2 + 1], px[skyPx * 2 + 1]];
        PipelineId pipe = vk.CreateCompute(Version + "layout(local_size_x = 1) in;\n" + CaseBlocks(4, 4) + $"const mat4 cxM = {Mat(proj)};\n"
                                           + fn + "void main() { uint i = gl_WorkGroupID.x; uOut[i] = CxDepthViewZ(uIn[i], cxM); }\n",
                                           "golden E3 decode");
        float[]? got = pipe.IsNull ? null : RunCases(vk, log, pipe, 4, d, 4, "golden E3 decode");
        vk.Destroy(pipe);
        check.Expect(got != null, "E3: the decode stage was refused (logged above)");
        if (got == null) return;
        for (int k = 0; k < 3; k++)
            check.Expect(Math.Abs(got[k] - want[k]) <= want[k] * 0.001, $"E3: a surface {want[k]} m away reads back as {got[k]} m");
        check.Expect(got[3] >= ZFar * 0.999f, $"E3 boundary: the empty sky reads back as {got[3]} m, nearer than the far plane");
        log.Info($"GpuGolden: E3 depth decode {got[0]}/{got[1]}/{got[2]} m, sky {got[3]} m");
    }

    /// <summary>The hak quad's place in E4's draw, and the frame counter staged in the engine block's tail, which is
    /// where that quad takes its id from: a tail read at the other layout's offset shows as a wrong id.</summary>
    private const int ZHakQuad = 2;

    /// <summary>E4: a world wall at 30 m, then a hak's quad over the right half at 29.5 m projected by <c>m_proj</c> out
    /// of the engine block a content stage reads, filled and staged as the frame does it; the hak quad covers columns 32
    /// to 63 exactly, stands in front, and carries the id its <c>sceneCurrentFrame</c> holds.</summary>
    private static void ZHakCase(VkBackend vk, Checker check, ExtenderLog log, Matrix4x4 proj)
    {
        // Given that hak loaded and a placeable using the shader
        // When Alloy draws the placeable
        // Then it appears in the same place and hides behind and in front of the same objects as before the change
        float[]? px = ZDraw(vk, log, [new ZQuad(-1, 1, 30), new ZQuad(0, 1, 29.5)], proj, "golden E4", hak: true);
        check.Expect(px != null, "E4: the depth golden's draw was refused (logged above)");
        if (px == null) return;
        int wrong = 0;
        for (int y = 0; y < ZSide; y++)
            for (int x = 0; x < ZSide; x++)
                if (px[(y * ZSide + x) * 2] != (x < ZSide / 2 ? 1f : ZHakQuad)) wrong++;
        check.Expect(wrong == 0, $"E4: {wrong} pixels are not the hak quad right of column 32 (its id read out of the "
                               + "engine block's tail) and the wall left of it");
    }

    /// <summary>E5: the GUI's and the casters' stages keep GL's window depth: clip z 0.5 and -0.5 at w 1 land at 0.75
    /// and 0.25, as the device's own GL depth mapping put them.</summary>
    private static void ZGlDepthCase(VkBackend vk, Checker check, ExtenderLog log)
    {
        // Given a sunny outdoor area with a character portrait open
        // When the frame draws
        // Then the shadows, the portrait and the 3D GUI panels match the previous build pixel for pixel
        const string vs = Version + "flat out float vId;\nvoid main()\n{\n    int q = gl_VertexID / 6, k = gl_VertexID % 6;\n"
                        + "    vec2 c = vec2(k == 1 || k == 2 || k == 4 ? 1.0 : 0.0, k == 2 || k == 4 || k == 5 ? 1.0 : -1.0);\n"
                        + "    vId = float(q + 1);\n    gl_Position = vec4(c.x - float(1 - q), c.y, q == 0 ? 0.5 : -0.5, 1.0);\n}\n";
        (ShaderId Vs, ShaderId Fs) gui = ZModules(vk, RustHost.GlslPair(vs, ZFs, new Dictionary<string, uint>()), "golden E5 gui", log);
        CasterPass.VkCastProg? cast = CasterPass.VkCastOf(vk, SlotPrograms.Pair(vk, "golden E5 caster", vs, ZFs, new Dictionary<string, uint> { ["uTex"] = 0 }, RustHost.ProgGetGlDepth));
        check.Expect(!gui.Vs.IsNull && cast != null, "E5: the GUI or caster stage did not build (logged above)");
        foreach ((string who, ShaderId v, ShaderId f) in (ReadOnlySpan<(string, ShaderId, ShaderId)>)
                 [("GUI", gui.Vs, gui.Fs), ("caster", cast?.Vs ?? default, cast?.Fs ?? default)])
        {
            if (v.IsNull) continue;
            float[]? px = ZRun(vk, log, v, f, 2, $"golden E5 {who}");
            check.Expect(px != null, $"E5: the {who} draw was refused (logged above)");
            if (px == null) continue;
            int row = ZSide / 2;
            float left = px[(row * ZSide + ZSide / 4) * 2 + 1], right = px[(row * ZSide + ZSide * 3 / 4) * 2 + 1];
            check.Expect(left == 0.75f && right == 0.25f, $"E5: the {who} stage's clip z 0.5 / -0.5 landed at {left} / {right}, not 0.75 / 0.25");
        }
        vk.Destroy(gui.Vs); vk.Destroy(gui.Fs);
        CasterPass.VkCastFree(vk, ref cast);
    }

    /// <summary>The fixture's fragment stage: the quad's id and its window depth.</summary>
    private const string ZFs = Version + "flat in float vId;\nout vec2 cxOut;\nvoid main() { cxOut = vec2(vId, gl_FragCoord.z); }\n";

    /// <summary><paramref name="quads"/> in view space through <paramref name="proj"/>, as a world program draws them:
    /// translated as the world's are, under the world's depth clear and test. With <paramref name="hak"/> a quad past the
    /// first projects by the engine block's <c>m_proj</c> and quad <see cref="ZHakQuad"/> takes its id from the block's
    /// tail, as a hak's stage reads them; with <paramref name="sky"/> the last draws as the sky pass does. Ids and depths.</summary>
    private static float[]? ZDraw(VkBackend vk, ExtenderLog log, ZQuad[] quads, in Matrix4x4 proj, string label, bool hak = false, bool sky = false)
    {
        var at = new List<string>();
        foreach (ZQuad z in quads)
            foreach ((double x, double y) in (ReadOnlySpan<(double, double)>)[(z.X0, z.Y0), (z.X1, z.Y0), (z.X1, 1), (z.X0, z.Y0), (z.X1, 1), (z.X0, 1)])
                at.Add($"vec3({G(x * z.Dist / proj.M11)}, {G(y * z.Dist / proj.M22)}, {G(-z.Dist)})");
        string by = hak ? "(vId > 1.5 ? m_proj : cxM)" : "cxM";
        // the hak quad's id comes out of the block's TAIL, past all five wind lanes, so a member the staging struct
        // and the compiled stage disagree on fails the golden rather than reading past uEngProj at offset 0
        string id = hak ? $"(q == {ZHakQuad - 1} ? float(sceneCurrentFrame) : float(q + 1))" : "float(q + 1)";
        string vs = Version + (hak ? ShaderSource.Get("cx_envblk.glsl") + "\n" : "")
                  + $"const vec3 cxPos[{at.Count}] = vec3[]({string.Join(", ", at)});\nconst mat4 cxM = {Mat(proj)};\n"
                  + $"flat out float vId;\nvoid main() {{ int q = gl_VertexID / 6; vId = {id};"
                  + $" gl_Position = {by} * vec4(cxPos[gl_VertexID], 1.0); }}\n";
        (ShaderId v, ShaderId f) = ZModules(vk, RustHost.GlslPair(vs, ZFs, new Dictionary<string, uint>(), glDepth: false), label, log);
        BufferId engine = hak ? EngineBlockFor(vk, proj, ZHakQuad, label) : default;
        float[]? px = v.IsNull || hak && engine.IsNull ? null
                    : ZRun(vk, log, v, f, quads.Length - (sky ? 1 : 0), label, true, sky, engine);
        vk.Destroy(v); vk.Destroy(f); vk.Destroy(engine);
        return px;
    }

    /// <summary>The two modules of <paramref name="t"/>; both null (logged) when a step refused.</summary>
    private static (ShaderId Vs, ShaderId Fs) ZModules(VkBackend vk, VkProgramText t, string label, ExtenderLog log)
    {
        if (t.Error != null) { log.Always($"GpuGolden: {label} did not translate -- {t.Error}"); return default; }
        byte[]? vb = VulkanToolchain.Compile(VkBackend.Translate(t.Vs), $"{label} vs", ShaderStage.Vertex, out string ve);
        byte[]? fb = VulkanToolchain.Compile(VkBackend.Translate(t.Fs), $"{label} fs", ShaderStage.Fragment, out string fe);
        if (vb == null || fb == null) { log.Always($"GpuGolden: {label} did not compile -- {(vb == null ? ve : fe)}"); return default; }
        ShaderId v = vk.CreateShader(ShaderStage.Vertex, vb, $"{label} vs"), f = vk.CreateShader(ShaderStage.Fragment, fb, $"{label} fs");
        if (!v.IsNull && !f.IsNull) return (v, f);
        vk.Destroy(v); vk.Destroy(f);
        return default;
    }

    /// <summary>The <c>CxEngine</c> block a content stage reads, staged the way the frame stages it -- packed where
    /// the device lays a block out at scalar alignment, expanded to std140 where it does not. Its <c>m_proj</c> is the
    /// world's folded projection <paramref name="proj"/> and its frame counter <paramref name="frame"/>; the rest zero.</summary>
    private static BufferId EngineBlockFor(VkBackend vk, in Matrix4x4 proj, int frame, string label)
    {
        var b = new EngineBlockPacked { Proj = proj, View = Matrix4x4.Identity, ViewInv = Matrix4x4.Identity };
        b.Tail.Frame = frame;
        BufferId u = vk.CreateBuffer(new BufferDesc(AlloyRenderer.EngineBytes, BufferUse.Uniform | BufferUse.CopyDst,
                                                    MemoryKind.Device, label + " engine block"));
        if (u.IsNull) return default;
        if (!EngineBlockUpload(vk, u, in b)) { vk.Destroy(u); return default; }
        return u;
    }

    /// <summary>Block <paramref name="b"/> into <paramref name="u"/> in the layout the stages are built with, the
    /// std140 expansion taken on the stack.</summary>
    private static bool EngineBlockUpload(VkBackend vk, BufferId u, in EngineBlockPacked b)
    {
        if (VulkanToolchain.ScalarBlocks) return vk.Upload(u, 0, MemoryMarshal.AsBytes(new ReadOnlySpan<EngineBlockPacked>(in b)));
        var pad = default(EngineBlock);
        EngineBlockPacked.ToStd140(in b, ref pad);
        return vk.Upload(u, 0, MemoryMarshal.AsBytes(new ReadOnlySpan<EngineBlock>(in pad)));
    }

    /// <summary><paramref name="quads"/> quads of stages <paramref name="v"/> and <paramref name="f"/> into an RG32F
    /// target and a D32F depth, under the world's clear and test when <paramref name="world"/>, else always written;
    /// then, with <paramref name="sky"/>, one more under the sky pass's depth state and range; the engine block bound when given.</summary>
    private static float[]? ZRun(VkBackend vk, ExtenderLog log, ShaderId v, ShaderId f, int quads, string label, bool world = false,
                                 bool sky = false, BufferId engine = default)
    {
        var d = new PipelineDesc
        {
            Vs = v, Fs = f, Topo = Topology.Triangles, Raster = new RasterState(CullMode.None),
            Depth = world ? new DepthState(true, true, WorldDepth.NearerOrEqual) : new DepthState(true, true, CompareOp.Always),
            Label = label,
        };
        d.Targets.ColorCount = 1; d.Targets.Colors[0] = Format.Rg32F; d.Targets.Depth = Format.D32F; d.Targets.Samples = 1;
        PipelineId pipe = vk.CreatePipeline(d);
        d.Depth = new DepthState(true, false, WorldDepth.NearerOrEqual);
        d.Raster = new RasterState(CullMode.None, DepthClamp: true);
        PipelineId skyPipe = sky ? vk.CreatePipeline(d) : default;
        ImageId col = PostImage(vk, Format.Rg32F, ZSide, ZSide, ImageUse.ColorTarget | ImageUse.CopySrc, label);
        ImageId dep = PostImage(vk, Format.D32F, ZSide, ZSide, ImageUse.DepthTarget, label + " depth");
        BufferId rb = vk.CreateBuffer(new BufferDesc(ZSide * ZSide * 8, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, label + " read"));
        float[]? px = null;
        if (!pipe.IsNull && (!sky || !skyPipe.IsNull) && !col.IsNull && !dep.IsNull && !rb.IsNull)
        {
            var cl = new CommandList(label, 1 << 12, log);
            ReadOnlySpan<ColorAttachment> at = [new ColorAttachment(col, 0, 0, LoadOp.Clear, StoreOp.Store, Vector4.Zero)];
            cl.BeginRenderPass(new RenderPassDesc(at, new DepthAttachment(dep, 0, 0, LoadOp.Clear, StoreOp.DontCare,
                                                                          world ? WorldDepth.Clear : GlDepth.Clear)));
            cl.SetViewport(0, 0, ZSide, ZSide);
            cl.SetScissor(0, 0, ZSide, ZSide);
            cl.SetPipeline(pipe);
            if (!engine.IsNull) cl.BindSet(0, new BindSet([new BufferBinding(UboSlots.Engine, engine)], default, default, default));
            cl.Draw(quads * 6);
            if (sky)
            {
                cl.SetDepthRange(WorldDepth.Clear, WorldDepth.Clear);
                cl.SetPipeline(skyPipe);
                cl.Draw(6, 1, quads * 6);
            }
            cl.EndRenderPass();
            if (vk.Submit(cl) && PostRead(vk, log, col, ZSide, ZSide, 8, rb) is { } bytes)
                px = MemoryMarshal.Cast<byte, float>(bytes).ToArray();
        }
        vk.Destroy(rb); vk.Destroy(dep); vk.Destroy(col); vk.Destroy(pipe); vk.Destroy(skyPipe);
        return px;
    }

    /// <summary><paramref name="m"/> as a GLSL constructor: the row-vector bytes read column-major, as every upload does.</summary>
    private static string Mat(in Matrix4x4 m)
        => $"mat4({G(m.M11)}, {G(m.M12)}, {G(m.M13)}, {G(m.M14)}, {G(m.M21)}, {G(m.M22)}, {G(m.M23)}, {G(m.M24)}, "
         + $"{G(m.M31)}, {G(m.M32)}, {G(m.M33)}, {G(m.M34)}, {G(m.M41)}, {G(m.M42)}, {G(m.M43)}, {G(m.M44)})";

    /// <summary>A GLSL float literal that round-trips.</summary>
    private static string G(double x) => ((float)x).ToString("0.0########E+0", CultureInfo.InvariantCulture);
}
