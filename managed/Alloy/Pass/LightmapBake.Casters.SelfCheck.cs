using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>Found tests of the casters a page is baked with. One whose texture has not come casts a solid shadow, one whose
/// pipeline is still being built none, and a page lit so was kept so, in the cache too. Oracle: a caster, a page and its light
/// written by hand.</summary>
internal static unsafe partial class LightmapBake
{
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void CastersSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "LightmapBake.CastersSelfCheck");
        BakeVkState was = _vkb;
        (bool, int, bool, bool, bool, ulong) old = (Hold, _held.Frames, _edgePending, _noLoadEdge, Lightmap.G.Master!.V, SetHash);
        (int page, int light, int skips) = (_bakePage, _bakeLight, _bakeSkips);
        VkBackend vk = VkBackend.Headless(log, 64);
        try
        {
            NoPageForASlab(check, vk);
            NoLightPastASlab(check, vk);
            NoLightThroughACaster(check, vk);
        }
        finally
        {
            Revoke();
            CasterTable.NewForCheck();
            _bakeLights.Clear();
            (_vkb, _bakePage, _bakeLight, _bakeSkips) = (was, page, light, skips);
            (Hold, _held.Frames, _edgePending, _noLoadEdge, Lightmap.G.Master!.V, SetHash) = old;
        }
        log.Info(check.Ok ? "LightmapBake.CastersSelfCheck: passed" : "LightmapBake.CastersSelfCheck: FAILED");
    }

    // Given a surface to bake, and a caster that stands still and is cut by a texture on its way
    // When the bake looks for a page to open, before and after the texture's first image
    // Then it opens one only after: until then a leaf casts a slab
    private static void NoPageForASlab(Checker check, VkBackend vk)
    {
        Waiting(check, vk);
        Queue(0); _pending++;
        TexId leaf = TexRegistry.AllocForCheck("cx_selfcheck_bake_leaf");
        CasterTable.NewForCheck();
        CasterTable.Rows[0] = new CasterTable.Row { Slot = FixtureSlot, Texture = (int)leaf.Value };
        CasterTable.Now.Count = 1;
        CasterPass.WithBakeCubesForCheck(vk, unmade: 0, () =>
        {
            check.Expect(CasterPass.StillUncut, "precondition: a caster waits for its texture");
            BeginPage();
            check.Expect(_rects[0].State == RState.Queued, "a page was opened while a caster of the static set had no image to be cut by");
            TexRegistry.LandPreview(leaf, 0xC1u, 0, TexCoverage.Cutout);
            BeginPage();
            check.Expect(_rects[0].State != RState.Queued, "no page is opened once the caster's texture has its first image");
        });
        TexRegistry.Release(leaf);
    }

    // Given an open page with its cubes drawn, and a caster that has come since, cut by a texture on its way
    // When the bake would light the page by those cubes, and ask for the next, before and after the texture's first image
    // Then it does so only after
    private static void NoLightPastASlab(Checker check, VkBackend vk)
    {
        Waiting(check, vk);
        TexId leaf = TexRegistry.AllocForCheck("cx_selfcheck_bake_frond");
        CasterTable.NewForCheck();
        _vkb.Built = true;
        (_bakePage, _bakeLight, _bakeSkips) = (0, 0, 0);
        _bakeLights.Clear(); _bakeLights.Add(0);
        CasterTable.Rows[0] = new CasterTable.Row { Slot = FixtureSlot, Texture = (int)leaf.Value };
        CasterTable.Now.Count = 1;
        CasterPass.WithBakeCubesForCheck(vk, unmade: 0, () =>
        {
            foreach (bool come in (bool[])[false, true])
            {
                if (come) TexRegistry.LandPreview(leaf, 0xC1u, 0, TexCoverage.Cutout);
                (_vkb.QN, _vkb.QPage, _vkb.QFrom, _vkb.QSet) = (1, 0, 0, SetHash);
                check.Expect(CubesDrawn == come, $"a page {(come ? "is not" : "is")} lit by cubes with a caster in them whose texture has {(come ? "" : "not ")}come");
                int skips = _bakeSkips;
                VkQueueCubes();   // refused: nothing is staged to draw
                check.Expect(_bakeSkips - skips == (come ? 1 : 0), $"with the caster's texture {(come ? "there" : "on its way")}, cubes were asked for {_bakeSkips - skips} times");
            }
        });
        TexRegistry.Release(leaf);
    }

    // Given an open page, and the cubes of its light as a flush left them
    // When that flush found the pipeline of a caster still to be made
    // Then the page is not lit by them, and no cube is asked for before the pipeline is there
    private static void NoLightThroughACaster(Checker check, VkBackend vk)
    {
        Waiting(check, vk);
        CasterTable.NewForCheck();
        _vkb.Built = true;
        (_bakePage, _bakeLight, _bakeSkips) = (0, 0, 0);
        _bakeLights.Clear(); _bakeLights.Add(0);
        foreach (int unmade in (int[])[1, 0])
            CasterPass.WithBakeCubesForCheck(vk, unmade, () =>
            {
                (_vkb.QN, _vkb.QPage, _vkb.QFrom, _vkb.QSet) = (1, 0, 0, SetHash);
                check.Expect(CubesDrawn == (unmade == 0), $"cubes drawn with {unmade} caster pipelines still to be made {(unmade == 0 ? "do not light" : "light")} the page");
                int skips = _bakeSkips;
                VkQueueCubes();   // refused: nothing is staged to draw
                check.Expect(_bakeSkips - skips == 1 - unmade, $"with {unmade} caster pipelines still to be made, cubes were asked for {_bakeSkips - skips} times");
            });
    }
}
