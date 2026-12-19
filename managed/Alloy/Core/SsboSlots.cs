using System.Collections.Generic;
using System.Text.RegularExpressions;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The shader-storage binding contract, written down once, like <see cref="TextureSlots"/>. A bind set
/// carrying more storage buffers than the budget is refused and the pass draws nothing; two buffers on one point
/// are no error at all -- the reader gets the other buffer.</summary>
internal static class SsboSlots
{
    /// <summary>The whole budget: the storage-buffer descriptors <c>VkBackend</c> allocates per set, which reads
    /// this. A device that cannot seat that many is refused at boot (<see cref="CheckDevice"/>) rather than
    /// discovered at the first bind.</summary>
    internal const uint Budget = 16;

    /// <summary>Persistent: bound once (at upload, or at the bracket's start) and read by later passes without a
    /// rebind, so each owns its point outright and nothing else may bind there.</summary>
    internal const uint Draw = 0, DrawIdx = 1, Bones = 2, TexH = 3, ViewTbl = 6, Plt = 7;
    /// <summary>The first shared point. Everything from here up is bound by its reader right before its own
    /// draw or dispatch, so a compute pass may take any of them in between.</summary>
    internal const uint Shared = 8;

    /// <summary>The light rig, the lightmap chart and the air's dust field: a stage reading the rig may read them beside it, so they are distinct.</summary>
    internal const uint Lights = 8, ClusterCount = 9, ClusterIdx = 10, Movers = 11, Air = 12, Chart = 13;
    /// <summary>Above the rig, for a pass whose program also reads it.</summary>
    internal const uint LightStats = 14, DeferredStats = 14, GrassMats = 14,
                        ParticleRecs = 14, ParticleIdx = 15;
    /// <summary>The grass scatter's records as the Vulkan grass stages read them by instance, above the rig and the
    /// material table they read beside it.</summary>
    internal const uint GrassInst = 15;
    /// <summary>The precipitation cull's draw commands and its survivors' records, above the light rig the cull reads; the
    /// streak and flake stages read the records alone.</summary>
    internal const uint WxCmd = 14, WxDrops = 15;
    /// <summary>Compute scratch that reads no rig.</summary>
    internal const uint CullSrc = 8, CullSphere = 9, CullCmd = 10, CullOut = 11, CullCount = 12, CullKey = 13, CullRej = 14, CullBox = 15,
                        GatherSrc = 8, GatherCmd = 10, GatherCount = 11, CastSphere = 12,
                        GrassFaces = 8, GrassPatches = 9, GrassOut = 10, GrassCmd = 11,
                        ReadbackOut = 8;
    /// <summary>The GPU goldens' fixture: the cases in, the stage's own answers out. The G-buffer golden reads
    /// the chart beside them on <see cref="Chart"/>, so neither may take that point.</summary>
    internal const uint GoldenIn = 8, GoldenOut = 9;
    /// <summary>The probe's SH output, which its dispatch unbinds after: the particle index point, whose every
    /// reader rebinds it, so the unbind cannot strand a lighting program.</summary>
    internal const uint ProbeSh = 15;
    /// <summary>The content table (<see cref="Db.ContentTable"/>), on the same point: nothing else in the LIT bracket
    /// claims it, and every content program's bind -- colour, depth or caster -- rebinds it rather than trusting an
    /// earlier one, which is the rule for every tenant of this point.</summary>
    internal const uint Content = 15;
    /// <summary>Hero curling wind ribbons (14) and hardware-rasterized air particles (15).</summary>
    internal const uint AirRibbons = 14, AirParts = 15;
    /// <summary>Fluid water ballistic splash particle pool (14) and indirect draw/spawn command buffer (15).</summary>
    internal const uint FluidParts = 14, FluidCmd = 15;
    /// <summary>Fluid water buoyancy wave-probe requests (12) and GPU sampled height/slope outputs (13).</summary>
    internal const uint FluidBobIn = 12, FluidBobOut = 13;
    /// <summary>3D procedural thunderstorm lightning bolt segments.</summary>
    internal const uint StormSegs = 14;
    /// <summary>Single-pass draws that read no rig.</summary>
    internal const uint Halos = 8, Glow = 8, Trig = 8, Gui = 8, BonesPrev = 8, DanglyPrev = 9;

    /// <summary>The halo fades: the occlusion probe writes them, then the halo draw reads them, both binding them
    /// beside <see cref="Halos"/> just before they run.</summary>
    internal const uint HaloFade = 9;

    /// <summary>Every block name the GLSL declares, and the point C# binds it on.</summary>
    private static readonly Dictionary<string, uint> Blocks = new()
    {
        ["CxDrawBuf"] = Draw, ["CxDrawIdxBuf"] = DrawIdx, ["CxBoneBuf"] = Bones, ["CxTexH"] = TexH,
        ["CxBakeViews"] = ViewTbl, ["CxPltBuf"] = Plt,
        ["LightBuf"] = Lights, ["CxLightBuf"] = Lights, ["ClusterCount"] = ClusterCount, ["CxClusterCount"] = ClusterCount,
        ["ClusterIdx"] = ClusterIdx, ["CxClusterIdx"] = ClusterIdx, ["DynMovers"] = Movers, ["CxDynMovers"] = Movers,
        ["CxChartBuf"] = Chart, ["CxAirBuf"] = Air, ["CxAirRibbons"] = AirRibbons, ["CxAirParts"] = AirParts,
        ["CxFluidParts"] = FluidParts, ["CxFluidCmd"] = FluidCmd,
        ["CxFluidBobIn"] = FluidBobIn, ["CxFluidBobOut"] = FluidBobOut,
        ["CxStormSegs"] = StormSegs,
        ["Stats"] = LightStats, ["CxDeferredStats"] = DeferredStats, ["CxGrassMats"] = GrassMats,
        ["CxParticleBuf"] = ParticleRecs, ["CxParticleIdx"] = ParticleIdx,
        ["CxCullSrc"] = CullSrc, ["CxCullSphere"] = CullSphere, ["CxCullCmd"] = CullCmd, ["CxCullOutIdx"] = CullOut,
        ["CxCullCount"] = CullCount, ["CxCullKey"] = CullKey, ["CxCullRej"] = CullRej, ["CxCullBox"] = CullBox, ["CxReadbackOut"] = ReadbackOut,
        ["CxGatherSrc"] = GatherSrc, ["CxGatherCmd"] = GatherCmd, ["CxGatherCount"] = GatherCount, ["CxCastSphere"] = CastSphere,
        ["CxGrassFaces"] = GrassFaces, ["CxGrassPatches"] = GrassPatches, ["CxGrassOut"] = GrassOut, ["CxGrassCmd"] = GrassCmd, ["CxGrassInst"] = GrassInst,
        ["CxWxCmd"] = WxCmd, ["CxWxDrops"] = WxDrops, ["CxWxDropsOut"] = WxDrops,
        ["CxHaloBuf"] = Halos, ["CxHaloFade"] = HaloFade, ["CxGobGlowBuf"] = Glow, ["CxTrigBuf"] = Trig, ["CxGuiBuf"] = Gui,
        ["CxProbeShOut"] = ProbeSh, ["CxBonePrevBuf"] = BonesPrev, ["CxDanglyPrevBuf"] = DanglyPrev,
        ["CxContentBuf"] = Content,
        ["CxGoldenIn"] = GoldenIn, ["CxGoldenOut"] = GoldenOut,
    };

    private static readonly Regex Decl = new(@"layout\(std430,\s*binding\s*=\s*(\d+)\)\s*(?:\w+\s+)*?buffer\s+(\w+)");

    /// <summary>The device can seat the whole budget. Vulkan guarantees only 4 per stage, so this is asked of
    /// the device rather than assumed of it; a refusal stands Alloy down with the device's own figure named.
    /// Oracle: the limit the driver reported, against the budget the set is built to.</summary>
    internal static bool CheckDevice(in Rhi.DeviceCaps caps, ExtenderLog log)
    {
        if (caps.MaxStorageBindings >= Budget) return true;
        log.Always($"SsboSlots: this device seats {caps.MaxStorageBindings} storage buffers a stage, and Alloy's "
                 + $"bind set is built for {Budget} -- Alloy stands down and the engine draws this session");
        return false;
    }

    /// <summary>Oracle: the GLSL text itself -- every embedded stage and library, includes spliced, plus the two
    /// stages and the bindless header composed in C#. Each declaration is under the budget, at its table point,
    /// and alone on that point within its stage; a persistent point holds only its own block.</summary>
    internal static bool Check(ExtenderLog log)
    {
        var check = new Checker(log);
        int decls = 0;
        foreach ((string name, string src) in ShaderSource.EveryStage())
        {
            var claimed = new Dictionary<uint, string>();
            foreach (Match m in Decl.Matches(src))
            {
                decls++;
                uint at = uint.Parse(m.Groups[1].Value);
                string block = m.Groups[2].Value;
                check.Expect(at < Budget, $"{name}: {block} on point {at}, past the budget of {Budget}");
                if (Blocks.TryGetValue(block, out uint want)) check.Expect(at == want, $"{name}: {block} on point {at}, SsboSlots binds {want}");
                else check.Expect(false, $"{name}: {block} has no row in SsboSlots");
                check.Expect(!claimed.TryGetValue(at, out string? other) || other == block,
                  $"{name}: {block} and {other} both claim point {at}");
                claimed[at] = block;
            }
        }
        check.Expect(decls >= Blocks.Count, $"only {decls} declarations found for {Blocks.Count} blocks -- the pattern stopped matching");
        var owner = new Dictionary<uint, string>();
        foreach ((string block, uint at) in Blocks)
            if (at < Shared && !owner.TryAdd(at, block))
                check.Expect(false, $"persistent point {at} is shared by {owner[at]} and {block}");
        log.Info(check.Ok ? $"SsboSlots.SelfCheck: passed ({decls} declarations under {Budget} points)" : "SsboSlots.SelfCheck: FAILED");
        return check.Ok;
    }
}
