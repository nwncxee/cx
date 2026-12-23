using System;
using System.Collections.Generic;
using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    // --- a full uniform arena: a pass sits the frame out and says so, and the frame goes on

    /// <summary>The arena's episode of refusals over, so that the next one is said: the frames it takes, and one.</summary>
    private static void OracleQuiet()
    {
        for (int f = 0; f <= 300; f++) VkArenaRewind();
    }

    // Given an arena with no room and nothing said yet
    // When a pass that needs a block runs, twice
    // Then the frame goes on both times with `flushed` passes recorded, the pass is said to lack room once, and a block refused
    // for another reason is told apart
    private static void OracleSitsOut(OracleRun r, string name, VkSit pass, int flushed, Func<bool> run)
    {
        for (int f = 0; f < 2; f++)
        {
            VkArenaRewind();
            _vkc.ArenaUsed = ArenaCap;
            bool ok = false;
            List<RustAlloyWorldFrame> got = OracleFlushed(r, true, () => ok = run());
            r.To.Check.Expect(ok, $"{name}: a full arena leaves the frame going on without the pass");
            r.To.Check.Expect(got.Count == flushed && _vkWorld.NBatches == 0, $"{name}: nothing is drawn of blocks that were refused ({got.Count} pass(es), {_vkWorld.NBatches} draw(s))");
        }
        // 1 no room, 2 refused, 0 said before
        VkArena(stackalloc byte[1]);
        byte room = RustHost.cxrs_alloy_arena_sits(_vkc.ArenaKey, pass), other = RustHost.cxrs_alloy_arena_sits(_vkc.ArenaKey, pass);
        r.To.Check.Expect(room == 0 && other == 2, $"{name}: the pass was said to lack room, and nothing else ({room}, {other})");
        VkArenaRewind();
    }

    /// <summary>The storm, the precipitation in the scene and after the resolve, and the highlight's glow under a full arena. The
    /// overlay the taa stage samples is cleared all the same.</summary>
    private static void OracleFullArena(OracleRun r, OracleEffectState e)
    {
        using UniformPins pins = OraclePins(r, OracleStates[0]);
        VkColourState c = _vkc;
        VkWxState s = e.Wx;
        pins.Hold(_vkWx, v => _vkWx = v, s);
        pins.Hold((s.Late, s.LateFailed), v => (s.Late, s.LateFailed) = v, (false, true));
        r.To.Check.Expect(Matrix4x4.Invert(r.Vp, out Matrix4x4 inv), "the view inverts");
        Matrix4x4 view = r.View, proj = r.Proj;
        StormLook look = StormLookNow(e.Storm, skyDomeDrew: false);
        ImageId screen = OracleImage(r.Vk, "full arena's screen");
        var mask = new ColorAttachment(OracleImage(r.Vk, "full arena's mask"), 0, 0, LoadOp.Load, StoreOp.Store, default);

        OracleQuiet();
        OracleSitsOut(r, "storm clouds", VkSit.StormClouds, 0, () => VkStormSkyRecord(r.Cl, e.Storm, c, screen, c.Depth, inv, proj, OracleW, OracleH, in look));
        OracleSitsOut(r, "storm", VkSit.Storm, 0, () => VkStormEffectsRecord(r.Cl, e.Storm, c, screen, in mask, c.Depth, true, inv, 9, view, proj, OracleW, OracleH, in look));
        OracleSitsOut(r, "precipitation", VkSit.Weather, 0, () => VkWeatherPass(r.Vk, r.Cl, c, view, proj, r.Viewport, OracleNear, OracleFar, true, r.Log));
        r.To.Check.Expect(!s.Fell && !s.Dripped && !s.Splashed, "precipitation: what was not drawn draws no motion");
        (s.Late, s.LateFailed) = (true, false);
        (s.Fell, s.Dripped, s.Splashed) = (true, true, true);
        LoadOp load = default;
        OracleSitsOut(r, "precipitation after the resolve", VkSit.WeatherLate, 1, () =>
        {
            Func<RustAlloyWorldFrame, bool> count = r.Vk.Fake!.World!;
            r.Vk.Fake.World = f => { load = f.Colors[0].Load; return count(f); };
            return VkWeatherLate(r.Vk, r.Cl, screen, clear: true, OracleW, OracleH, OracleNear, OracleFar, r.Log);
        });
        r.To.Check.Expect(load == LoadOp.Clear, "precipitation after the resolve: its overlay is cleared, not left as the last frame had it");
        OracleSitsOut(r, "highlight glow", VkSit.Glow, 0, () =>
        {
            int* display = stackalloc int[4] { 0, 0, OracleW, OracleH };
            return VkGlowRecord(r.Vk, r.Cl, e.Glow, c, screen, VkTextures.Image(OracleTexA), OracleSampler(r.Vk, "full arena's glow"), false, 6, in view, in proj, display) == 0;
        });
    }
}
