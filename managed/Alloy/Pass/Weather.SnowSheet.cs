using System.Numerics;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The near snow surface's side of the weather: its setting, and what it reads of the snow. The surface itself is
/// <c>AlloyRenderer.VkSnowSheet</c>.</summary>
internal static unsafe partial class Weather
{
    /// <summary>Draw the snow near the camera as a surface of its own. The player's alone to turn on: what it costs is his.</summary>
    internal static readonly Knob<bool> SnowSheet;

    private static void DeclareSheetKnob(out Knob<bool> sheet)
    {
        G.Section("Ground & puddles");
        sheet = G.Toggle("snowsheet", "Deep snow surface", false, Tier.Advanced,
                         help: "Experimental. Gives the snow near you real depth: feet sink into it, and banks and drifts stand up from the ground. Costs graphics performance while snow lies, and may look wrong in places. Off draws snow flat on the ground.");
    }

    /// <summary>What this frame asks the surface with; <paramref name="view"/> is whether it is the player's own view of a lit
    /// world.</summary>
    internal static RustAlloySheetAsk SheetAsk(bool view) => new()
    {
        Focus = FrameInputs.HasFocus ? FrameInputs.Focus : FrameInputs.CameraPos,
        Cover = SnowShown, FullM = SnowCoverM, Extent = FrameInputs.AreaExtent,
        Eye = new Vector2(AlloyRenderer.EyePos.X, AlloyRenderer.EyePos.Y),
        On = SnowSheet.V && !TilesetSkipsSnow ? (byte)1 : (byte)0, View = view ? (byte)1 : (byte)0,
        Maps = EsmOk && Cover.V && CasterPass.CoverFresh ? (byte)1 : (byte)0,
    };

    /// <summary>The weather's terms of the surface's vertices, which are the lit stage's own, so that both put the snow in one
    /// place. False when the cover view has no inverse.</summary>
    internal static bool SheetTerms(ref TrackLatch tracks, ref RustAlloySnowSheetTerms t)
    {
        RustAlloyLitTerms l = default;
        LitTerms(ref l, false, ref tracks);
        t.CoverVp = l.CoverVp;
        t.Weather = l.Weather;
        t.SnowLook = l.SnowLook;
        t.SnowLight = l.SnowLight;
        t.SnowPom = l.SnowPom;
        t.CoverLayer = l.CoverLayer;
        t.WxEdge = l.WxEdge;
        t.WxRun = l.WxRun;
        t.TrackBounds = l.TrackBounds;
        t.CoverEsm = EsmTerms(false);
        t.SnowArea = l.SnowArea;
        t.SnowMapXf = l.SnowMapXf;
        t.SnowForm = l.SnowForm;
        t.WxCache = l.WxCache;
        t.Eye = AlloyRenderer.EyePos;
        return Matrix4x4.Invert(l.CoverVp, out t.CoverInv);
    }
}
