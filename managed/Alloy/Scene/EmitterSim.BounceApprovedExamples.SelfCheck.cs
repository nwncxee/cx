using System;
using System.Collections.Generic;
using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

internal static unsafe partial class EmitterSim
{
    /// <summary>Off-device approved examples for particle and high-violence gib collision/bounce against
    /// static walkmesh geometry via <see cref="HitTest.CastBounce"/>.
    /// Oracle: <c>PartEmitter::PartEmitter</c> (@0x5abfe0 / RVA 0x60420),
    /// <c>PartEmitter::moveParticleStandard</c> (@0x5afa90 / RVA 0x68010),
    /// <c>PartEmitter::moveParticleP2PBezier</c> (@0x5b0230 / RVA 0x66940), and
    /// <c>PartEmitter::moveParticleP2PGrav</c> (@0x5b0d40 / RVA 0x67340).</summary>
    private static void BounceExamples(ExtenderLog log)
    {
        var check = new Checker(log, "EmitterSim.BounceApprovedExamples.SelfCheck");
        Reset();
        ResetPeriod();
        DbInputs.Reset();

        var prevSpawn = DbInputs.ChunkSpawn;
        var prevInit = DbInputs.ChunkInit;
        var prevPlace = DbInputs.ChunkPlace;
        var prevScene = DbInputs.ChunkScene;
        var prevDestroy = DbInputs.ChunkDestroy;

        var models = new Dictionary<string, ModelDef>(StringComparer.OrdinalIgnoreCase)
        {
            ["red_m_thigh"] = GibChunkModel("red_m_thigh"),
        };
        DbInputs.ChunkSpawn = (sc, name, world) => SpawnModelChunk(models, sc, name, world);
        DbInputs.ChunkInit = Seam.ObjectFns.InitChunk;
        DbInputs.ChunkPlace = Seam.ObjectFns.PlaceChunk;
        DbInputs.ChunkScene = Seam.ObjectFns.ChunkJoin;
        DbInputs.ChunkDestroy = Seam.ObjectSlots.DestroyRecord;

        var scenes = new List<DbId>();
        var fixtureObjs = new List<DbId>();
        var fixtureModels = new List<ModelDef>();

        try
        {
            DbId floorScene = AllocBounceScene(scenes);
            AddStaticFloorWalkmesh(floorScene, new Vector3(5f, 5f, 0f), 4.5f, fixtureObjs, fixtureModels);

            GibMultiBounceAndSettleOnFloor(check, floorScene);
            Reset();
            ZeroRestitutionGibVsBloodSplat(check, floorScene);
            Reset();
            WallBounceAndSplatNormalAlignment(check, scenes, fixtureObjs, fixtureModels);
            Reset();
            NonBouncingEmitterPassesThroughFloor(check, floorScene);
            Reset();
            StaticsOnlyAndNoFloorProbePollution(check, scenes, fixtureObjs, fixtureModels);
            Reset();
            DtScalingMatchesEngineClamp(check);
            Reset();
            P2pBezierAndGravBounceExamples(check, floorScene);
            Reset();
        }
        finally
        {
            Reset();
            ResetPeriod();
            DbInputs.Reset();
            DbInputs.ChunkSpawn = prevSpawn;
            DbInputs.ChunkInit = prevInit;
            DbInputs.ChunkPlace = prevPlace;
            DbInputs.ChunkScene = prevScene;
            DbInputs.ChunkDestroy = prevDestroy;
            TearBounceFixtures(scenes, fixtureObjs, fixtureModels);
        }

        log.Info(check.Ok ? "EmitterSim.BounceApprovedExamples.SelfCheck: passed"
                          : "EmitterSim.BounceApprovedExamples.SelfCheck: FAILED");
    }

    // B1: High-violence Explosion gib bounces repeatedly off z=0 walkmesh, aligns on landing with
    // LandLift + SizeStartX lift, and freezes chunk rotation once Splat == 1.
    private static void GibMultiBounceAndSettleOnFloor(Checker check, DbId scene)
    {
        Emitter e = ChunkEmitter(ModeExplosion, "red_m_thigh", rate: 1f, life: 5f, scale: 1f);
        e.Scene = scene;
        e.Flags = FBounce;
        e.Bounce = 0.4f;
        e.SizeStartX = 0.10f;
        e.Spin = 2f;
        e.Gravity = 2f;
        e.Velocity = 2f;
        e.WorldPos = new Vector3(5f, 5f, 1.0f);
        float s7 = MathF.Sqrt(0.5f);
        e.WorldRot = new Quat { W = s7, Y = s7 }; // Z axis = +X

        int s = Slot0(in e);
        ref Slot slot = ref _tab[s];
        e.Detonate = true;
        Advance(ref slot, ref e, IntPtr.Zero, 0.033f);
        slot.Mut = e.M;
        ChunkSync(ref slot, in e);
        check.Expect(slot.Live == 1, $"B1: explosion gib spawned 1 live chunk (got {slot.Live})");

        e.BirthRate = 0f;
        Particle p = At(ref slot, 0);
        DbId chunk = ChunkAt(ref slot, 0);

        bool sawAirBounce = false, sawLanded = false;
        int hitsBefore = _bounce.Hits;
        for (int step = 0; step < 80; step++)
        {
            Advance(ref slot, ref e, IntPtr.Zero, 0.033f);
            slot.Mut = e.M;
            ChunkSync(ref slot, in e);
            if (_bounce.Hits > hitsBefore && p.Splat == 0)
            {
                sawAirBounce = true;
                hitsBefore = _bounce.Hits;
                check.Expect(p.Vel.Z > 0f && p.Pos.Z >= 0f,
                             $"B1: first gib floor impact reflects upward above z=0 (z={p.Pos.Z:F5}, vz={p.Vel.Z:F3})");
            }
            if (p.Splat != 0) { sawLanded = true; break; }
        }

        check.Expect(sawAirBounce, "B1: gib bounced at least once before losing energy");
        check.Expect(sawLanded && p.Splat == 1, "B1: gib settled on the walkmesh instead of falling forever");
        check.Expect(MathF.Abs(p.Pos.Z - (LandLift + 0.10f)) < 1e-4f,
                     $"B1: landed gib sits at 0.02 + sizeStart(0.10) = 0.12 (got {p.Pos.Z:F4})");
        check.Expect(Near(p.SplatNormal, Vector3.UnitZ) && Near(Rotate(p.Quat, Vector3.UnitZ), Vector3.UnitZ),
                     "B1: landed splat normal and aligned orientation match floor +Z");

        Vector3 landedPos = p.Pos;
        Quaternion landedRot = SceneDb.ObjRot[chunk.Index];
        Advance(ref slot, ref e, IntPtr.Zero, 0.033f);
        slot.Mut = e.M;
        ChunkSync(ref slot, in e);
        check.Expect(Near(p.Pos, landedPos) && SceneDb.ObjRot[chunk.Index] == landedRot
                     && Near(SceneDb.ObjPos[chunk.Index], landedPos),
                     "B1: settled gib freezes position and chunk orientation on subsequent frames");
    }

    // B2: Zero restitution settles on first contact; chunk adds SizeStartX lift while non-chunk splat does not.
    private static void ZeroRestitutionGibVsBloodSplat(Checker check, DbId scene)
    {
        Emitter gib = ChunkEmitter(ModeExplosion, "red_m_thigh", rate: 0f, life: 5f, scale: 1f);
        gib.Scene = scene; gib.Flags = FBounce; gib.Bounce = 0f; gib.SizeStartX = 0.05f;
        int sg = Slot0(in gib);
        ref Slot gSlot = ref _tab[sg];
        gSlot.Cap = 4;
        Particle gp = Take(ref gSlot);
        Clear(gp);
        gp.Pos = new Vector3(4f, 4f, 0.25f);
        gp.Vel = new Vector3(0f, 0f, -5f);

        Standard(ref gSlot, ref gib, IntPtr.Zero, 0.1f);
        check.Expect(gp.Splat == 1 && gp.Vel == Vector3.Zero
                     && MathF.Abs(gp.Pos.Z - (LandLift + 0.05f)) < 1e-5f,
                     $"B2: bounceCo=0 gib zeroes velocity, sets Splat=1, lifts 0.02+0.05 (got z={gp.Pos.Z:F4})");

        Reset();
        Emitter blood = Params(ModeFountain);
        blood.Scene = scene; blood.Chunk = false; blood.Splat = true;
        blood.Flags = FBounce | FSplat; blood.Bounce = 0f; blood.SizeStartX = 0.5f;
        int sb = Slot0(in blood);
        ref Slot bSlot = ref _tab[sb];
        bSlot.Cap = 4;
        Particle bp = Take(ref bSlot);
        Clear(bp);
        bp.Pos = new Vector3(6f, 6f, 0.25f);
        bp.Vel = new Vector3(0f, 0f, -5f);

        Standard(ref bSlot, ref blood, IntPtr.Zero, 0.1f);
        check.Expect(bp.Splat == 1 && bp.Vel == Vector3.Zero
                     && MathF.Abs(bp.Pos.Z - LandLift) < 1e-5f,
                     $"B2: blood splat lifts only 0.02 with no SizeStartX offset (got z={bp.Pos.Z:F4})");
    }

    // B3: Vertical walkmesh wall reflects horizontal gibs and aligns SplatNormal / Quat onto +X.
    private static void WallBounceAndSplatNormalAlignment(Checker check, List<DbId> scenes, List<DbId> objs,
                                                          List<ModelDef> models)
    {
        DbId sceneWall = AllocBounceScene(scenes);
        AddStaticWallWalkmesh(sceneWall, new Vector3(5f, 5f, 0f), localX: -3f, objs, models); // world x = 2

        Emitter e = ChunkEmitter(ModeExplosion, "red_m_thigh", rate: 0f, life: 5f, scale: 1f);
        e.Scene = sceneWall; e.Flags = FBounce; e.Bounce = 0.8f; e.SizeStartX = 0.15f;
        int s = Slot0(in e);
        ref Slot slot = ref _tab[s];
        slot.Cap = 4;

        Particle fast = Take(ref slot);
        Clear(fast);
        fast.Pos = new Vector3(2.2f, 5f, 5f);
        fast.Vel = new Vector3(-5f, 0f, 0f);
        Standard(ref slot, ref e, IntPtr.Zero, 0.1f);
        check.Expect(fast.Splat == 0 && MathF.Abs(fast.Vel.X - 5f * BounceLoss) < 1e-4f
                     && fast.Pos.X > 2f && fast.Pos.X < 2.01f,
                     $"B3: fast gib reflects off +X wall with 0.75 loss (x={fast.Pos.X:F4}, vx={fast.Vel.X:F3})");

        e.Bounce = 0f;
        Particle stick = Take(ref slot);
        Clear(stick);
        stick.Pos = new Vector3(2.2f, 5f, 5f);
        stick.Vel = new Vector3(-5f, 0f, 0f);
        Standard(ref slot, ref e, IntPtr.Zero, 0.1f);
        check.Expect(stick.Splat == 1 && Near(stick.SplatNormal, Vector3.UnitX)
                     && Near(Rotate(stick.Quat, Vector3.UnitZ), Vector3.UnitX)
                     && MathF.Abs(stick.Pos.X - (2f + LandLift + 0.15f)) < 1e-4f,
                     $"B3: zero-bounce wall hit settles along +X at 2 + 0.02 + 0.15 = 2.17 (got x={stick.Pos.X:F4})");
    }

    // B4: Emitters without FBounce ignore walkmesh surfaces and never cast.
    private static void NonBouncingEmitterPassesThroughFloor(Checker check, DbId scene)
    {
        Emitter e = ChunkEmitter(ModeFountain, "red_m_thigh", rate: 0f, life: 5f, scale: 1f);
        e.Scene = scene;
        e.Flags = 0;
        e.Bounce = 0.8f;
        int s = Slot0(in e);
        ref Slot slot = ref _tab[s];
        slot.Cap = 4;
        Particle p = Take(ref slot);
        Clear(p);
        p.Pos = new Vector3(5f, 5f, 0.5f);
        p.Vel = new Vector3(0f, 0f, -20f);

        int castsBefore = _bounce.Casts;
        Standard(ref slot, ref e, IntPtr.Zero, 0.1f);
        check.Expect(_bounce.Casts == castsBefore && p.Splat == 0 && p.Pos.Z < -1f,
                     $"B4: non-bouncing emitter passes straight through floor (z={p.Pos.Z:F2})");
    }

    // B5: Dynamic objects, triggers, and static placeables are skipped; HitTest.FloorCasts/FloorMisses stay untouched.
    private static void StaticsOnlyAndNoFloorProbePollution(Checker check, List<DbId> scenes, List<DbId> objs,
                                                            List<ModelDef> models)
    {
        DbId sc = AllocBounceScene(scenes);
        AddStaticFloorWalkmesh(sc, new Vector3(5f, 5f, 0f), 4.5f, objs, models);
        AddBoxFixture(sc, new Vector3(5f, 5f, 2.5f), 0.4f, NodeKind.TriMesh, isStatic: false, objs, models);
        AddBoxFixture(sc, new Vector3(5f, 5f, 1.5f), 0.4f, NodeKind.Trigger, isStatic: true, objs, models);
        AddBoxFixture(sc, new Vector3(5f, 5f, 0.6f), 0.2f, NodeKind.TriMesh, isStatic: true, objs, models);

        Emitter e = ChunkEmitter(ModeExplosion, "red_m_thigh", rate: 0f, life: 5f, scale: 1f);
        e.Scene = sc; e.Flags = FBounce; e.Bounce = 0f; e.SizeStartX = 0.08f;
        int s = Slot0(in e);
        ref Slot slot = ref _tab[s];
        slot.Cap = 4;
        Particle p = Take(ref slot);
        Clear(p);
        p.Pos = new Vector3(5f, 5f, 3.2f);
        p.Vel = new Vector3(0f, 0f, -2f);

        long floorBefore = HitTest.FloorCasts, missBefore = HitTest.FloorMisses;
        int hitsBefore = _bounce.Hits;

        Standard(ref slot, ref e, IntPtr.Zero, 0.5f); // z: 3.2 -> 2.2 (through dynamic cube [2.1..2.9])
        check.Expect(_bounce.Hits == hitsBefore && p.Splat == 0 && MathF.Abs(p.Pos.Z - 2.2f) < 1e-4f,
                     $"B5: dynamic object is ignored and mid-air miss is clean (z={p.Pos.Z:F2})");
        check.Expect(HitTest.FloorCasts == floorBefore && HitTest.FloorMisses == missBefore,
                     "B5: missed vertical bounce sweep does not pollute HitTest.FloorCasts or FloorMisses");

        p.Vel = new Vector3(0f, 0f, -6f);
        Standard(ref slot, ref e, IntPtr.Zero, 0.5f); // z: 2.2 -> -0.8 (through trigger and static trimesh to floor)
        check.Expect(_bounce.Hits == hitsBefore + 1 && p.Splat == 1
                     && MathF.Abs(p.Pos.Z - (LandLift + 0.08f)) < 1e-4f,
                     $"B5: trigger & static placeable are ignored; gib settles on floor z=0 (got z={p.Pos.Z:F4})");
        check.Expect(HitTest.FloorCasts == floorBefore && HitTest.FloorMisses == missBefore,
                     "B5: landed floor bounce does not pollute HitTest.FloorCasts or FloorMisses");
    }

    // B6: Standard dt scaling clamp (0.033 / dt in [0.5, 1.0]) and zero-dt guard.
    private static void DtScalingMatchesEngineClamp(Checker check)
    {
        var raw = stackalloc byte[EngineLayout.ParticleStride];
        void CheckCase(float dt, float expectedVz, string label)
        {
            var p = new Particle((IntPtr)raw);
            Clear(p);
            p.Vel = new Vector3(4f, 0f, -10f);
            LandStandard(0.5f, false, 0f, p, Vector3.UnitZ, dt);
            check.Expect(MathF.Abs(p.Vel.X - 3f) < 1e-4f && MathF.Abs(p.Vel.Z - expectedVz) < 1e-4f, label);
        }

        CheckCase(1f / 60f, 3.75f, "B6: dt=1/60 clamps k=1.0 -> vz=3.75");
        CheckCase(0.05f, 10f * 0.75f * 0.5f * (0.033f / 0.05f), "B6: dt=0.05 uses k=0.66 -> vz=2.475");
        CheckCase(0.2f, 1.875f, "B6: dt=0.2 clamps k=0.5 -> vz=1.875");
        CheckCase(0f, 3.75f, "B6: dt=0 avoids division by zero and uses k=1.0");
    }

    // B7: MoveBezier & MoveGrav bounce with uniform co scaling, +0.005 hit lift, and chunk probe extension.
    private static void P2pBezierAndGravBounceExamples(Checker check, DbId scene)
    {
        var raw = stackalloc byte[EngineLayout.ParticleStride];
        var p = new Particle((IntPtr)raw);
        Clear(p);
        p.Vel = new Vector3(2f, 0f, -4f);
        LandP2p(0.5f, false, 0f, p, Vector3.UnitZ);
        check.Expect(Near(p.Vel, new Vector3(1f, 0f, 2f)) && p.Splat == 0
                     && MathF.Abs(p.Pos.Z - P2pHitLift) < 1e-5f,
                     "B7: P2P reflection scales all axes uniformly by co and lifts 0.005 without splatting");

        Emitter bez = Params(ModeFountain);
        bez.Scene = scene; bez.Flags = FP2P | FP2PSel | FBounce;
        bez.HasTarget = true; bez.TargetPos = new Vector3(5f, 5f, -2f);
        bez.M.Pos = new Vector3(5f, 5f, 1f);
        bez.Life = 1f; bez.CombineTime = 0f; bez.Bounce = 0.1f;

        int sb = Slot0(in bez);
        ref Slot bSlot = ref _tab[sb];
        bSlot.Cap = 4;
        Particle bp = Take(ref bSlot);
        Clear(bp);
        bp.Pos = new Vector3(5f, 5f, 0.5f);
        bp.Age = 0.6f;
        bp.Vel = new Vector3(0f, 0f, -2f);

        Bezier(ref bSlot, ref bez, IntPtr.Zero, 0.1f);
        check.Expect(bp.Splat == 1 && Near(bp.Vel, new Vector3(0f, 0f, 0.2f))
                     && MathF.Abs(bp.Pos.Z - (P2pHitLift + LandLift)) < 1e-4f,
                     $"B7: MoveBezier bounces on z=0 floor and splats when |v|^2 < 0.5 (z={bp.Pos.Z:F4})");

        Reset();
        Emitter grav = ChunkEmitter(ModeFountain, "red_m_thigh", rate: 0f, life: 10f, scale: 1f);
        grav.Scene = scene; grav.Flags = FP2P | FBounce;
        grav.HasTarget = true; grav.TargetPos = new Vector3(5f, 5f, -5f);
        grav.M.Pos = new Vector3(5f, 5f, 1f);
        grav.DeadSpace = 0.01f; grav.P2pDrag = 1f; grav.P2pGrav = 0f;
        grav.Bounce = 0f; grav.SizeStartX = 0.5f;

        int sg = Slot0(in grav);
        ref Slot gSlot = ref _tab[sg];
        gSlot.Cap = 4;
        Particle gp = Take(ref gSlot);
        Clear(gp);
        gp.Pos = new Vector3(5f, 5f, 0.4f);
        gp.Vel = new Vector3(0f, 0f, -3f); // now.Z = 0.1 (> 0), extended endpoint = 0.1 + (-0.3)*0.5 = -0.05 (< 0)

        Grav(ref gSlot, ref grav, IntPtr.Zero, 0.1f);
        check.Expect(gp.Splat == 1
                     && MathF.Abs(gp.Pos.Z - (P2pHitLift + LandLift + 0.5f)) < 1e-4f,
                     $"B7: MoveGrav extends chunk probe by SizeStartX and applies 0.005+0.02+0.5 lift (z={gp.Pos.Z:F4})");
    }

    private static DbId AllocBounceScene(List<DbId> scenes)
    {
        DbId sc = SceneDb.Scenes.Alloc();
        int si = sc.Index;
        SceneDb.SceneObjects[si]?.Clear();
        SceneDb.SceneIsWorld[si] = true;
        SceneDb.SceneAnimOn[si] = true;
        SceneDb.SceneName[si] = "";
        scenes.Add(sc);
        return sc;
    }

    private static void AddStaticFloorWalkmesh(DbId scene, Vector3 pos, float half, List<DbId> objs, List<ModelDef> models)
    {
        var m = new MeshDef
        {
            Positions = new[]
            {
                new Vector3(-half, -half, 0f), new Vector3(half, -half, 0f),
                new Vector3(half, half, 0f), new Vector3(-half, half, 0f),
            },
            BMin = new Vector3(-half, -half, -0.01f),
            BMax = new Vector3(half, half, 0.01f),
        };
        m.Faces = BuildQuadFaces(m.Positions, Vector3.UnitZ, 0);
        ModelDef mdl = BuildWalkModel("cx_bounce_floor", m, buildAabb: true);
        AddFixtureObject(scene, mdl, HitTest.ClassTile, pos, isStatic: true, objs, models);
    }

    private static void AddStaticWallWalkmesh(DbId scene, Vector3 pos, float localX, List<DbId> objs, List<ModelDef> models)
    {
        var m = new MeshDef
        {
            Positions = new[]
            {
                new Vector3(localX, -4.5f, 0.5f), new Vector3(localX, 4.5f, 0.5f),
                new Vector3(localX, 4.5f, 9.5f), new Vector3(localX, -4.5f, 9.5f),
            },
            BMin = new Vector3(localX - 0.01f, -4.5f, 0.5f),
            BMax = new Vector3(localX + 0.01f, 4.5f, 9.5f),
        };
        m.Faces = BuildQuadFaces(m.Positions, Vector3.UnitX, 0);
        ModelDef mdl = BuildWalkModel("cx_bounce_wall", m, buildAabb: true);
        AddFixtureObject(scene, mdl, HitTest.ClassTile, pos, isStatic: true, objs, models);
    }

    private static void AddBoxFixture(DbId scene, Vector3 pos, float half, NodeKind kind, bool isStatic,
                                      List<DbId> objs, List<ModelDef> models)
    {
        var p = new Vector3[8];
        for (int i = 0; i < 8; i++)
            p[i] = new Vector3((i & 1) == 0 ? -half : half, (i & 2) == 0 ? -half : half, (i & 4) == 0 ? -half : half);
        int[,] quads = { { 0, 2, 3, 1 }, { 4, 5, 7, 6 }, { 0, 1, 5, 4 }, { 2, 6, 7, 3 }, { 0, 4, 6, 2 }, { 1, 3, 7, 5 } };
        var faces = new FaceDef[12];
        int surf = kind == NodeKind.Trigger ? HitQuery.TriggerSurface : 0;
        int fi = 0;
        for (int qi = 0; qi < 6; qi++)
            for (int t = 0; t < 2; t++)
            {
                int i0 = quads[qi, 0], i1 = quads[qi, t == 0 ? 1 : 2], i2 = quads[qi, t == 0 ? 2 : 3];
                Vector3 n = Vector3.Normalize(Vector3.Cross(p[i1] - p[i0], p[i2] - p[i0]));
                faces[fi++] = new FaceDef
                {
                    V0 = i0, V1 = i1, V2 = i2, Surface = surf,
                    Adj0 = -1, Adj1 = -1, Adj2 = -1,
                    PlaneNormal = n, PlaneDistance = -Vector3.Dot(n, p[i0]),
                };
            }
        var mesh = new MeshDef { Positions = p, Faces = faces, BMin = new Vector3(-half), BMax = new Vector3(half) };
        var nd = new NodeDef { Name = "box0", Index = 0, Parent = -1, Children = Array.Empty<int>(), Kind = kind, Mesh = mesh };
        var mdl = new ModelDef
        {
            Name = isStatic ? "cx_bounce_static_box" : "cx_bounce_dyn_box",
            Classification = isStatic ? (byte)0 : HitTest.ClassCharacter,
            Nodes = new[] { nd }, BMin = mesh.BMin, BMax = mesh.BMax,
        };
        AddFixtureObject(scene, mdl, mdl.Classification, pos, isStatic, objs, models);
    }

    private static FaceDef[] BuildQuadFaces(Vector3[] p, Vector3 n, int surface)
    {
        float d = -Vector3.Dot(n, p[0]);
        return new[]
        {
            new FaceDef { V0 = 0, V1 = 1, V2 = 2, Surface = surface, Adj0 = -1, Adj1 = -1, Adj2 = -1, PlaneNormal = n, PlaneDistance = d },
            new FaceDef { V0 = 0, V1 = 2, V2 = 3, Surface = surface, Adj0 = -1, Adj1 = -1, Adj2 = -1, PlaneNormal = n, PlaneDistance = d },
        };
    }

    private static ModelDef BuildWalkModel(string name, MeshDef mesh, bool buildAabb)
    {
        var nd = new NodeDef { Name = name + "_n0", Index = 0, Parent = -1, Children = Array.Empty<int>(), Kind = NodeKind.Aabb, Mesh = mesh };
        if (buildAabb)
        {
            FaceDef f0 = mesh.Faces[0], f1 = mesh.Faces[1];
            nd.Aabb = new AabbDef
            {
                Tree = new[]
                {
                    new AabbNode { BMin = mesh.BMin, BMax = mesh.BMax, Left = 1, Right = 2, Face = -1 },
                    LeafBox(mesh, f0, 0), LeafBox(mesh, f1, 1),
                },
            };
        }
        var mdl = new ModelDef { Name = name, Classification = HitTest.ClassTile, Nodes = new[] { nd }, BMin = mesh.BMin, BMax = mesh.BMax };
        mdl.NodeByName[nd.Name] = 0;
        return mdl;
    }

    private static AabbNode LeafBox(MeshDef m, in FaceDef f, int faceIdx)
    {
        Vector3 lo = Vector3.Min(m.Positions[f.V0], Vector3.Min(m.Positions[f.V1], m.Positions[f.V2]));
        Vector3 hi = Vector3.Max(m.Positions[f.V0], Vector3.Max(m.Positions[f.V1], m.Positions[f.V2]));
        return new AabbNode { BMin = lo, BMax = hi, Left = -1, Right = -1, Face = faceIdx };
    }

    private static void AddFixtureObject(DbId scene, ModelDef model, byte cls, Vector3 pos, bool isStatic,
                                         List<DbId> objs, List<ModelDef> models)
    {
        DbId o = SceneDb.Objects.Alloc();
        int i = o.Index;
        DbFeed.InitObject(i);
        SceneDb.ObjKindOf[i] = ObjKind.Model;
        SceneDb.ObjModel[i] = model;
        SceneDb.ObjScene[i] = scene;
        SceneDb.ObjPos[i] = pos;
        SceneDb.ObjRot[i] = Quaternion.Identity;
        SceneDb.ObjScale[i] = 1f;
        SceneDb.ObjWorld[i] = Matrix4x4.CreateTranslation(pos);
        SceneDb.ObjVisible[i] = true;
        SceneDb.ObjTint[i] = Vector4.One;
        SceneDb.HitObjAlpha[i] = 1f;
        SceneDb.HitObjFadeAlpha[i] = 1f;
        SceneDb.HitObjClass[i] = cls;
        SceneDb.HitObjStatic[i] = isStatic;

        DbId p = SceneDb.Parts.Alloc();
        int pi = p.Index;
        DbFeed.InitPart(pi);
        SceneDb.ObjPartFirst[i] = pi; SceneDb.ObjPartCount[i] = 1;
        SceneDb.PartObj[pi] = o;
        SceneDb.PartModel[pi] = model;
        SceneDb.PartNode[pi] = 0;
        SceneDb.PartParent[pi] = -1;
        SceneDb.PartPos[pi] = Vector3.Zero;
        SceneDb.PartRot[pi] = Quaternion.Identity;
        SceneDb.PartScale[pi] = 1f;
        SceneDb.PartWorld[pi] = SceneDb.ObjWorld[i];
        SceneDb.PartEnabled[pi] = true;
        SceneDb.PartMerged[pi] = false;
        SceneDb.PartAlpha[pi] = 1f;
        SceneDb.PartMesh[pi] = -1;

        HitFeed.NoteObject(o, isStatic);
        HitBounds.Refresh(i);
        objs.Add(o);
        models.Add(model);
    }

    private static ModelDef GibChunkModel(string name)
    {
        var m = new ModelDef
        {
            Name = name, Classification = HitTest.ClassEffect, AnimScale = 1f,
            BMin = new Vector3(-0.2f), BMax = new Vector3(0.2f),
        };
        var root = new NodeDef { Name = "root", Index = 0, Parent = -1, Children = Array.Empty<int>(), Kind = NodeKind.Dummy };
        m.Nodes = new[] { root };
        m.NodeByName["root"] = 0;
        m.Anims = new[] { new AnimDef { Name = "impact", Length = 0.5f, TransTime = 0f, AnimRoot = "root", Nodes = new[] { new AnimNode { Name = "root", Parent = -1 } } } };
        return m;
    }

    private static void TearBounceFixtures(List<DbId> scenes, List<DbId> objs, List<ModelDef> models)
    {
        foreach (DbId o in objs)
        {
            if (!SceneDb.Objects.Valid(o)) continue;
            HitGrid.Remove(o.Index);
            int first = SceneDb.ObjPartFirst[o.Index];
            for (int p = first; p < first + SceneDb.ObjPartCount[o.Index]; p++)
            {
                SceneDb.HitPartBMin[p] = new Vector3(1f);
                SceneDb.HitPartBMax[p] = new Vector3(-1f);
                SceneDb.HitPartTrigger[p] = 0;
                SceneDb.Parts.Free(SceneDb.Parts.IdAt(p));
            }
            SceneDb.Objects.Free(o);
        }
        foreach (ModelDef m in models) MeshBvh.Evict(m);
        foreach (DbId sc in scenes)
        {
            if (!SceneDb.Scenes.Valid(sc)) continue;
            DbList? remaining = SceneDb.SceneObjects[sc.Index];
            if (remaining != null)
            {
                for (int k = remaining.Count - 1; k >= 0; k--)
                    if (SceneDb.Objects.Valid(remaining[k])) Seam.ObjectSlots.DestroyRecord(remaining[k]);
                remaining.Clear();
            }
            SceneDb.Scenes.Free(sc);
        }
        SceneDb.Objects.TakeDirty();
        SceneDb.Parts.TakeDirty();
        SceneDb.Scenes.TakeDirty();
    }
}
