using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Alloy.Physics;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>The dangly dispatch's own properties, over a hand-built rig and a synthetic part -- no engine, no
/// GL. Each is a failure that reads as something else entirely in a session: a motion chosen wrongly as "the
/// new solve does nothing", a range left behind as a cloak that stops moving some minutes into a session.</summary>
public static unsafe partial class DbAnim
{
    private static void DanglyMotions(Checker check)
    {
        DanglySwitch(check);
        DanglyRestReseats(check);
        DanglyWallGather(check);
        StatesItsOwn(check);
        MeshesSayWhereTheyAre(check);
        TakesWhatItIsGiven(check);
        DanglyPoseChecks(check);
    }

    // ================= the live switch =================

    /// <summary>Oracle: the hand-stated invariant that a part holds the resources of ONE path -- a rigged part
    /// a bone range and no private vertex range, a stock one the reverse -- and neither after it is forgotten.
    /// A leak here is a cloak that stops moving some minutes into a session.</summary>
    private static void DanglySwitch(Checker check)
    {
        DbId obj = DanglySubject(out int part);
        if (obj.IsNull) { check.Expect(false, "the dangly fixture seats one part"); return; }
        string had = Dangly.Motion.V;
        bool wasSkinning = AlloyRenderer.SelfCheckSkinning(true);
        try
        {
            Dangly.Motion.Set(Dangly.MotionAuto);
            Swings(obj, 1f / 60f);
            check.Expect(SceneDb.PartBoneBase[part] >= 0, "an auto-motion rigged part takes a bone range");
            check.Expect(DynRange(part) < 0, "...and no private vertex range");

            Dangly.Motion.Set(Dangly.MotionVanilla);
            Swings(obj, 1f / 60f);
            check.Expect(SceneDb.PartBoneBase[part] == -1, "switched to stock motion, it gives the bone range back");
            check.Expect(DynRange(part) >= 0 && SceneDb.PartRecipe[part] >= 0,
                         "...and takes a private vertex range and recipe instead");

            Dangly.Motion.Set(Dangly.MotionAuto);
            Swings(obj, 1f / 60f);
            check.Expect(SceneDb.PartBoneBase[part] >= 0 && DynRange(part) < 0,
                         "switched back, the private range and recipe go and the bone range returns");
        }
        finally
        {
            Dangly.Motion.Set(had);
            AlloyRenderer.SelfCheckSkinning(wasSkinning);
        }

        DanglyForget(obj);
        check.Expect(SceneDb.PartBoneBase[part] == -1 && DynRange(part) < 0 && SeenOf(part).Cell.N == 0,
                     "forgetting the object leaves neither a bone range nor a vertex range behind");
        DropDangly(obj, part, 1);
    }

    /// <summary>Oracle: the feed's own contract, by hand -- a part whose recipe moved is marked, or no fold ever
    /// re-seats its slot. A stock part that stops being solved while it lives (the far band, the knob, a rest)
    /// gives its private recipe back, names none, and carries a <see cref="Dirty.Material"/> mark from the drop.</summary>
    private static void DanglyRestReseats(Checker check)
    {
        DbId obj = DanglySubject(out int part);
        if (obj.IsNull) { check.Expect(false, "the dangly fixture seats one part"); return; }
        string had = Dangly.Motion.V;
        bool on = Dangly.Enabled.V;
        try
        {
            Dangly.Enabled.Set(true);
            Dangly.Motion.Set(Dangly.MotionVanilla);
            Swings(obj, 1f / 60f);
            int dyn = SceneDb.PartRecipe[part];
            check.Expect(DynRange(part) >= 0 && dyn >= 0 && DrawRecipe.IsDynamic(dyn), "a stock part draws a private recipe");
            // the fixture's part index carries earlier checks' marks: close the set, so the mark read below is the drop's
            SceneDb.Parts.TakeDirty();
            Dangly.Enabled.Set(false);
            Swings(obj, 1f / 60f);
            check.Expect(DynRange(part) < 0 && SceneDb.PartRecipe[part] < 0,
                         "a stock part that stops being solved gives the private range back and names no recipe");
            check.Expect((SceneDb.Parts.DirtyAt(part) & Dirty.Material) != 0,
                         "...and is marked for the fold, which re-seats its slot off the retired recipe");
        }
        finally
        {
            Dangly.Motion.Set(had);
            Dangly.Enabled.Set(on);
        }
        DropDangly(obj, part, 1);
    }

    /// <summary>A one-node model whose only node is a four-vertex dangly card with a hand-built rig: two
    /// bones, the moving half bound to bone 1. Small enough that every number in it is read in one look.</summary>
    private static ModelDef DanglyCard()
    {
        var mesh = new MeshDef
        {
            Positions = new[] { new Vector3(-1f, 0f, 0f), new Vector3(1f, 0f, 0f),
                                new Vector3(-1f, 0f, 2f), new Vector3(1f, 0f, 2f) },
            Normals = new[] { -Vector3.UnitY, -Vector3.UnitY, -Vector3.UnitY, -Vector3.UnitY },
            Indices = new uint[] { 0, 1, 2, 2, 1, 3 },
        };
        mesh.Uv[0] = new[] { Vector2.Zero, Vector2.UnitX, Vector2.UnitY, Vector2.One };
        var dangly = new DanglyDef
        {
            Constraints = new[] { 255f, 255f, 60f, 60f },
            Displacement = 0.25f, Tightness = 2f, Period = 0.5f,
        };
        var rig = new DanglyRig
        {
            Class = DanglyClass.Sway,
            Mobility = new[] { 0f, 0f, 1f - 60f / 255f, 1f - 60f / 255f },
            Omega = 8f, Zeta = 0.1f,
            JointRest = new[] { Vector3.Zero, new Vector3(0f, 0f, 2f) },
            JointParent = new[] { -1, 0 },
            JointCap = new[] { 0f, 0.25f },
            DragDiag = new[] { Vector3.One, Vector3.One },
            DragOff = new[] { Vector3.Zero, Vector3.Zero },
            BoneJoint = new[] { -1, 1 },
            Shear = true,
            Skin = new SkinDef
            {
                Weights = new[] { new Vector4(1f, 0f, 0f, 0f), new Vector4(1f, 0f, 0f, 0f),
                                  new Vector4(0f, 1f, 0f, 0f), new Vector4(0f, 1f, 0f, 0f) },
                Bones = new uint[] { 0, 0, 1, 1 },
                BoneIndices = new ushort[] { 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0 },
            },
        };
        var m = new ModelDef { Name = "cx_selfcheck_dangly", AnimScale = 1f, BMin = new Vector3(-1f), BMax = new Vector3(2f) };
        m.Nodes = new[]
        {
            new NodeDef { Name = "card", Index = 0, Parent = -1, Children = Array.Empty<int>(),
                          Kind = NodeKind.Dangly, Mesh = mesh, Dangly = dangly, Rig = rig },
        };
        m.NodeByName[m.Nodes[0].Name] = 0;
        return m;
    }

    /// <summary>One object holding one dangly part, with its shared SKINNED arena range already taken, which
    /// is what <see cref="PartTree.Write"/> does for a rigged node on the live path.</summary>
    private static DbId DanglySubject(out int part) => SeatDangly(DanglyCard(), ObjFlag.None, out part);

    /// <summary>Seat <paramref name="m"/> as one object, one part per node from <paramref name="first"/> on, each
    /// at its rest pose; a node with a mesh takes its shared arena range, skinned by its rig when it has one.</summary>
    private static DbId SeatDangly(ModelDef m, ObjFlag flags, out int first)
    {
        int count = m.Nodes.Length;
        DbId obj = SceneDb.Objects.Alloc();
        if (!SceneDb.Parts.AllocRange(count, out first)) { SceneDb.Objects.Free(obj); first = -1; return default; }
        int o = obj.Index;
        SceneDb.ObjModel[o] = m;
        SceneDb.ObjPos[o] = Vector3.Zero;
        SceneDb.ObjRot[o] = Quaternion.Identity;
        SceneDb.ObjScale[o] = 1f;
        SceneDb.ObjVisible[o] = true;
        SceneDb.ObjFlags[o] = flags;
        SceneDb.ObjPartFirst[o] = first;
        SceneDb.ObjPartCount[o] = count;
        for (int k = 0; k < count; k++)
        {
            int p = first + k;
            NodeDef n = m.Nodes[k];
            SceneDb.PartObj[p] = obj;
            SceneDb.PartModel[p] = m;
            SceneDb.PartMeshDef[p] = n.Mesh;
            SceneDb.PartNode[p] = k;
            SceneDb.PartParent[p] = n.Parent < 0 ? -1 : first + n.Parent;
            SceneDb.PartPos[p] = n.Position;
            SceneDb.PartRot[p] = n.Orientation;
            SceneDb.PartScale[p] = 1f;
            SceneDb.PartEnabled[p] = true;
            SceneDb.PartMerged[p] = false;
            SceneDb.PartAlpha[p] = 1f;
            SceneDb.PartBoneBase[p] = -1;
            SceneDb.PartKindOf[p] = PartTree.Kind(n.Kind);
            SceneDb.PartWorld[p] = Matrix4x4.Identity;
            SceneDb.PartMesh[p] = n.Mesh != null ? MeshArena.Acquire(n.Mesh, n.Rig?.Skin) : -1;
        }
        return obj;
    }

    /// <summary>Free what <see cref="SeatDangly"/> seated: the object, its <paramref name="count"/> parts from
    /// <paramref name="first"/> on, their arena ranges and recipes, and any dangly state left on them.</summary>
    private static void DropDangly(DbId obj, int first, int count)
    {
        for (int p = first; p < first + count; p++)
        {
            int range = SceneDb.PartMesh[p];
            if (range >= 0) MeshArena.Release(range);
            SceneDb.PartMesh[p] = -1;
            SceneDb.PartModel[p] = null;
            SceneDb.PartMeshDef[p] = null;
            DrawRecipe.Assign(p, -1);
            DanglyPartRecycled(p);
        }
        SceneDb.ObjFlags[obj.Index] = ObjFlag.None;
        SceneDb.Parts.FreeRange(first);
        SceneDb.Objects.Free(obj);
    }
}
