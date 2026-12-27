# Architecture


Load path (the "hard work", you never touch it):

    LD_PRELOAD libcx.so  (native/bootstrap.c: constructor fires on load)
      -> dlopen cx_managed.so  (C# NativeAOT shared lib)
      -> CxInit()  ->  ServiceHost.Run()
                           - discover every IExtenderService (reflection, sorted by InitOrder then name; the seam is first)
                           - construct each + Initialize(log, hooks)
                           - HookService.Commit() installs all hooks at once

Read before working in the area: `docs/owned-resource-lifetimes.md` (what creates and kills each owned table, per scene layer),
`managed/Alloy/Core/AlloyGate.cs` (session-atomic Alloy refusal verdicts), `docs/audio.md` (Steam Audio behind the engine's OpenAL).
Every file under `managed/Alloy/Shaders/` is GLSL under a `cx_*` resref <= 16 chars -- the hak limit, so each
is overridable as `<resref>.shd` -- embedded in the Rust library (`rust/cx_core/build.rs`, read through `cx_core::alloy::shader`), translated and compiled to SPIR-V at runtime (`cx_core::graphics::vk::glsl`, shaderc).
Which program is made of which stages is one table (`cx_core::alloy::shader::program`); `cx_alloy::programs` builds from it, tries
the texts a program falls back through and holds the modules. A pass in C# has a program by handle (`SlotPrograms.Get`) and reads
what it declares to fill its blocks and bind its images, by the plan Rust makes of those declarations and binds by itself
(`cx_alloy::colour::declared`); a draw's texture goes to Rust as the engine's name, looked up and marked drawn as its set is made. Resolving a text asks the resource chain and is the game thread's; building
one takes only text, so a server's content pairs are read on the game's thread and compiled on a thread `cx_alloy::programs::worker`
owns and joins before the device goes. What a frame's binds read is staged into one uniform arena Rust owns
(`cx_alloy::frame::arena`): C# reads its offsets and bytes through the head it is lent, and calls only to rewind it, to stage the
pass or the engine block anew, or to give back a pass that was not recorded. A program's loose block is laid out from its own modules
(`cx_alloy::reflect::Loose`) and stays in Rust: no member's offset is known to C# but the caster cuts' two and what a compute stage hands over as it loads. The `CxEngine` block's layout and its noise index are
Rust's (`cx_alloy::frame::engine`): C# reads the engine's values into `EngineBlockPacked` and hands them over. A world program's loose block (lit,
unlit, content pair, its caster) is filled there too (`cx_alloy::frame::fill`): C# gathers the values into term structs
(`AlloyRenderer.VkTerms.cs`), those a pass shares once for the pass and those of a bind at the bind, and one call fills and stages the
block; a bind whose terms are byte for byte its program's last keeps the slice without a call. A term is added to a struct on both
sides and written in `fill.rs`; one that can move inside a pass goes in `BindTerms`. An effect (a sky dome, the storm, the
water, the lens, the grass, the air, the sprites, a velocity pass, the lightmap's bake, a native stage's own pass) has a struct of its own in `cx_alloy::frame::effect`, where one list says each term's type and uniform;
its pass fills the C# mirror (`RustHost.AlloyEffects.cs`) and makes one call a block (`AlloyRenderer.VkEffects.cs`), or one for a
run of draws that differ in a member or two; an effect's compute stage (the weather's cull, its crowns, its surface maps, the grass's scatter, the air's dust) is one
call too, which stages the block and resolves the set as a draw's. A draw's set is resolved by the Rust record that draws it, never in C#. A compute stage that shades or lights (the deferred walk
and its helpers, the froxel table, the light volume, the blended foliage's light, the fog) is filled and bound by
`cx_alloy::frame::dispatch`: `AlloyRenderer.VkDispatch.cs` reads what the dispatches recorded together share once, and one call a
dispatch fills its block, stages it with the pass block and resolves its set by `cx_alloy::deferred::plan`. All of the table is compiled ahead of its first draw (`cx_alloy::programs::warm`): the
shipped texts on that thread from when the window opens, then, as the world's renderer is made, whatever content changed. FSR 3.1's and FidelityFX DoF's shaders
are the exception: AMD's GLSL, compiled when `build.sh` runs (`tools/ffx/`) and bound by AMD's backend, so
`check-shaders.py`, the SSBO and UBO slot gates and the `cx_*.shd` contract never see them; they change through
`native/ffx/sdk-1.1.4.patch`.

**The frame's fold.** What the scene database had marked since the last frame becomes draws in one place, `cx_core::alloy::db::fold`: it
seats and unseats parts, files objects in the grid, and hands C# a list of the rest (`SeatTable.Fold`, done line by line in
`DbFeed.Records.cs`). A frame with nothing marked and nobody waiting makes no call; any other makes one, and one more per 4,096 lines, for
parts that wait for a mesh, and where a line C# has yet to do reads a seat the fold is about to move. The seats
(`cx_core::alloy::db::seats`) and both grids (`cx_core::alloy::db::box_grid`) are Rust's, read by C# in place. Who may write when:

| What | Written by | Read by |
|---|---|---|
| a seat's part, recipe, tenancy, the free list, the chains, the counts | Rust, in a call of the game thread's | anyone between two calls (`Lent<T>`: C# cannot write them) |
| the rest of a slot's `RouteGate` | C#: the game thread, or the one route worker whose range has the slot while the game thread waits | the same |
| the clocks | Rust in a call, and C#'s game thread for what it changes itself | anyone between two calls |
| the grid | Rust, in a call of the game thread's | a query, which is such a call |

Two waits are bounded. Of the parts that wait for a mesh, a frame asks for 16,384, in turn when there are more. Of those that found no free
seat, it looks at 16,384 while seats are free, and one that has died takes no seat from those behind it. When a line throws, the lines behind it
are done with the next frame, which first folds what was marked since over rows that were walked already.

A line names its slot and its part, since the table may be ahead of it: do a slot's columns between its `Seat` line and its next `Vacate`.

**The stage of a pass.** The route gives the parts of a pass in ranks, and each worker takes a share of them (`StageShare`, the game thread
alone under 512 parts). A share is two Rust calls. `cxrs_stage_share` gives a part at rest the batch row it had and names the others; C#
resolves those (`StageDbPart`: textures, colours, the pair it draws with), and `cxrs_stage_write` writes their records, bounds, caster
verdicts and rows (`cx_core::alloy::db::stage`). A part that is at rest is staged in full once in 64 frames all the same, and a record that
changes then is a write nobody marked: it is logged. Who may write when:

| What | Written by | Read by |
|---|---|---|
| a slot's record, bounds, caster words, settled row, texture words | the one worker whose share has the slot, in a pass | the same; anyone between two passes |
| what a share leaves for the whole pass: records to send, casters, bounds, counts | that worker, on its own piece of each list | the game thread, once every worker is done, in the order of the shares |
| a slot's palette rows, its class and its wash; anything that logs, allocates or makes a GL name | the game thread. A worker that meets one leaves the part to it, its handles as they were | anyone in a pass |
| the pose palettes (`cx_core::alloy::db::poses`) | the game thread: solved into a table of their own, and one call a pass puts what moved into the pair | anyone in a pass |

The game thread does not leave a pass while a worker is in it. A worker the system held (the PC slept, its core went
to somebody else) goes on at whatever it was about to write, and no check in front of a write tells that word from a good one. So a late
worker is waited for, a share nobody began is the game thread's, and between two passes every column is the game thread's alone: that is why
the pose tables may move and models may be freed there. A wait of half a second is logged.

A worker that hangs must not hang the game: after five seconds, in which the time the PC slept does not count, the frame goes on without
it as after a share that throws. Until it is out (`StagePool.Quiet`) the game thread stages alone, no model is freed and no pose slot is
given away, for it may read either whenever it goes on. What it writes then may show for a frame: the first pass after it is out is staged
from nothing (`StagePool.LateOut`) and replays no bucket kept from before. It may write between the cut and the batches too, so these go by
what the cut answered and by the seats of the route, which no worker writes; the rest of a row only says what the draw looks like.

A share that throws breaks the pass (`StageBroke`). Nobody knows then which of its parts were written and which were only resolved, so none
of the lists count: the records' epoch moves, the game thread stages the pass alone and from nothing, which marks every record, bound and
caster, and whoever keeps something made of them (shadows, boxes, who waits for a texture) is told that it moved. The workers then rest for ten seconds, and come back three times a session at most.


## Adding a service


Drop a class implementing `IExtenderService` in `managed/Services/`; it is discovered and wired
automatically, no registration. New features, services, and hook logic go in `rust/` (see `AGENTS.md`);
C# hook handlers are `[UnmanagedCallersOnly]` statics installed through `HookService.Install` / `Chain`.

Trampolines must be static; mutable state must not be loose. New state goes in the one **lifetime owner**
for its lifetime -- a `static` field holding a `...State` class in C#, or a `...State` / `...Hooks` / `AreaSlot<T>`
owner in Rust (`rust/cx_host/src/services/<domain>/`, `rust/cx_vk/src/`, `rust/cx_alloy/src/<pass>/`) -- so a reset (context loss, stand-down, area change) replaces
the object instead of remembering forty fields. `static readonly`, `const`, `KnobRef`, `AtomicPtr` trampolines, and
the owner itself are free; loose mutable statics are refused by `tools/gates/statics.sh` (C#) and
`tools/gates/rust-statics.sh` (Rust).

### A window that replaces a stock panel

A server can turn a stock panel off with NWScript's `SetGuiPanelDisabled` (the map, the inventory, the spellbook, the
journal and so on). A CX window that takes a stock panel's place has to stay off with it, or CX hands its players
what the server withheld from everyone else.

Name the panel on the window and the framework does the rest:

```csharp
new Window(0, 0, 0, 0) { StandsFor = GuiPanel.Spellbook, OnPanelDisabled = CloseIt, ... };
```

- `UiHost` reads the engine's own record once a frame (`cx_host::services::ui::gui_panels`, no hook and no copy).
  While the panel is disabled the window is not drawn and is offered no input, whatever its own state says.
- `OnPanelDisabled` runs once as the block starts. Close what is open there, so nothing reappears when the server
  enables the panel again.
- `PanelTarget` names the object the window shows, for a server that disabled the panel for one object (the map
  windows give the area). Without it the window answers only to a disable that names no object.
- The server may open a panel it has disabled (`PopUpGUIPanel`). A window it can open records
  `GuiPanels.OpenedOverDisable(panel)` as it opens and returns that from `ServerOpened`. An examine the server sends is
  such an open too, without the flag `PopUpGUIPanel` sets (`ExamineDoc.OverDisable`).
- Where the player opens the window, ask `GuiPanels.RefuseOpen(panel)` first. The block alone would hide the
  window, but the refusal is what sends the server `GUIEVENT_DISABLED_PANEL_ATTEMPT_OPEN`, as the stock panel does.
  This matters most where a CX hook replaces the stock open function outright, because the stock function is where
  the engine asks.

## Tuning knobs

There are no `CX_*` environment variables (the one exception is `CX_MANAGED`, which the native bootstrap reads
before managed code exists). Every setting is declared once as a `Knob<T>` in a `KnobGroup` (key, label, kind,
range, default, tier, effect, help); the settings panel (`/settings`, or the main-menu gear), `cx.cfg` (beside
`nwn.ini`, off-default keys only), and `/<group> <knob> <value>` chat commands (gated by `general.commands`,
off by default; `/settings` and `/mods` exempt) are three views of that declaration. `/knobs` prints every
declaration, and General → About's *Copy my settings for a bug report* puts the same text on the clipboard.

## Engine memory reads


Read engine fields through the typed views in `CX.Engine`
(`new CNWCCreature(obj).Stats.FirstName`), not `*(T*)(ptr + EngineLayout.X)`.
A view member exists once its row is typed: `Field<T>` in `EngineLayout*.cs`, where `T` is
the primitive, the target's view for a pointer to a class, or a value type (`Quat`);
`count: n` makes it an embedded array (`Span<T>`), `embedded: true` an inline record (its address), and a
`stride` row gives the class `this[i]` over records laid end to end. A class the engine frees under us is
listed `TRANSIENT` in the generator and its view is a `ref struct` (#193). Concept members
go in a hand-written `partial` of the view.

Call engine functions the same way: the signature is declared once, `[Fn("R(T name, ...)")]` on
the `SymbolMap` symbol or `sig:` on a `vtbl.*` row, and the generator emits `EngineFn.X`, the
`XFn` pointer type, `hooks.InstallX(&OnX)` / `hooks.ChainX(...)`, and `view.X(...)` for a
`View this` first parameter; `sret(View this, ...)` (or `sig: "sret(...)"`) orders the hidden buffer per OS. No
hand-written `delegate* unmanaged` outside `Graphics/` unless its parameter list differs per OS, it is a
callback with no symbol, or it needs `[SuppressGCTransition]`. `build.sh` refuses a bare hex const anywhere
in `managed/` that does not say `not-an-offset:` on its line.

`build.sh` regenerates `Framework/Engine/Views.g.cs` (`tools/engine/views.py`); never edit it
by hand, and settle a merge conflict in it by rerunning the script. `tools/gates/engine-views.sh`
refuses `ptr +/- EngineLayout.X` outside `Framework/` once row X has a view member, so the
rule is checked rather than remembered. **Touch a file, port its reads** -- no backlog beyond that (CX-30). Views inline to the raw load, so hot loops use them
too; resolve an `EngineFn` pointer once into a static field there.

## The binary is your map


The client binary (`python3 tools/paths.py NWN_BIN`) is an
**unstripped** ELF (~24k dynamically-exported functions). You hook by name, no
offset hunting.

The engine renders via OpenGL/GLX/X11 (SDL is static -- symbols appear, no `libSDL` in ldd), and goes on
running that code with Alloy on: `NullGl` makes SDL open a Vulkan window and routes every GL entry nwmain
imports to a CX stub, so the session has no GL context and Vulkan presents (`VkBackend.Present`, a shim over the
Rust backend `rust/cx_vk`, which owns the device and the swapchain). Alloy is
Vulkan's alone -- a refused probe (`VkBackend.Refusal`) stands it down and the engine's own GL renderer draws
(ADR 0033).

The window's Vulkan surface is `VK_KHR_win32_surface` on Windows and `VK_KHR_xlib_surface` on Linux, and on Linux
that is deliberately the only one: the engine's SDL opens an X11 window, so a Wayland desktop reaches CX through
XWayland, and a window on any other SDL subsystem gets no surface: there is no Wayland or XCB path, which nothing
here could exercise.

## The server side


CX is client-only. A server that wants a CX packet implements its receive end in its own extender
(NWNX/Anvil); a server that does not simply ignores it. The engine classes (`CNWSMessage` and friends) are
the *same classes* on client and server, so server-side struct/field knowledge transfers; the hook mechanism
does not (the client uses funchook). Shadows over Westgate's server is the reference implementation of the
hotkey, UI-policy and nameplate packets (`docs/hotkeys-server-contract.md`, `docs/ui-policy-contract.md`).

## Status


A live hook proves out via `cx-launch`: watch for "first frame presented -- hook is LIVE". There is no
whole-extender opt-out (ADR 0025): every feature has a master toggle, and "no CX" is an uninstall.
macOS (`DYLD_INSERT_LIBRARIES`) is blocked by the notarized app's hardened runtime until re-signed (do last).
