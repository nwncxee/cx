using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Off-device regression check for fluid water area-edge resets and dry-scene box clearing:
    /// transitioning from a high-water area into a water-free area must never carry stale water boxes into
    /// underwater camera detection or ground-wetness UBO bindings.</summary>
    internal static void SelfCheckFluidWaterReset(ExtenderLog log)
    {
        var check = new Checker(log, "AlloyRenderer.SelfCheckFluidWaterReset");
        VkFluidWaterState keepFluid = _vkFluid;
        int waterCls = (int)AlloyClass.Water;
        int keepStart = _clsStart[waterCls];
        int keepEnd = _clsEnd[waterCls];
        bool wasEnabled = Water.Enabled.V;
        bool wasFluid = Water.Fluid.V;
        bool wasWetLens = Water.WetLens.V;
        try
        {
            Water.Enabled.SetTransient(true);
            Water.Fluid.SetTransient(true);
            Water.WetLens.SetTransient(false);

            var box = new FluidWaterBox { MinX = 40f, MaxX = 52f, MinY = 16f, MaxY = 28f, WaterZ = 25f };
            var eye = new Vector3(46f, 22f, 20f);
            var sceneA = new DbId(0xF901u);
            var sceneB = new DbId(0xF902u);

            // 1. Wet area populates both _vkFluid.Area and FluidWater; camera below WaterZ goes underwater.
            _vkFluid = new VkFluidWaterState { WaterBoxScratch = [box] };
            ref VkFluidArea a0 = ref _vkFluid.Area.Current;
            a0.PartsCleared = true;
            a0.GroundWetReady = true;
            a0.FftInitialized = true;
            a0.ObsCaptured = true;
            a0.FlowSolved = true;
            a0.FlowSolvedBias = new Vector2(1f, 0f);
            a0.SubdivReady = true;
            a0.SubdivSig = 0x1234ul;
            a0.SubdivRunCount = 1;
            a0.SubdivVertCount = 6;
            a0.CurrentUboOffset = 256;
            a0.UboBlockBytes = 656;
            a0.UboFrame = 1;
            a0.WaterBoxCount = 1;
            a0.DripTailFrames = 10;
            _clsStart[waterCls] = 0;
            _clsEnd[waterCls] = 1;
            FluidWater.Reset();
            FluidWater.Frame(sceneA, 1, eye, Vector2.Zero, 0f, FluidWater.FixedDt);
            FluidWater.SetWaterBoxes(_vkFluid.WaterBoxScratch.AsSpan(0, 1));
            FluidWater.UpdateCamera(eye, 0.1f, 1.0f, FluidWater.FixedDt);
            check.Expect(FluidWater.CameraUnderwaterActive && FluidWater.WaterBoxCount == 1,
                "wet area activates underwater camera inside cached water tile box");

            // 2. Area-edge PassRegistry.Global.Revoke resets _vkFluid.Area and FluidWater completely.
            PassRegistry.Global.Revoke();
            ref VkFluidArea a1 = ref _vkFluid.Area.Current;
            check.Expect(!a1.SubdivReady && a1.WaterBoxCount == 0 && a1.SubdivRunCount == 0
                      && !a1.ObsCaptured && !a1.FlowSolved && !a1.FftInitialized
                      && !a1.GroundWetReady && a1.UboBlockBytes == 0 && a1.UboFrame == 0
                      && a1.DripTailFrames == 0 && FluidWater.WaterBoxCount == 0 && !FluidWater.CameraUnderwaterActive,
                "PassRegistry.Global.Revoke resets all per-area fluid CPU/GPU state and UBO markers");

            // 3. Even advancing AreaClock alone (without calling VkFluidWaterReset) wipes _vkFluid.Area.
            _vkFluid.Area.Current.SubdivReady = true;
            _vkFluid.Area.Current.WaterBoxCount = 1;
            _vkFluid.Area.Current.GroundWetReady = true;
            _vkFluid.Area.Current.UboBlockBytes = 656;
            AreaClock.Advance();
            ref VkFluidArea a2 = ref _vkFluid.Area.Current;
            check.Expect(!a2.SubdivReady && a2.WaterBoxCount == 0 && !a2.GroundWetReady && a2.UboBlockBytes == 0,
                "AreaClock.Advance alone zeroes VkFluidArea structurally without a manual reset call");

            // 4. Entering a water-free area does not re-inject boxes or trigger underwater optics.
            _clsStart[waterCls] = 0;
            _clsEnd[waterCls] = 0;
            FluidWater.Frame(sceneB, 2, eye, Vector2.Zero, 0f, FluidWater.FixedDt);
            bool needSyncDry = VkFluidSyncCachedWaterBoxes(_vkFluid);
            FluidWater.UpdateCamera(eye, 0.1f, 1.0f, FluidWater.FixedDt);
            check.Expect(!needSyncDry && FluidWater.WaterBoxCount == 0 && !FluidWater.CameraUnderwaterActive,
                "water-free area after revoke stays dry with zero water boxes");

            // 5. Defense-in-depth: dry scene clears stale _vkFluid/FluidWater boxes even without a prior revoke.
            _vkFluid.Area.Current.SubdivReady = true;
            _vkFluid.WaterBoxScratch = [box];
            _vkFluid.Area.Current.WaterBoxCount = 1;
            FluidWater.SetWaterBoxes(_vkFluid.WaterBoxScratch.AsSpan(0, 1));
            bool needSyncStale = VkFluidSyncCachedWaterBoxes(_vkFluid);
            FluidWater.UpdateCamera(eye, 0.1f, 1.0f, FluidWater.FixedDt);
            check.Expect(!needSyncStale && !_vkFluid.Area.Current.SubdivReady && _vkFluid.Area.Current.WaterBoxCount == 0
                      && FluidWater.WaterBoxCount == 0 && !FluidWater.CameraUnderwaterActive,
                "scene with zero water slots clears stale cached water boxes instead of re-injecting them");

            // 6. Wet scene with cached subdiv still re-syncs boxes when FluidWater.WaterBoxCount == 0,
            //    and requests subdiv sync when SubdivReady is false.
            _clsStart[waterCls] = 0;
            _clsEnd[waterCls] = 1;
            _vkFluid.Area.Current.SubdivReady = true;
            _vkFluid.WaterBoxScratch = [box];
            _vkFluid.Area.Current.WaterBoxCount = 1;
            bool needSyncCached = VkFluidSyncCachedWaterBoxes(_vkFluid);
            check.Expect(!needSyncCached && FluidWater.WaterBoxCount == 1,
                "wet scene with ready subdiv re-syncs cached boxes without rebuilding");
            _vkFluid.Area.Current.SubdivReady = false;
            bool needSyncFresh = VkFluidSyncCachedWaterBoxes(_vkFluid);
            check.Expect(needSyncFresh, "wet scene with SubdivReady=false requests subdiv sync");

            // 7. Subdiv geometry signature invariance, shared-mesh slot stamping, and draw-time visibility gating.
            CheckFluidSubdivStability(check);

            // 8. Uncollapsed multi-plane water placeables (e.g. <model>a subtrees with nonzero PartPos/PartRot)
            //    must compute world bounding spheres from part-local DrawRecipe bounds, never double-transforming
            //    parent-space SceneDb.PartCenter through PartWorld.
            CheckFluidUncollapsedWaterBounds(check);

            // 9. Re-enabling water.fluid clears session-latched failure flags so a toggle cycle can retry,
            //    and Water.Fluid.Note surfaces the surface-shader refusal while latched.
            _vkFluid.WaterFailed = true;
            _vkFluid.FftFailed = true;
            _vkFluid.SimFailed = true;
            _vkFluid.PartFailed = true;
            Water.Fluid.SetTransient(true);
            check.Expect(VkFluidWaterSurfaceFailed && !string.IsNullOrEmpty(Water.Fluid.Note?.Invoke()),
                "Water.Fluid.Note surfaces a latched fluid water surface shader failure");
            Water.Fluid.SetTransient(false);
            VkFluidWaterOnToggle();
            check.Expect(VkFluidWaterSurfaceFailed && _vkFluid.FftFailed,
                "VkFluidWaterOnToggle while fluid is off leaves latched failure flags intact");
            Water.Fluid.SetTransient(true);
            VkFluidWaterOnToggle();
            check.Expect(!VkFluidWaterSurfaceFailed && !_vkFluid.FftFailed && !_vkFluid.SimFailed && !_vkFluid.PartFailed
                         && Water.Fluid.Note?.Invoke() == null,
                "re-enabling water.fluid clears latched failure flags and its warning note");
        }
        finally
        {
            _vkFluid = keepFluid;
            _clsStart[waterCls] = keepStart;
            _clsEnd[waterCls] = keepEnd;
            Water.Enabled.SetTransient(wasEnabled);
            Water.Fluid.SetTransient(wasFluid);
            Water.WetLens.SetTransient(wasWetLens);
            FluidWater.Reset();
        }
        log.Info(check.Ok ? "AlloyRenderer.SelfCheckFluidWaterReset: passed" : "AlloyRenderer.SelfCheckFluidWaterReset: FAILED");
    }

    /// <summary>Regression check for the Saltspar fluid-water subdiv thrash: <c>VkFluidComputeSubdivGeomSig</c> must
    /// stay invariant across lazy <c>_recTid</c> resolves, <c>PartFade</c> / <c>ObjVisible</c> / <c>PartEnabled</c> /
    /// <c>ObjLodShown</c> / <c>RecEnroll</c> changes, and <c>_order</c> permutations while <c>VkFluidRunVisible</c>
    /// enforces live visibility at draw time and <c>VkFluidStampSubdivSlot</c> matches fresh Rust subdivision.</summary>
    private static void CheckFluidSubdivStability(Checker check)
    {
        int waterCls = (int)AlloyClass.Water;
        int keepStart = _clsStart[waterCls];
        int keepEnd = _clsEnd[waterCls];
        int keepOrder0 = _order[0], keepOrder1 = _order[1];
        string keepQuality = Water.FluidQuality.V;
        DbId worldScene = default, objA = default, objB = default, partA = default, partB = default;
        Mdl.ModelDef? model = null;
        int slotA = -1, slotB = -1;
        try
        {
            worldScene = SceneDb.Scenes.Alloc();
            SceneDb.SceneIsWorld[worldScene.Index] = true;

            var mesh = new Mdl.MeshDef
            {
                Positions = [new(-5f, -5f, 0f), new(5f, -5f, 0f), new(5f, 5f, 0f), new(-5f, 5f, 0f)],
                Normals = [Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ],
                Indices = [0u, 1u, 2u, 0u, 2u, 3u],
                BMin = new(-5f, -5f, 0f),
                BMax = new(5f, 5f, 0f),
                Textures = ["", "", "", ""],
            };
            model = new Mdl.ModelDef
            {
                Name = "cx_fluid_subdiv_stability_check",
                ContentHash = 0xF101_D50BuL,
                Nodes =
                [
                    new Mdl.NodeDef { Name = "root", Index = 0, Kind = Mdl.NodeKind.Dummy },
                    new Mdl.NodeDef { Name = "water", Index = 1, Parent = 0, Kind = Mdl.NodeKind.TriMesh, Mesh = mesh },
                ],
            };
            int recipe = DrawRecipe.Intern(model, 1, plan: false);
            check.Expect(recipe >= 0 && DrawRecipe.Range(recipe) > 0,
                "fluid subdiv stability fixture interned a recipe with a resident MeshArena range");

            int SetupWaterPart(out DbId obj, out DbId part, Matrix4x4 world)
            {
                obj = SceneDb.Objects.Alloc();
                part = SceneDb.Parts.Alloc();
                int oi = obj.Index, pi = part.Index;
                DbFeed.InitObject(oi);
                DbFeed.InitPart(pi);
                SceneDb.ObjKindOf[oi] = ObjKind.Model;
                SceneDb.ObjModel[oi] = model;
                SceneDb.ObjScene[oi] = worldScene;
                SceneDb.ObjFlags[oi] = ObjFlag.Static;
                SceneDb.ObjWorld[oi] = world;
                SceneDb.ObjTint[oi] = Vector4.One;
                SceneDb.ObjVisible[oi] = true;
                SceneDb.ObjLodShown[oi] = 0;
                SceneDb.ObjPartFirst[oi] = pi;
                SceneDb.ObjPartCount[oi] = 1;
                SceneDb.PartObj[pi] = obj;
                SceneDb.PartModel[pi] = model;
                SceneDb.PartNode[pi] = 1;
                SceneDb.PartWorld[pi] = world;
                SceneDb.PartEnabled[pi] = true;
                SceneDb.PartMerged[pi] = false;
                SceneDb.PartFade[pi] = 1f;
                SceneDb.PartAlpha[pi] = 1f;
                SceneDb.PartLodTree[pi] = 0;
                DrawRecipe.Assign(pi, recipe);
                int slot = DbSeat(pi, recipe);
                if (slot >= 0) _gate[slot].RecEnroll = _gate[slot].EnrollGen;
                return slot;
            }

            slotA = SetupWaterPart(out objA, out partA, Matrix4x4.Identity);
            slotB = SetupWaterPart(out objB, out partB, Matrix4x4.CreateTranslation(10f, 0f, 0f));
            check.Expect(slotA >= 0 && slotB >= 0, "seated two water slots for subdiv stability check");
            if (slotA < 0 || slotB < 0) return;

            var st = new VkFluidWaterState();
            _clsStart[waterCls] = 0;
            _clsEnd[waterCls] = 2;
            _order[0] = slotA;
            _order[1] = slotB;
            _recTid[slotA] = 0;
            _recTid[slotB] = 0;

            ulong sig0 = VkFluidComputeSubdivGeomSig(st, out int n0);
            check.Expect(n0 == 2, $"geometry signature collected both water slots (got {n0})");

            // Lazy texture resolution and texture swaps must never invalidate SubdivVbo.
            _recTid[slotA] = 42;
            _recTid[slotB] = 99;
            ulong sigTex = VkFluidComputeSubdivGeomSig(st, out _);
            check.Expect(sigTex == sig0, "lazy _recTid resolves do not invalidate SubdivVbo geometry signature");

            // Tilefade, visibility, enabled, LOD, and RecEnroll transitions must never invalidate SubdivVbo,
            // and VkFluidRunVisible must gate each one accurately at draw time.
            check.Expect(VkFluidRunVisible(slotA, out _, out _), "active water run is visible at draw time");

            SceneDb.PartFade[partA.Index] = 0f;
            check.Expect(VkFluidComputeSubdivGeomSig(st, out _) == sig0 && !VkFluidRunVisible(slotA, out _, out _),
                "PartFade=0 hides run at draw time without invalidating SubdivVbo");
            SceneDb.PartFade[partA.Index] = 1f;

            SceneDb.ObjVisible[objA.Index] = false;
            check.Expect(VkFluidComputeSubdivGeomSig(st, out _) == sig0 && !VkFluidRunVisible(slotA, out _, out _),
                "ObjVisible=false hides run at draw time without invalidating SubdivVbo");
            SceneDb.ObjVisible[objA.Index] = true;

            SceneDb.PartEnabled[partA.Index] = false;
            check.Expect(VkFluidComputeSubdivGeomSig(st, out _) == sig0 && !VkFluidRunVisible(slotA, out _, out _),
                "PartEnabled=false hides run at draw time without invalidating SubdivVbo");
            SceneDb.PartEnabled[partA.Index] = true;

            SceneDb.PartLodTree[partA.Index] = 1;
            SceneDb.ObjLodShown[objA.Index] = 1;
            check.Expect(VkFluidComputeSubdivGeomSig(st, out _) == sig0 && !VkFluidRunVisible(slotA, out _, out _),
                "LodHidden hides run at draw time without invalidating SubdivVbo");
            SceneDb.PartLodTree[partA.Index] = 0;
            SceneDb.ObjLodShown[objA.Index] = 0;

            _gate[slotA].RecEnroll = 0;
            check.Expect(VkFluidComputeSubdivGeomSig(st, out _) == sig0 && !VkFluidRunVisible(slotA, out _, out _),
                "unstaged RecEnroll defers draw without invalidating SubdivVbo");
            _gate[slotA].RecEnroll = _gate[slotA].EnrollGen;

            // Permuting _order must keep geomSig identical.
            _order[0] = slotB;
            _order[1] = slotA;
            check.Expect(VkFluidComputeSubdivGeomSig(st, out _) == sig0,
                "permuting _order does not invalidate SubdivVbo geometry signature");

            // Genuine geometry changes (scale, slot count, quality tier) MUST invalidate geomSig.
            SceneDb.PartWorld[partB.Index] = Matrix4x4.CreateScale(2f) * Matrix4x4.CreateTranslation(10f, 0f, 0f);
            check.Expect(VkFluidComputeSubdivGeomSig(st, out _) != sig0,
                "changing water mesh world scale invalidates SubdivVbo geometry signature");
            SceneDb.PartWorld[partB.Index] = Matrix4x4.CreateTranslation(10f, 0f, 0f);

            // 1-ULP float scale jitter must NOT invalidate geomSig.
            float jitterScale = MathF.BitIncrement(1f);
            SceneDb.PartWorld[partB.Index] = Matrix4x4.CreateScale(jitterScale) * Matrix4x4.CreateTranslation(10f, 0f, 0f);
            check.Expect(VkFluidComputeSubdivGeomSig(st, out _) == sig0,
                "1-ULP scale noise does not invalidate SubdivVbo geometry signature");
            SceneDb.PartWorld[partB.Index] = Matrix4x4.CreateTranslation(10f, 0f, 0f);

            _clsEnd[waterCls] = 1;
            check.Expect(VkFluidComputeSubdivGeomSig(st, out int n1) != sig0 && n1 == 1,
                "removing a water slot invalidates SubdivVbo geometry signature");
            _clsEnd[waterCls] = 2;

            Water.FluidQuality.SetTransient(FluidWater.QualityTier == 0 ? Water.QualityLevels[2] : Water.QualityLevels[0]);
            check.Expect(VkFluidComputeSubdivGeomSig(st, out _) != sig0,
                "changing Water.FluidQuality tier invalidates SubdivVbo geometry signature");
            Water.FluidQuality.SetTransient(keepQuality);

            // Shared-mesh copy+stamp must produce bit-identical vertices to fresh Rust subdivision.
            float[] quadVerts =
            [
                -5f, -5f, 0f, 0f, 0f, 1f, 0f, 0f,
                 5f, -5f, 0f, 0f, 0f, 1f, 1f, 0f,
                 5f,  5f, 0f, 0f, 0f, 1f, 1f, 1f,
                -5f,  5f, 0f, 0f, 0f, 1f, 0f, 1f,
            ];
            ushort[] quadIdx = [0, 1, 2, 0, 2, 3];
            uint expectedN = RustHost.FluidWaterSubdivCount(quadVerts, 8, 4, quadIdx, 1f, 2.5f);
            var combined = new CxFluidWaterVert[expectedN * 2];
            var direct = new CxFluidWaterVert[expectedN];
            int wA = RustHost.FluidWaterSubdivide(quadVerts, 8, 4, quadIdx, 1f, 2.5f, (float)slotA, combined.AsSpan(0, (int)expectedN));
            int wDirect = RustHost.FluidWaterSubdivide(quadVerts, 8, 4, quadIdx, 1f, 2.5f, (float)slotB, direct);
            VkFluidStampSubdivSlot(combined, 0, wA, wA, slotB);
            bool exact = wA == (int)expectedN && wDirect == wA && wA > 6;
            for (int i = 0; exact && i < wA; i++)
            {
                ref readonly CxFluidWaterVert a = ref combined[wA + i];
                ref readonly CxFluidWaterVert b = ref direct[i];
                exact = a.Px == b.Px && a.Py == b.Py && a.Pz == b.Pz
                     && a.U == b.U && a.V == b.V
                     && a.Nx == b.Nx && a.Ny == b.Ny && a.Nz == b.Nz
                     && a.DrawSlot == b.DrawSlot;
            }
            check.Expect(exact, "shared-mesh VkFluidStampSubdivSlot matches fresh Rust subdivision bit-for-bit");
        }
        finally
        {
            Water.FluidQuality.SetTransient(keepQuality);
            _clsStart[waterCls] = keepStart;
            _clsEnd[waterCls] = keepEnd;
            _order[0] = keepOrder0;
            _order[1] = keepOrder1;
            if (partA.Value != 0 && SceneDb.Parts.Valid(partA))
            {
                DrawRecipe.Assign(partA.Index, -1);
                DbRelease(partA.Index);
                SceneDb.Parts.Free(partA);
            }
            if (partB.Value != 0 && SceneDb.Parts.Valid(partB))
            {
                DrawRecipe.Assign(partB.Index, -1);
                DbRelease(partB.Index);
                SceneDb.Parts.Free(partB);
            }
            if (objA.Value != 0 && SceneDb.Objects.Valid(objA)) SceneDb.Objects.Free(objA);
            if (objB.Value != 0 && SceneDb.Objects.Valid(objB)) SceneDb.Objects.Free(objB);
            if (worldScene.Value != 0 && SceneDb.Scenes.Valid(worldScene))
            {
                SceneDb.SceneIsWorld[worldScene.Index] = false;
                SceneDb.Scenes.Free(worldScene);
            }
            if (model != null) DrawRecipe.Forget(model);
            DrawRecipe.Pump();
            DrawRecipe.Pump();
            MeshArena.FrameEdgeForCheck();
            SceneDb.Objects.TakeDirty();
            SceneDb.Parts.TakeDirty();
        }
    }

    /// <summary>Regression check for manually placed multi-plane water tiles popping in/out during camera moves:
    /// placeables whose water planes live under a <c>&lt;model&gt;a</c> keep-subtree retain nonzero
    /// <see cref="SceneDb.PartPos"/>/<see cref="SceneDb.PartRot"/>, so <see cref="SceneDb.PartCenter"/> is already
    /// in parent space. <see cref="VkFluidTryPartWorldSphere"/> must transform part-local
    /// <see cref="DrawRecipe.Centre"/> through <see cref="SceneDb.PartWorld"/> so the frustum sphere tracks the
    /// actual vertices instead of double-translating/rotating the tile off-screen.</summary>
    private static void CheckFluidUncollapsedWaterBounds(Checker check)
    {
        DbId worldScene = default, obj = default;
        Mdl.ModelDef? model = null;
        try
        {
            worldScene = SceneDb.Scenes.Alloc();
            SceneDb.SceneIsWorld[worldScene.Index] = true;

            var meshNE = new Mdl.MeshDef
            {
                Positions = [new(-5f, -5f, 0f), new(5f, -5f, 0f), new(5f, 5f, 0f), new(-5f, 5f, 0f)],
                Normals = [Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ],
                Indices = [0u, 1u, 2u, 0u, 2u, 3u],
                BMin = new(-5f, -5f, 0f),
                BMax = new(5f, 5f, 0f),
                Textures = ["", "", "", ""],
            };
            var meshSW = new Mdl.MeshDef
            {
                Positions = [new(1f, -2f, 0f), new(11f, -2f, 0f), new(11f, 8f, 0f), new(1f, 8f, 0f)],
                Normals = [Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ],
                Indices = [0u, 1u, 2u, 0u, 2u, 3u],
                BMin = new(1f, -2f, 0f),
                BMax = new(11f, 8f, 0f),
                Textures = ["", "", "", ""],
            };
            model = new Mdl.ModelDef
            {
                Name = "cxtest_fluid_placeable_water",
                ContentHash = 0xF101_DA44uL,
                Nodes =
                [
                    new Mdl.NodeDef { Name = "cxtest_fluid_placeable_water", Index = 0, Kind = Mdl.NodeKind.Dummy, Children = [1] },
                    new Mdl.NodeDef { Name = "cxtest_fluid_placeable_watera", Index = 1, Parent = 0, Kind = Mdl.NodeKind.Dummy, Children = [2, 3] },
                    new Mdl.NodeDef
                    {
                        Name = "plane_ne", Index = 2, Parent = 1, Kind = Mdl.NodeKind.TriMesh,
                        Position = new(15f, 15f, 1f), Orientation = Quaternion.Identity, Scale = 1f, Mesh = meshNE,
                    },
                    new Mdl.NodeDef
                    {
                        Name = "plane_sw", Index = 3, Parent = 1, Kind = Mdl.NodeKind.TriMesh,
                        Position = new(-15f, -15f, 1f), Orientation = Quaternion.CreateFromAxisAngle(Vector3.UnitZ, MathF.PI * 0.5f),
                        Scale = 1f, Mesh = meshSW,
                    },
                ],
            };

            obj = SceneDb.Objects.Alloc();
            int oi = obj.Index;
            DbFeed.InitObject(oi);
            SceneDb.ObjKindOf[oi] = ObjKind.Model;
            SceneDb.ObjModel[oi] = model;
            SceneDb.ObjScene[oi] = worldScene;
            SceneDb.ObjFlags[oi] = ObjFlag.Static;
            SceneDb.ObjPos[oi] = new(50f, 40f, 2f);
            SceneDb.ObjRot[oi] = Quaternion.CreateFromAxisAngle(Vector3.UnitZ, MathF.PI / 6f);
            SceneDb.ObjScale[oi] = 1.5f;
            SceneDb.ObjVisible[oi] = true;

            bool built = PartTree.BuildTile(obj, model, model.Name + "a");
            check.Expect(built, "uncollapsed multi-plane water placeable built part tree");
            if (!built) return;

            DbAnim.ComposeFor(obj);

            int first = SceneDb.ObjPartFirst[oi], count = SceneDb.ObjPartCount[oi];
            int pNE = -1, pSW = -1;
            for (int p = first; p < first + count; p++)
            {
                if (SceneDb.PartNode[p] == 2) pNE = p;
                else if (SceneDb.PartNode[p] == 3) pSW = p;
            }
            check.Expect(pNE >= 0 && pSW >= 0 && Vector3.Distance(SceneDb.PartPos[pNE], new(15f, 15f, 1f)) < 1e-4f,
                "keep-subtree water planes preserved nonzero PartPos without collapsing");
            if (pNE < 0 || pSW < 0) return;

            int recNE = DrawRecipe.Intern(model, 2, plan: false);
            int recSW = DrawRecipe.Intern(model, 3, plan: false);
            check.Expect(recNE >= 0 && recSW >= 0, "interned recipes for both uncollapsed water planes");
            if (recNE < 0 || recSW < 0) return;

            // Compute true world vertex centroids directly via PartWorld (matching cx_flwater_vs.glsl).
            static Vector3 MeshWorldCenter(Mdl.MeshDef m, in Matrix4x4 world, out float maxVertDist)
            {
                Vector3 lo = new(float.MaxValue), hi = new(float.MinValue);
                for (int i = 0; i < m.Positions.Length; i++)
                {
                    Vector3 wp = Vector3.Transform(m.Positions[i], world);
                    lo = Vector3.Min(lo, wp);
                    hi = Vector3.Max(hi, wp);
                }
                Vector3 c = (lo + hi) * 0.5f;
                maxVertDist = 0f;
                for (int i = 0; i < m.Positions.Length; i++)
                {
                    float d = Vector3.Distance(Vector3.Transform(m.Positions[i], world), c);
                    if (d > maxVertDist) maxVertDist = d;
                }
                return c;
            }

            Vector3 trueNE = MeshWorldCenter(meshNE, in SceneDb.PartWorld[pNE], out float vertRadNE);
            Vector3 trueSW = MeshWorldCenter(meshSW, in SceneDb.PartWorld[pSW], out float vertRadSW);

            // Confirm the parent-space PartCenter bug would have displaced the cull sphere far away from the real tile.
            Vector3 buggyNE = Vector3.Transform(SceneDb.PartCenter[pNE], SceneDb.PartWorld[pNE]);
            check.Expect(Vector3.Distance(buggyNE, trueNE) > 25f,
                "confirming fixture triggers >25m double-transform offset when using parent-space PartCenter");

            bool okNE = VkFluidTryPartWorldSphere(recNE, in SceneDb.PartWorld[pNE], out Vector3 cNE, out float rNE);
            bool okSW = VkFluidTryPartWorldSphere(recSW, in SceneDb.PartWorld[pSW], out Vector3 cSW, out float rSW);
            check.Expect(okNE && Vector3.Distance(cNE, trueNE) < 1e-3f && rNE + 1e-3f >= vertRadNE,
                "VkFluidTryPartWorldSphere matches exact world bounds for nonzero-PartPos water plane");
            check.Expect(okSW && Vector3.Distance(cSW, trueSW) < 1e-3f && rSW + 1e-3f >= vertRadSW,
                "VkFluidTryPartWorldSphere matches exact world bounds for rotated + local-offset water plane");

            // Frustum plane oriented from the displaced phantom point back toward the real tile:
            // plane passes just outside the true tile (keeping it visible) while excluding buggyNE.
            Vector3 dirToTrue = Vector3.Normalize(trueNE - buggyNE);
            Vector3 planePt = trueNE - dirToTrue * (rNE * 0.5f);
            Span<Vector4> planes = stackalloc Vector4[6];
            planes.Fill(new Vector4(0f, 0f, 1f, 1e6f));
            planes[0] = new Vector4(dirToTrue, -Vector3.Dot(dirToTrue, planePt));
            check.Expect(FluidSphereInFrustum(planes, cNE, rNE + FluidWaveCullMargin)
                      && !FluidSphereInFrustum(planes, buggyNE, rNE + FluidWaveCullMargin),
                "frustum culling keeps real uncollapsed water tile visible while rejecting double-transformed phantom");

            // Live transform update: moving the placeable immediately moves the draw-time world sphere.
            Vector3 shift = new(12f, -7f, 3f);
            SceneDb.ObjPos[oi] += shift;
            DbAnim.ComposeFor(obj);
            bool okMoved = VkFluidTryPartWorldSphere(recNE, in SceneDb.PartWorld[pNE], out Vector3 cMoved, out _);
            check.Expect(okMoved && Vector3.Distance(cMoved, cNE + shift) < 1e-3f,
                "VkFluidTryPartWorldSphere tracks live PartWorld moves without requiring a SubdivVbo rebuild");
        }
        finally
        {
            if (obj.Value != 0 && SceneDb.Objects.Valid(obj))
            {
                PartTree.Free(obj);
                SceneDb.Objects.Free(obj);
            }
            if (worldScene.Value != 0 && SceneDb.Scenes.Valid(worldScene))
            {
                SceneDb.SceneIsWorld[worldScene.Index] = false;
                SceneDb.Scenes.Free(worldScene);
            }
            if (model != null)
            {
                TileBuild.Forget(model);
                DrawRecipe.Forget(model);
            }
            DrawRecipe.Pump();
            DrawRecipe.Pump();
            MeshArena.FrameEdgeForCheck();
            SceneDb.Objects.TakeDirty();
            SceneDb.Parts.TakeDirty();
        }
    }
}
