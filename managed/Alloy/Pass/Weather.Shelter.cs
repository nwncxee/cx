using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>The weather's precomputed surface terms: what the lit stage, the grass and the water used to work
/// out per pixel per frame for a world that had not changed. Three images -- the shelter disk and snow drift
/// per cover bake, the value-noise tile per device, the ripple tile per rainy frame -- all read through
/// <c>layout(binding)</c> units past the 0..15 budget (<see cref="TextureSlots"/>' reason).</summary>
internal static unsafe partial class Weather
{
    internal static Knob<bool> ShelterCache = null!;

    internal const uint ShelterUnit = 23, NoiseUnit = 24, RippleUnit = 25;
    private const int ShelterSizeMax = 1024, NoiseSize = 1024, RippleSize = 512;

    /// <summary>The parameters the cache was baked with; a knob that moves them re-bakes it.</summary>
    private static Vector4 _shelBaked;
    private static int _shelBakes, _ripBakes;

    private static void DeclareShelterKnobs()
        => ShelterCache = G.Toggle("shelcache", "Cached shelter", true, Tier.ChatOnly,
                                   help: "Work out the shelter edge and the snow drift once per cover update instead of per pixel per frame. Off runs the per-pixel test everywhere (for comparing).").AllowServer();

    /// <summary>The rain shelter bake's parameters now: uv per metre, the disk radius and the breakup (snow drift
    /// now evaluates smoothly off the bimodal snow field).</summary>
    private static Vector4 ShelterParams()
    {
        float radius = MathF.Max(CoverRange.V, 1f);
        return new Vector4(0.5f / radius, MathF.Max(CoverSoft.V * EdgeKernelShare, EdgeKernelMinM), EdgeBreak.V, 0f);
    }

    /// <summary>Per lit / grass program bind: whether the cache belongs to the cover view the stage is reading.</summary>
    private static void UploadCache(int locCache, bool cover)
    {
        if (locCache >= 0) LooseBlock.Set(locCache, cover && ShelterCache.V && ShelOk ? 1f : 0f);
    }

    /// <summary>The cover bake is gone (area edge, flush failure): so is the cache baked from it.</summary>
    private static void ShelterRelease() => _vks.ShelValid = false;

    private static string ShelterStats() => $", shelter cache {(ShelOk ? "held" : "none")} ({_shelBakes} bakes), ripple tiles {_ripBakes}";
}
