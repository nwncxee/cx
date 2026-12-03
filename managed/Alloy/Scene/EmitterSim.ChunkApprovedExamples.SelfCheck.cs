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
    /// <summary>Off-device approved examples for chunk emitter lifecycle and <c>"impact"</c> animation
    /// (<c>ChunkyParticle::initialize</c>, <c>PartEmitter::RenderNothing</c>, and pooled chunk reclamation).
    /// Oracle: <c>ChunkyParticle::initialize</c> on Linux (@0x5abed0) and Windows (RVA 0x663d0),
    /// <c>PartEmitter::RenderNothing</c> (@0x5ad200 / RVA 0x64190), and explicit scene/object counts.</summary>
    private static void ChunkExamples(ExtenderLog log)
    {
        var check = new Checker(log, "EmitterSim.ChunkApprovedExamples.SelfCheck");
        Reset();
        DbInputs.Reset();

        var prevSpawn = DbInputs.ChunkSpawn;
        var prevInit = DbInputs.ChunkInit;
        var prevPlace = DbInputs.ChunkPlace;
        var prevScene = DbInputs.ChunkScene;
        var prevDestroy = DbInputs.ChunkDestroy;

        DbId scene = SceneDb.Scenes.Alloc();
        int si = scene.Index;
        SceneDb.SceneObjects[si]?.Clear();
        SceneDb.SceneIsWorld[si] = true;
        SceneDb.SceneAnimOn[si] = true;
        SceneDb.SceneName[si] = "";

        ModelDef rainIce = RainIceModel();
        var models = new Dictionary<string, ModelDef>(StringComparer.OrdinalIgnoreCase)
        {
            ["fx_rainice"] = rainIce,
        };

        DbInputs.ChunkSpawn = (sc, name, world) => SpawnModelChunk(models, sc, name, world);
        DbInputs.ChunkInit = Seam.ObjectFns.InitChunk;
        DbInputs.ChunkPlace = Seam.ObjectFns.PlaceChunk;
        DbInputs.ChunkScene = Seam.ObjectFns.ChunkJoin;
        DbInputs.ChunkDestroy = Seam.ObjectSlots.DestroyRecord;

        try
        {
            IceStormFountainAndNestedChain(check, scene);
            Reset();
            RecycledAndSameFrameReapRebirth(check, scene);
            Reset();
            ExplosionChunkFreshAndRecycled(check, scene);
            Reset();
            SingleChunkDoesNotPlayImpactOrScale(check, scene);
            Reset();
            RenderNothingOrientationPreservation(check, scene);
            Reset();
            GrowAndResetFreeChunksWithoutLeak(check, scene);
            Reset();
            StepDbChunkChildDestroyAndGrowAreReentrancySafe(check, scene, models);
            Reset();
        }
        finally
        {
            Reset();
            DbInputs.Reset();
            DbInputs.ChunkSpawn = prevSpawn;
            DbInputs.ChunkInit = prevInit;
            DbInputs.ChunkPlace = prevPlace;
            DbInputs.ChunkScene = prevScene;
            DbInputs.ChunkDestroy = prevDestroy;
            DbList? remaining = SceneDb.SceneObjects[si];
            if (remaining != null)
            {
                for (int k = remaining.Count - 1; k >= 0; k--)
                    if (SceneDb.Objects.Valid(remaining[k])) Seam.ObjectSlots.DestroyRecord(remaining[k]);
                remaining.Clear();
            }
            SceneDb.Scenes.Free(scene);
            SceneDb.Objects.TakeDirty();
            SceneDb.Parts.TrimRanges();
            SceneDb.Parts.TakeDirty();
        }

        log.Info(check.Ok ? "EmitterSim.ChunkApprovedExamples.SelfCheck: passed"
                          : "EmitterSim.ChunkApprovedExamples.SelfCheck: FAILED");
    }

    // C1: Fountain chunk emitter births fx_rainice, scales it, starts "impact", drops iceshard, and fires detonate.
    private static void IceStormFountainAndNestedChain(Checker check, DbId scene)
    {
        Emitter e = ChunkEmitter(ModeFountain, "fx_rainice", rate: 10f, life: 2f, scale: 1.75f);
        e.Scene = scene;
        int s = Slot0(in e);
        ref Slot slot = ref _tab[s];

        Advance(ref slot, ref e, IntPtr.Zero, 0.1f);
        slot.Mut = e.M;
        ChunkSync(ref slot, in e);

        check.Expect(slot.Live == 1, $"C1: fountain chunk emitter birthed 1 live chunk (got {slot.Live})");
        DbId chunk = ChunkAt(ref slot, 0);
        check.Expect(SceneDb.Objects.Valid(chunk) && SceneDb.ObjScene[chunk.Index] == scene,
                     "chunk object is valid and joined to the emitter's scene");
        check.Expect(MathF.Abs(SceneDb.ObjScale[chunk.Index] - 1.75f) < 1e-5f,
                     $"ChunkyParticle::initialize applies channel-0 scale 1.75 (got {SceneDb.ObjScale[chunk.Index]:F3})");
        check.Expect(string.Equals(DbAnim.CurrentAnimation(chunk), "impact", StringComparison.OrdinalIgnoreCase),
                     $"...and starts \"impact\" (got \"{DbAnim.CurrentAnimation(chunk) ?? "null"}\")");

        int first = SceneDb.ObjPartFirst[chunk.Index];
        int icePart = first + 1, shaterPart = first + 2;
        check.Expect(MathF.Abs(SceneDb.PartPos[icePart].Z - 18.65f) < 1e-3f,
                     "before animating, iceshard rests at Z=18.65m above camera view");

        DbAnim.Animate(scene, 0.6f);
        check.Expect(MathF.Abs(SceneDb.PartPos[icePart].Z) < 1e-2f,
                     $"after \"impact\" passes t=0.5s, iceshard drops to ground Z=0 (got {SceneDb.PartPos[icePart].Z:F3})");
        check.Expect(SceneDb.PartDetonate[shaterPart] == 1,
                     "...and the \"detonate\" keyframe triggers the child Explosion emitter on fx_rainice");
    }

    // C2: Recycled chunk (detached on death, re-initialized on rebirth) AND same-frame reap + rebirth.
    private static void RecycledAndSameFrameReapRebirth(Checker check, DbId scene)
    {
        Emitter e = ChunkEmitter(ModeFountain, "fx_rainice", rate: 10f, life: 0.5f, scale: 1.75f);
        e.Scene = scene;
        int s = Slot0(in e);
        ref Slot slot = ref _tab[s];

        Advance(ref slot, ref e, IntPtr.Zero, 0.1f);
        slot.Mut = e.M;
        ChunkSync(ref slot, in e);
        DbId chunk = ChunkAt(ref slot, 0);

        for (int k = 0; k < 4; k++) DbAnim.Animate(scene, 0.5f);
        check.Expect(DbAnim.CurrentAnimation(chunk) == null,
                     "C2: initial \"impact\" finishes before death so recycle replay is unambiguous");

        e.BirthRate = 0f;
        Advance(ref slot, ref e, IntPtr.Zero, 0.6f);
        Advance(ref slot, ref e, IntPtr.Zero, 0.05f);
        slot.Mut = e.M;
        ChunkSync(ref slot, in e);
        check.Expect(slot.Live == 0 && SceneDb.Objects.Valid(chunk) && SceneDb.ObjScene[chunk.Index].IsNull,
                     "expired chunk detaches from scene while keeping its pooled object");

        e.BirthRate = 10f;
        e.Scale = 2.25f;
        Advance(ref slot, ref e, IntPtr.Zero, 0.1f);
        slot.Mut = e.M;
        ChunkSync(ref slot, in e);

        DbId reborn = ChunkAt(ref slot, 0);
        nint animTok = DbAnim.GetAnimation(reborn, "impact", out float time, out _);
        check.Expect(reborn == chunk && SceneDb.ObjScene[reborn.Index] == scene,
                     "rebirth reuses the pooled chunk object and re-joins the scene");
        check.Expect(MathF.Abs(SceneDb.ObjScale[reborn.Index] - 2.25f) < 1e-5f,
                     $"recycled chunk updates to new owner scale 2.25 (got {SceneDb.ObjScale[reborn.Index]:F3})");
        check.Expect(string.Equals(DbAnim.CurrentAnimation(reborn), "impact", StringComparison.OrdinalIgnoreCase)
                     && animTok != 0 && time < 0.05f,
                     $"...and restarts \"impact\" cleanly (time={time:F4})");

        // Same-frame reap + rebirth: record r is reaped and immediately re-taken while ChunkInScene stays set.
        for (int k = 0; k < 4; k++) DbAnim.Animate(scene, 0.5f);
        check.Expect(DbAnim.CurrentAnimation(reborn) == null,
                     "\"impact\" finished again ahead of same-frame reap + rebirth");
        At(ref slot, 0).Age = e.Life;
        e.Scale = 0.5f;
        e.M.SpawnAcc = 0f;
        Advance(ref slot, ref e, IntPtr.Zero, 0.1f);
        slot.Mut = e.M;
        ChunkSync(ref slot, in e);

        DbId sameFrame = ChunkAt(ref slot, 0);
        check.Expect(slot.Live == 1 && sameFrame == reborn,
                     "same-frame reap + rebirth reuses the same live chunk object without leaving scene");
        check.Expect(MathF.Abs(SceneDb.ObjScale[sameFrame.Index] - 0.5f) < 1e-5f,
                     $"same-frame rebirth applies new scale 0.5 via ChunkBorn (got {SceneDb.ObjScale[sameFrame.Index]:F3})");
        check.Expect(string.Equals(DbAnim.CurrentAnimation(sameFrame), "impact", StringComparison.OrdinalIgnoreCase),
                     "...and replays \"impact\" even though the chunk never left the scene");
    }

    // C3: Explosion chunk emitter (fresh burst and post-expiration recycled burst).
    private static void ExplosionChunkFreshAndRecycled(Checker check, DbId scene)
    {
        Emitter e = ChunkEmitter(ModeExplosion, "fx_rainice", rate: 2f, life: 0.5f, scale: 1.5f);
        e.Scene = scene;
        int s = Slot0(in e);
        ref Slot slot = ref _tab[s];

        e.Detonate = true;
        Advance(ref slot, ref e, IntPtr.Zero, 0.05f);
        slot.Mut = e.M;
        ChunkSync(ref slot, in e);
        check.Expect(slot.Live == 2, $"C3: explosion birthed 2 chunks (got {slot.Live})");

        DbId c0 = ChunkAt(ref slot, 0), c1 = ChunkAt(ref slot, 1);
        check.Expect(MathF.Abs(SceneDb.ObjScale[c0.Index] - 1.5f) < 1e-5f
                     && MathF.Abs(SceneDb.ObjScale[c1.Index] - 1.5f) < 1e-5f
                     && string.Equals(DbAnim.CurrentAnimation(c0), "impact", StringComparison.OrdinalIgnoreCase)
                     && string.Equals(DbAnim.CurrentAnimation(c1), "impact", StringComparison.OrdinalIgnoreCase),
                     "both explosion chunks scale and play \"impact\"");

        for (int k = 0; k < 4; k++) DbAnim.Animate(scene, 0.5f);
        e.Detonate = false;
        Advance(ref slot, ref e, IntPtr.Zero, 0.6f);
        Advance(ref slot, ref e, IntPtr.Zero, 0.05f);
        slot.Mut = e.M;
        ChunkSync(ref slot, in e);
        check.Expect(slot.Live == 0 && SceneDb.ObjScene[c0.Index].IsNull && SceneDb.ObjScene[c1.Index].IsNull,
                     "explosion chunks detach once expired");

        e.Detonate = true;
        e.Scale = 1.25f;
        e.M.ModeClock = 0f;
        Advance(ref slot, ref e, IntPtr.Zero, 0.05f);
        slot.Mut = e.M;
        ChunkSync(ref slot, in e);
        DbId r0 = ChunkAt(ref slot, 0), r1 = ChunkAt(ref slot, 1);
        check.Expect(slot.Live == 2 && SceneDb.ObjScene[r0.Index] == scene && SceneDb.ObjScene[r1.Index] == scene
                     && string.Equals(DbAnim.CurrentAnimation(r0), "impact", StringComparison.OrdinalIgnoreCase)
                     && string.Equals(DbAnim.CurrentAnimation(r1), "impact", StringComparison.OrdinalIgnoreCase)
                     && MathF.Abs(SceneDb.ObjScale[r0.Index] - 1.25f) < 1e-5f,
                     "second detonation re-attaches pooled chunks and replays \"impact\"");
    }

    // C4: SingleEmitter constructs ChunkyParticle without calling ChunkyParticle::initialize (no "impact", no ScaleObject).
    private static void SingleChunkDoesNotPlayImpactOrScale(Checker check, DbId scene)
    {
        Emitter e = ChunkEmitter(ModeSingle, "fx_rainice", rate: 1f, life: 2f, scale: 2.5f);
        e.Scene = scene;
        int s = Slot0(in e);
        ref Slot slot = ref _tab[s];

        Advance(ref slot, ref e, IntPtr.Zero, 0.1f);
        slot.Mut = e.M;
        ChunkSync(ref slot, in e);

        DbId chunk = ChunkAt(ref slot, 0);
        check.Expect(slot.Live == 1 && SceneDb.Objects.Valid(chunk) && SceneDb.ObjScene[chunk.Index] == scene,
                     "C4: single chunk emitter spawns and joins the scene");
        check.Expect(DbAnim.CurrentAnimation(chunk) == null,
                     "single chunk does NOT start \"impact\" even when the chunk model has one");
        check.Expect(MathF.Abs(SceneDb.ObjScale[chunk.Index] - 1f) < 1e-5f,
                     $"...and keeps unit scale rather than taking ScaleObject(scale, 0) (got {SceneDb.ObjScale[chunk.Index]:F3})");
    }

    // C5: RenderNothing updates position every frame, and updates orientation ONLY when spin != 0 && Splat == 0.
    private static void RenderNothingOrientationPreservation(Checker check, DbId scene)
    {
        Emitter e = ChunkEmitter(ModeFountain, "fx_rainice", rate: 10f, life: 2f, scale: 1f);
        e.Scene = scene;
        e.Spin = 3f;
        int s = Slot0(in e);
        ref Slot slot = ref _tab[s];

        Advance(ref slot, ref e, IntPtr.Zero, 0.1f);
        slot.Mut = e.M;
        ChunkSync(ref slot, in e);
        DbId chunk = ChunkAt(ref slot, 0);

        e.BirthRate = 0f;
        Advance(ref slot, ref e, IntPtr.Zero, 0.2f);
        slot.Mut = e.M;
        ChunkSync(ref slot, in e);
        Quaternion spun = SceneDb.ObjRot[chunk.Index];
        check.Expect(spun != Quaternion.Identity, "C5: spinning unsplatted chunk rotates away from identity");

        Particle p = At(ref slot, 0);
        p.Splat = 1;
        p.Pos = new Vector3(4f, 5f, 6f);
        ChunkSync(ref slot, in e);
        check.Expect(SceneDb.ObjPos[chunk.Index] == new Vector3(4f, 5f, 6f)
                     && SceneDb.ObjRot[chunk.Index] == spun,
                     "splatted chunk moves to particle position while keeping its landed orientation");

        Quaternion custom = Quaternion.Normalize(Quaternion.CreateFromAxisAngle(Vector3.UnitZ, 0.7f));
        SceneDb.ObjRot[chunk.Index] = custom;
        e.Spin = 0f;
        p.Splat = 0;
        p.Pos = new Vector3(7f, 8f, 9f);
        ChunkSync(ref slot, in e);
        check.Expect(SceneDb.ObjPos[chunk.Index] == new Vector3(7f, 8f, 9f)
                     && SceneDb.ObjRot[chunk.Index] == custom,
                     "...and a non-spinning chunk preserves its orientation when synced");
    }

    // C6: Pooled chunks are destroyed on Grow when had == 0 && oldCap > 0, and on EmitterSim.Reset().
    private static void GrowAndResetFreeChunksWithoutLeak(Checker check, DbId scene)
    {
        Emitter e = ChunkEmitter(ModeFountain, "fx_rainice", rate: 10f, life: 0.5f, scale: 1f);
        e.Scene = scene;
        int s = Slot0(in e);
        ref Slot slot = ref _tab[s];

        Advance(ref slot, ref e, IntPtr.Zero, 0.1f);
        slot.Mut = e.M;
        ChunkSync(ref slot, in e);
        DbId pooled = ChunkAt(ref slot, 0);
        int oldCap = slot.Cap;

        At(ref slot, 0).Age = e.Life;
        e.BirthRate = 0f;
        Advance(ref slot, ref e, IntPtr.Zero, 0.05f);
        slot.Mut = e.M;
        ChunkSync(ref slot, in e);
        check.Expect(slot.Live == 0 && slot.Cap == oldCap && SceneDb.Objects.Valid(pooled),
                     "C6: dead chunk leaves live count 0 while keeping pooled object alive in old block");

        e.BirthRate = oldCap * 4f;
        e.Life = 10f;
        Grow(ref slot, in e, 0.1f);
        check.Expect(slot.Cap > oldCap && !SceneDb.Objects.Valid(pooled),
                     "growing past oldCap with zero live chunks frees the old block's pooled chunk objects");

        e.BirthRate = 20f;
        Advance(ref slot, ref e, IntPtr.Zero, 0.1f);
        slot.Mut = e.M;
        ChunkSync(ref slot, in e);
        check.Expect(slot.Live >= 2, $"spawned {slot.Live} chunks before Reset()");
        DbId live0 = ChunkAt(ref slot, 0), live1 = ChunkAt(ref slot, 1);
        Reset();
        check.Expect(!SceneDb.Objects.Valid(live0) && !SceneDb.Objects.Valid(live1),
                     "EmitterSim.Reset() destroys every bound chunk object on area unload");
    }

    // C7: Regression for fx_rainice crash -- StepDb must survive both arena growth (without wiping live chunks)
    // and MoveChunks -> FreeChunks destruction of pooled chunks owning live child emitter parts in DbInputs.
    private static void StepDbChunkChildDestroyAndGrowAreReentrancySafe(
        Checker check, DbId scene, Dictionary<string, ModelDef> models)
    {
        var childModel = new ModelDef { Name = "fx_child_spark", ContentHash = 0xC701 };
        childModel.Nodes = new[]
        {
            new NodeDef { Name = "root", Index = 0, Parent = -1, Children = new[] { 1 }, Kind = NodeKind.Dummy },
            new NodeDef
            {
                Name = "spark", Index = 1, Parent = 0, Children = Array.Empty<int>(), Kind = NodeKind.Emitter,
                Emitter = new EmitterDef { Update = "Fountain", Render = "Normal", Blend = "Lighten", Texture = "cx_spark" },
                Controllers = new[] { Ctl1(Ctl.EmBirthRate, 20f), Ctl1(Ctl.EmLifeExp, 2f) },
            },
        };
        childModel.NodeByName["root"] = 0; childModel.NodeByName["spark"] = 1;
        models["fx_child_spark"] = childModel;

        var parentModel = new ModelDef { Name = "cx_chunk_parent", ContentHash = 0xC702 };
        parentModel.Nodes = new[]
        {
            new NodeDef { Name = "root", Index = 0, Parent = -1, Children = new[] { 1 }, Kind = NodeKind.Dummy },
            new NodeDef
            {
                Name = "thrower", Index = 1, Parent = 0, Children = Array.Empty<int>(), Kind = NodeKind.Emitter,
                Emitter = new EmitterDef { Update = "Fountain", Render = "Normal", Blend = "Normal", ChunkName = "fx_child_spark" },
                Controllers = new[] { Ctl1(Ctl.EmBirthRate, 10f), Ctl1(Ctl.EmLifeExp, 2.0f) },
            },
        };
        parentModel.NodeByName["root"] = 0; parentModel.NodeByName["thrower"] = 1;

        float boostRate = Math.Max(6000, _tables.ArenaCap + 1024);
        var boostModel = new ModelDef { Name = "cx_arena_boost", ContentHash = 0xC703 };
        boostModel.Nodes = new[]
        {
            new NodeDef { Name = "root", Index = 0, Parent = -1, Children = new[] { 1 }, Kind = NodeKind.Dummy },
            new NodeDef
            {
                Name = "burst", Index = 1, Parent = 0, Children = Array.Empty<int>(), Kind = NodeKind.Emitter,
                Emitter = new EmitterDef { Update = "Lightning", Render = "Normal", Blend = "Lighten", Texture = "cx_bolt" },
                Controllers = new[] { Ctl1(Ctl.EmBirthRate, boostRate), Ctl1(Ctl.EmLifeExp, 1f) },
            },
        };
        boostModel.NodeByName["root"] = 0; boostModel.NodeByName["burst"] = 1;

        models["cx_chunk_parent"] = parentModel;
        models["cx_arena_boost"] = boostModel;
        DbId parentObj = SpawnModelChunk(models, scene, "cx_chunk_parent", Matrix4x4.Identity);
        DbId boostObj = default;
        int parentPart = SceneDb.ObjPartFirst[parentObj.Index] + 1;
        int childPart = -1, boostPart = -1;

        bool prevArmed = Armed;
        float* prevDt = _dt;
        bool prevCam = FrameInputs.HasCamera;
        float dtVal = 0.1f;
        var destroyed = new List<DbId>();
        var prevDestroy = DbInputs.ChunkDestroy;
        DbInputs.ChunkDestroy = id => { destroyed.Add(id); prevDestroy?.Invoke(id); };

        try
        {
            Armed = true;
            _dt = &dtVal;
            FrameInputs.HasCamera = false;
            DbInputs.PartCreated(parentPart);

            // Step 1: parent births child chunk; enroll child's emitter part into DbInputs.
            StepDb(scene, 1);
            int pSlot = FindDb(parentPart, parentObj.Gen);
            DbId chunkObj = pSlot >= 0 && _tab[pSlot].Live > 0 ? ChunkAt(ref _tab[pSlot], 0) : default;
            check.Expect(!chunkObj.IsNull && SceneDb.Objects.Valid(chunkObj),
                         "C7: StepDb spawns fx_rainice-like child chunk object");
            if (chunkObj.IsNull) return;
            childPart = SceneDb.ObjPartFirst[chunkObj.Index] + 1;
            DbInputs.PartCreated(childPart);

            // Step 2: advance both parent and child emitter in the same StepDb pass.
            StepDb(scene, 2);
            int cSlot = FindDb(childPart, chunkObj.Gen);
            check.Expect(cSlot >= 0 && _tab[cSlot].Part == childPart && _tab[cSlot].Live >= 1,
                         "C7: child emitter attached to pooled chunk steps and births particles in StepDb");

            // Step 3: force arena growth beyond current ArenaCap while both live chunk and child emitter exist.
            int capBefore = _tables.ArenaCap;
            boostObj = SpawnModelChunk(models, scene, "cx_arena_boost", Matrix4x4.Identity);
            boostPart = SceneDb.ObjPartFirst[boostObj.Index] + 1;
            DbInputs.PartCreated(boostPart);
            StepDb(scene, 3);
            check.Expect(_tables.ArenaCap > capBefore && SceneDb.Objects.Valid(chunkObj)
                         && _tab[cSlot].Part == childPart && _tab[cSlot].Live >= 1,
                         $"C7: StepDb arena growth ({capBefore}->{_tables.ArenaCap}) preserves pooled chunk and child emitter");

            // Step 4: retire parent's chunks to pooled dead tail (Live == 0, still bound in _chunks) while
            // childPart stays registered, then trigger MoveChunks -> FreeChunks inside StepDb.
            for (int i = 0; i < _tab[pSlot].Live; i++) At(ref _tab[pSlot], i).Age = 99f;
            DbEmitterChannels.Write(parentPart, Ctl.EmBirthRate, Vector4.Zero, 1f);
            StepDb(scene, 4);
            check.Expect(_tab[pSlot].Live == 0 && SceneDb.Objects.Valid(chunkObj),
                         "C7: expired chunk stays pooled until its slot reallocates");

            DbEmitterChannels.Write(parentPart, Ctl.EmBirthRate, new Vector4(200f, 0f, 0f, 0f), 1f);
            DbEmitterChannels.Write(parentPart, Ctl.EmLifeExp, new Vector4(10f, 0f, 0f, 0f), 1f);
            StepDb(scene, 5);
            check.Expect(destroyed.Contains(chunkObj) && !SceneDb.Objects.Valid(chunkObj)
                         && _chunks.PendingDestroy.Count == 0 && _tab[cSlot].Part == -1,
                         "C7: MoveChunks->FreeChunks defers ChunkDestroy safely past StepDb and cleans child slot");
        }
        finally
        {
            DbInputs.ChunkDestroy = prevDestroy;
            Armed = prevArmed;
            _dt = prevDt;
            FrameInputs.HasCamera = prevCam;
            if (childPart >= 0) DbInputs.PartDestroyed(childPart);
            if (parentPart >= 0) DbInputs.PartDestroyed(parentPart);
            if (boostPart >= 0) DbInputs.PartDestroyed(boostPart);
            if (!parentObj.IsNull && SceneDb.Objects.Valid(parentObj)) Seam.ObjectSlots.DestroyRecord(parentObj);
            if (!boostObj.IsNull && SceneDb.Objects.Valid(boostObj)) Seam.ObjectSlots.DestroyRecord(boostObj);
            models.Remove("fx_child_spark");
            models.Remove("cx_chunk_parent");
            models.Remove("cx_arena_boost");
        }
    }

    private static Emitter ChunkEmitter(int mode, string chunkName, float rate, float life, float scale)
    {
        Emitter e = Params(mode);
        e.Chunk = true;
        e.ChunkName = chunkName;
        e.BirthRate = rate;
        e.Life = life;
        e.Scale = scale;
        return e;
    }

    private static DbId ChunkAt(ref Slot slot, int liveIdx)
    {
        int r = RecIndex(_ptrs[slot.Base + liveIdx]);
        return (uint)r < (uint)_chunks.Obj.Length ? _chunks.Obj[r] : default;
    }

    private static DbId SpawnModelChunk(Dictionary<string, ModelDef> models, DbId scene, string name, Matrix4x4 world)
    {
        if (!models.TryGetValue(name, out ModelDef? model)) return default;
        DbId id = SceneDb.Objects.Alloc();
        if (id.IsNull) return default;
        int o = id.Index;
        DbFeed.InitObject(o);
        SceneDb.ObjKindOf[o] = ObjKind.Model;
        SceneDb.ObjModel[o] = model;
        SceneDb.ObjSeamModelName[o] = name;
        SceneDb.ObjScale[o] = 1f;
        SceneDb.ObjVisible[o] = true;
        SceneDb.ObjSeamPrevPos[o] = new Vector3(SceneDb.NoPrevPos);
        SceneDb.ObjSeamFlags[o] = (uint)(SeamFlag.Shadows | SeamFlag.PropagateHighlight | SeamFlag.InView | SeamFlag.Animate);
        if (!PartTree.Build(id, model)) { SceneDb.Objects.Free(id); return default; }
        DbAnim.ObjectCreated(id);
        Seam.ObjectFns.ChunkJoin(id, scene);
        Matrix4x4.Decompose(world, out Vector3 s, out Quaternion q, out Vector3 t);
        Seam.Facade.SetXform(id, 0, t, q);
        if (s.X != 1f) Seam.ObjectSlots.ApplyScale(id, 0, s.X, 0);
        SceneDb.Touch(id, Dirty.Tree | Dirty.Xform);
        return id;
    }

    private static ModelDef RainIceModel()
    {
        var m = new ModelDef
        {
            Name = "fx_rainice",
            Classification = HitTest.ClassEffect,
            AnimScale = 1f,
            BMin = new Vector3(-2f, -2f, 0f),
            BMax = new Vector3(2f, 2f, 20f),
        };
        var root = new NodeDef { Name = "root", Index = 0, Parent = -1, Children = new[] { 1 }, Kind = NodeKind.Dummy };
        var ice = new NodeDef
        {
            Name = "iceshard", Index = 1, Parent = 0, Children = new[] { 2 }, Kind = NodeKind.Dummy,
            Position = new Vector3(0f, 0f, 18.65f),
        };
        var shater = new NodeDef
        {
            Name = "shater", Index = 2, Parent = 1, Children = Array.Empty<int>(), Kind = NodeKind.Emitter,
            Emitter = new EmitterDef { Update = "Explosion", Render = "Normal", Blend = "Normal", ChunkName = "fx_shard" },
            Controllers = new[] { Ctl1(Ctl.EmBirthRate, 4f), Ctl1(Ctl.EmLifeExp, 1f) },
        };
        m.Nodes = new[] { root, ice, shater };
        for (int i = 0; i < m.Nodes.Length; i++) m.NodeByName[m.Nodes[i].Name] = i;

        var posTrack = new ControllerTrack
        {
            Type = Ctl.Position, Columns = 3,
            Times = new[] { 0f, 0.5f, 1f },
            Values = new[] { 0f, 0f, 18.65f, 0f, 0f, 0f, 0f, 0f, 0f },
        };
        var impact = new AnimDef
        {
            Name = "impact", Length = 1f, TransTime = 0f, AnimRoot = "root",
            Events = new[] { new AnimEvent { Time = 0.5f, Name = "detonate" } },
            Nodes = new[]
            {
                new AnimNode { Name = "root", Parent = -1 },
                new AnimNode { Name = "iceshard", Parent = 0, Controllers = new[] { posTrack } },
            },
        };
        m.Anims = new[] { impact };
        return m;
    }
}
