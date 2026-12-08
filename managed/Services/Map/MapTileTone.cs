using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using CX.Alloy;
using CX.Alloy.Db;
using CX.Ui;

namespace CX.Services.Map;

/// <summary>Mean RGB and Rec.709 luminance of a minimap tile (or custom map overlay) texture.</summary>
internal readonly record struct TileTone(float R, float G, float B, float Luma, bool Known);

/// <summary>Adaptive dual-contrast camera view-cone palette derived from the local terrain under the cone.</summary>
internal readonly record struct AdaptiveConeStyle(
    float FillR, float FillG, float FillB,
    float InnerAlpha, float OuterAlpha,
    float ContrastR, float ContrastG, float ContrastB,
    float BackAlpha,
    float RayInnerAlpha, float RayOuterAlpha,
    bool DarkMode);

/// <summary>
/// Samples and caches the mean RGB/luminance of minimap tile textures (and custom overlays) from game resources
/// using CX's safe resource reader (<see cref="TexRegistry.ReadResourceBytes"/>) so the camera view cone adapts
/// automatically to dark caves, warm forests/roads, cool water, bright snow, and custom parchment maps on both
/// Alloy and Vanilla.
/// </summary>
internal static unsafe class MapTileTone
{
    private const ushort TgaResType = 3, DdsResType = 0x7f1;  // not-an-offset: engine restype ids
    private const int MaxSide = 1024;
    private const int MaxCached = 2048;
    private const int MaxLoadsPerFrame = 2;

    private sealed class ToneState
    {
        public readonly Dictionary<ulong, TileTone> ByName = new(256);
        public long Edge = -1;
        public int FrameNo, FrameLoads;
    }

    private static readonly ToneState _s = new();

    /// <summary>Clear cached tones (e.g. on content reload or tests).</summary>
    internal static void ClearCache() => _s.ByName.Clear();

    /// <summary>Sample the tone of <paramref name="resref"/> (cached after first read, rate-limited per frame).</summary>
    internal static TileTone ReadTone(string resref)
    {
        if (string.IsNullOrEmpty(resref)) return default;

        ToneState s = _s;
        long edge = NwSyncReader.ContentEdge;
        if (edge != s.Edge)
        {
            s.ByName.Clear();
            s.Edge = edge;
        }

        byte* cname = stackalloc byte[17];
        int len = Math.Min(16, resref.Length);
        for (int i = 0; i < len; i++) cname[i] = (byte)char.ToLowerInvariant(resref[i]);
        cname[len] = 0;

        ulong key = ResLocate.Key(cname);
        if (s.ByName.TryGetValue(key, out TileTone cached))
            return cached;

        if (!ResLocate.Ready && !ResLocate.Attach(out _))
            return default;

        int frame = UiHost.DrawFrameNo;
        if (frame > 0)
        {
            if (s.FrameNo != frame) { s.FrameNo = frame; s.FrameLoads = 0; }
            if (s.FrameLoads >= MaxLoadsPerFrame) return default;
            s.FrameLoads++;
        }

        TileTone tone = LoadTone(cname, resref);
        if (s.ByName.Count >= MaxCached) s.ByName.Clear();
        s.ByName[key] = tone;
        return tone;
    }

    /// <summary>Sample the local map background tone under the player's camera cone (weighted 35% player tile +
    /// 65% one tile ahead along <paramref name="coneRad"/>). Unexplored tiles contribute the active fog backdrop.</summary>
    internal static TileTone SampleUnderCone(
        MapSnapshot snap,
        ServerMapOverlay? overlay,
        float wx, float wy, float coneRad,
        float fogR, float fogG, float fogB)
    {
        float fogLuma = Luma(fogR, fogG, fogB);
        var fogTone = new TileTone(fogR, fogG, fogB, fogLuma, true);
        if (!snap.Valid || snap.TileW <= 0 || snap.TileH <= 0)
            return fogTone;

        // Custom illustrated map overlay overrides tileset minimap icons.
        if (overlay != null && !string.IsNullOrEmpty(overlay.ResRef))
        {
            TileTone ovTone = ReadTone(overlay.ResRef);
            if (!ovTone.Known)
                ovTone = FallbackTone(snap.IsInterior);
            if (!overlay.Fog) return ovTone;
            float vis0 = snap.IsTileExplored(wx, wy) ? 1f : 0f;
            float fwdX = wx + MathF.Sin(coneRad) * 10f;
            float fwdY = wy + MathF.Cos(coneRad) * 10f;
            float vis1 = snap.IsTileExplored(fwdX, fwdY) ? 1f : 0f;
            float blend = 0.35f * vis0 + 0.65f * vis1;
            return Blend(fogTone, ovTone, blend);
        }

        TileTone here = SampleWorldTile(snap, wx, wy, fogTone);
        float lookX = wx + MathF.Sin(coneRad) * 10f;
        float lookY = wy + MathF.Cos(coneRad) * 10f;
        TileTone ahead = SampleWorldTile(snap, lookX, lookY, fogTone);
        return Blend(here, ahead, 0.65f);
    }

    private static TileTone SampleWorldTile(MapSnapshot snap, float wx, float wy, TileTone fogTone)
    {
        int tx = (int)MathF.Floor(wx * 0.1f);
        int ty = (int)MathF.Floor(wy * 0.1f);
        if ((uint)tx >= (uint)snap.TileW || (uint)ty >= (uint)snap.TileH)
            return fogTone;
        int idx = ty * snap.TileW + tx;
        if (snap.ExploredBits[idx] == 0)
            return fogTone;
        short iconIdx = snap.TileIconIdx[idx];
        if (iconIdx < 0 || iconIdx >= snap.UniqueIcons.Count)
            return FallbackTone(snap.IsInterior);
        TileTone tone = ReadTone(snap.UniqueIcons[iconIdx]);
        return tone.Known ? tone : FallbackTone(snap.IsInterior);
    }

    private static TileTone FallbackTone(bool isInterior)
        => isInterior ? new TileTone(0.18f, 0.17f, 0.16f, 0.17f, true)
                      : new TileTone(0.32f, 0.33f, 0.28f, 0.32f, true);

    private static TileTone Blend(TileTone a, TileTone b, float t)
    {
        float r = a.R + (b.R - a.R) * t;
        float g = a.G + (b.G - a.G) * t;
        float bl = a.B + (b.B - a.B) * t;
        return new TileTone(r, g, bl, Luma(r, g, bl), a.Known || b.Known);
    }

    /// <summary>Compute mean RGB and Rec.709 luminance of an RGB (<paramref name="bpp"/>=3), RGBA (4), or
    /// grayscale (1) raster. Pure and testable off-device.</summary>
    internal static TileTone ComputeTone(ReadOnlySpan<byte> px, int w, int h, int bpp)
    {
        if (w <= 0 || h <= 0 || bpp is not (1 or 3 or 4) || px.Length < w * h * bpp)
            return default;

        int step = (w > 128 || h > 128) ? 2 : 1;
        double sr = 0.0, sg = 0.0, sb = 0.0, sw = 0.0;
        for (int y = 0; y < h; y += step)
        {
            int row = y * w * bpp;
            for (int x = 0; x < w; x += step)
            {
                int o = row + x * bpp;
                if (bpp == 1)
                {
                    double v = px[o] * (1.0 / 255.0);
                    sr += v; sg += v; sb += v; sw += 1.0;
                }
                else if (bpp == 3)
                {
                    sr += px[o] * (1.0 / 255.0);
                    sg += px[o + 1] * (1.0 / 255.0);
                    sb += px[o + 2] * (1.0 / 255.0);
                    sw += 1.0;
                }
                else
                {
                    byte a = px[o + 3];
                    if (a < 16) continue;
                    double wgt = a * (1.0 / 255.0);
                    sr += px[o] * (1.0 / 255.0) * wgt;
                    sg += px[o + 1] * (1.0 / 255.0) * wgt;
                    sb += px[o + 2] * (1.0 / 255.0) * wgt;
                    sw += wgt;
                }
            }
        }
        if (sw <= 1e-6) return default;
        float r = (float)(sr / sw);
        float g = (float)(sg / sw);
        float b = (float)(sb / sw);
        return new TileTone(r, g, b, Luma(r, g, b), true);
    }

    /// <summary>Compute high-contrast, luminance-and-hue adaptive camera cone colours for the sampled
    /// background tone (<paramref name="darkMode"/> carries hysteresis so mid-tone tiles never flicker).</summary>
    internal static AdaptiveConeStyle AdaptiveCone(float bgR, float bgG, float bgB, float bgLuma, bool darkMode)
    {
        // Background warmth (+1 = brown/ochre/parchment/red, -1 = blue/cyan/cool slate)
        float warm = Math.Clamp((bgR - bgB) * 2.5f, -1f, 1f);
        float wT = Math.Clamp((warm + 0.15f) / 0.50f, 0f, 1f);

        if (darkMode)
        {
            // Bright map (snow, sand, marble, light parchment): deep high-contrast ink cone + crisp bright backing/rays
            float fillR = Lerp(0.14f, 0.05f, wT);
            float fillG = Lerp(0.07f, 0.14f, wT);
            float fillB = Lerp(0.05f, 0.30f, wT);
            float midBoost = Math.Clamp((0.82f - bgLuma) / 0.32f, 0f, 1f);
            return new AdaptiveConeStyle(
                FillR: fillR, FillG: fillG, FillB: fillB,
                InnerAlpha: 0.46f + 0.12f * midBoost,
                OuterAlpha: 0.10f + 0.05f * midBoost,
                ContrastR: 1.00f, ContrastG: 0.99f, ContrastB: 0.95f,
                BackAlpha: 0.22f + 0.14f * midBoost,
                RayInnerAlpha: 0.88f,
                RayOuterAlpha: 0.68f,
                DarkMode: true);
        }
        else
        {
            // Dark or mid-tone map (crypts, forests, roads, stone, water): luminous cone + dark contrast halo/rays
            // Warm backgrounds (dirt/grass/brick) shift toward cool ice-cyan; cool backgrounds (water/stone) shift toward ivory-gold.
            float fillR = Lerp(1.00f, 0.78f, wT);
            float fillG = Lerp(0.95f, 0.97f, wT);
            float fillB = Lerp(0.74f, 1.00f, wT);
            float midBoost = Math.Clamp((bgLuma - 0.12f) / 0.38f, 0f, 1f);
            return new AdaptiveConeStyle(
                FillR: fillR, FillG: fillG, FillB: fillB,
                InnerAlpha: 0.44f + 0.14f * midBoost,
                OuterAlpha: 0.09f + 0.05f * midBoost,
                ContrastR: 0.03f, ContrastG: 0.05f, ContrastB: 0.09f,
                BackAlpha: 0.24f + 0.16f * midBoost,
                RayInnerAlpha: 0.88f,
                RayOuterAlpha: 0.62f + 0.16f * midBoost,
                DarkMode: false);
        }
    }

    private static TileTone LoadTone(byte* cname, string resref)
    {
        ushort winner = TexLoad.Winner(cname, out _, out _);
        ushort first = winner == TgaResType ? TgaResType : DdsResType;
        ushort second = first == TgaResType ? DdsResType : TgaResType;

        TileTone t = TryReadFormat(resref, first);
        if (t.Known) return t;
        return TryReadFormat(resref, second);
    }

    private static TileTone TryReadFormat(string resref, ushort resType)
    {
        byte[]? raw = TexRegistry.ReadResourceBytes(resref, resType, out _);
        if (raw == null) return default;
        return resType == DdsResType ? FromDds(raw) : FromTga(raw);
    }

    private static TileTone FromDds(byte[] dds)
    {
        if (!DdsReader.Parse(dds, out DdsReader.Info info, out _)) return default;
        if (!BcnDecode.Decodes(info.Format) || info.W > MaxSide || info.H > MaxSide) return default;
        if (info.Present < 1 || info.Faces != 1 || (long)dds.Length < (long)info.DataOffset + info.Level0) return default;
        int bpp = BcnDecode.PixelBytes(info.Format);
        byte[] px = new byte[info.W * info.H * bpp];
        BcnDecode.Unpack(dds.AsSpan(info.DataOffset), info.W, info.H, info.Format, px);
        return ComputeTone(px, info.W, info.H, bpp);
    }

    private static TileTone FromTga(byte[] tga)
    {
        if (RasterReader.ParseTga(tga, out RasterReader.Tga t, out _) != RasterReader.Verdict.Pixels) return default;
        if (t.Px is not (1 or 3 or 4) || t.W > MaxSide || t.H > MaxSide) return default;
        byte[] dst = new byte[t.Bytes];
        if (!RasterReader.DecodeTga(tga, t, dst)) return default;
        return ComputeTone(dst, t.W, t.H, t.Px);
    }

    internal static float Luma(float r, float g, float b) => 0.2126f * r + 0.7152f * g + 0.0722f * b;

    private static float Lerp(float a, float b, float t) => a + (b - a) * t;
}
