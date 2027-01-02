using System;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The goldens that have to run on a GPU to mean anything: the lightmap encoder against the driver's BC6H/BC7 decoder,
/// the G-buffer lanes, the reflection join, the parallax march, the compute bloom against the fragment chain, the halo fade -- each the
/// shipped GLSL as a compute stage -- and the transfer queue's fills against hand-written bytes. Each compares what the
/// hardware answered with an oracle written here; the transfer queue's copy count is the backend's own, held to a literal.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>The goldens on a device made and disposed here: a shell whose Vulkan loader has a driver behind
    /// it runs them with no game. In a session Alloy owns the one device and a player's first frame does not
    /// wait on them, so this skips.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "GpuGolden.SelfCheck");
        AoMapKnobApprovedSelfCheck(check);
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero)
        {
            check.Skip("in a session: the goldens run in run-demo, not on a player's first frame");
            return;
        }
        if (VkBackend.Refusal(log) is string why) { check.Skip($"no Vulkan device to run the goldens on ({why})"); return; }
        VkBackend? vk = VkBackend.TryCreate(log);
        if (vk == null) { check.Skip("the device the goldens would run on was refused"); return; }
        try { Run(vk, check, log); }
        finally { vk.Dispose(); }
        TransferOneQueueRefill(check, log);
        log.Info(check.Ok ? "GpuGolden.SelfCheck: passed" : "GpuGolden.SelfCheck: FAILED");
    }

    /// <summary>Frames a golden asks FSR for before it gives up on a size settling.</summary>
    private const int FsrSettleFrames = 64;

    /// <summary><see cref="VkBackend.FsrReady"/> asked frame after frame until a new size has held, as the game's frames ask it.</summary>
    private static string? FsrReadyHeld(VkBackend vk, int rw, int rh, int dw, int dh)
    {
        string? why = vk.FsrReady(rw, rh, dw, dh);
        for (int f = 0; f < FsrSettleFrames && why == VkBackend.Settling; f++) why = vk.FsrReady(rw, rh, dw, dh);
        return why;
    }

    /// <summary>The bake's VRAM examples and found tests, reported under a name of their own so one can be judged
    /// apart from the suite; a failure fails the suite too.</summary>
    private static void VramSelfCheck(VkBackend vk, Checker suite, ExtenderLog log)
    {
        var check = new Checker(log, "LightmapBake.Vram.SelfCheck");
        LightmapBake.VramGoldens(vk, check, log);
        LightmapBake.VramFound(vk, check, log);
        if (!check.Ok) suite.Ok = false;
        log.Info(check.Ok ? "LightmapBake.Vram.SelfCheck: passed" : "LightmapBake.Vram.SelfCheck: FAILED");
    }

    /// <summary>Every golden on <paramref name="vk"/>, each cleaning up after itself.</summary>
    private static void Run(VkBackend vk, Checker check, ExtenderLog log)
    {
        vk.ResizeHoldsTodaySelfCheck(check);
        vk.ResizeApprovedExamplesSelfCheck(check);
        vk.ResizeWobbleSelfCheck(check);
        vk.LatencyDeviceCheck(check, log);
        ParallaxSelfCheck(vk, check, log);
        GbufSelfCheck(vk, check, log);
        SsrJoinSelfCheck(vk, check, log);
        LightmapSelfCheck(vk, check, log);
        PostSelfCheck(vk, check, log);
        ToonSelfCheck(vk, check, log);
        FbPostHostedSelfCheck(vk, check, log);
        FullCoverLoadSelfCheck(vk, check, log);
        MipChainSelfCheck(vk, check, log);
        CutoutMipsSelfCheck(vk, check, log);
        MipChainHiZSelfCheck(vk, check, log);
        TransferSelfCheck(vk, check, log);
        BlitChainSelfCheck(vk, check, log);
        TransferAfterMips(vk, check, log);
        TransferRefill(vk, check);
        VmaSelfCheck(vk, check, log);
        VmaMoreSelfCheck(vk, check, log);
        VramCapApprovedSelfCheck(vk, log);
        VramSelfCheck(vk, check, log);
        SystemRamSelfCheck(check, log);
        SystemRamFound(check, log);
        StaleNamedSelfCheck(vk, check, log);
        CopyFlagSelfCheck(vk, check, log);
        DestroyedBufferSelfCheck(vk, check, log);
        PassCrumbSelfCheck(vk, check, log);
        IndirectRangeSelfCheck(vk, check, log);
        AlloyRenderer.VkComputeModuleSelfCheck(vk, check);
        AlloyRenderer.VkAirStagesSelfCheck(vk, check, log);
        WhenDoneSelfCheck(vk, check, log);
        ReversedZSelfCheck(vk, check, log);
        ContentClipSelfCheck(vk, check, log);
        ContentLanesSelfCheck(vk, check, log);
        ContentCasterSelfCheck(vk, check, log);
        ContentUvSetsSelfCheck(vk, check, log);
        GuiTwinSelfCheck(vk, check, log);
        GuiTwinSpecSelfCheck(vk, check, log);
        TextBaselineSelfCheck(vk, check, log);
        GuiFlushSelfCheck(vk, check, log);
        LoadPictureSelfCheck(vk, check, log);
        FsrSelfCheck(vk, check, log);
        FsrResolveApprovedSelfCheck(vk, check, log);
        FsrSkyRegressionSelfCheck(vk, check, log);
        FsrGlowSelfCheck(vk, check, log);
        FrameGenSelfCheck(vk, check, log);
        DepthCopySelfCheck(vk, check, log);
        CoplanarSelfCheck(vk, check, log);
        StillFrameSelfCheck(vk, check, log);
        StillFrameApprovedSelfCheck(vk, check, log);
        WetSelfCheck(vk, check, log);
        AirApprovedSelfCheck(vk, check, log);
        AirDustUpSelfCheck(vk, check, log);
        AirDustWallSelfCheck(vk, check, log);
        WetNearLamp(vk, check, log);
        HaloFadeSelfCheck(vk, check, log);
        PipelineTallySelfCheck(vk, check, log);
        FeatureTallySelfCheck(vk, check, log);
        DynamicBlendSelfCheck(vk, check, log);
        OitAliasBlendSelfCheck(vk, check, log);
        OitFoliageSelfCheck(vk, check, log);
        OitCompositeSelfCheck(vk, check, log);
        CoverResolveSelfCheck(vk, check, log);
        SsrRecordSelfCheck(vk, check, log);
        ProbeFilterSelfCheck(vk, check, log);
        WorldPassSelfCheck(vk, check, log);
        SurfaceCutsSelfCheck(vk, check, log);
        GrassPassSelfCheck(vk, check, log);
        ParticlePassSelfCheck(vk, check, log);
        BeamPassSelfCheck(vk, check, log);
        HaloPassSelfCheck(vk, check, log);
        GlowPassSelfCheck(vk, check, log);
        HighlightMaskSelfCheck(vk, check, log);
        StormPassSelfCheck(vk, check, log);
        WeatherSurfaceSelfCheck(vk, check, log);
        AirPassSelfCheck(vk, check, log);
        WaterSnapshotSelfCheck(vk, check, log);
        WaterCoverSelfCheck(vk, check, log);
        SnowSheetSelfCheck(vk, check, log);
        FluidFxSelfCheck(vk, check, log);
        DisplayBlendSelfCheck(vk, check, log);
        PipelineLibrarySelfCheck(vk, check, log);
        PipelineLibraryLifetimeSelfCheck(vk, check, log);
        PipelineAheadSelfCheck(vk, check, log);
        LinkedVerticesSelfCheck(vk, check, log);
        BindlessPastSelfCheck(vk, check, log);
        DeferredWalkSelfCheck(vk, check, log);
        LightGridSelfCheck(vk, check, log);
        DeferredWalkApprovedSelfCheck(vk, check, log);
        DeferredTileRegressionsSelfCheck(vk, check, log);
        ReactiveApprovedSelfCheck(vk, check, log);
        DofApprovedSelfCheck(vk, check, log);
        DofRegressionSelfCheck(vk, check, log);
        DofFogSelfCheck(vk, check, log);
        RainLookApprovedSelfCheck(vk, check, log);
        RainMotionApprovedSelfCheck(vk, check, log);
        RainLateApprovedSelfCheck(vk, check, log);
        FarRainApprovedSelfCheck(vk, check, log);
        RainOnlyFogApprovedSelfCheck(vk, check, log);
        VFogLookSelfCheck(vk, check, log);
        WaterShadowSelfCheck(vk, check, log);
        WaterNormalSelfCheck(vk, check, log);
        RainDropletApprovedSelfCheck(vk, check, log);
        RainForeshortenSelfCheck(vk, check, log);
        RainImpactApprovedSelfCheck(vk, check, log);
        SnowFlakeSelfCheck(vk, check, log);
        SnowSurfaceSelfCheck(vk, check, log);
        RainMeshApprovedSelfCheck(vk, check, log);
        NearTierSelfCheck(vk, check, log);
        ShadingParitySelfCheck(vk, check, log);
        NegativeLightSelfCheck(vk, check, log);
        FaceNormalApprovedSelfCheck(vk, check, log);
        ParticleLightSelfCheck(vk, check, log);
        GlowLayerSelfCheck(vk, check, log);
        ReflShadeSelfCheck(vk, check, log);
        ShadowPlaneSelfCheck(vk, check, log);
        NearMoverSelfCheck(vk, check, log);
        SkinLightSelfCheck(vk, check, log);
        MoverDebtSelfCheck(vk, check, log);
        AmbientClassApprovedSelfCheck(vk, check, log);
        SofteningApprovedSelfCheck(vk, check, log);
        TranslucenceApprovedSelfCheck(vk, check, log);
        DisplacementApprovedSelfCheck(vk, check, log);
        DisplacementFadeApprovedSelfCheck(vk, check, log);
        ColourFilterApprovedSelfCheck(vk, check, log);
        HighlightResolveSelfCheck(vk, check, log);
        LutApprovedSelfCheck(vk, check, log);
        HighlightWalkSelfCheck(vk, check, log);
        TriggerDecalSelfCheck(vk, check, log);
        BlendedReactiveSelfCheck(vk, check, log);
        AoContactSelfCheck(vk, check, log);
        AoAccumSelfCheck(vk, check, log);
        CullPassVk.GoldenCheck(vk, check, log);
        CasterGatherVk.GoldenCheck(vk, check, log);
        CasterLayeredSelfCheck(vk, check, log);
        ContentSolidSelfCheck(vk, check, log);
        ContentTintSelfCheck(vk, check, log);
        WarmUpSelfCheck(vk, check, log);
        ThrownLoadSelfCheck(vk, check);
        AlloyRenderer.RefusedContentSelfCheck(vk, check);
        AlloyRenderer.SkyTakeoverSelfCheck(vk, check, log);
        EngineLayoutSelfCheck(vk, check, log);
        ResidencyApprovedSelfCheck(vk, check, log);
        MoveBackFoundSelfCheck(vk, check, log);
        WeatherMapsFoundSelfCheck(vk, check, log);
        SnowGroundImageSelfCheck(vk, check, log);
        EvictFoundSelfCheck(vk, check, log);
        RefusedRoomFoundSelfCheck(check, log);
        ContentTintApprovedSelfCheck(vk, check, log);
        ContentSelfIllumSelfCheck(vk, check, log);
        ContentAoSelfCheck(vk, check, log);
        ContentLayersSelfCheck(vk, check, log);
        StrandsSelfCheck(vk, check, log);
        ContentInlineSelfCheck(vk, check, log);
        RainRingSelfCheck(vk, check, log);
        WeatherImpulseSelfCheck(vk, check, log);
        FluidNsSelfCheck(vk, check, log);
        AoMapApprovedSelfCheck(vk, check, log);
        UnseenSilhouetteApprovedSelfCheck(vk, check, log);
        UnseenFadeApprovedSelfCheck(vk, check, log);
        UnseenServerLookApprovedSelfCheck(vk, check, log);
        UnseenLookEdgesSelfCheck(vk, check, log);
        HostedMainApprovedSelfCheck(vk, check, log);
        vk.PresentDeviceCheck(check, log);
        vk.PresentHoldCheck(check, log);
        vk.FrameHoldCheck(check, log);
        vk.UploadApprovedExamples(check);
        vk.ScreenCheck(check, log);
    }

    /// <summary>FSR 3.1 against a supersampled scene, on this device.</summary>
    static partial void FsrSelfCheck(VkBackend vk, Checker check, ExtenderLog log);

    /// <summary>The version line every golden stage opens with, and the one the shipped libraries open with.</summary>
    private const string Version = ShaderStages.Version;

    /// <summary>The storage block pair every case-per-group golden reads and writes, on the points
    /// <see cref="SsboSlots"/> names -- interpolated, so the GLSL and the bind are one number. Internal because
    /// the binding contract reads it as one of the stages composed in C#.</summary>
    internal static string CaseBlocks(int inFloats, int outFloats) =>
        $"layout(std430, binding = {SsboSlots.GoldenIn}) readonly buffer CxGoldenIn {{ float uIn[]; }};\n"
      + $"layout(std430, binding = {SsboSlots.GoldenOut}) writeonly buffer CxGoldenOut {{ float uOut[]; }};\n"
      + $"const int CX_GOLD_IN = {inFloats}, CX_GOLD_OUT = {outFloats};\n";

    /// <summary><paramref name="pipe"/> over one group per case, <paramref name="input"/> on
    /// <see cref="SsboSlots.GoldenIn"/> and <paramref name="outFloats"/> floats read back off
    /// <see cref="SsboSlots.GoldenOut"/>. Null when a step was refused; <paramref name="extra"/> binds beside them.</summary>
    private static float[]? RunCases(VkBackend vk, ExtenderLog log, PipelineId pipe, int groups,
                                     ReadOnlySpan<float> input, int outFloats, string label,
                                     ReadOnlySpan<BufferBinding> extra = default,
                                     ReadOnlySpan<BufferBinding> ubos = default)
    {
        BufferId inb = vk.CreateBuffer(new BufferDesc(Math.Max(input.Length, 1) * sizeof(float),
            BufferUse.Storage | BufferUse.CopyDst, MemoryKind.Device, label + " cases"));
        BufferId outb = vk.CreateBuffer(new BufferDesc(outFloats * sizeof(float),
            BufferUse.Storage | BufferUse.CopySrc, MemoryKind.Device, label + " answers"));
        float[]? got = null;
        if (!inb.IsNull && !outb.IsNull)
        {
            Span<BufferBinding> ssbo = stackalloc BufferBinding[2 + extra.Length];
            ssbo[0] = new BufferBinding(SsboSlots.GoldenIn, inb);
            ssbo[1] = new BufferBinding(SsboSlots.GoldenOut, outb);
            extra.CopyTo(ssbo[2..]);
            var cl = new CommandList(label, 1 << 16, log);
            cl.UpdateBuffer(inb, 0, MemoryMarshal.AsBytes(input));
            cl.ZeroBuffer(outb);
            cl.SetPipeline(pipe);
            cl.BindSet(0, new BindSet(ubos, ssbo, default, default));
            cl.Dispatch(groups);
            var answers = new float[outFloats];
            if (vk.Submit(cl) && vk.ReadBack(outb, MemoryMarshal.AsBytes(answers.AsSpan()))) got = answers;
        }
        vk.Destroy(inb);
        vk.Destroy(outb);
        return got;
    }

    /// <summary>The one function <paramref name="signature"/> opens, from <paramref name="src"/>, through the brace
    /// that closes its body, so a one-line function brings nothing after it. Empty when the library no longer
    /// declares it, which each golden reports rather than passing.</summary>
    private static string Function(string src, string signature)
    {
        int at = src.IndexOf(signature, StringComparison.Ordinal);
        int open = at < 0 ? -1 : src.IndexOf('{', at);
        for (int i = open, depth = 0; i >= 0 && i < src.Length; i++)
        {
            depth += src[i] == '{' ? 1 : src[i] == '}' ? -1 : 0;
            if (depth == 0) return src[at..(i + 1)] + "\n";
        }
        return "";
    }

    /// <summary>The whole line declaring <paramref name="name"/> in <paramref name="src"/>, empty when there is
    /// none: a constant a golden has to compile against the value the shipped library gives it.</summary>
    private static string Declaration(string src, string name)
    {
        int at = src.IndexOf(name, StringComparison.Ordinal);
        if (at < 0) return "";
        int open = src.LastIndexOf('\n', at) + 1, end = src.IndexOf(';', at);
        return end < 0 ? "" : src[open..(end + 1)] + "\n";
    }
}
