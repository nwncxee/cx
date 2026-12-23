using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The particle golden's fixture: six quads drawn the way the particle pass draws its groups -- direct plain
/// batches of six vertices a quad, read from a record buffer through an order buffer, each group with its own loose
/// block, cut and cull, the class's depth, blend and layer -- through the world pass's particle kinds. A punch-through
/// group, two blended groups (the second culled) go into the scene layer, an additive group into the glow layer, and
/// every group into a velocity target tested against the scene depth; every target is read back.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The fixture frame's side, in pixels.</summary>
    internal const int PartFixtureSide = 32;

    /// <summary>One quad's record: x0..x1 in clip space (x0 past x1 winds it the other way), a band y -0.5..0.5 tall,
    /// at clip depth z; and its colour.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal readonly record struct PartFixtureRec(Vector4 Pos, Vector4 Col);

    /// <summary>The quads. The world's depth is reversed: larger is nearer.</summary>
    internal static readonly PartFixtureRec[] PartFixtureRecs =
    [
        new(new Vector4(-1f, -0.5f, 0.3f, 0f), new Vector4(1f, 0f, 0f, 1f)),
        new(new Vector4(-0.5f, 0f, 0.3f, 0f), new Vector4(0f, 1f, 0f, 0.125f)),
        new(new Vector4(-0.75f, -0.25f, 0.2f, 0f), new Vector4(0f, 0f, 1f, 0.5f)),
        new(new Vector4(0f, 0.5f, 0.2f, 0f), new Vector4(1f, 0f, 1f, 0.5f)),
        new(new Vector4(1f, 0.5f, 0.2f, 0f), new Vector4(0f, 1f, 1f, 0.5f)),
        new(new Vector4(-1f, 0f, 0.25f, 0f), new Vector4(1f, 1f, 0f, 0.5f)),
    ];

    /// <summary>The draw order: each group's quads, from its start.</summary>
    private static readonly uint[] PartFixtureOrder = [0, 1, 2, 3, 4, 5];

    /// <summary>One group: its class, its quads in the order, whether it culls back faces, and its loose block's tint.</summary>
    internal readonly record struct PartFixtureGroup(int Cls, int Start, int Parts, bool Cull, Vector4 Tint);

    /// <summary>Punch-through (a solid quad and one under the cut), a blended quad behind the solid one where they overlap,
    /// a culling blended group of two quads wound opposite ways, and an additive quad partly behind the solid one.</summary>
    internal static readonly PartFixtureGroup[] PartFixtureGroups =
    [
        new(Particles.VkPunch, 0, 2, false, Vector4.One),
        new(Particles.VkBlend, 2, 1, false, new Vector4(1f, 1f, 0.5f, 1f)),
        new(Particles.VkBlend, 3, 2, true, Vector4.One),
        new(Particles.VkAdd, 5, 1, false, Vector4.One),
    ];

    /// <summary>What one recording wrote: the HDR target's halves (one word a pixel), the scene depth, the velocity
    /// target's halves and the glow layer (one word a pixel each), and the reactive mask.</summary>
    internal sealed class PartFixtureFrame
    {
        public readonly ulong[] Hdr = new ulong[PartFixtureSide * PartFixtureSide];
        public readonly float[] Depth = new float[PartFixtureSide * PartFixtureSide];
        public readonly uint[] Vel = new uint[PartFixtureSide * PartFixtureSide], Glow = new uint[PartFixtureSide * PartFixtureSide];
        public readonly byte[] React = new byte[PartFixtureSide * PartFixtureSide];
    }

    /// <summary>The resources one recording draws with.</summary>
    private sealed class PartFixtureRes
    {
        public VkProg? P, M;
        public BufferId Recs, Idx, Rb;
        public ImageId Tex, Vel, Glow, React;
    }

    /// <summary>The fixture recorded through the world pass's particle kinds, its pipelines prewarmed as the particle
    /// pass's advance makes them. Null (with <paramref name="why"/>) when a step was refused.</summary>
    internal static PartFixtureFrame? VkPartFixture(VkBackend vk, ExtenderLog log, out string why)
    {
        why = "";
        const int n = PartFixtureSide;
        if (_capturing) { why = "a capture is running"; return null; }
        var r = new PartFixtureRes();
        try
        {
            if (!VkFixtureEnsure(vk, n, n, log)) { why = "the colour pass refused"; return null; }
            r.P = VkProgOf(vk, SlotPrograms.Pair(vk, "golden particles", PartFixtureVs, PartFixtureFs, RustHost.ProgUnits(RustHost.ProgUnitsWorld)), lit: false);
            r.M = VkProgOf(vk, SlotPrograms.Pair(vk, "golden particle velocity", PartFixtureVs, PartFixtureMotionFs, RustHost.ProgUnits(RustHost.ProgUnitsWorld)), lit: false);
            if (r.P == null || r.M == null) { why = "a fixture program was refused"; return null; }
            r.Recs = WorldFixtureBuffer(vk, MemoryMarshal.AsBytes(PartFixtureRecs.AsSpan()), BufferUse.Storage, "golden particle records");
            r.Idx = WorldFixtureBuffer(vk, MemoryMarshal.AsBytes(PartFixtureOrder.AsSpan()), BufferUse.Storage, "golden particle order");
            r.Tex = PartFixtureImage(vk, Format.Rgba8, ImageUse.Sampled, "golden particle texture");
            r.Vel = PartFixtureImage(vk, Format.Rg16F, ImageUse.CopySrc, "golden particle velocity");
            r.Glow = PartFixtureImage(vk, Format.Rgba8, ImageUse.CopySrc, "golden particle glow");
            r.React = PartFixtureImage(vk, Format.R8, ImageUse.CopySrc, "golden particle reactive");
            r.Rb = vk.CreateBuffer(new BufferDesc((long)n * n * 21, BufferUse.CopyDst, MemoryKind.Readback, "golden particle readback"));
            if (r.Recs.IsNull || r.Idx.IsNull || r.Tex.IsNull || r.Vel.IsNull || r.Glow.IsNull || r.React.IsNull || r.Rb.IsNull)
            {
                why = "a fixture resource was refused";
                return null;
            }
            var f = new PartFixtureFrame();
            var cl = new CommandList("golden particle frame", 1 << 19, log);
            if (!VkFixtureFrame(vk, cl)) { why = "the frame's uploads were refused"; return null; }
            PartFixtureClear(cl, r);
            if (!PartFixturePrewarm(vk, r)) { why = "a particle pipeline was refused"; return null; }
            if (!PartFixtureRecord(cl, r)) { why = "the recording was refused"; return null; }
            if (!PartFixtureRead(vk, cl, r, f)) { why = "the readback was refused"; return null; }
            return f;
        }
        finally
        {
            vk.WaitSubmitted();
            _vkWorld.Collecting = false;
            vk.Destroy(r.Recs); vk.Destroy(r.Idx); vk.Destroy(r.Rb);
            vk.Destroy(r.Tex); vk.Destroy(r.Vel); vk.Destroy(r.Glow); vk.Destroy(r.React);
            if (r.P != null) VkProgFree(vk, r.P);
            if (r.M != null) VkProgFree(vk, r.M);
            _vkc.DirtyAll = true;
        }
    }

    private static ImageId PartFixtureImage(VkBackend vk, Format f, ImageUse use, string label)
        => vk.CreateImage(new ImageDesc(ImageKind.Tex2D, f, PartFixtureSide, PartFixtureSide, 1, 1, 1, 1, ImageUse.ColorTarget | use, label));

    /// <summary>Every target cleared to nothing (the scene depth to the far plane), and the texture to white.</summary>
    private static void PartFixtureClear(CommandList cl, PartFixtureRes r)
    {
        VkColourState s = _vkc;
        ReadOnlySpan<ColorAttachment> scene = [new(s.Hdr, 0, 0, LoadOp.Clear, StoreOp.Store, default),
                                               new(r.React, 0, 0, LoadOp.Clear, StoreOp.Store, default)];
        cl.BeginRenderPass(new RenderPassDesc(scene, new DepthAttachment(s.Depth, 0, 0, LoadOp.Clear, StoreOp.Store, WorldDepth.Clear)));
        cl.EndRenderPass();
        ReadOnlySpan<ColorAttachment> rest = [new(r.Vel, 0, 0, LoadOp.Clear, StoreOp.Store, default),
                                              new(r.Glow, 0, 0, LoadOp.Clear, StoreOp.Store, default),
                                              new(r.Tex, 0, 0, LoadOp.Clear, StoreOp.Store, Vector4.One)];
        cl.BeginRenderPass(new RenderPassDesc(rest));
        cl.EndRenderPass();
    }

    /// <summary>Every pipeline the particle pass's advance and its velocity arm make, made for the fixture programs.</summary>
    private static bool PartFixturePrewarm(VkBackend vk, PartFixtureRes r)
    {
        foreach (int cls in (ReadOnlySpan<int>)[Particles.VkPunch, Particles.VkBlend, Particles.VkAdd])
            if (!VkWorldPlainPipeline(vk, r.P!, false, VkPartTargets(cls), VkPartBlend(cls))) return false;
        return VkWorldPlainPipeline(vk, r.M!, false, VkTargets.Velocity);
    }

    /// <summary>Group <paramref name="g"/>'s loose block (its tint) for program <paramref name="p"/> staged: its arena offset.</summary>
    private static int PartFixtureBlock(VkProg p, int g)
    {
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try { LooseBlock.Set(p.Tint, PartFixtureGroups[g].Tint); }
        finally { LooseBlock.EndCapture(); }
        return VkArena(p.Block);
    }

    /// <summary>The group's bind as the particle pass lists it: its loose block, the record and order buffers, and the
    /// texture.</summary>
    private static bool PartFixtureBind(VkProg p, PartFixtureRes r, int loose)
    {
        ReadOnlySpan<BufferBinding> storage = [new(Particles.BindRecs, r.Recs), new(Particles.BindIdx, r.Idx)];
        int slot = VkPartSlot(p, "uTex");
        ReadOnlySpan<ImageBinding> own = [new((uint)Math.Max(slot, 0), r.Tex)];
        return VkWorldOwnBind(p, loose, storage, -1, 0, slot < 0 ? default : own);
    }

    /// <summary>The fixture's two layers and its velocity, recorded as the particle pass records them.</summary>
    private static bool PartFixtureRecord(CommandList cl, PartFixtureRes r)
    {
        const int n = PartFixtureSide;
        VkColourState s = _vkc;
        var depth = new DepthAttachment(s.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear);
        for (int layer = 0; layer < 2; layer++)
        {
            bool additive = layer == 1;
            VkWorldBegin(additive ? WorldKindParticlesGlow : WorldKindParticles);
            int arena0 = s.ArenaUsed;
            bool punched = false;
            for (int g = 0; g < PartFixtureGroups.Length; g++)
            {
                PartFixtureGroup pg = PartFixtureGroups[g];
                if (Particles.VkInGlow(pg.Cls) != additive) continue;
                if (!PartFixtureBind(r.P!, r, PartFixtureBlock(r.P!, g))) return false;
                VkWorldDirect(pg.Start * 6, pg.Parts * 6, pg.Cull, VkPartDepth(pg.Cls), VkPartTargets(pg.Cls), VkPartBlend(pg.Cls), VkPartCut(pg.Cls));
                punched |= VkPartDepth(pg.Cls).Write;
            }
            ReadOnlySpan<ColorAttachment> colors = [new(additive ? r.Glow : s.Hdr, 0, 0, LoadOp.Load, StoreOp.Store, default),
                                                    new(r.React, 0, 0, LoadOp.Load, StoreOp.Store, default)];
            if (!VkWorldFlush(cl, s, arena0, colors, depth, n, n, indirect: false, phase: 0, writesDepth: punched)) return false;
        }
        VkWorldBegin(WorldKindParticleMotion);
        int at = s.ArenaUsed;
        var test = new DepthState(true, false, WorldDepth.NearerOrEqual);
        for (int g = 0; g < PartFixtureGroups.Length; g++)
        {
            PartFixtureGroup pg = PartFixtureGroups[g];
            if (!PartFixtureBind(r.M!, r, PartFixtureBlock(r.M!, g))) return false;
            VkWorldDirect(pg.Start * 6, pg.Parts * 6, pg.Cull, test, VkTargets.Velocity, 0, VkPartCut(pg.Cls));
        }
        ReadOnlySpan<ColorAttachment> vel = [new(r.Vel, 0, 0, LoadOp.Load, StoreOp.Store, default)];
        return VkWorldFlush(cl, s, at, vel, depth, n, n, indirect: false, phase: 0, writesDepth: false);
    }

    /// <summary>Every target copied out and read back into <paramref name="f"/>; the frame submitted.</summary>
    private static bool PartFixtureRead(VkBackend vk, CommandList cl, PartFixtureRes r, PartFixtureFrame f)
    {
        const int n = PartFixtureSide;
        VkColourState s = _vkc;
        long px = (long)n * n;
        cl.CopyImageToBuffer(new CopyToBufferCmd(s.Hdr, new ImageRegion(0, 0, 0, 0), n, n, r.Rb, 0));
        cl.CopyImageToBuffer(new CopyToBufferCmd(s.Depth, new ImageRegion(0, 0, 0, 0), n, n, r.Rb, px * 8));
        cl.CopyImageToBuffer(new CopyToBufferCmd(r.Vel, new ImageRegion(0, 0, 0, 0), n, n, r.Rb, px * 12));
        cl.CopyImageToBuffer(new CopyToBufferCmd(r.Glow, new ImageRegion(0, 0, 0, 0), n, n, r.Rb, px * 16));
        cl.CopyImageToBuffer(new CopyToBufferCmd(r.React, new ImageRegion(0, 0, 0, 0), n, n, r.Rb, px * 20));
        var bytes = new byte[px * 21];
        if (!vk.Submit(cl) || !vk.ReadBack(r.Rb, bytes)) return false;
        MemoryMarshal.Cast<byte, ulong>(bytes.AsSpan(0, (int)px * 8)).CopyTo(f.Hdr);
        MemoryMarshal.Cast<byte, float>(bytes.AsSpan((int)px * 8, (int)px * 4)).CopyTo(f.Depth);
        MemoryMarshal.Cast<byte, uint>(bytes.AsSpan((int)px * 12, (int)px * 4)).CopyTo(f.Vel);
        MemoryMarshal.Cast<byte, uint>(bytes.AsSpan((int)px * 16, (int)px * 4)).CopyTo(f.Glow);
        bytes.AsSpan((int)px * 20, (int)px).CopyTo(f.React);
        return true;
    }

    /// <summary>The fixture's vertex stage: the quad the order names for this vertex's sixth, its corners as a list.</summary>
    private static readonly string PartFixtureVs = ShaderStages.Version
        + $"layout(std430, binding = {Particles.BindRecs}) readonly buffer CxParticleBuf {{ vec4 fixRec[]; }};\n"
        + $"layout(std430, binding = {Particles.BindIdx}) readonly buffer CxParticleIdx {{ uint fixIdx[]; }};\n"
        + "flat out vec4 vCol;\n"
        + "void main() {\n"
        + "    uint q = fixIdx[gl_VertexID / 6];\n"
        + "    vec4 r = fixRec[q * 2u];\n"
        + "    int k = gl_VertexID % 6;\n"
        + "    float x = (k == 1 || k == 2 || k == 4) ? r.y : r.x;\n"
        + "    float y = (k == 2 || k == 4 || k == 5) ? 0.5 : -0.5;\n"
        + "    vCol = fixRec[q * 2u + 1u];\n"
        + "    gl_Position = vec4(x, y, r.z, 1.0);\n"
        + "}\n";

    /// <summary>The fixture's colour stage: the quad's colour by the group's tint and the texture, cut, and its alpha as the
    /// reactive share.</summary>
    private const string PartFixtureFs = ShaderStages.Version
        + "uniform vec4 uTint;\nuniform float uAlphaCut;\nuniform sampler2D uTex;\nflat in vec4 vCol;\nout vec4 cxOut;\n"
        + "layout(location = 1) out float fragReact;\n"
        + "void main() {\n"
        + "    vec4 c = vCol * uTint * texture(uTex, vec2(0.5));\n"
        + "    if (uAlphaCut >= 0.0 && c.a <= uAlphaCut) discard;\n"
        + "    cxOut = c;\n"
        + "    fragReact = c.a;\n"
        + "}\n";

    /// <summary>The fixture's velocity stage: the quad's red and green, cut as the colour stage cuts.</summary>
    private const string PartFixtureMotionFs = ShaderStages.Version
        + "uniform vec4 uTint;\nuniform float uAlphaCut;\nuniform sampler2D uTex;\nflat in vec4 vCol;\nout vec2 cxOut;\n"
        + "void main() {\n"
        + "    vec4 c = vCol * uTint * texture(uTex, vec2(0.5));\n"
        + "    if (uAlphaCut >= 0.0 && c.a <= uAlphaCut) discard;\n"
        + "    cxOut = c.rg;\n"
        + "}\n";
}
