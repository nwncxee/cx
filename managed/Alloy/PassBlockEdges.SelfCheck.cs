using System;
using System.Numerics;
using CX.Framework;

namespace CX.Alloy;

/// <summary>Inputs a pass block follows that move inside one frame: a second scene republishes the area light,
/// the cube count the program reads must be the block's, and the async fog list uploads its own copy. Oracle:
/// hand-written values, build counts and arena offsets.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The staged pass block as a dispatch of a list on another queue asks for it, from arena offset
    /// <paramref name="since"/> on.</summary>
    private static int PassSince(int since)
    {
        ReadOnlySpan<byte> block = PassStaged;
        fixed (byte* p = block)
            return RustHost.cxrs_alloy_arena_pass(_vkc.ArenaKey, p, (nuint)block.Length, _ps.Stamp, VkProbeMips, since);
    }

    internal static bool PassBlockEdgesSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AlloyRenderer.PassBlockEdges.SelfCheck");
        int frameWas = _frameSeq, cubesWas = CasterPass.CubeCount;
        bool hasWas = FrameInputs.HasAreaAmbient, latchWas = Diag._ambientFallbackLogged;
        Vector3 ambWas = FrameInputs.AreaAmbient;
        float ambScaleWas = Lighting.Ambient.V;
        VkColourState keep = _vkc;
        try
        {
            // an arena of the check's own: the goldens' device closed the one it had when it went
            _vkc = new VkColourState();
            _frameSeq = 7;
            ResetPassPeriod();

            // Pin light.ambient so a user's light.ambient=0 in cx.cfg cannot collapse 0.25 and 0.5 to equal zeros.
            Lighting.Ambient.V = 1f;
            FrameInputs.HasAreaAmbient = true; FrameInputs.AreaAmbient = new Vector3(0.25f);
            PassBinds2(0, 0, 640, 480, 1);
            FrameInputs.AreaAmbient = new Vector3(0.5f);
            PassBinds2(0, 0, 640, 480, 1);
            check.Expect(PassNoteOne().Contains("2 built/frame"), "a second scene's area light inside one frame reused the first scene's block");
            check.Expect(PassStagedBlock()->Ambient == new Vector3(0.5f), "the block kept the first scene's ambient");

            CasterPass.CubeCount = cubesWas + 3;
            PassBinds2(0, 0, 640, 480, 1);
            check.Expect(PassNoteOne().Contains("3 built/frame"), "a cube count that moved inside one frame reused a block staged at the old count");

            // light.ambient=0 still rebuilds on a new scene's area ambient and stages zero.
            ResetPassPeriod();
            Lighting.Ambient.V = 0f;
            FrameInputs.AreaAmbient = new Vector3(0.25f);
            PassBinds2(0, 0, 640, 480, 1);
            FrameInputs.AreaAmbient = new Vector3(0.5f);
            PassBinds2(0, 0, 640, 480, 1);
            check.Expect(PassNoteOne().Contains("2 built/frame"), "light.ambient=0 reused the first scene's block");
            check.Expect(PassStagedBlock()->Ambient == Vector3.Zero, "light.ambient=0 did not stage zero ambient");

            // the fog's async list runs beside the graphics list that uploaded the first copy, so it may not reuse it
            VkArenaRewind();
            PassBinds2(0, 0, 640, 480, 1);
            int graphics = VkArenaPass();
            int own = _vkc.ArenaUsed;
            PassBinds2(0, 0, 640, 480, 1);
            int async = PassSince(own);
            check.Expect(graphics >= 0 && async >= own, $"the async list reused the copy at {graphics}, below its own upload at {own}");
            check.Expect(VkArenaPass() == async, "a graphics bind after the async list took a third copy");
            VkArenaRewind();
        }
        finally
        {
            _vkc = keep;
            Lighting.Ambient.V = ambScaleWas;
            CasterPass.CubeCount = cubesWas;
            FrameInputs.HasAreaAmbient = hasWas; FrameInputs.AreaAmbient = ambWas;
            Diag._ambientFallbackLogged = latchWas;
            _frameSeq = frameWas;
            ResetPassPeriod();
        }
        log.Info(check.Ok ? "AlloyRenderer.PassBlockEdges.SelfCheck: passed" : "AlloyRenderer.PassBlockEdges.SelfCheck: FAILED -- see above");
        return check.Ok;
    }
}
