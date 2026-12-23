using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The water snapshot golden's fixture: a pattern drawn into the scene colour and depth (each texel's own
/// value), the snapshot taken as the live frame takes it (<see cref="VkWaterSnapshot"/>, Rust's copy and hand-over), and
/// the pair texel-fetched into a target that is read back. One frame takes both halves, draws a second pattern and takes
/// the depth alone, as a drip frame does; a second frame at another size makes the pair again.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>One run's readback: per texel the colour copy's red and green, the depth copy, and the colour copy's
    /// blue, as halves; and the side.</summary>
    internal readonly record struct WaterFixtureRead(int Side, Half[] Texels);

    /// <summary>The pattern a run draws: blue and the depth's offset, the colour's red and green and the depth's slope
    /// being the texel's place.</summary>
    internal readonly record struct WaterFixturePattern(float Blue, float DepthBias);

    [StructLayout(LayoutKind.Sequential)]
    private struct WaterFixturePush { public Vector4 K; }

    private const string WaterFixtureVs = ShaderStages.Version
        + "void main() { vec2 p = vec2((gl_VertexIndex << 1) & 2, gl_VertexIndex & 2); gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0); }\n";

    private const string WaterFixturePatternFs = ShaderStages.Version
        + "layout(push_constant) uniform CxWaterFixture { vec4 uK; };\n"
        + "layout(location = 0) out vec4 o;\n"
        + "void main() { vec2 q = gl_FragCoord.xy / uK.x; o = vec4(q, uK.y, 1.0); gl_FragDepth = q.x * 0.5 + uK.z; }\n";

    private const string WaterFixtureFetchFs = ShaderStages.Version
        + "layout(binding = 0) uniform sampler2D uCol;\n"
        + "layout(binding = 1) uniform sampler2D uDep;\n"
        + "layout(location = 0) out vec4 o;\n"
        + "void main() { ivec2 p = ivec2(gl_FragCoord.xy); vec4 c = texelFetch(uCol, p, 0);\n"
        + "  o = vec4(c.rg, texelFetch(uDep, p, 0).r, c.b); }\n";

    /// <summary>The fixture: <paramref name="both"/> and <paramref name="depthOnly"/> read in one frame at
    /// <paramref name="side"/>, then <paramref name="resized"/> in a frame at <paramref name="side2"/>. Null (with
    /// <paramref name="why"/>) when a step was refused.</summary>
    internal static (WaterFixtureRead Both, WaterFixtureRead DepthOnly, WaterFixtureRead Resized)? VkWaterFixture(
        VkBackend vk, ExtenderLog log, int side, int side2, WaterFixturePattern first, WaterFixturePattern second,
        WaterFixturePattern third, out string why)
    {
        why = "";
        if (_capturing) { why = "a capture is running"; return null; }
        ShaderId vs = default, patFs = default, fetchFs = default;
        PipelineId pat = default, fetch = default;
        SamplerId nearest = default;
        ImageId outA = default, outB = default, outC = default;
        BufferId rb = default;
        try
        {
            vs = WaterFixtureShader(vk, WaterFixtureVs, ShaderStage.Vertex, "golden water vs", ref why);
            patFs = WaterFixtureShader(vk, WaterFixturePatternFs, ShaderStage.Fragment, "golden water pattern fs", ref why);
            fetchFs = WaterFixtureShader(vk, WaterFixtureFetchFs, ShaderStage.Fragment, "golden water fetch fs", ref why);
            if (vs.IsNull || patFs.IsNull || fetchFs.IsNull) return null;
            pat = WaterFixturePipe(vk, vs, patFs, Format.D32F, "golden water pattern");
            fetch = WaterFixturePipe(vk, vs, fetchFs, Format.Unknown, "golden water fetch");
            nearest = vk.CreateSampler(new SamplerDesc(Filter.Nearest, Filter.Nearest, MipMode.None, Wrap.Clamp));
            int most = Math.Max(side, side2);
            rb = vk.CreateBuffer(new BufferDesc((long)most * most * 8 * 2, BufferUse.CopyDst, MemoryKind.Readback, "golden water read"));
            outA = WaterFixtureTarget(vk, side, "golden water both");
            outB = WaterFixtureTarget(vk, side, "golden water depth only");
            outC = WaterFixtureTarget(vk, side2, "golden water resized");
            if (pat.IsNull || fetch.IsNull || nearest.IsNull || rb.IsNull || outA.IsNull || outB.IsNull || outC.IsNull)
            {
                why = $"a fixture resource was refused ({vk.LastFault})";
                return null;
            }
            VkWaterState s = VkWaterOn(vk);

            vk.EndAliasFrame();
            if (!VkFixtureEnsure(vk, side, side, log)) { why = "the colour pass refused"; return null; }
            var cl = new CommandList("golden water frame", 1 << 14, log);
            byte both = RustHost.WaterCopyColour | RustHost.WaterCopyDepth | RustHost.WaterRead;
            WaterFixtureDraw(cl, pat, side, first);
            if (!VkWaterSnapshot(vk, cl, s, both, side, side)) { why = "the snapshot was refused"; return null; }
            WaterFixtureFetch(cl, fetch, s, nearest, outA, side);
            WaterFixtureDraw(cl, pat, side, second);
            if (!VkWaterSnapshot(vk, cl, s, RustHost.WaterCopyDepth | RustHost.WaterRead, side, side))
            { why = "the depth-only snapshot was refused"; return null; }
            WaterFixtureFetch(cl, fetch, s, nearest, outB, side);
            Half[]? a = WaterFixtureReadBack(vk, cl, rb, outA, outB, side);
            if (a == null) { why = "the first frame's readback was refused"; return null; }

            vk.EndAliasFrame();
            if (!VkFixtureEnsure(vk, side2, side2, log)) { why = "the colour pass refused the second size"; return null; }
            cl = new CommandList("golden water resized", 1 << 13, log);
            WaterFixtureDraw(cl, pat, side2, third);
            if (!VkWaterSnapshot(vk, cl, s, both, side2, side2)) { why = "the resized snapshot was refused"; return null; }
            WaterFixtureFetch(cl, fetch, s, nearest, outC, side2);
            Half[]? c = WaterFixtureReadBack(vk, cl, rb, outC, default, side2);
            if (c == null) { why = "the second frame's readback was refused"; return null; }
            int n = side * side * 4;
            return (new WaterFixtureRead(side, a[..n]), new WaterFixtureRead(side, a[n..]), new WaterFixtureRead(side2, c));
        }
        finally
        {
            vk.WaitSubmitted();
            vk.EndAliasFrame();
            VkWaterDone();
            vk.Destroy(rb); vk.Destroy(outC); vk.Destroy(outB); vk.Destroy(outA); vk.Destroy(nearest);
            vk.Destroy(fetch); vk.Destroy(pat);
            vk.Destroy(fetchFs); vk.Destroy(patFs); vk.Destroy(vs);
            _vkc.DirtyAll = true;
        }
    }

    private static ShaderId WaterFixtureShader(VkBackend vk, string src, ShaderStage stage, string label, ref string why)
    {
        byte[]? spv = VulkanToolchain.Compile(src, label, stage, out string err);
        if (spv == null) { why = $"{label} did not compile ({err})"; return default; }
        ShaderId id = vk.CreateShader(stage, spv, label);
        if (id.IsNull) why = $"{label} was refused ({vk.LastFault})";
        return id;
    }

    private static PipelineId WaterFixturePipe(VkBackend vk, ShaderId vs, ShaderId fs, Format depth, string label)
    {
        bool writes = depth != Format.Unknown;
        var d = new PipelineDesc
        {
            Vs = vs, Fs = fs, Topo = Topology.Triangles, Raster = new RasterState(CullMode.None),
            Depth = new DepthState(writes, writes, CompareOp.Always), Label = label,
        };
        d.Targets.ColorCount = 1;
        d.Targets.Colors[0] = Format.Rgba16F;
        d.Targets.Depth = depth;
        d.Targets.Samples = 1;
        return vk.CreatePipeline(in d);
    }

    private static ImageId WaterFixtureTarget(VkBackend vk, int side, string label)
        => vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, side, side, 1, 1, 1, 1,
                                        ImageUse.ColorTarget | ImageUse.CopySrc, label));

    /// <summary>The pattern into the scene colour and depth, as the frame up to the copy would leave them.</summary>
    private static void WaterFixtureDraw(CommandList cl, PipelineId pat, int side, WaterFixturePattern p)
    {
        VkColourState c = _vkc;
        ReadOnlySpan<ColorAttachment> at = [new(c.Hdr, 0, 0, LoadOp.Clear, StoreOp.Store, Vector4.Zero)];
        cl.BeginRenderPass(new RenderPassDesc(at, new DepthAttachment(c.Depth, 0, 0, LoadOp.Clear, StoreOp.Store, WorldDepth.Clear)));
        cl.SetViewport(0, 0, side, side);
        cl.SetScissor(0, 0, side, side);
        cl.SetPipeline(pat);
        var push = new WaterFixturePush { K = new Vector4(side, p.Blue, p.DepthBias, 0f) };
        cl.PushConstants(0, MemoryMarshal.AsBytes(new ReadOnlySpan<WaterFixturePush>(in push)));
        cl.Draw(3);
        cl.EndRenderPass();
        c.Snapshot.Wrote();
    }

    /// <summary>The pair texel-fetched into <paramref name="into"/>, as the water stages read it.</summary>
    private static void WaterFixtureFetch(CommandList cl, PipelineId fetch, VkWaterState s, SamplerId nearest, ImageId into, int side)
    {
        ReadOnlySpan<ColorAttachment> at = [new(into, 0, 0, LoadOp.Clear, StoreOp.Store, Vector4.Zero)];
        cl.BeginRenderPass(new RenderPassDesc(at));
        cl.SetViewport(0, 0, side, side);
        cl.SetScissor(0, 0, side, side);
        cl.SetPipeline(fetch);
        Span<ImageBinding> imgs = [new ImageBinding(0, s.Col, nearest), new ImageBinding(1, s.Dep, nearest)];
        cl.BindSet(0, new BindSet(default, default, imgs, default));
        cl.Draw(3);
        cl.EndRenderPass();
    }

    /// <summary>Up to two targets read back through <paramref name="rb"/> after <paramref name="cl"/> runs.</summary>
    private static Half[]? WaterFixtureReadBack(VkBackend vk, CommandList cl, BufferId rb, ImageId one, ImageId two, int side)
    {
        long bytes = (long)side * side * 8;
        cl.CopyImageToBuffer(new CopyToBufferCmd(one, new ImageRegion(0, 0, 0, 0), side, side, rb, 0));
        if (!two.IsNull) cl.CopyImageToBuffer(new CopyToBufferCmd(two, new ImageRegion(0, 0, 0, 0), side, side, rb, bytes));
        var raw = new byte[two.IsNull ? bytes : bytes * 2];
        if (!vk.Submit(cl) || !vk.ReadBack(rb, raw)) return null;
        return MemoryMarshal.Cast<byte, Half>(raw).ToArray();
    }
}
