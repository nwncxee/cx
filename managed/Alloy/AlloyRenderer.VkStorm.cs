using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Thunderstorm visuals on Vulkan, split into two passes to match the frame's transparency and reflection order:
/// 1) <see cref="VkStormSkyPass"/> runs right after <c>VkRecordSky</c> (before <c>SkyFogVk</c>, blended/OIT, water
///    reflections, air, beams, particles and halos), hardware depth-tested at <c>WorldDepth.Clear</c> with zero
///    depth copy, painting rolling storm anvil clouds and backlit sheet lightning onto bare sky.
/// 2) <see cref="VkStormEffectsPass"/> runs after halos (only when a lightning flash or 3D bolt is active),
///    compositing distant aerial flash scatter, reactive-mask writes for sky/world flashes, and 3D forked bolts.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    private sealed class VkStormState
    {
        public VkBackend? Dev;
        public VkProg? SkyProg, BoltProg;
        public PipelineId SkyPipe, SkyAerialPipe, BoltPipe;
        public bool SkyTried, BoltTried, Live;
        public BufferId SegBuf;
        public int UploadedGen = -1;
        public CommandList? Side;

        // Sky / aerial stage loose uniform locations
        public int SkyInvVp = -1, SkyProj = -1, SkyEye = -1, SkyParams = -1, SkyFlashDir = -1,
                   SkyFlashCol = -1, SkyFlashTail = -1, SkyWindDrift = -1, SkyGrade = -1, SkyTone = -1, SkyMode = -1;

        // Bolt stage loose uniform locations
        public int BoltView = -1, BoltProj = -1, BoltEye = -1, BoltScreen = -1, BoltParams = -1,
                   BoltFlashCol = -1, BoltFlashTail = -1, BoltSkyGrade = -1, BoltSkyTone = -1;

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
        vk.Destroy(s.SkyAerialPipe); s.SkyAerialPipe = default;
        VkProgFree(vk, s.SkyProg); s.SkyProg = null;
        s.SkyTried = false;
        vk.Destroy(s.BoltPipe); s.BoltPipe = default;
        VkProgFree(vk, s.BoltProg); s.BoltProg = null;
        s.BoltTried = false;
        s.Live = false;
    }

    /// <summary>Pass 1 (right after <c>VkRecordSky</c>): draws brooding storm anvil clouds and backlit sheet lightning
    /// onto bare sky pixels via hardware depth test at <c>WorldDepth.Clear</c>, with no depth copy. False only when the
    /// uniform arena is full.</summary>
    private static bool VkStormSkyPass(VkBackend vk, CommandList cl, VkColourState c, in Matrix4x4 vp, in Matrix4x4 proj,
                                       int* viewport, ExtenderLog log)
    {
        VkStormState s = _vkStorm;
        if (s.Dev != vk) _vkStorm = s = new VkStormState { Dev = vk };
        if (_capturing || !Weather.StormSkyActive) return true;
        if (!VkStormEnsureSky(vk, s, log)) return true;
        if (!Matrix4x4.Invert(vp, out Matrix4x4 invVp)) return true;

        // Advance cloud-deck UV drift along the area wind
        float now = Weather.StormTime;
        float dt = now >= s.LastTime ? MathF.Min(now - s.LastTime, 0.1f) : 0f;
        s.LastTime = now;
        Vector2 w = Weather.ApplyStormWind(AreaWind());
        Vector2 wDir = w.LengthSquared() > 1e-4f ? Vector2.Normalize(w) : new Vector2(0.8f, 0.6f);
        float speed = 0.014f + 0.018f * Weather.StormSquall;
        s.DriftX = (s.DriftX - wDir.X * speed * dt) % 256.0;
        s.DriftY = (s.DriftY - wDir.Y * speed * dt) % 256.0;

        CommandList side = s.Side ??= new CommandList("vulkan storm", 1 << 12, log);
        side.Reset();
        int arena0 = c.ArenaUsed;
        side.SetViewport(0, 0, viewport[2], viewport[3]);

        if (!VkStormDrawSky(side, s, c, invVp, proj, mode: 0, SkyDomeDrew)) return false;

        ReadOnlySpan<ColorAttachment> colors = [new(c.Hdr, 0, 0, LoadOp.Load, StoreOp.Store, default)];
        VkFlushPass(cl, side, arena0, new RenderPassDesc(colors, new DepthAttachment(c.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear)),
                    writesDepth: false);

        if (!s.Live)
        {
            s.Live = true;
            log.Always($"AlloyRenderer: the Vulkan thunderstorm pass is LIVE (chance {Weather.EffectiveStormChance}%, bolts {(Weather.StormBolts.V ? "on" : "off")})");
        }
        return true;
    }

    /// <summary>Pass 2 (right after halos): draws distant aerial flash scatter + sky/world flash reactive weights and
    /// 3D depth-tested forked lightning bolts. Completely skipped between strikes. False only when the uniform arena is full.</summary>
    private static bool VkStormEffectsPass(VkBackend vk, CommandList cl, VkColourState c, in Matrix4x4 vp, in Matrix4x4 view,
                                           in Matrix4x4 proj, int* viewport, ExtenderLog log)
    {
        VkStormState s = _vkStorm;
        if (s.Dev != vk) _vkStorm = s = new VkStormState { Dev = vk };
        bool wantAerial = Weather.StormAerialActive;
        bool wantBolts = Weather.StormBoltsActive;
        if (_capturing || c.DepthRead.IsNull || (!wantAerial && !wantBolts)) return true;

        Matrix4x4 invVp = default;
        bool aerialOk = wantAerial && VkStormEnsureSky(vk, s, log) && Matrix4x4.Invert(vp, out invVp);
        bool boltOk = wantBolts && VkStormEnsureBolt(vk, s, log);
        if (!aerialOk && !boltOk) return true;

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

        if (aerialOk && !VkStormDrawSky(side, s, c, invVp, proj, mode: 1, SkyDomeDrew)) return false;
        if (boltOk && segs.Length > 0 && !VkStormDrawBolts(side, s, c, view, proj, viewport, segs.Length, SkyDomeDrew)) return false;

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

    /// <summary>Fixture entry for <see cref="GpuGolden"/> still-frame checks: draws steady brooding storm clouds
    /// (mode 0, depth-tested against <paramref name="depth"/>) using a Z-up view combined with the caller's jittered
    /// <paramref name="proj"/> so FSR 3.1 and TAA jitter stability over the storm sky dome is verified directly.</summary>
    internal static bool VkStormSkyFixture(VkBackend vk, CommandList cl, ImageId hdr, ImageId depth,
                                           in Matrix4x4 proj, int* viewport, ExtenderLog log)
    {
        VkColourState c = _vkc;
        VkStormState s = _vkStorm;
        if (s.Dev != vk) _vkStorm = s = new VkStormState { Dev = vk };
        Matrix4x4 stormView = Matrix4x4.CreateLookAt(Vector3.Zero, new Vector3(0f, 1f, 0.9f), Vector3.UnitZ);
        if (c.Dev != vk || !VkStormEnsureSky(vk, s, log) || !Matrix4x4.Invert(stormView * proj, out Matrix4x4 invVp))
            return false;
        VkArenaRewind();
        VkProg p = s.SkyProg!;
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
            LooseBlock.Set(s.SkyInvVp, invVp);
            LooseBlock.Set(s.SkyProj, proj);
            LooseBlock.Set(s.SkyEye, Vector3.Zero);
            LooseBlock.Set(s.SkyParams, 1f, 0f, 0f, 12f);
            LooseBlock.Set(s.SkyFlashDir, 0f, 1f, 0.5f, 0.45f);
            LooseBlock.Set(s.SkyFlashCol, new Vector3(0.88f, 0.93f, 1f));
            LooseBlock.Set(s.SkyFlashTail, new Vector3(0.40f, 0.56f, 1f));
            LooseBlock.Set(s.SkyWindDrift, 0.15f, -0.08f);
            LooseBlock.Set(s.SkyGrade, 0f, Post.Exposure.V, Post.TmKnee.V, Post.AcesMix.V);
            LooseBlock.Set(s.SkyTone, Post.Tonemap.V);
            LooseBlock.Set(s.SkyMode, 0);
        }
        finally { LooseBlock.EndCapture(); }
        int loose = VkArena(p.Block);
        if (loose < 0) return false;
        CommandList side = s.Side ??= new CommandList("vulkan storm", 1 << 12, log);
        side.Reset();
        side.SetViewport(0, 0, viewport[2], viewport[3]);
        side.SetPipeline(s.SkyPipe);
        VkBindSet(side, p, c, loose, -1, c.Slots, 0);
        side.Draw(3, 1, 0, 0);
        ReadOnlySpan<ColorAttachment> colors = [new(hdr, 0, 0, LoadOp.Load, StoreOp.Store, default)];
        VkFlushPass(cl, side, 0, new RenderPassDesc(colors, new DepthAttachment(depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear)),
                    writesDepth: false);
        return true;
    }

    private static bool VkStormDrawSky(CommandList side, VkStormState s, VkColourState c, in Matrix4x4 invVp, in Matrix4x4 proj,
                                       int mode, bool skyDomeDrew)
    {
        VkProg p = s.SkyProg!;
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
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
            LooseBlock.Set(s.SkyGrade, Post.SkyRaw.V && skyDomeDrew ? 1f : 0f, Post.Exposure.V, Post.TmKnee.V, Post.AcesMix.V);
            LooseBlock.Set(s.SkyTone, Post.Tonemap.V);
            LooseBlock.Set(s.SkyMode, mode);
        }
        finally { LooseBlock.EndCapture(); }
        int loose = VkArena(p.Block);
        if (loose < 0) return false;
        side.SetPipeline(mode == 0 ? s.SkyPipe : s.SkyAerialPipe);
        VkBindSet(side, p, c, loose, -1, c.Slots, 0);
        side.Draw(3, 1, 0, 0);
        return true;
    }

    private static bool VkStormDrawBolts(CommandList side, VkStormState s, VkColourState c, in Matrix4x4 view, in Matrix4x4 proj,
                                         int* viewport, int segCount, bool skyDomeDrew)
    {
        VkProg p = s.BoltProg!;
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
            LooseBlock.Set(s.BoltView, view);
            LooseBlock.Set(s.BoltProj, proj);
            LooseBlock.Set(s.BoltEye, _eyePos);
            LooseBlock.Set(s.BoltScreen, (float)viewport[2], (float)viewport[3]);
            LooseBlock.Set(s.BoltParams, Weather.StormBoltNow, Weather.StormAfterglow,
                           Weather.StormTime, Weather.StormStrength);
            LooseBlock.Set(s.BoltFlashCol, Weather.StormFlashColor);
            LooseBlock.Set(s.BoltFlashTail, Weather.StormFlashTailColor);
            LooseBlock.Set(s.BoltSkyGrade, Post.SkyRaw.V && skyDomeDrew ? 1f : 0f, Post.Exposure.V, Post.TmKnee.V, Post.AcesMix.V);
            LooseBlock.Set(s.BoltSkyTone, Post.Tonemap.V);
        }
        finally { LooseBlock.EndCapture(); }
        int loose = VkArena(p.Block);
        if (loose < 0) return false;
        side.SetPipeline(s.BoltPipe);
        ReadOnlySpan<BufferBinding> segs = [new(SsboSlots.StormSegs, s.SegBuf)];
        VkBindSet(side, p, c, loose, -1, c.Slots, 0, default, segs);
        side.Draw(4, segCount, 0, 0);
        return true;
    }

    private static bool VkStormEnsureSky(VkBackend vk, VkStormState s, ExtenderLog log)
    {
        if (s.SkyTried) return s.SkyProg != null && !s.SkyPipe.IsNull && !s.SkyAerialPipe.IsNull;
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
            s.SkyGrade = LooseBlock.Loc("uSkyGrade");
            s.SkyTone = LooseBlock.Loc("uSkyTone");
            s.SkyMode = LooseBlock.Loc("uStormMode");
        });

        // Pipeline 1: sky-only cloud & backlit flash pass (1 target, hardware depth-tested at WorldDepth.Clear)
        var dSky = new PipelineDesc
        {
            Vs = p.Vs, Fs = p.Fs, Topo = Topology.Triangles,
            Raster = new RasterState(CullMode.None),
            Depth = new DepthState(true, false, WorldDepth.NearerOrEqual),
            Label = "vk storm sky",
        };
        dSky.Targets.ColorCount = 1;
        dSky.Targets.Colors[0] = Format.Rgba16F;
        dSky.Targets.Depth = Format.D32F;
        dSky.Targets.Samples = 1;
        dSky.Blend[0] = new AttachmentBlend(true, BlendFactor.One, BlendFactor.OneMinusSrcAlpha, BlendFactor.Zero, BlendFactor.One);
        s.SkyPipe = vk.CreatePipeline(in dSky);
        if (s.SkyPipe.IsNull) { VkProgFree(vk, p); return null; }

        // Pipeline 2: post-effects aerial flash scatter + reactive writes (2 targets, no depth test)
        var dAir = new PipelineDesc
        {
            Vs = p.Vs, Fs = p.Fs, Topo = Topology.Triangles,
            Raster = new RasterState(CullMode.None),
            Depth = new DepthState(false, false),
            Label = "vk storm aerial",
        };
        dAir.Targets.ColorCount = 2;
        dAir.Targets.Colors[0] = Format.Rgba16F;
        dAir.Targets.Colors[1] = Format.R8;
        dAir.Targets.Depth = Format.D32F;
        dAir.Targets.Samples = 1;
        dAir.Blend[0] = new AttachmentBlend(true, BlendFactor.One, BlendFactor.OneMinusSrcAlpha, BlendFactor.Zero, BlendFactor.One);
        dAir.Blend[1] = ReactiveBlend(p);
        s.SkyAerialPipe = vk.CreatePipeline(in dAir);
        if (s.SkyAerialPipe.IsNull) { vk.Destroy(s.SkyPipe); s.SkyPipe = default; VkProgFree(vk, p); return null; }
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
            s.BoltSkyGrade = LooseBlock.Loc("uSkyGrade");
            s.BoltSkyTone = LooseBlock.Loc("uSkyTone");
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
