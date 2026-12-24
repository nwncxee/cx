using System;
using System.Collections.Generic;
using System.Numerics;
using CX.Alloy.Db;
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
        OracleStagedSitOut(r, e, pins);
    }

    /// <summary>The passes that draw what the scene database staged, with one volume, element and group staged by hand: the
    /// beams, the halos and the particles.</summary>
    private static void OracleStagedSitOut(OracleRun r, OracleEffectState e, UniformPins pins)
    {
        VkColourState c = _vkc;
        Matrix4x4 view = r.View, proj = r.Proj;
        pins.Hold(_vkBeam, v => _vkBeam = v, e.Beam);
        pins.Hold(_vkHalo, v => _vkHalo = v, e.Halo);
        Halos.UniformOracleElement(pins);
        Particles.UniformOracleGroup(pins, OracleTexA);
        OracleSitsOut(r, "halos", VkSit.Halos, 0, () => VkHaloPass(r.Vk, r.Cl, c, view, proj, r.Viewport, r.Log));
        bool full = false;
        OracleSitsOut(r, "particles", VkSit.Particles, 0, () =>
        {
            Matrix4x4 v = view, p = proj;
            return VkPartLayers(r.Cl, e.Part, c, &v, &p, _eyePos, false, false, r.Viewport, OracleNear, OracleFar, 1, out full);
        });
        r.To.Check.Expect(full, "particles: a pass that sat out leaves nothing for the velocity to draw");

        if (!MeshArena.ResetForCheck()) { r.To.Check.Expect(false, "beams: precondition: the mesh arena is in use"); return; }
        int range = MeshArena.AcquireRaw(BeamFixtureContent, MeshArena.Fmt.Static, 4, WorldFixtureQuad(), WorldFixtureIdx, 6, null, 0, null, 0,
                                         Vector3.Zero, new Vector3(1f, 1f, 0f));
        try
        {
            MeshArena.VkPumpForCheck(r.Vk);
            MeshArena.FakeResidentForCheck(MeshArena.Fmt.Static);
            Beams.UniformOracleVolume(pins, range);
            r.To.Check.Expect(range > 0 && Beams.StageVk(out _, out _, out _) == 1, "beams: precondition: the volume is not staged");
            OracleSitsOut(r, "beams", VkSit.Beams, 0, () => VkBeamPass(r.Vk, r.Cl, c, view, proj, r.Viewport, r.Log));
        }
        finally
        {
            if (range > 0) MeshArena.Release(range);
            MeshArena.FrameEdgeForCheck();
            MeshArena.VkForgetForCheck();
            MeshArena.ResetForCheck();
        }
    }

    /// <summary>The grass under a full arena: neither its scatter nor its draws are recorded.</summary>
    private static void OracleGrassSitsOut(OracleRun r, VkGrassState g, GrassField.VkFrame f)
    {
        VkColourState c = _vkc;
        Matrix4x4 vp = r.Vp;
        OracleQuiet();
        bool drew = true;
        OracleSitsOut(r, "grass scatter", VkSit.Grass, 0, () =>
        {
            VkWorldBegin(WorldKindGrass);   // the scatter gathers no draw: this drops the last test's
            drew = VkGrassScattered(r.Cl, c, g, in f, in vp);
            return true;
        });
        r.To.Check.Expect(!drew, "grass scatter: records nobody wrote count as scattered");
        OracleQuiet();
        drew = true;
        OracleSitsOut(r, "grass", VkSit.Grass, 0, () =>
        {
            Matrix4x4 m = vp;
            drew = VkGrassDrawn(r.Cl, c, g, in f, &m, r.Viewport, OracleNear, OracleFar, true, false, default, default);
            return true;
        });
        r.To.Check.Expect(!drew, "grass: blades nobody drew count as drawn");
    }
}
