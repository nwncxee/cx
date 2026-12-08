using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Thunderstorm visuals on Vulkan: brooding storm anvil clouds and backlit sheet lightning across the sky dome,
/// subtle distant aerial flash scatter, and 3D hardware-rasterized forked lightning bolts depth-tested against
/// world geometry into the linear HDR target (so HDR bloom and ACES tonemapping grade them naturally).
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    private sealed class VkStormState
    {
        public VkBackend? Dev;
        public VkProg? SkyProg, BoltProg;
        public PipelineId SkyPipe, BoltPipe;
        public bool SkyTried, BoltTried, Live;
        public BufferId SegBuf;
        public int UploadedGen = -1;
        public CommandList? Side;

        // Sky stage loose uniform locations
        public int SkyInvVp = -1, SkyProj = -1, SkyEye = -1, SkyParams = -1, SkyFlashDir = -1,
                   SkyFlashCol = -1, SkyFlashTail = -1, SkyWindDrift = -1, SkyViz = -1;

        // Bolt stage loose uniform locations
        public int BoltView = -1, BoltProj = -1, BoltEye = -1, BoltScreen = -1, BoltParams = -1,
                   BoltFlashCol = -1, BoltFlashTail = -1, BoltViz = -1;

        public double DriftX, DriftY;
        public float LastTime;
    }

    private static VkStormState _vkStorm = new();

    /// <summary>Drop compiled storm programs and pipelines on <paramref name="vk"/> while preserving the segment SSBO.</summary>
    private static void VkStormDropPrograms(VkBackend vk)
    {
        VkStormState s = _vkStorm;
        if (s.Dev != vk) return;
        vk.Destroy(s.SkyPipe); s.SkyPipe = default;
        VkProgFree(vk, s.SkyProg); s.SkyProg = null;
        s.SkyTried = false;
        vk.Destroy(s.BoltPipe); s.BoltPipe = default;
        VkProgFree(vk, s.BoltProg); s.BoltProg = null;
        s.BoltTried = false;
        s.Live = false;
    }

    /// <summary>Renders storm clouds, backlit sheet lightning and 3D forked lightning bolts into <paramref name="cl"/>.
    /// False only when the frame uniform arena is full.</summary>
    private static bool VkStormPass(VkBackend vk, CommandList cl, VkColourState c, in Matrix4x4 vp, in Matrix4x4 view,
                                    in Matrix4x4 proj, int* viewport, float near, float far, ExtenderLog log)
    {
        VkStormState s = _vkStorm;
        if (s.Dev != vk) _vkStorm = s = new VkStormState { Dev = vk };
        if (_capturing || c.DepthRead.IsNull || !Weather.StormVisualActive) return true;

        bool skyOk = VkStormEnsureSky(vk, s, log);
        bool wantBolts = Weather.StormBoltsActive;
        bool boltOk = wantBolts && VkStormEnsureBolt(vk, s, log);
        if (!skyOk && !boltOk) return true;

        if (!Matrix4x4.Invert(vp, out Matrix4x4 invVp)) skyOk = false;
        if (!skyOk && !boltOk) return true;

        // Advance cloud-deck UV drift along the area wind
        float now = Weather.StormTime;
        float dt = now >= s.LastTime ? MathF.Min(now - s.LastTime, 0.1f) : 0f;
        s.LastTime = now;
        Vector2 w = Weather.ApplyStormWind(AreaWind());
        Vector2 wDir = w.LengthSquared() > 1e-4f ? Vector2.Normalize(w) : new Vector2(0.8f, 0.6f);
        float speed = 0.014f + 0.018f * Weather.StormSquall;
        s.DriftX = (s.DriftX - wDir.X * speed * dt) % 256.0;
        s.DriftY = (s.DriftY - wDir.Y * speed * dt) % 256.0;

        ReadOnlySpan<StormSegRec> segs = boltOk ? Weather.StormSegments : default;
        if (boltOk && segs.Length > 0 && s.UploadedGen != Weather.StormSegGen)
        {
            cl.UpdateBuffer(s.SegBuf, 0, MemoryMarshal.AsBytes(segs));
            s.UploadedGen = Weather.StormSegGen;
        }

        VkCopyDepth(cl, c);
        cl.ReadImages([c.DepthRead]);

        CommandList side = s.Side ??= new CommandList("vulkan storm", 1 << 12, log);
        side.Reset();
        int arena0 = c.ArenaUsed;
        side.SetViewport(0, 0, viewport[2], viewport[3]);

        if (skyOk && !VkStormDrawSky(side, s, c, invVp, proj, viewport, near, far)) return false;
        if (boltOk && segs.Length > 0 && !VkStormDrawBolts(side, s, c, view, proj, viewport, near, far, segs.Length)) return false;

        ReadOnlySpan<ColorAttachment> colors = [new(c.Hdr, 0, 0, LoadOp.Load, StoreOp.Store, default), VkReactiveAttach(c)];
        VkFlushPass(cl, side, arena0, new RenderPassDesc(colors, new DepthAttachment(c.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear)),
                    writesDepth: false);

        if (!s.Live)
        {
            s.Live = true;
            log.Always($"AlloyRenderer: the Vulkan thunderstorm pass is LIVE (chance {Weather.EffectiveStormChance}%, bolts {(Weather.StormBolts.V ? "on" : "off")})");
        }
        return true;
    }

    private static bool VkStormDrawSky(CommandList side, VkStormState s, VkColourState c, in Matrix4x4 invVp, in Matrix4x4 proj,
                                       int* viewport, float near, float far)
    {
        VkProg p = s.SkyProg!;
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
            BindPass(p.L.CubeCount, viewport, near, far);
            LooseBlock.Set(s.SkyInvVp, invVp);
            LooseBlock.Set(s.SkyProj, proj);
            LooseBlock.Set(s.SkyEye, _eyePos);
            LooseBlock.Set(s.SkyParams, Weather.StormStrength * Weather.StormMood.V, Weather.StormSkyFlashNow,
                           Weather.StormStrikeIsSheet ? 1f : 0f, Weather.StormTime);
            Vector3 fd = Weather.StormFlashDir;
            LooseBlock.Set(s.SkyFlashDir, fd.X, fd.Y, fd.Z, Weather.StormFlashSpread);
            LooseBlock.Set(s.SkyFlashCol, Weather.StormFlashColor);
            LooseBlock.Set(s.SkyFlashTail, Weather.StormFlashTailColor);
            LooseBlock.Set(s.SkyWindDrift, (float)s.DriftX, (float)s.DriftY);
            LooseBlock.Set(s.SkyViz, 0);
        }
        finally { LooseBlock.EndCapture(); }
        int loose = VkArena(p.Block), pass = VkArenaPass();
        if (loose < 0 || pass < 0) return false;
        side.SetPipeline(s.SkyPipe);
        VkBindSet(side, p, c, loose, pass, c.Slots, 0);
        side.Draw(3, 1, 0, 0);
        return true;
    }

    private static bool VkStormDrawBolts(CommandList side, VkStormState s, VkColourState c, in Matrix4x4 view, in Matrix4x4 proj,
                                         int* viewport, float near, float far, int segCount)
    {
        VkProg p = s.BoltProg!;
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
            BindPass(p.L.CubeCount, viewport, near, far);
            LooseBlock.Set(s.BoltView, view);
            LooseBlock.Set(s.BoltProj, proj);
            LooseBlock.Set(s.BoltEye, _eyePos);
            LooseBlock.Set(s.BoltScreen, (float)viewport[2], (float)viewport[3]);
            LooseBlock.Set(s.BoltParams, Weather.StormBoltNow, Weather.StormAfterglow,
                           Weather.StormTime, Weather.StormStrength);
            LooseBlock.Set(s.BoltFlashCol, Weather.StormFlashColor);
            LooseBlock.Set(s.BoltFlashTail, Weather.StormFlashTailColor);
            LooseBlock.Set(s.BoltViz, 0);
        }
        finally { LooseBlock.EndCapture(); }
        int loose = VkArena(p.Block), pass = VkArenaPass();
        if (loose < 0 || pass < 0) return false;
        side.SetPipeline(s.BoltPipe);
        ReadOnlySpan<BufferBinding> segs = [new(SsboSlots.StormSegs, s.SegBuf)];
        VkBindSet(side, p, c, loose, pass, c.Slots, 0, default, segs);
        side.Draw(4, segCount, 0, 0);
        return true;
    }

    private static bool VkStormEnsureSky(VkBackend vk, VkStormState s, ExtenderLog log)
    {
        if (s.SkyTried) return s.SkyProg != null && !s.SkyPipe.IsNull;
        s.SkyTried = true;
        string vs = ShaderStages.Source(PostChain.ShdPostVs);
        string fs = ShaderResource.Override(Weather.ShdStormSkyFs, log) is { } ov
            ? ShaderSource.Content(ov, log) : ShaderStages.Source(Weather.ShdStormSkyFs);
        string efs = ShaderStages.Source(Weather.ShdStormSkyFs);
        VkProg? p = BuildStormSkyProg(vk, s, vs, fs, log);
        if (p == null && fs != efs)
        {
            log.Always("AlloyRenderer: storm sky shader override did not build (logged above) -- falling back to embedded");
            NotePassShaderFallback("storm sky");
            p = BuildStormSkyProg(vk, s, vs, efs, log);
        }
        s.SkyProg = p;
        if (p == null)
            log.Always("AlloyRenderer: the Vulkan storm sky program was REFUSED (logged above) -- no storm cloud flashes this session");
        return p != null;
    }

    private static VkProg? BuildStormSkyProg(VkBackend vk, VkStormState s, string vs, string fs, ExtenderLog log)
    {
        VkProgramText t = WorldDepth.Translate(ShaderResource.Tokens(vs), ShaderResource.Tokens(fs), VkPrograms.Units);
        VkProg? p = VkBuild(vk, t, "vk storm sky", lit: false, log);
        if (p == null) return null;
        LooseBlock.Resolve(p.Names, () =>
        {
            s.SkyInvVp = LooseBlock.Loc("uStormInvVp");
            s.SkyProj = LooseBlock.Loc("uProj");
            s.SkyEye = LooseBlock.Loc("uEyePos");
            s.SkyParams = LooseBlock.Loc("uStormParams");
            s.SkyFlashDir = LooseBlock.Loc("uFlashDir");
            s.SkyFlashCol = LooseBlock.Loc("uFlashColor");
            s.SkyFlashTail = LooseBlock.Loc("uFlashTail");
            s.SkyWindDrift = LooseBlock.Loc("uWindDrift");
            s.SkyViz = LooseBlock.Loc("uViz");
        });
        var d = new PipelineDesc
        {
            Vs = p.Vs, Fs = p.Fs, Topo = Topology.Triangles,
            Raster = new RasterState(CullMode.None),
            Depth = new DepthState(false, false),
            Label = "vk storm sky",
        };
        d.Targets.ColorCount = 2;
        d.Targets.Colors[0] = Format.Rgba16F;
        d.Targets.Colors[1] = Format.R8;
        d.Targets.Depth = Format.D32F;
        d.Targets.Samples = 1;
        d.Blend[0] = new AttachmentBlend(true, BlendFactor.One, BlendFactor.OneMinusSrcAlpha, BlendFactor.Zero, BlendFactor.One);
        d.Blend[1] = ReactiveBlend(p);
        s.SkyPipe = vk.CreatePipeline(in d);
        if (s.SkyPipe.IsNull) { VkProgFree(vk, p); return null; }
        return p;
    }

    private static bool VkStormEnsureBolt(VkBackend vk, VkStormState s, ExtenderLog log)
    {
        if (s.BoltTried) return s.BoltProg != null && !s.BoltPipe.IsNull && !s.SegBuf.IsNull;
        s.BoltTried = true;
        if (s.SegBuf.IsNull)
            s.SegBuf = vk.CreateBuffer(new BufferDesc((long)Weather.MaxStormSegs * sizeof(StormSegRec),
                                                      BufferUse.Storage | BufferUse.CopyDst, MemoryKind.Device, "vk storm bolts"));
        if (s.SegBuf.IsNull)
        {
            log.Always("AlloyRenderer: the Vulkan storm bolt buffer was REFUSED (logged above) -- no 3D lightning bolts this session");
            return false;
        }
        ShaderTexts.Pair(Weather.ShdStormVs, ShaderStages.Source(Weather.ShdStormVs),
                         Weather.ShdStormFs, ShaderStages.Source(Weather.ShdStormFs), log, "Storm bolts",
                         out string vs, out string fs);
        string evs = ShaderStages.Source(Weather.ShdStormVs), efs = ShaderStages.Source(Weather.ShdStormFs);
        VkProg? p = BuildStormBoltProg(vk, s, vs, fs, log);
        if (p == null && (vs != evs || fs != efs))
        {
            log.Always("AlloyRenderer: storm bolt shader override did not build (logged above) -- falling back to embedded");
            NotePassShaderFallback("storm bolts");
            p = BuildStormBoltProg(vk, s, evs, efs, log);
        }
        s.BoltProg = p;
        if (p == null)
            log.Always("AlloyRenderer: the Vulkan storm bolt program was REFUSED (logged above) -- no 3D lightning bolts this session");
        return p != null;
    }

    private static VkProg? BuildStormBoltProg(VkBackend vk, VkStormState s, string vs, string fs, ExtenderLog log)
    {
        VkProgramText t = WorldDepth.Translate(ShaderResource.Tokens(vs), ShaderResource.Tokens(fs), VkPrograms.Units);
        VkProg? p = VkBuild(vk, t, "vk storm bolts", lit: false, log);
        if (p == null) return null;
        LooseBlock.Resolve(p.Names, () =>
        {
            s.BoltView = LooseBlock.Loc("uView");
            s.BoltProj = LooseBlock.Loc("uProj");
            s.BoltEye = LooseBlock.Loc("uEyePos");
            s.BoltScreen = LooseBlock.Loc("uScreen");
            s.BoltParams = LooseBlock.Loc("uStormBolt");
            s.BoltFlashCol = LooseBlock.Loc("uFlashColor");
            s.BoltFlashTail = LooseBlock.Loc("uFlashTail");
            s.BoltViz = LooseBlock.Loc("uViz");
        });
        var d = new PipelineDesc
        {
            Vs = p.Vs, Fs = p.Fs, Topo = Topology.TriangleStrip,
            Raster = new RasterState(CullMode.None),
            Depth = VkWxDepth,
            Label = "vk storm bolts",
        };
        d.Targets.ColorCount = 2;
        d.Targets.Colors[0] = Format.Rgba16F;
        d.Targets.Colors[1] = Format.R8;
        d.Targets.Depth = Format.D32F;
        d.Targets.Samples = 1;
        d.Blend[0] = new AttachmentBlend(true, BlendFactor.One, BlendFactor.One, BlendFactor.Zero, BlendFactor.One);
        d.Blend[1] = ReactiveBlend(p);
        s.BoltPipe = vk.CreatePipeline(in d);
        if (s.BoltPipe.IsNull) { VkProgFree(vk, p); return null; }
        return p;
    }
}
