using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>A boat-shaped placeable in open water makes its interior solid for the simulation and lands in the hull
    /// map; the same boat as a tile, or out of the water, does not. Its floor is a flat mesh of its own, as in the game's
    /// rowboats, which the obstacle capture leaves out as a wash.</summary>
    private static void CheckFluidHulls(Checker check)
    {
        const int parts = 2;
        DbId scene = default, obj = default;
        int p = -1;
        Mdl.ModelDef? model = null;
        DbList? prevList = null;
        try
        {
            scene = SceneDb.Scenes.Alloc();
            SceneDb.SceneIsWorld[scene.Index] = true;
            Vector3 lo = new(-1f, -2f, -0.3f), hi = new(1f, 2f, 0.5f);
            Vector3[] pos =
            [
                new(lo.X, lo.Y, lo.Z), new(hi.X, lo.Y, lo.Z), new(hi.X, hi.Y, lo.Z), new(lo.X, hi.Y, lo.Z),
                new(lo.X, lo.Y, hi.Z), new(hi.X, lo.Y, hi.Z), new(hi.X, hi.Y, hi.Z), new(lo.X, hi.Y, hi.Z),
            ];
            Vector3[] nrm = new Vector3[pos.Length];
            Array.Fill(nrm, Vector3.UnitZ);
            model = new Mdl.ModelDef
            {
                Name = "cx_fluid_hull_check",
                ContentHash = 0xB0A7_B0A7uL,
                Nodes =
                [
                    new Mdl.NodeDef { Name = "root", Index = 0, Kind = Mdl.NodeKind.Dummy },
                    new Mdl.NodeDef
                    {
                        Name = "boat", Index = 1, Parent = 0, Kind = Mdl.NodeKind.TriMesh,
                        Mesh = new Mdl.MeshDef
                        {
                            Positions = pos, Normals = nrm, BMin = lo, BMax = hi, Textures = ["", "", "", ""],
                            Indices =
                            [
                                0u, 1u, 5u, 0u, 5u, 4u, 1u, 2u, 6u, 1u, 6u, 5u,
                                2u, 3u, 7u, 2u, 7u, 6u, 3u, 0u, 4u, 3u, 4u, 7u,
                            ],
                        },
                    },
                    new Mdl.NodeDef
                    {
                        Name = "floor", Index = 2, Parent = 0, Kind = Mdl.NodeKind.TriMesh,
                        Mesh = new Mdl.MeshDef
                        {
                            Positions = pos[..4], Normals = nrm[..4], BMin = lo, BMax = hi with { Z = lo.Z },
                            Textures = ["", "", "", ""], Indices = [0u, 1u, 2u, 0u, 2u, 3u],
                        },
                    },
                ],
            };
            Span<int> recipes = [DrawRecipe.Intern(model, 1, plan: false), DrawRecipe.Intern(model, 2, plan: false)];
            bool resident = recipes[0] >= 0 && recipes[1] >= 0 && DrawRecipe.Range(recipes[0]) > 0 && DrawRecipe.Range(recipes[1]) > 0;
            check.Expect(resident, "hull fixture interned resident MeshArena ranges");
            if (!resident) return;
            check.Expect((DrawRecipe.Flags(recipes[1]) & RecipeFlag.Wash) != 0, "the fixture's floor is a flat sheet, which no capture draws");

            obj = SceneDb.Objects.Alloc();
            if (!SceneDb.Parts.AllocRange(parts, out p)) { p = -1; check.Expect(false, "the hull fixture got its parts"); return; }
            int o = obj.Index;
            DbFeed.InitObject(o);
            Matrix4x4 world = Matrix4x4.CreateTranslation(32f, 32f, 0f);
            SceneDb.ObjKindOf[o] = ObjKind.Model;
            SceneDb.ObjModel[o] = model;
            SceneDb.ObjScene[o] = scene;
            SceneDb.ObjFlags[o] = ObjFlag.Static | ObjFlag.Placeable;
            SceneDb.ObjWorld[o] = world;
            SceneDb.ObjVisible[o] = true;
            SceneDb.ObjPartFirst[o] = p;
            SceneDb.ObjPartCount[o] = parts;
            for (int k = 0; k < parts; k++)
            {
                DbFeed.InitPart(p + k);
                SceneDb.PartObj[p + k] = obj;
                SceneDb.PartModel[p + k] = model;
                SceneDb.PartNode[p + k] = 1 + k;
                SceneDb.PartWorld[p + k] = world;
                SceneDb.PartEnabled[p + k] = true;
                SceneDb.PartAlpha[p + k] = 1f;
                SceneDb.PartKindOf[p + k] = PartKind.Mesh;
                SceneDb.PartMesh[p + k] = DrawRecipe.Range(recipes[k]);
                DrawRecipe.Assign(p + k, recipes[k]);
            }
            prevList = SceneDb.SceneObjects[scene.Index];
            var list = new DbList();
            list.Add(obj);
            SceneDb.SceneObjects[scene.Index] = list;

            const int obs = 256;
            var st = new VkFluidWaterState
            {
                WaterBoxScratch = [new FluidWaterBox { MinX = 0f, MaxX = 64f, MinY = 0f, MaxY = 64f, WaterZ = 0f }],
                WallSliceBytes = new byte[obs * obs],
            };
            st.Area.Current.WaterBoxCount = 1;
            int mid = obs / 2 * obs + obs / 2, midMap = (FluidHullRes / 2 * FluidHullRes + FluidHullRes / 2) * 2;

            bool done = VkFluidPrepareHulls(st, scene, 0f, 0f, 64f, obs, useBudget: true);
            check.Expect(done && st.HullCount == 1 && st.WallSliceBytes[mid] != 0 && st.WallSliceBytes[mid + 20] == 0
                         && st.HullMapBytes[midMap] > 200 && st.HullMapBytes[midMap + 1] != 0,
                $"a boat placeable is dry inside and the sea beside it is not (hulls={st.HullCount})");

            Array.Clear(st.WallSliceBytes);
            SceneDb.ObjFlags[o] = ObjFlag.Static | ObjFlag.Tile;
            VkFluidPrepareHulls(st, scene, 0f, 0f, 64f, obs, useBudget: false);
            check.Expect(st.HullCount == 0 && st.WallSliceBytes[mid] == 0, "tile geometry is never a hull");

            SceneDb.ObjFlags[o] = ObjFlag.Static | ObjFlag.Placeable;
            for (int k = 0; k < parts; k++) SceneDb.PartWorld[p + k] = Matrix4x4.CreateTranslation(32f, 32f, 2f);
            VkFluidPrepareHulls(st, scene, 0f, 0f, 64f, obs, useBudget: false);
            check.Expect(st.HullCount == 0 && st.WallSliceBytes[mid] == 0, "a boat lifted out of the water leaves no hole in it");
        }
        finally
        {
            if (p >= 0)
            {
                for (int k = 0; k < parts; k++)
                {
                    DrawRecipe.Assign(p + k, -1);
                    SceneDb.PartMesh[p + k] = -1;
                }
                SceneDb.Parts.FreeRange(p, parts);
            }
            if (obj.Value != 0 && SceneDb.Objects.Valid(obj)) SceneDb.Objects.Free(obj);
            if (scene.Value != 0 && SceneDb.Scenes.Valid(scene))
            {
                SceneDb.SceneObjects[scene.Index] = prevList;
                SceneDb.SceneIsWorld[scene.Index] = false;
                SceneDb.Scenes.Free(scene);
            }
            if (model != null) DrawRecipe.Forget(model);
            DrawRecipe.Pump();
            DrawRecipe.Pump();
            MeshArena.FrameEdgeForCheck();
            SceneDb.Objects.TakeDirty();
            SceneDb.Parts.TakeDirty();
        }
    }
}
