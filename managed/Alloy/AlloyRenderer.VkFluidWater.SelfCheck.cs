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

            // 8. Re-enabling water.fluid clears session-latched failure flags so a toggle cycle can retry,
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
}
