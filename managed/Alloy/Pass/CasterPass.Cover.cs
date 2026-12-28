using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The rain occlusion map -- one orthographic depth view of the still casters along the
/// precipitation vector, baked the way a sun cascade is and held the same way: the texel-snapped fit matrix
/// is the key, so it re-bakes on a focus latch, a wind change, an invalidate or a still caster reaching the view. It is
/// the layer past the cascades in the sun array, sampled through <c>uSunShadow</c> with no unit of its own.</summary>
public sealed unsafe partial class CasterPass
{
    /// <summary>Extra layers the sun array carries past the cascades: the cover map.</summary>
    private const int CoverLayers = 1;
    /// <summary>World -&gt; the cover view's clip space, as the layer was rendered. Zero when not fresh.</summary>
    internal static ref Matrix4x4 CoverVp => ref CasterBakes.CoverMap.Vp;
    /// <summary>The map's side: the sun array's.</summary>
    internal static int CoverMapSize => _mapSize;
    /// <summary>The sun-array layer holding the map (the cascade count).</summary>
    internal static int CoverLayer => _cascades;
    internal static bool CoverFresh => _coverStamp == _frameSeq && !_vk.Cascades.IsNull;
    /// <summary>The world point the latched cover fit is centred on -- R2's wetness map dispatches over the
    /// map rect this window covers, and takes its z as the height its forward projection starts from.</summary>
    internal static ref Vector3 CoverCentre => ref CasterBakes.CoverMap.Centre;
    internal static int CoverBakes => (int)_tally.Covers;
    private static bool _coverNew;

    /// <summary>The shadow bracket's cover slot: bake or hold. <paramref name="hasCamera"/> guards the focus
    /// read; unlike sun cascades, precipitation cover follows active weather even in interior-flagged areas
    /// because vanilla NWN allows scripted weather there too. True when the pass evaluated and either held or
    /// rendered the cover map.</summary>
    private static bool CoverPass(CasterBakes.Ask* ask, bool hasCamera)
    {
        // what arrived while no weather wanted the map was never noted, so the next want bakes afresh
        if (!hasCamera || !Weather.CoverWanted || !VkArmed) { CoverVp = default; CasterBakes.CoverMap.Baked = false; return false; }
        Say(ref *ask, CasterBakes.Asks.Armed, true);
        CasterBakes.Fell fell = CasterBakes.BakeCover(ask, Weather.CoverDir, Weather.CoverRange.V);
        if (fell == CasterBakes.Fell.Baked) _coverNew = _vk.CoverWaterPending = true;
        BakeAnswers();
        return fell != CasterBakes.Fell.Nothing;
    }

    /// <summary>May the shadow bracket consume <c>_invalidate</c> after a flush? True once the flush succeeded,
    /// at least one shadow-bracket pass evaluated (including cover/sky at night with zero local lights), and
    /// every sun/cube pass that ran finished its scan.</summary>
    internal static bool ShouldConsumeInvalidate(bool sunRan, bool sunScanned, bool cubeRan,
                                                 bool cubeScanned, bool coverRan, bool skyRan)
        => (sunRan || cubeRan || coverRan || skyRan)
           && (!sunRan || sunScanned) && (!cubeRan || cubeScanned);

    private static void CoverRelease()
    {
        CoverForgotten();
        _vk.CoverWaterPending = _coverNew = false; CoverVp = default; Weather.EsmRelease();
        ref CasterBakes.Cover map = ref CasterBakes.CoverMap;
        map.Baked = map.Fitted = false;
        _vk.CoverReadGen++; _vk.CoverReadVp = default;
    }

    /// <summary>Who came into the view, and when it was baked, is of a device.</summary>
    private static void CoverForgotten() => (CasterBakes.CoverMap.Came, CasterBakes.CoverMap.BakedAt) = (false, 0);

    private static readonly Action<int, bool> _coverReadDone = (gen, ran) =>
    {
        CasterVkState s = _vk;
        s.CoverWriting = false;
        if (!ran || gen != s.CoverReadGen) return;
        (s.CoverHeld, s.CoverNext) = (s.CoverNext, s.CoverHeld);
        s.CoverReadVp = s.CoverPendingVp;
    };

    /// <summary>Copy the bake just recorded to where a footfall can read it, into the buffer no footfall reads; it
    /// takes over when the copy has landed. A later bake waits for that, since one flip per copy is what keeps the
    /// held view with the held bytes.</summary>
    private static void CoverReadQueue(VkBackend vk, CommandList cl)
    {
        CasterVkState s = _vk;
        if (s.CoverWriting || !vk.DescOf(s.Cascades, out ImageDesc d)) return;
        _coverNew = false;
        int window = CoverWindow(d.W, Weather.CoverRange.V), off = (d.W - window) / 2;
        if (s.CoverReadSize != d.W || s.CoverReadWindow != window)
        {
            vk.Destroy(s.CoverHeld);
            vk.Destroy(s.CoverNext);
            s.CoverReadVp = default;
            s.CoverReadSize = d.W;
            s.CoverReadWindow = window;
            s.CoverHeld = CoverReadBuffer(vk, window);
            s.CoverNext = CoverReadBuffer(vk, window);
            if (s.CoverHeld.IsNull || s.CoverNext.IsNull)
            {
                s.CoverReadSize = 0;
                _log?.Always("CasterPass: a cover readback buffer was refused -- footfalls count as open until a later bake gets both");
                return;
            }
        }
        cl.CopyImageToBuffer(new CopyToBufferCmd(s.Cascades, new ImageRegion(0, off, off, CoverLayer), window, window, s.CoverNext, 0));
        s.CoverPendingVp = CasterBakes.CoverMap.Key;
        s.CoverWriting = true;
        cl.WhenDone(_coverReadDone, s.CoverReadGen);
    }

    private static BufferId CoverReadBuffer(VkBackend vk, int size)
        => vk.CreateBuffer(new BufferDesc((long)size * size * sizeof(float), BufferUse.CopyDst, MemoryKind.Readback, "vk cover readback"));

    /// <summary>The bias <c>CxCovered</c> compares the cover map with.</summary>
    internal const float CoverBias = 0.002f;
    /// <summary>Metres a foot is read above where it stands, the lift <c>CxWetOpen</c> starts from: the bias is a share
    /// of the cover range, and at a short range it is less than a creature can sit under the drawn floor.</summary>
    internal const float CoverLiftM = 0.12f;

    /// <summary>Can the weather reach <paramref name="p"/>? The map the stages read, one texel of it: the snow's own read
    /// feathers about 0.4 m around an eave, so the two can differ there. No map, or past its edge, is open.</summary>
    internal static bool CoverOpen(Vector3 p)
    {
        CasterVkState s = _vk;
        Matrix4x4 vp = CoverVp.M44 == 0f ? default : s.CoverReadVp;
        if (!CoverTexel(vp, s.CoverReadSize, s.CoverReadWindow, p, out int at, out float z) || s.Dev is not VkBackend vk || s.CoverHeld.IsNull) return true;
        float stored = 0f;
        return !vk.ReadMapped(s.CoverHeld, at * (long)sizeof(float), MemoryMarshal.AsBytes(new Span<float>(ref stored))) || CoverClears(z, stored);
    }

    /// <summary><see cref="CoverOpen"/> over a depth map in memory.</summary>
    internal static bool CoverOpenIn(ReadOnlySpan<float> depth, int size, int window, in Matrix4x4 vp, Vector3 p)
        => !CoverTexel(vp, size, window, p, out int at, out float z) || CoverClears(z, depth[at]);

    /// <summary>Metres from the player past which a footfall is not heard; the square kept for footfalls reaches this
    /// far even when the player has walked to the edge of a re-fit. ponytail: a creature further off reads as open, so
    /// it can press a print under a roof; widen the square if one shows.</summary>
    private const float CoverHearingM = 15f;

    /// <summary>Focus drift, as a fraction of the extent, before the fit re-latches: <c>bakes::cover</c>'s.</summary>
    private const float CoverSlack = 0.25f;

    /// <summary>The side of the square a <paramref name="size"/> map keeps for footfalls, at a cover range of <paramref name="radius"/>.</summary>
    internal static int CoverWindow(int size, float radius)
    {
        float half = CoverHearingM + radius * CoverSlack;
        int w = (int)MathF.Ceiling(size * half / radius);
        return Math.Min(w + (w & 1), size);
    }

    /// <summary>Does a point at map depth <paramref name="z"/> clear what the map holds? GL's depth, as the map's sampler compares it.</summary>
    private static bool CoverClears(float z, float stored) => z - CoverBias <= stored;

    /// <summary>Where <paramref name="p"/> falls in a <paramref name="size"/> square cover map, and its depth there, as
    /// <c>CxCovered</c> works them out from <see cref="CoverLiftM"/> above it. False with no map, or past the square of side <paramref name="window"/> kept at its centre.</summary>
    private static bool CoverTexel(in Matrix4x4 vp, int size, int window, Vector3 p, out int at, out float z)
    {
        at = 0; z = 0f;
        if (vp.M44 == 0f || size <= 0) return false;
        Vector4 c = Vector4.Transform(new Vector4(p.X, p.Y, p.Z + CoverLiftM, 1f), vp);
        float x = c.X / c.W * 0.5f + 0.5f, y = c.Y / c.W * 0.5f + 0.5f;
        if (!(x >= 0f && x <= 1f && y >= 0f && y <= 1f)) return false;
        z = c.Z / c.W * 0.5f + 0.5f;
        int off = (size - window) / 2;
        int col = Math.Min((int)(x * size), size - 1) - off, row = Math.Min((int)(y * size), size - 1) - off;
        if (col < 0 || row < 0 || col >= window || row >= window) return false;
        at = row * window + col;
        return true;
    }

    internal static string CoverStats() => $"cover {_tally.Covers} bakes / {_tally.CoversHeld} held / {Weather.EsmBakes} filtered";
}
