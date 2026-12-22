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
        public bool SkyTried, BoltTried, Live;
        public BufferId SegBuf;
        public int UploadedGen = -1;

        // Sky / aerial stage loose uniform locations
        public int SkyInvVp = -1, SkyProj = -1, SkyEye = -1, SkyParams = -1, SkyFlashDir = -1,
                   SkyFlashCol = -1, SkyFlashTail = -1, SkyWindDrift = -1, SkyGrade = -1, SkyTone = -1, SkyMode = -1;

        // Bolt stage loose uniform locations
        public int BoltView = -1, BoltProj = -1, BoltEye = -1, BoltScreen = -1, BoltParams = -1,
                   BoltFlashCol = -1, BoltFlashTail = -1, BoltSkyGrade = -1, BoltSkyTone = -1, BoltFar = -1;

        public double DriftX, DriftY;
        public float LastTime;
    }

    private static VkStormState _vkStorm = new();

    /// <summary>The world pass's storm kinds: the clouds after the sky, the flash scatter and bolts after the halos.</summary>
    private const byte WorldKindStormSky = 25, WorldKindStorm = 26;

    /// <summary>The bolts' engine blend pair: one and one, adding.</summary>
    private const int StormBoltBlend = 19;

    /// <summary>The clouds draw over bare sky alone, tested and never written; the flash scatter over everything.</summary>
    private static readonly DepthState StormSkyDepth = new(true, false, WorldDepth.NearerOrEqual), StormAerialDepth = new(false, false);

    /// <summary>Drop compiled storm programs (their world pass pipelines go with them) on <paramref name="vk"/> while
    /// preserving the segment SSBO.</summary>
    private static void VkStormDropPrograms(VkBackend vk)
    {
        VkStormState s = _vkStorm;
        if (s.Dev != vk) return;
        VkProgFree(vk, s.SkyProg); s.SkyProg = null;
        s.SkyTried = false;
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
        Vector2 w = AreaWind();
        Vector2 wDir = w.LengthSquared() > 1e-4f ? Vector2.Normalize(w) : new Vector2(0.8f, 0.6f);
        float speed = 0.012f + 0.004f * MathF.Min(w.Length(), 6f);
        s.DriftX = (s.DriftX - wDir.X * speed * dt) % 256.0;
        s.DriftY = (s.DriftY - wDir.Y * speed * dt) % 256.0;

        StormLook look = StormLookNow(s, SkyDomeDrew);
        if (!VkStormSkyRecord(cl, s, c, c.Hdr, c.Depth, invVp, proj, viewport[2], viewport[3], in look)) return false;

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

        StormLook look = StormLookNow(s, SkyDomeDrew);
        if (!VkStormEffectsRecord(cl, s, c, c.Hdr, VkReactiveAttach(c), c.Depth, aerialOk, invVp, boltOk ? segs.Length : 0, view, proj,
                                  viewport[2], viewport[3], in look))
            return false;

        if (!s.Live)
        {
            s.Live = true;
            log.Always($"AlloyRenderer: the Vulkan thunderstorm pass is LIVE (chance {Weather.EffectiveStormChance}%, bolts {(Weather.StormBolts.V ? "on" : "off")})");
        }
        return true;
    }

    /// <summary>What one frame's storm draws read: the storm's own state (<see cref="StormLookNow"/>) or a fixture's.
    /// <see cref="Mood"/> is the strength the mood knob scales; <see cref="Graded"/> is 1 when the sky is graded raw.</summary>
    private struct StormLook
    {
        public float Mood, SkyFlash, Sheet, Time, Spread, BoltNow, Afterglow, Strength, Graded;
        public Vector3 Eye, FlashDir, FlashCol, FlashTail;
        public Vector2 Drift;
        public int Far;     // 1 under the sky engine: the bolt stands behind everything the area draws
    }

    /// <summary>The storm's state this frame, with <paramref name="s"/>'s cloud drift.</summary>
    private static StormLook StormLookNow(VkStormState s, bool skyDomeDrew) => new()
    {
        Mood = Weather.StormStrength * Weather.StormMood.V, SkyFlash = Weather.StormSkyFlashNow,
        Sheet = Weather.StormStrikeIsSheet ? 1f : 0f, Time = Weather.StormTime, Spread = Weather.StormFlashSpread,
        BoltNow = Weather.StormBoltNow, Afterglow = Weather.StormAfterglow, Strength = Weather.StormStrength,
        Graded = Post.SkyRaw.V && skyDomeDrew ? 1f : 0f, Eye = _eyePos, FlashDir = Weather.StormFlashDir,
        FlashCol = Weather.StormFlashColor, FlashTail = Weather.StormFlashTailColor, Drift = new((float)s.DriftX, (float)s.DriftY),
        Far = Weather.StormUnderSky ? 1 : 0,
    };

    /// <summary>Fixture entry for <see cref="GpuGolden"/> still-frame checks: draws steady brooding storm clouds
    /// (mode 0, depth-tested against <paramref name="depth"/>) using a Z-up view combined with the caller's jittered
    /// <paramref name="proj"/> so FSR 3.1 and TAA jitter stability over the storm sky dome is verified directly.</summary>
    internal static bool VkStormSkyFixture(VkBackend vk, CommandList cl, ImageId hdr, ImageId depth,
                                           in Matrix4x4 proj, int* viewport, ExtenderLog log)
    {
        VkColourState c = _vkc;
        VkStormState s = _vkStorm;
        if (s.Dev != vk) _vkStorm = s = new VkStormState { Dev = vk };
        if (c.Dev != vk || !VkStormEnsureSky(vk, s, log) || !Matrix4x4.Invert(StormFixtureView * proj, out Matrix4x4 invVp))
            return false;
        VkArenaRewind();
        StormLook look = StormFixtureLook with { SkyFlash = 0f, Graded = 0f };
        return VkStormSkyRecord(cl, s, c, hdr, depth, invVp, proj, viewport[2], viewport[3], in look);
    }

    /// <summary>The fixtures' camera: at the origin, looking up the Y axis and up into the sky, Z up.</summary>
    private static Matrix4x4 StormFixtureView => Matrix4x4.CreateLookAt(Vector3.Zero, new Vector3(0f, 1f, 0.9f), Vector3.UnitZ);

    /// <summary>The fixtures' storm: full mood and a full flash ahead, an incandescent bolt, steady drift.</summary>
    private static StormLook StormFixtureLook => new()
    {
        Mood = 1f, SkyFlash = 1f, Sheet = 0f, Time = 12f, Spread = 0.45f, BoltNow = 1f, Afterglow = 0f, Strength = 1f, Graded = 0f,
        Eye = Vector3.Zero, FlashDir = new(0f, 1f, 0.5f), FlashCol = new(0.88f, 0.93f, 1f), FlashTail = new(0.40f, 0.56f, 1f),
        Drift = new(0.15f, -0.08f),
    };

    /// <summary>The clouds and backlit flash (mode 0) over the bare sky of <paramref name="hdr"/>, depth-tested against
    /// <paramref name="depth"/>, recorded through the world pass's storm clouds kind. False when the uniform arena is
    /// full or the recording was refused.</summary>
    private static bool VkStormSkyRecord(CommandList cl, VkStormState s, VkColourState c, ImageId hdr, ImageId depth,
                                         in Matrix4x4 invVp, in Matrix4x4 proj, int w, int h, in StormLook look)
    {
        int arena0 = c.ArenaUsed;
        VkWorldBegin(WorldKindStormSky);
        if (!VkStormDrawSky(s, invVp, proj, mode: 0, in look))
        {
            VkWorldAbandon(arena0);
            return false;
        }
        if (_vkWorld.NBatches == 0)
        {
            VkWorldAbandon(arena0);
            return true;
        }
        ReadOnlySpan<ColorAttachment> colors = [new(hdr, 0, 0, LoadOp.Load, StoreOp.Store, default)];
        var d = new DepthAttachment(depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear);
        return VkWorldFlush(cl, c, arena0, colors, in d, w, h, indirect: false, phase: 0, writesDepth: false);
    }

    /// <summary>The aerial flash scatter (mode 1, when <paramref name="aerial"/>) and <paramref name="segs"/> bolt
    /// segments over <paramref name="hdr"/> and into the mask <paramref name="react"/>, recorded through the world pass's
    /// storm kind. False when the uniform arena is full or the recording was refused.</summary>
    private static bool VkStormEffectsRecord(CommandList cl, VkStormState s, VkColourState c, ImageId hdr, in ColorAttachment react,
                                             ImageId depth, bool aerial, in Matrix4x4 invVp, int segs, in Matrix4x4 view,
                                             in Matrix4x4 proj, int w, int h, in StormLook look)
    {
        int arena0 = c.ArenaUsed;
        VkWorldBegin(WorldKindStorm);
        if ((aerial && !VkStormDrawSky(s, invVp, proj, mode: 1, in look)) || (segs > 0 && !VkStormDrawBolts(s, view, proj, w, h, segs, in look)))
        {
            VkWorldAbandon(arena0);
            return false;
        }
        if (_vkWorld.NBatches == 0)
        {
            VkWorldAbandon(arena0);
            return true;
        }
        ReadOnlySpan<ColorAttachment> colors = [new(hdr, 0, 0, LoadOp.Load, StoreOp.Store, default), react];
        var d = new DepthAttachment(depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear);
        return VkWorldFlush(cl, c, arena0, colors, in d, w, h, indirect: false, phase: 0, writesDepth: false);
    }

    /// <summary>The full-screen triangle of the sky program in <paramref name="mode"/> joins the world pass being
    /// gathered; false only when the uniform arena is full.</summary>
    private static bool VkStormDrawSky(VkStormState s, in Matrix4x4 invVp, in Matrix4x4 proj, int mode, in StormLook look)
    {
        VkProg p = s.SkyProg!;
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
            LooseBlock.Set(s.SkyInvVp, invVp);
            LooseBlock.Set(s.SkyProj, proj);
            LooseBlock.Set(s.SkyEye, look.Eye);
            LooseBlock.Set(s.SkyParams, look.Mood, look.SkyFlash, look.Sheet, look.Time);
            LooseBlock.Set(s.SkyFlashDir, look.FlashDir.X, look.FlashDir.Y, look.FlashDir.Z, look.Spread);
            LooseBlock.Set(s.SkyFlashCol, look.FlashCol);
            LooseBlock.Set(s.SkyFlashTail, look.FlashTail);
            LooseBlock.Set(s.SkyWindDrift, look.Drift.X, look.Drift.Y);
            LooseBlock.Set(s.SkyGrade, look.Graded, Post.Exposure.V, Post.TmKnee.V, Post.AcesMix.V);
            LooseBlock.Set(s.SkyTone, Post.Tonemap.V);
            LooseBlock.Set(s.SkyMode, mode);
        }
        finally { LooseBlock.EndCapture(); }
        int loose = VkArena(p.Block);
        if (loose < 0) return false;
        if (VkWorldOwnBind(p, loose, default))
            VkWorldInstanced(0, 1, 3, mode == 0 ? StormSkyDepth : StormAerialDepth, mode == 0 ? VkTargets.StormSky : VkTargets.Storm,
                             VkWxBlend);
        return true;
    }

    /// <summary>A four-vertex strip per bolt segment joins the world pass being gathered; false only when the uniform
    /// arena is full.</summary>
    private static bool VkStormDrawBolts(VkStormState s, in Matrix4x4 view, in Matrix4x4 proj, int w, int h, int segCount,
                                         in StormLook look)
    {
        VkProg p = s.BoltProg!;
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
            LooseBlock.Set(s.BoltView, view);
            LooseBlock.Set(s.BoltProj, proj);
            LooseBlock.Set(s.BoltEye, look.Eye);
            LooseBlock.Set(s.BoltScreen, (float)w, (float)h);
            LooseBlock.Set(s.BoltParams, look.BoltNow, look.Afterglow, look.Time, look.Strength);
            LooseBlock.Set(s.BoltFlashCol, look.FlashCol);
            LooseBlock.Set(s.BoltFlashTail, look.FlashTail);
            LooseBlock.Set(s.BoltSkyGrade, look.Graded, Post.Exposure.V, Post.TmKnee.V, Post.AcesMix.V);
            LooseBlock.Set(s.BoltSkyTone, Post.Tonemap.V);
            LooseBlock.Set(s.BoltFar, look.Far);
        }
        finally { LooseBlock.EndCapture(); }
        int loose = VkArena(p.Block);
        if (loose < 0) return false;
        ReadOnlySpan<BufferBinding> segs = [new(SsboSlots.StormSegs, s.SegBuf)];
        if (VkWorldOwnBind(p, loose, segs)) VkWorldInstanced(0, segCount, 4, VkWxDepth, VkTargets.Storm, StormBoltBlend);
        return true;
    }

    private static bool VkStormEnsureSky(VkBackend vk, VkStormState s, ExtenderLog log)
    {
        if (s.SkyTried) return s.SkyProg != null;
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

        // the clouds' pipeline over the sky, the flash scatter's over the scene and the mask
        if (!VkWorldPlainPipeline(vk, p, true, VkTargets.StormSky, VkWxBlend) || !VkWorldPlainPipeline(vk, p, true, VkTargets.Storm, VkWxBlend))
        {
            VkProgFree(vk, p);
            return null;
        }
        return p;
    }

    private static bool VkStormEnsureBolt(VkBackend vk, VkStormState s, ExtenderLog log)
    {
        if (s.BoltTried) return s.BoltProg != null && !s.SegBuf.IsNull;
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
            s.BoltFar = LooseBlock.Loc("uBoltFar");
        });
        if (!VkWorldPlainPipeline(vk, p, true, VkTargets.Storm, StormBoltBlend)) { VkProgFree(vk, p); return null; }
        return p;
    }
}
