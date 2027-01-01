using System;
using System.Diagnostics;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The weather's surface maps (<see cref="PassId.RainCover"/>'s consumers) on Vulkan, recorded after the caster bake
/// and ahead of every pass that reads them: the cover layer copied out of the sun array, its filtered moments, the
/// wetness map's latch and integrate, the shelter cache, the noise and ripple tiles and the print field -- the stages
/// GL runs, with <see cref="Weather"/> making every decision. Each map binds where a stage names it. The frame's copy and
/// dispatches are queued here and recorded by Rust in one call (<c>cx_alloy::wx_surface</c>, which holds the stages'
/// pipelines and the ripple tile's pacing); the images, samplers, loose blocks and the stages' reflection stay here.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The surface stages' reflection and the maps on one device, replaced whole with the device.</summary>
    private sealed class VkWxSurfState
    {
        public VkBackend? Dev;
        /// <summary>A sampler was refused (said once); the surfaces' LIVE line was said.</summary>
        public bool Failed, Live;
        public VkDefStage? Scat, Int, Shel, Noise, Rip, SnowDn, SnowBlur, Clump;
        public ImageId CoverDepth, Esm0, Esm1, Map, ShelTex, NoiseTex, RipTex, Track, SnowMap, SnowClump;
        public int CoverSize, EsmSize, MapSize, ShelSize, SnowMapSize;
        /// <summary>The noise tile, and the snow's lump tile, were written last frame and owe their mips, which an upload runs
        /// ahead of the next submit.</summary>
        public bool NoiseMips, ClumpMips;
        /// <summary>The snow field, the wetness map, the shelter cache and the ripple tile have been written since they were
        /// made or last moved back. One that has not is offered to no stage: it has no layout a render pass can sample, and
        /// the first bind of it inside a pass refuses the whole frame.</summary>
        public bool EsmHolds, MapHolds, ShelHolds, RipHolds;
        /// <summary>The move-backs as last seen of the snow field pair, the wetness map, the shelter cache, the noise tile, the ripple
        /// tile, the lump tile and the map of the ground under the snow.</summary>
        public int EsmMoves, MapMoves, ShelMoves, NoiseMoves, RipMoves, ClumpMoves, SnowMapMoves;
        public SamplerId Clamp, NearClamp, Tile, Print;
        /// <summary>This frame's dispatches for the one Rust record, each step's bindings in its own run of the binding
        /// arrays (<see cref="VkSetRoom"/>); the cover layer's copy ahead of them; whether the noise and lump tiles'
        /// top levels are among them.</summary>
        public readonly RustAlloyWxStep[] Steps = new RustAlloyWxStep[RustHost.WxMaxSteps];
        public readonly BufferBinding[] Ubo = new BufferBinding[RustHost.WxMaxSteps * (int)UboSlots.Budget];
        public readonly BufferBinding[] Ssbo = new BufferBinding[RustHost.WxMaxSteps * (int)SsboSlots.Budget];
        public readonly ImageBinding[] Sampled = new ImageBinding[RustHost.WxMaxSteps * (int)VkBackend.SampledSlots];
        public readonly ImageBinding[] Images = new ImageBinding[RustHost.WxMaxSteps * (int)VkBackend.ImageSlots];
        public int NSteps;
        public bool HasCopy, NoiseQueued, ClumpQueued;
        public CopyImageCmd Copy;
    }

    private static VkWxSurfState _vkWxs = new();

    /// <summary>Drop all weather-surface compute stages on <paramref name="vk"/> (Rust's pipelines and the reflection here)
    /// while preserving cached surface maps and samplers.</summary>
    private static void VkWxsDropPrograms(VkBackend vk)
    {
        VkWxSurfState s = _vkWxs;
        if (s.Dev != vk) return;
        VkDefStageFree(vk, ref s.Scat);
        VkDefStageFree(vk, ref s.Int);
        VkDefStageFree(vk, ref s.Shel);
        VkDefStageFree(vk, ref s.Noise);
        VkDefStageFree(vk, ref s.Rip);
        VkDefStageFree(vk, ref s.SnowDn);
        VkDefStageFree(vk, ref s.SnowBlur);
        VkDefStageFree(vk, ref s.Clump);
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassWxSurface);
        if (!s.NoiseTex.IsNull) { vk.Destroy(s.NoiseTex); s.NoiseTex = default; }
        if (!s.SnowClump.IsNull) { vk.Destroy(s.SnowClump); s.SnowClump = default; }
        s.NoiseMips = s.ClumpMips = false;
        s.NoiseMoves = s.ClumpMoves = 0;
        s.Failed = false;
    }

    /// <summary>The surface maps into <paramref name="cl"/>; nothing while the weather is off, interior or refused.</summary>
    private static void VkWeatherSurface(VkBackend vk, CommandList cl, ExtenderLog log)
    {
        VkWxSurfState s = _vkWxs;
        if (s.Dev != vk) { _vkWxs = s = new VkWxSurfState { Dev = vk }; Weather.VkReset(); }
        // ahead of the gates: the lit stages name the maps on frames that write none
        VkWxFollow(vk, s);
        if (Weather.TracksActiveVk) VkWxTrack(vk, s);
        VkWxSnowGround(vk, s, DbPassScene);
        if (!Weather.SurfacesVk || !VkWxsEnsure(vk, s, log)) return;
        int bake = Weather.CoverToFilterVk(out int mapSize, out int layer);
        if (bake >= 0) VkWxFilter(vk, cl, s, bake, mapSize, layer, log);
        VkWxMap(vk, cl, s, bake >= 0, log);
        if (Weather.ShelterStaleVk) VkWxShelter(vk, cl, s, Weather.ShelterSizeVk(s.CoverSize));
        VkWxTiles(vk, cl, s);
        bool noise = s.NoiseQueued, clump = s.ClumpQueued;
        if (!VkWxFlush(cl, s))
        {
            // nothing of the frame's maps was written: each is owed again, as after a move-back
            Weather.CoverLostVk();
            Weather.MapLostVk();
            Weather.ShelterLostVk();
            if (noise) VkWxNoiseLost(vk, s);
            if (clump) VkWxClumpLost(vk, s);
            return;
        }
        if (!s.Live && bake >= 0)
        {
            s.Live = true;
            log.Always($"AlloyRenderer: the Vulkan weather surfaces are LIVE -- the cover layer filtered at {s.EsmSize}px, "
                     + $"the wetness map at {s.MapSize}px, the shelter cache at {s.ShelSize}px");
        }
    }

    /// <summary>A map that moved back to device memory holds nothing: the moments filter again, the wetness map clears,
    /// the shelter cache bakes again and the noise and lump tiles are made anew.</summary>
    private static void VkWxFollow(VkBackend vk, VkWxSurfState s)
    {
        if (vk.MovedBack(ref s.EsmMoves, s.Esm0, s.Esm1)) { s.EsmHolds = false; Weather.CoverLostVk(); }
        if (vk.MovedBack(ref s.MapMoves, s.Map)) { s.MapHolds = false; Weather.MapLostVk(); }
        if (vk.MovedBack(ref s.ShelMoves, s.ShelTex)) { s.ShelHolds = false; Weather.ShelterLostVk(); }
        if (vk.MovedBack(ref s.RipMoves, s.RipTex)) { s.RipHolds = false; RustHost.cxrs_alloy_wx_surface_ripple_reset(); }
        if (vk.MovedBack(ref s.NoiseMoves, s.NoiseTex)) VkWxNoiseLost(vk, s);
        if (vk.MovedBack(ref s.ClumpMoves, s.SnowClump)) VkWxClumpLost(vk, s);
        if (vk.MovedBack(ref s.SnowMapMoves, s.SnowMap)) VkWxSnowGroundLost(vk, s);
    }

    /// <summary>The noise tile let go, to be made anew.</summary>
    private static void VkWxNoiseLost(VkBackend vk, VkWxSurfState s)
    {
        vk.Destroy(s.NoiseTex);
        s.NoiseTex = default; s.NoiseMips = false; s.NoiseMoves = 0;
        Weather.NoiseLostVk();
    }

    /// <summary>The snow's lump tile let go, to be made anew.</summary>
    private static void VkWxClumpLost(VkBackend vk, VkWxSurfState s)
    {
        vk.Destroy(s.SnowClump);
        s.SnowClump = default; s.ClumpMips = false; s.ClumpMoves = 0;
        Weather.ClumpLostVk();
    }

    /// <summary>What the weather owes once <paramref name="moved"/> has run between two frames' follows over these
    /// maps, as <see cref="Weather.LostForCheck"/> reads it; true in Noise or Clump also means the tile was let go.</summary>
    internal static (bool Cover, bool Map, bool Shelter, bool Noise, bool Clump) VkWxLosesForCheck(VkBackend vk, ImageId esm0, ImageId esm1,
                                                                                                    ImageId map, ImageId shel, ImageId noise, ImageId clump, Action moved)
    {
        var s = new VkWxSurfState { Dev = vk, Esm0 = esm0, Esm1 = esm1, Map = map, ShelTex = shel, NoiseTex = noise, SnowClump = clump };
        (bool cover, bool map2, bool shelter, bool noise2, bool clump2) = Weather.LostForCheck(() => VkWxFollow(vk, s), () => { moved(); VkWxFollow(vk, s); });
        return (cover, map2, shelter, noise2 && s.NoiseTex.IsNull, clump2 && s.SnowClump.IsNull);
    }

    /// <summary>Whether a stage that names the snow field, the wetness map, the shelter cache or the ripple tile is offered each
    /// of <paramref name="maps"/> (the snow field a pair, the rest one image each): as made, once a dispatch wrote them, and
    /// after <paramref name="moved"/> ran.</summary>
    internal static (string New, string Written, string Moved) VkWxOffersForCheck(VkBackend vk, ImageId[] maps, Action moved)
    {
        var s = new VkWxSurfState { Dev = vk, Esm0 = maps[0], Esm1 = maps[1], Map = maps[2], ShelTex = maps[3], RipTex = maps[4] };
        VkWxSurfState keep = _vkWxs;
        try
        {
            _vkWxs = s;
            string made = Offered(), written = "", after = "";
            Weather.LostForCheck(() => VkWxFollow(vk, s), () =>
            {
                foreach (ImageId i in maps) VkWxWrote(s, i);
                written = Offered();
                moved();
                VkWxFollow(vk, s);
                after = Offered();
            });
            return (made, written, after);
        }
        finally { _vkWxs = keep; }

        static string Offered()
        {
            string got = "";
            foreach (string name in (ReadOnlySpan<string>)["uCoverEsm", "uWxMap", "uWxShelter", "uWxRipple"])
                got += VkWxSampled(name, out _, out _) ? '1' : '0';
            return got;
        }
    }

    /// <summary>What a stage has of the map of the ground under the snow, a digit each (0 no image, 1 one that is not the area's, 2
    /// the map): before the first frame of <paramref name="scene"/>, once its map was sent, a frame on, after
    /// <paramref name="moveBack"/>, a frame on, then in <paramref name="next"/> and once that one's map was sent.</summary>
    internal static string VkWxSnowGroundForCheck(VkBackend vk, DbId scene, DbId next, Action<ImageId> moveBack)
    {
        var s = new VkWxSurfState { Dev = vk };
        VkWxSurfState keep = _vkWxs;
        try
        {
            _vkWxs = s;
            string got = Has() + Until(scene) + Frame(scene);
            moveBack(s.SnowMap);
            VkWxFollow(vk, s);
            got += Has() + Frame(scene);
            DbPassScene = next;
            return got + Has() + Until(next);
        }
        finally
        {
            vk.Destroy(s.SnowMap);
            vk.Destroy(s.Clamp);
            _vkWxs = keep;
        }

        static string Has() => !VkWxSampled("uSnowMap", out _, out _) ? "0" : Weather.SnowMapXf == default ? "1" : "2";

        string Frame(DbId of) { VkWxSnowGround(vk, s, of); return Has(); }

        string Until(DbId of)
        {
            for (int k = 0; k < 20000 && Frame(of) != "2"; k++) { }
            return Has();
        }
    }

    /// <summary>Whether a frame that owes the shelter cache but has no cover view leaves a cache image behind, over
    /// <paramref name="cover"/> as the plain cover depth.</summary>
    internal static bool VkWxShelterMakesForCheck(VkBackend vk, ImageId cover, int size)
    {
        var s = new VkWxSurfState { Dev = vk, CoverDepth = cover, CoverSize = size };
        Matrix4x4 keep = CasterPass.CoverVp;
        try
        {
            CasterPass.CoverVp = default;
            VkWxShelter(vk, null!, s, size);
            return !s.ShelTex.IsNull;
        }
        finally
        {
            CasterPass.CoverVp = keep;
            vk.Destroy(s.ShelTex);
        }
    }

    /// <summary>The samplers, made once per device, and the stages Rust holds, asked after once a frame: each compiled
    /// here when Rust wants it (through the compute path every resref takes, so a content override gets its guards and
    /// its fallback to the embedded stage), its reflection kept. A refusal is said once (by Rust for a stage) and the lit
    /// stage keeps its fallbacks (a hard cover compare, the per-fragment wetness, no ripples) until a shader reload.</summary>
    private static bool VkWxsEnsure(VkBackend vk, VkWxSurfState s, ExtenderLog log)
    {
        if (s.Failed) return false;
        if (s.Clamp.IsNull) s.Clamp = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.Nearest, Wrap.Clamp));
        if (s.NearClamp.IsNull) s.NearClamp = vk.CreateSampler(new SamplerDesc(Filter.Nearest, Filter.Nearest, MipMode.Nearest, Wrap.Clamp));
        if (s.Tile.IsNull) s.Tile = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.Linear, Wrap.Repeat));
        if (s.Print.IsNull) s.Print = vk.CreateSampler(new SamplerDesc(Filter.Nearest, Filter.Nearest, MipMode.Nearest, Wrap.Repeat));
        if (s.Clamp.IsNull || s.NearClamp.IsNull || s.Tile.IsNull || s.Print.IsNull)
        {
            s.Failed = true;
            log.Always("AlloyRenderer: a Vulkan weather surface sampler was REFUSED (logged above) -- no snow field, wetness "
                     + "map, shelter cache or ripples on Vulkan this session; the lit stage keeps its per-fragment fallbacks");
            return false;
        }
        for (int round = 0; round < 2; round++)
        {
            RustAlloyWxSurfaceBegin b;
            byte st = RustHost.cxrs_alloy_wx_surface_begin(vk.Handle, &b);
            // a state that never compiled the stages (a new one on this device, the golden's own) has no reflection
            // for the pipelines Rust holds: it compiles them again
            if (st == RustHost.PassReady && VkWxsHasStages(s)) return true;
            if (round > 0 || (st != RustHost.PassNeedPrograms && st != RustHost.PassReady)) return false;
            VkWxsLoad(vk, s);
        }
        return false;
    }

    private static bool VkWxsHasStages(VkWxSurfState s)
        => s.Scat != null && s.Int != null && s.Shel != null && s.Noise != null && s.Rip != null && s.SnowDn != null && s.SnowBlur != null
           && s.Clump != null;

    /// <summary>The eight stages loaded, their reflection kept here; the first refused stands every
    /// stage down. Cold: once per device and shader reload.</summary>
    private static void VkWxsLoad(VkBackend vk, VkWxSurfState s)
    {
        if ((s.Scat = VkWxsBuild(vk, s.Scat, RustHost.WxSlotScatter)) != null
            && (s.Int = VkWxsBuild(vk, s.Int, RustHost.WxSlotIntegrate)) != null
            && (s.Shel = VkWxsBuild(vk, s.Shel, RustHost.WxSlotShelter)) != null
            && (s.Noise = VkWxsBuild(vk, s.Noise, RustHost.WxSlotNoise)) != null
            && (s.Rip = VkWxsBuild(vk, s.Rip, RustHost.WxSlotRipple)) != null
            && (s.SnowDn = VkWxsBuild(vk, s.SnowDn, RustHost.WxSlotSnowDown)) != null
            && (s.SnowBlur = VkWxsBuild(vk, s.SnowBlur, RustHost.WxSlotSnowBlur)) != null)
            s.Clump = VkWxsBuild(vk, s.Clump, RustHost.WxSlotClump);
        vk.WakeLinkerIfQueued();
    }

    /// <summary>One stage loaded into Rust's <paramref name="slot"/>, replacing <paramref name="old"/>'s reflection;
    /// null, and every stage stood down, when no text built.</summary>
    private static VkDefStage? VkWxsBuild(VkBackend vk, VkDefStage? old, byte slot)
    {
        VkDefStageFree(vk, ref old);
        return VkDefLoaded(vk, RustHost.PassWxSurface, slot);
    }

    /// <summary>The cover layer out of the sun array into a plain depth image, then the three compute passes of the
    /// separable bimodal snow field -- <see cref="Weather"/>'s filter -- and the bake latched into the wetness map.</summary>
    private static void VkWxFilter(VkBackend vk, CommandList cl, VkWxSurfState s, int bake, int mapSize, int layer, ExtenderLog log)
    {
        int es = Weather.EsmSizeFor(mapSize);
        VkWxCoverImages(vk, s, mapSize, es, ImageUse.None, log);
        Weather.FilteredVk(bake, VkWxFilterRecord(cl, s, CasterPass.VkCascadeMap, layer, mapSize, es));
    }

    /// <summary>The plain cover depth at <paramref name="mapSize"/> and the snow field pair at <paramref name="es"/>, made
    /// anew when either side moved; the snow field takes <paramref name="extra"/> beside its storage use.</summary>
    private static void VkWxCoverImages(VkBackend vk, VkWxSurfState s, int mapSize, int es, ImageUse extra, ExtenderLog log)
    {
        if (s.CoverSize != mapSize || s.CoverDepth.IsNull)
        {
            vk.Destroy(s.CoverDepth);
            s.CoverDepth = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.D32F, mapSize, mapSize, 1, 1, 1, 1,
                                                        ImageUse.Sampled | ImageUse.CopyDst, "vk weather cover depth"));
            s.CoverSize = mapSize;
        }
        if (s.EsmSize != es || s.Esm0.IsNull)
        {
            vk.Destroy(s.Esm0); vk.Destroy(s.Esm1);
            s.Esm0 = VkWxImage(vk, Format.Rgba32F, es, ImageUse.Storage | extra, "vk weather snow field 0");
            s.Esm1 = VkWxImage(vk, Format.Rgba32F, es, ImageUse.Storage | extra, "vk weather snow field 1");
            s.EsmSize = es;
            s.EsmHolds = false;
            log.Info($"AlloyRenderer: the Vulkan bimodal snow field is {es}x{es} RGBA32F");
        }
    }

    /// <summary>Layer <paramref name="layer"/> of <paramref name="sun"/> copied into the plain cover depth, then the snow
    /// field's downsample and its two blurs over <paramref name="es"/> texels, queued for <see cref="VkWxFlush"/>; false
    /// when a map is missing or the arena is full.</summary>
    private static bool VkWxFilterRecord(CommandList cl, VkWxSurfState s, ImageId sun, int layer, int mapSize, int es)
    {
        if (sun.IsNull || s.CoverDepth.IsNull || s.Esm0.IsNull || s.Esm1.IsNull) return false;
        s.Copy = new CopyImageCmd(sun, new ImageRegion(0, 0, 0, layer), s.CoverDepth, new ImageRegion(0, 0, 0, 0), mapSize, mapSize, 1);
        s.HasCopy = true;
        return VkWxStep(cl, s, RustHost.WxSlotSnowDown, s.SnowDn!, Weather.SnowDown(es), s.Esm1, s.CoverDepth, es, es)
            && VkWxStep(cl, s, RustHost.WxSlotSnowBlur, s.SnowBlur!, Weather.SnowBlur(es, horizontal: true), s.Esm0, s.Esm1, es, es)
            && VkWxStep(cl, s, RustHost.WxSlotSnowBlur, s.SnowBlur!, Weather.SnowBlur(es, horizontal: false), s.Esm1, s.Esm0, es, es);
    }

    /// <summary>The wetness map's step: made or cleared on an area edge, latched from a new cover bake, integrated on
    /// its cadence -- <see cref="Weather.MapStepVk"/>'s decisions, in GL's order.</summary>
    private static void VkWxMap(VkBackend vk, CommandList cl, VkWxSurfState s, bool latch, ExtenderLog log)
    {
        int step = Weather.MapStepVk(out int size, out float dt);
        if (size > 0 && (s.MapSize != size || s.Map.IsNull))
        {
            vk.Destroy(s.Map);
            s.Map = VkWxImage(vk, Format.Rgba32F, size, ImageUse.Storage, "vk weather wetness map");
            s.MapSize = size;
            s.MapHolds = false;
            if (s.Map.IsNull) { Weather.MapRefusedVk(); return; }
        }
        if (s.Map.IsNull) return;
        if (step != 0) VkWxStep(cl, s, RustHost.WxSlotIntegrate, s.Int!, Weather.WetStep(dt, step == 1), s.Map, default, size, size);
        if (!latch || s.CoverDepth.IsNull || !Weather.WetScatter(out RustAlloyWetScatterTerms t, out int w, out int h)) return;
        VkWxStep(cl, s, RustHost.WxSlotScatter, s.Scat!, in t, s.Map, s.CoverDepth, w, h);
    }

    /// <summary>The shelter disk and snow drift, baked once per cover bake (or knob move) from the plain cover depth. Nothing is
    /// made without a cover view: rain's first tick is a density of 0, when no cover is wanted yet.</summary>
    private static void VkWxShelter(VkBackend vk, CommandList cl, VkWxSurfState s, int size)
    {
        if (size <= 0 || s.CoverDepth.IsNull || !Weather.Shelter(size, out RustAlloyShelterTerms t)) return;
        if (s.ShelSize != size || s.ShelTex.IsNull)
        {
            vk.Destroy(s.ShelTex);
            s.ShelTex = VkWxImage(vk, Format.Rgba16F, size, ImageUse.Storage, "vk weather shelter cache");
            s.ShelSize = size;
            s.ShelHolds = false;
            if (s.ShelTex.IsNull) return;
        }
        if (VkWxStep(cl, s, RustHost.WxSlotShelter, s.Shel!, in t, s.ShelTex, s.CoverDepth, size, size)) Weather.ShelteredVk();
    }

    /// <summary>The noise tile once per device and the lump tile once snow lies (their mips the frame after), and this frame's
    /// ripple tile while it rains.</summary>
    private static void VkWxTiles(VkBackend vk, CommandList cl, VkWxSurfState s)
    {
        if (s.NoiseMips) { vk.GenerateMips(s.NoiseTex); s.NoiseMips = false; Weather.NoiseDoneVk(); }
        else if (Weather.NoiseOwedVk && s.NoiseTex.IsNull)
        {
            int n = Weather.NoiseSizeVk;
            s.NoiseTex = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, n, n, 1, BitOperations.Log2((uint)n) + 1, 1, 1,
                                                      ImageUse.Sampled | ImageUse.Storage | ImageUse.CopySrc | ImageUse.CopyDst, "vk weather noise tile"));
            // one that was not written is let go, or nothing would ask for it again
            if (VkWxNoiseRecord(cl, s, n)) s.NoiseMips = true;
            else { vk.Destroy(s.NoiseTex); s.NoiseTex = default; }
        }
        if (s.ClumpMips) { vk.GenerateMips(s.SnowClump); s.ClumpMips = false; Weather.ClumpDoneVk(); }
        else if (Weather.ClumpOwedVk && s.SnowClump.IsNull)
        {
            int n = Weather.ClumpSizeVk;
            s.SnowClump = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, n, n, 1, BitOperations.Log2((uint)n) + 1, 1, 1,
                                                       ImageUse.Sampled | ImageUse.Storage | ImageUse.CopySrc | ImageUse.CopyDst, "vk snow lump tile"));
            if (VkWxClumpRecord(cl, s, n)) s.ClumpMips = true;
            else { vk.Destroy(s.SnowClump); s.SnowClump = default; }
        }
        float rate = Weather.RippleRateVk;
        if (rate <= 0f) { RustHost.cxrs_alloy_wx_surface_ripple_reset(); return; }
        int rs = Weather.RippleSizeVk;
        if (s.RipTex.IsNull)
        {
            s.RipTex = VkWxImage(vk, Format.Rg16F, rs, ImageUse.Storage, "vk weather ripple tile");
            s.RipHolds = false;
            RustHost.cxrs_alloy_wx_surface_ripple_reset();
        }
        // about 40 Hz at most: Rust paces the tile and marks it written once its dispatch records
        if (s.RipTex.IsNull || RustHost.cxrs_alloy_wx_surface_ripple_due(Stopwatch.GetTimestamp(), Stopwatch.Frequency) == 0) return;
        VkWxStep(cl, s, RustHost.WxSlotRipple, s.Rip!, Weather.Ripple(rate), s.RipTex, default, rs, rs);
    }

    /// <summary>The noise tile's <paramref name="n"/>-texel top level; false without the tile or with the arena full.</summary>
    private static bool VkWxNoiseRecord(CommandList cl, VkWxSurfState s, int n)
    {
        if (s.NoiseTex.IsNull || !VkWxStep(cl, s, RustHost.WxSlotNoise, s.Noise!, new RustAlloyWeatherNoiseTerms { Size = n }, s.NoiseTex, default, n, n))
            return false;
        s.NoiseQueued = true;
        return true;
    }

    /// <summary>The lump tile's <paramref name="n"/>-texel top level; false without the tile or with the arena full.</summary>
    private static bool VkWxClumpRecord(CommandList cl, VkWxSurfState s, int n)
    {
        if (s.SnowClump.IsNull || !VkWxStep(cl, s, RustHost.WxSlotClump, s.Clump!, new RustAlloyWeatherNoiseTerms { Size = n }, s.SnowClump, default, n, n))
            return false;
        s.ClumpQueued = true;
        return true;
    }

    /// <summary>Maximum rows per <c>UploadRegion</c> call: 256 rows of 1024 RGBA32F texels = 4 MiB, well inside one
    /// 8 MiB staging pool block.</summary>
    private const int TrackUploadChunkRows = 256;

    /// <summary>The print field, uploading only the dirty row spans whenever a print landed since the last frame.</summary>
    private static void VkWxTrack(VkBackend vk, VkWxSurfState s)
    {
        bool fresh = false;
        int t = Weather.TrackSizeVk;
        if (s.Track.IsNull)
        {
            if (!Weather.TrackPendingVk) return;
            if (s.Print.IsNull) s.Print = vk.CreateSampler(new SamplerDesc(Filter.Nearest, Filter.Nearest, MipMode.Nearest, Wrap.Repeat));
            if (s.Print.IsNull) return;
            s.Track = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba32F, t, t, 1, 1, 1, 1, ImageUse.Sampled | ImageUse.CopyDst, "vk weather prints"));
            if (s.Track.IsNull) return;
            fresh = true;
        }
        ReadOnlySpan<TrackTexel> field = Weather.TakeTrackDirtyVk(fresh, out int y0, out int h0, out int y1, out int h1);
        if (field.IsEmpty) return;
        UploadTrackSpan(vk, s.Track, field, t, y0, h0);
        UploadTrackSpan(vk, s.Track, field, t, y1, h1);
    }

    /// <summary>The map of the ground under the snow in <paramref name="scene"/>, sent whole when <see cref="Weather"/> has a new
    /// one or the image lost the last. An image that is there has been written, so a stage may be offered it.</summary>
    private static void VkWxSnowGround(VkBackend vk, VkWxSurfState s, DbId scene)
    {
        ReadOnlySpan<byte> map = Weather.SnowGroundFrameVk(scene, !s.SnowMap.IsNull, out int side);
        if (map.IsEmpty) return;
        if (s.SnowMapSize != side) VkWxSnowGroundLost(vk, s);
        if (s.Clamp.IsNull) s.Clamp = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.Nearest, Wrap.Clamp));
        if (s.SnowMap.IsNull)
            s.SnowMap = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, side, side, 1, 1, 1, 1, ImageUse.Sampled | ImageUse.CopyDst, "vk weather snow ground"));
        s.SnowMapSize = side;
        bool sent = !s.SnowMap.IsNull && !s.Clamp.IsNull;
        for (int row = 0; sent && row < side; row += TrackUploadChunkRows)
        {
            int n = Math.Min(side - row, TrackUploadChunkRows);
            sent = vk.UploadRegion(s.SnowMap, 0, 0, row, side, n, 0, map.Slice(row * side * 4, n * side * 4));
        }
        if (sent) { Weather.SnowGroundHeldVk(); return; }
        VkWxSnowGroundLost(vk, s);
        Weather.SnowGroundRefusedVk();
    }

    private static void VkWxSnowGroundLost(VkBackend vk, VkWxSurfState s)
    {
        vk.Destroy(s.SnowMap);
        (s.SnowMap, s.SnowMapSize, s.SnowMapMoves) = (default, 0, 0);
    }

    private static void UploadTrackSpan(VkBackend vk, ImageId img, ReadOnlySpan<TrackTexel> field, int size, int y, int rows)
    {
        for (int done = 0; done < rows;)
        {
            int n = Math.Min(rows - done, TrackUploadChunkRows);
            int row = y + done;
            vk.UploadRegion(img, 0, 0, row, size, n, 0, MemoryMarshal.AsBytes(field.Slice(row * size, n * size)));
            done += n;
        }
    }

    /// <summary>One dispatch over <paramref name="w"/> x <paramref name="h"/> texels writing <paramref name="target"/>, sampling
    /// <paramref name="cover"/> where the stage names <c>uCoverDepth</c> or <c>uSrc</c>: filled, staged and bound, its block sent
    /// ahead of it (no pass flush uploads these), and queued for <see cref="VkWxFlush"/>, which hands the target over for every
    /// later read. False when it must sit out: the arena is full (said), or Rust refused the stage.</summary>
    private static bool VkWxStep<T>(CommandList cl, VkWxSurfState s, byte slot, VkDefStage st, in T terms, ImageId target, ImageId cover, int w, int h)
        where T : unmanaged, IRustEffect
    {
        int k = s.NSteps;
        if (k >= s.Steps.Length) return false;
        Span<ImageBinding> from = stackalloc ImageBinding[2], to = stackalloc ImageBinding[(int)VkBackend.ImageSlots];
        int nf = 0, nt = 0;
        foreach (ref readonly RustAlloyPlanEntry e in st.Declared.AsSpan())
        {
            if (e.Class == RustAlloyPlanEntry.Image && nt < to.Length) to[nt++] = new ImageBinding(e.Binding, target);
            if (e.Class != RustAlloyPlanEntry.Sampled || cover.IsNull || nf >= from.Length) continue;
            string name = st.Opaques[e.Decl].Name;
            if (name == "uCoverDepth") from[nf++] = new ImageBinding(e.Binding, cover, s.Clamp);
            else if (name == "uSrc") from[nf++] = new ImageBinding(e.Binding, cover, s.NearClamp);
        }
        VkColourState c = _vkc;
        VkDispatchFrame(in st.Reads, default, out RustAlloyDispatchFrame frame);
        ref RustAlloyWxStep q = ref s.Steps[k];
        RustAlloyStaged at;
        fixed (BufferBinding* ubo = s.Ubo, ssbo = s.Ssbo)
        fixed (ImageBinding* sampled = s.Sampled, images = s.Images)
        {
            RustAlloyFogBindSet set = new VkSetRoom(ubo, ssbo, sampled, images)[k];
            if (!VkEffectDispatch(st, in terms, false, in frame.Binds, default, from[..nf], to[..nt], &set, out at)) return false;
            // the pointers are set again where the arrays are pinned, in the flush
            q = new RustAlloyWxStep { Set = set, Slot = slot, W = w, H = h, Target = target.Value };
        }
        cl.UpdateBuffer(c.Arena, at.Loose, c.ArenaBytes.Slice(at.Loose, st.BlockBytes));
        s.NSteps = k + 1;
        return true;
    }

    /// <summary>The frame's queued copy and dispatches recorded by Rust into <paramref name="cl"/>, then the queue
    /// emptied; true when they recorded or none were queued, false when none of them recorded.</summary>
    private static bool VkWxFlush(CommandList cl, VkWxSurfState s)
    {
        int n = s.NSteps;
        bool copy = s.HasCopy;
        s.NSteps = 0;
        s.HasCopy = false;
        s.NoiseQueued = s.ClumpQueued = false;
        if (n == 0 && !copy) return true;
        RustAlloyWxSurfaceOut o;
        byte st;
        CopyImageCmd cp = s.Copy;
        fixed (RustAlloyWxStep* steps = s.Steps)
        fixed (BufferBinding* ubo = s.Ubo, ssbo = s.Ssbo)
        fixed (ImageBinding* sampled = s.Sampled, images = s.Images)
        {
            var room = new VkSetRoom(ubo, ssbo, sampled, images);
            for (int k = 0; k < n; k++)
            {
                RustAlloyFogBindSet at = room[k];
                steps[k].Set.Uniforms = at.Uniforms;
                steps[k].Set.Storage = at.Storage;
                steps[k].Set.Sampled = at.Sampled;
                steps[k].Set.StorageImages = at.StorageImages;
            }
            st = RustHost.cxrs_alloy_wx_surface_record(copy ? &cp : null, steps, (uint)n, &o);
        }
        if (st == RustHost.PassIdle) return true;
        if (st != RustHost.PassRecorded) return false;
        cl.AppendRust(o.Bytes);
        VkBindTally.Count(VkBindBy.Effects, o.Binds);
        for (int k = 0; k < n; k++) VkWxWrote(s, new ImageId(s.Steps[k].Target));
        return true;
    }

    /// <summary>A dispatch into <paramref name="target"/> was recorded: the map may be offered to the stages that name it.</summary>
    private static void VkWxWrote(VkWxSurfState s, ImageId target)
    {
        if (target == s.Esm1) s.EsmHolds = true;
        else if (target == s.Map) s.MapHolds = true;
        else if (target == s.ShelTex) s.ShelHolds = true;
        else if (target == s.RipTex) s.RipHolds = true;
    }

    /// <summary>A square map image, sampled and written as <paramref name="use"/> says.</summary>
    private static ImageId VkWxImage(VkBackend vk, Format f, int size, ImageUse use, string label)
        => vk.CreateImage(new ImageDesc(ImageKind.Tex2D, f, size, size, 1, 1, 1, 1, ImageUse.Sampled | use, label));

    /// <summary>The surface map a stage's sampler names, with the sampler GL gives it; false for any other name or a
    /// map this frame does not hold -- the stage's own gate (a zero term) then keeps it from reading the stand-in.</summary>
    private static bool VkWxSampled(string name, out ImageId img, out SamplerId smp)
    {
        VkWxSurfState s = _vkWxs;
        (img, smp) = name switch
        {
            "uCoverEsm" => (s.EsmHolds ? s.Esm1 : default, s.NearClamp),
            "uWxMap" => (s.MapHolds ? s.Map : default, s.Clamp),
            "uWxShelter" => (s.ShelHolds ? s.ShelTex : default, s.Clamp),
            "uWxNoise" => (Weather.NoiseOwedVk ? default : s.NoiseTex, s.Tile),
            "uWxRipple" => (s.RipHolds ? s.RipTex : default, s.Tile),
            "uWxTrack" => (s.Track, s.Print),
            "uCoverDepth" => (s.CoverDepth, s.Clamp),
            "uSnowMap" => (s.SnowMap, s.Clamp),
            "uSnowClump" => (Weather.ClumpHeldVk ? s.SnowClump : default, s.Tile),
            "uSnowSheet" => (_vkSheet.Holds ? _vkSheet.Vertices : default, s.NearClamp),
            "uSnowGround" => (_vkSheet.Ground, s.NearClamp),
            _ => (default, default),
        };
        return !img.IsNull;
    }
}
