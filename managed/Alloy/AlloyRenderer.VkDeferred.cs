using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The deferred path's two compute dispatches on Vulkan (ADR 0029): <see cref="DeferredShadows"/>'s per-pixel
/// visibility record, then <see cref="DeferredLights"/>'s walk, which adds every point light's diffuse, specular
/// and film terms into the Vulkan scene colour as a storage image. The same stages GL compiles, translated by
/// <see cref="VkGlsl.TranslateCompute"/>; the light records are the rig's own fill, mirrored into a Vulkan buffer.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>One translated compute stage: its pipeline, the declarations the host binds, and its loose block
    /// with the locations the per-frame fill writes through.</summary>
    private sealed class VkDefStage
    {
        public PipelineId Pipe;
        /// <summary>A supplied shader may write every pixel regardless of who reads it.</summary>
        public bool External;
        public VkOpaque[] Opaques = [];
        public VkDefBindPlan? Plan;
        public LooseBlock.Member[] Members = [];
        public Dictionary<string, int> Names = new();
        public byte[] Block = [];
        public VkDefLoc L;
    }

    /// <summary>Where each loose term this path's stages read sits in its own block, resolved once at build: the
    /// shared lighting libraries' four, the shadow record writer's five, and the froxel build's own.</summary>
    private struct VkDefLoc
    {
        public int Cubes, Material, LightOcc, LmMovers, Rect, InvVp, Proj, ShSize, ShRes, Tiles;
        public int View, Grid, ProjXY, Z, LightCount, Reach, LightFloor, LightFar, BinCap, Atten, Hot, Rel, Pad, Tally, DynPage, WalkCount, SlotLight, MoverOccOn, LightVolMap, VolLive;
        /// <summary>The scene fog's terms, and the sun shadow's volume switch: the air's march fogs and shades its steps.</summary>
        public FeatLoc Feat;
        public int SunMedia;
        /// <summary>Terms read by <c>cx_oitfol_cs</c>: sky view, rain wetness, light volume live count, and display-blend mode.</summary>
        public int SkyVp, SkyTerm, Weather, WeatherLook, CoverVp, CoverLayer, WxEdge, WxMapXf, WxMapP, DisplayBlend, LightVolLive;
    }

    /// <summary>The deferred path's resources on one device, replaced whole with the device.</summary>
    private sealed class VkDeferredState
    {
        public VkBackend? Dev;
        public bool Failed, Live;
        /// <summary>This frame's walk wrote <see cref="LightRec"/>.</summary>
        public bool Wrote;
        /// <summary>The shipped walk, the film pass, the record writer, the walk's in-loop-tap variant --
        /// built on the first frame an "every light" escape asks for it (<c>shadow.cap 0</c>) -- the mover debt pass,
        /// and the dedicated deferred sun pass.</summary>
        public VkDefStage? Walk, Film, Shadow, InLoop, Debt, Sun;
        /// <summary>The dry/rain G-buffer program compiled without inline sun shadows (<see cref="VkPrograms.Id.LitDeferredNoSun"/>)
        /// and the <c>CX_SUN_SOFT</c>-stripped G-buffer program (<see cref="VkPrograms.Id.LitDeferredNoSoft"/>), each paired
        /// with the base <see cref="VkPrograms.Id.LitDeferred"/> instance it was derived from so shader/content reloads invalidate it.</summary>
        public VkProg? SunGbuf, SunGbufBase, NoSoftGbuf, NoSoftGbufBase;
        /// <summary>True on the current frame when <see cref="Sun"/> must run, when G-buffer binds <see cref="SunGbuf"/>,
        /// or when G-buffer binds <see cref="NoSoftGbuf"/>.</summary>
        public bool SunActive, SunGbufActive, NoSoftGbufActive;
        public bool SunFailed, SunGbufFailed, NoSoftGbufFailed;
        /// <summary>The light record index of the static light in each cube slot, -1 for none: the mover debt's <c>uSlotLight</c>.</summary>
        public readonly float[] SlotLight = new float[CasterPass.MaxCubes];
        public bool InLoopFailed;
        /// <summary>The walk and film pass with wave lockstep, built the first frame <c>light.deferredwave 1</c> asks for
        /// them on a device whose subgroups offer ballot.</summary>
        public VkDefStage? Wave, WaveFilm;
        public bool WaveFailed;
        /// <summary>The light records this frame, the counters both dispatches add to, and <see cref="DeferredBlock"/>.</summary>
        public BufferId Lights, Stats, Block;
        public long LightCap;
        public int LightGen = -1, LightLen = -1;
        /// <summary>The host copy of <see cref="Stats"/> a sampled frame lands in, and the sample in flight (0 = none).</summary>
        public BufferId StatsRead;
        public int StatsGen, Frames;
        /// <summary>The last sample's walk: deferred pixels lit, list entries they walked, the most one pixel walked.</summary>
        public uint WalkPx, WalkSum, WalkMax;
        /// <summary>The walk runs without wave lockstep on this device, and cx.log has said so.</summary>
        public bool WaveNoted;
        /// <summary>The light record the walk writes, and the visibility record's two lanes.</summary>
        public ImageId LightRec, ShVis, ShKey, MoverOcc;
        /// <summary>A valid storage binding for the embedded walk when no batch needs its record.</summary>
        public ImageId UnusedRecord;
        public int W, H, ShW, ShH, OccW, OccH;
        public DeferredBlock Blk;
    }

    private static VkDeferredState _vkdef = new();

    /// <summary>Destroy one compute stage's pipeline and clear its slot.</summary>
    private static void VkDefStageFree(VkBackend vk, ref VkDefStage? st)
    {
        if (st == null) return;
        vk.Destroy(st.Pipe);
        st = null;
    }

    /// <summary>Drop every compiled deferred compute stage on <paramref name="vk"/> while preserving stats/uniform buffers and images.</summary>
    private static void VkDefDropPrograms(VkBackend vk)
    {
        VkDeferredState d = _vkdef;
        if (d.Dev != vk) return;
        VkDefStageFree(vk, ref d.Shadow);
        VkDefStageFree(vk, ref d.Walk);
        VkDefStageFree(vk, ref d.Film);
        VkDefStageFree(vk, ref d.Debt);
        VkDefStageFree(vk, ref d.Sun);
        VkDefStageFree(vk, ref d.InLoop);
        VkDefStageFree(vk, ref d.Wave);
        VkDefStageFree(vk, ref d.WaveFilm);
        VkProgFree(vk, d.SunGbuf);
        VkProgFree(vk, d.NoSoftGbuf);
        d.SunGbuf = null;
        d.SunGbufBase = null;
        d.NoSoftGbuf = null;
        d.NoSoftGbufBase = null;
        d.SunActive = false;
        d.SunGbufActive = false;
        d.NoSoftGbufActive = false;
        d.SunFailed = false;
        d.SunGbufFailed = false;
        d.NoSoftGbufFailed = false;
        d.InLoopFailed = false;
        d.WaveFailed = false;
        d.Failed = false;
    }

    /// <summary>This frame's light records on the device, for the froxel build that reads the same buffer.</summary>
    private static BufferId VkDeferredLights() => _vkdef.Lights;

    /// <summary>Invocations per group per axis, each stage's own <c>local_size</c>.</summary>
    private const int VkDefGroup = 16, VkShGroup = 8;
    /// <summary>The code in a light record's last float at and past which the light is static.</summary>
    private const int StaticLightMin = 128;

    /// <summary>One light record as the stage reads <c>uLights</c>: position and reach, then colour and code.</summary>
    private readonly struct VkLightRecord
    {
        public readonly Vector4 PosReach, ColourCode;
    }

    /// <summary>The counters' words, as <c>cx_deferred_cs</c> lays them out: four overflow and miss counts, the four an
    /// older walk's census adds to, then the period line's three.</summary>
    private const int VkDefStatsWords = 12;
    /// <summary>Where the period line's three sit: pixels the walk lit, the entries they walked, the most one walked.</summary>
    private const int VkDefWalkWord = 8;
    /// <summary>Frames between two sampled frames of the counters.</summary>
    private const int VkDefStatsPeriod = 300;
    /// <summary>The define that compiles the walk's wave lockstep (L1), on a device whose subgroups offer ballot.</summary>
    private const string VkDefWave = "CX_WALK_WAVE 1";

    /// <summary>The two dispatches into <paramref name="cl"/>, between the colour pass and the blended one -- the
    /// frame-order place GL runs them. <paramref name="vp"/> is the view-projection the prepass rasterised with
    /// (every world position is reconstructed from its inverse) and <paramref name="slots"/> the draw order the
    /// colour pass drew from, which is how a G-buffer record index resolves to its draw.</summary>
    internal static void VkDeferred(VkBackend vk, CommandList cl, in Matrix4x4 vp, in Matrix4x4 view,
                                    in Matrix4x4 proj, int* viewport, float near, float far, BufferId slots,
                                    ExtenderLog log)
    {
        VkDeferredState d = _vkdef;
        if (d.Dev != vk) _vkdef = d = new VkDeferredState { Dev = vk };
        VkColourState s = _vkc;
        d.Wrote = false;
        // the blended stage reads the volume only on a frame whose walk below did
        VkLightVolUnwalked();
        int w = viewport[2], h = viewport[3];
        // GbufWritten is this frame's own verdict on light.deferred, the viz modes and the projection: with no
        // G-buffer there is nothing for the walk to shade
        if (d.Failed || !s.GbufWritten || w <= 0 || h <= 0) return;
        if (!Matrix4x4.Invert(vp, out Matrix4x4 invVp) || !Matrix4x4.Invert(view, out Matrix4x4 camToWorld)) return;
        Vector3 eye = camToWorld.Translation;
        int div = Math.Max(Shadows.DeferredRes.V, 1);
        int rw = (w + div - 1) / div, rh = (h + div - 1) / div;
        if (!VkDefEnsure(vk, cl, log)) return;
        (VkDefStage shipped, VkDefStage? filmSt) = VkDefPick(vk, log);
        bool film = Weather.Film && filmSt != null;
        VkDefStage walk = VkDefWalk(vk, shipped, log);

        ReadOnlySpan<byte> rig = MemoryMarshal.AsBytes(AlloyLights.Staged);
        if (!VkDefLights(vk, cl, rig, AlloyLights.UploadGen, log)) return;

        // one frame in VkDefStatsPeriod counts from zero and is copied out for the period line
        bool sample = ++d.Frames % VkDefStatsPeriod == 0 && d.StatsGen == 0;
        bool debt = VkDefSlotLights(rig);
        int lights = AlloyLights.UploadedLights;
        int shadowLights = AlloyLights.UploadedCubeLights;
        // the baked tile lights' records sit at the back: the walk stops before them and samples their volume, where the
        // stage (an older override may not) reads one and walks tile lists, which are cut at the count
        bool table = !VkClusterCounts.IsNull, fillVol = false;
        RustLightVolumeOut v = AlloyLights.Volume;
        bool vol = walk.L.LightVolMap >= 0 && VkDefTiles(Lighting.DeferredTiles.V, table, v.Live) != 0
                && VkLightVolReady(vk, in v, log, out fillVol);
        if (vol) lights = v.Live;
        bool sunDef = d.SunActive && d.Sun != null;
        bool anyPoint = NeedsSurfaceRecords(lights, debt, film, vol);
        bool anyDef = anyPoint || sunDef;
        if (!anyDef)
        {
            if (sample) d.WalkPx = d.WalkSum = d.WalkMax = 0;
            return;
        }
        bool shadowOn = anyPoint && shadowLights > 0 && CasterPass.CubesFresh && CasterPass.CubeCount > 0 && AlloyLights.ShadowCap > 0f && AlloyLights.ShadowPerPixel > 0f;
        bool record = anyPoint && FullLightRecord(VkNeedsDecalRecord, walk.External, film && filmSt!.External, w, h);
        if (anyPoint && !VkDefTargets(vk, w, h, rw, rh, record, shadowOn, debt, log)) return;
        ImageId lightRecord = record ? d.LightRec : d.UnusedRecord;
        int shRes = shadowOn ? div : 0;
        int tiles = VkDefTiles(Lighting.DeferredTiles.V, table, lights);
        int shadowTiles = VkDefTiles(Lighting.DeferredTiles.V, table, shadowLights);
        int arena0 = s.ArenaUsed, pass = -1, looseSh = 0, looseWalk = 0, looseFilm = 0, looseDebt = 0, looseVol = 0, looseSun = 0;
        if (shadowOn && !VkDefBlocks(d.Shadow!, true, viewport, near, far, in invVp, in proj, in view, rw, rh, div, shadowLights, shadowTiles, out looseSh, ref pass)
            || (anyPoint && debt) && !VkDefBlocks(d.Debt!, false, viewport, near, far, in invVp, in proj, in view, rw, rh, shRes, lights, tiles, out looseDebt, ref pass)
            || sunDef && !VkDefBlocks(d.Sun!, false, viewport, near, far, in invVp, in proj, in view, rw, rh, shRes, lights, tiles, out looseSun, ref pass, sunMedia: 0f)
            || anyPoint && !VkDefBlocks(walk, false, viewport, near, far, in invVp, in proj, in view, rw, rh, shRes, lights, tiles, out looseWalk, ref pass, sample, moverOccOn: debt, lightVol: vol ? VkLightVolMap(in v) : default, cutLights: vol)
            || (anyPoint && film) && !VkDefBlocks(filmSt!, false, viewport, near, far, in invVp, in proj, in view, rw, rh, shRes, lights, tiles, out looseFilm, ref pass, cutLights: vol)
            || (anyPoint && fillVol) && !VkLightVolBlocks(in v, viewport, near, far, out looseVol, ref pass))
            return;

        ref DeferredBlock b = ref d.Blk;
        b.Rect = new Int4(viewport[0], viewport[1], w, h);
        b.InvVp = invVp;
        b.Proj = proj;
        b.View = view;
        b.EyePos = eye;
        // light.deferredtiles: each tile's list gathered off the froxel table by default, each pixel's own froxel
        // list when the knob says 0 -- and a frame with no table tests every light per tile instead
        b.LightCount = lights;
        b.Tiles = tiles;
        b.ShSize = new Int2(rw, rh);
        b.ShRes = shRes;
        Span<byte> blk = stackalloc byte[Std140.BlockBytes<DeferredBlock>()];
        blk.Clear();
        MemoryMarshal.Write(blk, in b);
        cl.UpdateBuffer(d.Block, 0, blk);
        int len = (s.ArenaUsed - arena0 + 3) & ~3;
        if (len > 0) cl.UpdateBuffer(s.Arena, arena0, s.ArenaBytes.AsSpan(arena0, Math.Min(len, ArenaCap - arena0)));

        if (anyDef)
        {
            if (sunDef)
            {
                cl.BeginLabel("deferred sun"u8);
                cl.SetPipeline(d.Sun!.Pipe);
                VkDefBindSet(cl, d.Sun, s.Hdr, default, looseSun, pass, slots);
                cl.Dispatch((w + VkDefGroup - 1) / VkDefGroup, (h + VkDefGroup - 1) / VkDefGroup);
                cl.EndLabel();
            }
            if (anyPoint)
            {
                if (sample) cl.ZeroBuffer(d.Stats);
                if (fillVol) VkLightVolFill(cl, in v, looseVol, pass, slots, log);
                if (shadowOn)
                {
                    cl.BeginLabel("def shadow"u8);
                    cl.SetPipeline(d.Shadow!.Pipe);
                    VkDefBindSet(cl, d.Shadow, d.ShVis, d.ShKey, looseSh, pass, slots);
                    cl.Dispatch((rw + VkShGroup - 1) / VkShGroup, (rh + VkShGroup - 1) / VkShGroup);
                    cl.EndLabel();
                }
                if (debt)
                {
                    // Run ahead of walk alongside shadow record so walk folds half-res occlusion directly into HDR + LightRec.
                    cl.BeginLabel("def debt"u8);
                    cl.SetPipeline(d.Debt!.Pipe);
                    VkDefBindSet(cl, d.Debt, d.MoverOcc, default, looseDebt, pass, slots);
                    cl.Dispatch(((w + 1) / 2 + VkDefGroup - 1) / VkDefGroup, ((h + 1) / 2 + VkDefGroup - 1) / VkDefGroup);
                    cl.EndLabel();
                }
                cl.BeginLabel("def walk"u8);
                cl.SetPipeline(walk.Pipe);
                VkDefBindSet(cl, walk, s.Hdr, lightRecord, looseWalk, pass, slots, shadowOn: shadowOn, moverOccOn: debt,
                             lightVol: vol ? _vkLightVol.Image : default);
                cl.Dispatch((w + VkDefGroup - 1) / VkDefGroup, (h + VkDefGroup - 1) / VkDefGroup);
                cl.EndLabel();
                if (vol) VkLightVolWalked(in v);
                d.Wrote = record;
                if (film)
                {
                    // the film's highlights on top: a linear term of the same pixel, so a second read-modify-write is exact
                    cl.BeginLabel("def film"u8);
                    cl.SetPipeline(filmSt!.Pipe);
                    VkDefBindSet(cl, filmSt, s.Hdr, lightRecord, looseFilm, pass, slots, shadowOn: false);
                    cl.Dispatch((w + VkDefGroup - 1) / VkDefGroup, (h + VkDefGroup - 1) / VkDefGroup);
                    cl.EndLabel();
                }
                if (sample)
                {
                    cl.CopyBuffer(new CopyBufferCmd(d.Stats, 0, d.StatsRead, 0, VkDefStatsWords * sizeof(uint)));
                    d.StatsGen = d.Frames;
                    cl.WhenDone(VkDefStatsLanded, d.StatsGen);
                }
                if (!d.Live)
                {
                    d.Live = true;
                    int cubes = CasterPass.CubesFresh ? CasterPass.CubeCount : 0;
                    log.Always($"AlloyRenderer: the Vulkan deferred path is LIVE -- {b.LightCount} point lights walked "
                             + (b.Tiles == 0 ? "off each pixel's froxel list" : "off each tile's list")
                             + $" over the G-buffer, visibility record {rw}x{rh}" + (film ? ", film highlights on top" : "")
                             + (cubes > 0 ? $"; {cubes} shadow cube(s) on the record's lanes"
                                          : "; no cube map was baked for this frame, so every light here is unshadowed"));
                }
            }
            else if (sample)
            {
                d.WalkPx = d.WalkSum = d.WalkMax = 0;
            }
        }
    }

    /// <summary>The walk and film pass this frame: the shipped pair, or the pair with wave lockstep while
    /// <c>light.deferredwave</c> is 1 on a device that has ballot -- the A/B for how the walk scales in a crowded area.</summary>
    private static (VkDefStage Walk, VkDefStage? Film) VkDefPick(VkBackend vk, ExtenderLog log)
    {
        VkDeferredState d = _vkdef;
        if (!vk.WaveOps || !Lighting.DeferredWave.V || d.WaveFailed) return (d.Walk!, d.Film);
        if (d.Wave == null)
        {
            d.Wave = VkDefBuild(vk, DeferredLights.ShdCs, VkDefWave, "vk deferred walk with wave lockstep", log);
            d.WaveFilm = VkDefBuild(vk, DeferredLights.ShdCs, "CX_FILM_PASS 1\n" + VkDefWave, "vk deferred film with wave lockstep", log);
            if (d.Wave == null || d.WaveFilm == null)
            {
                VkDefStageFree(vk, ref d.Wave);
                VkDefStageFree(vk, ref d.WaveFilm);
                d.WaveFailed = true;
                log.Always("AlloyRenderer: the Vulkan deferred walk with wave lockstep did not build (logged above) -- "
                         + "light.deferredwave 1 keeps the shipped walk");
                return (d.Walk!, d.Film);
            }
        }
        return (d.Wave, d.WaveFilm);
    }

    /// <summary>The walk this frame binds: the in-loop-tap variant while an "every light" escape is on
    /// (<c>shadow.cap 0</c>, <c>shadow.perpixel 0</c>), else <paramref name="shipped"/>, whose loop has no tap.</summary>
    private static VkDefStage VkDefWalk(VkBackend vk, VkDefStage shipped, ExtenderLog log)
    {
        VkDeferredState d = _vkdef;
        if (AlloyLights.ShadowCap > 0f && AlloyLights.ShadowPerPixel > 0f) return shipped;
        if (d.InLoop == null && !d.InLoopFailed)
        {
            d.InLoop = VkDefBuild(vk, DeferredLights.ShdCs, "CX_SH_INLOOP 1", "vk deferred in-loop taps", log);
            if (d.InLoop == null)
            {
                d.InLoopFailed = true;
                log.Always("AlloyRenderer: the Vulkan deferred in-loop-tap variant did not build (logged above) -- "
                         + "shadow.cap 0 / shadow.perpixel 0 keep the record's four-light budget instead of tapping every light");
            }
        }
        return d.InLoop ?? shipped;
    }

    /// <summary>The walk's list source: 1 each tile's list gathered off the froxel table, 2 every light of the area tested
    /// per tile on a frame with no table, 0 each pixel's own froxel list -- <c>light.deferredtiles</c> off, or an area
    /// with more lights than the tile's bitmasks span.</summary>
    internal static int VkDefTiles(bool tiles, bool table, int lights)
        => lights > DeferredLights.TileLights ? 0 : !table ? 2 : tiles ? 1 : 0;

    /// <summary><paramref name="define"/> with the walk's wave lockstep added where <paramref name="vk"/> runs it.</summary>
    private static string? VkDefWaveOr(VkBackend vk, string? define)
        => !vk.WaveOps ? define : define == null ? VkDefWave : define + "\n" + VkDefWave;

    /// <summary>The one cx.log line a device without wave operations gets, the first time; null after it, and on a device with them.</summary>
    internal static string? VkDefWaveNote(bool waveOps, ref bool noted)
    {
        if (waveOps || noted) return null;
        noted = true;
        return "AlloyRenderer: this device's subgroups offer no ballot -- the deferred walk runs without wave lockstep, "
             + "each pixel reading its own copy of every light record";
    }

    /// <summary><see cref="VkDefStatsLanded"/>, made once: a sampled frame allocates no delegate.</summary>
    private static readonly Action<int, bool> VkDefStatsLanded = OnVkDefStats;

    /// <summary>Sample <paramref name="gen"/>'s counters landed: the walk's three become the period line's.</summary>
    private static void OnVkDefStats(int gen, bool ran)
    {
        VkDeferredState d = _vkdef;
        if (d.StatsGen != gen) return;
        d.StatsGen = 0;
        Span<uint> words = stackalloc uint[VkDefStatsWords];
        if (!ran || d.Dev == null || !d.Dev.ReadMapped(d.StatsRead, 0, MemoryMarshal.AsBytes(words))) return;
        d.WalkPx = words[VkDefWalkWord];
        d.WalkSum = words[VkDefWalkWord + 1];
        d.WalkMax = words[VkDefWalkWord + 2];
    }

    /// <summary>The period line's lights per pixel, off the last sampled frame.</summary>
    internal static string VkDefWalked() => DeferredLights.WalkedText(_vkdef.WalkPx, _vkdef.WalkSum, _vkdef.WalkMax);

    /// <summary>The device's stages and buffers. False (the path stood down, loudly) when one was
    /// refused: a deferred frame with no walk would leave every twin-drawn surface unlit by its point lights.</summary>
    private static bool VkDefEnsure(VkBackend vk, CommandList cl, ExtenderLog log)
    {
        VkDeferredState d = _vkdef;
        if (d.Shadow == null)
        {
            d.Shadow = VkDefBuild(vk, DeferredShadows.ShdCs, VkDefWaveOr(vk, null), "vk deferred shadow record", log);
            d.Walk = VkDefBuild(vk, DeferredLights.ShdCs, null, "vk deferred walk", log);
            d.Film = VkDefBuild(vk, DeferredLights.ShdCs, "CX_FILM_PASS 1", "vk deferred film", log);
            d.Debt = VkDefBuild(vk, MoverDebt.ShdCs, VkDefWaveOr(vk, null), "vk mover debt", log);
            if (VkDefWaveNote(vk.WaveOps, ref d.WaveNoted) is { } note) log.Always(note);
            bool zeroStats = d.Stats.IsNull;
            if (d.Stats.IsNull)
                d.Stats = vk.CreateBuffer(new BufferDesc(VkDefStatsWords * sizeof(uint), BufferUse.Storage | BufferUse.CopySrc,
                                                         MemoryKind.Device, "vk deferred stats"));
            if (d.StatsRead.IsNull)
                d.StatsRead = vk.CreateBuffer(new BufferDesc(VkDefStatsWords * sizeof(uint), BufferUse.CopyDst,
                                                             MemoryKind.Readback, "vk deferred stats readback"));
            if (d.Block.IsNull)
                d.Block = vk.CreateBuffer(new BufferDesc(Std140.BlockBytes<DeferredBlock>(), BufferUse.Uniform,
                                                         MemoryKind.Upload, "vk deferred block"));
            if (d.Shadow == null || d.Walk == null || d.Film == null || d.Debt == null || d.Stats.IsNull || d.StatsRead.IsNull || d.Block.IsNull)
            {
                VkDefDropPrograms(vk);
                d.Failed = true;
                log.Always("AlloyRenderer: the Vulkan deferred path did NOT build (logged above) -- the frame's twins "
                         + "keep their ambient and sun terms and no point light reaches them");
                return false;
            }
            if (zeroStats) cl.ZeroBuffer(d.Stats);
        }
        return true;
    }

    /// <summary>Ensure <see cref="VkDeferredState.Block"/> exists on <paramref name="vk"/> without building the
    /// opaque deferred stages (used by <see cref="VkOitFoliageLight"/> when <c>light.deferred 0</c>).</summary>
    private static bool VkDefEnsureBlock(VkBackend vk)
    {
        VkDeferredState d = _vkdef;
        if (d.Dev != vk) _vkdef = d = new VkDeferredState { Dev = vk };
        if (d.Block.IsNull)
            d.Block = vk.CreateBuffer(new BufferDesc(Std140.BlockBytes<DeferredBlock>(), BufferUse.Uniform,
                                                     MemoryKind.Upload, "vk deferred block"));
        return !d.Block.IsNull;
    }

    /// <summary>Ensure a lazy G-buffer variant (<see cref="VkPrograms.Id.LitDeferredNoSun"/> or
    /// <see cref="VkPrograms.Id.LitDeferredNoSoft"/>) matches the current <see cref="VkPrograms.Id.LitDeferred"/>
    /// instance and is compiled on <paramref name="vk"/>.</summary>
    private static bool VkDefGbufProgReady(VkBackend vk, VkColourState s, VkPrograms.Id id, string label,
                                           ref VkProg? prog, ref VkProg? baseProg, ref bool failed, ExtenderLog log)
    {
        VkProg? curBase = s.Progs[(int)VkPrograms.Id.LitDeferred];
        if (baseProg != curBase)
        {
            VkProgFree(vk, prog);
            prog = null;
            baseProg = curBase;
            failed = false;
        }
        if (prog == null && !failed)
        {
            VkProgramText t = VkPrograms.Text(id, log);
            VkProg? p = VkBuild(vk, t, label, true, log);
            bool usedFallback = false;
            if (p == null)
            {
                VkProgramText emb = VkPrograms.Text(id, log, embeddedOnly: true);
                if (emb.Vs != t.Vs || emb.Fs != t.Fs)
                {
                    p = VkBuild(vk, emb, label, true, log);
                    usedFallback = p != null;
                }
            }
            if (p != null)
            {
                p.Id = id;
                p.Deferred = true;
                p.Embedded = usedFallback;
                prog = p;
            }
            else
            {
                failed = true;
            }
        }
        return prog != null;
    }

    /// <summary>Ensure the sun-stripped G-buffer program (<see cref="VkPrograms.Id.LitDeferredNoSun"/>) is ready
    /// on <paramref name="vk"/> (used for dry/rain nights with zero sun diffuse without launching <c>cx_defsun_cs</c>).</summary>
    private static bool VkDefNoSunGbufReady(VkBackend vk, VkColourState s, ExtenderLog log)
    {
        VkDeferredState d = _vkdef;
        if (d.Dev != vk) _vkdef = d = new VkDeferredState { Dev = vk };
        return VkDefGbufProgReady(vk, s, VkPrograms.Id.LitDeferredNoSun, "LitDeferredNoSun",
                                  ref d.SunGbuf, ref d.SunGbufBase, ref d.SunGbufFailed, log);
    }

    /// <summary>Ensure the <c>CX_SUN_SOFT</c>-stripped G-buffer program (<see cref="VkPrograms.Id.LitDeferredNoSoft"/>)
    /// is ready on <paramref name="vk"/> (used whenever <c>CascadeCount == 0</c> and inline sun or snow probe terms remain active).</summary>
    private static bool VkDefNoSoftGbufReady(VkBackend vk, VkColourState s, ExtenderLog log)
    {
        VkDeferredState d = _vkdef;
        if (d.Dev != vk) _vkdef = d = new VkDeferredState { Dev = vk };
        return VkDefGbufProgReady(vk, s, VkPrograms.Id.LitDeferredNoSoft, "LitDeferredNoSoft",
                                  ref d.NoSoftGbuf, ref d.NoSoftGbufBase, ref d.NoSoftGbufFailed, log);
    }

    /// <summary>Ensure both the dedicated deferred sun compute pass and the sun-stripped G-buffer program are ready
    /// on <paramref name="vk"/>. False falls back cleanly to inline sun in <see cref="VkPrograms.Id.LitDeferred"/>.</summary>
    private static bool VkDefSunReady(VkBackend vk, CommandList cl, VkColourState s, ExtenderLog log)
    {
        VkDeferredState d = _vkdef;
        if (d.Dev != vk) _vkdef = d = new VkDeferredState { Dev = vk };
        if (d.Failed || d.SunFailed) return false;
        if (!VkDefEnsure(vk, cl, log)) return false;
        if (d.Sun == null)
        {
            d.Sun = VkDefBuild(vk, ShdDefSunCs, null, "vk deferred sun", log);
            if (d.Sun == null)
            {
                d.SunFailed = true;
                log.Always("AlloyRenderer: the Vulkan deferred sun pass did not build (logged above) -- keeping sun inline in LitDeferred");
                return false;
            }
        }
        return d.Sun != null && VkDefGbufProgReady(vk, s, VkPrograms.Id.LitDeferredNoSun, "LitDeferredNoSun",
                                                   ref d.SunGbuf, ref d.SunGbufBase, ref d.SunGbufFailed, log);
    }

    /// <summary>The consumers of the three surface records: the walk, its shadow pass, mover debt, the baked
    /// tile-light volume, and the dedicated deferred sun pass.</summary>
    internal static bool NeedsSurfaceRecords(int lights, bool debt, bool film, bool vol = false, bool sun = false)
        => lights > 0 || debt || film || vol || sun;

    /// <summary>Only the embedded stages understand a 1x1 stand-in. A true 1x1 viewport writes normally.</summary>
    internal static bool FullLightRecord(bool reader, bool externalWalk, bool externalFilm, int w, int h)
        => reader || externalWalk || externalFilm || (w == 1 && h == 1);

    /// <summary>Keep the full record on standby across intermittent fallback draws to avoid reallocation.</summary>
    private static bool VkDefTargets(VkBackend vk, int w, int h, int rw, int rh, bool record,
                                     bool shadow, bool debt, ExtenderLog log)
    {
        VkDeferredState d = _vkdef;
        if (!record && d.UnusedRecord.IsNull)
            d.UnusedRecord = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba32Ui, 1, 1, 1, 1, 1, 1,
                                                          ImageUse.Storage | ImageUse.Sampled, "vk unused light record"));
        if (record && (d.LightRec.IsNull || d.W != w || d.H != h))
        {
            vk.Destroy(d.LightRec);
            d.LightRec = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba32Ui, w, h, 1, 1, 1, 1,
                                                      ImageUse.Storage | ImageUse.Sampled, "vk light record"));
            d.W = w; d.H = h;
        }
        if (debt && (d.MoverOcc.IsNull || d.OccW != w || d.OccH != h))
        {
            vk.Destroy(d.MoverOcc);
            d.MoverOcc = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg16F, (w + 1) / 2, (h + 1) / 2, 1, 1, 1, 1,
                                                      ImageUse.Storage | ImageUse.Sampled, "vk mover occlusion"));
            d.OccW = w; d.OccH = h;
        }
        if (shadow && (d.ShVis.IsNull || d.ShKey.IsNull || d.ShW != rw || d.ShH != rh))
        {
            vk.Destroy(d.ShVis); vk.Destroy(d.ShKey);
            d.ShVis = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, rw, rh, 1, 1, 1, 1,
                                                   ImageUse.Storage | ImageUse.Sampled, "vk shadow record"));
            d.ShKey = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg32Ui, rw, rh, 1, 1, 1, 1,
                                                   ImageUse.Storage | ImageUse.Sampled, "vk shadow record key", AliasLanes.Small));
            d.ShW = rw; d.ShH = rh;
            log.Info($"AlloyRenderer: the Vulkan visibility record is {rw}x{rh} (shadow.deferredres)");
        }
        if ((record ? d.LightRec : d.UnusedRecord).IsNull
            || (shadow && (d.ShVis.IsNull || d.ShKey.IsNull)) || (debt && d.MoverOcc.IsNull))
        {
            d.Failed = true;
            log.Always($"AlloyRenderer: a Vulkan deferred record image at {w}x{h} was REFUSED (logged above) -- "
                     + "the deferred path stands down on this device");
            return false;
        }
        return true;
    }

    /// <summary>This frame's light records into the device's copy, grown when a denser area arrives. The bytes are
    /// the rig's own staging, so the two devices walk identical records.</summary>
    private static bool VkDefLights(VkBackend vk, CommandList cl, ReadOnlySpan<byte> rig, int uploadGen, ExtenderLog log)
    {
        VkDeferredState d = _vkdef;
        if (d.Dev != vk) _vkdef = d = new VkDeferredState { Dev = vk };
        long want = Math.Max(rig.Length, 64);
        if (d.Lights.IsNull || want > d.LightCap)
        {
            vk.Destroy(d.Lights);
            d.LightCap = want;
            d.LightGen = -1;
            d.LightLen = -1;
            d.Lights = vk.CreateBuffer(new BufferDesc(want, BufferUse.Storage, MemoryKind.Upload, "vk light records"));
            if (d.Lights.IsNull)
            {
                d.Failed = true;
                d.LightCap = 0;
                log.Always($"AlloyRenderer: the Vulkan light record buffer of {want} bytes was REFUSED (logged above) -- "
                         + "the deferred path stands down on this device");
                return false;
            }
            cl.ZeroBuffer(d.Lights);
        }
        if (d.LightGen == uploadGen && d.LightLen == rig.Length && uploadGen > 0) return true;
        if (rig.Length > 0) cl.UpdateBuffer(d.Lights, 0, rig);
        d.LightGen = uploadGen;
        d.LightLen = rig.Length;
        return true;
    }

    /// <summary>Which light record holds each cube slot's static light, off this frame's staged records. True when
    /// a mover under one of them owes a baked surface a shadow, which is what the debt dispatch is for.</summary>
    private static bool VkDefSlotLights(ReadOnlySpan<byte> rig)
    {
        float[] table = _vkdef.SlotLight;
        Array.Fill(table, -1f);
        ReadOnlySpan<VkLightRecord> lights = MemoryMarshal.Cast<byte, VkLightRecord>(rig);
        for (int i = 0; i < lights.Length; i++)
        {
            int code = (int)lights[i].ColourCode.W;
            if (code < StaticLightMin) continue;
            int slot = (code - (int)AlloyLights.LightStatic) % (int)AlloyLights.LightSetStride;
            if (slot >= 0 && slot < table.Length) table[slot] = i;
        }
        if (LightmapBake.MoverMode != 1 || !CasterPass.CubesFresh) return false;
        for (int i = 0; i < CasterPass.CubeCount; i++)
            if (table[i] >= 0f && CasterPass.CubeDynPage[i] > 0.5f) return true;
        return false;
    }

    /// <summary>True when this frame's mover debt dispatches (<c>cx_moverdebt</c>/<c>cx_moverapply</c>) will run -- used
    /// ahead of the G-buffer pass to skip per-fragment <c>uLmC</c> fetches when no static light owes a mover shadow.</summary>
    internal static bool VkMoverDebtActive()
    {
        if (LightmapBake.MoverMode != 1 || !CasterPass.CubesFresh) return false;
        int cubes = CasterPass.CubeCount;
        if (cubes <= 0) return false;
        ReadOnlySpan<VkLightRecord> lights = MemoryMarshal.Cast<float, VkLightRecord>(AlloyLights.Staged);
        for (int i = 0; i < lights.Length; i++)
        {
            int code = (int)lights[i].ColourCode.W;
            if (code < StaticLightMin) continue;
            int slot = (code - (int)AlloyLights.LightStatic) % (int)AlloyLights.LightSetStride;
            if ((uint)slot < (uint)cubes && CasterPass.CubeDynPage[slot] > 0.5f) return true;
        }
        return false;
    }

    /// <summary>Stage <paramref name="st"/>'s loose block and (once per frame) the <c>CxPass</c> block into the
    /// frame's arena -- the same writes a colour bind captures, with every term whose map is not on Vulkan left at
    /// zero. False (logged by the arena) when the arena is full.</summary>
    private static bool VkDefBlocks(VkDefStage st, bool shadow, int* viewport, float near, float far,
                                    in Matrix4x4 invVp, in Matrix4x4 proj, in Matrix4x4 view, int rw, int rh, int div,
                                    int lights, int tiles, out int loose, ref int pass, bool count = false,
                                    bool moverOccOn = false, in Vector4 lightVol = default, bool cutLights = false,
                                    float sunMedia = 1f)
    {
        Array.Clear(st.Block);
        LooseBlock.Capture(st.Members, st.Block);
        try
        {
            // the CxPass block is filled from the same frame state and viewport as the colour pass's binds, so the
            // walk reads the cluster lookup and the light curve that pass drew with
            BindPass(st.L.Cubes, viewport, near, far);
            UploadMaterialModel(st.L.Material);
            LooseBlock.Set(st.L.LightOcc, [Lighting.HiddenLights.V ? 1f : 0f, GlossyRough]);
            LooseBlock.Set(st.L.LmMovers, LightmapBake.MoverMode);
            LooseBlock.Set(st.L.BinCap, cutLights ? AlloyLights.LiveBinCap : AlloyLights.EffectiveBinCap);
            LooseBlock.Set(st.L.LightVolMap, in lightVol);
            LooseBlock.Set(st.L.WalkCount, count ? 1 : 0);
            LooseBlock.Set(st.L.MoverOccOn, moverOccOn ? 1 : 0);
            LooseBlock.SetEach(st.L.SlotLight, _vkdef.SlotLight.AsSpan());
            if (st.L.Feat.Fog >= 0) UploadFog(st.L.Feat);
            LooseBlock.Set(st.L.SunMedia, sunMedia);
            if (shadow)
            {
                // the record writer's own loose terms (cx_defshadow_cs does not bind CxDeferred)
                LooseBlock.Set(st.L.Rect, (ReadOnlySpan<int>)[viewport[0], viewport[1], viewport[2], viewport[3]]);
                LooseBlock.Set(st.L.InvVp, in invVp);
                LooseBlock.Set(st.L.Proj, in proj);
                LooseBlock.Set(st.L.ShSize, (ReadOnlySpan<int>)[rw, rh]);
                LooseBlock.Set(st.L.ShRes, div);
                LooseBlock.Set(st.L.View, in view);
                LooseBlock.Set(st.L.LightCount, lights);
                LooseBlock.Set(st.L.Tiles, tiles);
            }
        }
        finally { LooseBlock.EndCapture(); }
        loose = VkArena(st.Block);
        if (pass < 0) pass = VkArenaPass();
        return loose >= 0 && pass >= 0;
    }

    private enum VkDefUboKind : byte { Zero, Loose, Pass, Deferred, Impulses, ProbeSh }
    private enum VkDefSsboKind : byte { Zero, Draw, DrawIdx, Lights, DeferredStats, ClusterCount, ClusterIdx, Movers, Chart }
    private enum VkDefSampledKind : byte { Colour, MoverOcc, Gbuf0, Gbuf1, Gbuf2, GbufDepth, ShadowVis, ShadowKey, VfHist, LightVol, FolAlbedo, FolNormal }

    private readonly record struct VkDefUboEntry(uint Binding, VkDefUboKind Kind);
    private readonly record struct VkDefSsboEntry(uint Binding, VkDefSsboKind Kind);
    private readonly record struct VkDefImageEntry(uint Binding, bool IsSlot0);
    private readonly struct VkDefSampledEntry(uint binding, VkDefSampledKind kind, VkSampledEntry fallback)
    {
        public readonly uint Binding = binding;
        public readonly VkDefSampledKind Kind = kind;
        public readonly VkSampledEntry Fallback = fallback;
    }

    /// <summary>Pre-resolved set-0 bindings for a compute <see cref="VkDefStage"/>, built once at compile time.</summary>
    private sealed class VkDefBindPlan
    {
        public readonly VkDefUboEntry[] Ubos;
        public readonly VkDefSsboEntry[] Ssbos;
        public readonly VkDefImageEntry[] Images;
        public readonly VkDefSampledEntry[] Sampled;

        private VkDefBindPlan(VkDefUboEntry[] ubos, VkDefSsboEntry[] ssbos, VkDefImageEntry[] images, VkDefSampledEntry[] sampled)
        {
            Ubos = ubos; Ssbos = ssbos; Images = images; Sampled = sampled;
        }

        public static VkDefBindPlan Build(VkOpaque[] opaques)
        {
            var ubos = new List<VkDefUboEntry>(4);
            var ssbos = new List<VkDefSsboEntry>(8);
            var images = new List<VkDefImageEntry>(2);
            var sampled = new List<VkDefSampledEntry>(opaques.Length);
            foreach (VkOpaque o in opaques)
            {
                if (o.Set != 0) continue;
                switch (o.Kind)
                {
                    case VkBindKind.UniformBlock when ubos.Count < UboSlots.Budget:
                        ubos.Add(new VkDefUboEntry(o.Binding, ResolveUbo(o.Binding)));
                        break;
                    case VkBindKind.StorageBlock when ssbos.Count < SsboSlots.Budget:
                        ssbos.Add(new VkDefSsboEntry(o.Binding, ResolveSsbo(o.Binding)));
                        break;
                    case VkBindKind.StorageImage when images.Count < VkBackend.ImageSlots:
                        images.Add(new VkDefImageEntry(o.Binding, o.Binding == 0));
                        break;
                    case VkBindKind.Sampled when sampled.Count < VkBackend.SampledSlots:
                        sampled.Add(new VkDefSampledEntry(o.Binding, ResolveSampled(in o), VkResolveSampled(in o)));
                        break;
                }
            }
            return new VkDefBindPlan(ubos.ToArray(), ssbos.ToArray(), images.ToArray(), sampled.ToArray());
        }

        private static VkDefUboKind ResolveUbo(uint b) => b switch
        {
            UboSlots.Loose => VkDefUboKind.Loose,
            UboSlots.Pass => VkDefUboKind.Pass,
            UboSlots.Deferred => VkDefUboKind.Deferred,
            UboSlots.Impulses => VkDefUboKind.Impulses,
            UboSlots.ProbeSh => VkDefUboKind.ProbeSh,
            _ => VkDefUboKind.Zero,
        };

        private static VkDefSsboKind ResolveSsbo(uint b) => b switch
        {
            SsboSlots.Draw => VkDefSsboKind.Draw,
            SsboSlots.DrawIdx => VkDefSsboKind.DrawIdx,
            SsboSlots.Lights => VkDefSsboKind.Lights,
            SsboSlots.DeferredStats => VkDefSsboKind.DeferredStats,
            SsboSlots.ClusterCount => VkDefSsboKind.ClusterCount,
            SsboSlots.ClusterIdx => VkDefSsboKind.ClusterIdx,
            SsboSlots.Movers => VkDefSsboKind.Movers,
            SsboSlots.Chart => VkDefSsboKind.Chart,
            _ => VkDefSsboKind.Zero,
        };

        private static VkDefSampledKind ResolveSampled(in VkOpaque o)
            => o.Name == "uMoverOcc" ? VkDefSampledKind.MoverOcc
             : o.Name == "uFolAlbedo" ? VkDefSampledKind.FolAlbedo
             : o.Name == "uFolNormal" ? VkDefSampledKind.FolNormal
             : o.Binding switch
             {
                 TextureSlots.Gbuf0 => VkDefSampledKind.Gbuf0,
                 TextureSlots.Gbuf1 => VkDefSampledKind.Gbuf1,
                 TextureSlots.Gbuf2 => VkDefSampledKind.Gbuf2,
                 TextureSlots.GbufDepth => VkDefSampledKind.GbufDepth,
                 TextureSlots.ShadowVis => VkDefSampledKind.ShadowVis,
                 TextureSlots.ShadowKey => VkDefSampledKind.ShadowKey,
                 TextureSlots.LightVol when o.Name == "uLightVol" => VkDefSampledKind.LightVol,
                 _ when o.Name == "uVfHist" => VkDefSampledKind.VfHist,
                 _ => VkDefSampledKind.Colour,
             };
    }

    /// <summary>One compute stage's set 0: every declaration it makes, on its real resource where that is on
    /// Vulkan and on the stand-in of its kind otherwise. <paramref name="img0"/> and <paramref name="img1"/> are
    /// the two stores the stage writes, in its own declaration order. <paramref name="shadowOn"/> binds the visibility
    /// record pair (<c>uShVis</c>/<c>uShKey</c>); <paramref name="moverOccOn"/> binds <c>uMoverOcc</c>; false leaves
    /// unused bindings on zero stand-ins so an unused alias lane stays untouched.</summary>
    private static void VkDefBindSet(CommandList cl, VkDefStage st, ImageId img0, ImageId img1, int loose, int pass, BufferId slots,
                                     ImageId hist = default, bool shadowOn = false, bool moverOccOn = false, bool depthOn = true,
                                     ImageId lightVol = default, ImageId folAlbedo = default, ImageId folNormal = default)
    {
        Span<BufferBinding> ubo = stackalloc BufferBinding[(int)UboSlots.Budget];
        Span<BufferBinding> ssbo = stackalloc BufferBinding[(int)SsboSlots.Budget];
        Span<ImageBinding> sampled = stackalloc ImageBinding[(int)VkBackend.SampledSlots];
        Span<ImageBinding> images = stackalloc ImageBinding[(int)VkBackend.ImageSlots];
        (int nu, int ns, int nt, int ni) = VkDefBindFill(st, img0, img1, loose, pass, slots, ubo, ssbo, sampled, images, hist, shadowOn,
                                                         moverOccOn, depthOn, lightVol, folAlbedo, folNormal);
        VkBindTally.Count(VkBindBy.Compute);
        cl.BindSet(0, new BindSet(ubo[..nu], ssbo[..ns], sampled[..nt], images[..ni]));
    }

    /// <summary><see cref="VkDefBindSet"/>'s bindings into the caller's spans (each at least its budget long), for a
    /// pass that records in Rust; the counts filled.</summary>
    private static (int Nu, int Ns, int Nt, int Ni) VkDefBindFill(VkDefStage st, ImageId img0, ImageId img1, int loose, int pass,
        BufferId slots, Span<BufferBinding> ubo, Span<BufferBinding> ssbo, Span<ImageBinding> sampled, Span<ImageBinding> images,
        ImageId hist = default, bool shadowOn = false, bool moverOccOn = false, bool depthOn = true,
        ImageId lightVol = default, ImageId folAlbedo = default, ImageId folNormal = default)
    {
        VkColourState s = _vkc;
        VkDeferredState d = _vkdef;
        VkDefBindPlan plan = st.Plan ??= VkDefBindPlan.Build(st.Opaques);
        int nu = 0, ns = 0, nt = 0, ni = 0;

        VkDefUboEntry[] ubos = plan.Ubos;
        for (int i = 0; i < ubos.Length; i++)
        {
            ref readonly VkDefUboEntry e = ref ubos[i];
            ubo[nu++] = e.Kind switch
            {
                VkDefUboKind.Loose => new BufferBinding(e.Binding, s.Arena, loose, st.Block.Length),
                VkDefUboKind.Pass => new BufferBinding(e.Binding, s.Arena, pass, PassBytes),
                VkDefUboKind.Deferred => new BufferBinding(e.Binding, d.Block),
                VkDefUboKind.Impulses => new BufferBinding(e.Binding, !s.Impulses.IsNull ? s.Impulses : s.ZeroUbo),
                VkDefUboKind.ProbeSh => VkProbeSh(e.Binding) ?? new BufferBinding(e.Binding, s.ZeroUbo),
                _ => new BufferBinding(e.Binding, s.ZeroUbo),
            };
        }

        VkDefSsboEntry[] ssbos = plan.Ssbos;
        for (int i = 0; i < ssbos.Length; i++)
        {
            ref readonly VkDefSsboEntry e = ref ssbos[i];
            ssbo[ns++] = new BufferBinding(e.Binding, e.Kind switch
            {
                VkDefSsboKind.Draw => s.Records,
                VkDefSsboKind.DrawIdx => slots,
                VkDefSsboKind.Lights when !d.Lights.IsNull => d.Lights,
                VkDefSsboKind.DeferredStats when !d.Stats.IsNull => d.Stats,
                // the froxel table this frame's build wrote, and the spheres its hot partition read
                VkDefSsboKind.ClusterCount when !VkClusterCounts.IsNull => VkClusterCounts,
                VkDefSsboKind.ClusterIdx when !VkClusterIdx.IsNull => VkClusterIdx,
                VkDefSsboKind.Movers when !VkMovers.IsNull => VkMovers,
                VkDefSsboKind.Chart when !LightmapBake.VkChart.IsNull => LightmapBake.VkChart,
                _ => s.ZeroSsbo,
            });
        }

        VkDefImageEntry[] imgs = plan.Images;
        for (int i = 0; i < imgs.Length; i++)
        {
            ref readonly VkDefImageEntry e = ref imgs[i];
            images[ni++] = new ImageBinding(e.Binding, e.IsSlot0 ? img0 : img1, default, 0);
        }

        VkDefSampledEntry[] samp = plan.Sampled;
        for (int i = 0; i < samp.Length; i++)
        {
            ref readonly VkDefSampledEntry e = ref samp[i];
            sampled[nt++] = e.Kind switch
            {
                VkDefSampledKind.MoverOcc when moverOccOn => new ImageBinding(e.Binding, d.MoverOcc, s.Raw),
                VkDefSampledKind.Gbuf0 => new ImageBinding(e.Binding, s.G0),
                VkDefSampledKind.Gbuf1 => new ImageBinding(e.Binding, s.G1),
                VkDefSampledKind.Gbuf2 => new ImageBinding(e.Binding, s.G2),
                VkDefSampledKind.GbufDepth when depthOn => new ImageBinding(e.Binding, s.Depth),
                VkDefSampledKind.ShadowVis when shadowOn => new ImageBinding(e.Binding, d.ShVis),
                VkDefSampledKind.ShadowKey when shadowOn => new ImageBinding(e.Binding, d.ShKey),
                VkDefSampledKind.LightVol when !lightVol.IsNull => new ImageBinding(e.Binding, lightVol, s.Linear),
                VkDefSampledKind.VfHist when !hist.IsNull => new ImageBinding(e.Binding, hist, s.Linear),
                VkDefSampledKind.FolAlbedo when !folAlbedo.IsNull => new ImageBinding(e.Binding, folAlbedo, s.Raw),
                VkDefSampledKind.FolNormal when !folNormal.IsNull => new ImageBinding(e.Binding, folNormal, s.Raw),
                _ => VkSampled(in e.Fallback, s, 0),
            };
        }
        return (nu, ns, nt, ni);
    }

    /// <summary>Stage <paramref name="resref"/>'s text as GL would compile it -- its override, the library swaps inside
    /// it -- with <paramref name="define"/> on top, translated for Vulkan; the embedded stage, logged, for an override the
    /// block or record contract refuses. Null when the embedded stage itself is refused (logged).</summary>
    private static (VkProgramText Text, string Src)? VkDefText(string resref, string? define, string label, ExtenderLog log,
                                                              VkPushTail pushTail = default)
        => VkDefText(resref, define, label, log, ShaderResource.Override(resref, log), out _, pushTail);

    /// <summary><see cref="VkDefText(string, string?, string, ExtenderLog, VkPushTail)"/> over <paramref name="content"/> in place of the
    /// resource chain's override (null = the embedded stage); <paramref name="fromContent"/> says whose text it is.</summary>
    private static (VkProgramText Text, string Src)? VkDefText(string resref, string? define, string label, ExtenderLog log,
                                                              string? content, out bool fromContent, VkPushTail pushTail = default)
    {
        string embedded = ShaderStages.Source(resref);
        fromContent = content != null;
        string src = ShaderSource.Content(content ?? embedded, log);
        if (fromContent && !RendererContract.BlocksSafe(embedded, src))
        {
            log.Always($"AlloyRenderer: {label}'s override reads a uniform block's terms outside the block -- building the embedded stage");
            NotePassShaderFallback(label);
            src = ShaderSource.Content(embedded, log);
            fromContent = false;
        }
        if (!RendererContract.RecordSafe(src) || !ShaderContract.RecordSafe(src, "CxChart", LightmapBake.RecFloats))
        {
            if (!fromContent)
            {
                log.Always($"AlloyRenderer: {label}'s CxDraw or CxChart record disagrees with the extender's");
                return null;
            }
            log.Always($"AlloyRenderer: {label}'s override declares a CxDraw or CxChart record older than the extender's -- building the embedded stage");
            NotePassShaderFallback(label);
            return VkDefText(resref, define, label, log, null, out fromContent, pushTail);
        }
        if (define != null) src = ShaderStages.AfterVersion(src, "#define " + define.Replace("\n", "\n#define ") + "\n");
        // the compile-time text GL's own compute build makes: the vanilla splice, then the sizing tokens
        src = ShaderResource.Tokens(VanillaShader.Splice(src, log, label, true, true));
        return (VkGlsl.TranslateCompute(src, VkPrograms.Units, pushTail), src);
    }

    /// <summary>Stage <paramref name="resref"/> (with <paramref name="define"/>, as GL's variants are defined)
    /// translated, compiled and linked, its loose block reflected and its locations resolved. <paramref name="pushTail"/>
    /// names the per-dispatch scalars it pushes. Null, logged, for a text a contract, the translator or the toolchain refused.</summary>
    private static VkDefStage? VkDefBuild(VkBackend vk, string resref, string? define, string label, ExtenderLog log,
                                          VkPushTail pushTail = default)
        => VkDefBuild(vk, resref, define, label, log, ShaderResource.Override(resref, log), out _, pushTail);

    /// <summary><see cref="VkDefBuild(VkBackend, string, string?, string, ExtenderLog, VkPushTail)"/> over <paramref name="content"/>
    /// (null = the embedded stage): an override that does not build falls back, logged, to the embedded stage.</summary>
    private static VkDefStage? VkDefBuild(VkBackend vk, string resref, string? define, string label, ExtenderLog log,
                                          string? content, out bool fromContent, VkPushTail pushTail = default,
                                          Func<byte[], bool, bool>? load = null)
    {
        if (VkDefText(resref, define, label, log, content, out fromContent, pushTail) is not ({ } t, { } src)) return null;
        // a SPIR-V stand-in is for the stage as shipped: the wave define alone leaves its contract as it was
        bool last = !fromContent;
        VkDefStage? st = VkDefCompile(vk, t, src, label, log, define is null || define == VkDefWave || define == VkAirDiv ? resref : null,
                                      load == null ? null : spirv => load(spirv, last));
        if (st != null) st.External |= fromContent;
        if (st != null || !fromContent) return st;
        log.Always($"AlloyRenderer: {label}'s override did not build (logged above) -- building the embedded stage");
        NotePassShaderFallback(label);
        return VkDefBuild(vk, resref, define, label, log, null, out fromContent, pushTail, load);
    }

    /// <summary>A translated compute stage compiled and linked, its loose block reflected against
    /// <paramref name="src"/> (the text it came from) and its locations resolved. A SPIR-V <c>&lt;resref&gt;.shd</c>
    /// stands in for the compile where <paramref name="binRef"/> names one. Null, logged, when refused. A pass whose
    /// pipeline Rust owns hands the SPIR-V to <paramref name="make"/> (false: refused) and keeps only the reflection.</summary>
    private static VkDefStage? VkDefCompile(VkBackend vk, VkProgramText t, string src, string label, ExtenderLog log,
                                            string? binRef = null, Func<byte[], bool>? make = null)
    {
        if (t.Error != null) { log.Always($"AlloyRenderer: {label} did not translate -- {t.Error}"); return null; }
        byte[]? spirv = ShaderBinary.Stage(binRef, ShaderStage.Compute, t.Opaques, VkBackend.Translate(t.Cs),
                                           label, log, out string e, out bool binary);
        if (spirv == null) { log.Always($"AlloyRenderer: {label} did not compile -- {e}"); return null; }
        var st = new VkDefStage { Opaques = t.Opaques.ToArray(), External = binary };
        if (make != null) { if (!make(spirv)) return null; }
        else
        {
            st.Pipe = vk.CreateCompute(spirv, label);
            if (st.Pipe.IsNull) return null;
        }
        st.Plan = VkDefBindPlan.Build(st.Opaques);
        var names = new List<string>(t.Loose.Count);
        foreach (VkLoose u in t.Loose) names.Add(u.Name);
        if (VkSpirv.Block(spirv, 0, VulkanToolchain.UniformBase + VkGlsl.LooseBinding, names) is { } l)
        {
            st.Members = LooseBlock.Members(t.Loose, l.Members);
            st.Block = new byte[(l.Bytes + 15) & ~15];
        }
        st.Names = LooseBlock.Index(st.Members);
        LooseBlock.Resolve(st.Names, () =>
        {
            st.L.Cubes = LooseBlock.Loc("uLocalCubes");
            st.L.Material = LooseBlock.Loc("uMaterial");
            st.L.LightOcc = LooseBlock.Loc("uLightOcc");
            st.L.LmMovers = LooseBlock.Loc("uLmMovers");
            st.L.Rect = LooseBlock.Loc("uRect");
            st.L.InvVp = LooseBlock.Loc("uInvVp");
            st.L.Proj = LooseBlock.Loc("uProj");
            st.L.ShSize = LooseBlock.Loc("uShSize");
            st.L.ShRes = LooseBlock.Loc("uShRes");
            st.L.Tiles = LooseBlock.Loc("uTiles");
            st.L.View = LooseBlock.Loc("uView");
            st.L.Grid = LooseBlock.Loc("uGrid");
            st.L.ProjXY = LooseBlock.Loc("uProjXY");
            st.L.Z = LooseBlock.Loc("uZ");
            st.L.LightCount = LooseBlock.Loc("uLightCount");
            st.L.Reach = LooseBlock.Loc("uReach");
            st.L.LightFloor = LooseBlock.Loc("uLightFloor");
            st.L.LightFar = LooseBlock.Loc("uLightFar");
            st.L.BinCap = LooseBlock.Loc("uBinCap");
            st.L.VolLive = LooseBlock.Loc("uVolLive");
            st.L.Atten = LooseBlock.Loc("uAtten");
            st.L.Hot = LooseBlock.Loc("uHot");
            st.L.Rel = LooseBlock.Loc("uRel");
            st.L.Pad = LooseBlock.Loc("uPad");
            st.L.Tally = LooseBlock.Loc("uTally");
            st.L.DynPage = LooseBlock.Loc("uDynPage");
            st.L.WalkCount = LooseBlock.Loc("uWalkCount");
            st.L.SlotLight = LooseBlock.Loc("uSlotLight");
            st.L.MoverOccOn = LooseBlock.Loc("uMoverOccOn");
            st.L.LightVolMap = LooseBlock.Loc("uLightVolMap");
            st.L.Feat = Programs.FeatLocs();
            st.L.SunMedia = LooseBlock.Loc("uSunMedia");
            st.L.SkyVp = LooseBlock.Loc("uSkyVp");
            st.L.SkyTerm = LooseBlock.Loc("uSkyTerm");
            st.L.Weather = LooseBlock.Loc("uWeather");
            st.L.WeatherLook = LooseBlock.Loc("uWeatherLook");
            st.L.CoverVp = LooseBlock.Loc("uCoverVp");
            st.L.CoverLayer = LooseBlock.Loc("uCoverLayer");
            st.L.WxEdge = LooseBlock.Loc("uWxEdge");
            st.L.WxMapXf = LooseBlock.Loc("uWxMapXf");
            st.L.WxMapP = LooseBlock.Loc("uWxMapP");
            st.L.DisplayBlend = LooseBlock.Loc("uDisplayBlend");
            st.L.LightVolLive = LooseBlock.Loc("uLightVolLive");
        });
        log.Info($"AlloyRenderer: {label} is built -- {st.Members.Length} loose members, {st.Opaques.Length} declarations");
        return st;
    }
}
