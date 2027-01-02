using System;
using System.Linq;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Alloy.Physics;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>The collision gather over hand-placed scene records: which objects a hanging part rests against,
/// and when it gathers them.</summary>
public static unsafe partial class DbAnim
{
    /// <summary>A banner as it hangs in a scene, and its walls.</summary>
    private readonly struct Hanging(DbId obj)
    {
        internal readonly DbId Obj = obj;
        internal int Part => SceneDb.ObjPartFirst[Obj.Index];

        /// <summary>It hangs <paramref name="seconds"/> longer. How many faces it keeps clear of, below 0 for none gathered.</summary>
        internal int Hangs(double seconds)
        {
            _clothView->HeldAt += (long)(seconds * TimeSpan.TicksPerSecond);
            Swings(Obj, 1f / 60f);
            ClothSeen s = SeenOf(Part);
            return s.Wall != 0 && s.WallReady != 0 ? s.Plane.N : -1;
        }
    }

    /// <summary>Does <paramref name="body"/> with the wall clock held, cloth on and keeping clear of walls, and what there was put back after.</summary>
    private static void WithWalls(Action body)
    {
        ClothView was = *_clothView;
        bool skinning = AlloyRenderer.SelfCheckSkinning(true), on = Dangly.Enabled.V, collide = Dangly.Collide.V;
        string motion = Dangly.Motion.V;
        try
        {
            Dangly.Enabled.Set(true); Dangly.Collide.Set(true); Dangly.Motion.Set(Dangly.MotionAuto);
            (_clothView->HeldAt, _clothView->HeldEach, _clothView->WindowAt, _clothView->WindowSpent) = (TimeSpan.TicksPerDay, 0, 0, 0);
            body();
        }
        finally
        {
            (_clothView->HeldAt, _clothView->HeldEach, _clothView->WindowAt, _clothView->WindowSpent) = (was.HeldAt, was.HeldEach, was.WindowAt, was.WindowSpent);
            Dangly.Enabled.Set(on); Dangly.Collide.Set(collide); Dangly.Motion.Set(motion);
            AlloyRenderer.SelfCheckSkinning(skinning);
        }
    }

    /// <summary>A banner that hangs in <paramref name="scene"/> at <paramref name="pose"/>, drawn by its bones.</summary>
    private static Hanging Hang(DbId scene, ModelDef banner, in Matrix4x4 pose)
    {
        banner.Nodes[0].Rig ??= DanglySelfCheck.Rig(banner);
        MeshDef mesh = banner.Nodes[0].Mesh!;
        mesh.Indices = mesh.Faces.Span.ToArray().SelectMany(static f => (uint[])[(uint)f.V0, (uint)f.V1, (uint)f.V2]).ToArray();   // (without any, the arena has no room for it)
        mesh.Normals = Enumerable.Repeat(Vector3.UnitY, mesh.Positions.Length).ToArray();
        DbId obj = WallObject(scene, banner, mesh, pose);
        if (obj.IsNull) return new Hanging(default);
        int p = SceneDb.ObjPartFirst[obj.Index];
        SceneDb.PartKindOf[p] = PartKind.Dangly;
        SceneDb.PartBoneBase[p] = -1;
        SceneDb.PartMesh[p] = MeshArena.Acquire(mesh, banner.Nodes[0].Rig?.Skin);
        return new Hanging(obj);
    }

    private static void TakeDown(Hanging h)
    {
        if (!SceneDb.Objects.Valid(h.Obj)) return;
        int p = h.Part;
        DanglyForget(h.Obj);
        if (SceneDb.PartMesh[p] >= 0) MeshArena.Release(SceneDb.PartMesh[p]);
        SceneDb.PartMesh[p] = -1;
        FreeWallObject(h.Obj);
    }

    /// <summary>Oracle: hand-placed records. A banner hangs 3 cm in front of a wall part turned and moved off the
    /// origin, so a slip in the part-space box loses it: the wall's two faces are gathered, and the same quad held
    /// by a creature, a door, an object riding the wall and a wall 20 m off is not. Nothing is kept until the pose
    /// has been held, the faces once it has, and nothing the frame it moves.</summary>
    private static void DanglyWallGather(Checker check)
    {
        ModelDef banner = DanglySelfCheck.Banner();
        DbId scene = SceneDb.Scenes.Alloc();
        SceneDb.SceneIsWorld[scene.Index] = true;
        DbScene.Members(scene).Clear();
        var at = new Vector3(40f, 40f, 3f);
        Matrix4x4 here = Matrix4x4.CreateTranslation(at);
        Matrix4x4 face = Matrix4x4.CreateRotationX(-MathF.PI / 2f) * Matrix4x4.CreateTranslation(at - new Vector3(0f, 0.03f, 0f));
        ModelDef plain = WallModel("cx_selfcheck_wall", 0), door = WallModel("cx_selfcheck_door", HitTest.ClassDoor);
        MeshDef wall = plain.Nodes[0].Mesh!;
        var made = new DbId[5];
        made[0] = WallObject(scene, plain, wall, face);
        made[1] = WallObject(scene, plain, wall, face);
        made[2] = WallObject(scene, door, wall, face);
        made[3] = WallObject(scene, plain, wall, face);
        made[4] = WallObject(scene, plain, wall, face * Matrix4x4.CreateTranslation(20f, 0f, 0f));
        Hanging cloth = Hang(scene, banner, here);
        bool seated = banner.Nodes[0].Rig != null && SceneDb.Objects.Valid(cloth.Obj);
        foreach (DbId id in made) seated &= SceneDb.Objects.Valid(id);
        try
        {
            check.Expect(seated, "the gather fixture seats its six records, and the banner rigs");
            if (!seated) return;
            SceneDb.ObjFlags[made[1].Index] |= ObjFlag.Creature;
            SceneDb.SetAttachTo(made[3].Index, made[0]);
            WithWalls(() =>
            {
                check.Expect(cloth.Hangs(0) < 0, "a part seen for the first time keeps no faces until it has held its pose");
                int faces = cloth.Hangs(1);
                check.Expect(faces == 2, "once it has, a banner gathers the two faces of the wall it hangs on, and none "
                                       + $"from a creature, a door, a rider or a far wall ({faces})");
                int part = cloth.Part;
                SceneDb.PartWorld[part] = here * Matrix4x4.CreateTranslation(0f, 0f, 0.1f);
                check.Expect(cloth.Hangs(0) < 0, "the frame it moves, it keeps none");
                SceneDb.PartWorld[part] = here;
                // Also verify the DbGrid AABB spatial fast path yields the exact same faces and excludes far cells.
                DbGrid.Reset();
                try
                {
                    foreach (DbId id in (DbId[])[.. made, cloth.Obj])
                    {
                        Vector4 s = SceneDb.ObjSphere[id.Index];
                        DbGrid.File(id.Index, s.X, s.Y, s.Z, s.W, stat: true);
                    }
                    cloth.Hangs(0);
                    faces = cloth.Hangs(1);
                    check.Expect(faces == 2, $"DbGrid spatial gather found {faces} wall face(s), expected 2");
                }
                finally { DbGrid.Reset(); }
                Dangly.Collide.Set(false);
                check.Expect(cloth.Hangs(0) < 0 && SeenOf(part).Wall == 0, "with collision off it keeps none and holds no state");
            });
        }
        finally
        {
            TakeDown(cloth);
            foreach (DbId id in made) FreeWallObject(id);
            DbScene.Members(scene).Clear();
            SceneDb.Scenes.Free(scene);
            MeshBvh.Evict(plain);
            MeshBvh.Evict(door);
        }
    }

    /// <summary>A one-node model holding a 6 x 4 m quad in its node's xy plane, front face toward +z.</summary>
    private static ModelDef WallModel(string name, byte classification)
    {
        var mesh = new MeshDef
        {
            Positions = new[] { new Vector3(-3f, -1f, 0f), new Vector3(3f, -1f, 0f),
                                new Vector3(3f, 3f, 0f), new Vector3(-3f, 3f, 0f) },
            Faces = new[] { new FaceDef { V0 = 0, V1 = 1, V2 = 2 }, new FaceDef { V0 = 0, V1 = 2, V2 = 3 } },
        };
        var m = new ModelDef { Name = name, Classification = classification };
        m.Nodes = new[] { new NodeDef { Name = "wall", Index = 0, Parent = -1, Kind = NodeKind.TriMesh, Mesh = mesh } };
        return m;
    }

    /// <summary>One visible model record in <paramref name="scene"/> with one mesh part at <paramref name="pose"/>.</summary>
    private static DbId WallObject(DbId scene, ModelDef model, MeshDef mesh, in Matrix4x4 pose)
    {
        DbId obj = SceneDb.Objects.Alloc();
        if (!SceneDb.Parts.AllocRange(1, out int p)) { SceneDb.Objects.Free(obj); return default; }
        int o = obj.Index;
        SceneDb.ObjKindOf[o] = ObjKind.Model;
        SceneDb.ObjModel[o] = model;
        SceneDb.ObjScene[o] = scene;
        SceneDb.ObjVisible[o] = true;
        SceneDb.ObjFlags[o] = ObjFlag.None;
        SceneDb.ObjSphere[o] = new Vector4(pose.Translation, 5f);
        SceneDb.ObjPartFirst[o] = p;
        SceneDb.ObjPartCount[o] = 1;
        DbScene.Members(scene).Add(obj);
        SceneDb.PartObj[p] = obj;
        SceneDb.PartModel[p] = model;
        SceneDb.PartNode[p] = 0;
        SceneDb.PartMeshDef[p] = mesh;
        SceneDb.PartKindOf[p] = PartKind.Mesh;
        SceneDb.PartEnabled[p] = true;
        SceneDb.PartMerged[p] = false;
        SceneDb.PartWorld[p] = pose;
        return obj;
    }

    private static void FreeWallObject(DbId obj)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        int o = obj.Index, p = SceneDb.ObjPartFirst[o];
        if (!SceneDb.ObjAttachTo[o].IsNull) SceneDb.SetAttachTo(o, default);
        SceneDb.ObjFlags[o] = ObjFlag.None;
        SceneDb.ObjModel[o] = null;
        SceneDb.ObjPartCount[o] = 0;
        SceneDb.PartObj[p] = default;
        SceneDb.PartModel[p] = null;
        SceneDb.PartMeshDef[p] = null;
        SceneDb.PartKindOf[p] = PartKind.Dummy;
        SceneDb.Parts.FreeRange(p);
        SceneDb.Objects.Free(obj);
    }
}
