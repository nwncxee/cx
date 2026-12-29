using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>Two surfaces of one plane, as content lays trim over a wall: which one is nearer must not change with the frame's
/// jitter. A triangle's corners land on the rasteriser's sub-pixel grid, so a jitter off that grid tilts each triangle's depth
/// its own way every frame, and the nearer of the two changes over the whole overlap at once.</summary>
internal static partial class GpuGolden
{
    private const int CopW = 1280, CopH = 720, CopCols = 8, CopRows = 5, CopPairs = CopCols * CopRows;
    /// <summary>Overlap pixels a pair needs before its share of them says anything.</summary>
    private const int CopLeast = 50;

    [StructLayout(LayoutKind.Sequential)]
    private struct CopPush { public Matrix4x4 Vp; public Vector4 At, U, V, Tint; }

    private record struct CopPair(CopPush Wall, CopPush Strip);

    [StructLayout(LayoutKind.Sequential)]
    private readonly record struct CopPixel(byte R, byte G, byte B, byte A)
    {
        /// <summary>The strip draws red, the wall green.</summary>
        public bool Strip => R > 128;
    }

    private const string CopVs = Version + """
        layout(push_constant) uniform CopPc { mat4 uVp; vec4 uAt; vec4 uU; vec4 uV; vec4 uTint; };
        invariant gl_Position;
        void main()
        {
            const vec2 c[6] = vec2[](vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(1.0, 1.0),
                                     vec2(0.0, 0.0), vec2(1.0, 1.0), vec2(0.0, 1.0));
            vec2 q = c[gl_VertexIndex];
            vec3 pos = vec3(uU.w, uV.w, uTint.y) + uU.xyz * q.x + uV.xyz * q.y;
            mat4 model = mat4(vec4(1.0, 0.0, 0.0, 0.0), vec4(0.0, 1.0, 0.0, 0.0), vec4(0.0, 0.0, 1.0, 0.0), vec4(uAt.xyz, 1.0));
            gl_Position = uVp * model * vec4(pos, 1.0);
        }
        """;

    private const string CopFs = Version + """
        layout(push_constant) uniform CopPc { mat4 uVp; vec4 uAt; vec4 uU; vec4 uV; vec4 uTint; };
        layout(location = 0) out vec4 oCol;
        void main() { oCol = vec4(uTint.x, 1.0 - uTint.x, 0.0, 1.0); }
        """;

    private static unsafe void CoplanarSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        ImageId col = PostImage(vk, Format.Rgba8, CopW, CopH, ImageUse.ColorTarget | ImageUse.CopySrc | ImageUse.Sampled, "golden coplanar colour");
        ImageId dep = PostImage(vk, Format.D32F, CopW, CopH, ImageUse.DepthTarget | ImageUse.Sampled, "golden coplanar depth");
        BufferId rb = vk.CreateBuffer(new BufferDesc(CopW * CopH * 4, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden coplanar read"));
        byte[]? vs = VulkanToolchain.Compile(CopVs, "golden coplanar vs", ShaderStage.Vertex, out string vsErr);
        byte[]? fs = VulkanToolchain.Compile(CopFs, "golden coplanar fs", ShaderStage.Fragment, out string fsErr);
        ShaderId v = vs == null ? default : vk.CreateShader(ShaderStage.Vertex, vs, "golden coplanar vs");
        ShaderId f = fs == null ? default : vk.CreateShader(ShaderStage.Fragment, fs, "golden coplanar fs");
        PipelineId pipe = default;
        try
        {
            if (!v.IsNull && !f.IsNull)
            {
                var pd = new PipelineDesc
                {
                    Vs = v, Fs = f, Topo = Topology.Triangles, Raster = new RasterState(CullMode.None),
                    Depth = new DepthState(true, true, WorldDepth.NearerOrEqual), Label = "golden coplanar",
                };
                pd.Targets.ColorCount = 1; pd.Targets.Colors[0] = Format.Rgba8; pd.Targets.Depth = Format.D32F; pd.Targets.Samples = 1;
                pd.Blend[0] = new AttachmentBlend(false, BlendFactor.One, BlendFactor.Zero, BlendFactor.One, BlendFactor.Zero);
                pipe = vk.CreatePipeline(in pd);
            }
            check.Expect(!pipe.IsNull && !col.IsNull && !dep.IsNull && !rb.IsNull, $"coplanar: the pipeline and images were made {vsErr}{fsErr}");
            if (pipe.IsNull || col.IsNull || dep.IsNull || rb.IsNull) return;

            var eye = new Vector3(103.7f, 86.3f, 2.9f);
            Matrix4x4 view = Matrix4x4.CreateLookAt(eye, eye + new Vector3(0.62f, 0.71f, -0.34f), Vector3.UnitZ);
            Matrix4x4 proj = Matrix4x4.CreatePerspectiveFieldOfView(1f, (float)CopW / CopH, 0.5f, 200f);
            Matrix4x4.Invert(view, out Matrix4x4 camera);
            var rng = new Random(7);
            float R(float lo, float hi) => lo + (hi - lo) * (float)rng.NextDouble();
            var pairs = new CopPair[CopPairs];
            for (int n = 0; n < CopPairs; n++)
            {
                float nx = 2f * (n % CopCols + 0.5f) / CopCols - 1f, ny = 2f * (n / CopCols + 0.5f) / CopRows - 1f;
                var ray = Vector3.Normalize(Vector3.TransformNormal(new Vector3(nx / proj.M11, ny / proj.M22, -1f), camera));
                float dist = R(2.5f, 9f), lean = R(20f, 80f) * MathF.PI / 180f, half = dist * 0.09f;
                Vector3 side = Vector3.Normalize(Vector3.Cross(ray, new Vector3(R(-1f, 1f), R(-1f, 1f), R(-1f, 1f))));
                Vector3 normal = Vector3.Normalize(-ray * MathF.Cos(lean) + side * MathF.Sin(lean));
                Vector3 u = Vector3.Normalize(Vector3.Cross(normal, ray)), w = Vector3.Cross(normal, u);
                Vector3 mid = eye + ray * dist, at = new(MathF.Floor(mid.X / 10f) * 10f, MathF.Floor(mid.Y / 10f) * 10f, 0f);
                float turn = R(0f, 3.14f);
                (u, w) = (u * MathF.Cos(turn) + w * MathF.Sin(turn), w * MathF.Cos(turn) - u * MathF.Sin(turn));
                CopPush Quad(Vector3 corner, Vector3 eu, Vector3 ew, float tint)
                {
                    corner -= at;
                    return new CopPush { At = new(at, 0f), U = new(eu, corner.X), V = new(ew, corner.Y), Tint = new(tint, corner.Z, 0f, 0f) };
                }
                CopPush wall = Quad(mid - u * half - w * half, u * 2f * half, w * 2f * half, 0f);
                Vector3 lift = normal * (n % 2 == 0 ? 0f : R(-1e-4f, 1e-4f) * dist / 5f);
                pairs[n] = new(wall, Quad(mid - u * half * R(0.6f, 0.9f) - w * half * R(0.1f, 0.4f) + lift, u * half * R(1.2f, 1.5f), w * half * 0.5f, 1f));
            }

            // the jitter in the camera, or in the viewport as the world pass has it (cx_alloy::world, fsr::pixel_jitter)
            byte[]? Draw(float jx, float jy, bool inCamera, bool stripsOnly)
            {
                Matrix4x4 p = proj;
                if (inCamera) { p.M31 += jx * proj.M34; p.M32 += jy * proj.M34; }
                Matrix4x4 vp = WorldDepth.Fold(view * p);
                var cl = new CommandList("golden coplanar", 1 << 16, log);
                Span<ColorAttachment> cols = stackalloc ColorAttachment[1];
                cols[0] = new ColorAttachment(col, 0, 0, LoadOp.Clear, StoreOp.Store, default);
                cl.BeginRenderPass(new RenderPassDesc(cols, new DepthAttachment(dep, 0, 0, LoadOp.Clear, StoreOp.Store, WorldDepth.Clear)));
                cl.SetViewport(0, 0, CopW, CopH);
                cl.SetScissor(0, 0, CopW, CopH);
                if (!inCamera) cl.SetViewportShift(jx * CopW * 0.5f, jy * CopH * 0.5f);
                cl.SetPipeline(pipe);
                void One(CopPush push)
                {
                    push.Vp = vp;
                    cl.PushConstants(0, MemoryMarshal.AsBytes(new ReadOnlySpan<CopPush>(in push)));
                    cl.Draw(6);
                }
                foreach (CopPair pair in pairs)
                {
                    if (!stripsOnly) One(pair.Wall);
                    One(pair.Strip);
                }
                cl.EndRenderPass();
                return vk.Submit(cl) ? PostRead(vk, log, col, CopW, CopH, 4, rb) : null;
            }

            if (Draw(0f, 0f, inCamera: true, stripsOnly: true) is not { } alone) { check.Expect(false, "coplanar: the strips were refused (logged above)"); return; }
            ReadOnlySpan<CopPixel> strip = MemoryMarshal.Cast<byte, CopPixel>(alone);
            var inside = new bool[CopW * CopH];
            int area = 0;
            for (int y = 2; y < CopH - 2; y++)
            {
                Span<bool> row = inside.AsSpan(y * CopW, CopW);
                for (int x = 2; x < CopW - 2; x++)
                {
                    bool all = true;
                    for (int j = -2; j <= 2 && all; j++)
                        foreach (CopPixel near in strip.Slice((y + j) * CopW + x - 2, 5)) all &= near.Strip;
                    row[x] = all;
                    area += all ? 1 : 0;
                }
            }

            // how many of the overlap's pixels change surface over the jitter's phases, and how many strips change by a fifth of
            // themselves or more: that much of one appearing and going is what a player sees
            bool Turns(bool inCamera, out int flips, out int swung)
            {
                (flips, swung) = (0, 0);
                const int Phases = PostChain.JitterCount;
                var wins = new byte[CopW * CopH];
                var total = new int[CopPairs];
                var least = new int[CopPairs];
                var most = new int[CopPairs];
                Array.Fill(least, int.MaxValue);
                for (int k = 0; k < Phases; k++)
                {
                    PostChain.Jitter(k, CopW, CopH, Phases, out float jx, out float jy);
                    if (Draw(jx, jy, inCamera, false) is not { } drawn) return false;
                    ReadOnlySpan<CopPixel> got = MemoryMarshal.Cast<byte, CopPixel>(drawn);
                    var share = new int[CopPairs];
                    for (int at = 0; at < inside.Length; at++)
                    {
                        if (!inside[at]) continue;
                        int won = got[at].Strip ? 1 : 0;
                        int pair = at / CopW * CopRows / CopH * CopCols + at % CopW * CopCols / CopW;
                        wins[at] += (byte)won;
                        share[pair] += won;
                        if (k == 0) total[pair]++;
                    }
                    for (int n = 0; n < CopPairs; n++) (least[n], most[n]) = (Math.Min(least[n], share[n]), Math.Max(most[n], share[n]));
                }
                for (int at = 0; at < wins.Length; at++) flips += wins[at] != 0 && wins[at] != Phases ? 1 : 0;
                for (int n = 0; n < CopPairs; n++) swung += total[n] >= CopLeast && (most[n] - least[n]) * 5 >= total[n] ? 1 : 0;
                return true;
            }

            if (!Turns(true, out int cameraFlips, out int cameraSwung) || !Turns(false, out int flips, out int swung))
            {
                check.Expect(false, "coplanar: a frame was refused (logged above)");
                return;
            }
            string said = $"{flips} of {area} overlap pixels change surface over the jitter and {swung} of {CopPairs} strips swing by a "
                        + $"fifth or more with it in the viewport, {cameraFlips} and {cameraSwung} with it in the camera";
            // the camera's turn proves the scene can show the fault: without it a pass would say nothing
            check.Expect(area > CopPairs * CopLeast && cameraSwung > 0, $"coplanar: the pairs overlap and the jittered camera has them take turns: {said}");
            if (PostChain.JitterMovesViewport(vk))
                check.Expect(swung == 0 && flips * 50 < area, $"coplanar: of two surfaces in one plane the same one stays in front: {said}");
            else
                new Checker(log, "GpuGolden.Coplanar.SelfCheck").Skip($"this device keeps {vk.Caps.SubPixelBits} sub-pixel bits of a viewport, so the jitter stays in the camera: {said}");
        }
        finally
        {
            vk.Destroy(pipe); vk.Destroy(v); vk.Destroy(f); vk.Destroy(rb); vk.Destroy(dep); vk.Destroy(col);
        }
    }
}
