using System;
using System.Diagnostics;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// The loading hold's pipeline prewarm on Vulkan: every frame the hold is up, each colour-bracket program asks for its
/// pipeline into the sets <see cref="VkPrewarmSets"/> pairs it with, per arena format holding a mesh, and the passes
/// drawn beside them make theirs. Blend 0 alone covers every blend mode where blend is dynamic state and only the
/// unblended one where it is baked. It never keeps the hold up.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The target sets a program's batches draw into. A copy of the pairings the issue loop makes at its call
    /// sites, kept honest by the backend's after-the-loading-screen line, which names any material pipeline it missed.
    /// Water and grass are not on it: their pipelines count among the line's others.</summary>
    private static ReadOnlySpan<VkTargets> VkPrewarmSets(VkProg p) => (p.Feat == 0, p.Id, p.Variant) switch
    {
        (true, VkPrograms.Id.Lit or VkPrograms.Id.Fullbright, _) => LitSets,
        (false, _, ContentVariant.Forward) => ContentPrograms.IsForwardOnly(p.Feat) ? ContentForwardOnlySets
                                            : ContentPrograms.IsCoverageWanted(p.Feat) ? ContentCoverForwardSets
                                            : ContentForwardSets,
        (true, VkPrograms.Id.LitDeferred, _) or (false, _, ContentVariant.Deferred or ContentVariant.DeferredNoSun) => GbufSets,
        (true, VkPrograms.Id.LitBlended, _) => BlendedLitSets,
        (true, VkPrograms.Id.LitOitFoliage, _) => OitFoliageSets,
        (true, VkPrograms.Id.FullbrightGlow or VkPrograms.Id.LitGlow, _) => GlowSets,
        (true, VkPrograms.Id.Depth or VkPrograms.Id.DepthKey, _) => PrepassSets,
        (false, _, ContentVariant.Depth) => ContentDepthSets,
        (true, VkPrograms.Id.DepthFeat, _) => FeatDepthSets,
        (true, VkPrograms.Id.Decal, _) or (false, _, ContentVariant.Decal) => DecalSets,
        (true, VkPrograms.Id.HighlightMask or VkPrograms.Id.GlowOcclude, _) => MaskSets,
        (true, VkPrograms.Id.Motion, _) => VelocitySets,
        _ => default,
    };

    /// <summary>The sets, made once: the switch above runs every frame the hold is up.</summary>
    private static readonly VkTargets[] LitSets =
        [VkTargets.Colour, VkTargets.ColourDry, VkTargets.ColourRefl, VkTargets.ColourReflDry, VkTargets.Forward, VkTargets.Oit, VkTargets.OitFoliage, VkTargets.Cover, VkTargets.Probe],
        ContentForwardSets = [VkTargets.Forward],
        ContentCoverForwardSets = [VkTargets.Forward, VkTargets.Cover],
        ContentForwardOnlySets = [VkTargets.Colour, VkTargets.ColourDry, VkTargets.ColourRefl, VkTargets.ColourReflDry, VkTargets.Forward, VkTargets.Cover],
        GbufSets = [VkTargets.Colour, VkTargets.ColourDry, VkTargets.ColourRefl, VkTargets.ColourReflDry], BlendedLitSets = [VkTargets.Oit, VkTargets.OitFoliage, VkTargets.Forward],
        OitFoliageSets = [VkTargets.OitFoliage],
        PrepassSets = [VkTargets.Prepass, VkTargets.OitDepth],
        ContentDepthSets = [VkTargets.Prepass, VkTargets.Mask],
        FeatDepthSets = [VkTargets.Prepass, VkTargets.ForwardDepth, VkTargets.OitDepth], DecalSets = [VkTargets.Decal], MaskSets = [VkTargets.Mask],
        VelocitySets = [VkTargets.Velocity], GlowSets = [VkTargets.Glow];

    /// <summary>Every pipeline the hold should leave built, under the hold: the materials' and the shadow casters' for
    /// any caster yet unseen, then the probe's, CX's windows', the optional world passes (weather, water, grass,
    /// particles), and settled content programs within the frame budget.</summary>
    private static void VkPrewarm(VkBackend vk, ExtenderLog log)
    {
        if (!vk.UnderHold) return;
        long since = Stopwatch.GetTimestamp();
        long deadline = since + (long)(VkPrewarmBudgetMs * Stopwatch.Frequency / 1000.0);
        if (!_capturing && !_planar && _vkc.Dev == vk && !VkPrewarmSpent(since))
            VkWarmCoverage(vk, log, deadline);
        if (VkPrewarmSpent(since) || !VkPrewarmMaterials(vk, log, since) || !CasterPass.VkPrewarm(vk, since) || VkPrewarmSpent(since)) return;
        // ponytail: the probe's three stages build in one frame, past the budget on a slow compiler; split it if one stalls
        if (EnvProbe.On) VkProbeEnsure(vk, VkProbeOwner(vk), log);
        if (VkPrewarmSpent(since)) return;
        GuiPassVk.PrewarmWindows(vk, since, log);
        if (VkPrewarmSpent(since)) return;
        if (!_capturing && _vkc.Dev == vk && FluidWater.Active && !VkPrewarmSpent(since))
            VkPrewarmUnderwater(vk, log);
        if (VkPrewarmSpent(since)) return;
        if (!VkWeatherPrewarmStep(vk, deadline, log) || !VkWaterPrewarmStep(vk, deadline, log)
            || !VkGrassPrewarmStep(vk, deadline, log) || !VkPartPrewarmStep(vk, deadline, log))
            return;
        VkPrewarmSettledContent(vk, log, since, deadline);
    }

    /// <summary>Queue off-thread SPIR-V compilation and build pipelines for settled content pairs whose variants
    /// have not yet been compiled or prewarmed on this device, within the hold frame budget.</summary>
    private static void VkPrewarmSettledContent(VkBackend vk, ExtenderLog log, long since, long deadline)
    {
        VkColourState s = _vkc;
        if (s.Dev != vk) return;
        Span<bool> live = stackalloc bool[MeshArena.Formats];
        int formats = 0;
        for (int f = 0; f < MeshArena.Formats; f++)
            formats += (live[f] = !MeshArena.VkVbo((MeshArena.Fmt)f).IsNull && !s.Layouts[f].IsNull) ? 1 : 0;
        int first = (int)ShaderFeature.Content0, top = ContentPrograms.FeatureCount;
        ReadOnlySpan<ContentVariant> variants =
        [
            ContentVariant.Deferred, ContentVariant.DeferredNoSun, ContentVariant.Depth, ContentVariant.Caster, ContentVariant.CasterLayer, ContentVariant.Forward,
        ];
        for (int feat = first; feat < top; feat++)
        {
            if (!ContentPrograms.Settled(feat)) continue;
            foreach (ContentVariant v in variants)
            {
                if (v == ContentVariant.Forward && !ContentPrograms.IsForwardWanted(feat)) continue;
                if (ContentPrograms.ProgramOf(feat, v) == 0) continue;
                int key = VkContentKey(feat, v), epoch = ContentPrograms.Epoch(feat);
                if (s.Content.TryGetValue(key, out VkProg? have)
                    && (have == null ? s.ContentFailed.GetValueOrDefault(key) == epoch : have.Epoch == epoch))
                {
                    if (have != null && formats > 0 && !VkPrewarmProgram(have, live, since)) return;
                    continue;
                }
                if (!VkContentCompile.TryGetOrQueue(feat, (int)v, sync: false, out VkContentCompile.CompiledContent? compiled, log))
                {
                    if (Stopwatch.GetTimestamp() >= deadline) return;
                    continue;
                }
                if (compiled != null && VkContent(feat, v) is { } built && formats > 0 && !VkPrewarmProgram(built, live, since))
                    return;
                if (Stopwatch.GetTimestamp() >= deadline) return;
            }
        }
    }

    /// <summary>The stock programs, the optional passes' programs (built here if their pass has not run yet; none of
    /// their sized targets) and every content program the area's batches built. False once the frame has spent its
    /// budget since <paramref name="since"/>.</summary>
    private static bool VkPrewarmMaterials(VkBackend vk, ExtenderLog log, long since)
    {
        VkColourState s = _vkc;
        Span<bool> live = stackalloc bool[MeshArena.Formats];
        int formats = 0;
        for (int f = 0; f < MeshArena.Formats; f++) formats += (live[f] = !MeshArena.VkVbo((MeshArena.Fmt)f).IsNull && !s.Layouts[f].IsNull) ? 1 : 0;
        if (formats == 0) return true;
        foreach (VkProg? p in s.Progs) if (p != null && !VkPrewarmProgram(p, live, since)) return false;
        VkDecalState d = VkDecalOwner(vk);
        if (VkDecalWriter(vk, d, log) && !VkPrewarmProgram(d.Prog!, live, since)) return false;
        VkMvState mv = VkMvOwner(vk);
        if (VkMvEnsure(vk, mv, log) && !VkPrewarmProgram(mv.Prog!, live, since)) return false;
        VkHlState hl = VkHlOwner(vk);
        if (VkHlPrograms(vk, hl, log) && !VkPrewarmProgram(hl.Mask!, live, since)) return false;
        if (Renderer.GlowHighlight)
        {
            VkGlowState glow = VkGlowOwner(vk);
            if (VkGlowOccluder(vk, glow, log) && !VkPrewarmProgram(glow.Occl!, live, since)) return false;
        }
        foreach (VkProg? p in s.Content.Values) if (p != null && !VkPrewarmProgram(p, live, since)) return false;
        return true;
    }

    /// <summary>The hold frame has spent <see cref="VkPrewarmBudgetMs"/> since <paramref name="since"/>.</summary>
    internal static bool VkPrewarmSpent(long since) => Stopwatch.GetElapsedTime(since).TotalMilliseconds > VkPrewarmBudgetMs;

    /// <summary>Milliseconds of building one hold frame spends before the rest waits for the next, so a device that
    /// compiles whole pipelines keeps the loading screen drawing.</summary>
    private const double VkPrewarmBudgetMs = 25;

    /// <summary>Program <paramref name="p"/> into each of its sets, for each live format. False once the frame
    /// has spent its budget since <paramref name="since"/>.</summary>
    private static bool VkPrewarmProgram(VkProg p, ReadOnlySpan<bool> live, long since)
    {
        ReadOnlySpan<VkTargets> sets = VkPrewarmSets(p);
        for (int f = 0; f < live.Length; f++)
        {
            if (!live[f]) continue;
            foreach (VkTargets t in sets)
            {
                // Coverage samples are known once the seed pipeline has been built.
                if (t == VkTargets.Cover && _vkCover.Samples <= 0) continue;
                VkPipeline(p, f, t, 0);
                if (VkPrewarmSpent(since)) return false;
            }
        }
        return true;
    }
}
