using System;
using System.Collections.Generic;
using System.Numerics;
using System.Text;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The deferred path on Vulkan (ADR 0029): the shim over the Rust pass (<c>rust/cx_alloy/src/deferred</c>), which owns
/// the light records and their upload, the counters and their readback, the block, the light record, the visibility
/// record and the mover occlusion, the eight stages' pipelines, and the six dispatches -- the sun, the visibility record,
/// the mover debt, the walk (or its in-loop-tap or wave variant) and the film. This file compiles the stage texts Rust
/// asks for, keeps their reflection, writes their loose blocks into the uniform arena, fills their bind sets through the
/// shared bind plan and splices the recorded commands in place; the bind plan and <see cref="VkDefBuild(VkBackend, string, string?, string, ExtenderLog, VkPushTail)"/>
/// stay the shared face of the other compute passes.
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

    /// <summary>The deferred path's reflection and ids on one device, replaced whole with the device; the objects
    /// themselves are the Rust pass's.</summary>
    private sealed class VkDeferredState
    {
        public VkBackend? Dev;
        /// <summary>This frame's walk wrote <see cref="LightRec"/>.</summary>
        public bool Wrote;
        /// <summary>Each Rust slot's reflection (<c>RustHost.DefSlot*</c>): the bind plan and loose block of the stage
        /// whose pipeline Rust holds.</summary>
        public readonly VkDefStage?[] Stages = new VkDefStage?[RustHost.DefSlots];
        /// <summary>The slots whose pipeline Rust holds, as its last answer said.</summary>
        public byte Ready;
        /// <summary>The dry/rain G-buffer program compiled without inline sun shadows (<see cref="VkPrograms.Id.LitDeferredNoSun"/>)
        /// and the <c>CX_SUN_SOFT</c>-stripped G-buffer program (<see cref="VkPrograms.Id.LitDeferredNoSoft"/>), each paired
        /// with the base <see cref="VkPrograms.Id.LitDeferred"/> instance it was derived from so shader/content reloads invalidate it.</summary>
        public VkProg? SunGbuf, SunGbufBase, NoSoftGbuf, NoSoftGbufBase;
        /// <summary>True on the current frame when the sun stage must run, when G-buffer binds <see cref="SunGbuf"/>,
        /// or when G-buffer binds <see cref="NoSoftGbuf"/>.</summary>
        public bool SunActive, SunGbufActive, NoSoftGbufActive;
        public bool SunGbufFailed, NoSoftGbufFailed;
        /// <summary>The light record index of the static light in each cube slot, -1 for none: the mover debt's <c>uSlotLight</c>.</summary>
        public readonly float[] SlotLight = new float[CasterPass.MaxCubes];
        /// <summary>The light records this frame, the counters the dispatches add to, and <see cref="DeferredBlock"/>.</summary>
        public BufferId Lights, Stats, Block;
        /// <summary>The light record the walk writes, the visibility record's two lanes, and the mover occlusion.</summary>
        public ImageId LightRec, ShVis, ShKey, MoverOcc;
    }

    private static VkDeferredState _vkdef = new();

    /// <summary>The deferred state of <paramref name="vk"/>, made fresh when the device changed.</summary>
    private static VkDeferredState VkDefOn(VkBackend vk)
    {
        VkDeferredState d = _vkdef;
        if (d.Dev != vk) _vkdef = d = new VkDeferredState { Dev = vk };
        return d;
    }

    /// <summary>The ids and ready slots of one Rust answer into the state the bind plan and the other passes read.</summary>
    private static void VkDefSee(VkDeferredState d, in RustAlloyDeferredOut o)
    {
        d.Ready = o.Ready;
        d.Lights = new BufferId(o.Ids.Lights);
        d.Stats = new BufferId(o.Ids.Stats);
        d.Block = new BufferId(o.Ids.Block);
        d.LightRec = new ImageId(o.Ids.LightRec);
        d.MoverOcc = new ImageId(o.Ids.MoverOcc);
        d.ShVis = new ImageId(o.Ids.ShVis);
        d.ShKey = new ImageId(o.Ids.ShKey);
    }

    /// <summary>Destroy one compute stage's pipeline and clear its slot.</summary>
    private static void VkDefStageFree(VkBackend vk, ref VkDefStage? st)
    {
        if (st == null) return;
        vk.Destroy(st.Pipe);
        st = null;
    }

    /// <summary>Drop every deferred compute stage on <paramref name="vk"/> (a shader reload) while keeping the buffers
    /// and images, and lift a stand-down.</summary>
    private static void VkDefDropPrograms(VkBackend vk)
    {
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassDeferred);
        VkDeferredState d = _vkdef;
        if (d.Dev != vk) return;
        Array.Clear(d.Stages);
        d.Ready = 0;
        VkProgFree(vk, d.SunGbuf);
        VkProgFree(vk, d.NoSoftGbuf);
        d.SunGbuf = null;
        d.SunGbufBase = null;
        d.NoSoftGbuf = null;
        d.NoSoftGbufBase = null;
        d.SunActive = false;
        d.SunGbufActive = false;
        d.NoSoftGbufActive = false;
        d.SunGbufFailed = false;
        d.NoSoftGbufFailed = false;
    }

    /// <summary>This frame's light records on the device, for the froxel build that reads the same buffer.</summary>
    private static BufferId VkDeferredLights() => _vkdef.Lights;

    /// <summary>Invocations per group per axis, the walk's own <c>local_size</c>.</summary>
    private const int VkDefGroup = 16;

    /// <summary>The counters' words, as <c>cx_deferred_cs</c> lays them out: four overflow and miss counts, the four an
    /// older walk's census adds to, then the period line's three.</summary>
    internal const int VkDefStatsWords = 12;
    /// <summary>Where the period line's three sit: pixels the walk lit, the entries they walked, the most one walked.</summary>
    internal const int VkDefWalkWord = 8;
    /// <summary>The define that compiles the walk's wave lockstep (L1), on a device whose subgroups offer ballot.</summary>
    private const string VkDefWave = "CX_WALK_WAVE 1";
    private const string VkDefWaveFilm = "CX_FILM_PASS 1\n" + VkDefWave;

    /// <summary>Each Rust slot's cx.log label, as the stage was always named.</summary>
    private static readonly string[] VkDefLabels =
    [
        "vk deferred shadow record", "vk deferred walk", "vk deferred film", "vk mover debt", "vk deferred sun",
        "vk deferred in-loop taps", "vk deferred walk with wave lockstep", "vk deferred film with wave lockstep",
    ];

    /// <summary>A Rust slot's stage text and define: the record writer and the debt with the wave lockstep where the
    /// device runs it, the walk's variants, and the sun.</summary>
    private static (string Resref, string? Define) VkDefSource(VkBackend vk, byte slot) => slot switch
    {
        RustHost.DefSlotShadow => (DeferredShadows.ShdCs, VkDefWaveOr(vk, null)),
        RustHost.DefSlotWalk => (DeferredLights.ShdCs, null),
        RustHost.DefSlotFilm => (DeferredLights.ShdCs, "CX_FILM_PASS 1"),
        RustHost.DefSlotDebt => (MoverDebt.ShdCs, VkDefWaveOr(vk, null)),
        RustHost.DefSlotSun => (ShdDefSunCs, null),
        RustHost.DefSlotInLoop => (DeferredLights.ShdCs, "CX_SH_INLOOP 1"),
        RustHost.DefSlotWave => (DeferredLights.ShdCs, VkDefWave),
        _ => (DeferredLights.ShdCs, VkDefWaveFilm),
    };

    /// <summary>The stages Rust asked for, compiled and handed over with their reflection kept here: each slot ends
    /// loaded or refused (Rust says which refusals stand the path down), so the next ask does not repeat. Cold: once
    /// per device and shader reload.</summary>
    private static void VkDefLoad(VkBackend vk, VkDeferredState d, byte need, ExtenderLog log)
    {
        nint dev = vk.Handle;
        static bool Load(nint dev, byte slot, byte[] spirv, bool last)
        {
            fixed (byte* p = spirv)
                return RustHost.cxrs_alloy_program_load(dev, RustHost.PassDeferred, slot, p, (nuint)spirv.Length, null, 0,
                                                        last ? (byte)1 : (byte)0) == 0;
        }
        for (byte slot = 0; slot < RustHost.DefSlots; slot++)
        {
            if ((need & (1 << slot)) == 0) continue;
            (string resref, string? define) = VkDefSource(vk, slot);
            byte at = slot;
            VkDefStage? st = VkDefBuild(vk, resref, define, VkDefLabels[slot], log, ShaderResource.Override(resref, log), out _,
                                        default, (spirv, last) => Load(dev, at, spirv, last));
            if (st == null) Load(dev, slot, [], true);
            d.Stages[slot] = st;
        }
        vk.WakeLinkerIfQueued();   // a pipeline linked from libraries left its optimised link queued
    }

    /// <summary>One answer of a round loop: 1 settled, 0 ask again (the stages loaded or room made), -1 give up.</summary>
    private static int VkDefSettle(VkBackend vk, VkDeferredState d, in RustAlloyDeferredOut o, long room, ref int evictions,
                                   ref bool lastTry, ExtenderLog log)
    {
        VkDefSee(d, in o);
        switch (o.Status)
        {
            case RustHost.PassReady or RustHost.PassRecorded: return 1;
            case RustHost.PassNeedPrograms: VkDefLoad(vk, d, o.Need, log); return 0;
            case RustHost.PassNeedRoom: return vk.MakeRoom(room, ref evictions, ref lastTry) ? 0 : -1;
            default: return -1;
        }
    }

    /// <summary>Every slot Rust holds a pipeline for has its reflection here. False when one lost it (a device change
    /// the shim saw first): Rust drops its pipelines too, and the next ask builds both again together.</summary>
    private static bool VkDefHeld(VkBackend vk, VkDeferredState d, byte ready)
    {
        for (int i = 0; i < RustHost.DefSlots; i++)
        {
            if ((ready & (1 << i)) == 0 || d.Stages[i] != null) continue;
            RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassDeferred);
            Array.Clear(d.Stages);
            d.Ready = 0;
            return false;
        }
        return true;
    }

    /// <summary>The device's base stages (and the optional ones of <paramref name="want"/>), its counters and block.
    /// False when Rust stood the path down (said there): a deferred frame with no walk would leave every twin-drawn
    /// surface unlit by its point lights.</summary>
    private static bool VkDefEnsure(VkBackend vk, VkDeferredState d, byte want, ExtenderLog log)
    {
        RustAlloyDeferredOut o;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < VkFogMaxRounds; round++)
        {
            _ = RustHost.cxrs_alloy_deferred_ensure(vk.Handle, want, vk.WaveOps ? (byte)1 : (byte)0, lastTry ? (byte)1 : (byte)0, &o);
            int r = VkDefSettle(vk, d, in o, Std140.BlockBytes<DeferredBlock>(), ref evictions, ref lastTry, log);
            if (r < 0) return false;
            if (r > 0) return VkDefHeld(vk, d, o.Ready);
        }
        return false;
    }

    /// <summary>The two dispatches' worth of deferred work into <paramref name="cl"/>, between the colour pass and the
    /// blended one -- the frame-order place GL runs them. <paramref name="vp"/> is the view-projection the prepass
    /// rasterised with (every world position is reconstructed from its inverse) and <paramref name="slots"/> the draw
    /// order the colour pass drew from, which is how a G-buffer record index resolves to its draw.</summary>
    internal static void VkDeferred(VkBackend vk, CommandList cl, in Matrix4x4 vp, in Matrix4x4 view,
                                    in Matrix4x4 proj, int* viewport, float near, float far, BufferId slots,
                                    ExtenderLog log)
    {
        VkDeferredState d = VkDefOn(vk);
        VkColourState s = _vkc;
        d.Wrote = false;
        // the blended stage reads the volume only on a frame whose walk below did
        VkLightVolUnwalked();
        int w = viewport[2], h = viewport[3];
        // GbufWritten is this frame's own verdict on light.deferred, the viz modes and the projection: with no
        // G-buffer there is nothing for the walk to shade
        if (!s.GbufWritten || w <= 0 || h <= 0) return;
        if (!Matrix4x4.Invert(vp, out Matrix4x4 invVp) || !Matrix4x4.Invert(view, out Matrix4x4 camToWorld)) return;
        bool budget = AlloyLights.ShadowCap > 0f && AlloyLights.ShadowPerPixel > 0f;

        // the stages, counters and light records, the records uploaded, the walk and film picked
        var fr = new RustAlloyDeferredFrame
        {
            UploadGen = AlloyLights.UploadGen, CubeCount = CasterPass.CubeCount, MoverMode = LightmapBake.MoverMode,
            WaveOps = vk.WaveOps ? (byte)1 : (byte)0, WaveKnob = Lighting.DeferredWave.V ? (byte)1 : (byte)0,
            Escape = budget ? (byte)0 : (byte)1, CubesFresh = CasterPass.CubesFresh ? (byte)1 : (byte)0,
        };
        ReadOnlySpan<float> rig = AlloyLights.Staged;
        float[] dynPage = CasterPass.CubeDynPage;
        RustAlloyDeferredBegin b;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; ; round++)
        {
            if (round == VkFogMaxRounds) return;
            fr.LastTry = lastTry ? (byte)1 : (byte)0;
            fixed (float* pr = rig, pd = dynPage)
                _ = RustHost.cxrs_alloy_deferred_begin(vk.Handle, &fr, pr, (nuint)rig.Length, pd, (nuint)dynPage.Length, &b);
            int r = VkDefSettle(vk, d, in b.Out, Math.Max((long)rig.Length * sizeof(float), 64), ref evictions, ref lastTry, log);
            if (r < 0) return;
            if (r > 0) break;
        }
        cl.AppendRust(b.Out.Bytes);
        if (!VkDefHeld(vk, d, b.Out.Ready)) return;
        VkDefStage walk = d.Stages[b.Walk]!, filmSt = d.Stages[b.Film]!;
        ((ReadOnlySpan<float>)b.SlotLight).CopyTo(d.SlotLight);
        bool debt = b.Debt != 0, sample = b.Sample != 0;

        // the baked tile lights' records sit at the back: the walk stops before them and samples their volume, where the
        // stage (an older override may not) reads one and walks tile lists, which are cut at the count
        bool table = !VkClusterCounts.IsNull, fillVol = false;
        RustLightVolumeOut v = AlloyLights.Volume;
        bool vol = walk.L.LightVolMap >= 0 && VkDefTiles(Lighting.DeferredTiles.V, table, v.Live) != 0
                && VkLightVolReady(vk, in v, log, out fillVol);
        int lights = vol ? v.Live : AlloyLights.UploadedLights;
        int shadowLights = AlloyLights.UploadedCubeLights;
        var t = new RustAlloyDeferredTargets
        {
            W = w, H = h, Div = Shadows.DeferredRes.V, Lights = lights, ShadowLights = shadowLights,
            TilesKnob = Lighting.DeferredTiles.V ? (byte)1 : (byte)0, Table = table ? (byte)1 : (byte)0, Vol = vol ? (byte)1 : (byte)0,
            Film = Weather.Film ? (byte)1 : (byte)0, Sun = d.SunActive ? (byte)1 : (byte)0,
            Reader = VkNeedsDecalRecord ? (byte)1 : (byte)0, ExtWalk = walk.External ? (byte)1 : (byte)0,
            ExtFilm = filmSt.External ? (byte)1 : (byte)0, Budget = budget ? (byte)1 : (byte)0,
        };
        RustAlloyDeferredPlan p;
        evictions = 0;
        lastTry = false;
        for (int round = 0; ; round++)
        {
            if (round == VkFogMaxRounds) return;
            t.LastTry = lastTry ? (byte)1 : (byte)0;
            _ = RustHost.cxrs_alloy_deferred_targets(vk.Handle, &t, &p);
            VkDefSee(d, in p.Out);
            if (p.Out.Status == RustHost.PassReady) break;
            // nothing deferred this frame (IDLE), or a record image refused (Rust stood the path down, said)
            if (p.Out.Status != RustHost.PassNeedRoom || !vk.MakeRoom((long)w * h * 16, ref evictions, ref lastTry)) return;
        }
        bool anyPoint = p.AnyPoint != 0, shadowOn = p.ShadowOn != 0, film = p.Film != 0, sun = p.Sun != 0;
        int div = Math.Max(Shadows.DeferredRes.V, 1), rw = p.Rw, rh = p.Rh, shRes = p.ShRes, tiles = p.Tiles;
        VkDefStage? sunSt = d.Stages[RustHost.DefSlotSun];
        if (sun && sunSt == null) return;

        // every stage's block staged, then the arena range they took sent ahead of the first dispatch reading it
        int arena0 = s.ArenaUsed, pass = -1, looseSh = 0, looseWalk = 0, looseFilm = 0, looseDebt = 0, looseVol = 0, looseSun = 0;
        if (shadowOn && !VkDefBlocks(d.Stages[RustHost.DefSlotShadow]!, true, viewport, near, far, in invVp, in proj, in view, rw, rh, div, shadowLights, p.ShadowTiles, out looseSh, ref pass)
            || (anyPoint && debt) && !VkDefBlocks(d.Stages[RustHost.DefSlotDebt]!, false, viewport, near, far, in invVp, in proj, in view, rw, rh, shRes, lights, tiles, out looseDebt, ref pass)
            || sun && !VkDefBlocks(sunSt!, false, viewport, near, far, in invVp, in proj, in view, rw, rh, shRes, lights, tiles, out looseSun, ref pass, sunMedia: 0f)
            || anyPoint && !VkDefBlocks(walk, false, viewport, near, far, in invVp, in proj, in view, rw, rh, shRes, lights, tiles, out looseWalk, ref pass, sample, moverOccOn: debt, lightVol: vol ? VkLightVolMap(in v) : default, cutLights: vol)
            || (anyPoint && film) && !VkDefBlocks(filmSt, false, viewport, near, far, in invVp, in proj, in view, rw, rh, shRes, lights, tiles, out looseFilm, ref pass, cutLights: vol)
            || (anyPoint && fillVol) && !VkLightVolBlocks(in v, viewport, near, far, out looseVol, ref pass))
            return;
        int len = (s.ArenaUsed - arena0 + 3) & ~3;
        if (len > 0) cl.UpdateBuffer(s.Arena, arena0, s.ArenaBytes.AsSpan(arena0, Math.Min(len, ArenaCap - arena0)));

        // set 0 of each stage the frame runs, through the shared bind plan: the sun, the record writer, the debt,
        // the walk and the film, in that order
        Span<BufferBinding> ub = stackalloc BufferBinding[VkDefSets * (int)UboSlots.Budget];
        Span<BufferBinding> sb = stackalloc BufferBinding[VkDefSets * (int)SsboSlots.Budget];
        Span<ImageBinding> tb = stackalloc ImageBinding[VkDefSets * (int)VkBackend.SampledSlots];
        Span<ImageBinding> ib = stackalloc ImageBinding[VkDefSets * (int)VkBackend.ImageSlots];
        var bs = new VkDefSetMem(ub, sb, tb, ib);
        RustAlloyFogBindSet sunSet = default, shSet = default, dbSet = default, wkSet = default, fmSet = default;
        var dv = new RustAlloyDeferredView
        {
            InvVp = invVp, Proj = proj, View = view, Eye = camToWorld.Translation,
            X = viewport[0], Y = viewport[1], W = w, H = h,
        };
        RustAlloyDeferredOut o;
        fixed (BufferBinding* pu = ub, ps = sb)
        fixed (ImageBinding* pt = tb, pi = ib)
        {
            bs.Pu = pu;
            bs.Ps = ps;
            bs.Pt = pt;
            bs.Pi = pi;
            if (sun) sunSet = VkDefSet(ref bs, 0, sunSt!, s.Hdr, default, looseSun, pass, slots);
            if (RustHost.cxrs_alloy_deferred_head(&dv, sun ? &sunSet : null, &o) != RustHost.PassRecorded) return;
            cl.AppendRust(o.Bytes);
            VkBindTally.Count(VkBindBy.Compute, o.Binds);
            if (!anyPoint) return;
            if (fillVol) VkLightVolFill(cl, looseVol, pass, slots);

            ImageId lightRecord = new(p.LightRecord);
            if (shadowOn) shSet = VkDefSet(ref bs, 1, d.Stages[RustHost.DefSlotShadow]!, d.ShVis, d.ShKey, looseSh, pass, slots);
            if (debt) dbSet = VkDefSet(ref bs, 2, d.Stages[RustHost.DefSlotDebt]!, d.MoverOcc, default, looseDebt, pass, slots);
            wkSet = VkDefSet(ref bs, 3, walk, s.Hdr, lightRecord, looseWalk, pass, slots, shadowOn, debt,
                             vol ? _vkLightVol.Image : default);
            if (film) fmSet = VkDefSet(ref bs, 4, filmSt, s.Hdr, lightRecord, looseFilm, pass, slots);
            if (RustHost.cxrs_alloy_deferred_tail(shadowOn ? &shSet : null, debt ? &dbSet : null, &wkSet, film ? &fmSet : null, &o)
                != RustHost.PassRecorded)
                return;
        }
        cl.AppendRust(o.Bytes);
        VkBindTally.Count(VkBindBy.Compute, o.Binds);
        if (vol) VkLightVolWalked(in v);
        d.Wrote = o.Wrote != 0;
        if (o.StatsGen != 0) cl.WhenDone(VkDefStatsLanded, (int)o.StatsGen);
    }

    /// <summary>The bind sets one deferred frame fills: the sun, the record writer, the debt, the walk and the film.</summary>
    private const int VkDefSets = 5;

    /// <summary>The caller's stack memory for <see cref="VkDefSets"/> bind sets, each kind as a span and, pinned, as
    /// the pointer Rust reads.</summary>
    private ref struct VkDefSetMem(Span<BufferBinding> ub, Span<BufferBinding> sb, Span<ImageBinding> tb, Span<ImageBinding> ib)
    {
        public readonly Span<BufferBinding> Ub = ub, Sb = sb;
        public readonly Span<ImageBinding> Tb = tb, Ib = ib;
        public BufferBinding* Pu, Ps;
        public ImageBinding* Pt, Pi;
    }

    /// <summary>Stage <paramref name="st"/>'s set 0 through <see cref="VkDefBindFill"/> into set <paramref name="i"/> of
    /// the caller's pinned stack memory, as Rust reads a bind set.</summary>
    private static RustAlloyFogBindSet VkDefSet(ref VkDefSetMem m, int i, VkDefStage st, ImageId img0, ImageId img1, int loose,
                                                int pass, BufferId slots, bool shadowOn = false, bool moverOccOn = false,
                                                ImageId lightVol = default, bool depthOn = true, ImageId folAlbedo = default,
                                                ImageId folNormal = default)
    {
        int u = i * (int)UboSlots.Budget, sv = i * (int)SsboSlots.Budget;
        int tv = i * (int)VkBackend.SampledSlots, iv = i * (int)VkBackend.ImageSlots;
        (int nu, int ns, int nt, int ni) = VkDefBindFill(st, img0, img1, loose, pass, slots,
            m.Ub.Slice(u, (int)UboSlots.Budget), m.Sb.Slice(sv, (int)SsboSlots.Budget),
            m.Tb.Slice(tv, (int)VkBackend.SampledSlots), m.Ib.Slice(iv, (int)VkBackend.ImageSlots),
            shadowOn: shadowOn, moverOccOn: moverOccOn, depthOn: depthOn, lightVol: lightVol, folAlbedo: folAlbedo,
            folNormal: folNormal);
        return new RustAlloyFogBindSet { Uniforms = m.Pu + u, Storage = m.Ps + sv, Sampled = m.Pt + tv, StorageImages = m.Pi + iv,
                                         Nu = (uint)nu, Ns = (uint)ns, Nt = (uint)nt, Ni = (uint)ni };
    }

    /// <summary>The walk's list source (<c>cx_core::alloy::pass::deferred::tiles</c>): 1 each tile's list gathered off
    /// the froxel table, 2 every light of the area tested per tile on a frame with no table, 0 each pixel's own froxel
    /// list -- <c>light.deferredtiles</c> off, or an area with more lights than the tile's bitmasks span.</summary>
    internal static int VkDefTiles(bool tiles, bool table, int lights)
        => RustHost.cxrs_alloy_deferred_tiles(tiles ? (byte)1 : (byte)0, table ? (byte)1 : (byte)0, lights);

    /// <summary><paramref name="define"/> with the walk's wave lockstep added where <paramref name="vk"/> runs it.</summary>
    private static string? VkDefWaveOr(VkBackend vk, string? define)
        => !vk.WaveOps ? define : define == null ? VkDefWave : define + "\n" + VkDefWave;

    /// <summary>The one cx.log line a device without wave operations gets, the first time; null after it, and on a
    /// device with them (<c>cx_core::alloy::pass::deferred::WAVE_NOTE</c>).</summary>
    internal static string? VkDefWaveNote(bool waveOps, ref bool noted)
    {
        const int cap = 256;
        byte said = noted ? (byte)1 : (byte)0;
        byte* buf = stackalloc byte[cap];
        nuint n = RustHost.cxrs_alloy_deferred_wave_note(waveOps ? (byte)1 : (byte)0, &said, buf, (nuint)cap);
        noted = said != 0;
        return n == 0 ? null : Encoding.UTF8.GetString(buf, (int)n);
    }

    /// <summary><see cref="VkDefStatsLanded"/>, made once: a sampled frame allocates no delegate.</summary>
    private static readonly Action<int, bool> VkDefStatsLanded = OnVkDefStats;

    /// <summary>Sample <paramref name="gen"/>'s counters landed: Rust reads the walk's three for the period line.</summary>
    private static void OnVkDefStats(int gen, bool ran)
    {
        VkBackend? dev = _vkdef.Dev;
        RustHost.cxrs_alloy_deferred_stats_landed(dev?.Handle ?? 0, (uint)gen, ran && dev != null ? (byte)1 : (byte)0);
    }

    /// <summary>The period line's lights per pixel, off the last sampled frame.</summary>
    internal static string VkDefWalked()
    {
        uint* w = stackalloc uint[3];
        RustHost.cxrs_alloy_deferred_walked(w);
        return DeferredLights.WalkedText(w[0], w[1], w[2]);
    }

    /// <summary>Ensure <see cref="VkDeferredState.Block"/> exists on <paramref name="vk"/> without building the
    /// opaque deferred stages (used by <see cref="VkOitFoliageLight"/> when <c>light.deferred 0</c>).</summary>
    private static bool VkDefEnsureBlock(VkBackend vk)
    {
        VkDeferredState d = VkDefOn(vk);
        RustAlloyDeferredOut o;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < VkFogMaxRounds; round++)
        {
            _ = RustHost.cxrs_alloy_deferred_block(vk.Handle, lastTry ? (byte)1 : (byte)0, &o);
            VkDefSee(d, in o);
            if (o.Status == RustHost.PassReady) return true;
            if (o.Status != RustHost.PassNeedRoom
                || !vk.MakeRoom(Std140.BlockBytes<DeferredBlock>(), ref evictions, ref lastTry)) return false;
        }
        return false;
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
        VkDeferredState d = VkDefOn(vk);
        return VkDefGbufProgReady(vk, s, VkPrograms.Id.LitDeferredNoSun, "LitDeferredNoSun",
                                  ref d.SunGbuf, ref d.SunGbufBase, ref d.SunGbufFailed, log);
    }

    /// <summary>Ensure the <c>CX_SUN_SOFT</c>-stripped G-buffer program (<see cref="VkPrograms.Id.LitDeferredNoSoft"/>)
    /// is ready on <paramref name="vk"/> (used whenever <c>CascadeCount == 0</c> and inline sun or snow probe terms remain active).</summary>
    private static bool VkDefNoSoftGbufReady(VkBackend vk, VkColourState s, ExtenderLog log)
    {
        VkDeferredState d = VkDefOn(vk);
        return VkDefGbufProgReady(vk, s, VkPrograms.Id.LitDeferredNoSoft, "LitDeferredNoSoft",
                                  ref d.NoSoftGbuf, ref d.NoSoftGbufBase, ref d.NoSoftGbufFailed, log);
    }

    /// <summary>Ensure both the dedicated deferred sun compute pass and the sun-stripped G-buffer program are ready
    /// on <paramref name="vk"/>. False falls back cleanly to inline sun in <see cref="VkPrograms.Id.LitDeferred"/>.</summary>
    private static bool VkDefSunReady(VkBackend vk, VkColourState s, ExtenderLog log)
    {
        VkDeferredState d = VkDefOn(vk);
        if (!VkDefEnsure(vk, d, RustHost.DefWantSun, log) || (d.Ready & RustHost.DefWantSun) == 0) return false;
        return VkDefGbufProgReady(vk, s, VkPrograms.Id.LitDeferredNoSun, "LitDeferredNoSun",
                                  ref d.SunGbuf, ref d.SunGbufBase, ref d.SunGbufFailed, log);
    }

    /// <summary>The consumers of the three surface records: the walk, its shadow pass, mover debt, the baked
    /// tile-light volume, and the dedicated deferred sun pass.</summary>
    internal static bool NeedsSurfaceRecords(int lights, bool debt, bool film, bool vol = false, bool sun = false)
        => RustHost.cxrs_alloy_deferred_needs_records(lights, debt ? (byte)1 : (byte)0, film ? (byte)1 : (byte)0,
                                                      vol ? (byte)1 : (byte)0, sun ? (byte)1 : (byte)0) != 0;

    /// <summary>Only the embedded stages understand a 1x1 stand-in. A true 1x1 viewport writes normally.</summary>
    internal static bool FullLightRecord(bool reader, bool externalWalk, bool externalFilm, int w, int h)
        => RustHost.cxrs_alloy_deferred_full_record(reader ? (byte)1 : (byte)0, externalWalk ? (byte)1 : (byte)0,
                                                    externalFilm ? (byte)1 : (byte)0, w, h) != 0;

    /// <summary>This frame's light records into the device's copy, grown when a denser area arrives. The bytes are
    /// the rig's own staging, so the two devices walk identical records. False when Rust refused the buffer (said there).</summary>
    private static bool VkDefLights(VkBackend vk, CommandList cl, ReadOnlySpan<byte> rig, int uploadGen, ExtenderLog log)
    {
        VkDeferredState d = VkDefOn(vk);
        RustAlloyDeferredOut o;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < VkFogMaxRounds; round++)
        {
            fixed (byte* pr = rig)
                _ = RustHost.cxrs_alloy_deferred_light_rig(vk.Handle, pr, (nuint)rig.Length, uploadGen, lastTry ? (byte)1 : (byte)0, &o);
            int r = VkDefSettle(vk, d, in o, Math.Max(rig.Length, 64), ref evictions, ref lastTry, log);
            if (r < 0) return false;
            if (r == 0) continue;
            cl.AppendRust(o.Bytes);
            return true;
        }
        return false;
    }

    /// <summary>True when this frame's mover debt dispatches (<c>cx_moverdebt</c>/<c>cx_moverapply</c>) will run -- used
    /// ahead of the G-buffer pass to skip per-fragment <c>uLmC</c> fetches when no static light owes a mover shadow.</summary>
    internal static bool VkMoverDebtActive()
    {
        ReadOnlySpan<float> rig = AlloyLights.Staged;
        float[] dynPage = CasterPass.CubeDynPage;
        fixed (float* pr = rig, pd = dynPage)
            return RustHost.cxrs_alloy_deferred_debt_owed(pr, (nuint)rig.Length, CasterPass.CubeCount, pd, (nuint)dynPage.Length,
                                                          LightmapBake.MoverMode, CasterPass.CubesFresh ? (byte)1 : (byte)0) != 0;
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
