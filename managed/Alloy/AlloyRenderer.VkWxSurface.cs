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
/// GL runs, with <see cref="Weather"/> making every decision. Each map binds where a stage names it.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The surface stages and maps on one device, replaced whole with the device.</summary>
    private sealed class VkWxSurfState
    {
        public VkBackend? Dev;
        public bool Tried, Failed, Live;
        public VkDefStage? Scat, Int, Shel, Noise, Rip, SnowDn, SnowBlur;
        public ImageId CoverDepth, Esm0, Esm1, Map, ShelTex, NoiseTex, RipTex, Track;
        public int CoverSize, EsmSize, MapSize, ShelSize;
        /// <summary>The noise tile was written last frame and owes its mips, which an upload runs ahead of the next submit.</summary>
        public bool NoiseMips;
        /// <summary>The move-backs as last seen of the snow field pair, the wetness map, the shelter cache, the noise tile and the ripple tile.</summary>
        public int EsmMoves, MapMoves, ShelMoves, NoiseMoves, RipMoves;
        /// <summary>Whether <see cref="RipTex"/> holds a computed tile, and the timestamp/accumulated interval throttling ripple updates (~30 Hz).</summary>
        public bool RipValid;
        public long RipTicks;
        public float RipAccumDt;
        public SamplerId Clamp, NearClamp, Tile, Print;
    }

    private static VkWxSurfState _vkWxs = new();

    /// <summary>Drop all compiled weather-surface compute stages on <paramref name="vk"/> while preserving cached surface maps and samplers.</summary>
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
        if (!s.NoiseTex.IsNull) { vk.Destroy(s.NoiseTex); s.NoiseTex = default; }
        s.NoiseMips = false;
        s.NoiseMoves = 0;
        s.Tried = false;
        s.Failed = false;
    }

    /// <summary>Workgroup side of every surface stage's <c>local_size</c>.</summary>
    private const int VkWxGroup = 8;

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
        if (vk.MovedBack(ref s.RipMoves, s.RipTex)) { s.RipValid = false; s.RipTicks = 0; s.RipAccumDt = 0f; }
        if (!vk.MovedBack(ref s.NoiseMoves, s.NoiseTex)) return;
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

    /// <summary>The stages, the filter program and the samplers, made once per device; a refusal is said once and
    /// the lit stage keeps its fallbacks (a hard cover compare, the per-fragment wetness, no ripples).</summary>
    private static bool VkWxsEnsure(VkBackend vk, VkWxSurfState s, ExtenderLog log)
    {
        if (s.Tried) return !s.Failed;
        s.Tried = true;
        s.Scat = VkDefBuild(vk, "cx_wx_scat_c", null, "vk weather map scatter", log);
        s.Int = VkDefBuild(vk, "cx_wx_int_c", null, "vk weather map integrate", log);
        s.Shel = VkDefBuild(vk, "cx_wx_shel_c", null, "vk weather shelter cache", log);
        s.Noise = VkDefBuild(vk, "cx_wx_noise_c", null, "vk weather noise tile", log);
        s.Rip = VkDefBuild(vk, "cx_wx_ripl_c", null, "vk weather ripple tile", log);
        s.SnowDn = VkDefBuild(vk, "cx_wx_snowdn_c", null, "vk weather snow downsample", log);
        s.SnowBlur = VkDefBuild(vk, "cx_wx_snowblur_c", null, "vk weather snow blur", log);
        if (s.Clamp.IsNull) s.Clamp = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.Nearest, Wrap.Clamp));
        if (s.NearClamp.IsNull) s.NearClamp = vk.CreateSampler(new SamplerDesc(Filter.Nearest, Filter.Nearest, MipMode.Nearest, Wrap.Clamp));
        if (s.Tile.IsNull) s.Tile = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.Linear, Wrap.Repeat));
        if (s.Print.IsNull) s.Print = vk.CreateSampler(new SamplerDesc(Filter.Nearest, Filter.Nearest, MipMode.Nearest, Wrap.Repeat));
        s.Failed = s.Scat == null || s.Int == null || s.Shel == null || s.Noise == null || s.Rip == null || s.SnowDn == null || s.SnowBlur == null
                || s.Clamp.IsNull || s.NearClamp.IsNull || s.Tile.IsNull || s.Print.IsNull;
        if (s.Failed)
        {
            VkWxsDropPrograms(vk);
            s.Tried = true;
            s.Failed = true;
            log.Always("AlloyRenderer: a Vulkan weather surface stage was REFUSED (logged above) -- no snow field, wetness "
                     + "map, shelter cache or ripples on Vulkan this session; the lit stage keeps its per-fragment fallbacks");
        }
        return !s.Failed;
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
    /// field's downsample and its two blurs over <paramref name="es"/> texels; false when a map is missing or the arena
    /// is full.</summary>
    private static bool VkWxFilterRecord(CommandList cl, VkWxSurfState s, ImageId sun, int layer, int mapSize, int es)
    {
        if (sun.IsNull || s.CoverDepth.IsNull || s.Esm0.IsNull || s.Esm1.IsNull) return false;
        cl.CopyImage(new CopyImageCmd(sun, new ImageRegion(0, 0, 0, layer), s.CoverDepth, new ImageRegion(0, 0, 0, 0), mapSize, mapSize, 1));
        ReadOnlySpan<ImageId> read = [sun, s.CoverDepth];
        cl.ReadImages(read);
        int g = (es + VkWxGroup - 1) / VkWxGroup;
        VkDefStage dn = s.SnowDn!;
        VkWxOpen(dn);
        int at0;
        try { Weather.WriteSnowDownVk(dn.Names, es); }
        finally { at0 = VkWxClose(cl, dn); }
        if (at0 < 0) return false;
        VkWxDispatch(cl, s, dn, at0, s.Esm1, s.CoverDepth, g, g);

        VkDefStage bl = s.SnowBlur!;
        VkWxOpen(bl);
        int at1;
        try { Weather.WriteSnowBlurVk(bl.Names, es, horizontal: true); }
        finally { at1 = VkWxClose(cl, bl); }
        if (at1 < 0) return false;
        VkWxDispatch(cl, s, bl, at1, s.Esm0, s.Esm1, g, g);

        VkWxOpen(bl);
        int at2;
        try { Weather.WriteSnowBlurVk(bl.Names, es, horizontal: false); }
        finally { at2 = VkWxClose(cl, bl); }
        if (at2 < 0) return false;
        VkWxDispatch(cl, s, bl, at2, s.Esm1, s.Esm0, g, g);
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
            if (loose >= 0) VkWxDispatch(cl, s, st, loose, s.Map, default, (size + VkWxGroup - 1) / VkWxGroup, (size + VkWxGroup - 1) / VkWxGroup);
        }
        if (!latch || s.CoverDepth.IsNull) return;
        VkDefStage sc = s.Scat!;
        int x0, y0, w, h, at;
        bool ok;
        VkWxOpen(sc);
        try { ok = Weather.WriteScatterVk(sc.Names, out x0, out y0, out w, out h); }
        finally { at = VkWxClose(cl, sc); }
        if (at >= 0 && ok) VkWxDispatch(cl, s, sc, at, s.Map, s.CoverDepth, (w + VkWxGroup - 1) / VkWxGroup, (h + VkWxGroup - 1) / VkWxGroup);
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
        VkWxDispatch(cl, s, st, at, s.ShelTex, s.CoverDepth, (size + VkWxGroup - 1) / VkWxGroup, (size + VkWxGroup - 1) / VkWxGroup);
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
        if (rate <= 0f) { s.RipValid = false; s.RipTicks = 0; s.RipAccumDt = 0f; return; }
        int rs = Weather.RippleSizeVk;
        if (s.RipTex.IsNull)
        {
            s.RipTex = VkWxImage(vk, Format.Rg16F, rs, ImageUse.Storage, "vk weather ripple tile");
            s.RipValid = false; s.RipTicks = 0; s.RipAccumDt = 0f;
        }
        if (s.RipTex.IsNull) return;
        long now = Stopwatch.GetTimestamp();
        if (s.RipValid && s.RipTicks != 0)
        {
            float dt = (float)(now - s.RipTicks) / Stopwatch.Frequency;
            s.RipTicks = now;
            if (dt >= 0f && dt < 0.025f)
            {
                s.RipAccumDt += dt;
                if (s.RipAccumDt < 0.025f) return;
            }
            s.RipAccumDt = 0f;
        }
        else
        {
            s.RipTicks = now;
            s.RipAccumDt = 0f;
        }
        if (VkWxRippleRecord(cl, s, rate, rs)) s.RipValid = true;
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
        VkWxDispatch(cl, s, st, at, s.NoiseTex, default, n / VkWxGroup, n / VkWxGroup);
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
        VkWxDispatch(cl, s, rp, r, s.RipTex, default, rs / VkWxGroup, rs / VkWxGroup);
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

    /// <summary>One dispatch writing <paramref name="target"/> (storage binding 0), sampling <paramref name="cover"/>
    /// where the stage names <c>uCoverDepth</c>, then handed over for every later read.</summary>
    private static void VkWxDispatch(CommandList cl, VkWxSurfState s, VkDefStage st, int loose, ImageId target, ImageId cover, int gx, int gy)
    {
        VkColourState c = _vkc;
        Span<BufferBinding> ubo = stackalloc BufferBinding[4];
        Span<ImageBinding> sampled = stackalloc ImageBinding[4];
        Span<ImageBinding> images = stackalloc ImageBinding[2];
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
        cl.SetPipeline(st.Pipe);
        VkBindTally.Count(VkBindBy.Effects);
        cl.BindSet(0, new BindSet(ubo[..nu], default, sampled[..nt], images[..ni]));
        cl.Dispatch(gx, gy);
        ReadOnlySpan<ImageId> done = [target];
        cl.ReadImages(done);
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
