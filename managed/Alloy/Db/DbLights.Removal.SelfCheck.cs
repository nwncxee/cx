using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

internal static partial class DbLights
{
    /// <summary>Reset cached rig signature state after a synthetic check.</summary>
    internal static void ResetForSelfCheck() => LightRig.ForgetForCheck(all: false);

    /// <summary>End-to-end light removal checks over a synthetic database (oracle: hand-expected light counts,
    /// radii across consecutive walks, reuse counts, and attachment chains).</summary>
    private static void RemovalChecks(Checker check)
    {
        int fadeWas = Lighting.Fadeout.V;
        DbId scene = SceneDb.Scenes.Alloc();
        DbId other = SceneDb.Scenes.Alloc();
        ModelDef dynModel = LightModel();
        ModelDef staticModel = StaticLightModel();
        var noArea = new FrameHoist { RadiusMult = 1f };

        DbId obj = default, pObj = default, objOther = default, pOther = default;
        DbId creature = default, weapon = default, glow = default, pGlow = default;
        DbId directFx = default, pDirect = default;
        DbId charParent = default, charFx = default, pCharFx = default;
        DbId placeable = default, plcLight = default, pPlc = default;
        DbId lamp = default, pLamp = default;

        try
        {
            // A. Immediate removal on scene detach (AttachToScene(0) path, no destroy or LightRev bump).
            Lighting.Fadeout.V = 0;
            SceneInputs.Revoke();
            DbInputs.Reset();
            ResetForSelfCheck();

            (obj, pObj) = SpawnLightObj(scene, dynModel, ObjFlag.None, Vector3.UnitX);
            Walk(scene, in noArea);
            check.Expect(FrameInputs.LightCount == 1 && FrameInputs.LocalLightCount == 1,
                         $"attached light enters rig and local casters ({FrameInputs.LightCount}, {FrameInputs.LocalLightCount})");

            long reusedBefore = LightRig.Now.Reused;
            Walk(scene, in noArea);
            check.Expect(LightRig.Now.Reused == reusedBefore + 1, "steady scene reuses cached rig on frame 2");

            SceneDb.ObjScene[obj.Index] = default;
            Walk(scene, in noArea);
            check.Expect(FrameInputs.LightCount == 0 && FrameInputs.LocalLightCount == 0,
                         $"scene detach removes light and caster on the very next walk (lights {FrameInputs.LightCount}, casters {FrameInputs.LocalLightCount})");

            // B. Departed light fades out in exact Fadeout frames without resync stalls (detach & destroy).
            Lighting.Fadeout.V = 4;
            SceneInputs.Revoke();
            SceneDb.ObjScene[obj.Index] = scene;
            Walk(scene, in noArea);
            float r0 = FrameInputs.LightCount > 0 ? FrameInputs.AreaLightPosRange[0].W : 0f;
            check.Expect(FrameInputs.LightCount == 1 && r0 > 0f, $"re-attached light has positive radius ({r0})");

            SceneDb.ObjScene[obj.Index] = default;
            Walk(scene, in noArea);
            float r1 = FrameInputs.LightCount > 0 ? FrameInputs.AreaLightPosRange[0].W : 0f;
            check.Expect(FrameInputs.LightCount == 1 && SceneInputs.HasFadingLights && r1 > 0f && r1 < r0,
                         $"detached light enters fade on frame 0 ({r1} < {r0})");

            Walk(scene, in noArea);
            float r2 = FrameInputs.LightCount > 0 ? FrameInputs.AreaLightPosRange[0].W : 0f;
            check.Expect(FrameInputs.LightCount == 1 && r2 > 0f && r2 < r1,
                         $"detached ghost continues shrinking on consecutive frame ({r2} < {r1})");

            Walk(scene, in noArea);
            Walk(scene, in noArea);
            check.Expect(FrameInputs.LightCount == 1, $"ghost still shrinking on frame 3 of 4 ({FrameInputs.LightCount})");
            Walk(scene, in noArea);
            check.Expect(FrameInputs.LightCount == 0 && !SceneInputs.HasFadingLights,
                         $"detached fadeout=4 light retires on exact frame 4 (lights {FrameInputs.LightCount})");

            Lighting.Fadeout.V = 3;
            SceneInputs.Revoke();
            SceneDb.ObjScene[obj.Index] = scene;
            Walk(scene, in noArea);
            DbInputs.PartDestroyed(pObj.Index);
            for (int f = 0; f < 3; f++) Walk(scene, in noArea);
            check.Expect(FrameInputs.LightCount == 1, $"destroyed light still fading on frame 2 ({FrameInputs.LightCount})");
            Walk(scene, in noArea);
            check.Expect(FrameInputs.LightCount == 0 && !SceneInputs.HasFadingLights,
                         $"destroyed fadeout=3 light retires on exact frame 3 (lights {FrameInputs.LightCount})");

            // C. Off-scene light isolation: another scene's light never invalidates this scene's rig.
            Lighting.Fadeout.V = 0;
            SceneInputs.Revoke();
            DbInputs.Reset();
            ResetForSelfCheck();
            SceneDb.Parts.Free(pObj); pObj = default;
            SceneDb.Objects.Free(obj); obj = default;

            (obj, pObj) = SpawnLightObj(scene, dynModel, ObjFlag.None, Vector3.UnitX);
            (objOther, pOther) = SpawnLightObj(other, dynModel, ObjFlag.None, new Vector3(10f, 0f, 0f));
            Walk(scene, in noArea);
            reusedBefore = LightRig.Now.Reused;
            Walk(scene, in noArea);
            check.Expect(LightRig.Now.Reused == reusedBefore + 1, "scene with an off-scene neighbour still reuses rig");

            SceneDb.PartWorld[pOther.Index] = Matrix4x4.CreateTranslation(25f, 0f, 0f);
            reusedBefore = LightRig.Now.Reused;
            Walk(scene, in noArea);
            check.Expect(LightRig.Now.Reused == reusedBefore + 1 && FrameInputs.LightCount == 1,
                         "moving an off-scene light does not rebuild or enter this scene's rig");

            SceneDb.ObjScene[objOther.Index] = scene;
            Walk(scene, in noArea);
            check.Expect(FrameInputs.LightCount == 2,
                         $"moving that light into the scene admits it immediately ({FrameInputs.LightCount})");

            // D. Creature-attached lights (direct, via weapon/item, or via SeamFlag.Character) are never static.
            DbInputs.Reset();
            creature = SpawnEmpty(scene, ObjFlag.Creature);
            weapon = SpawnEmpty(scene, ObjFlag.None);
            SceneDb.SetAttachTo(weapon.Index, creature);
            (glow, pGlow) = SpawnLightObj(scene, staticModel, ObjFlag.None, Vector3.Zero);
            SceneDb.SetAttachTo(glow.Index, weapon);

            (directFx, pDirect) = SpawnLightObj(scene, staticModel, ObjFlag.None, Vector3.Zero);
            SceneDb.SetAttachTo(directFx.Index, creature);

            charParent = SpawnEmpty(scene, ObjFlag.None);
            SceneDb.ObjSeamFlags[charParent.Index] = (uint)SeamFlag.Character;
            (charFx, pCharFx) = SpawnLightObj(scene, staticModel, ObjFlag.None, Vector3.Zero);
            SceneDb.SetAttachTo(charFx.Index, charParent);

            placeable = SpawnEmpty(scene, ObjFlag.None);
            (plcLight, pPlc) = SpawnLightObj(scene, staticModel, ObjFlag.None, Vector3.Zero);
            SceneDb.SetAttachTo(plcLight.Index, placeable);

            check.Expect(TryLightForPart(pGlow.Index, out DbLight lGlow) && !lGlow.Static,
                         "a weapon-glow light attached two hops under a creature is dynamic, not static");
            check.Expect(TryLightForPart(pDirect.Index, out DbLight lDirect) && !lDirect.Static,
                         "a hardcoded light attached to a creature is dynamic, not static");
            check.Expect(TryLightForPart(pCharFx.Index, out DbLight lChar) && !lChar.Static,
                         "a light attached to a SeamFlag.Character object is dynamic, not static");
            check.Expect(TryLightForPart(pPlc.Index, out DbLight lPlc) && lPlc.Static,
                         "a settled light attached to a placeable remains static");
            check.Expect(DbInputs.Carried(lGlow.Obj, lGlow.Part) && DbInputs.Carried(lDirect.Obj, lDirect.Part) && DbInputs.Carried(lChar.Obj, lChar.Part) && !DbInputs.Carried(lPlc.Obj, lPlc.Part),
                         "a creature's lights are carried, a placeable's is not");
            Walk(scene, in noArea);
            for (int pass = 0; pass < 2; pass++)
            {   // the second walk takes the rig it kept
                int held = 0, free = 0;
                for (int i = 0; i < FrameInputs.LocalLightCount; i++)
                    if (FrameInputs.LocalLightId[i] == lPlc.Id) free += FrameInputs.LocalLightCarried[i] ? 0 : 1;
                    else if (FrameInputs.LocalLightId[i] == lGlow.Id || FrameInputs.LocalLightId[i] == lDirect.Id || FrameInputs.LocalLightId[i] == lChar.Id)
                        held += FrameInputs.LocalLightCarried[i] ? 1 : 0;
                check.Expect(held == 3 && free == 1, $"walk {pass}: the shadow pass is told which lights are carried ({held} of 3, {free} of 1 standing)");
                Walk(scene, in noArea);
            }

            // E. The lamps the client makes by itself are of the effect class, as a spell is, and are baked all the same.
            foreach ((string name, float end, bool onCreature, bool still, string what) in ((string, float, bool, bool, string)[])[
                         ("fx_flame01", 14f, false, true, "a tile's source light stands still"),
                         ("fx_placeable01", 14f, false, true, "a placeable's LightColor lamp stands still"),
                         ("fx_flame01", 11f, false, false, "...and one whose reach changes is lit live"),
                         ("fx_flame01", 14f, true, false, "...and so is one a creature carries"),
                         ("cx_spell_light", 14f, false, false, "a spell's light of the same making is lit live")])
            {
                ModelDef m = LampModel(name, end);
                (lamp, pLamp) = SpawnLightObj(scene, m, ObjFlag.None, Vector3.Zero);
                SceneDb.ObjModel[lamp.Index] = m;
                if (onCreature) SceneDb.SetAttachTo(lamp.Index, creature);
                bool carried = onCreature || name == "cx_spell_light";
                check.Expect(TryLightForPart(pLamp.Index, out DbLight l) && l.Static == still && DbInputs.Carried(l.Obj, l.Part) == carried,
                             $"{what} (static {l.Static}, carried {DbInputs.Carried(l.Obj, l.Part)})");
                ClearAttach(lamp);
                SceneDb.ObjModel[lamp.Index] = null;
                FreeParts(pLamp);
                FreeObjects(lamp);
                (lamp, pLamp) = (default, default);
            }
        }
        finally
        {
            ClearAttach(glow, directFx, weapon, charFx, plcLight, lamp);
            if (!charParent.IsNull) SceneDb.ObjSeamFlags[charParent.Index] = 0;
            FreeParts(pObj, pOther, pGlow, pDirect, pCharFx, pPlc, pLamp);
            FreeObjects(obj, objOther, creature, weapon, glow, directFx, charParent, charFx, placeable, plcLight, lamp);
            SceneDb.Scenes.Free(scene);
            SceneDb.Scenes.Free(other);
            SceneDb.Parts.TakeDirty();
            SceneDb.Objects.TakeDirty();
            SceneDb.Scenes.TakeDirty();
            DbInputs.Reset();
            SceneInputs.Revoke();
            ResetForSelfCheck();
            Lighting.Fadeout.V = fadeWas;
            FrameInputs.BeginAreaLights();
            FrameInputs.ResetLocalLights();
        }
    }

    private static DbId SpawnEmpty(DbId scene, ObjFlag flags)
    {
        DbId o = SceneDb.Objects.Alloc();
        DbFeed.InitObject(o.Index);
        SceneDb.SetAttachTo(o.Index, default);
        SceneDb.ObjScene[o.Index] = scene;
        SceneDb.ObjFlags[o.Index] = flags;
        SceneDb.ObjSeamFlags[o.Index] = 0;
        SceneDb.ObjVisible[o.Index] = true;
        return o;
    }

    private static (DbId Obj, DbId Part) SpawnLightObj(DbId scene, ModelDef model, ObjFlag flags, Vector3 pos)
    {
        DbId o = SpawnEmpty(scene, flags);
        DbId part = SceneDb.Parts.Alloc();
        int p = part.Index;
        DbFeed.InitPart(p);
        SceneDb.PartObj[p] = o;
        SceneDb.PartModel[p] = model;
        SceneDb.PartNode[p] = 1;
        SceneDb.PartEnabled[p] = true;
        SceneDb.PartWorld[p] = Matrix4x4.CreateTranslation(pos);
        DbInputs.PartCreated(p);
        return (o, part);
    }

    private static bool TryLightForPart(int part, out DbLight light)
    {
        int n = DbInputs.LightCount;
        for (int k = 0; k < n; k++)
            if (DbInputs.Light(k, out light) && light.Part == part) return true;
        light = default;
        return false;
    }

    private static void ClearAttach(params DbId[] objs)
    {
        foreach (DbId o in objs) if (!o.IsNull) SceneDb.SetAttachTo(o.Index, default);
    }

    private static void FreeParts(params DbId[] parts)
    {
        foreach (DbId p in parts)
        {
            if (p.IsNull) continue;
            DbInputs.PartDestroyed(p.Index);
            SceneDb.Parts.Free(p);
        }
    }

    private static void FreeObjects(params DbId[] objs)
    {
        foreach (DbId o in objs) if (!o.IsNull) SceneDb.Objects.Free(o);
    }

    /// <summary>A lamp of the effect class as the client's two are: colour, reach and strength written at the start and at the
    /// end of the animation it stands in.</summary>
    private static ModelDef LampModel(string name, float endRadius)
    {
        ModelDef m = StaticLightModel();
        (m.Name, m.Classification, m.Nodes[0].Children) = (name, HitTest.ClassEffect, [1]);
        m.Anims = [new AnimDef
        {
            Name = "default", Length = 3.3f,
            Nodes = [new AnimNode { Name = "root", Parent = -1 }, new AnimNode
            {
                Name = "lamp", Parent = 0,
                Controllers = [new ControllerTrack { Type = Ctl.LightColor, Columns = 3, Times = [0f, 3.3f], Values = [0.7f, 0.35f, 0.1f, 0.7f, 0.35f, 0.1f] },
                               new ControllerTrack { Type = Ctl.LightRadius, Columns = 1, Times = [0f, 3.3f], Values = [14f, endRadius] },
                               new ControllerTrack { Type = Ctl.LightMultiplier, Columns = 1, Times = [0f, 3.3f], Values = [1f, 1f] }],
            }],
        }];
        return m;
    }

    private static ModelDef StaticLightModel()
    {
        var m = new ModelDef { Name = "cx_static_lightcheck", ContentHash = 0x22E22E };
        var root = new NodeDef { Name = "root", Index = 0, Kind = NodeKind.Dummy };
        var light = new NodeDef
        {
            Name = "lamp", Index = 1, Parent = 0, Kind = NodeKind.Light,
            Light = new LightDef { Dynamic = false, Shadow = true },
            Controllers = new[]
            {
                new ControllerTrack { Type = Ctl.LightColor, Columns = 3, Times = new[] { 0f }, Values = new[] { 1f, 1f, 1f } },
                new ControllerTrack { Type = Ctl.LightRadius, Columns = 1, Times = new[] { 0f }, Values = new[] { 8f } },
                new ControllerTrack { Type = Ctl.LightMultiplier, Columns = 1, Times = new[] { 0f }, Values = new[] { 1f } },
            },
        };
        m.Nodes = new[] { root, light };
        m.NodeByName["root"] = 0; m.NodeByName["lamp"] = 1;
        return m;
    }
}
