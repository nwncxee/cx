using System;
using System.Collections.Generic;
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
        bool wasFluid = Water.Fluid.V, wasMaterials = Water.FluidMaterials.V;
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
            a0.NsReady = true;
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
                      && !a1.ObsCaptured && !a1.FlowSolved && !a1.NsReady && !a1.FftInitialized
                      && !a1.GroundWetReady && a1.UboBlockBytes == 0 && a1.UboFrame == 0
                      && a1.DripTailFrames == 0 && FluidWater.WaterBoxCount == 0 && !FluidWater.CameraUnderwaterActive,
                "PassRegistry.Global.Revoke resets all per-area fluid CPU/GPU state and UBO markers");

            // 3. Even advancing AreaClock alone (without calling VkFluidWaterReset) wipes _vkFluid.Area.
            _vkFluid.Area.Current.SubdivReady = true;
            _vkFluid.Area.Current.WaterBoxCount = 1;
            _vkFluid.Area.Current.GroundWetReady = true;
            _vkFluid.Area.Current.NsReady = true;
            _vkFluid.Area.Current.UboBlockBytes = 656;
            AreaClock.Advance();
            ref VkFluidArea a2 = ref _vkFluid.Area.Current;
            check.Expect(!a2.SubdivReady && a2.WaterBoxCount == 0 && !a2.GroundWetReady && !a2.NsReady && a2.UboBlockBytes == 0,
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
            _vkFluid.Area.Current.WaterTableVer = FluidWater.WaterTableVersion;
            _vkFluid.WaterBoxScratch = [box];
            _vkFluid.Area.Current.WaterBoxCount = 1;
            bool needSyncCached = VkFluidSyncCachedWaterBoxes(_vkFluid);
            check.Expect(!needSyncCached && FluidWater.WaterBoxCount == 1,
                "wet scene with ready subdiv re-syncs cached boxes without rebuilding");
            _vkFluid.Area.Current.WaterTableVer = FluidWater.WaterTableVersion - 1;
            check.Expect(VkFluidSyncCachedWaterBoxes(_vkFluid),
                "wet scene with stale WaterTableVer requests subdiv sync");
            _vkFluid.Area.Current.WaterTableVer = FluidWater.WaterTableVersion;
            _vkFluid.Area.Current.SubdivReady = false;
            bool needSyncFresh = VkFluidSyncCachedWaterBoxes(_vkFluid);
            check.Expect(needSyncFresh, "wet scene with SubdivReady=false requests subdiv sync");

            // 7. Subdiv geometry signature invariance, shared-mesh slot stamping, and draw-time visibility gating.
            CheckFluidSubdivStability(check);

            // 7b. Persistent count and subdivided-mesh cache hit/invalidation across SubdivSig rebuilds,
            //     edgeMm changes, MeshArena rangeSig changes, AreaClock advances, and VkFluidWaterReset.
            CheckFluidSubdivCache(check);

            // 8. Uncollapsed multi-plane water placeables (e.g. <model>a subtrees with nonzero PartPos/PartRot)
            //    must compute world bounding spheres from part-local DrawRecipe bounds, never double-transforming
            //    parent-space SceneDb.PartCenter through PartWorld.
            CheckFluidUncollapsedWaterBounds(check);

            // 9. Re-enabling water.fluid clears session-latched failure flags so a toggle cycle can retry,
            //    and Water.Fluid.Note surfaces the surface-shader refusal while latched.
            _vkFluid.WaterFailed = true;
            _vkFluid.FftFailed = true;
            _vkFluid.NsFailed = true;
            _vkFluid.SimFailed = true;
            _vkFluid.PartFailed = true;
            Water.Fluid.SetTransient(true);
            check.Expect(VkFluidWaterSurfaceFailed && !string.IsNullOrEmpty(Water.Fluid.Note?.Invoke()),
                "Water.Fluid.Note surfaces a latched fluid water surface shader failure");
            Water.Fluid.SetTransient(false);
            Water.FluidMaterials.SetTransient(false);
            VkFluidWaterOnToggle();
            check.Expect(VkFluidWaterSurfaceFailed && _vkFluid.FftFailed,
                "VkFluidWaterOnToggle while water.fluid and water.fluid_materials are off leaves latched failure flags intact");
            check.Expect(Water.FluidMaterials.Note?.Invoke() == null, "water.fluid_materials has no failure note while it is off");
            Water.FluidMaterials.SetTransient(true);
            check.Expect(!string.IsNullOrEmpty(Water.FluidMaterials.Note?.Invoke()),
                "water.fluid_materials surfaces the latched shader failure while water.fluid is off");
            Water.Fluid.SetTransient(true);
            VkFluidWaterOnToggle();
            check.Expect(!VkFluidWaterSurfaceFailed && !_vkFluid.FftFailed && !_vkFluid.NsFailed && !_vkFluid.SimFailed && !_vkFluid.PartFailed
                         && Water.Fluid.Note?.Invoke() == null,
                "re-enabling water.fluid clears latched failure flags and its warning note");

            // 10. Two-level waterline wall-segment cache (L1 upright local dedup + L2 per-area world segments)
            //     matches direct 3D mesh slicing bit-for-bit across recenters and clears cleanly on reset.
            CheckFluidWallSliceCache(check);
            CheckFluidHulls(check);

            // 11. Upright water-look panes leave the fluid path and keep stock water; ownership survives a reset.
            CheckFluidUprightRelease(check);

            // 12. Bobbing static placeables update cull boxes without thrashing StaticBoxGen / StaticBatchGen.
            CheckStaticBobbingBoxGen(check);

            // 13. Lazy reclassification into Water invalidates ObsStaticCands via StaticKeyGen/WaterOwnClock
            //     and keeps fluid-owned water slots in s.WaterDep regardless of blend destination.
            CheckFluidObsStaticCandReclass(check);
        }
        finally
        {
            _vkFluid = keepFluid;
            _clsStart[waterCls] = keepStart;
            _clsEnd[waterCls] = keepEnd;
            Water.Enabled.SetTransient(wasEnabled);
            Water.Fluid.SetTransient(wasFluid);
            Water.FluidMaterials.SetTransient(wasMaterials);
            Water.WetLens.SetTransient(wasWetLens);
            FluidWater.Reset();
        }
        log.Info(check.Ok ? "AlloyRenderer.SelfCheckFluidWaterReset: passed" : "AlloyRenderer.SelfCheckFluidWaterReset: FAILED");
    }

    /// <summary>Regression check for upright water-look panes drawn as fluid waterfalls (the portal "Doors" node of
    /// <c>dag_prtlgrn</c>, a sloped frustum whose txi names <c>bumpyshinytexture</c>, so it classes as water): a slot
    /// with no horizontal triangle in world space and no waterfall match is released to stock water, and a
    /// <see cref="FluidWater.Reset"/> under cached runs republishes ownership so nothing draws twice. Oracles:
    /// hand-written triangles with known normals, <see cref="Matrix4x4.CreateRotationX"/>, and hand-listed run orders.</summary>
    private static void CheckFluidUprightRelease(Checker check)
    {
        // One face of the portal: sloped 63 degrees, normal (0, -0.894, 0.447), as in the shipped model.
        float[] pane =
        [
            1.64f, -1.64f, 0f,     0f, -0.894f, 0.447f,  0f, 0f,
            -0.515f, -0.515f, 2.25f, 0f, -0.894f, 0.447f,  0f, 1f,
            -1.64f, -1.64f, 0f,    0f, -0.894f, 0.447f,  1f, 0f,
        ];
        float[] pool =
        [
            0f, 0f, 0f,   0f, 0f, 1f,  0f, 0f,
            10f, 0f, 0f,  0f, 0f, 1f,  1f, 0f,
            0f, 10f, 0f,  0f, 0f, 1f,  0f, 1f,
        ];
        ushort[] tri = [0, 1, 2];
        Matrix4x4 placed = Matrix4x4.CreateTranslation(120f, 40f, 3f);
        Matrix4x4 tipped = Matrix4x4.CreateRotationX(MathF.PI * 0.5f);
        check.Expect(RustHost.FluidWaterMeshUprightOnly(pane, 8, 3, tri, in placed)
                  && !RustHost.FluidWaterMeshUprightOnly(pool, 8, 3, tri, in placed)
                  && RustHost.FluidWaterMeshUprightOnly(pool, 8, 3, tri, in tipped)
                  && !RustHost.FluidWaterMeshUprightOnly(pane, 4, 3, tri, in placed),
            "the portal pane is upright-only and a pool is not, judged after the part's rotation; a bad stride keeps fluid ownership");

        SubdivRun[] runs =
        [
            new SubdivRun { Slot = 10, VertCount = 6 },
            new SubdivRun { Slot = 11, VertCount = 6, Upright = true },
            new SubdivRun { Slot = 12, VertCount = 6, Upright = true, IsWaterfall = true },
            new SubdivRun { Slot = 13, VertCount = 6, Upright = true },
            new SubdivRun { Slot = 14, VertCount = 6 },
        ];
        var matched = new Dictionary<int, int> { [13] = 0 };
        int kept = VkFluidReleaseUprightRuns(runs, runs.Length, matched);
        check.Expect(kept == 4 && runs[0].Slot == 10 && runs[1].Slot == 12 && runs[2].Slot == 13 && runs[3].Slot == 14
                  && runs[4].Slot == 0 && runs[4].VertCount == 0,
            $"only the unmatched upright run (slot 11) leaves the fluid path, in order (kept={kept})");

        VkFluidWaterState keep = _vkFluid;
        try
        {
            _vkFluid = new VkFluidWaterState { OwnedSlotScratch = [200, 0] };
            _vkFluid.Area.Current.OwnedSlotCount = 1;
            FluidWater.Reset();
            bool droppedByReset = !FluidWater.IsFluidOwnedSlot(200);
            VkFluidRepublishOwnedSlots(_vkFluid);
            check.Expect(droppedByReset && FluidWater.IsFluidOwnedSlot(200) && !FluidWater.IsFluidOwnedSlot(0)
                      && FluidWater.FluidOwnedCount == 1,
                "a FluidWater reset under cached runs republishes the owned slots, so stock water does not draw them too");
        }
        finally
        {
            _vkFluid = keep;
            FluidWater.ClearFluidOwned();
        }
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
        bool keepFluid = Water.Fluid.V;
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

            Water.Fluid.SetTransient(false);
            VkFluidComputeSubdivGeomSig(st, out int nStock);
            check.Expect(nStock == 0 && !VkFluidAnyMaterialAsks(),
                $"with water.fluid off, water whose material does not ask for the simulation stays stock (got {nStock})");
            Water.Fluid.SetTransient(true);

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

            // A captured fall asks for the water step while it or its spray is in view, never from behind the camera.
            st.SubdivRuns = [new SubdivRun { Slot = slotA, VertCount = 6, IsWaterfall = true }];
            ref VkFluidArea fallArea = ref st.Area.Current;
            (fallArea.SubdivRunCount, fallArea.WaterfallRunCount) = (1, 1);
            bool FallFrom(float x, int face) => VkFluidFallInView(st, WorldDepth.Fold(EnvProbe.FaceVpAt(new Vector3(x, 0f, 0f), face, 200f)));
            check.Expect(FallFrom(-60f, 0) && !FallFrom(-60f, 1), "a waterfall 60 m ahead is in view, and behind the camera it is not");
            check.Expect(FallFrom(-FluidFallSprayMargin, 1), "a waterfall just behind the camera still counts: its spray reaches the view");
            SceneDb.ObjVisible[objA.Index] = false;
            check.Expect(!FallFrom(-60f, 0), "a hidden waterfall is not in view");
            SceneDb.ObjVisible[objA.Index] = true;
            (fallArea.SubdivRunCount, fallArea.WaterfallRunCount) = (0, 0);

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
            Water.Fluid.SetTransient(keepFluid);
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

    /// <summary>Regression check for the persistent fluid-water subdivision count and mesh caches: streaming a new
    /// water tile mid-play must hit both caches for unchanged meshes (zero redundant Rust subdivision), while
    /// <c>edgeMm</c> changes, <c>MeshArena</c> tenant signature changes, <see cref="AreaClock.Advance"/>, and
    /// <see cref="VkFluidWaterReset"/> invalidate cleanly.</summary>
    private static void CheckFluidSubdivCache(Checker check)
    {
        Mdl.ModelDef? model = null;
        try
        {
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
                Name = "cx_fluid_subdiv_cache_check",
                ContentHash = 0xF101_CA01uL,
                Nodes =
                [
                    new Mdl.NodeDef { Name = "root", Index = 0, Kind = Mdl.NodeKind.Dummy },
                    new Mdl.NodeDef { Name = "water", Index = 1, Parent = 0, Kind = Mdl.NodeKind.TriMesh, Mesh = mesh },
                ],
            };
            int recipe = DrawRecipe.Intern(model, 1, plan: false);
            int range = recipe >= 0 ? DrawRecipe.Range(recipe) : -1;
            ulong rangeSig = range > 0 ? MeshArena.SigOf(range) : 0;
            check.Expect(range > 0 && rangeSig != 0,
                "fluid subdiv cache fixture interned a live MeshArena range with a nonzero tenant signature");
            if (range <= 0 || rangeSig == 0) return;

            var st = new VkFluidWaterState();
            int lastRange = -1, stride = 0, vc = 0, ic = 0;
            ulong lastSig = 0;
            const uint scaleMm = 1000u, edgeA = 2500u, edgeB = 5000u;

            // 1. Count cache: miss then hit across repeated rebuilds for the same (range, rangeSig, scaleMm, edgeMm).
            uint c0 = VkFluidGetOrCountSubdiv(st, range, rangeSig, scaleMm, edgeA,
                ref lastRange, ref lastSig, ref stride, ref vc, ref ic, out bool hit0);
            uint c1 = VkFluidGetOrCountSubdiv(st, range, rangeSig, scaleMm, edgeA,
                ref lastRange, ref lastSig, ref stride, ref vc, ref ic, out bool hit1);
            check.Expect(!hit0 && hit1 && c0 > 6u && c1 == c0,
                $"SubdivCountCache misses first then hits identically across rebuilds (got c0={c0}, c1={c1}, hit0={hit0}, hit1={hit1})");

            // 2. Mesh cache: miss then hit for a different slot; stamped vertices must match fresh Rust output bit-for-bit.
            st.SubdivVerts = new CxFluidWaterVert[c0 * 2];
            int w0 = VkFluidEmitOrStampSubdivSlot(st, range, rangeSig, scaleMm, edgeA, slot: 11, firstVert: 0, avail: (int)c0,
                ref lastRange, ref lastSig, ref stride, ref vc, ref ic, out bool mHit0);
            int w1 = VkFluidEmitOrStampSubdivSlot(st, range, rangeSig, scaleMm, edgeA, slot: 27, firstVert: w0, avail: (int)c0,
                ref lastRange, ref lastSig, ref stride, ref vc, ref ic, out bool mHit1);
            bool stampedExact = !mHit0 && mHit1 && w0 == (int)c0 && w1 == w0 && st.SubdivMeshCacheVerts == w0;
            for (int i = 0; stampedExact && i < w0; i++)
            {
                ref readonly CxFluidWaterVert a = ref st.SubdivVerts[i];
                ref readonly CxFluidWaterVert b = ref st.SubdivVerts[w0 + i];
                stampedExact = a.Px == b.Px && a.Py == b.Py && a.Pz == b.Pz
                            && a.U == b.U && a.V == b.V
                            && a.Nx == b.Nx && a.Ny == b.Ny && a.Nz == b.Nz
                            && a.DrawSlot == 11f && b.DrawSlot == 27f;
            }
            check.Expect(stampedExact,
                "SubdivMeshCache serves unchanged water meshes across rebuilds and stamps the caller's DrawSlot bit-for-bit");

            // 3. Tenant signature change (MeshArena range recycled) must miss both caches rather than returning stale geometry.
            ulong recycledSig = rangeSig ^ 0x0001_0000_0000_0000uL;
            uint cRecycled = VkFluidGetOrCountSubdiv(st, range, recycledSig, scaleMm, edgeA,
                ref lastRange, ref lastSig, ref stride, ref vc, ref ic, out bool hitRecycledCount);
            int wRecycled = VkFluidEmitOrStampSubdivSlot(st, range, recycledSig, scaleMm, edgeA, slot: 31, firstVert: 0, avail: (int)c0,
                ref lastRange, ref lastSig, ref stride, ref vc, ref ic, out bool hitRecycledMesh);
            check.Expect(!hitRecycledCount && !hitRecycledMesh && cRecycled == c0 && wRecycled == w0,
                "changing MeshArena tenant signature misses both SubdivCountCache and SubdivMeshCache");

            // 4. Changing uniform edgeMm clears stale-edge entries from SubdivMeshCache while keeping count cache entries.
            uint cB = VkFluidGetOrCountSubdiv(st, range, rangeSig, scaleMm, edgeB,
                ref lastRange, ref lastSig, ref stride, ref vc, ref ic, out bool hitCountB);
            int wB = VkFluidEmitOrStampSubdivSlot(st, range, rangeSig, scaleMm, edgeB, slot: 11, firstVert: 0, avail: (int)c0,
                ref lastRange, ref lastSig, ref stride, ref vc, ref ic, out bool hitMeshB);
            check.Expect(!hitCountB && !hitMeshB && cB > 0u && cB < c0 && wB == (int)cB
                         && st.SubdivMeshCacheEdgeMm == edgeB && st.SubdivMeshCache.Count == 1 && st.SubdivMeshCacheVerts == wB,
                $"changing uniform edgeMm evicts old-edge SubdivMeshCache entries (got cB={cB}, wB={wB}, entries={st.SubdivMeshCache.Count})");

            // 5. AreaClock.Advance automatically invalidates both caches on next access.
            AreaClock.Advance();
            uint cAfterEpoch = VkFluidGetOrCountSubdiv(st, range, rangeSig, scaleMm, edgeB,
                ref lastRange, ref lastSig, ref stride, ref vc, ref ic, out bool hitAfterEpoch);
            check.Expect(!hitAfterEpoch && cAfterEpoch == cB && st.SubdivMeshCache.Count == 0 && st.SubdivMeshCacheVerts == 0,
                "AreaClock.Advance automatically invalidates both SubdivCountCache and SubdivMeshCache");

            // 6. VkFluidWaterReset clears the live _vkFluid caches immediately.
            VkFluidWaterState prev = _vkFluid;
            try
            {
                _vkFluid = st;
                int wBeforeReset = VkFluidEmitOrStampSubdivSlot(st, range, rangeSig, scaleMm, edgeB, slot: 11, firstVert: 0, avail: (int)c0,
                    ref lastRange, ref lastSig, ref stride, ref vc, ref ic, out _);
                check.Expect(wBeforeReset == (int)cB && st.SubdivCountCache.Count > 0 && st.SubdivMeshCache.Count > 0,
                    "live _vkFluid holds populated subdiv caches ahead of VkFluidWaterReset");
                VkFluidWaterReset();
                check.Expect(st.SubdivCountCache.Count == 0 && st.SubdivMeshCache.Count == 0 && st.SubdivMeshCacheVerts == 0,
                    "VkFluidWaterReset clears both persistent subdiv caches");
            }
            finally { _vkFluid = prev; }
        }
        finally
        {
            if (model != null) DrawRecipe.Forget(model);
            DrawRecipe.Pump();
            DrawRecipe.Pump();
            MeshArena.FrameEdgeForCheck();
        }
    }

    /// <summary>Off-device regression check for the two-level waterline wall-segment cache: two upright static
    /// wall instances sharing one mesh range deduplicate into a single L1 local slice, populate L2 per-part world
    /// segments reused across obstacle clipmap recenters, match direct 3D slicing bit-for-bit, and clear on reset.</summary>
    private static void CheckFluidWallSliceCache(Checker check)
    {
        DbId worldScene = default, objA = default, objB = default, partA = default, partB = default;
        Mdl.ModelDef? model = null;
        int slotA = -1, slotB = -1;
        try
        {
            worldScene = SceneDb.Scenes.Alloc();
            SceneDb.SceneIsWorld[worldScene.Index] = true;

            var wallMesh = new Mdl.MeshDef
            {
                Positions = [new(2f, 2f, -1f), new(2f, 10f, -1f), new(2f, 10f, 2f), new(2f, 2f, 2f)],
                Normals = [Vector3.UnitX, Vector3.UnitX, Vector3.UnitX, Vector3.UnitX],
                Indices = [0u, 1u, 2u, 0u, 2u, 3u],
                BMin = new(2f, 2f, -1f),
                BMax = new(2f, 10f, 2f),
                Textures = ["", "", "", ""],
            };
            model = new Mdl.ModelDef
            {
                Name = "cx_fluid_wall_cache_check",
                ContentHash = 0xF101_CA5EuL,
                Nodes =
                [
                    new Mdl.NodeDef { Name = "root", Index = 0, Kind = Mdl.NodeKind.Dummy },
                    new Mdl.NodeDef { Name = "wall", Index = 1, Parent = 0, Kind = Mdl.NodeKind.TriMesh, Mesh = wallMesh },
                ],
            };
            int recipe = DrawRecipe.Intern(model, 1, plan: false);
            int range = recipe >= 0 ? DrawRecipe.Range(recipe) : -1;
            check.Expect(recipe >= 0 && range > 0, "wall cache fixture interned a resident MeshArena range");
            if (recipe < 0 || range <= 0) return;

            int SeatWall(out DbId obj, out DbId part, Matrix4x4 world)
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

            Matrix4x4 worldA = Matrix4x4.Identity;
            Matrix4x4 worldB = Matrix4x4.CreateTranslation(6f, 0f, 0f);
            slotA = SeatWall(out objA, out partA, worldA);
            slotB = SeatWall(out objB, out partB, worldB);
            check.Expect(slotA >= 0 && slotB >= 0, "seated two upright static wall instances sharing one range");
            if (slotA < 0 || slotB < 0) return;

            var st = new VkFluidWaterState
            {
                WaterBoxScratch = [new FluidWaterBox { MinX = 0f, MaxX = 24f, MinY = 0f, MaxY = 24f, WaterZ = 0f }],
                ObsSlotList = [slotA, slotB],
                ObsSliceEligible = [1, 1],
                ObsStaticRigid = [1, 1],
            };
            st.Area.Current.WaterBoxCount = 1;
            st.Area.Current.SubdivSig = 0xABCDul;

            // First capture: cold build populates L1 (1 shared local slice) and L2 (2 world part slices).
            VkFluidPrepareWallSlice(st, 2, 0f, 0f, 16f, 64, useBudget: false, out bool done0);
            int worldUsed0 = st.Area.Current.WorldSegUsed;
            check.Expect(done0 && st.LocalSegMap.Count == 1 && st.WorldPartMap.Count == 2 && worldUsed0 > 0,
                $"two shared upright walls dedup to 1 L1 local slice and 2 L2 world slices (L1={st.LocalSegMap.Count}, L2={st.WorldPartMap.Count}, segs={worldUsed0})");

            // Reference direct Rust slice at window (0, 0) and recentered window (2, 0) must match bit-for-bit.
            float[] mVerts = [];
            ushort[] mIdx = [];
            bool copied = MeshArena.CopyRangeMirror(range, ref mVerts, out int sf, out int vc, ref mIdx, out int ic,
                                                    coarsestLod: true, positionsOnly: true);
            check.Expect(copied && sf == 3 && vc == 4 && ic == 6,
                "MeshArena.CopyRangeMirror(positionsOnly: true) copies exact 3-float wall positions");
            CxFluidWaterSliceBand[] refBand = [new CxFluidWaterSliceBand { MinX = 0f, MaxX = 24f, MinY = 0f, MaxY = 24f, WaterZ = 0f }];
            byte[] refMask = new byte[64 * 64];
            RustHost.FluidWaterSliceMesh(mVerts.AsSpan(0, vc * sf), sf, vc, mIdx.AsSpan(0, ic), in worldA, refBand, 0f, 0f, 16f, 64, refMask);
            RustHost.FluidWaterSliceMesh(mVerts.AsSpan(0, vc * sf), sf, vc, mIdx.AsSpan(0, ic), in worldB, refBand, 0f, 0f, 16f, 64, refMask);
            check.Expect(st.WallSliceBytes.AsSpan().SequenceEqual(refMask),
                "cached wall slice output matches direct RustHost.FluidWaterSliceMesh bit-for-bit on cold build");

            // Recenter to (2, 0): 100% L2 hit (pool sizes unchanged) and bit-for-bit match at shifted origin.
            VkFluidPrepareWallSlice(st, 2, 2f, 0f, 16f, 64, useBudget: true, out bool done1);
            Array.Clear(refMask);
            RustHost.FluidWaterSliceMesh(mVerts.AsSpan(0, vc * sf), sf, vc, mIdx.AsSpan(0, ic), in worldA, refBand, 2f, 0f, 16f, 64, refMask);
            RustHost.FluidWaterSliceMesh(mVerts.AsSpan(0, vc * sf), sf, vc, mIdx.AsSpan(0, ic), in worldB, refBand, 2f, 0f, 16f, 64, refMask);
            check.Expect(done1 && st.Area.Current.WorldSegUsed == worldUsed0 && st.WallSliceBytes.AsSpan().SequenceEqual(refMask),
                "recenter reuses L2 world segments with zero new extraction and matches direct slice bit-for-bit");

            // Reset clears L1, L2, and pool cursors cleanly; AreaClock.Advance also invalidates caches structurally.
            VkFluidClearWallCaches(st);
            check.Expect(st.LocalSegMap.Count == 0 && st.WorldPartMap.Count == 0
                         && st.Area.Current.LocalSegUsed == 0 && st.Area.Current.WorldSegUsed == 0
                         && st.Area.Current.WallCacheSig == 0,
                "VkFluidClearWallCaches wipes L1/L2 segment maps and pool cursors");

            VkFluidPrepareWallSlice(st, 2, 0f, 0f, 16f, 64, useBudget: false, out _);
            AreaClock.Advance();
            st.Area.Current.WaterBoxCount = 0;
            VkFluidPrepareWallSlice(st, 0, 0f, 0f, 16f, 64, useBudget: false, out _);
            check.Expect(st.LocalSegMap.Count == 0 && st.WorldPartMap.Count == 0 && st.Area.Current.WorldSegUsed == 0,
                "AreaClock.Advance structurally invalidates and clears L1/L2 wall-segment caches on next area");
        }
        finally
        {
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

    /// <summary>Regression check verifying that a bobbing <c>ObjFlag.Static | ObjFlag.Placeable</c> slot updates
    /// <c>_oBox</c>/<c>_dBox</c> inside <see cref="DbWriteWorldBox"/> without incrementing <see cref="StaticBoxGen"/>
    /// or <c>_staticBox.BatchGen</c>, while a stationary static move still increments <see cref="StaticBoxGen"/>.</summary>
    private static void CheckStaticBobbingBoxGen(Checker check)
    {
        DbId worldScene = default, boat = default, part = default;
        Mdl.ModelDef? model = null;
        int slot = -1;
        int keepBoxGen = StaticBoxGen, keepBatchGen = _staticBox.BatchGen;
        Box keepOBox = default;
        CullBox keepDBox = default;
        DbList? prevList = null;
        bool wasEnabled = Water.Enabled.V, wasFluid = Water.Fluid.V;
        try
        {
            worldScene = SceneDb.Scenes.Alloc();
            boat = SceneDb.Objects.Alloc();
            part = SceneDb.Parts.Alloc();
            if (worldScene.IsNull || boat.IsNull || part.IsNull)
            {
                check.Expect(false, "allocated temporary SceneDb objects for static bobbing box-gen check");
                return;
            }
            int sci = worldScene.Index, oi = boat.Index, pi = part.Index;
            SceneDb.SceneIsWorld[sci] = true;
            prevList = SceneDb.SceneObjects[sci];
            var list = new DbList();
            list.Add(boat);
            SceneDb.SceneObjects[sci] = list;

            var mesh = new Mdl.MeshDef
            {
                Positions = [new(-2f, -1f, -0.5f), new(2f, -1f, -0.5f), new(2f, 1f, 0.5f), new(-2f, 1f, 0.5f)],
                Normals = [Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ],
                Indices = [0u, 1u, 2u, 0u, 2u, 3u],
                BMin = new(-2f, -1f, -0.5f),
                BMax = new(2f, 1f, 0.5f),
                Textures = ["", "", "", ""],
            };
            model = new Mdl.ModelDef
            {
                Name = "plc_boat01",
                ContentHash = 0xB0A7_B0B1uL,
                Nodes =
                [
                    new Mdl.NodeDef { Name = "root", Index = 0, Kind = Mdl.NodeKind.Dummy },
                    new Mdl.NodeDef { Name = "hull", Index = 1, Parent = 0, Kind = Mdl.NodeKind.TriMesh, Mesh = mesh },
                ],
            };
            int recipe = DrawRecipe.Intern(model, 1, plan: false);
            check.Expect(recipe >= 0 && DrawRecipe.Range(recipe) > 0,
                "static bobbing box-gen fixture interned a recipe with a resident MeshArena range");
            if (recipe < 0 || DrawRecipe.Range(recipe) <= 0) return;

            DbFeed.InitObject(oi);
            DbFeed.InitPart(pi);
            SceneDb.ObjKindOf[oi] = ObjKind.Model;
            SceneDb.ObjModel[oi] = model;
            SceneDb.ObjScene[oi] = worldScene;
            SceneDb.ObjFlags[oi] = ObjFlag.Placeable | ObjFlag.Static;
            SceneDb.ObjRunRoot[oi] = boat;
            SceneDb.ObjScale[oi] = 1f;
            SceneDb.ObjVisible[oi] = true;
            SceneDb.ObjWorld[oi] = Matrix4x4.CreateTranslation(10f, 10f, 2.0f);
            SceneDb.HitObjBMin[oi] = new Vector3(8f, 9f, 1.5f);
            SceneDb.HitObjBMax[oi] = new Vector3(12f, 11f, 2.5f);
            SceneDb.ObjPartFirst[oi] = pi;
            SceneDb.ObjPartCount[oi] = 1;
            SceneDb.PartObj[pi] = boat;
            SceneDb.PartModel[pi] = model;
            SceneDb.PartNode[pi] = 1;
            SceneDb.PartWorld[pi] = SceneDb.ObjWorld[oi];
            SceneDb.PartEnabled[pi] = true;
            SceneDb.PartMerged[pi] = false;
            SceneDb.PartFade[pi] = 1f;
            SceneDb.PartAlpha[pi] = 1f;
            DrawRecipe.Assign(pi, recipe);
            slot = DbSeat(pi, recipe);
            if (slot < 0)
            {
                check.Expect(false, "seated static boat slot for box-gen check");
                return;
            }
            keepOBox = _oBox[slot];
            keepDBox = _dBox[slot];

            // Stationary static move past StaticBoxEps MUST increment StaticBoxGen.
            FluidWater.Reset();
            int gen0 = StaticBoxGen;
            Matrix4x4 m0 = Matrix4x4.CreateTranslation(10f, 10f, 2.0f);
            Matrix4x4 m1 = Matrix4x4.CreateTranslation(10f, 10f, 2.25f);
            DbWriteWorldBox(slot, recipe, in m0);
            int genAfterSeed = StaticBoxGen;
            DbWriteWorldBox(slot, recipe, in m1);
            check.Expect(StaticBoxGen == genAfterSeed + 1,
                $"stationary static placeable move increments StaticBoxGen ({genAfterSeed} -> {StaticBoxGen}, start={gen0})");

            // Activate buoyancy on the static boat and verify DbWriteWorldBox updates _oBox without bumping StaticBoxGen.
            Water.Enabled.SetTransient(true);
            Water.Fluid.SetTransient(true);
            byte[] buoy2da = System.Text.Encoding.UTF8.GetBytes(
                "2DA V2.0\r\nDEFAULT: ****\r\n   Label ModelName CxBuoyancy\r\n0  Boat  plc_boat01  1.5\r\n");
            FluidWater.LoadBuoyancyTableForTest(buoy2da);
            ReadOnlySpan<FluidWaterBox> boxes = [new FluidWaterBox { MinX = 0f, MaxX = 20f, MinY = 0f, MaxY = 20f, WaterZ = 2.0f }];
            FluidWater.SetWaterBoxes(boxes);
            FluidWater.Frame(worldScene, 900, new Vector3(10f, 10f, 2.0f), Vector2.Zero, 0f, 0.016f);
            ReadOnlySpan<DbId> ids = [boat];
            ReadOnlySpan<Vector4> wave = [new Vector4(0.30f, 0.10f, -0.10f, 0.9f)];
            FluidWater.ApplyBuoyancySamples(ids, wave);
            for (int f = 0; f < 30; f++)
                FluidWater.Frame(worldScene, 901 + f, new Vector3(10f, 10f, 2.0f), Vector2.Zero, 0f, 0.016f);
            check.Expect(FluidWater.IsObjectBobbing(oi), "static boat fixture is actively bobbing");

            int genBob0 = StaticBoxGen, batchBob0 = _staticBox.BatchGen;
            Matrix4x4 m2 = Matrix4x4.CreateTranslation(10f, 10f, 2.50f);
            DbWriteWorldBox(slot, recipe, in m2);
            check.Expect(StaticBoxGen == genBob0 && _staticBox.BatchGen == batchBob0
                      && MathF.Abs(_oBox[slot].Min.Z - 2.0f) < 1e-3f
                      && MathF.Abs(_oBox[slot].Max.Z - 3.0f) < 1e-3f,
                $"bobbing static placeable updates _oBox without bumping StaticBoxGen/BatchGen (gen={genBob0}->{StaticBoxGen}, batch={batchBob0}->{_staticBox.BatchGen}, z={_oBox[slot].Min.Z:F2}..{_oBox[slot].Max.Z:F2})");
        }
        finally
        {
            Water.Enabled.SetTransient(wasEnabled);
            Water.Fluid.SetTransient(wasFluid);
            FluidWater.Reset();
            if (slot >= 0)
            {
                _oBox[slot] = keepOBox;
                _dBox[slot] = keepDBox;
            }
            StaticBoxGen = keepBoxGen;
            _staticBox.BatchGen = keepBatchGen;
            if (part.Value != 0 && SceneDb.Parts.Valid(part))
            {
                DrawRecipe.Assign(part.Index, -1);
                DbRelease(part.Index);
                SceneDb.Parts.Free(part);
            }
            if (boat.Value != 0 && SceneDb.Objects.Valid(boat))
            {
                SceneDb.ObjVisible[boat.Index] = false;
                SceneDb.ObjFlags[boat.Index] = ObjFlag.None;
                SceneDb.ObjKindOf[boat.Index] = ObjKind.Free;
                SceneDb.ObjScene[boat.Index] = default;
                SceneDb.ObjRunRoot[boat.Index] = default;
                SceneDb.Objects.Free(boat);
            }
            if (worldScene.Value != 0 && SceneDb.Scenes.Valid(worldScene))
            {
                SceneDb.SceneObjects[worldScene.Index] = prevList;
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

    /// <summary>Regression check verifying that reclassifying a static mesh into <see cref="AlloyClass.Water"/>
    /// (bumping <c>_orderSort.StaticKeyGen</c> and <see cref="FluidWater.WaterOwnClock"/> without moving
    /// <see cref="StaticDbSetGen"/> or <see cref="StaticBoxGen"/>) rebuilds <c>ObsStaticCands</c> so the mesh
    /// leaves <c>SolidDep</c> and enters <c>WaterDep</c>, and that fluid-owned water slots stay eligible in
    /// <c>WaterDep</c> even when <c>_oDst</c> is additive (<see cref="Issue.AuroraOne"/>).</summary>
    private static void CheckFluidObsStaticCandReclass(Checker check)
    {
        int opaqueCls = (int)AlloyClass.Opaque;
        int cutoutCls = (int)AlloyClass.Cutout;
        int waterCls = (int)AlloyClass.Water;
        int keepOStart = _clsStart[opaqueCls], keepOEnd = _clsEnd[opaqueCls];
        int keepCStart = _clsStart[cutoutCls], keepCEnd = _clsEnd[cutoutCls];
        int keepWStart = _clsStart[waterCls], keepWEnd = _clsEnd[waterCls];
        int keepOrder0 = _order[0];
        int keepKeyGen = _orderSort.StaticKeyGen;
        int keepStaticDbSetGen = StaticDbSetGen;
        int keepStaticBoxGen = StaticBoxGen;
        DbId worldScene = default, obj = default, part = default;
        Mdl.ModelDef? model = null;
        int slot = -1;
        byte keepSlotCls = 0, keepSlotDst = 0;
        try
        {
            worldScene = SceneDb.Scenes.Alloc();
            obj = SceneDb.Objects.Alloc();
            part = SceneDb.Parts.Alloc();
            if (worldScene.IsNull || obj.IsNull || part.IsNull)
            {
                check.Expect(false, "allocated temporary SceneDb records for ObsStaticCands reclass check");
                return;
            }
            int sci = worldScene.Index, oi = obj.Index, pi = part.Index;
            SceneDb.SceneIsWorld[sci] = true;
            var mesh = new Mdl.MeshDef
            {
                // Include a vertical edge skirt so IsSheet() is false and RecipeFlag.Wash does not skip
                // the mesh during Phase 1 (Opaque), matching real water meshes with lips/curtains.
                Positions = [new(0f, 0f, 0f), new(320f, 0f, 0f), new(320f, 320f, 0f), new(0f, 320f, 0f), new(0f, 0f, -1f), new(320f, 0f, -1f)],
                Normals = [Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ, -Vector3.UnitY, -Vector3.UnitY],
                Indices = [0u, 1u, 2u, 0u, 2u, 3u, 0u, 4u, 5u, 0u, 5u, 1u],
                BMin = new(0f, 0f, -1f),
                BMax = new(320f, 320f, 0f),
                Textures = ["", "", "", ""],
            };
            model = new Mdl.ModelDef
            {
                Name = "cx_fluid_obs_reclass_check",
                ContentHash = 0x0B5C_A4D1uL,
                Nodes =
                [
                    new Mdl.NodeDef { Name = "root", Index = 0, Kind = Mdl.NodeKind.Dummy },
                    new Mdl.NodeDef { Name = "sea", Index = 1, Parent = 0, Kind = Mdl.NodeKind.TriMesh, Mesh = mesh },
                ],
            };
            int recipe = DrawRecipe.Intern(model, 1, plan: false);
            check.Expect(recipe >= 0 && DrawRecipe.Range(recipe) > 0,
                "ObsStaticCands reclass fixture interned a resident MeshArena range");
            if (recipe < 0 || DrawRecipe.Range(recipe) <= 0) return;

            DbFeed.InitObject(oi);
            DbFeed.InitPart(pi);
            SceneDb.ObjKindOf[oi] = ObjKind.Model;
            SceneDb.ObjModel[oi] = model;
            SceneDb.ObjScene[oi] = worldScene;
            SceneDb.ObjFlags[oi] = ObjFlag.Static;
            SceneDb.ObjWorld[oi] = Matrix4x4.Identity;
            SceneDb.ObjTint[oi] = Vector4.One;
            SceneDb.ObjVisible[oi] = true;
            SceneDb.ObjPartFirst[oi] = pi;
            SceneDb.ObjPartCount[oi] = 1;
            SceneDb.PartObj[pi] = obj;
            SceneDb.PartModel[pi] = model;
            SceneDb.PartNode[pi] = 1;
            SceneDb.PartWorld[pi] = Matrix4x4.Identity;
            SceneDb.PartEnabled[pi] = true;
            SceneDb.PartMerged[pi] = false;
            SceneDb.PartFade[pi] = 1f;
            SceneDb.PartAlpha[pi] = 1f;
            DrawRecipe.Assign(pi, recipe);
            slot = DbSeat(pi, recipe);
            if (slot < 0)
            {
                check.Expect(false, "seated static water quad for ObsStaticCands reclass check");
                return;
            }
            keepSlotCls = _oCls[slot];
            keepSlotDst = _oDst[slot];
            _gate[slot].RecEnroll = _gate[slot].EnrollGen;

            // Phase 1: initially classified as Opaque (before lazy .txi arrives).
            var st = new VkFluidWaterState();
            _oCls[slot] = (byte)AlloyClass.Opaque;
            _order[0] = slot;
            _clsStart[opaqueCls] = 0; _clsEnd[opaqueCls] = 1;
            _clsStart[cutoutCls] = 1; _clsEnd[cutoutCls] = 1;
            _clsStart[waterCls] = 1; _clsEnd[waterCls] = 1;
            FluidWater.ClearFluidOwned();
            VkFluidEnsureObsStaticCands(st);
            ref VkFluidArea a = ref st.Area.Current;
            bool inOpaque0 = a.ObsCandOpaqueEnd == 1 && st.ObsStaticCands[0].Slot == slot;
            bool inWater0 = a.ObsCandWaterEnd > a.ObsCandCutoutEnd;
            check.Expect(inOpaque0 && !inWater0,
                $"initial Opaque slot files in ObsStaticCands opaque slice only (opaqueEnd={a.ObsCandOpaqueEnd}, waterEnd={a.ObsCandWaterEnd})");

            // Phase 2: reclassified to Water and marked fluid-owned with additive dst; StaticDbSetGen and StaticBoxGen stay unchanged.
            int genBefore = StaticDbSetGen, boxGenBefore = StaticBoxGen;
            _oCls[slot] = (byte)AlloyClass.Water;
            _oDst[slot] = Issue.AuroraOne;
            _clsStart[opaqueCls] = 0; _clsEnd[opaqueCls] = 0;
            _clsStart[cutoutCls] = 0; _clsEnd[cutoutCls] = 0;
            _clsStart[waterCls] = 0; _clsEnd[waterCls] = 1;
            FluidWater.SetFluidOwnedSlots([slot]);
            _orderSort.StaticKeyGen++;
            VkFluidEnsureObsStaticCands(st);
            bool movedToWater = a.ObsCandOpaqueEnd == 0 && a.ObsCandCutoutEnd == 0
                             && a.ObsCandWaterEnd == 1 && st.ObsStaticCands[0].Slot == slot;
            check.Expect(StaticDbSetGen == genBefore && StaticBoxGen == boxGenBefore && movedToWater,
                $"StaticKeyGen/WaterOwnClock rebuilds ObsStaticCands into water slice and admits fluid-owned AuroraOne water (opaqueEnd={a.ObsCandOpaqueEnd}, waterEnd={a.ObsCandWaterEnd})");

            // Phase 3: stock water beside water that asked for the simulation is no part of its map.
            _oDst[slot] = Issue.AuroraOneMinusSrcAlpha;
            FluidWater.ClearFluidOwned();
            Water.FluidMaterials.SetTransient(true);
            Water.Fluid.SetTransient(false);
            VkFluidEnsureObsStaticCands(st);
            int stockCands = a.ObsCandWaterEnd;
            Water.Fluid.SetTransient(true);
            _orderSort.StaticKeyGen++;
            VkFluidEnsureObsStaticCands(st);
            check.Expect(stockCands == 0 && a.ObsCandWaterEnd == 1,
                $"stock water enters the obstacle map under water.fluid only (materials only={stockCands}, water.fluid={a.ObsCandWaterEnd})");
        }
        finally
        {
            FluidWater.ClearFluidOwned();
            _clsStart[opaqueCls] = keepOStart; _clsEnd[opaqueCls] = keepOEnd;
            _clsStart[cutoutCls] = keepCStart; _clsEnd[cutoutCls] = keepCEnd;
            _clsStart[waterCls] = keepWStart; _clsEnd[waterCls] = keepWEnd;
            _order[0] = keepOrder0;
            _orderSort.StaticKeyGen = keepKeyGen;
            StaticDbSetGen = keepStaticDbSetGen;
            StaticBoxGen = keepStaticBoxGen;
            if (slot >= 0) { _oCls[slot] = keepSlotCls; _oDst[slot] = keepSlotDst; }
            if (part.Value != 0 && SceneDb.Parts.Valid(part))
            {
                DrawRecipe.Assign(part.Index, -1);
                DbRelease(part.Index);
                SceneDb.Parts.Free(part);
            }
            if (obj.Value != 0 && SceneDb.Objects.Valid(obj)) SceneDb.Objects.Free(obj);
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
