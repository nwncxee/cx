# Coding standards

The rules every change to `managed/` follows. **New code is Rust-only (`rust/`) unless C# is necessary** — `managed/` is in active migration to Rust, so only touch C# when modifying an unmigrated subsystem (`Alloy/`, `Rhi/`, and what `Graphics/` holds besides the Vulkan backend, which is `rust/cx_vk` behind the `VkBackend` shim), exposing a thin `RustHost` bridge / `Knob<T>` / self-check, or when a C#-only runtime surface requires it. A rule the compiler can check is a build error (ADR 0031), and the rest are checked in review. `AGENTS.md` holds the workflow, the hard rules, the Windows rule, and the gates.

## A bad pattern fails the build

- **A rule the compiler can check is a compiler error.** A call that must go through one helper is a line in
  `managed/BannedSymbols.txt` (RS0030). A pattern that is no single symbol is a rule in `tools/analyzers/`.
  `managed/.editorconfig` makes both errors. A gate is for what the compiler cannot see.
- **Ban recurring footguns where helpers exist.** When a helper is meant to be the single choke point for a risky call
  or a review catches a recurring bug-prone pattern, consider adding a `BannedSymbols.txt` line or analyzer rule and
  moving existing callers onto the helper.
- **One legal home.** Only the helper a ban names disables RS0030, under `managed/Framework/`, with
  `#pragma warning disable RS0030 // <why>`. CX rules are never switched off.
- **Tests follow `TESTING_STANDARDS.md`**, which holds the testing rules, among them that no test reads source text.

## A place in memory has a name

- **Only `managed/Framework/` adds an offset to a pointer (CX0001).** Elsewhere the build refuses `p + n`, `p - n`,
  `p += n`, `p++`, `(nint)p + n`, `(long)p`, `((float*)&v)[i]`, `((float*)p)[k]`, `(&v.f)[i]`, `&p[i]` and
  `Unsafe.AsPointer(ref p[i])`. Reading a value as `px[i]` on a pointer of the right type is fine.
- **Engine memory reads through a view.** Declare the row (`Field<T>`, both OS values in the build file) and read
  the generated member.
- **Our own memory is a record.** Use a struct of named fields (`Vector3`, `Matrix4x4`, a nested struct), or an
  `[InlineArray]` of a named element for N like things indexed by a real index.
- **No blobs.** A generic `StrideN` struct, an `[InlineArray]` of bytes or floats read at hand-picked indices, or a
  record kept as lanes of a flat array (`a[i * 3 + k]`) is a field nobody named. `fixed` buffers fail the build
  (CX0002).
- **One layout, one declaration.** A hand-written struct does not restate a generated view, and two structs do
  not describe one GPU block.
- **A push-constant block is a named struct (CX0007).** `CommandList.PushConstants` staged from a span of ints,
  floats or bytes -- a collection expression, or `MemoryMarshal.AsBytes` of a primitive span -- is refused: declare
  the block's members and push `MemoryMarshal.AsBytes(new ReadOnlySpan<T>(in x))`.
- **A range is tested by `Bounds`, never by a sum (CX0010).** Under `managed/Graphics/` and `managed/Rhi/`, an
  integer sum on either side of `<`, `<=`, `>` or `>=`, or a local declared as one, is refused: an offset near the
  top of its type wraps `at + n > size` back inside and the device reads past the buffer. Use
  `Bounds.Inside(at, n, size)`, or `Bounds.InWords` for a Vulkan buffer range, which also asks for whole words.
  A sum tested against zero is a sign test and passes; self-checks are exempt.
- **A pass's buffer grows through `HeldBuffer`, each to its own size (CX0011).** A method outside `HeldBuffer` that
  takes a `ref BufferId` and calls `CreateBuffer` is refused, and so is a `HeldBuffer` call whose size field another
  buffer in the method shares, or a buffer array's element held to anything but the same element of a size array. A
  grow flag or a shared capacity remakes a late buffer at the size another was given, and the GPU reads past it.
- **A layer joins the composite resolved over frames or shifted by the jitter (CX0012).** A type marked
  `[ComposedLayer]`, such as `PostChainVk.GlowInput`, is built only by its own factories (`Resolved`, `Shifted`, `None`):
  a `new`, a `with` or a `default` of it anywhere else is refused. A layer drawn on a jittered frame and laid over
  as it is moves by the jitter every frame, and a still view shimmers under FSR and TAA.
- **A setting changes through `Knob<T>.Set`, never a raw `.V =` write (CX0013).** Outside `Knob<T>` and self-checks,
  writing `.V` directly skips clamping, `Changed` callbacks, server-hold tracking and `KnobFile.Arm()`, so the change
  works in-session and vanishes on restart. Call `Set(value)` for every persisted setting, or `SetTransient(value)`
  when an unpersisted live write (live drag preview before release, fault stand-down, clamp guard inside `Changed`)
  is intentional. Movable/resizable UI windows declare and save their geometry through `CX.Ui.WindowPlacement`.
- **Per-area state lives in `AreaSlot<T>` (CX0014), and reset handlers stay wired (CX0015).** Mark per-area value-type
  structs `[AreaState]` (value-type fields only, zero-init = safe) and store them in `AreaSlot<T>` so `AreaClock.Advance()`
  on `PassRegistry.Global.Revoke()` wipes every field automatically; storing an `[AreaState]` struct directly in a field
  or giving it reference-type members is refused (CX0014). Every `PassLifecycle` registration must declare `Revoke`
  explicitly (a handler, `PassLifecycle.AreaScoped`, or `PassLifecycle.NoRevoke(reason)`), and any static parameterless
  `*Reset`/`*Revoke`/`*AreaEdge` method under `managed/Alloy/` with no caller or delegate registration is refused (CX0015).
  In Rust (`rust/cx_core`), use `area_world::{AreaEpoch, AreaSlot, AreaOwned}` or a drop-and-replace `*Area` struct.
- **A Framework container holds layout, not logic.** No Framework method takes a layout offset, a stride or a
  header size as a parameter: the offset comes from the type (a field, `sizeof(T)`, a view row). An offset the
  memory itself stores, such as nuklear's command `next`, is data and may be passed.
- **Only `managed/Framework/` builds a span from a raw pointer.** A view builds one from its count row, and a
  `NativeBuffer<T>` from its allocation. `new Span<T>(ptr, n)` elsewhere checks nothing, because the caller wrote
  `n`. CX-284 bans it; until then, review refuses a new one. Slicing, pinning and `BinaryPrimitives` over an
  owner's span are fine.

## Threads and the host

- **Only the files CX0003 lists issue GL.** Alloy renders on Vulkan; elsewhere the build refuses a `Gl.*` call
  or a captured entry point, and constants, `Gl.Init` and a null check are fine. The list is the bindings, CX's
  own UI windows on the vanilla renderer, the engine's model views and texture path, and the uniform shim with
  its callers; it lives in `tools/analyzers/EngineGl.cs` and `tools/gates/gl-confined.sh` keeps it honest.
- **The Vulkan queues submit and wait in Rust (`rust/cx_vk/src/device/sync.rs`), reached from `VkBackend.Execute.cs`,
  `VkBackend.Diagnostics.cs` and `VkBackend.Present.cs` alone (CX0004).** There are three timelines: the graphics
  one, which every submit signals and every lifetime waits on, and the async compute queue's and the transfer queue's,
  which only a graphics submit's join waits on. A submit, hold, wait, readback, low-latency sleep, screen acquire or
  present export called elsewhere is refused: go through `Submit`, `HoldForPresent`, `WaitSubmitted`, `WaitFor`,
  `FinishInFlight`, `Screen` or `Present`; CPU work that waits on a submit is `CommandList.WhenDone`. In Rust,
  `tools/gates/rust-queue-sync.sh` keeps the Vulkan calls themselves (submit, wait, acquire, present) to
  `rust/cx_vk/src/device/{sync,latency,present}.rs`.
- **The device is the backend's (CX0005).** A `cxrs_vk_*` export -- the Rust backend's C ABI, which is how every
  Vulkan, VMA and FidelityFX call leaves managed code -- called outside `managed/Graphics/` is refused: record the
  work on the seam (`managed/Rhi/`). VMA's virtual blocks (`cxrs_vk_tc_vblock_*`) touch no device, so the family
  is the one exception, in the files CX0005's `Allowed` names -- the mesh arena, which places meshes in a number
  line. The seam's types are data, not calls, and are free anywhere.
- **The world's depth is reversed (CX0006).** A world pass tests `WorldDepth.Nearer` or `NearerOrEqual` and clears
  to `WorldDepth.Clear`. GL's less and less-or-equal tests, a clear to a literal 1 and a depth test that names no
  comparison are refused outside the backend; the casters, shadow cascades and the GUI keep GL's depth through
  `GlDepth`, in the files CX0006's `Allowed` names (ADR 0053).
- **No regex reads a sampler declaration (CX0008); `VkGlsl.Opaques` does.** It lexes the stage, so a comment,
  doubled spaces, a second declarator on a line and an array type all answer correctly, and it hands back each
  declaration's name, binding and bind kind. A pattern naming `uniform` or `binding` beside `sampler` or `image`
  is refused outside that reader and the files CX0008's `Allowed` names, which rewrite every declaration or read
  the general global ones `Opaques` does not answer for. A self-check pinning a line of CX's OWN embedded stage
  text with `Contains` is a different act and is not refused: there the oracle is the text this repo ships, so the
  shapes a content override may use never arise, and a rename that breaks the bind breaks the pin with it.
- **A cache file is read and written through `CacheFile` (CX0009).** It checks each file's length and hash on read and
  writes through a temporary name, so a damaged or half-written file is a miss, never geometry. Under
  `managed/Alloy/` and `managed/Graphics/`, a binary file read whole and any file opened to write (`File` and
  `FileInfo` writes, a `FileStream` or `File.Open` with no `FileAccess.Read`, `RandomAccess.Write`) are refused
  outside `CacheFile` and the frame snapshot CX0009's `Allowed` names; self-checks are exempt. CX's own folders
  come from `UserFolders`, and `Native.DefaultUserDirectory` is banned outside the two that need the pre-main answer.
- **A render target's alias lane is an `AliasLanes` member.** Two targets share one allocation when their
  `Alias` strings are equal, so a lane is declared once, in frame order, and never spelled at the call site;
  `tools/gates/alias-lanes.sh` refuses a literal, the goldens excepted.
- **A thread blocks through `BlockingWait.Sleep(ms, why)`.** The game's main thread never blocks.
- **No tasks.** The extender has no async path, so the `Task` and `ValueTask` types are banned.
- **The environment is read through `HostEnv`.** A setting is a knob, never an environment variable (ADR 0025).
- **Per-thread GC allocations are read through `AllocMark`.** Self-checks measure with `AllocMark.Start()` / `.Delta()` (flushing the thread's SOH allocation context against `dotnet/runtime#134724`); live telemetry reads `AllocMark.TelemetryBytes()`.

## Comments and file size

Keep XML `<summary>` comments concise (typically 1–3 lines) describing the current contract, not ticket history.
Inside method bodies, avoid noisy comments; reserve inline comments for genuine footguns — a magic offset/opcode,
a non-obvious ABI requirement, or an ordering hazard. Prefer promoting a magic number to a named `const` with an XML
doc over an inline comment. `ponytail:` markers may note a known ceiling and its upgrade path.

Keep `.cs` files focused by responsibility; split overgrown files into `partial` files or sibling classes (the way
`AlloyRenderer` is split) when a single file starts mixing distinct jobs.

## Rust module layout and state ownership

The Rust workspace enforces inward dependency direction at the crate boundary (`cx_core` <- `cx_host` <- `cx_vk` <- `cx_alloy` <- `cx_ffi`):

- **`rust/cx_core/src/`** (pure `#![no_std]` + `alloc`, Verus-verified domain logic) is organized by domain folder:
  `alloy/{assets,core,db,pass,seam,sims}/`, `anim/`, `camera/`, `formats/`, `framework/`, `graphics/{rhi,vk}/`,
  `math/`, `nui/`, `perf/`, `services/`, and `ui/`. Keep `cx_core` as one Cargo crate so `tools/verify-verus.sh`
  verifies it in a single invocation, and split each domain into small, focused submodules rather than monolithic
  per-phase files.
- **Shared math lives in `cx_core::math`** (`scalar.rs`, `geom.rs`). Domain modules must import `no_std` scalar,
  vector, and quaternion helpers from `crate::math`, never from unrelated feature modules (`nui`, `camera`, `anim`).
- **`rust/cx_host/src/`** is split into `engine/` (ABI, build registry, symbol resolution, generated views/vtables),
  `platform/` (clock, filesystem, OS image identity, random, SDL, sync), `runtime/` (service host, hooks, frames,
  knobs, logging, policy), and `services/<domain>/` (`alloy/`, `anim/`, `camera/`, `graphics/`, `hotkeys/`, `hud/`,
  `nui/`, `perf/`, `system/`, `ui/`, `workshop/`, `world/`).
- **`rust/cx_vk/src/`** (`#![no_std]` + `alloc`, the Vulkan backend on `ash`) is split into `device/` (open and probe,
  the queues' timelines, present, latency, timing, faults), `resources/` (images, buffers, memory, aliasing, the
  transfer queue, retirement), `pipeline/` (shader modules, layouts, pipelines and their cache, descriptor sets),
  `execute/` (the recorded list's translation, barriers, uploads, FSR and depth of field) and `toolchain/` (the
  Vulkan loader, shaderc, VMA), with `api.rs` the surface `cx_ffi` exports. Its pure rules live in
  `cx_core::graphics::{vk,rhi}` and are called, never restated; it owns no thread, so the C# shim schedules workers
  onto its thread-safe entry points.
- **`rust/cx_alloy/src/`** (`#![no_std]` + `alloc`) holds Alloy's render passes written in Rust, one folder per pass
  (`ssao/`), above the backend: a pass owns its targets and pipelines on a `cx_vk::Device` (through the
  `PassDevice` trait, so its tests run on a fake device) and records into the shared stream encoder
  (`cx_vk::execute::encode`), whose bytes the C# frame splices into its command list in place. Its pure decisions
  live in `cx_core::alloy::pass`. The how-to is the crate's own documentation (`src/lib.rs`).
- **One lifetime owner per Rust host service, per `cx_vk` module and per `cx_alloy` pass (`tools/gates/rust-statics.sh`).** Put a service's mutable state in a
  `...State` struct (`LazyGlobal<SpinMutex<FooState>>`, `SpinMutex<FooState>`, or `AreaSlot<T>` / `AreaOwned<T>` for
  area-scoped state) and trampolines in `AtomicPtr` / `...Hooks`, rather than loose top-level `Atomic*` or `static mut`
  globals. New service files start at baseline 0.
- **`rust/cx_ffi/src/`** mirrors the same domain folders (`alloy/`, `anim/`, `camera/`, `formats/`, `graphics/`,
  `host/`, `nui/`, `perf/`, `services/`, `ui/`) as thin C-ABI adapters for C# coexistence.
