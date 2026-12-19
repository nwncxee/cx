using System;
using System.Diagnostics;
using System.Numerics;
using System.Runtime.InteropServices;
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
        public VkDefStage? Scat, Int, Shel, Noise, Rip, SnowDn, SnowBlur;
        public ImageId CoverDepth, Esm0, Esm1, Map, ShelTex, NoiseTex, RipTex, Track;
        public int CoverSize, EsmSize, MapSize, ShelSize;
        /// <summary>The noise tile was written last frame and owes its mips, which an upload runs ahead of the next submit.</summary>
        public bool NoiseMips;
        /// <summary>The move-backs as last seen of the snow field pair, the wetness map, the shelter cache, the noise tile and the ripple tile.</summary>
        public int EsmMoves, MapMoves, ShelMoves, NoiseMoves, RipMoves;
        public SamplerId Clamp, NearClamp, Tile, Print;
        /// <summary>This frame's dispatches for the one Rust record, each step's bindings in its own run of the binding
        /// arrays (<see cref="VkWxsUbos"/>, <see cref="VkWxsSamples"/> and <see cref="VkWxsImages"/> a step); the cover
        /// layer's copy ahead of them; whether the noise tile's top level is among them.</summary>
        public readonly RustAlloyWxStep[] Steps = new RustAlloyWxStep[RustHost.WxMaxSteps];
        public readonly BufferBinding[] Ubo = new BufferBinding[RustHost.WxMaxSteps * VkWxsUbos];
        public readonly ImageBinding[] Sampled = new ImageBinding[RustHost.WxMaxSteps * VkWxsSamples];
        public readonly ImageBinding[] Images = new ImageBinding[RustHost.WxMaxSteps * VkWxsImages];
        public int NSteps;
        public bool HasCopy, NoiseQueued;
        public CopyImageCmd Copy;
    }

    /// <summary>Bindings of each kind one surface step holds at most.</summary>
    private const int VkWxsUbos = 4, VkWxsSamples = 4, VkWxsImages = 2;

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
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassWxSurface);
        if (!s.NoiseTex.IsNull) { vk.Destroy(s.NoiseTex); s.NoiseTex = default; }
        s.NoiseMips = false;
        s.NoiseMoves = 0;
        s.Failed = false;
    }

    /// <summary>The surface maps into <paramref name="cl"/>; nothing while the weather is off, interior or refused.</summary>
    private static void VkWeatherSurface(VkBackend vk, CommandList cl, ExtenderLog log)
    {
        VkWxSurfState s = _vkWxs;
        if (s.Dev != vk) { _vkWxs = s = new VkWxSurfState { Dev = vk }; Weather.VkReset(); }
        if (Weather.TracksActiveVk) VkWxTrack(vk, s);
        if (!Weather.SurfacesVk || !VkWxsEnsure(vk, s, log)) return;
        VkWxFollow(vk, s);
        int bake = Weather.CoverToFilterVk(out int mapSize, out int layer);
        if (bake >= 0) VkWxFilter(vk, cl, s, bake, mapSize, layer, log);
        VkWxMap(vk, cl, s, bake >= 0, log);
        if (Weather.ShelterStaleVk) VkWxShelter(vk, cl, s, Weather.ShelterSizeVk(s.CoverSize));
        VkWxTiles(vk, cl, s);
        bool noise = s.NoiseQueued;
        if (!VkWxFlush(cl, s))
        {
            // nothing of the frame's maps was written: each is owed again, as after a move-back
            Weather.CoverLostVk();
            Weather.MapLostVk();
            Weather.ShelterLostVk();
            if (noise) VkWxNoiseLost(vk, s);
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
    /// the shelter cache bakes again and the noise tile is made anew.</summary>
    private static void VkWxFollow(VkBackend vk, VkWxSurfState s)
    {
        if (vk.MovedBack(ref s.EsmMoves, s.Esm0, s.Esm1)) Weather.CoverLostVk();
        if (vk.MovedBack(ref s.MapMoves, s.Map)) Weather.MapLostVk();
        if (vk.MovedBack(ref s.ShelMoves, s.ShelTex)) Weather.ShelterLostVk();
        if (vk.MovedBack(ref s.RipMoves, s.RipTex)) RustHost.cxrs_alloy_wx_surface_ripple_reset();
        if (vk.MovedBack(ref s.NoiseMoves, s.NoiseTex)) VkWxNoiseLost(vk, s);
    }

    /// <summary>The noise tile let go, to be made anew.</summary>
    private static void VkWxNoiseLost(VkBackend vk, VkWxSurfState s)
    {
        vk.Destroy(s.NoiseTex);
        s.NoiseTex = default; s.NoiseMips = false; s.NoiseMoves = 0;
        Weather.NoiseLostVk();
    }

    /// <summary>What the weather owes once <paramref name="moved"/> has run between two frames' follows over these
    /// maps, as <see cref="Weather.LostForCheck"/> reads it; true in Noise also means the tile was let go.</summary>
    internal static (bool Cover, bool Map, bool Shelter, bool Noise) VkWxLosesForCheck(VkBackend vk, ImageId esm0, ImageId esm1,
                                                                                        ImageId map, ImageId shel, ImageId noise, Action moved)
    {
        var s = new VkWxSurfState { Dev = vk, Esm0 = esm0, Esm1 = esm1, Map = map, ShelTex = shel, NoiseTex = noise };
        (bool cover, bool map2, bool shelter, bool noise2) = Weather.LostForCheck(() => VkWxFollow(vk, s), () => { moved(); VkWxFollow(vk, s); });
        return (cover, map2, shelter, noise2 && s.NoiseTex.IsNull);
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
            VkWxsLoad(vk, s, log);
        }
        return false;
    }

    private static bool VkWxsHasStages(VkWxSurfState s)
        => s.Scat != null && s.Int != null && s.Shel != null && s.Noise != null && s.Rip != null && s.SnowDn != null && s.SnowBlur != null;

    /// <summary>The seven stages compiled and handed to Rust, their reflection kept here; the first refused stands every
    /// stage down. Cold: once per device and shader reload.</summary>
    private static void VkWxsLoad(VkBackend vk, VkWxSurfState s, ExtenderLog log)
    {
        if ((s.Scat = VkWxsBuild(vk, s.Scat, RustHost.WxSlotScatter, "cx_wx_scat_c", "vk weather map scatter", log)) != null
            && (s.Int = VkWxsBuild(vk, s.Int, RustHost.WxSlotIntegrate, "cx_wx_int_c", "vk weather map integrate", log)) != null
            && (s.Shel = VkWxsBuild(vk, s.Shel, RustHost.WxSlotShelter, "cx_wx_shel_c", "vk weather shelter cache", log)) != null
            && (s.Noise = VkWxsBuild(vk, s.Noise, RustHost.WxSlotNoise, "cx_wx_noise_c", "vk weather noise tile", log)) != null
            && (s.Rip = VkWxsBuild(vk, s.Rip, RustHost.WxSlotRipple, "cx_wx_ripl_c", "vk weather ripple tile", log)) != null
            && (s.SnowDn = VkWxsBuild(vk, s.SnowDn, RustHost.WxSlotSnowDown, "cx_wx_snowdn_c", "vk weather snow downsample", log)) != null)
            s.SnowBlur = VkWxsBuild(vk, s.SnowBlur, RustHost.WxSlotSnowBlur, "cx_wx_snowblur_c", "vk weather snow blur", log);
        vk.WakeLinkerIfQueued();
    }

    /// <summary>One stage compiled into Rust's <paramref name="slot"/>, replacing <paramref name="old"/>'s reflection;
    /// null, and every stage stood down, when no text built.</summary>
    private static VkDefStage? VkWxsBuild(VkBackend vk, VkDefStage? old, byte slot, string resref, string label, ExtenderLog log)
    {
        VkDefStageFree(vk, ref old);
        nint dev = vk.Handle;
        bool Load(byte[] spirv, bool last)
        {
            fixed (byte* p = spirv)
                return RustHost.cxrs_alloy_program_load(dev, RustHost.PassWxSurface, slot, p, (nuint)spirv.Length, null, 0,
                                                        last ? (byte)1 : (byte)0) == 0;
        }
        VkDefStage? st = VkDefBuild(vk, resref, null, label, log, ShaderResource.Override(resref, log), out _, default, Load);
        if (st == null) Load([], true);
        return st;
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
        VkDefStage dn = s.SnowDn!;
        VkWxOpen(dn);
        int at0;
        try { Weather.WriteSnowDownVk(dn.Names, es); }
        finally { at0 = VkWxClose(cl, dn); }
        if (at0 < 0) return false;
        VkWxDispatch(s, RustHost.WxSlotSnowDown, dn, at0, s.Esm1, s.CoverDepth, es, es);

        VkDefStage bl = s.SnowBlur!;
        VkWxOpen(bl);
        int at1;
        try { Weather.WriteSnowBlurVk(bl.Names, es, horizontal: true); }
        finally { at1 = VkWxClose(cl, bl); }
        if (at1 < 0) return false;
        VkWxDispatch(s, RustHost.WxSlotSnowBlur, bl, at1, s.Esm0, s.Esm1, es, es);

        VkWxOpen(bl);
        int at2;
        try { Weather.WriteSnowBlurVk(bl.Names, es, horizontal: false); }
        finally { at2 = VkWxClose(cl, bl); }
        if (at2 < 0) return false;
        VkWxDispatch(s, RustHost.WxSlotSnowBlur, bl, at2, s.Esm1, s.Esm0, es, es);
        return true;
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
            if (s.Map.IsNull) { Weather.MapRefusedVk(); return; }
        }
        if (s.Map.IsNull) return;
        if (step != 0)
        {
            VkDefStage st = s.Int!;
            int loose;
            VkWxOpen(st);
            try { Weather.WriteIntegrateVk(st.Names, dt, step == 1); }
            finally { loose = VkWxClose(cl, st); }
            if (loose >= 0) VkWxDispatch(s, RustHost.WxSlotIntegrate, st, loose, s.Map, default, size, size);
        }
        if (!latch || s.CoverDepth.IsNull) return;
        VkDefStage sc = s.Scat!;
        int x0, y0, w, h, at;
        bool ok;
        VkWxOpen(sc);
        try { ok = Weather.WriteScatterVk(sc.Names, out x0, out y0, out w, out h); }
        finally { at = VkWxClose(cl, sc); }
        if (at >= 0 && ok) VkWxDispatch(s, RustHost.WxSlotScatter, sc, at, s.Map, s.CoverDepth, w, h);
    }

    /// <summary>The shelter disk and snow drift, baked once per cover bake (or knob move) from the plain cover depth.</summary>
    private static void VkWxShelter(VkBackend vk, CommandList cl, VkWxSurfState s, int size)
    {
        if (size <= 0 || s.CoverDepth.IsNull) return;
        if (s.ShelSize != size || s.ShelTex.IsNull)
        {
            vk.Destroy(s.ShelTex);
            s.ShelTex = VkWxImage(vk, Format.Rgba16F, size, ImageUse.Storage, "vk weather shelter cache");
            s.ShelSize = size;
            if (s.ShelTex.IsNull) return;
        }
        VkDefStage st = s.Shel!;
        bool ok;
        int at;
        VkWxOpen(st);
        try { ok = Weather.WriteShelterVk(st.Names, size); }
        finally { at = VkWxClose(cl, st); }
        if (at < 0 || !ok) return;
        VkWxDispatch(s, RustHost.WxSlotShelter, st, at, s.ShelTex, s.CoverDepth, size, size);
        Weather.ShelteredVk();
    }

    /// <summary>The noise tile once per device (its mips the frame after), and this frame's ripple tile while it rains.</summary>
    private static void VkWxTiles(VkBackend vk, CommandList cl, VkWxSurfState s)
    {
        if (s.NoiseMips) { vk.GenerateMips(s.NoiseTex); s.NoiseMips = false; Weather.NoiseDoneVk(); }
        else if (Weather.NoiseOwedVk && s.NoiseTex.IsNull)
        {
            int n = Weather.NoiseSizeVk;
            s.NoiseTex = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, n, n, 1, BitOperations.Log2((uint)n) + 1, 1, 1,
                                                      ImageUse.Sampled | ImageUse.Storage | ImageUse.CopySrc | ImageUse.CopyDst, "vk weather noise tile"));
            if (VkWxNoiseRecord(cl, s, n)) s.NoiseMips = true;
        }
        float rate = Weather.RippleRateVk;
        if (rate <= 0f) { RustHost.cxrs_alloy_wx_surface_ripple_reset(); return; }
        int rs = Weather.RippleSizeVk;
        if (s.RipTex.IsNull)
        {
            s.RipTex = VkWxImage(vk, Format.Rg16F, rs, ImageUse.Storage, "vk weather ripple tile");
            RustHost.cxrs_alloy_wx_surface_ripple_reset();
        }
        // about 40 Hz at most: Rust paces the tile and marks it written once its dispatch records
        if (s.RipTex.IsNull || RustHost.cxrs_alloy_wx_surface_ripple_due(Stopwatch.GetTimestamp(), Stopwatch.Frequency) == 0) return;
        VkWxRippleRecord(cl, s, rate, rs);
    }

    /// <summary>The noise tile's <paramref name="n"/>-texel top level; false without the tile or with the arena full.</summary>
    private static bool VkWxNoiseRecord(CommandList cl, VkWxSurfState s, int n)
    {
        if (s.NoiseTex.IsNull) return false;
        VkDefStage st = s.Noise!;
        int at;
        VkWxOpen(st);
        try { Weather.WriteNoiseVk(st.Names); }
        finally { at = VkWxClose(cl, st); }
        if (at < 0) return false;
        VkWxDispatch(s, RustHost.WxSlotNoise, st, at, s.NoiseTex, default, n, n);
        s.NoiseQueued = true;
        return true;
    }

    /// <summary>The ripple tile's <paramref name="rs"/> texels at <paramref name="rate"/>; false with the arena full.</summary>
    private static bool VkWxRippleRecord(CommandList cl, VkWxSurfState s, float rate, int rs)
    {
        VkDefStage rp = s.Rip!;
        int r;
        VkWxOpen(rp);
        try { Weather.WriteRippleVk(rp.Names, rate); }
        finally { r = VkWxClose(cl, rp); }
        if (r < 0) return false;
        VkWxDispatch(s, RustHost.WxSlotRipple, rp, r, s.RipTex, default, rs, rs);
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

    /// <summary>Open a capture into <paramref name="st"/>'s cleared loose block.</summary>
    private static void VkWxOpen(VkDefStage st)
    {
        Array.Clear(st.Block);
        LooseBlock.Capture(st.Members, st.Block);
    }

    /// <summary>Close <see cref="VkWxOpen"/>'s capture, append the block to the arena and send it ahead of the
    /// dispatch that reads it (no pass flush uploads these); its offset, or -1 when the arena is full.</summary>
    private static int VkWxClose(CommandList cl, VkDefStage st)
    {
        LooseBlock.EndCapture();
        int at = VkArena(st.Block);
        if (at >= 0) cl.UpdateBuffer(_vkc.Arena, at, st.Block);
        return at;
    }

    /// <summary>One dispatch over <paramref name="w"/> x <paramref name="h"/> texels writing <paramref name="target"/>
    /// (storage binding 0), sampling <paramref name="cover"/> where the stage names <c>uCoverDepth</c> or <c>uSrc</c>,
    /// queued for <see cref="VkWxFlush"/>, which hands the target over for every later read.</summary>
    private static void VkWxDispatch(VkWxSurfState s, byte slot, VkDefStage st, int loose, ImageId target, ImageId cover, int w, int h)
    {
        int k = s.NSteps;
        if (k >= s.Steps.Length) return;
        VkColourState c = _vkc;
        Span<BufferBinding> ubo = s.Ubo.AsSpan(k * VkWxsUbos, VkWxsUbos);
        Span<ImageBinding> sampled = s.Sampled.AsSpan(k * VkWxsSamples, VkWxsSamples);
        Span<ImageBinding> images = s.Images.AsSpan(k * VkWxsImages, VkWxsImages);
        int nu = 0, nt = 0, ni = 0;
        foreach (VkOpaque o in st.Opaques)
        {
            if (o.Set != 0) continue;
            switch (o.Kind)
            {
                case VkBindKind.UniformBlock:
                    if (nu < ubo.Length)
                        ubo[nu++] = o.Binding == UboSlots.Loose ? new BufferBinding(o.Binding, c.Arena, loose, st.Block.Length)
                                                                : new BufferBinding(o.Binding, c.ZeroUbo);
                    break;
                case VkBindKind.StorageImage:
                    if (ni < images.Length) images[ni++] = new ImageBinding(o.Binding, target);
                    break;
                case VkBindKind.StorageBlock:
                    break;
                default:
                    if (nt < sampled.Length)
                        sampled[nt++] = o.Name == "uCoverDepth" && !cover.IsNull ? new ImageBinding(o.Binding, cover, s.Clamp)
                                      : o.Name == "uSrc" && !cover.IsNull ? new ImageBinding(o.Binding, cover, s.NearClamp)
                                      : new ImageBinding(o.Binding, c.Tex2D, c.Linear);
                    break;
            }
        }
        // the pointers are set where the arrays are pinned, in the flush
        s.Steps[k] = new RustAlloyWxStep { Set = new RustAlloyFogBindSet { Nu = (uint)nu, Nt = (uint)nt, Ni = (uint)ni },
                                           Slot = slot, W = w, H = h, Target = target.Value };
        s.NSteps = k + 1;
    }

    /// <summary>The frame's queued copy and dispatches recorded by Rust into <paramref name="cl"/>, then the queue
    /// emptied; true when they recorded or none were queued, false when none of them recorded.</summary>
    private static bool VkWxFlush(CommandList cl, VkWxSurfState s)
    {
        int n = s.NSteps;
        bool copy = s.HasCopy;
        s.NSteps = 0;
        s.HasCopy = false;
        s.NoiseQueued = false;
        if (n == 0 && !copy) return true;
        RustAlloyWxSurfaceOut o;
        byte st;
        CopyImageCmd cp = s.Copy;
        fixed (RustAlloyWxStep* steps = s.Steps)
        fixed (BufferBinding* ubo = s.Ubo)
        fixed (ImageBinding* sampled = s.Sampled, images = s.Images)
        {
            for (int k = 0; k < n; k++)
            {
                steps[k].Set.Uniforms = ubo + k * VkWxsUbos;
                steps[k].Set.Sampled = sampled + k * VkWxsSamples;
                steps[k].Set.StorageImages = images + k * VkWxsImages;
            }
            st = RustHost.cxrs_alloy_wx_surface_record(copy ? &cp : null, steps, (uint)n, &o);
        }
        if (st == RustHost.PassIdle) return true;
        if (st != RustHost.PassRecorded) return false;
        cl.AppendRust(o.Bytes);
        VkBindTally.Count(VkBindBy.Effects, o.Binds);
        return true;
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
            "uCoverEsm" => (s.Esm1, s.NearClamp),
            "uWxMap" => (s.Map, s.Clamp),
            "uWxShelter" => (s.ShelTex, s.Clamp),
            "uWxNoise" => (Weather.NoiseOwedVk ? default : s.NoiseTex, s.Tile),
            "uWxRipple" => (s.RipTex, s.Tile),
            "uWxTrack" => (s.Track, s.Print),
            "uCoverDepth" => (s.CoverDepth, s.Clamp),
            _ => (default, default),
        };
        return !img.IsNull;
    }
}
