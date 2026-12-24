using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>Found test of what a frame whose scene targets wait for room leaves to the GUI, on a device that makes
/// nothing. Oracle: a frame that drew no world, by hand.</summary>
public sealed unsafe partial class AlloyRenderer
{
    // Given scene targets of which the depth was made and the rest wait for room
    // When the frame is handed to the GUI, and again once every target is there
    // Then the first gives the windows no depth to test against and counts as no picture, so the GUI clears the screen, and
    // the second gives them the depth and covers the screen
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SceneWaitSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AlloyRenderer.SceneWaitSelfCheck");
        VkBackend vk = VkBackend.Headless(log, 64);
        ImageId depth = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.D32F, 64, 64, 1, 1, 1, 1, ImageUse.DepthTarget, "waiting scene depth"));
        check.Expect(!depth.IsNull, "precondition: the headless device names no image");
        int* viewport = stackalloc int[4] { 0, 0, 64, 64 };
        // -1 in the fourth column's third row: a perspective, which the UI's depth terms can read
        var proj = new Matrix4x4(1f, 0f, 0f, 0f, 0f, 2f, 0f, 0f, 0f, 0f, -1.0625f, -1f, 0f, 0f, -1.03125f, 0f);
        using var pins = new UniformPins();
        pins.Hold(_vkc, v => _vkc = v, new VkColourState { Dev = vk, W = 64, H = 64, Depth = depth, TargetTries = 1 });
        try
        {
            int covered = PostChain.ResolveSeq;
            VulkanFrame.NoteWorld(Matrix4x4.Identity, proj, viewport);
            check.Expect(!UiScene.GetVk(out _, out _, out _), "windows test their world anchors against a depth nothing was drawn into");
            check.Expect(PostChain.ResolveSeq == covered, "a frame that drew no world counts as covering the screen, so the GUI draws over the last picture");
            _vkc.TargetTries = 0;
            VulkanFrame.NoteWorld(Matrix4x4.Identity, proj, viewport);
            check.Expect(UiScene.GetVk(out _, out _, out ImageId got) && got == depth, "windows have no depth to test against once the world draws again");
            check.Expect(PostChain.ResolveSeq == covered + 1, "a world frame does not count as covering the screen");
        }
        finally { UiScene.Spent(); }
        log.Info(check.Ok ? "AlloyRenderer.SceneWaitSelfCheck: passed" : "AlloyRenderer.SceneWaitSelfCheck: FAILED");
    }

    // Given a frame whose scene targets wait for room
    // When it is recorded
    // Then it ends well after the shadows, before the lightmap and the first pass that draws into those targets
    private static void OracleSceneWaits(OracleRun r)
    {
        using UniformPins pins = OraclePins(r, OracleStates[0]);
        // a colour state of the frame's own: the pinned one holds buffers of the harness's
        pins.Hold(_vkc, v => _vkc = v, new VkColourState { Dev = r.Vk });
        r.To.Check.Expect(VkEnsure(r.Vk, OracleW, OracleH, r.Log), "precondition: the colour bracket stands");
        (_vkc.TargetTries, _vkc.TargetsAt) = (1, long.MaxValue);
        int* display = stackalloc int[4] { 0, 0, OracleW, OracleH };
        Matrix4x4 vp = r.Vp;
        var rec = default(VulkanFrame.RecordPhaseTicks);
        r.Cl.Reset();
        bool ok = VkRecordFrame(r.Vk, r.Cl, default, in vp, in vp, in r.View, in r.Proj, r.Viewport, display, OracleNear, OracleFar,
                                lightingOn: true, perspective: true, groups: 0, r.Log, ref rec);
        r.To.Check.Expect(ok, "a frame whose scene targets wait for room ends Alloy");
        r.To.Check.Expect(rec.Shadow > 0 && rec.Lightmap == 0, $"a frame draws into scene targets it does not have (shadow {rec.Shadow}, lightmap {rec.Lightmap} ticks)");
        r.Cl.Reset();
    }
}
