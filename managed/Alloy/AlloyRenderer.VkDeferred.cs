using System;
using System.Numerics;
using System.Text;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The deferred path on Vulkan (ADR 0029): the shim over the Rust pass (<c>rust/cx_alloy/src/deferred</c>), which owns
/// the light records and their upload, the counters and their readback, the block, the light record, the visibility
/// record and the mover occlusion, the ten stages' pipelines, and the six dispatches -- the sun, the visibility record,
/// the mover debt, the walk (or its in-loop-tap or wave variant) and the film. This file loads the stages Rust
/// asks for, keeps their reflection, gathers what their dispatches read (<see cref="VkDispatch"/> has Rust fill and bind
/// them) and splices the recorded commands in place.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The deferred path's reflection and ids on one device, replaced whole with the device; the objects
    /// themselves are the Rust pass's.</summary>
    private sealed class VkDeferredState
    {
        public VkBackend? Dev;
        /// <summary>This frame's walk wrote <see cref="LightRec"/>.</summary>
        public bool Wrote;
        /// <summary>Each Rust slot's reflection (<c>RustHost.DefSlot*</c>): the declarations and loose block of the stage
        /// whose pipeline Rust holds.</summary>
        public readonly VkDefStage?[] Stages = new VkDefStage?[RustHost.DefSlots];
        /// <summary>The slots whose pipeline Rust holds, as its last answer said.</summary>
        public ushort Ready;
        /// <summary>The dry/rain G-buffer program compiled without inline sun shadows (<see cref="ProgId.LitDeferredNoSun"/>)
        /// and the <c>CX_SUN_SOFT</c>-stripped G-buffer program (<see cref="ProgId.LitDeferredNoSoft"/>), each paired
        /// with the base <see cref="ProgId.LitDeferred"/> instance it was derived from so shader/content reloads invalidate it.</summary>
        public VkProg? SunGbuf, SunGbufBase, NoSoftGbuf, NoSoftGbufBase;
        /// <summary>True on the current frame when the sun stage must run, when G-buffer binds <see cref="SunGbuf"/>,
        /// or when G-buffer binds <see cref="NoSoftGbuf"/>.</summary>
        public bool SunActive, SunGbufActive, NoSoftGbufActive;
        public bool SunGbufFailed, NoSoftGbufFailed;
        /// <summary>What lies on this frame's surfaces (<see cref="VkSurfaces"/>), how many batches a cut could draw, and how many it
        /// did.</summary>
        public Surfaces Surfaces;
        public int Cuttable, Cut;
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

    /// <summary>Drop every deferred compute stage on <paramref name="vk"/> (a shader reload) while keeping the buffers
    /// and images, and lift a stand-down.</summary>
    private static void VkDefDropPrograms(VkBackend vk)
    {
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassDeferred);
        VkDeferredState d = _vkdef;
        if (d.Dev != vk) return;
        VkDefStagesGo(d);
        VkProgFree(vk, d.SunGbuf);
        VkProgFree(vk, d.NoSoftGbuf);
        d.SunGbuf = null;
        d.SunGbufBase = null;
        d.NoSoftGbuf = null;
        d.NoSoftGbufBase = null;
        d.SunActive = false;
        d.SunGbufActive = false;
        d.NoSoftGbufActive = false;
        d.Surfaces = Surfaces.Any;
        d.SunGbufFailed = false;
        d.NoSoftGbufFailed = false;
    }

    /// <summary>Lets go of every stage's reflection: Rust dropped the pipelines.</summary>
    private static void VkDefStagesGo(VkDeferredState d)
    {
        for (int i = 0; i < d.Stages.Length; i++) VkDefLetGo(ref d.Stages[i]);
        d.Ready = 0;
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

    /// <summary>The stages Rust asked for, loaded, with their reflection kept here: each slot ends loaded or refused (Rust says
    /// which refusals stand the path down), so the next ask does not repeat. Cold: once per device and shader reload.</summary>
    private static void VkDefLoad(VkBackend vk, VkDeferredState d, ushort need)
    {
        for (byte slot = 0; slot < RustHost.DefSlots; slot++)
        {
            if ((need & (1 << slot)) == 0) continue;
            VkDefLetGo(ref d.Stages[slot]);
            d.Stages[slot] = VkDefLoaded(vk, RustHost.PassDeferred, slot);
        }
        vk.WakeLinkerIfQueued();   // a pipeline linked from libraries left its optimised link queued
    }

    /// <summary>One answer of a round loop: 1 settled, 0 ask again (the stages loaded or room made), -1 give up.</summary>
    private static int VkDefSettle(VkBackend vk, VkDeferredState d, in RustAlloyDeferredOut o, long room, ref int evictions,
                                   ref bool lastTry)
    {
        VkDefSee(d, in o);
        switch (o.Status)
        {
            case RustHost.PassReady or RustHost.PassRecorded: return 1;
            case RustHost.PassNeedPrograms: VkDefLoad(vk, d, o.Need); return 0;
            case RustHost.PassNeedRoom: return vk.MakeRoom(room, ref evictions, ref lastTry) ? 0 : -1;
            default: return -1;
        }
    }

    /// <summary>Every slot Rust holds a pipeline for has its reflection here. False when one lost it (a device change
    /// the shim saw first): Rust drops its pipelines too, and the next ask builds both again together.</summary>
    private static bool VkDefHeld(VkBackend vk, VkDeferredState d, ushort ready)
    {
        for (int i = 0; i < RustHost.DefSlots; i++)
        {
            if ((ready & (1 << i)) == 0 || d.Stages[i] != null) continue;
            RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassDeferred);
            VkDefStagesGo(d);
            return false;
        }
        return true;
    }

    /// <summary>The device's base stages (and the optional ones of <paramref name="want"/>), its counters and block.
    /// False when Rust stood the path down (said there): a deferred frame with no walk would leave every twin-drawn
    /// surface unlit by its point lights.</summary>
    private static bool VkDefEnsure(VkBackend vk, VkDeferredState d, ushort want)
    {
        RustAlloyDeferredOut o;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < VkFogMaxRounds; round++)
        {
            _ = RustHost.cxrs_alloy_deferred_ensure(vk.Handle, want, vk.WaveOps ? (byte)1 : (byte)0, lastTry ? (byte)1 : (byte)0, &o);
            int r = VkDefSettle(vk, d, in o, Std140.BlockBytes<DeferredBlock>(), ref evictions, ref lastTry);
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
                                    in Matrix4x4 proj, int* viewport, float near, float far, BufferId slots)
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
            Kinds = (byte)_vkc.KindsWritten,
        };
        ReadOnlySpan<float> rig = AlloyLights.Staged;
        ReadOnlySpan<float> dynPage = CasterPass.CubeDynPage.AsSpan();
        RustAlloyDeferredBegin b;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; ; round++)
        {
            if (round == VkFogMaxRounds) return;
            fr.LastTry = lastTry ? (byte)1 : (byte)0;
            fixed (float* pr = rig, pd = dynPage)
                _ = RustHost.cxrs_alloy_deferred_begin(vk.Handle, &fr, pr, (nuint)rig.Length, pd, (nuint)dynPage.Length, &b);
            int r = VkDefSettle(vk, d, in b.Out, Math.Max((long)rig.Length * sizeof(float), 64), ref evictions, ref lastTry);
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
        bool vol = walk.TakesVolume && VkDefTiles(Lighting.DeferredTiles.V, table, v.Live) != 0
                && VkLightVolReady(vk, in v, out fillVol);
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

        // every stage's block staged and its set 0 filled, then the arena range they took sent ahead of the first dispatch
        // reading it: the record writer, the debt, the sun, the walk, the film, the volume's fill
        ImageId lightRecord = new(p.LightRecord);
        VkDefStage? shSt = shadowOn ? d.Stages[RustHost.DefSlotShadow] : null, dbSt = anyPoint && debt ? d.Stages[RustHost.DefSlotDebt] : null;
        var g = new VkDefShare { Rw = rw, Rh = rh, Div = div, ShadowLights = shadowLights, ShadowTiles = p.ShadowTiles, Count = sample,
                                 Debt = debt, Shadow = shadowOn, Vol = vol, LightVolMap = vol ? VkLightVolMap(in v) : default };
        g.S.Add(shSt);
        g.S.Add(dbSt);
        g.S.Add(sun ? sunSt : null);
        if (anyPoint)
        {
            g.S.Add(walk);
            g.S.Add(film ? filmSt : null);
            g.S.Add(fillVol ? _vkLightVol.Fill : null);
        }
        VkDefShared(ref g, in invVp, in proj, in view, viewport, near, far, slots);
        int arena0 = s.ArenaUsed;
        BufferBinding* ub = stackalloc BufferBinding[VkDefSets * (int)UboSlots.Budget], sb = stackalloc BufferBinding[VkDefSets * (int)SsboSlots.Budget];
        ImageBinding* tb = stackalloc ImageBinding[VkDefSets * (int)VkBackend.SampledSlots], ib = stackalloc ImageBinding[VkDefSets * (int)VkBackend.ImageSlots];
        var room = new VkSetRoom(ub, sb, tb, ib);
        RustAlloyFogBindSet shSet = room[0], dbSet = room[1], sunSet = room[2], wkSet = room[3], fmSet = room[4], volSet = room[5];
        if (shSt != null && !VkDefDispatch(shSt, RustHost.DefSlotShadow, ref g, lightRecord, &shSet, out _)
            || dbSt != null && !VkDefDispatch(dbSt, RustHost.DefSlotDebt, ref g, lightRecord, &dbSet, out _)
            || sun && !VkDefDispatch(sunSt!, RustHost.DefSlotSun, ref g, lightRecord, &sunSet, out _)
            || anyPoint && !VkDefDispatch(walk, b.Walk, ref g, lightRecord, &wkSet, out _)
            || anyPoint && film && !VkDefDispatch(filmSt, b.Film, ref g, lightRecord, &fmSet, out _)
            || anyPoint && fillVol && !VkLightVolDispatch(in v, ref g.S, &volSet, out _))
        {
            VkArenaAbandon(arena0);
            return;
        }
        VkArenaUpload(cl, arena0);

        var dv = new RustAlloyDeferredView
        {
            InvVp = invVp, Proj = proj, View = view, Eye = camToWorld.Translation,
            X = viewport[0], Y = viewport[1], W = w, H = h, Kinds = (int)_vkc.KindsWritten,
        };
        RustAlloyDeferredOut o;
        if (RustHost.cxrs_alloy_deferred_head(&dv, sun ? &sunSet : null, &o) != RustHost.PassRecorded) return;
        cl.AppendRust(o.Bytes);
        VkBindTally.Count(VkBindBy.Compute, o.Binds);
        if (!anyPoint) return;
        if (fillVol) VkLightVolFill(cl, &volSet);
        if (RustHost.cxrs_alloy_deferred_tail(shadowOn ? &shSet : null, debt ? &dbSet : null, &wkSet, film ? &fmSet : null, &o)
            != RustHost.PassRecorded)
            return;
        cl.AppendRust(o.Bytes);
        VkBindTally.Count(VkBindBy.Compute, o.Binds);
        if (vol) VkLightVolWalked(in v);
        d.Wrote = o.Wrote != 0;
        if (o.StatsGen != 0) cl.WhenDone(VkDefStatsLanded, (int)o.StatsGen);
    }

    /// <summary>The bind sets one deferred frame fills: the record writer, the debt, the sun, the walk, the film and the baked
    /// volume's fill.</summary>
    private const int VkDefSets = 6;

    /// <summary>What one deferred frame's dispatches share, and what tells them apart.</summary>
    private struct VkDefShare
    {
        public VkShade S;
        /// <summary>The visibility record's size, how many pixels a side one of its own covers, and the lights and tiles its
        /// writer walks.</summary>
        public int Rw, Rh, Div, ShadowLights, ShadowTiles;
        /// <summary>The walk counts, reads the mover debt, the visibility record, and the baked lights' volume, whose
        /// lights the walk and the film then leave out.</summary>
        public bool Count, Debt, Shadow, Vol;
        public Vector4 LightVolMap;
    }

    /// <summary>The values every dispatch of a deferred frame takes, read once for them.</summary>
    private static void VkDefShared(ref VkDefShare g, in Matrix4x4 invVp, in Matrix4x4 proj, in Matrix4x4 view, int* viewport,
                                    float near, float far, BufferId slots)
    {
        // the pass block is filled from the same frame state and viewport as the colour pass's binds, so the walk reads
        // the cluster lookup and the light curve that pass drew with
        VkShadeRead(ref g.S, viewport, near, far, slots);
        ref RustAlloyDispatchTerms t = ref g.S.Terms;
        (t.InvVp, t.Proj, t.View) = (invVp, proj, view);
        t.Rect = new Int4(viewport[0], viewport[1], viewport[2], viewport[3]);
        t.ShSize = new Int2(g.Rw, g.Rh);
        (t.ShRes, t.LightCount, t.Tiles) = (g.Div, g.ShadowLights, g.ShadowTiles);
    }

    /// <summary>Stage <paramref name="st"/> of slot <paramref name="slot"/> filled, staged and bound for this frame, the walk
    /// and the film writing <paramref name="lightRecord"/>. False when it must sit out.</summary>
    private static bool VkDefDispatch(VkDefStage st, int slot, ref VkDefShare g, ImageId lightRecord, RustAlloyFogBindSet* set,
                                      out RustAlloyStaged at)
    {
        VkDeferredState d = _vkdef;
        VkColourState s = _vkc;
        bool walk = slot is RustHost.DefSlotWalk or RustHost.DefSlotInLoop or RustHost.DefSlotWave or RustHost.DefSlotKind or RustHost.DefSlotKindWave;
        bool film = slot is RustHost.DefSlotFilm or RustHost.DefSlotWaveFilm;
        ref RustAlloyDispatchTerms t = ref g.S.Terms;
        t.Kind = slot == RustHost.DefSlotShadow ? RustHost.DispatchRecord : RustHost.DispatchShade;
        t.BinCap = g.Vol && (walk || film) ? AlloyLights.LiveBinCap : AlloyLights.EffectiveBinCap;
        t.WalkCount = walk && g.Count ? 1 : 0;
        t.MoverOcc = walk && g.Debt ? 1 : 0;
        t.LightVolMap = walk ? g.LightVolMap : default;
        t.SunMedia = slot == RustHost.DefSlotSun ? 0f : 1f;
        RustAlloyDispatchCall c = default;
        c.Images = slot switch
        {
            RustHost.DefSlotShadow => new RustAlloyDispatchImages { First = d.ShVis, Second = d.ShKey },
            RustHost.DefSlotDebt => new RustAlloyDispatchImages { First = d.MoverOcc },
            RustHost.DefSlotSun => new RustAlloyDispatchImages { First = s.Hdr },
            _ => new RustAlloyDispatchImages { First = s.Hdr, Second = lightRecord },
        };
        c.Images.Depth = s.Depth;
        if (walk)
        {
            if (g.Shadow) (c.Images.ShadowVis, c.Images.ShadowKey) = (d.ShVis, d.ShKey);
            if (g.Debt) c.Images.MoverOcc = d.MoverOcc;
            if (g.Vol) c.Images.LightVol = _vkLightVol.Image;
        }
        fixed (float* pl = d.SlotLight)
        {
            c.Slots = pl;
            c.NSlots = (uint)d.SlotLight.Length;
            return VkDispatch(st, ref g.S, ref c, set, out at);
        }
    }

    /// <summary>The walk's list source (<c>cx_core::alloy::pass::deferred::tiles</c>): 1 each tile's list gathered off
    /// the froxel table, 2 every light of the area tested per tile on a frame with no table, 0 each pixel's own froxel
    /// list -- <c>light.deferredtiles</c> off, or an area with more lights than the tile's bitmasks span.</summary>
    internal static int VkDefTiles(bool tiles, bool table, int lights)
        => RustHost.cxrs_alloy_deferred_tiles(tiles ? (byte)1 : (byte)0, table ? (byte)1 : (byte)0, lights);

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

    /// <summary>Ensure a lazy G-buffer variant (<see cref="ProgId.LitDeferredNoSun"/> or
    /// <see cref="ProgId.LitDeferredNoSoft"/>) matches the current <see cref="ProgId.LitDeferred"/>
    /// instance and is compiled on <paramref name="vk"/>, its pipelines into <paramref name="targets"/> with it: until the
    /// workers have them <see cref="ProgId.LitDeferred"/> draws the same, sun and all, so the frame owes nothing.</summary>
    private static bool VkDefGbufProgReady(VkBackend vk, VkColourState s, VkTargets targets, ProgId id, ref VkProg? prog, ref VkProg? baseProg,
                                           ref bool failed)
    {
        VkProg? curBase = s.Progs[(int)ProgId.LitDeferred];
        if (baseProg != curBase)
        {
            VkProgFree(vk, prog);
            prog = null;
            baseProg = curBase;
            failed = false;
        }
        if (prog == null && !failed)
        {
            prog = VkGet(vk, id);
            failed = prog == null;
        }
        if (prog == null) return false;
        bool made = true;
        for (int f = 0; f < MeshArena.Formats; f++)
            if (!MeshArena.VkVbo((MeshArena.Fmt)f).IsNull && !s.Layouts[f].IsNull)
                made &= VkPipeline(prog, f, targets, 0) == WorldPipe.Made;
        return made;
    }

    /// <summary>Ensure the sun-stripped G-buffer program (<see cref="ProgId.LitDeferredNoSun"/>) is ready
    /// on <paramref name="vk"/> (used for dry/rain nights with zero sun diffuse without launching <c>cx_defsun_cs</c>).</summary>
    private static bool VkDefNoSunGbufReady(VkBackend vk, VkColourState s, VkTargets targets)
    {
        VkDeferredState d = VkDefOn(vk);
        return VkDefGbufProgReady(vk, s, targets, ProgId.LitDeferredNoSun, ref d.SunGbuf, ref d.SunGbufBase, ref d.SunGbufFailed);
    }

    /// <summary>Ensure the <c>CX_SUN_SOFT</c>-stripped G-buffer program (<see cref="ProgId.LitDeferredNoSoft"/>)
    /// is ready on <paramref name="vk"/> (used whenever <c>CascadeCount == 0</c> and inline sun or snow probe terms remain active).</summary>
    private static bool VkDefNoSoftGbufReady(VkBackend vk, VkColourState s, VkTargets targets)
    {
        VkDeferredState d = VkDefOn(vk);
        return VkDefGbufProgReady(vk, s, targets, ProgId.LitDeferredNoSoft, ref d.NoSoftGbuf, ref d.NoSoftGbufBase, ref d.NoSoftGbufFailed);
    }

    /// <summary>Ensure both the dedicated deferred sun compute pass and the sun-stripped G-buffer program are ready
    /// on <paramref name="vk"/>. False falls back cleanly to inline sun in <see cref="ProgId.LitDeferred"/>.</summary>
    private static bool VkDefSunReady(VkBackend vk, VkColourState s, VkTargets targets, ExtenderLog log)
    {
        VkDeferredState d = VkDefOn(vk);
        if (!VkDefEnsure(vk, d, RustHost.DefWantSun) || (d.Ready & RustHost.DefWantSun) == 0) return false;
        return VkDefGbufProgReady(vk, s, targets, ProgId.LitDeferredNoSun, ref d.SunGbuf, ref d.SunGbufBase, ref d.SunGbufFailed);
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
    private static bool VkDefLights(VkBackend vk, CommandList cl, ReadOnlySpan<byte> rig, int uploadGen)
    {
        VkDeferredState d = VkDefOn(vk);
        RustAlloyDeferredOut o;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < VkFogMaxRounds; round++)
        {
            fixed (byte* pr = rig)
                _ = RustHost.cxrs_alloy_deferred_light_rig(vk.Handle, pr, (nuint)rig.Length, uploadGen, lastTry ? (byte)1 : (byte)0, &o);
            int r = VkDefSettle(vk, d, in o, Math.Max(rig.Length, 64), ref evictions, ref lastTry);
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
        ReadOnlySpan<float> dynPage = CasterPass.CubeDynPage.AsSpan();
        fixed (float* pr = rig, pd = dynPage)
            return RustHost.cxrs_alloy_deferred_debt_owed(pr, (nuint)rig.Length, CasterPass.CubeCount, pd, (nuint)dynPage.Length,
                                                          LightmapBake.MoverMode, CasterPass.CubesFresh ? (byte)1 : (byte)0) != 0;
    }

}
