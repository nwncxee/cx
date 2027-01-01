using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>Focus-lighting checks for <see cref="SceneFeed.LightingAt"/> (<c>Scene::GetLightingValueAtFocus</c>
/// @0x562aa0 + <c>LightManager::GetEmitterLighting</c> @0x5c1970). Oracle: hand-computed values from the
/// engine's linear attenuation, display-space directional sum, channel clamp to 1, and <c>CNWCArea::GetIsDark</c>
/// @0x805930 hysteresis thresholds (0.6062 dark / 0.8660 bright).</summary>
internal static class SceneFeedLightingSelfCheck
{
    private const float DarkThreshold = 0.6062f;
    private const float BrightThreshold = 0.8660f;
    private const float SunReach = 10000f;

    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "SceneFeed.Lighting.SelfCheck");
        int fadeWas = Lighting.Fadeout.V;
        bool ambWas = FrameInputs.HasAreaAmbient, difWas = FrameInputs.HasAreaDiffuse;
        Vector3 ambColWas = FrameInputs.AreaAmbient, difColWas = FrameInputs.AreaDiffuse;
        uint sceneWas = FrameInputs.LightScene;

        DbId world = default, otherWorld = default, gui = default;
        DbId sunObj = default, fxObj = default, composedObj = default, torchObj = default;
        DbId ambLit = default, difLit = default;
        DbId lampObj = default;
        DbId fxPart = default, composedPart = default, torchPart = default, lampPart = default;

        try
        {
            Lighting.Fadeout.V = 0;
            SceneInputs.Revoke();
            DbInputs.Reset();

            world = SceneDb.Scenes.Alloc();
            otherWorld = SceneDb.Scenes.Alloc();
            gui = SceneDb.Scenes.Alloc();
            SceneDb.SceneIsWorld[world.Index] = true;
            SceneDb.SceneIsWorld[otherWorld.Index] = true;
            SceneDb.SceneIsWorld[gui.Index] = false;
            SceneDb.SceneAmbient[world.Index] = Vector3.Zero;
            SceneDb.SceneAmbient[otherWorld.Index] = Vector3.Zero;
            SceneDb.SceneAmbient[gui.Index] = Vector3.One;

            var focus = new Vector3(10f, 20f, 0f);
            SceneDb.SceneFocus[world.Index] = focus;

            // Area directional pair (ambient + diffuse), carried on a scene object as in a real area.
            sunObj = AllocObj(world, Vector3.Zero);
            ambLit = AllocDirLight(sunObj, new Vector3(0.10f, 0.10f, 0.15f), ambientOnly: true);
            difLit = AllocDirLight(sunObj, new Vector3(0.15f, 0.15f, 0.20f), ambientOnly: false);

            var noArea = new FrameHoist { RadiusMult = 1f };
            DbLights.Walk(world, in noArea);

            // 1. Dark area, darkvision OFF (exclude = null): must evaluate at SceneFocus with display-space
            // area ambient + diffuse (0.25, 0.25, 0.35), magnitude ~0.4975 <= 0.6062 -> dark.
            Vector3 darkOff = SceneFeed.LightingAt(world, default);
            var expectedDark = new Vector3(0.25f, 0.25f, 0.35f);
            check.Expect(Near(darkOff, expectedDark, 1e-3f),
                         $"dark area with null exclude sums display-space area pair ({darkOff}, expected {expectedDark})");
            check.Expect(darkOff.Length() <= DarkThreshold,
                         $"dark area magnitude {darkOff.Length():F4} triggers darkvision (<= {DarkThreshold})");

            // 2. Darkvision ON: TDN's fx_light_clr (0.2, 0.7, 0.5), radius 20, standing right at focus.
            // Without exclusion its magnitude is ~1.351 >= 0.8660 (bright -> strobe loop). With exclusion,
            // LightingAt(world, fxObj) must ignore fxObj's light and stay at (0.25, 0.25, 0.35).
            fxObj = AllocObj(world, focus);
            fxPart = AllocPartLight(fxObj, focus, new Vector3(0.2f, 0.7f, 0.5f), radius: 20f, ambientOnly: true);
            DbLights.Walk(world, in noArea);

            Vector3 darkOnExcluded = SceneFeed.LightingAt(world, fxObj);
            check.Expect(Near(darkOnExcluded, expectedDark, 1e-3f) && darkOnExcluded.Length() <= DarkThreshold,
                         $"excluding fx_light_clr keeps focus dark ({darkOnExcluded}, |c|={darkOnExcluded.Length():F4})");

            Vector3 darkOnUnexcluded = SceneFeed.LightingAt(world, default);
            check.Expect(Near(darkOnUnexcluded, new Vector3(0.45f, 0.95f, 0.85f), 1e-3f)
                         && darkOnUnexcluded.Length() >= BrightThreshold,
                         $"unexcluded fx_light_clr is live in the rig ({darkOnUnexcluded}, |c|={darkOnUnexcluded.Length():F4})");

            // 3. Sampling uses SceneFocus, NOT exclude's ObjPos, and clamps channels to 1.0.
            // Place a campfire (1.0, 0.8, 0.4), radius 12, 2 units from focus -> atten = 10/12 = 5/6.
            // Expected before clamp: (0.25 + 0.8333, 0.25 + 0.6667, 0.35 + 0.3333) = (1.0833, 0.9167, 0.6833)
            // -> clamped to (1.0, 0.9167, 0.6833), |c| = 1.519 >= 0.8660 (bright -> darkvision turns off).
            SceneDb.ObjPos[fxObj.Index] = new Vector3(500f, 500f, 0f);
            torchObj = AllocObj(world, focus + new Vector3(2f, 0f, 0f));
            torchPart = AllocPartLight(torchObj, focus + new Vector3(2f, 0f, 0f), new Vector3(1f, 0.8f, 0.4f), radius: 12f, ambientOnly: false);
            DbLights.Walk(world, in noArea);

            Vector3 nearTorch = SceneFeed.LightingAt(world, fxObj);
            var expectedTorch = new Vector3(1f, 0.25f + 0.8f * (10f / 12f), 0.35f + 0.4f * (10f / 12f));
            check.Expect(Near(nearTorch, expectedTorch, 1e-3f) && nearTorch.Length() >= BrightThreshold,
                         $"nearby torch at SceneFocus lights past bright threshold and clamps to 1 ({nearTorch}, expected {expectedTorch})");

            // 4. Composed child of exclude IS excluded; a separate attached gob is NOT excluded.
            composedObj = AllocObj(world, focus);
            SceneDb.ObjAttachTo[composedObj.Index] = fxObj;
            SceneDb.ObjSeamFlags[composedObj.Index] |= (uint)SeamFlag.Composed;
            composedPart = AllocPartLight(composedObj, focus, new Vector3(0.6f, 0.6f, 0.6f), radius: 15f, ambientOnly: false);

            // Hide the campfire so only the composed sub-object light is active alongside fxObj.
            SceneDb.ObjVisible[torchObj.Index] = false;
            DbLights.Walk(world, in noArea);
            Vector3 composedExcluded = SceneFeed.LightingAt(world, fxObj);
            check.Expect(Near(composedExcluded, expectedDark, 1e-3f),
                         $"composed sub-object light of exclude is also excluded ({composedExcluded})");

            SceneDb.ObjSeamFlags[composedObj.Index] &= ~(uint)SeamFlag.Composed;
            Vector3 nonComposedIncluded = SceneFeed.LightingAt(world, fxObj);
            check.Expect(Near(nonComposedIncluded, new Vector3(0.85f, 0.85f, 0.95f), 1e-3f),
                         $"separate attached gob light is not excluded ({nonComposedIncluded})");

            // 4b. A Lit-table light (tile/placeable light record) owned by exclude is also excluded.
            DbId litOwned = SceneDb.Lights.Alloc();
            try
            {
                int lk = litOwned.Index;
                SceneDb.LitObj[lk] = fxObj;
                SceneDb.LitPart[lk] = -1;
                SceneDb.LitPos[lk] = focus;
                SceneDb.LitColour[lk] = new Vector3(0.5f, 0.5f, 0.5f);
                SceneDb.LitRange[lk] = 10f;
                SceneDb.LitMultiplier[lk] = 1f;
                SceneDb.LitAmbientOnly[lk] = false;
                SceneDb.LitDynamic[lk] = true;
                SceneDb.LitShadow[lk] = false;
                SceneDb.LitTile[lk] = default;
                SceneDb.ObjVisible[composedObj.Index] = false;
                DbLights.Walk(world, in noArea);
                Vector3 litExcl = SceneFeed.LightingAt(world, fxObj);
                check.Expect(Near(litExcl, expectedDark, 1e-3f),
                             $"Lit-table light owned by exclude is excluded ({litExcl})");
            }
            finally
            {
                SceneDb.Lights.Free(litOwned);
                SceneDb.Lights.TakeDirty();
            }

            // 5. Post-departure fadeout ghost must not keep focus lit after a lamp goes out.
            SceneDb.ObjVisible[composedObj.Index] = false;
            SceneDb.ObjVisible[fxObj.Index] = false;
            SceneDb.ObjVisible[torchObj.Index] = true;
            Lighting.Fadeout.V = 3;
            SceneInputs.Revoke();
            DbLights.Walk(world, in noArea);
            SceneDb.ObjVisible[torchObj.Index] = false;
            DbLights.Walk(world, in noArea);
            check.Expect(FrameInputs.LightCount == 1 && FrameInputs.LiveLightCount == 0,
                         $"departed torch has 1 fade ghost and 0 live lights (total={FrameInputs.LightCount}, live={FrameInputs.LiveLightCount})");
            Vector3 ghostIgnored = SceneFeed.LightingAt(world, default);
            check.Expect(Near(ghostIgnored, expectedDark, 1e-3f),
                         $"post-departure fade ghost does not illuminate focus ({ghostIgnored})");

            Lighting.Fadeout.V = 0;
            SceneInputs.Revoke();

            // 5b. A stock lamp post (fx_placeable01: radius 10, LightColor.2da row 6 = 1.9, 1.9, 1.0), 3.87 up, with the
            // engine's default cutoff setting of 2. It is SHADED out to 10 x 2 x 1.9 = 38 units, but the engine asks
            // how lit the focus is with the radius 10: 8 units away sqrt(64 + 14.98) = 8.887 leaves 0.1113 of it, and
            // darkvision stays on; 4 units away 5.566 leaves 0.4434, and it goes out.
            lampObj = AllocObj(world, focus + new Vector3(8f, 0f, 3.87f));
            lampPart = AllocPartLight(lampObj, focus + new Vector3(8f, 0f, 3.87f), new Vector3(1.9f, 1.9f, 1f), radius: 10f, ambientOnly: false);
            var cutoff = new FrameHoist { RadiusMult = 2f };
            DbLights.Walk(world, in cutoff);
            Vector3 farLamp = SceneFeed.LightingAt(world, default);
            check.Expect(FrameInputs.LightCount == 1 && MathF.Abs(FrameInputs.AreaLightPosRange[0].W - 38f) < 1e-2f
                         && Near(farLamp, expectedDark + 0.11134f * new Vector3(1.9f, 1.9f, 1f), 1e-3f) && farLamp.Length() < BrightThreshold,
                         $"a lamp 8 units away is no light to see by, however far it shades ({farLamp}, |c|={farLamp.Length():F4})");
            SceneDb.PartWorld[lampPart.Index] = Matrix4x4.CreateTranslation(focus + new Vector3(4f, 0f, 3.87f));
            SceneDb.Parts.Mark(lampPart.Index, Dirty.Xform);
            DbLights.Walk(world, in cutoff);
            Vector3 nearLamp = SceneFeed.LightingAt(world, default);
            check.Expect(Near(nearLamp, new Vector3(1f, 1f, 0.35f + 0.4434f), 1e-3f) && nearLamp.Length() >= BrightThreshold,
                         $"and 4 units away it is ({nearLamp}, |c|={nearLamp.Length():F4})");
            SceneDb.ObjVisible[lampObj.Index] = false;

            // 6. Bright daylight with null exclude: must return bright (>= 0.8660) so darkvision stays OFF.
            SceneDb.LitColour[ambLit.Index] = new Vector3(0.35f, 0.35f, 0.35f);
            SceneDb.LitColour[difLit.Index] = new Vector3(0.50f, 0.50f, 0.45f);
            SceneDb.Lights.Mark(ambLit.Index, Dirty.Material);
            SceneDb.Lights.Mark(difLit.Index, Dirty.Material);
            DbLights.Walk(world, in noArea);
            Vector3 daylight = SceneFeed.LightingAt(world, default);
            check.Expect(Near(daylight, new Vector3(0.85f, 0.85f, 0.80f), 1e-3f) && daylight.Length() >= BrightThreshold,
                         $"daylight with null exclude reports bright ({daylight}, |c|={daylight.Length():F4})");

            // 7. GUI scene returns SceneAmbient without leaking world lights; another world scene does not
            // inherit the previous world scene's light rig before its own walk.
            Vector3 guiLit = SceneFeed.LightingAt(gui, default);
            check.Expect(Near(guiLit, Vector3.One, 1e-4f), $"non-world GUI scene uses SceneAmbient ({guiLit})");
            Vector3 staleWorld = SceneFeed.LightingAt(otherWorld, default);
            check.Expect(Near(staleWorld, Vector3.Zero, 1e-4f), $"unwalked world scene does not inherit another scene's rig ({staleWorld})");
        }
        finally
        {
            FreePartLight(fxPart);
            FreePartLight(composedPart);
            FreePartLight(torchPart);
            FreePartLight(lampPart);
            if (!ambLit.IsNull) SceneDb.Lights.Free(ambLit);
            if (!difLit.IsNull) SceneDb.Lights.Free(difLit);
            if (!torchObj.IsNull) SceneDb.Objects.Free(torchObj);
            if (!lampObj.IsNull) SceneDb.Objects.Free(lampObj);
            if (!composedObj.IsNull) SceneDb.Objects.Free(composedObj);
            if (!fxObj.IsNull) SceneDb.Objects.Free(fxObj);
            if (!sunObj.IsNull) SceneDb.Objects.Free(sunObj);
            if (!gui.IsNull) { SceneDb.SceneIsWorld[gui.Index] = false; SceneDb.Scenes.Free(gui); }
            if (!otherWorld.IsNull) { SceneDb.SceneIsWorld[otherWorld.Index] = false; SceneDb.Scenes.Free(otherWorld); }
            if (!world.IsNull) { SceneDb.SceneIsWorld[world.Index] = false; SceneDb.Scenes.Free(world); }
            SceneDb.Parts.TakeDirty(); SceneDb.Lights.TakeDirty(); SceneDb.Objects.TakeDirty(); SceneDb.Scenes.TakeDirty();
            DbInputs.Reset();
            SceneInputs.Revoke();
            Lighting.Fadeout.V = fadeWas;
            FrameInputs.BeginAreaLights();
            FrameInputs.ResetLocalLights();
            FrameInputs.HasAreaAmbient = ambWas;
            FrameInputs.HasAreaDiffuse = difWas;
            FrameInputs.AreaAmbient = ambColWas;
            FrameInputs.AreaDiffuse = difColWas;
            FrameInputs.LightScene = sceneWas;
        }

        log.Info(check.Ok ? "SceneFeed.Lighting.SelfCheck: passed" : "SceneFeed.Lighting.SelfCheck: FAILED -- see above");
        return check.Ok;
    }

    private static DbId AllocObj(DbId scene, Vector3 pos)
    {
        DbId o = SceneDb.Objects.Alloc();
        DbFeed.InitObject(o.Index);
        SceneDb.ObjScene[o.Index] = scene;
        SceneDb.ObjVisible[o.Index] = true;
        SceneDb.ObjPos[o.Index] = pos;
        return o;
    }

    private static DbId AllocDirLight(DbId obj, Vector3 colour, bool ambientOnly)
    {
        DbId id = SceneDb.Lights.Alloc();
        int k = id.Index;
        SceneDb.LitObj[k] = obj;
        SceneDb.LitPart[k] = -1;
        SceneDb.LitPos[k] = new Vector3(0f, 0f, SunReach);
        SceneDb.LitColour[k] = colour;
        SceneDb.LitRange[k] = SunReach;
        SceneDb.LitMultiplier[k] = 1f;
        SceneDb.LitAmbientOnly[k] = ambientOnly;
        SceneDb.LitDynamic[k] = true;
        SceneDb.LitShadow[k] = false;
        SceneDb.LitTile[k] = default;
        return id;
    }

    private static DbId AllocPartLight(DbId obj, Vector3 pos, Vector3 colour, float radius, bool ambientOnly)
    {
        var m = new ModelDef { Name = "cx_focuslightcheck", ContentHash = 0xF0C05 };
        var root = new NodeDef { Name = "root", Index = 0, Kind = NodeKind.Dummy };
        var light = new NodeDef
        {
            Name = "lamp",
            Index = 1,
            Parent = 0,
            Kind = NodeKind.Light,
            Light = new LightDef { Dynamic = true, Shadow = false, AmbientOnly = ambientOnly },
            Controllers = new[]
            {
                new ControllerTrack { Type = Ctl.LightColor, Columns = 3, Times = new[] { 0f }, Values = new[] { colour.X, colour.Y, colour.Z } },
                new ControllerTrack { Type = Ctl.LightRadius, Columns = 1, Times = new[] { 0f }, Values = new[] { radius } },
                new ControllerTrack { Type = Ctl.LightMultiplier, Columns = 1, Times = new[] { 0f }, Values = new[] { 1f } },
            },
        };
        m.Nodes = new[] { root, light };
        m.NodeByName["root"] = 0; m.NodeByName["lamp"] = 1;

        DbId h = SceneDb.Parts.Alloc();
        int p = h.Index;
        DbFeed.InitPart(p);
        SceneDb.PartObj[p] = obj;
        SceneDb.PartModel[p] = m;
        SceneDb.PartNode[p] = 1;
        SceneDb.PartEnabled[p] = true;
        SceneDb.PartWorld[p] = Matrix4x4.CreateTranslation(pos);
        DbInputs.PartCreated(p);
        return h;
    }

    private static void FreePartLight(DbId h)
    {
        if (h.IsNull) return;
        DbInputs.PartDestroyed(h.Index);
        SceneDb.Parts.Free(h);
    }

    private static bool Near(Vector3 a, Vector3 b, float eps)
        => MathF.Abs(a.X - b.X) <= eps && MathF.Abs(a.Y - b.Y) <= eps && MathF.Abs(a.Z - b.Z) <= eps;
}
