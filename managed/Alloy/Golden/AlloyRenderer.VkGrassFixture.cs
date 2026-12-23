using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The grass golden's fixture: four quads drawn the way the grass draws its blades and cards -- plain batches,
/// no vertex input, each its own command of one command buffer and its own loose block -- through the world pass's
/// grass kinds. Two blade strips and two overlapping card lists go into the colour pass (the cards' prepass, the
/// blades, then the cards' blended fringe over the prepassed core), all four into a sun cascade layer, and all four
/// into a velocity target tested against the colour pass's depth; every target is read back.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The fixture frame's side, in pixels.</summary>
    internal const int GrassFixtureSide = 32;

    /// <summary>The cascade layer the casts go into, of two.</summary>
    internal const int GrassFixtureLayer = 1;

    /// <summary>One quad: x0..x1 in clip space, a band y -0.5..0.5 tall, at clip depth z, a blade strip or a card list,
    /// in its own colour.</summary>
    internal readonly record struct GrassFixtureQuad(float X0, float X1, float Z, bool Strip, Vector4 Tint);

    /// <summary>The blades (0, 1) side by side, then two half-transparent cards overlapping on x 0.25..0.75, the second
    /// nearer. The world's depth is reversed: larger is nearer.</summary>
    internal static readonly GrassFixtureQuad[] GrassFixturePlan =
    [
        new(-1f, -0.5f, 0.1f, true, new Vector4(1f, 0f, 0f, 1f)), new(-0.5f, 0f, 0.2f, true, new Vector4(0f, 1f, 0f, 1f)),
        new(0f, 0.75f, 0.4f, false, new Vector4(0f, 0f, 1f, 0.5f)), new(0.25f, 1f, 0.6f, false, new Vector4(1f, 1f, 0f, 0.5f)),
    ];

    /// <summary>One quad's command, a <c>VkDrawIndirectCommand</c>: its vertices from <paramref name="First"/>, one instance.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private readonly record struct GrassFixtureCmd(uint Verts, uint Insts, uint First, uint FirstInst);

    /// <summary>What one recording wrote: the HDR target's halves (one word a pixel), the scene depth, the cascade
    /// layer's depth and the velocity target's halves (one word a pixel).</summary>
    internal sealed class GrassFixtureFrame
    {
        public readonly ulong[] Hdr = new ulong[GrassFixtureSide * GrassFixtureSide];
        public readonly float[] Depth = new float[GrassFixtureSide * GrassFixtureSide], Cast = new float[GrassFixtureSide * GrassFixtureSide];
        public readonly uint[] Vel = new uint[GrassFixtureSide * GrassFixtureSide];
    }

    /// <summary>The fixture recorded through the world pass's grass kinds, its pipelines prewarmed as the grass's advance
    /// makes them. Null (with <paramref name="why"/>) when a step was refused.</summary>
    internal static GrassFixtureFrame? VkGrassFixture(VkBackend vk, ExtenderLog log, out string why)
    {
        why = "";
        const int side = GrassFixtureSide;
        if (_capturing) { why = "a capture is running"; return null; }
        VkProg? p = null;
        BufferId cmd = default, rb = default;
        ImageId cast = default, vel = default;
        try
        {
            if (!VkFixtureEnsure(vk, side, side, log)) { why = "the colour pass refused"; return null; }
            p = VkProgOf(vk, SlotPrograms.Pair(vk, "golden grass", GrassFixtureVs(), GrassFixtureFs, new Dictionary<string, uint>()), lit: false);
            if (p == null) { why = "the fixture program was refused"; return null; }
            var cmds = new GrassFixtureCmd[GrassFixturePlan.Length];
            uint first = 0;
            for (int d = 0; d < GrassFixturePlan.Length; d++)
            {
                uint n = GrassFixturePlan[d].Strip ? 4u : 6u;
                cmds[d] = new GrassFixtureCmd(n, 1, first, 0);
                first += n;
            }
            cmd = WorldFixtureBuffer(vk, MemoryMarshal.AsBytes(cmds.AsSpan()), BufferUse.Storage | BufferUse.Indirect, "golden grass commands");
            cast = vk.CreateImage(new ImageDesc(ImageKind.Tex2DArray, Format.D32F, side, side, 1, 1, 2, 1, ImageUse.DepthTarget | ImageUse.CopySrc,
                                                "golden grass cascades"));
            vel = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg16F, side, side, 1, 1, 1, 1, ImageUse.ColorTarget | ImageUse.CopySrc,
                                               "golden grass velocity"));
            rb = vk.CreateBuffer(new BufferDesc((long)side * side * 20, BufferUse.CopyDst, MemoryKind.Readback, "golden grass readback"));
            if (cmd.IsNull || cast.IsNull || vel.IsNull || rb.IsNull) { why = "a fixture resource was refused"; return null; }
            if (!GrassFixturePrewarm(vk, p)) { why = "a grass pipeline was refused"; return null; }
            var f = new GrassFixtureFrame();
            if (!GrassFixtureFrameRecord(vk, p, f, cmd, cast, vel, rb, log)) { why = "the recording was refused"; return null; }
            return f;
        }
        finally
        {
            vk.WaitSubmitted();
            _vkWorld.Collecting = false;
            vk.Destroy(cmd); vk.Destroy(rb); vk.Destroy(cast); vk.Destroy(vel);
            if (p != null) VkProgFree(vk, p);
            _vkc.DirtyAll = true;
        }
    }

    /// <summary>Every pipeline the grass's advance makes, made for the fixture program.</summary>
    private static bool GrassFixturePrewarm(VkBackend vk, VkProg p)
    {
        foreach (bool strip in (ReadOnlySpan<bool>)[false, true])
            foreach (VkTargets t in (ReadOnlySpan<VkTargets>)[VkTargets.Forward, VkTargets.Cast, VkTargets.Velocity])
                if (!VkWorldPlainPipeline(vk, p, strip, t)) return false;
        return VkWorldPlainPipeline(vk, p, false, VkTargets.ForwardDepth) && VkWorldPlainPipeline(vk, p, false, VkTargets.Forward, GrassFringe);
    }

    /// <summary>Quad <paramref name="d"/>'s loose block (its colour) staged: its arena offset.</summary>
    private static int GrassFixtureBlock(VkProg p, int d)
    {
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try { LooseBlock.Set(p.Tint, GrassFixturePlan[d].Tint); }
        finally { LooseBlock.EndCapture(); }
        return VkArena(p.Block);
    }

    /// <summary>The fixture's three passes and its readbacks, into <paramref name="f"/>.</summary>
    private static bool GrassFixtureFrameRecord(VkBackend vk, VkProg p, GrassFixtureFrame f, BufferId cmd, ImageId cast, ImageId vel,
                                                BufferId rb, ExtenderLog log)
    {
        const int side = GrassFixtureSide;
        VkColourState s = _vkc;
        var cl = new CommandList("golden grass frame", 1 << 19, log);
        if (!VkFixtureFrame(vk, cl)) return false;
        ReadOnlySpan<ColorAttachment> hdr = [new(s.Hdr, 0, 0, LoadOp.Clear, StoreOp.Store, default)];
        cl.BeginRenderPass(new RenderPassDesc(hdr, new DepthAttachment(s.Depth, 0, 0, LoadOp.Clear, StoreOp.Store, WorldDepth.Clear)));
        cl.EndRenderPass();
        ReadOnlySpan<ColorAttachment> velClear = [new(vel, 0, 0, LoadOp.Clear, StoreOp.Store, default)];
        cl.BeginRenderPass(new RenderPassDesc(velClear));
        cl.EndRenderPass();
        cl.BeginRenderPass(new RenderPassDesc(default, new DepthAttachment(cast, 0, GrassFixtureLayer, LoadOp.Clear, StoreOp.Store, GlDepth.Clear)));
        cl.EndRenderPass();

        ReadOnlySpan<ColorAttachment> colors = [new(s.Hdr, 0, 0, LoadOp.Load, StoreOp.Store, default)];
        var sceneDepth = new DepthAttachment(s.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear);
        ReadOnlySpan<int> blades = [0, 1], cards = [2, 3], all = [0, 1, 2, 3];
        var pre = new DepthState(true, true, WorldDepth.Nearer);
        var bladeDepth = new DepthState(true, true, WorldDepth.NearerOrEqual);
        var fringe = new DepthState(true, false, WorldDepth.NearerOrEqual);
        var castDepth = new DepthState(true, true, GlDepth.NearerOrEqual);
        ReadOnlySpan<ColorAttachment> velAt = [new(vel, 0, 0, LoadOp.Load, StoreOp.Store, default)];
        // the colour pass as the grass records it: the cards' prepass, the blades, then the cards' fringe over the core
        VkWorldBegin(WorldKindGrass);
        int arena0 = s.ArenaUsed;
        GrassFixtureBatches(p, cards, VkTargets.ForwardDepth, 0, pre);
        GrassFixtureBatches(p, blades, VkTargets.Forward, 0, bladeDepth);
        GrassFixtureBatches(p, cards, VkTargets.Forward, GrassFringe, fringe);
        if (!VkWorldFlush(cl, s, arena0, colors, sceneDepth, side, side, indirect: false, phase: 0, commands: cmd)) return false;
        VkWorldBegin(WorldKindGrassCast);
        arena0 = s.ArenaUsed;
        GrassFixtureBatches(p, all, VkTargets.Cast, 0, castDepth);
        if (!VkWorldFlush(cl, s, arena0, default, new DepthAttachment(cast, 0, GrassFixtureLayer, LoadOp.Load, StoreOp.Store, GlDepth.Clear),
                          side, side, indirect: false, phase: 0, commands: cmd)) return false;
        VkWorldBegin(WorldKindGrassMotion);
        arena0 = s.ArenaUsed;
        GrassFixtureBatches(p, all, VkTargets.Velocity, 0, fringe);
        if (!VkWorldFlush(cl, s, arena0, velAt, sceneDepth, side, side, indirect: false, phase: 0, writesDepth: false, commands: cmd))
            return false;
        long px = (long)side * side;
        cl.CopyImageToBuffer(new CopyToBufferCmd(s.Hdr, new ImageRegion(0, 0, 0, 0), side, side, rb, 0));
        cl.CopyImageToBuffer(new CopyToBufferCmd(s.Depth, new ImageRegion(0, 0, 0, 0), side, side, rb, px * 8));
        cl.CopyImageToBuffer(new CopyToBufferCmd(cast, new ImageRegion(0, 0, 0, GrassFixtureLayer), side, side, rb, px * 12));
        cl.CopyImageToBuffer(new CopyToBufferCmd(vel, new ImageRegion(0, 0, 0, 0), side, side, rb, px * 16));
        var bytes = new byte[px * 20];
        if (!vk.Submit(cl) || !vk.ReadBack(rb, bytes)) return false;
        MemoryMarshal.Cast<byte, ulong>(bytes.AsSpan(0, (int)px * 8)).CopyTo(f.Hdr);
        MemoryMarshal.Cast<byte, float>(bytes.AsSpan((int)px * 8, (int)px * 4)).CopyTo(f.Depth);
        MemoryMarshal.Cast<byte, float>(bytes.AsSpan((int)px * 12, (int)px * 4)).CopyTo(f.Cast);
        MemoryMarshal.Cast<byte, uint>(bytes.AsSpan((int)px * 16, (int)px * 4)).CopyTo(f.Vel);
        return true;
    }

    /// <summary>Quads <paramref name="ds"/> as plain batches of the pass being gathered, as the grass adds its draws.</summary>
    private static void GrassFixtureBatches(VkProg p, ReadOnlySpan<int> ds, VkTargets targets, int blend, DepthState depth)
    {
        foreach (int d in ds)
            if (VkWorldOwnBind(p, GrassFixtureBlock(p, d), default))
                VkWorldPlain(d, GrassFixturePlan[d].Strip, depth, targets, blend);
    }

    /// <summary>The fixture's vertex stage: every quad's corners in command order, a strip's four or a list's six.</summary>
    private static string GrassFixtureVs()
    {
        var at = new List<string>();
        foreach (GrassFixtureQuad q in GrassFixturePlan)
        {
            ReadOnlySpan<(float, float)> corners = q.Strip
                ? [(q.X0, -0.5f), (q.X1, -0.5f), (q.X0, 0.5f), (q.X1, 0.5f)]
                : [(q.X0, -0.5f), (q.X1, -0.5f), (q.X1, 0.5f), (q.X0, -0.5f), (q.X1, 0.5f), (q.X0, 0.5f)];
            foreach ((float x, float y) in corners) at.Add($"vec3({G(x)}, {G(y)}, {G(q.Z)})");
        }
        return ShaderStages.Version + $"const vec3 cxPos[{at.Count}] = vec3[]({string.Join(", ", at)});\n"
             + "void main() { gl_Position = vec4(cxPos[gl_VertexID], 1.0); }\n";
    }

    private static string G(float v) => v.ToString("0.0###", System.Globalization.CultureInfo.InvariantCulture);

    /// <summary>The fixture's fragment stage: the quad's colour.</summary>
    private const string GrassFixtureFs = ShaderStages.Version + "uniform vec4 uTint;\nout vec4 cxOut;\nvoid main() { cxOut = uTint; }\n";
}
