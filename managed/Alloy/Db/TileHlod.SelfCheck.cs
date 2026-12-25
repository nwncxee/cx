using System;
using System.Collections.Generic;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

internal static partial class TileHlod
{
    /// <summary>Off-device verification of <see cref="TileHlod"/>: 4x4 chunk merging and simplification,
    /// material bucket separation, strict eligibility filtering, proxy seating and non-bakeability,
    /// immediate chunk untagging on member slot release, and zero-leak <see cref="Revoke"/> teardown.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TileHlod.SelfCheck");
        bool wasLight = Renderer.Light.V;
        if (!wasLight) Renderer.Light.SetTransient(true);

        AlloyRenderer.DbSnapshot snap = AlloyRenderer.DbTableSnapshot();
        DbId scene = default;
        int recFeat = -1;
        var objs = new List<DbId>(24);
        var parts = new List<DbId>(24);
        var models = new List<ModelDef>(8);

        try
        {
            Revoke();
            scene = SceneDb.Scenes.Alloc();
            check.Expect(!scene.IsNull, "allocated synthetic world scene");
            if (scene.IsNull) return false;
            SceneDb.SceneIsWorld[scene.Index] = true;

            // Build subdivided 6x6 tile meshes (50 tris each) so MeshSimplify reduces merged chunk triangles.
            ModelDef modelA = MakeTileModel("cx_hlod_sc_a", "cx_hlod_tex_a", 0x484C_0001UL, tileFade: 0);
            ModelDef modelB = MakeTileModel("cx_hlod_sc_b", "cx_hlod_tex_b", 0x484C_0002UL, tileFade: 0);
            ModelDef modelFade = MakeTileModel("cx_hlod_sc_fade", "cx_hlod_tex_a", 0x484C_0003UL, tileFade: 1);
            ModelDef modelBlend = MakeTileModel("cx_hlod_sc_blend", "cx_hlod_tex_blend", 0x484C_0004UL, tileFade: 0);
            ModelDef modelCut = MakeTileModel("cx_hlod_sc_cut", "cx_hlod_tex_cut", 0x484C_0005UL, tileFade: 0);
            ModelDef modelFeat = MakeTileModel("cx_hlod_sc_feat", "cx_hlod_tex_a", 0x484C_0006UL, tileFade: 0);
            // texture A's ground again, in a tile that also lays a road sheet over it
            ModelDef modelRoad = MakeTileModel("cx_hlod_sc_road", "cx_hlod_tex_a", 0x484C_0007UL, tileFade: 0);
            modelRoad.Nodes = new[]
            {
                modelRoad.Nodes[0], modelRoad.Nodes[1],
                new NodeDef
                {
                    Name = "road", Index = 2, Parent = 0, Kind = NodeKind.TriMesh,
                    Mesh = new MeshDef
                    {
                        Positions = new[] { new Vector3(-1f, -5f, 0.1f), new Vector3(1f, -5f, 0.1f), new Vector3(-1f, 5f, 0.1f), new Vector3(1f, 5f, 0.1f) },
                        Normals = new[] { Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ },
                        Indices = new uint[] { 0, 1, 2, 1, 3, 2 },
                        TransparencyHint = 1,
                    },
                },
            };
            models.Add(modelA);
            models.Add(modelB);
            models.Add(modelFade);
            models.Add(modelBlend);
            models.Add(modelCut);
            models.Add(modelFeat);
            models.Add(modelRoad);

            int recA = DrawRecipe.Intern(modelA, 1, plan: false);
            int recB = DrawRecipe.Intern(modelB, 1, plan: false);
            int recFade = DrawRecipe.Intern(modelFade, 1, plan: false);
            int recBlend = DrawRecipe.Intern(modelBlend, 1, plan: false);
            int recCut = DrawRecipe.Intern(modelCut, 1, plan: false);
            recFeat = DrawRecipe.Intern(modelFeat, 1, plan: false);
            int recRoad = DrawRecipe.Intern(modelRoad, 1, plan: false);

            check.Expect(recA >= 0 && recB >= 0 && recFade >= 0 && recBlend >= 0 && recCut >= 0 && recFeat >= 0,
                         "interned fixture tile recipes");
            if (recA < 0 || recB < 0 || recFade < 0 || recBlend < 0 || recCut < 0 || recFeat < 0 || recRoad < 0) return false;

            TexId texA = DrawRecipe.Tex(recA, 0);
            TexId texB = DrawRecipe.Tex(recB, 0);
            TexId texBlend = DrawRecipe.Tex(recBlend, 0);
            TexId texCut = DrawRecipe.Tex(recCut, 0);

            TexRegistry.Land(texA, 9811u, 16, 9811ul, TexCoverage.Opaque);
            TexRegistry.Land(texB, 9812u, 16, 9812ul, TexCoverage.Opaque);
            TexRegistry.Land(texBlend, 9813u, 16, 9813ul, TexCoverage.Blended);
            TexRegistry.Land(texCut, 9814u, 16, 9814ul, TexCoverage.Cutout);
            DrawRecipe.Reclassify();

            // Mark recFeat as carrying a non-zero shader feature (non-stock shader).
            DrawRecipe.ContentForCheck(recFeat, feat: 1, row: 0);

            // 1. Seed 4 eligible tiles with texture A + 3 eligible tiles with texture B in chunk (0, 0).
            var eligibleSlots = new List<int>(8);
            var eligibleParts = new List<int>(8);
            var posA = new[]
            {
                new Vector3(5f, 5f, 0f),
                new Vector3(15f, 5f, 0f),
                new Vector3(5f, 15f, 0f),
                new Vector3(15f, 15f, 0f),
            };
            for (int k = 0; k < posA.Length; k++)
            {
                Matrix4x4 world = k == 1
                    ? Matrix4x4.CreateRotationZ(MathF.PI * 0.5f) * Matrix4x4.CreateTranslation(posA[k])
                    : Matrix4x4.CreateTranslation(posA[k]);
                int slot = SeatFixture(scene, modelA, recA, ObjFlag.Tile | ObjFlag.Static, world,
                                       texRotate: k == 1 ? (byte)1 : (byte)0, partFade: 1f, overrideTex: 0,
                                       objs, parts, out int partIdx);
                eligibleSlots.Add(slot);
                eligibleParts.Add(partIdx);
            }

            var posB = new[]
            {
                new Vector3(25f, 5f, 0f),
                new Vector3(25f, 15f, 0f),
                new Vector3(35f, 5f, 0f),
            };
            for (int k = 0; k < posB.Length; k++)
            {
                int slot = SeatFixture(scene, modelB, recB, ObjFlag.Tile | ObjFlag.Static,
                                       Matrix4x4.CreateTranslation(posB[k]),
                                       texRotate: 0, partFade: 1f, overrideTex: 0,
                                       objs, parts, out int partIdx);
                eligibleSlots.Add(slot);
                eligibleParts.Add(partIdx);
            }

            // 2. Seed ineligible parts in the SAME chunk (0, 0) to verify the strict eligibility filter.
            var rejectedSlots = new List<int>(10);
            // (a) RecipeFlag.Fades
            rejectedSlots.Add(SeatFixture(scene, modelFade, recFade, ObjFlag.Tile | ObjFlag.Static,
                                          Matrix4x4.CreateTranslation(5f, 25f, 0f), 0, 1f, 0, objs, parts, out _));
            // (b) PartFade < 1
            rejectedSlots.Add(SeatFixture(scene, modelA, recA, ObjFlag.Tile | ObjFlag.Static,
                                          Matrix4x4.CreateTranslation(15f, 25f, 0f), 0, 0.5f, 0, objs, parts, out _));
            // (c) Blended & Cutout non-opaque tiles
            rejectedSlots.Add(SeatFixture(scene, modelBlend, recBlend, ObjFlag.Tile | ObjFlag.Static,
                                          Matrix4x4.CreateTranslation(25f, 25f, 0f), 0, 1f, 0, objs, parts, out _));
            rejectedSlots.Add(SeatFixture(scene, modelCut, recCut, ObjFlag.Tile | ObjFlag.Static,
                                          Matrix4x4.CreateTranslation(35f, 25f, 0f), 0, 1f, 0, objs, parts, out _));
            // (d) Custom shader feature (Feat != 0)
            rejectedSlots.Add(SeatFixture(scene, modelFeat, recFeat, ObjFlag.Tile | ObjFlag.Static,
                                          Matrix4x4.CreateTranslation(5f, 35f, 0f), 0, 1f, 0, objs, parts, out _));
            // (e) ObjFlag.Sky
            rejectedSlots.Add(SeatFixture(scene, modelA, recA, ObjFlag.Tile | ObjFlag.Static | ObjFlag.Sky,
                                          Matrix4x4.CreateTranslation(15f, 35f, 0f), 0, 1f, 0, objs, parts, out _));
            // (f) ObjFlag.Creature
            rejectedSlots.Add(SeatFixture(scene, modelA, recA, ObjFlag.Tile | ObjFlag.Static | ObjFlag.Creature,
                                          Matrix4x4.CreateTranslation(25f, 35f, 0f), 0, 1f, 0, objs, parts, out _));
            // (g) Non-tile static placeable
            rejectedSlots.Add(SeatFixture(scene, modelA, recA, ObjFlag.Static,
                                          Matrix4x4.CreateTranslation(35f, 35f, 0f), 0, 1f, 0, objs, parts, out _));
            // (i) The ground of a tile whose model lays a road sheet over it: a simplified proxy would bury the sheet
            int roadGround = SeatFixture(scene, modelRoad, recRoad, ObjFlag.Tile | ObjFlag.Static,
                                         Matrix4x4.CreateTranslation(15f, 25f, 0f), 0, 1f, 0, objs, parts, out _);
            check.Expect(AlloyRenderer.DbDecalGround(roadGround) && !AlloyRenderer.DbDecalGround(eligibleSlots[0]),
                         "the road tile's ground is decal ground, and a tile with no sheet is not");
            rejectedSlots.Add(roadGround);
            // (h) Per-part texture override (ReplaceTileTexture)
            rejectedSlots.Add(SeatFixture(scene, modelA, recA, ObjFlag.Tile | ObjFlag.Static,
                                          Matrix4x4.CreateTranslation(35f, 15f, 0f), 0, 1f, (int)texB.Value,
                                          objs, parts, out _));

            AlloyRenderer.DbOrder();

            // Capture exact pre-HLOD resource counts for zero-leak verification after Revoke().
            int objsBefore = SceneDb.Objects.Live;
            int partsBefore = SceneDb.Parts.Live;
            int recipesBefore = DrawRecipe.Count;
            long holdersBefore = MeshArena.Holders;
            int meshesBefore = MeshArena.MeshCount;

            // 3. Build and commit chunk HLOD synchronously.
            bool built = BuildImmediateForCheck(scene, minAreaChunks: 1);
            check.Expect(built && Active, "BuildImmediateForCheck built and committed chunk (0, 0)");
            check.Expect(_s.LastChunks == 1 && _s.LastProxies == 2 && _s.LastMembers == 7,
                         $"merged 7 eligible tiles across 2 textures into 2 separate proxies in 1 chunk "
                         + $"(chunks={_s.LastChunks} proxies={_s.LastProxies} members={_s.LastMembers})");
            check.Expect(_s.LastTrisBefore == 350 && _s.LastTrisAfter > 0 && _s.LastTrisAfter < _s.LastTrisBefore,
                         $"simplification reduced merged chunk triangles ({_s.LastTrisBefore} -> {_s.LastTrisAfter})");

            // Verify material buckets stayed separated (one proxy has texA, the other has texB).
            bool sawTexA = false, sawTexB = false;
            bool proxyChecksOk = _s.Proxies.Count == 2;
            var proxySlots = new List<int>(2);
            for (int i = 0; i < _s.Proxies.Count; i++)
            {
                ProxyRec pr = _s.Proxies[i];
                proxySlots.Add(pr.Slot);
                TexId pt = DrawRecipe.Tex(pr.Recipe.Slot, 0);
                if (pt.Value == texA.Value) sawTexA = true;
                if (pt.Value == texB.Value) sawTexB = true;
                CullPass.DecodeHlod(AlloyRenderer.GetSlotHlod(pr.Slot), out int pcx, out int pcy, out int pmode);
                proxyChecksOk &= IsProxySlot(pr.Slot)
                                 && IsProxyPart(pr.PartId.Index)
                                 && !AlloyRenderer.DbBakeable(pr.Slot)
                                 && pcx == 0 && pcy == 0 && pmode == CullPass.HlodProxy;
            }
            check.Expect(sawTexA && sawTexB, "different diffuse textures stayed in separate proxy buckets");
            check.Expect(proxyChecksOk,
                         "proxy slots report IsProxySlot == true, !DbBakeable, and matching HlodProxy (0,0) tag");

            bool synthNoShadow = !_s.SynthObj.IsNull && SceneDb.Objects.Valid(_s.SynthObj)
                                 && (SceneDb.ObjFlags[_s.SynthObj.Index] & (ObjFlag.Static | ObjFlag.Tile | ObjFlag.NoShadow))
                                    == (ObjFlag.Static | ObjFlag.Tile | ObjFlag.NoShadow);
            check.Expect(synthNoShadow, "synthetic HLOD object carries Static | Tile | NoShadow");

            bool membersTagged = true;
            for (int i = 0; i < eligibleSlots.Count; i++)
            {
                int sl = eligibleSlots[i];
                CullPass.DecodeHlod(AlloyRenderer.GetSlotHlod(sl), out int mcx, out int mcy, out int mmode);
                membersTagged &= !IsProxySlot(sl) && mcx == 0 && mcy == 0 && mmode == CullPass.HlodMember;
            }
            check.Expect(membersTagged, "all 7 merged tile slots received HlodMember (0,0) tags");

            bool rejectedUntouched = true;
            for (int i = 0; i < rejectedSlots.Count; i++)
                rejectedUntouched &= AlloyRenderer.GetSlotHlod(rejectedSlots[i]) == 0f;
            check.Expect(rejectedUntouched,
                         "tilefade, partial-fade, non-opaque, custom-shader, sky, creature, non-tile, and tex-override parts stayed untagged");

            // 3a. The member walk runs only on a frame a clock moved, and the [alloy] line's hlod: clause counts it.
            // Oracle: hand count -- two still frames, then one whose part clock reads as moved, over 7 members.
            Stats();
            Pump(scene);
            Pump(scene);
            _s.LastPartClock = -1;
            Pump(scene);
            string hlodNote = Stats();
            check.Expect(Active && hlodNote.Contains("member walk ran 1 of 3 committed frame(s)")
                         && hlodNote.Contains("(7 member reads, 7 members held, 3 pumped)"),
                         $"the member walk ran on the one frame a clock moved, and the clause says so (got \"{hlodNote}\")");
            check.Expect(Stats().Contains("member walk ran 0 of 0 committed frame(s)"), "the hlod clause resets with the period");

            // 3b. Seating/releasing an unrelated non-tile Static placeable must not bump StaticTileSetGen or revoke HLOD.
            int tileGenBefore = AlloyRenderer.StaticTileSetGen;
            int objsPrePlc = objs.Count, partsPrePlc = parts.Count;
            int plcSlot = SeatFixture(scene, modelA, recA, ObjFlag.Static,
                                      Matrix4x4.CreateTranslation(12f, 12f, 0f), 0, 1f, 0, objs, parts, out int plcPartIdx);
            Pump(scene);
            bool survivedSeat = Active && !_s.Dirty && AlloyRenderer.StaticTileSetGen == tileGenBefore;
            DrawRecipe.Assign(plcPartIdx, -1);
            AlloyRenderer.DbRelease(plcPartIdx);
            SceneDb.Parts.Free(parts[partsPrePlc]);
            SceneDb.Objects.Free(objs[objsPrePlc]);
            parts.RemoveAt(partsPrePlc);
            objs.RemoveAt(objsPrePlc);
            Pump(scene);
            bool survivedRelease = Active && !_s.Dirty && AlloyRenderer.StaticTileSetGen == tileGenBefore;
            check.Expect(plcSlot >= 0 && survivedSeat && survivedRelease,
                         "unrelated non-tile Static placeable churn does not bump StaticTileSetGen or trigger HLOD rebuilds");

            // 4. Releasing one member slot must immediately untag all remaining members of that chunk.
            AlloyRenderer.DbRelease(eligibleParts[0]);
            bool survivingUntagged = true;
            for (int i = 1; i < eligibleSlots.Count; i++)
                survivingUntagged &= AlloyRenderer.GetSlotHlod(eligibleSlots[i]) == 0f;
            bool proxiesHidden = true;
            for (int i = 0; i < _s.Proxies.Count; i++)
            {
                ProxyRec pr = _s.Proxies[i];
                int pi = pr.PartId.Index;
                proxiesHidden &= !SceneDb.PartEnabled[pi] && SceneDb.PartFade[pi] == 0f
                                 && AlloyRenderer.GetSlotHlod(pr.Slot) == 0f;
            }
            check.Expect(survivingUntagged && proxiesHidden && _s.Dirty,
                         "OnSlotReleased immediately untagged all surviving chunk members and hid chunk proxies");

            // 5. Revoke() must restore all SceneDb, DrawRecipe, and MeshArena counts with zero leaks.
            Revoke();
            DrawRecipe.Pump();
            DrawRecipe.Pump();
            MeshArena.FrameEdgeForCheck();

            bool proxiesCleared = !Active;
            for (int i = 0; i < proxySlots.Count; i++)
                proxiesCleared &= !IsProxySlot(proxySlots[i]);
            check.Expect(proxiesCleared, "Revoke cleared active state and proxy slot flags");
            check.Expect(SceneDb.Objects.Live == objsBefore && SceneDb.Parts.Live == partsBefore,
                         $"Revoke restored SceneDb counts (objs {SceneDb.Objects.Live}/{objsBefore}, parts {SceneDb.Parts.Live}/{partsBefore})");
            check.Expect(DrawRecipe.Count == recipesBefore,
                         $"Revoke restored DrawRecipe.Count ({DrawRecipe.Count}/{recipesBefore})");
            check.Expect(MeshArena.Holders == holdersBefore && MeshArena.MeshCount == meshesBefore,
                         $"Revoke restored MeshArena counts (holders {MeshArena.Holders}/{holdersBefore}, meshes {MeshArena.MeshCount}/{meshesBefore})");
        }
        finally
        {
            Revoke();
            for (int i = 0; i < parts.Count; i++)
            {
                DbId pid = parts[i];
                if (!pid.IsNull && SceneDb.Parts.Valid(pid))
                {
                    int pi = pid.Index;
                    DrawRecipe.Assign(pi, -1);
                    AlloyRenderer.DbRelease(pi);
                    SceneDb.PartTexId.AsSpan(pi * 4, 4).Clear();
                    SceneDb.Parts.Free(pid);
                }
            }
            for (int i = 0; i < objs.Count; i++)
                if (!objs[i].IsNull && SceneDb.Objects.Valid(objs[i]))
                    SceneDb.Objects.Free(objs[i]);
            if (!scene.IsNull && SceneDb.Scenes.Valid(scene))
            {
                SceneDb.SceneIsWorld[scene.Index] = false;
                SceneDb.Scenes.Free(scene);
            }
            if (recFeat >= 0) DrawRecipe.ContentForCheck(recFeat, feat: 0, row: 0);
            for (int i = 0; i < models.Count; i++)
                DrawRecipe.Forget(models[i]);
            DrawRecipe.Pump();
            DrawRecipe.Pump();
            MeshArena.FrameEdgeForCheck();
            AlloyRenderer.DbTableRestore(snap);
            AlloyRenderer.DbSetGen++;
            AlloyRenderer.DbOrder();
            SceneDb.Scenes.TakeDirty();
            SceneDb.Objects.TakeDirty();
            SceneDb.Parts.TakeDirty();
            if (!wasLight) Renderer.Light.SetTransient(false);
        }

        log.Info(check.Ok ? "TileHlod.SelfCheck: passed" : "TileHlod.SelfCheck: FAILED -- see above");
        return check.Ok;
    }

    private static int SeatFixture(DbId scene, ModelDef model, int recipe, ObjFlag flags, Matrix4x4 world,
                                   byte texRotate, float partFade, int overrideTex,
                                   List<DbId> objs, List<DbId> parts, out int partIdx)
    {
        DbId obj = SceneDb.Objects.Alloc();
        DbId part = SceneDb.Parts.Alloc();
        objs.Add(obj);
        parts.Add(part);
        int oi = obj.Index;
        int pi = part.Index;
        partIdx = pi;

        DbFeed.InitObject(oi);
        DbFeed.InitPart(pi);
        SceneDb.ObjKindOf[oi] = ObjKind.Model;
        SceneDb.ObjModel[oi] = model;
        SceneDb.ObjScene[oi] = scene;
        SceneDb.ObjFlags[oi] = flags;
        SceneDb.ObjWorld[oi] = world;
        SceneDb.ObjPos[oi] = world.Translation;
        SceneDb.ObjTint[oi] = Vector4.One;
        SceneDb.ObjEmissive[oi] = Vector3.Zero;
        SceneDb.ObjVisible[oi] = true;
        SceneDb.ObjTexRotate[oi] = texRotate;
        SceneDb.ObjPartFirst[oi] = pi;
        SceneDb.ObjPartCount[oi] = 1;

        SceneDb.PartObj[pi] = obj;
        SceneDb.PartKindOf[pi] = PartKind.Mesh;
        SceneDb.PartModel[pi] = model;
        SceneDb.PartNode[pi] = 1;
        SceneDb.PartWorld[pi] = world;
        SceneDb.PartEnabled[pi] = true;
        SceneDb.PartMerged[pi] = false;
        SceneDb.PartFade[pi] = partFade;
        SceneDb.PartReveal[pi] = 1f;
        SceneDb.PartAlpha[pi] = 1f;
        SceneDb.PartSelfIllum[pi] = Vector3.Zero;
        Span<int> ptex = SceneDb.PartTexId.AsSpan(pi * 4, 4);
        ptex.Clear();
        ptex[0] = overrideTex;

        DrawRecipe.Assign(pi, recipe);
        int slot = AlloyRenderer.DbSeat(pi, recipe);
        AlloyRenderer.DbStage(slot);
        return slot;
    }

    private static ModelDef MakeTileModel(string modelName, string texName, ulong hash, int tileFade)
    {
        const int Grid = 6;
        int nv = Grid * Grid;
        int cells = Grid - 1;
        int ni = cells * cells * 6;
        var pos = new Vector3[nv];
        var nrm = new Vector3[nv];
        var uv = new Vector2[nv];
        var tan = new Vector4[nv];
        var idx = new uint[ni];
        var bmin = new Vector3(float.MaxValue);
        var bmax = new Vector3(float.MinValue);

        float step = 10f / cells;
        for (int y = 0; y < Grid; y++)
        {
            int rowBase = y * Grid;
            for (int x = 0; x < Grid; x++)
            {
                int v = rowBase + x;
                float px = -5f + x * step;
                float py = -5f + y * step;
                float pz = 0.08f * MathF.Sin(px * 0.4f) * MathF.Cos(py * 0.4f);
                var p = new Vector3(px, py, pz);
                pos[v] = p;
                nrm[v] = Vector3.UnitZ;
                uv[v] = new Vector2(x / (float)cells, y / (float)cells);
                tan[v] = new Vector4(1f, 0f, 0f, 1f);
                bmin = Vector3.Min(bmin, p);
                bmax = Vector3.Max(bmax, p);
            }
        }

        int k = 0;
        for (int y = 0; y < cells; y++)
        {
            int rowBase = y * Grid;
            int nextRow = rowBase + Grid;
            for (int x = 0; x < cells; x++)
            {
                uint a = (uint)(rowBase + x);
                uint b = a + 1u;
                uint c = (uint)(nextRow + x);
                uint d = c + 1u;
                idx[k++] = a; idx[k++] = b; idx[k++] = c;
                idx[k++] = b; idx[k++] = d; idx[k++] = c;
            }
        }

        var mesh = new MeshDef
        {
            Positions = pos,
            Normals = nrm,
            Tangents = tan,
            Indices = idx,
            BMin = bmin,
            BMax = bmax,
            Ambient = Vector3.One,
            Diffuse = Vector3.One,
            TileFade = tileFade,
            RotateTexture = true,
            Textures = new[] { texName, "", "", "" },
        };
        mesh.Uv[0] = uv;

        var model = new ModelDef { Name = modelName, ContentHash = hash };
        model.Nodes = new[]
        {
            new NodeDef { Name = "root", Index = 0, Kind = NodeKind.Dummy },
            new NodeDef { Name = "tile", Index = 1, Parent = 0, Kind = NodeKind.TriMesh, Mesh = mesh },
        };
        return model;
    }
}
