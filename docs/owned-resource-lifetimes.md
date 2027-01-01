# Owned-resource lifetimes

What creates each thing CX owns and what kills it. It is a crash-prevention document: the gaps in
the scene database tables were found by writing the table, not by playing.

**Alloy is Vulkan-only** (ADR 0033), and that moved the GPU half of every row below. An Alloy resource is a
Vulkan object — an image, a buffer, a pipeline — destroyed through the backend, which holds it past the
frames in flight (`VkBackend.Destroy` → the retire queue of the Rust backend, `rust/cx_vk/src/resources/retire.rs`) and so covers the hazard this document was written around.
The GL machinery the rows grew from is gone. What is left of it is the `ContextLost` walk `PassRegistry`
still carries, which a Vulkan session can never fire, and the rows below say where that changes the answer.

**There is one scene layer.** Alloy draws the CX scene database (ADR 0028): CX produces every record
through the Aurora seam, so it produces every lifetime edge and there is nothing to infer.

Line references are to the commit that touched them; treat them as a starting point, not as an address.

## The edges, and who fires them

ADR 0028 says there are exactly three told edges plus context loss. As built there are **five** things that
kill something, and the two extra ones are worth naming because they are the ones a reader will not expect:

```
object destroy   CAurObject vtable slot 0/1 -> Seam/ObjectSlots.Destroy (-> ReleaseRecord)
                   or by handle: ObjectSlots.DestroyRecord, via Db/ObjectBridge.ObjectDestroy
                     -> PartShell.FreeAll      free the per-part CAurPart shells
                     -> PartTree.Free          part index chunk + MeshArena.Release per part
                     -> ModelCache.Release     the model and its two LOD siblings
                     -> SceneDb.Objects.Free   generation++ and Dirty.Destroyed
                     -> CallbackList.FreeAll, ObjectSlots.FreeEngineList
                     -> Facade.Retire          null the SafePointers, null ObjFacade, quarantine the shell
                   consumed next fold (cx_core::alloy::db::fold): the seat of each of its parts given up, the object
                   out of the grid; then, from its lines, DbInputs.PartDestroyed per part, DbGui.Left
scene destroy    CAurScene dtor slot -> Seam/SceneSlots.Die -> Db/DbScene.Destroy
                     -> one object destroy per member (backwards; the fold unlinks as it goes)
                     -> SceneShell.Release (null +0x130/+0x138 FIRST, then free the mirror)
                     -> SceneDb.Scenes.Free
model release    ModelCache.Release -> DelRef -> Trim -> ModelCache.Evict
                     -> ModelCache.Evicting: MeshArena.Forget, TileBuild.Forget  (+= at Attach)
                        ...and MeshBvh.Evict (+= at HitFeed.HookEviction), which drops the mesh's filed tree,
                        its queued job and a build the tree worker has in hand; DrawRecipe.Forget never subscribes
                     -> MeshArena.Release queues; the free lands in MeshArena.Pump
texture release  the same eviction, one hop further: DrawRecipe.Forget -> TexRegistry.Release
                     -> the slot goes idle on the LRU -> TexRegistry.Tick's EvictPastBudget -> Retire
                     -> the name goes to the slots' graves -> TexRegistry.Drain zeroes its bindless handle,
                       then VkTextures.Forget -> VkBackend.Destroy, deferred past the frames in flight
world edge       AlloyRenderer.EndFrame: module unload / part table wiped / the render device gone
                     -> AlloyRenderer.RevokeAll -> PassRegistry.Global.Revoke()
                     -> TileBuild.Revoke, PartTreeLive.Revoke, DrawRecipe.AreaEdge
context loss     AlloyRenderer.EndFrame -> PassRegistry.Global.ContextLost()
                     -> MeshArena.ContextLost, TexRegistry.ContextLost,
                        PltPalettes/PltColors.ContextLost, DbFeed.ContextLost
                     UNREACHABLE on Vulkan: see "Terminality" below
```

**The fourth edge the ADR folds into "model release" is really its own.** A texture does not die when a model
does; it dies six hops later, two of them on a different thread, and only if the byte budget says so. The
chain is `ModelCache.Evicting` → `DrawRecipe.Forget` (`Db/DrawRecipe.cs`) → `TexRegistry.Release` →
idle LRU → `TexRegistry.Tick`'s `EvictPastBudget` → `Retire` → the graves (Rust's `tex_slots`) →
`TexRegistry.Drain` → `VkTextures.Forget`. Any reader who expects a texture to go with
its model will look in the wrong place; and the first hop of that chain is **not wired** (see the gaps).

**The fifth is the world edge, which the ADR says the contract deletes.** It does not, in DB mode: the
`PassRegistry` Revoke walk runs from `AlloyRenderer.EndFrame` on a module unload, a context loss and a
part-table wipe, and from `AlloyRenderer.AreaEdge` on an area change, which `DbScene.Destroy` calls when the
world scene is destroyed, after `TileBuild.SceneRevoke` has let go of that scene's tiles and before its other
objects are swept. Three DB tables are wired to it: `TileBuild.Revoke` ("the world edge: an area change drops
every placement"), `DrawRecipe.AreaEdge` (the model cache's census line, read-ahead references and byte trim,
then the recipe trim to a quarter of the table) and `PartTreeLive.Revoke`.

## Why a handle replaces a death notice

`DbId` is a 20-bit index plus a 12-bit generation, 0 = null (`Db/SceneDb.cs`, `DbId`). `DbTable.Free` bumps
the generation **at the free**, never at reuse, so every outstanding handle to that slot is dead the moment it
happens; `DbTable.Valid` is the one test, and it also checks the `1u << 31` allocated bit that `Alloc` sets.
Generations do not start over: a slot freed under its last one, 4095, is retired (`DbTable.Retired`, on `/alloy`; texture slots alike).
The words themselves are Rust's (`rust/cx_core/src/alloy/db/record_table.rs`) and C# reads them in place.
That is the whole of ADR 0028's claim that "no table keyed on a `DbId` needs a death notice to stay correct",
and it holds: `SceneDb.SceneHighlights`, `SceneObjects`, `TileObj`, `LitObj`, `ObjAttachTo`, `CamObj` and the
facade columns all store handles, and every reader resolves through `Valid` before it dereferences anything.

**It stops holding wherever a table stores a bare index instead of a handle**, and there are four of those.
A part index and an ownership-slot number are plain `int`s drawn from a recycling allocator with no generation
beside them. An arena range id was a fifth; it is an `int` still, but carries its seat's generation:

| Table | Key | Guard that exists | What is left |
|---|---|---|---|
| the draw seats (`cx_core::alloy::db::seats`, read through `SeatTable`) ↔ `SceneDb.PartSlot` | part index both ways | a part holds a seat only while the seat names that part; giving up another's seat is refused. The seat's tenancy (`RouteGate.EnrollGen`) says for whom what stands in the slot was built | told at the destroy edge, so closed; the seat audit counts what the two disagree on |
| the texture slots' waiting parts (`tex_slots/deps.rs`) | bare part number | `mark_part` tests that the part is live | a recycled index gets a spurious `Dirty.Texture` — one extra restage, benign |
| the light rig's filed parts (`cx_core::alloy::db::rig`, read through `LightRig`) | part index and the generation it was filed under | a walk passes over one whose generation is another; `PartDestroyed` is called from both folds | told, and checked, so closed (a reused part index once revived a dead light) |
| `DbInputs` emitter list | bare `int part` | `Emitter` tests `Parts.LiveAt(p)`; `PartDestroyed` is called from both folds | told, so closed |
| `TileLightIds`, `TileBuild._objLights` | light ids | `Lights.Valid` | generation, so closed; a row freed without its part is counted by the lights' audit |
| the lights baked, and those that left (`LightmapBake.Lights.cs`) | light row, the id with its generation beside each entry | an entry is of another tenant only where that one lights the same; who left is kept by the whole id | generation, so closed |
| `LitPart` ↔ `PartLit` | row index both ways | a light has a part only while that names it back (`DbInputs.PartOfLit`) | both ways, so closed |
| the palette rows of the draw slots (`cx_core::alloy::db::colours`, through `PltColors`) | ownership-slot number | `Stage` validates the **object** handle and `Clear`s the slot on a dead one | the flag word persists on a slot until something restages or clears it |
| arena range ids (`SceneDb.PartMesh`, `DrawRecipe._range`, stitch and merge plans) | seat in bits 0-19, generation from bit 20 | every read, reference, move and release compares the generation; a stale one is refused and counted (`refused stale ids`), and a seat past generation 2046 is given up | closed; the scene audit counts the live parts whose `PartMesh` names a mesh that has gone |

The draw path keeps one generation check as a net rather than as the mechanism:
`AlloyRenderer.DbStage` (`Scene/AlloyRenderer.DbStage.cs`) tests `SceneDb.Objects.Valid(obj)` before it reads
the object's columns and counts `_dbOrphan` — "DB slots staged whose object had already been freed: a feed
bug, counted rather than drawn against object 0". A non-zero `orphaned parts` on the `dbpass:` clause of the
`[alloy]` line means a told edge was missed, and it names itself instead of misrendering.

## Terminality — the invariant the `ContextLost` handlers lean on

Context loss was a **per-session terminal edge** — once the device was gone it never came back — which is
what makes the drop-only `ContextLost` handlers safe rather than leaks.

**On Vulkan the edge cannot fire at all.** `FramePump.Available` is set true at the first present
("the render device is up"), and nothing after that can make it false, so `AlloyRenderer.EndFrame`'s
`lost` term is permanently false and the whole `ContextLost` walk is dead code. Vulkan device loss is **not**
wired to it: a lost device shows up as a fault on the submit or a wait (`VK_ERROR_DEVICE_LOST` in
`rust/cx_vk/src/device/sync.rs`, which marks the device lost so every later call is refused), which calls none of these handlers. Recovering from a lost device is open work, and
this section is its checklist. The handlers as written:

- `MeshArena.ContextLost` marks every store as not on the device, destroys nothing, gives back the places that
  waited for the dead device's submits, and **keeps every CPU mirror** so a rebuilt device would re-upload from them rather than from engine memory.
- `TexRegistry.ContextLost` clears the graves without issuing the destroys, forgets every name and handle,
  retires the unreferenced slots and drops everything that was queued: each held slot is queued again (`TexSlots::context_lost`,
  `TexWork::device_lost`).
- `PltPalettes.ContextLost` forgets the palette's name and marks it to be sent again (`palette::lost`) — correct for a dead context, and the reason
  `AurClearPalette` orphaning a live texture through it is a bug rather than a policy (see the gaps).
- `DbFeed.ContextLost` resets `DbGrid` and `DbInputs` re-marks every live part `Dirty.Created` and every live object `Dirty.Xform`, so the next
  fold rebuilds the side tables and files each object again. The records themselves survive: they are CPU state and the game still owns
  the objects.

If context recreation ever lands, this part is the checklist, and the first thing to re-check is that
`MeshArena.Pump` is reached at all on the far side (it lives in the world colour frame; see the gaps).

## Deferred frees — a GPU object outlives its last frame

A frame the CPU has finished with is still in the driver's queue. The window resized, the area went away, a
texture slot was evicted: the object is ours to destroy and the GPU is still reading what the last frame drew
into it. GL covered this on its own — `glDeleteTextures` freed the *name* at once and kept the object alive
until no command referenced it. Vulkan does not: `vkDestroyImage` on an image a submitted command buffer
touches is undefined, which is why the deferral is now the backend's own rule rather than a queue in front
of it. `VkBackend.Destroy` hands every object to the backend's retire queue (`rust/cx_vk/src/resources/retire.rs`),
which frees it once the submits that could still touch it have completed.

The resized targets a queue of CX's own used to hold — the HDR and bloom pair, the depth pyramid, the
coverage layer, the froxel grids, the weather ESM pair, the present image, the movie plate, the SSR history
— are Vulkan images, each resized by destroying the old one through the backend.

Two holds sit above it, both because a bindless HANDLE outlives the image it names.
`OwnedTextures.Retire` keeps a retired name for three drains (`DeferFrames`), because a driver that resolves
bindless descriptors at batch completion (zink) faults on an image destroyed before then, and the handle drop
goes with it. The texture slots' graves are the same shape one layer up: `Drain` zeroes the dying handles
first, then hands each name to `VkTextures.Forget` and the backend's own deferral holds the image.

Two things stay immediate, each for a reason:

- **A creation failure.** The object was never submitted with, so there is no frame to wait for, and
  deferring it would hold memory the caller is about to ask for again.
- **CPU bookkeeping.** Index removals, handle tombstones, `Forget` calls and the `...State` resets are
  unaffected: a stale table entry is a correctness problem *now*, and nothing about the GPU's queue makes
  waiting safer.

`tools/gates/gpu-frees.sh` counts the immediate frees left per file against `gpu-frees.baseline`, and that
baseline is now empty: the GL that stays is the text rig CX replays on the engine's renderer when Alloy
stands down, and it owns its objects for the session and frees none. So the gate refuses every site it finds;
`python3 tools/gates/gpu-frees.py -v` lists any. A Vulkan object never counts: the backend's own deferral is
the mechanism.

Two notes for whoever reads this next. The `Part::~Part` death notice Part 2 inventories is gone: it went with
the engine-scene path on 2026-10-07 and the DB object-destroy edge replaced it, and there is no GPU free on
that edge to defer, because `MeshArena.Release` only queues a byte range.

That range is the one case the backend's deferral does not cover, because the buffer behind it is never
destroyed, so the arena defers it itself (`rust/cx_core/src/alloy/db/arena/pump.rs`). A freed range's places do not go
straight back: they are stamped with `VkBackend.FreeStamp` (the submit that will next read them) and parked, and
return to their blocks when `VkBackend.WhenPassed` reports that submit done (one ask per stamp). An ask the device refuses is
made again at the next pump, and gives nothing back until then. Without the stamp the next `Acquire` could land in those bytes and upload over geometry the previous frame's command
buffer still draws — a wrong mesh for one frame rather than a crash, which is why it went unnoticed.

## Threading: who may touch what

**The game thread owns the database, by convention and by construction — nothing enforces it.** There is no
thread-id capture, no assert and no "game thread only" check anywhere in `Alloy/Db/` or `Alloy/Seam/`. The
invariant holds because every seam entry point is an `[UnmanagedCallersOnly]` vtable slot or a hooked engine
function, and the game is single-threaded through the Aurora API.

The frame boundary is the serialisation, not a lock. `Db/SeamDraw.OnBoundary` is a `FramePhase.PrePresent`
participant at priority 9, one ahead of `FramePump`'s deferred work, and the order per frame is:

```
SeamDraw.OnBoundary                     game thread
  DbGui.NewFrame, DbCamera.NewFrame
  RenderSnapshot.Publish                game thread
     FrameHoist.Fold + FoldFog          <- the frame's ENGINE reads, FIRST and here only
     Fold = DbAnim.Settle, DbFeed.FoldFrame, TriggerHighlight.Enroll, SceneFeed.FoldWind
        DrawRecipe.Pump                    (may call MeshArena.Acquire, which takes the arena lock)
        DbFeed.TakeFrame -> FoldObjects, FoldParts
     DbTable.TakeDirty x4
     wait while the renderer still holds the previous frame   (a no-op after the fence)
     publish
  DbFeed.CloseViews
  DrawViews here, then the 2D UI recorded and flushed, in try/finally
  per view: SceneFeed.TickFromView, then DbGui.Draw (GUI) or SeamDraw.Pass (world)
     Pass = AlloyRenderer.DbWorldPass -> DbOrder, LatchFrameTarget, then DbDrawView
        the shadow bake, the particle/beam/halo enrolment, DrawOwned -> BeginOwnedFrame
        FramePump.RunDeferred (texture deletes, TexRegistry.Drain, PltPalettes.Create),
        MeshArena.Pump, PltColors.Upload, the passes
```

Every line of that is the game thread, and `DbDrawView` enters no context: the passes record into a command
list the backend submits.

`DbFeed.Present()` still exists and still works, but **nothing calls it**: it folds *and* draws, and the fold
has to run inside `RenderSnapshot.Publish` ahead of `TakeDirty` or it sees an empty dirty list. `SeamDraw`
says so in its own summary.

**The snapshot carries views, not records.** `RenderSnapshot.Frame` holds a `ViewRec[]` (camera matrices,
viewport, depth range, the scene handle, the world/GUI discriminator) and four dirty counts, and nothing else.
The renderer reads `SceneDb`'s columns **live**, and what makes that safe is the one-frame-in-flight rule, not
a copy. ADR 0028 section 5 describes the snapshot as carrying "changed world matrices, materials, bone
palettes, visibility"; as built it carries none of those. `DbFeed.Records.cs`'s R1-17 remark is the
authoritative statement of the contract and is worth reading before touching either side of it.

**There is no render thread.** The GL render thread retired with the GL backend (CX-313): the frame draws on
the game thread, and every "render thread" row below means the draw side of the boundary on that thread.

Of the three latent races that only arm with that thread, two are closed by the fence, which runs ahead of the
fold, and the third by the arena itself:

1. ~~**`RenderSnapshot.Publish` folds before it waits.**~~ `RenderSnapshot.AwaitDrained` is called first in
   `SeamDraw.OnBoundary`, so the fold for frame N runs with the renderer already parked instead of rewriting
   the persistent draw records while it still draws N-1. This is the "move the wait above the fold" fix, not a
   lock.
2. ~~**`DrawRecipe`'s table is unsynchronised.**~~ Its writers (`Intern`/`Fill`/`Pump` in the fold, and
   `DbAnim.TakeRange`'s `InternDynamic` for cloth that wants a mesh of its own, which runs from `DbAnim.Settle` inside the fold) are
   now inside the fence, and the draw side that reads the table (`AlloyRenderer.Db.cs`, `DbStage.cs`,
   `Casters.cs`, `DbInputs.cs`) runs outside it. The two spans are disjoint by construction. A writer added
   OUTSIDE the fold would re-open this, which is what `MeshArena.Dyn.cs` is really warning about.
3. ~~**`MeshArena`'s read API is lock-free against a locked writer.**~~ `Draw`, `Runs`, `Bounds` and `Alive` still
   take no lock, but each reads one row the arena lends, guarded by a sequence number and named by its tenant's id:
   a reader gets one mesh's words whole, or that the mesh is gone. `rust/cx_core/src/alloy/db/arena/shared.rs` has the
   rule and why it holds on a weak memory order.

Two things cross threads correctly today and must keep doing so: `MeshArena.Pump` (the only place frees land
and the mirrors go up, under the arena's lock) and `TexRegistry.Drain` (GPU only — it forgets the graveyard's names,
uploads at most 8 finished jobs and publishes them; it reads no engine memory and writes no
`SceneDb`). The texture decode worker (`cx-tex`) and the model parse worker (`cx-model`) see only value
records copied for them at the offer, touch no engine memory and no GPU object, and are both background
threads with no stop token — process lifetime, deliberately.

One priority inversion worth knowing about: `MeshArena.Acquire` (from the fold, game thread) and
`MeshArena.Forget` (from an eviction, game thread) take the arena's lock, which the draw side holds for the uploads
`Pump` makes. No level is cut under it: `MeshSimplify.Run` works on a copy of the mesh, on the `cx-lod-*` threads.

## The tables

### Records, handles and seam state

| Resource | Created by | Killed by | Context loss |
|---|---|---|---|
| The six `DbTable`s — `Scenes` 4096, `Objects` 65536, `Parts` 524288, `Cameras` 4096, `Tiles` 16384, `Lights` 16384 (`Db/DbTable.cs` over Rust's `record_table.rs`) | `DbTable.Alloc`, which also marks `Dirty.Created` | `DbTable.Free`, generation++ and `Dirty.Destroyed`. Objects: `ObjectSlots.ReleaseRecord` / `TileBuild.FreeObject` / `TextObjects.Destroy`. Scenes: `DbScene.Destroy`. Cameras: `DbCamera.Destroy`. Tiles: `TileBuild.Drop`. Lights: `TileBuild.FreeLights` | none — CPU only |
| The dirty lists (Rust's, read through `DbTable.DirtyIndex`/`DirtyAt`) | `DbTable.Mark`, appended once per slot per frame at the first bit | `DbTable.TakeDirty`, from `RenderSnapshot.Publish` after the fold | none |
| The draw seats (163840; Rust's `Seats` in `rust/cx_core/src/alloy/db/seats.rs`, whose columns C# reads in place through `SeatTable`) and the back-reference `SceneDb.PartSlot` | the frame's fold (`cx_core::alloy::db::fold`) on a dirty part that has a recipe and is not a panel's. A part that finds the table full stands in line and is asked again as seats come free | the fold: a part or its object destroyed, a tree that no longer has the part, an object that went to a panel. The seat is free at once and its tenancy never comes again | the record epoch bump in `AlloyRenderer.ContextLost`; the seats stay |
| The per-draw records in the Vulkan record and handle blocks (`VkColourState.Records`/`.TexH`) | `cx_core::alloy::db::stage::write` writes them in a pass, `AlloyRenderer.DbStage` for a new seat; `Issue.UploadDraws` hands the moved slots to the Vulkan frame | re-written when the part is marked dirty; the slot is unstamped by `UnstampRecord` at a reseat | the blocks go with the `VkColourState` the next device remakes; `AlloyRenderer.ContextLost` zeroes the GPU capacity `_recCapGpu` **and** bumps the record epoch (#242: the capacity so the next upload reallocates, the epoch so every record is rebuilt rather than assumed still on the GPU) |
| DB bone slots in the renderer's bone stage | `Skins::lay` (`cx_core::alloy::db::skins`), with owner `-2`, so that the engine path's two reclaimers skip it by construction | `Skins::bare` (`DbAnim.Unskin`), from the part going disabled/merged, a refused palette, and `DbAnim.OnRetire` walking the object's range | nothing to undo: the palettes (`cx_core::alloy::db::poses`) are Rust's memory and survive the device, and the GPU block is the `VkColourState`'s, which the next colour pass grows and refills from the stage, so the slots stay claimed |
| Bone CELLS inside those slots, for rigged dangly parts (`cx_core::alloy::db::cloths::cells`) | `Cells::take`, when a part first swings by its joints: a power-of-two run of 2..64 bones, cut from a slot of its own; the part's `PartBoneBase` is the run's ABSOLUTE first bone | `Cells::give`, from the part switching to stock motion, its node turning out Static, and the whole part range being forgotten on retire / tree change / LOD swap. The SLOT stays claimed — a DB bone slot is sticky by design, and the next rig of that size takes the cell | `DanglyBonesContextLost` asks for every one of them back; they are given back at the end of the next walk over the cloth, because that is where they are owned |
| The vtable block — all six tables in one `AlignedAlloc` | `Facade.Build` (`Seam/Facade.Vtables.cs`), once at boot | nothing: `Facade.DropTables` is self-check-only, and `IExtenderService` has no shutdown | n/a |
| The `CAurPart` vtable | `PartShell.Build`, via `ObjectFns.Register`'s `AfterTablesBuilt` | nothing | n/a |
| Facade shells — 0x4c0 object / 0x558 string / 0x518 scene / ≥0xe68 camera, each behind a `SeamHeader` | `Facade.Mint` → `SeamShell.Alloc` | `Facade.Retire` → `SeamShell.Retire` marks `StateRetired` and rings it; the `AlignedFree` only happens in the ring-eviction branch or in `SeamShell.DropAll` (self-check) | n/a — native |
| Part shells (`CAurPart*`), one per asked-for (object, part), chained off `SceneDb.ObjSeamPartShells` | `PartShell.For`, from the spare list first, the heap when it is empty | `PartShell.FreeAll(obj)` from `ObjectSlots.ReleaseRecord`: a world-only part is quarantined, then `Drain` zeroes `Magic` and moves it to the spare list. Spares are never freed, so they stay at the session's high-water mark (`spare` on the `[seam]` line). A part that was ever in a GUI scene, or in none, is held for the session | n/a |
| `CallBack` records (0x30 each) and the `CExoArrayList` behind the shell's +0x460 | `CallbackList.Add` | `CallbackList.Remove` per record; `CallbackList.FreeAll(shell)` from `ObjectSlots.Destroy` | n/a |
| The game's SafePointer back-ref array at shell +0x08, and the attachment list at +0x4a8 | the **game** reallocs them in place (the shell is handed out with capacity 0 so the first `realloc(NULL)` is the game's) | `Facade.NullSafePointers` and `ObjectSlots.FreeEngineList`: zero each target, index −1, then free on Linux. On **Windows the array is leaked and counted** (`SeamShell.NoteForeignArray`) because nwmain statically links its CRT | n/a |
| The scene member mirror behind `Scene+0x130`/`+0x138` | `SceneShell.Flush` (`NativeMemory.Realloc`), lazily off the `GetAurSceneObjectCount` hook | `SceneShell.Release` from `DbScene.Destroy` — it nulls the shell's two words **before** freeing the array, because the shell outlives the record by its quarantine | n/a |
| The interned native name table | `NativeNames.Of` (`Marshal.StringToCoTaskMemUTF8`, under `lock (_byName)`) | nothing, by documented design: one copy per distinct name, never freed, tens of kilobytes for the session. It is **process-wide, not per `ModelDef`**, so an entry outlives its model | n/a |
| Text documents (`TextObjects.Docs[]`, one per object index) and their line/quad/run arrays | `TextObjects.Create` | nothing is freed: documents are **pooled by index and never released** (an explicit `ponytail:`). `TextObjects.Destroy` frees the record and `Reset` returns the doc to ctor state on reuse, re-stamping `d.Owner` with the new generation | none — CPU only |
| `TextSlots._external` (the game's opaque cookie, keyed on the object index) | `SetExternalData` | `TextSlots.ClearExternal` at **both** create and destroy — "a recycled index must not hand the previous object's pointer to the next one's `GetExternalData`". This is the model the other index-keyed columns should follow | none |

### Models and geometry

| Resource | Created by | Killed by | Context loss |
|---|---|---|---|
| What the model cache holds (`rust/cx_core/src/alloy/assets/model_store.rs`: names, references, eviction order, chains, refusals), and C#'s list of `ModelDef`s by the place of their `ModelId` | `ModelCache.FileModel`, from `Publish` | `ModelCache.Evict`, from `Trim` (idle bytes past `models.budget`, default 192 MiB), `EvictLeastRecent` (from `TexRegistry.EvictPastBudget`, while textures pass the period's texture budget with no idle texture left) or `Clear` (a source change / module unload). `AreaEdge` reports the census and drops the read-ahead references; it releases nothing held | none — it owns no GPU object |
| Parsed `ModelDef`s | `MdlParser.Parse` on a `cx-model-n` worker | GC, once `Evict` has ended the id and every `Evicting` subscriber has dropped its strong references | none |
| The reads on their way (`model_jobs.rs`, by seat; C# keeps the rest of a job under its seat) and their two to six workers (`model_workers.rs`) | `ModelCache.Start`, which starts the workers the first time | a seat is free once `cxrs_model_jobs_next_done` gave it out, or a reload or `AbandonReads` dropped a job no worker has; one a worker has comes back stale and is dropped. The threads live for the process | none |
| Arena ranges, their content index and shortcuts, and their placements (one VMA virtual block per vertex format plus one over the shared element arena); all Rust's (`rust/cx_alloy/src/arena/`, `rust/cx_core/src/alloy/db/arena/`) | `MeshArena.Acquire`, `AcquireRaw`, `AcquireDynamic`, each placing its vertices and index runs best-fit in those blocks | `MeshArena.Release` last-ref queues the range; the kill is in `Pump`, which stamps every placement with the submit being recorded and parks it until `VkBackend.WhenPassed` reports that submit done, never while a command buffer may still draw those bytes. `Forget(ModelDef)` drops the model's shortcuts only and **releases nothing**, counting the ranges a part still holds | `MeshArena.ContextLost` forgets the device names, keeps the blocks, the ranges and the mirrors; a check's reset destroys and remakes the blocks |
| The arena's device buffers, one a vertex format and one of the indices | reserved whole at a store's first mesh and given memory in pieces as placements reach further ([ADR-0071](adr/0071-the-mesh-arena-grows-in-place.md)); made again, longer, on a device without sparse residency | the device's end: neither a freed mesh nor an area's edge gives a piece back |
| The arena's CPU mirrors, one a vertex format and one of the indices (`arena/mirror.rs`) | pages, made as placements reach them | an area's edge lets go of the pages past the last placement; a freed gap below it is reused where it lies | kept, deliberately |
| Mesh LOD levels | `MeshSimplify.Run`, twice per distinct mesh, on a copy of it: on the `cx-lod-*` threads, or in the load itself where those are off. Each level is kept only if it saves `MeshLod.MinSaving`; one the full arena refuses waits and is tried again when a place comes free | with the range | with the names |
| Dynamic (dangly/animmesh) ranges and the vertices of their parts (`cx_core::alloy::db::cloths::forms`) | `Work::take_form` asks for a range, and `DbAnim.TakeRange` → `MeshArena.AcquireDynamic` gives it after the call, with a per-part splitmix key so nothing dedups onto it | `Work::drop_form`, from the part switching its motion and from its object's retirement, tree change or LOD swap; `DbAnim.DropRange` then `MeshArena.Release`s the range. An answer that comes after the form went is given back at once. The private recipe row is only retired by `DrawRecipe.Forget` | with the arena |
| The dynamic patch queue | `MeshArena.WriteDynamic` (patches positions in the mirror under the arena's lock and recomputes the bounds, so the sphere follows the pose) | `MeshArena.Pump` — one buffer upload per moved range. The list holds 4096; a move past it is sent as a span of its store | with no device the list is emptied: a new one is sent every mirror whole |
| The part index space (`PartTree._free` — 17 size-class free lists, `_cursor`, `_cap`) | `PartTree.Alloc(n)`, rounded up to a power of two; refused past `SceneDb.MaxParts` | `PartTree.Release(first)` from `PartTree.Free(obj)`, which also `MeshArena.Release`s and `DropPlacement`s every part first. No compaction, at most 2× waste (an explicit `ponytail:`) | none |
| Draw recipes (`DrawRecipe` over the table Rust keeps, `cx_core::alloy::db::recipes`, max 65536), the stable half of a draw | `DrawRecipe.Intern(model, node)` → `Fill`, which takes one `MeshArena` reference and up to eight `TexRegistry` references | `DrawRecipe.Forget(ModelDef)`, wired by `DrawRecipe.Attach` to the model's eviction, retires each slot no part draws: its range and `TexId`s are released and the slot waits two `Pump`s (`Retiring`, `Cooling`) before it is reused. Room is made by evicting idle models, least recently used first: each `Pump` while under a sixteenth of the table or of `TexRegistry`'s slots is free (`MakeRoom`, at most `RoomPerFrame` a frame), and `DrawRecipe.AreaEdge` down to a quarter in use. `Spilled` counts a part refused while the table is full. Whoever keeps a recipe across frames keeps its `RecipeId`, whose hand-out number goes stale with the slot | the recipe is CPU state; the names it points at are the registry's |
| Content rows (`ContentTable` over `cx_core::alloy::db::content_table`), a material's parameters and palettes for a content pair | `ContentTable.Alloc` for a recipe, `ContentTable.ObjectRow` for an object's own uniforms | with the recipe, or with the object. While a device reads the rows, a row given back keeps its number and bytes until the submit that may still name it has passed | the table is CPU state, copied whole into the block the stages read |
| Placement / resident-mesh census (`ModelCache.Census`) | `NotePlacement` from `PartTree.Write`, `CombinePlan`, `MergeInto`; `NoteResidentMeshes(+1)` in `InsertModel` | `DropPlacement` from `PartTree.Free` and the two merge paths; `(−1)` in `Evict`. An unmatched drop is `_strayDrops` plus a named line | none |
| `MtrDef._cache` (parsed `.mtr`s, negative results memoised) | `MtrDef.Resolve`, under `lock (_cache)` | `MtrDef.Reset` for a material whose file changed, `MtrDef.Forget` at the module's edge. Unbounded in distinct material names until then | none |
| A parsed model's arrays (`KeptBlock` over a block of `cxrs_mdl_parse`, read through `Kept<T>`) | the parse, on the model worker; a late tangent pass copies its block and frees it at once | nobody by hand: the `ModelDef` or any one array of it holds the block. When the collector finds nobody does, `ModelCache.FrameEdge` (`FramePhase.Start`) lets go of it, on the game thread and never while a stage worker is out; a model worker then gives the memory back, and the next edge tells the collector. Once the client quits nothing is given back. A thread that runs beside the game says `GC.KeepAlive` behind its last read | none |
| Animation bindings and resolution memos (`ModelCache.Anim`) | `Resolve`, `Bind`, `Children`, lazily | `ModelCache.Forget(ModelDef)` from `Evict`; `ClearBindings` from `Clear` | none |

GUI content programs: `GuiPassVk`'s `Content` table keeps one program id per pair, and Rust's interface pass holds the program under it. A twin whose pair starts a new lane epoch is destroyed through the backend before its replacement is built, and `ContextLost` drops the table.

### Textures, PLT and text

| Resource | Created by | Killed by | Context loss |
|---|---|---|---|
| Texture registry slots (16384, SoA, open-address hash; Rust's `TexSlots` in `rust/cx_core/src/graphics/tex_slots/`, whose columns C# reads in place; behind one lock of Rust's, which every call takes for itself and which a decode worker takes too, to ask whether its slot still wants the image and to file a `.txi`) | `TexRegistry.Alloc` from `Acquire` or `Swap`. The key is **(lower-cased resref, atlas cell)** and nothing else — not the kind (asking for the same file as `Auto` and as `Plt` used to make two slots and two uploads) and **not the PLT scheme**, which lives per object and is resolved in the shader | `TexRegistry.Retire`, from exactly these places: `Release` dropping the last reference on a *failed* or detached slot, `Fail` on a slot released while it loaded, `Forget` for an unreferenced slot, `EvictPastBudget` off the idle LRU head, `RefusedForRoom` off the same head when the device refuses a texture for room, `Alloc` off the same head when every slot is taken, `ModuleEdge` for every idle slot (it detaches the held ones), `ApplyResets` for an unreferenced slot whose name a server's texture override reset (a held one reloads in place, under the same `TexId`), and `ContextLost` for an unreferenced slot. No object, scene, model or area edge touches it -- the `texreg` pass is registered with no `Revoke` on purpose | `TexRegistry.ContextLost` |
| The registry's Vulkan images and bindless indices | from `Finish`, from `Drain`: `TexRegistry.Upload` mints a Vulkan-only name and `cx_alloy::tex_device::jobs` makes its image, at once (`put`: one image for the chain, one level at a time) or over the transfer lane (`put_later`, whose table of images on their way `complete` or `abandon` empties); `MintHandle` wraps the name as the record tables' handle | the name goes to the graves from a retire, from a second upload of a slot, and from a result that came too late; `VkTextures.Forget` happens in `Drain`'s first loop. The handle goes with it, or at the last release | names and handles forgotten, graves cleared, images on their way dropped from the table, nothing deleted |
| Texels of textures that wait for device room (`KeptTexels` in `cx_host`, beside the table of their names) | `VkTextures.Create`/`BeginAsync` refused for room, then `Upload` level by level; an eviction (`tex_device::evict`), which reads its victims back and keeps the freed ones | with the name's entry: `tex_device::frame_end` once the image is made, `Forget`, `Clone` onto the name. An eviction that stops half way drops what it read of the rest | `Attach` drops them all |
| The decode workers, their queues and job buffers | `TexRegistry.StartWorker` (2 to 8 detached `cx-tex` threads of Rust's, `tex_workers` in `cx_host`, lazily on the first `Offer`); `Job.Data`, `Job.Sheet` and `Job.Ripple` from the decode | `Recycle` frees what the job still holds; `Drain` uses `try { Finish } finally { Recycle }` so an upload throw cannot leak the decode buffer. `Finish` and the game thread check the slot generation and image revision before publishing an upload. A texture reset advances the image revision while materials keep their slot references. The queues, their lock and the job numbers are Rust's, the jobs C#'s; the threads end with the process | every queue is dropped, and a job in a worker's hands when it comes back |
| The refused textures (`tex_slots/refused.rs`: per slot how often in a row, and a list of the slots that wait) | `TexRegistry.Fail` of a load that may be tried again. The registry loads each held one again itself once its wait is over (`LoadFailedAgain` in `Tick`, at most `AGAIN_PER_FRAME` a frame), so no holder has to ask: a second after a store that was locked, and after 1, 2, 4 ... 60 s for want of memory (`Failure`); it reads as `Failed` until its image is here | the slot's whole image lands, its load fails for good, its name is reset, or it takes another tenant. An area's edge and an idle texture that goes end the long waits, not the list; a slot is in it once | `TexRegistry.ContextLost` |
| The parts that wait for a texture (`tex_slots/deps.rs`, 1048576 edges) | `TexRegistry.AddDependent`, from `DbStageHandles`, and only while the slot is `Loading` — that is what bounds it | told once per slot at arrival, failure or reset; let go of when the slot is retired. Overflow is counted and said once: the part keeps its stand-in until something else dirties it | — |
| The PLT master palette (1.75 MiB CPU, `cx_alloy::tex_device::palette`, at one address C# reads) and its RGBA8 images | `PltPalettes.SetPalette` → `ReadTga` → `palette::fill` on the game thread; `PltPalettes.Create` counts another send in the frame's deferred work, and each pass's copy (`SendVk`) makes its own image the first time and takes the send | a copy keeps its image and writes over it; the pass that holds the copy lets it go. A refused send is tried again a move-back period later | `PltPalettes.ContextLost` forgets the name and marks the palette to be sent again, deletes nothing |
| Per-object PLT rows (`SceneDb.ObjPltRow`, 10 `ushort` per object) | `PltColors.SetRow` / `SetRows`, each marking `Dirty.Material` | **nothing** — see the gaps | — |
| The PLT row GPU block (the words of `cx_core::alloy::db::colours` + SSBO at `SsboSlots.Plt`) | `PltColors.Stage(slot, obj)` from `StageDbPart`; the SSBO on first `Upload` | `Clear(slot)` for a record whose diffuse stops being a PLT; `Stage` validates the object handle and `Clear`s on a dead one, counting `_badObj` | `PltColors.ContextLost` drops the SSBO; the CPU words survive and go up whole |
| Font atlases (`TextFonts`, `TextAtlas`) | `TextFontBake.Resolve` bakes a TTF with the client's own `stb_truetype` exports into an `AllocHGlobal` block; `TextAtlas.Upload` mirrors it as a Vulkan image keyed by the name the laid-out quads carry, and frees the staging block. A bitmap font instead borrows a **registry** name through `TexRegistry.Acquire` | `TextAtlas.Sweep`, at the head of the pump: a font nothing refers to any more has its image destroyed through the backend (`Forget`) and is counted. `TextAtlas`'s registry references are still never released, so a borrowed bitmap-font slot can never go idle or be evicted | — the images die with the device |
| Text quad/run buffers | `TextQuads.Build`, grown on the document and reused; the cache key is (stale bit, font epoch, grid generation) | nothing — they die with the pooled document, i.e. never. Invalidated, not freed, by `Stale`, a font epoch bump or a `GridGen` bump | none |
| The markup colour ring (`TextMarkup.Stack`, `_index`) | static | nothing: process-wide mutable state, a faithful port of the engine's own leak, and written by both the draw path (`Process`) and the measure path (`Skip`) with no lock | none |
| The movie plate (`MovieService.DrawVk`: one Vulkan image at the decoded frame's size) | `vk.CreateImage` on a movie's first frame, filled per frame by `vk.Upload` from the staged host rows | a frame-size change (a new movie) destroys the old image through the backend and makes a new one. Nothing else: no "movie ended" notice exists, so one image outlives the movie that made it | — the image dies with the device |
| The movie frame's staging rows (`MovieFrame.Rows`, one frame's bytes) | `NativeMemory.Realloc` in `MovieFrame.Stage`, grown when a frame is bigger than the last; filled by the hook on `GLRender::DirectCreateSubTexture` | nothing, by design: one frame's rows, kept for the session rather than freed on an edge the engine never reports | none — host memory |

### Indexes

| Resource | Created by | Killed by | Context loss |
|---|---|---|---|
| The visible-set index (`DbGrid`: 64×64 wrapping cells of one NWN tile, a static list per cell, one mover list, one unbounded list) | the fold (`cx_core::alloy::db::box_grid`), on `Dirty.Created`/`Xform` and retried until the sphere is real (a static filed with a zero sphere would be unbounded for the session) | the fold, as the object dies; `DbGrid.Reset` from `DbFeed.ContextLost`. A cell's box only ever grows, which costs a candidate and never a miss | via `DbFeed.ContextLost`, which marks every live object to be filed again |
| The hit index (`HitGrid`) and the per-object hit columns | `HitFeed.NoteObject` seeds the columns; `HitFeed.Fold` files the grid once per frame, from `DbAnim` after the world matrices are written and before `TakeDirty` | `HitGrid.Remove(o)` inside `HitFeed.Fold`, off the `Dirty.Destroyed` mark the table already carries — "nothing on destroy", deliberately | none — CPU only |
| Per-`MeshDef` triangle BVHs (`MeshBvh`) | queued when `HitFeed.NotePart` notes a mesh, built on the tree worker and filed by the game thread in `HitFeed.Fold`; a pick on a mesh still queued builds it on the spot | `MeshBvh.Evict`, subscribed to `ModelCache.Evicting` from `HitFeed.HookEviction` — lazily on first real use rather than at `Initialize`, because `ModelCache.SelfCheck` assigns `Evicting = null` partway through its own run and would drop an earlier subscription | none |
| The tile table and its cell map (`TileBuild._byCell`, `_statics`, `SceneDb.Tile*`) | `TileBuild.SpawnTile` / `PlaceStatic`, after `SetTileset` | `TileBuild.Drop(t)` from `DeleteTile`, from `Revoke` (the registry world walk) and from `Forget(ModelDef)` (a model eviction pulls every placement standing on it). `Drop` frees the tile's statics, its lights, its object and the record | none |
| Tile merge plans (`TileBuild._plans`, keyed on the `ModelDef`) | `TileBuild.Plan(ModelDef)` | `TileBuild.Forget(ModelDef)` only — kept across an area change on purpose, because the next area re-uses every tile model it shares with this one | none |
| The light table (`SceneDb.Lights`, `TileLightIds` stride 8) | `TileBuild.SetTileLights` / gob lights through the same path | `TileBuild.FreeLights` from `Drop`/`FreeObject`. `TileLightIds` holds ids and is explicitly **not** a contiguous run: `DbTable`'s free list is LIFO, so after the first area change two lights allocated together land out of order | none |
| The light rig's filed parts (131072, Rust) and `DbInputs`' emitter list | `DbInputs.PartCreated` from the part fold's `Dirty.Created`, and `RegisterTileLight` — idempotent in both directions, because a tile whose light both streams register would otherwise be two lights at one place | `DbInputs.PartDestroyed` from the object fold's `ObjectDied`, the part fold's `Dirty.Destroyed` and `TileBuild`; swap-with-last, so a walk of the table is a walk of what is live. `DbInputs.Reset` from `DbFeed.ContextLost` | via `DbFeed.ContextLost` |

## Deliberately no death edge

These are session-lifetime on purpose. Listed so they are not mistaken for leaks, and so the next person who
adds one knows the shape:

- **Every `SceneDb` column** (plain ones are Rust's memory, `rust/cx_core/src/alloy/db/scene_columns.rs`), the `DbTable` free lists, the draw seats' columns, `DbGrid`'s cells and links, `DbGui`'s four index arrays,
  the fold's lists of who waits and who has no seat (each part once in each), `DbFeed`'s view/visible arrays, `SceneFeed`'s per-scene stamps. Fixed size, type-init, cleared
  per record by `DbFeed.InitObject` / `DbScene.Create` / `DbCamera.Create` / `PartTree.Clear`.
- **The two `RenderSnapshot.Frame`s.** Grown once, reused forever; `DbSceneSelfCheck` asserts that a warm
  `Publish` allocates **zero** bytes, which is the NativeAOT rule for a hook (a collection on the game thread
  at the publish is a stutter).
- **`MeshArena`'s CPU mirrors and its per-format buffers**, keyed on content: an area change invalidates nothing
  in them, which is what makes the next area re-use every mesh it shares with the last.
- **Every `TexRegistry` slot**, for the same reason — the `texreg` pass is registered with no `Revoke` and the
  comment says why. A texture lives for the session, not for the area.
- **`TileBuild._plans`**, keyed on the `ModelDef` instance, so the next area re-uses every tile model it shares
  with this one. Its edge is `Forget` on a model eviction, which is wired.
- **The interned native name table.** One copy per distinct node/model name, never freed; tens of kilobytes for
  the session against a lifetime problem with no other cheap answer.
- **`TextMarkup.Stack`**, a faithful port of the engine's own process-wide colour-stack leak.
- **`SceneDb.CamBehavior`**, a `CAurBehavior*` the game allocated: ADR 0028 section 2 says CX never frees one.
- **The three workers** (`cx-model`, `cx-tex`, `cx-mdl`) and `SeamShell`'s vtable blocks. Background threads
  and boot-time native blocks; `Facade.DropTables` and `SeamShell.DropAll` exist and are self-check-only,
  because `IExtenderService` has no shutdown hook.
