using System;
using System.Collections.Generic;
using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// The particle simulation, Alloy's: the walk, the per-emitter step and the camera-distance sort that replace
/// <c>Scene::DoEmitterBucket</c> @0x476f00 (ADR 0018 states what the engine still owns). Zero allocation per
/// frame -- arenas grown at load edges, spawn and death moving POINTERS inside an emitter's own slice -- and
/// the live slice stays oldest-first, because index-domain fades and the linked types read neighbours.
/// </summary>
internal static unsafe partial class EmitterSim
{
    /// <summary>Emitters tracked at once.</summary>
    private const int MaxEmitters = SceneDb.MaxParts;
    /// <summary>The most particles there may ever be: <c>emitters::MAX_SLOTS</c>.</summary>
    private const int MaxSlots = 1 << 30;

    // ---- the emitter's update mode, as MdlNodeEmitter::InternalCreateInstance @0x4af5c0 picks it ----
    private const int ModeFountain = 0, ModeSingle = 1, ModeExplosion = 2, ModeLightning = 3;

    private static ExtenderLog? _log;
    private static EngineList _bucket;
    private static float* _dt;
    private static PartGetWorldFn _getWorld;
    private static AnimateParticlesFn _animate;
    private static RenderNothingFn _renderNothing;
    private static IntPtr* _currentCamera;

    /// <summary>Resolved and ready to take the walk? <see cref="RspShim"/> chains <see cref="Missing"/> into
    /// its own stand-down list, so a false here takes the WHOLE Alloy path with it rather than leaving an
    /// Alloy frame with the engine's emitter code running inside it.</summary>
    internal static bool Armed { get; private set; }
    /// <summary>The first symbol that did not resolve, or null. Read by <see cref="RspShim.Install"/>, the
    /// way <see cref="DoorFade"/> is.</summary>
    internal static string? Missing { get; private set; }

    private static int _resets;
    private static int _frame;
    /// <summary>Births a full block refused. EVERY one of them: the engine has no per-emitter ceiling
    /// (<c>operator new</c> on an empty recycle list, <c>FountainEmitter::Update</c> @0x4b1c70), so a refusal
    /// here is always a particle vanilla would have drawn. Loud once, counted after.</summary>
    private static void SayCapLost(int n)
    {
        _capSaid = true;
        _log?.Always($"EmitterSim: an emitter's block is full and it is losing births -- {n} on this step. Its "
                   + $"parameters asked for {_capPeak} particles against the {MaxSlots}-particle arena; vanilla "
                   + "has no ceiling at all. Widen Want if the burst is what overran the block it was sized "
                   + "for. Counted, not repeated, from here on");
    }
    private static bool _capSaid;

    internal static void Install(ExtenderLog log, HookService hooks)
    {
        _log = log;
        _bucket = new EngineList(Native.Sym(SymbolMap.EmitterBucket));
        _dt = (float*)Native.Sym(SymbolMap.DeltaT);
        _currentCamera = (IntPtr*)Native.Sym(SymbolMap.CurrentCamera);
        _getWorld = EngineFn.PartGetWorld;
        _animate = EngineFn.AnimateParticles;
        _renderNothing = EngineFn.RenderNothing;
        AurXform.Resolve();

        // Item 7 of the standards review: this used to name CurrentScene for an unresolved CAMERA.
        // CX-104: emitterbucket is NOT on this list any more. The population is SceneParts' registry, and the
        // bucket is kept resolved only for the /buckets emitters 0 A/B and the validator -- so a global that
        // does not resolve no longer stands the whole Alloy path down over a list nothing reads.
        Missing = _dt == null ? SymbolMap.DeltaT
                : _currentCamera == null ? SymbolMap.CurrentCamera
                : _getWorld == null ? SymbolMap.PartGetWorld
                : _animate == null ? SymbolMap.AnimateParticles
                : _renderNothing == null ? SymbolMap.RenderNothing
                : !AurXform.Ready ? AurXform.Missing : null;
        if (Missing != null)
        {
            log.Always($"EmitterSim: {Missing} did not resolve -- the owned simulation cannot run, so the "
                     + "whole Alloy path stands down (RspShim chains this) and the engine renders the frame. "
                     + "Handing the walk back mid-frame is not on offer: that would put the engine's emitter "
                     + "code back inside an Alloy frame, which is what CX-81 tier 1 removes");
            return;
        }
        Armed = true;
        log.Info($"EmitterSim: armed and {(Enabled.V ? "ON" : "IDLE")} -- Scene::DoEmitterBucket replaced "
               + "(/emitsim enabled 0 freezes every particle; nothing else steps them)");
    }

    // ---- the walk ------------------------------------------------------------------------------------

    /// <summary>The walk over the scene database: which of its emitters are stepped, which sleep and which are out of view is Rust's
    /// (<c>emitters::walk</c>), as is the step; <see cref="Walk"/> does what only C# can. Runs once per FRAME, not once per view --
    /// <paramref name="frame"/> is the feed's own counter, so a second world view re-enrols the same particles instead of stepping them twice.
    /// </summary>
    internal static void StepDb(DbId scene, int frame)
    {
        if (!Armed || !Enabled.V || _dt == null) return;
        long tEmit = FrameZones.Now;
        bool stepping = frame != _dbFrame;
        _dbFrame = frame;
        if (stepping) _frame++;
        float dt = stepping ? *_dt : 0f;
        if (stepping) { _dtSum += dt; _steps++; }
        // The engine's gate is Scene::IsAnimating @0x55e000, whose whole body is the cached byte at
        // Scene+0xb9 that Scene::Animate writes. Its DB twin is SceneDb.SceneAnimating, and beside it sits
        // SceneAnimOn -- the Enable/DisableAnimations switch, which is a different flag. TODAY NEITHER IS
        // TRUE for a DB world scene: nothing writes the first at all, and the second reads false (measured,
        // see UngatedOnce). Holding on that would freeze every particle in the world for the whole session,
        // so the step runs and the period line names which gate answered.
        bool animating = DbScene.IsAnimating(scene) || DbAnim.IsSceneAnimating(scene);
        if (!animating && stepping) { animating = true; _ungated++; UngatedOnce(scene); }
        _dbAnim = animating; _dbScene = scene.Value;

        if (EmitterTable.Now.Count == 0 && _sim.V.HeldN == 0)
        {
            // nobody to meet, to let go or to draw: not worth the way to Rust
            (_sim.V.DrawnN, _sim.V.AsksN) = (0, 0);
            *_sim.V.Seen = new Seen { Least = float.MaxValue };
            FrameZones.Add(FrameZones.Zone.Emit, tEmit);
            return;
        }

        _chunks.DeferDepth++;
        try
        {
            Walk(scene, dt, stepping, animating);
            for (int i = 0; i < _sim.V.DrawnN; i++)
            {
                ref Slot slot = ref _tab[(int)_sim.V.Drawn[i].Slot];
                if (slot.Part < 0 || slot.Live <= 0) continue;
                EnrollSlot(ref slot, TexNameOf(ref slot));
            }
        }
        finally
        {
            _chunks.DeferDepth--;
            FlushChunkDestroys();
        }
        FrameZones.Add(FrameZones.Zone.Emit, tEmit);
    }

    /// <summary>Hand one stepped emitter's particles to the draw pass, drawn with texture name <paramref name="tex"/>.</summary>
    private static void EnrollSlot(ref Slot slot, uint tex)
        => Particles.Enroll(IntPtr.Zero, slot.Part, tex, IntPtr.Zero, new ParticleList(_sim.V.Records, &_sim.V.Index[slot.Base]), slot.Live, slot.Cap);

    /// <summary>The feed frame the DB walk last stepped on, so two world views of one frame do not advance the
    /// simulation twice.</summary>
    private static int _dbFrame = -1;

    private static bool _dbAnim;
    private static uint _dbScene;
    private static bool _saidHeld;

    /// <summary>Steps taken with NEITHER scene animate column answering. Counted every frame and named once:
    /// this is a real departure from the engine's rule, and the moment seam-anim writes
    /// <see cref="SceneDb.SceneAnimating"/> it stops happening by itself.</summary>
    private static int _ungated;

    private static void UngatedOnce(DbId scene)
    {
        if (_saidHeld) return;
        _saidHeld = true;
        _log?.Info($"EmitterSim: scene {scene.Value} says it is NOT animating -- SceneDb.SceneAnimating["
                   + $"{scene.Index}] is false (nothing in the client writes it yet) and SceneAnimOn is "
                   + $"{SceneDb.SceneAnimOn[scene.Index]} (valid={SceneDb.Scenes.Valid(scene)}). The engine's "
                   + "rule would HOLD every particle in this scene, which would freeze the world's flames for "
                   + "the whole session, so the simulation steps anyway and counts it (UNGATED= on the "
                   + "[emitsim] line). It stops counting the moment the scene's Animate step writes the "
                   + "column -- DbScene.SetAnimating exists and has no caller.");
    }

    private const byte ChunkInScene = 1, ChunkBorn = 2;

    /// <summary>The objects chunk emitters threw that are to be destroyed. Which object is whose is Rust's (<see cref="View.ChunkObj"/>), as the
    /// engine's <c>ChunkyParticle+0x78</c>: the record keeps its gob across death and rebirth.</summary>
    private sealed class ChunkTableState
    {
        public readonly System.Collections.Generic.List<DbId> PendingDestroy = new();
        public int DeferDepth;
        public bool Flushing;
    }
    private static readonly ChunkTableState _chunks = new();

    private static void FlushChunkDestroys()
    {
        if (_chunks.DeferDepth > 0 || _chunks.Flushing || _chunks.PendingDestroy.Count == 0) return;
        _chunks.Flushing = true;
        try
        {
            for (int i = 0; i < _chunks.PendingDestroy.Count; i++)
            {
                DbId id = _chunks.PendingDestroy[i];
                if (SceneDb.Objects.Valid(id)) DbInputs.ChunkDestroy?.Invoke(id);
            }
            _chunks.PendingDestroy.Clear();
        }
        finally
        {
            _chunks.Flushing = false;
        }
    }

    private static int _chunkSpawned, _chunkRefused;

    /// <summary>What the emitter of <paramref name="part"/> is sorted by, as <paramref name="slot"/> of another table.</summary>
    internal static NativeDrawKey DrawKeyOf(int part, int slot)
    {
        int s = _slotOfPart[part] - 1;
        return s < 0 ? new NativeDrawKey { Slot = (uint)slot }
            : new NativeDrawKey { Slot = (uint)slot, DistOrd = cxrs_emitter_dist_ord(_tab[s].Dist), Gob = _tab[s].Gob, Order = _tab[s].Order };
    }

    /// <summary>A DATABASE part died (<c>DbInputs.PartDestroyed</c>, which the feed's own fold drives off
    /// <see cref="Dirty.Destroyed"/>). The slot holds this emitter's whole memory and its texture reference,
    /// so both go here rather than waiting for the stale sweep.</summary>
    internal static void ForgetDbPart(int part)
    {
        Particles.ForgetPart(part);
        Tells(Do.Forget, part);
    }

    /// <summary>The DB-mode emitter texture for this slot, acquiring it on first use. <c>TexKind.Auto</c>, like
    /// every other registry acquisition: a particle atlas ships as DDS or TGA and the registry decides which.
    /// </summary>
    private static uint TexOf(ref Slot slot, int part)
    {
        if (slot.Tex == 0) slot.Tex = AcquireOf(part);
        return slot.Tex;
    }

    /// <summary>The texture of the emitter of <paramref name="part"/>, held for whoever asks; 0 while it has none.</summary>
    private static uint AcquireOf(int part)
    {
        string? name = TexNamed(part);
        return string.IsNullOrEmpty(name) ? 0 : TexRegistry.Acquire(name).Value;
    }

    /// <summary>The texture the emitter of <paramref name="part"/> draws with, or null, also while its material is on its way. The
    /// name an emitter gives is a material's too: <c>Material::LoadTextures</c> @0x5c76d0 reads the <c>.mtr</c> of that name, whose
    /// <c>texture0</c> then takes the place of the texture; <see cref="AlloyRenderer.PictureTexture"/> goes ahead of it, as on a mesh.</summary>
    internal static string? TexNamed(int part)
    {
        ModelDef? model = (uint)part < (uint)SceneDb.PartModel.Length ? SceneDb.PartModel[part] : null;
        int n = model != null ? SceneDb.PartNode[part] : -1;
        string? name = model != null && (uint)n < (uint)model.Nodes.Length ? model.Nodes[n].Emitter?.Texture : null;
        if (string.IsNullOrEmpty(name)) return null;
        MtrDef? mtr = MtrDef.Resolve(name);
        if (mtr == null && MtrDef.Pending(name)) return null;
        return DrawRecipe.States(mtr, AlloyRenderer.PictureTexture) ? mtr.Textures[AlloyRenderer.PictureTexture]
             : DrawRecipe.States(mtr, 0) ? mtr.Textures[0] : name;
    }

    /// <summary>The GL name this slot's emitter draws with, or 0 -- the pass declines an emitter whose texture
    /// has not arrived rather than drawing a white quad over the scene. The registry marks its dependents
    /// dirty at arrival, so "not yet" resolves itself on a later frame.</summary>
    private static uint TexNameOf(ref Slot slot)
    {
        uint v = TexOf(ref slot, slot.Part);
        if (v == 0) return 0;
        TexRegistry.TryDrawable(new TexId(v), out uint name, out _);
        return name;
    }

    /// <summary>Area transition or context loss: every emitter pointer this table holds belongs to Parts the
    /// unload frees.</summary>
    internal static void Reset()
    {
        _resets++;
        Tells(Do.Reset);
        _dbFrame = -1;
        // Same reason InvalidatePtrs() protects against stale raw pointers: Particles holds a raw Particle*
        // per captured emitter, and Reset drops every slot's memory at once.
        Particles.Forget();
        FlushChunkDestroys();
    }

    /// <summary>Stats for the period line.</summary>
    internal static string Stats(int frames)
    {
        if (!Armed) return string.Empty;
        int f = frames > 0 ? frames : 1;
        // Per frame, as floats: integer division read "em=0 parts=0" for an emitter that was live on a
        // third of the frames, which is indistinguishable from a simulation that is not running.
        string s = $"[emitsim] em={(float)_emitters / f:F1} parts={(float)_particles / f:F1} "
                 + $"born={_spawned} died={_died} dt={_dtSum:F2}s over {_steps} step(s)"
                 + (_steps > 0 && _dtSum <= 0f ? " (PAUSED -- vanilla freezes its particles here too)" : "");
        ref readonly Seen seen = ref *_sim.V.Seen;
        int chunks = _sim.V.Tell->Chunks, aimed = _sim.V.Tell->Aimed;
        if (chunks != 0) s += $" chunk={chunks}";
        s += $" silent exits/frame: fade={(float)_fadeExit / f:F1} rate0={(float)_rate0 / f:F1} other-empty={(float)_sim.V.Tell->Idle / f:F1}"
           + $" (held, drawn but not stepped: {(float)_held / f:F1})";
        if (_p2pNoTarget != 0) s += $" p2p-untargeted={_p2pNoTarget}";
        // CX-188: IN VIEW, and the clause says so. The target walk is part of the full snapshot, which the
        // walk now takes only for an emitter it keeps -- so this counts the targeted emitters that were
        // stepped, not every targeted emitter in the area. A counter whose population changed under it and
        // kept its old name is a counter that lies.
        if (aimed != 0) s += $" p2p-targeted={aimed} (in view; the target walk is part of the fill)";
        // Per frame, like em= and parts= beside it: a period total here read as an alarm (523) for what is
        // half an emitter a frame. The peak is the demand one emitter's parameters implied; CAP-LOST is
        // births actually dropped, which is the part that is a bug -- vanilla has no ceiling to drop them at.
        if (_capped != 0) s += $" capped={(float)_capped / f:F2}/frame (wanted up to {_capPeak}, arena {MaxSlots})";
        if (_capLost != 0) s += $" CAP-LOST={_capLost} births VANILLA WOULD HAVE DRAWN";
        int freeSpans = _sim.V.FreeN;
        if (freeSpans != 0) s += $" free-spans={freeSpans}";
        if (_reclaimed != 0) s += $" reclaimed={_reclaimed}";
        if (_full != 0) s += $" table-full={_full}";
        if (_sim.V.Tell->Astray != 0) s += $" ASTRAY={_sim.V.Tell->Astray}";
        // CX-104: where the population came from, and how much of it the owned cull kept. A zero culled count
        // in a big area means the cull is not running (no camera), not that everything is on screen.
        s += $" src=db({DbInputs.EmitterCount}) scene={_dbScene} anim={(_dbAnim ? 1 : 0)}"
             + $" inview={seen.InView} culled={seen.OutOfView}"
             + $" (skipped: dead={seen.Dead} disabled={seen.Hidden} no-scene={seen.Nowhere} other-scene={seen.Elsewhere} no-def={seen.NoDef};"
             + $" radius {(seen.Least == float.MaxValue ? 0f : seen.Least):F2}..{seen.Most:F2})";
        // CX-120: what DB mode cannot do yet, counted rather than assumed. Each one is a visible difference.
        if (_chunkSpawned != 0 || _chunkRefused != 0)
            s += $" chunk-spawned={_chunkSpawned}"
               + (_chunkRefused != 0 ? $" CHUNK-SPAWN-REFUSED={_chunkRefused}" : "");
        if (_sim.V.Tell->Casts != 0)
            s += $" bounce={_sim.V.Tell->Hits}/{_sim.V.Tell->Casts} (landed={_sim.V.Tell->Landed})";
        if (_ungated != 0) s += $" UNGATED={(float)_ungated / f:F1}/frame (no scene animate column is written)";
        // Every revoke drops every emitter's particles AND Particles' capture table. One per area edge is
        // expected; one per frame means nothing ever accumulates and the period line would otherwise read
        // like an emitter that births and never lives.
        if (_resets != 0) s += $" TABLE-RESETS={_resets}";
        if (_windRefused != 0) s += $" NO-WIND={_windRefused} (Alloy's wind field is not armed)";
        if (_gustRefused != 0) s += $" NO-GUST={_gustRefused} (a detonation moved no air)";
        return s;
    }

    /// <summary>The period's own close. The counters this line reports belong to the PERIOD, so they are
    /// cleared where every other pass clears its own (<c>AlloyRenderer.EndFrame</c>, right after the report)
    /// rather than as a side effect of formatting the line -- which left them at the mercy of how many times,
    /// and whether, the line was built.</summary>
    internal static void ResetPeriod()
    {
        *_sim.V.Tell = default;
        _chunkSpawned = 0; _chunkRefused = 0; _gustRefused = 0; _ungated = 0; _resets = 0;
        _dtSum = 0f; _steps = 0;
    }

    /// <summary>Seconds the simulation actually advanced this period, and the steps it took them in. A period
    /// that births and kills nothing while particles sit on screen has no TIME in it, which no other number
    /// can tell apart from a simulation that is not running. A zero over a non-zero step count means the game
    /// is PAUSED: the engine's <c>DeltaT</c> stops advancing while <c>GetActivePauseState</c> is non-zero.</summary>
    private static float _dtSum;
    private static int _steps;
}
