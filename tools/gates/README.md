# Gates


Each gate is `tools/gates/<rule>.sh`, run by `tools/gates/run.sh` from `build.sh` and CI.
The gates run side by side; `run.sh --for <path>` keeps the gates whose first `# reaches: <globs>` line matches `<path>`,
and a gate with no such line reaches every path.
`run.sh --list` names the gates it would run. An unfinished cleanup is a `<rule>.baseline` ratchet (`tools/gates/ratchet.sh`): it may only
shrink, and a row naming a file that is no longer in the tree fails -- an allowance nothing can spend hides
the cleanup that earned it.


- `knob-refs.sh`: a `<group>.<knob>` key in a string literal under `managed/` naming no declared `Knob<T>`
  fails; a key `Settings.RetiredKeys` lists (cx.cfg drops it on read) is named on purpose and passes.
- `knob-effect.sh`: a knob declared `Effect.Live` whose every reader takes `Boot`, or one declared
  `Effect.Restart` read through `V` outside the file it is declared in, fails. The declared effect is what the
  panel badge and the chat reply promise, so a reader on the wrong one is a promise nothing keeps. A read is
  attributed to its declaration by qualifier, class or file; a bare read of a field several classes declare
  (`Size.V`, `Fov.V`) names no one declaration and counts against `knob-effect.baseline`, which may only
  shrink. `python3 tools/gates/knob-effect.py -v` lists each such read.
- `engine-views.sh`: outside `Framework/`, `ptr +/- EngineLayout.X` fails when row X has a view member; a
  `not-an-offset:` marker on a line that dereferences `ptr + 0x...` fails.
- `statics.sh`: a file under `managed/Alloy` or `managed/Services` with more non-readonly `static` fields
  than `statics.baseline` allows fails; a static auto-property with a `set` or `init` accessor counts as one. Free:
  `static readonly`, `const`, static methods and computed properties, an `AreaSlot<T>` epoch-guarded per-area owner,
  and a lifetime owner -- a plain field whose type is a `...State` class declared under `managed/`.
- `rust-statics.sh`: mirrors `statics.sh` for `rust/cx_host/src/services/`, `rust/cx_vk/src/` and `rust/cx_alloy/src/`. Their mutable state
  belongs to a single lifetime owner (`LazyGlobal<SpinMutex<...State>>`, `SpinMutex<...State>`, `...Hooks`, or
  `AreaSlot<T>` / `AreaOwned<T>`), not loose top-level `Atomic*` or `static mut` globals; `AtomicPtr` trampolines
  and `KnobRef` keys are free, and cx_vk and cx_alloy may name the owners through `cx_host::platform::sync::`. Counts against
  `rust-statics.baseline`, which may only shrink (new files start at 0); `python3 tools/gates/rust-statics.py -v`
  lists each counted static.
- `rust-test-locks.sh`: inside any `#[cfg(test)]` module under `rust/` (cx_vk included), when two or more `#[test]`
  functions call `reset_for_test()` (directly or through a local test helper), every such test must acquire a shared
  test mutex (`static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());` / `.lock()`) so parallel `cargo test` cannot
  race on global state.
- `gl-confined.sh`: a file named in CX0003's `Allowed` that is not in the tree fails. The RULE -- GL only in
  the files that keep it -- is CX0003 (`tools/analyzers/EngineGl.cs`), which the compiler checks because it can
  tell a constant from an entry point and an `Init` guard from a call; this gate does the one thing the compiler
  cannot, and refuses a permission that outlived its file. The list is read out of `EngineGl.cs`, never restated.
  The only GL CX keeps draws CX's own windows on the engine's renderer in a session Vulkan refused, plus the
  stubs for the entry points the engine itself imports; new work records on the seam (`managed/Rhi/`, `CX.Rhi`).
  GL enum numbers the engine's own data speaks are `EngineTokens`, not an entry point, and need no permission.
- `vma-confined.sh`: a file named in CX0005's `Allowed` that is not in the tree fails. The RULE -- the device is
  the backend's -- is CX0005 (`tools/analyzers/VulkanDevice.cs`), which the compiler checks because it can tell an
  extern from a managed wrapper of the same prefix: outside `managed/Graphics/` a call to a `cxrs_vk_*` export, the
  Rust backend's C ABI, is refused, and the one exception is VMA's virtual-block family (`cxrs_vk_tc_vblock_*`),
  which touches no device, in the files that keep books on it (the mesh arena). This gate refuses a permission that
  outlived its file; the list is read out of `VulkanDevice.cs`, never restated. The seam's types are data, and are
  free anywhere.
- `rust-queue-sync.sh`: a `queue_submit2`, a queue, device, fence or timeline wait, an `acquire_next_image`, a
  `queue_present` or a `latency_sleep` call under `rust/cx_vk/src/` outside `device/sync.rs`, `device/latency.rs`
  and `device/present.rs` fails. Those files own the timelines every lifetime waits on and the acquire ring, so a
  second path hands out signals nothing waits on; it is the Rust half of CX0004, which holds the C# shim to the
  exports that reach them. `rust-queue-sync.py` names the calls, the homes and each exception with its reason
  (today one: `api.rs` idles the device before a self-check drops the FSR and DoF contexts), and an exception whose
  call is gone fails too.
- `vk-native-versions.sh`: the shaderc or VMA NuGet package version in `default.nix` (`nugetShaderc`, `nugetVma`)
  differing from the one in `managed/cx_managed.csproj` (the `PackageReference`, the `PackageDownload`, and the
  version inside the path the VMA library is copied from) fails. A Nix shell stages the libraries from
  `default.nix` and a release runner from the csproj's publish, so PR CI never runs the second: a bump in one
  file alone would first fail on a tag.
- `deps-fetched.sh`: a `build/deps/` path that `build.sh`, `build-win.sh` or `build-win-native.sh` reads, itself or through a
  script it runs, with no `tools/deps.py` line that unpacks it fails. PR CI restores `build/deps` from a cache and a
  release does not, so a dropped fetch would first fail on a tag.
- `alias-lanes.sh`: an alias argument under `managed/` that is a string literal rather than an `AliasLanes`
  member fails, as does `Alias = "..."`. Equal alias strings make two render targets SHARE one allocation, so a
  lane is a declaration in `Alloy/Core/AliasLanes.cs` (which says which targets are in which lane, in frame
  order) and a typo must not buy a second allocation in silence. Any parameter named `alias` declares one, so
  `ImageDesc`'s 11th positional and each pass's own `Target` helper are covered by the one rule;
  `managed/Alloy/Golden/` is exempt, its goldens inventing lanes to test the sharing itself.
- `selfcheck-isolation.sh`: an unguarded `*SelfCheck*`, `*ApprovedExamples*`, `*Regressions*` or `*Check.Run` call inside an
  `IExtenderService`'s `Initialize`/`Init*` method fails; every test runs through `[SelfCheckSuite]` or `SelfCheckGuard.Run`
  (skipped on real player launches unless `CX_SELFCHECK=1`, isolated by a config snapshot) and boot safety gates through
  `SelfCheckGuard.Isolate`.
- `mirror-sizes.sh`: a C# struct under `managed/` whose written size disagrees with its fields fails -- a self-check pin
  (`Unsafe.SizeOf<T>() == N`, `sizeof(T) == N`) or the `(N bytes)` of its doc comment. `mirror-sizes.py` lays the struct out
  as the runtime lays out a sequential one (primitives, enums by their underlying type, fixed buffers, literal-length
  inline arrays, positional record structs, nested structs), so a field added to an FFI mirror fails here rather than
  when the self-check suites boot. A struct it cannot lay out (explicit layout, a pack, a generic, an auto-property, an
  inline array sized by a constant) is not guessed at: its pin and its comment are only compared with each other.
  `python3 tools/gates/mirror-sizes.py -v` lists each struct read; `--self-test` runs the reader on known layouts.
- `server-neutral.sh`: `managed/` naming a specific server or its content (SoW, Westgate, Arelith) fails;
  describe it generically. `Framework/Product.cs` (the hosting URLs) is exempt.
- `ui-theme.sh`: enforces standardized CX UI theming and context menus under `managed/Services/`. Services must
  use `CX.Ui.ContextMenu` (which automatically inherits `radial.*` context-menu settings and `Theme` / `NativeChrome`)
  rather than constructing raw `CascadeMenu` instances (except the explicit engine allowlist), and must pass a live
  `Skin?` (or deliberate `UiChrome.FlatOnly` opt-out) rather than literal `null` into `UiChrome.*` / `Tooltip.DrawThemed`.
- `media-size.sh`: a file under `media/` over 300 KB fails; compress it to WebP (a clip to animated WebP: GitHub cannot show a WebM).
- `workflows.sh`: a workflow under `.github/workflows/` that actionlint or zizmor (offline) refuses, or a composite action under `.github/actions/` that zizmor refuses, fails --
  bad YAML or expressions, an unknown runner label, a shellcheck warning in a `run:`, a cache that feeds a
  release, a checkout that keeps its token.
- `no-flake.sh`: a `flake.nix` in any directory, or a workflow, composite action or script calling `nix` against
  this repository as a flake (e.g. `nix develop` without `-f`, `.#<attr>`, `--inputs-from`), fails. Nix copies
  every tracked file of a flake's repository into the store on each commit and edit; plain Nix files
  (`default.nix`, `shell.nix`, `nix/pins.nix`, `nix/pins.lock`) avoid that.
- `ssbo-bindings.sh`: an `std430` or `scalar` STORAGE block's binding, a `SsboSlots` constant at or past `SsboSlots.Budget` (16, the
  storage-buffer descriptors `VkBackend` allocates per set -- it reads the budget, so the two are one number),
  or a numeric SSBO index passed straight to `BindBufferBase`/`BindBufferRange` under `managed/` fails.
  Every point lives in `Alloy/Core/SsboSlots.cs`: 0..7 persistent and exclusive, 8..15 shared by readers that
  bind before they draw; `SsboSlots.Check` and `check-shaders.py` pin the GLSL to it, and the Vulkan probe
  (`rust/cx_vk/src/device/probe.rs`) refuses a device that seats fewer while the engine still has its GL. The
  qualifier alone does not say which budget a block answers to, so each gate matches on the declaration kind.
- `ubo-bindings.sh`: a `std140` or `scalar` UNIFORM block's binding (or one on the layout macro a block whose layout
  follows the device takes its qualifier from), or a `UboSlots` constant, at or past `UboSlots.Budget` (12, Vulkan's
  guaranteed `maxPerStageDescriptorUniformBuffers`, which `VkBackend` allocates per set), or a numeric
  uniform-block index passed straight to `BindBufferBase`/`BindBufferRange` under `managed/` fails. Every point lives in `Alloy/Core/UboSlots.cs`: 0..2 persistent and exclusive, 3..11 shared by
  passes that bind before they draw; `UboSlots.Check` pins the GLSL to it and `Std140.Pin` pins each block's
  members to the struct that stages them.
- `uniform-blocks.sh`: a loose `Gl.Uniform*` call site under `managed/` counts against
  `uniform-blocks.baseline`, which may only shrink. Alloy's Vulkan uniform blocks are
  filled in Rust (`cx_alloy::frame`), so every site left is the vanilla CX-UI path drawing on the engine's own renderer, where
  sampler units are opaque and count too; `python3 tools/gates/uniform-blocks.py -v` lists each site.
- `gpu-frees.sh`: an immediate `Gl.Delete{Textures,Buffers,Framebuffers,VertexArrays,Renderbuffers,Samplers}`
  call site under `managed/` fails. Alloy's objects are Vulkan's, destroyed through the backend, which holds a
  freed one past its submit ring, and the GL that stays owns its objects for the session -- so
  `gpu-frees.baseline` is empty and the ratchet now refuses every site;
  `python3 tools/gates/gpu-frees.py -v` lists any it finds.
- `span-ptr.sh`: a `new Span<T>(p, n)` / `new ReadOnlySpan<T>(p, n)` outside `managed/Framework/` counts against
  `span-ptr.baseline`, which may only shrink. Two arguments is always the pointer constructor (the array one takes
  one or three), and a caller-supplied length checks nothing -- `.Slice(i * size, size)` on it is the pointer plus
  an offset ADR 0031 refuses. A view builds its span from its count row and a `NativeBuffer<T>` from its
  allocation; `python3 tools/gates/span-ptr.py -v` lists each site.
- `lane-index.sh`: an `a[i * N + k]` read outside `managed/Framework/` counts against `lane-index.baseline`,
  which may only shrink. A record flattened into lanes asks every reader to know the stride and which lane is
  which, and a wrong `k` stays inside the array; a record type with named fields (`Vector3`, `Vector4`,
  `CullPlane`) and an array of it says the layout once, and `MemoryMarshal.Cast` reinterprets a byte buffer
  that arrives from outside. The stride is what makes it a lane read, so lane 0 (`a[i * N]`) and the
  transposed `a[at + k * N]` count too -- one read spelled three ways must not count three ways. An
  allocation length is a size, not a lane; `python3 tools/gates/lane-index.py -v` lists each site.
- `compiler-rules.sh`: a `#pragma warning disable` or `SuppressMessage` of a `CX` rule, an RS0030 pragma outside
  `managed/Framework/` or with no `// <reason>` on its line, or a `NoWarn`/severity override lowering either in build config, fails.
- `local-paths.sh`: a home directory, mount point or personal checkout path in a tracked file fails
  (`docs/adr/` exempt); a machine's paths go through `tools/paths.py`.
- `compute-pipes.sh`: a `ShaderDesc(ShaderStage.Compute ...)` or a `CreateShader(ShaderStage.Compute ...)` anywhere
  under `managed/` fails; a compute pipeline, from GLSL or from SPIR-V, is `VkBackend.CreateCompute`, which hands
  Rust the SPIR-V to build the stage and the pipeline from and to free the module.
- `gob-external-data.sh`: a read of `Gob::externalData` under `rust/` (`external_data()`, `external_data_ptr()`) or
  `managed/` (`ExternalData`, `GetExternalData()`), or the `GobExternalData` row in either, fails outside the files the
  gate lists. The pointer is untyped, and on some level-up page gobs it is an address on the engine's stack, so a
  virtual call on it crashes the client.
- `piece-links.sh`: a raw `ObjSeamAppendHead`/`ObjSeamAppendNext`/`ObjSeamAppendOwner` read or write under
  `managed/` outside `SceneDb.Pieces.cs` and its self-check fails. The columns are keyed by record INDEX, so a
  second link of one index rings the list and every walk over it then runs forever on the game thread:
  `SceneDb.PieceLink` refuses that shape, a second owner and a link that closes a cycle, and `SceneDb.Pieces`
  walks with a cap, a ring check and each piece's next link latched before its body runs.
- `version-line.sh`: a string literal under `managed/` that IS the version line (`#version 460 core`), outside
  `ShaderStages.cs` and the self-checks whose hand-written literal is their oracle, fails: `ShaderStages.Version` is its one
  declaration, so a stage composed in C# and a stage spliced into a shipped library open with the same line. The
  first line of a stage's own text -- a `.glsl` file, or a multi-line GLSL literal -- is GLSL, not a declaration.
- `pipe-features.sh`: a string literal under `managed/` that starts with a pipeline feature prefix the tally counts by
  (`vk grass `, `vk particles `, `vk probe `, `vk CX window `, `CX window `) fails outside `Rhi/PipeFeatures.cs`;
  a label takes its prefix from `PipeFeatures`, so a rename cannot leave the by-feature count at zero.
- `world-depth.sh`: a world depth read decoded as GL's (`d * 2.0 - 1.0`) or tested against GL's far plane (1.0) fails --
  in a `.glsl` under `managed/Alloy/Shaders/`, in a helper a world depth reaches through a parameter, or in a GLSL string
  in C# -- and so does a `.glsl` linearisation written anywhere but `cx_depthlin.glsl`'s `CxDepthViewZ`, or C# working the decode's
  terms from the planes anywhere but `WorldDepth.Decode`. The world depth samplers are a list in `world-depth.py`; a new one goes on it.
- `depth-confined.sh`: a file named in CX0006's `Allowed` that is not in the tree fails. The RULE -- GL's depth test and
  clear only in the files that keep GL depth (casters, shadow cascades, the GUI), and no depth test without its
  comparison -- is CX0006 (`tools/analyzers/DepthConvention.cs`).
- `sdl-keymod.sh`: a `Kmod` constant declared outside `SdlKeymod` fails; the SDL modifier masks live once (#398).
- `hold-draw-only.sh`: the loading hold (`LightmapBake.Hold.cs`) is a picture over the frame and keeps nothing from
  the engine or the server. A reference to `CGuiAreaLoadscreen::Update` as a hook target anywhere under `managed/` or
  `rust/`, an engine hook installed from the hold's file, or an `OnSendAreaLoaded` that does not begin with
  `Forward(msg);` fails. Withholding the AreaLoaded send broke server scripts (#452); pausing the engine's load
  screen held back input, drive packets and the load-screen-finished GUI event.
- `sampler-regex.sh`: a file named in CX0008's `Allowed` that is not in the tree fails. The RULE -- no regex reads
  a GLSL sampler or image declaration -- is CX0008 (`tools/analyzers/SamplerRegex.cs`), which the compiler checks
  because it can tell a regex pattern argument from any other string and can fold a pattern held in a `const`: a
  pattern naming `uniform` or `binding` beside `sampler` or `image` is refused (`RustHost.GlslOpaques`
  lexes the stage and answers with each declaration's name, binding and bind kind) outside the files that REWRITE
  every declaration or read the general global ones. A `Contains` pin on CX's own embedded stage text is not a
  read of a declaration and is not refused (`CODING_STANDARDS.md` says why). This gate refuses a permission that
  outlived its file; the list is read out of `SamplerRegex.cs`, never restated.
- `cache-io-confined.sh`: a file named in CX0009's `Allowed` that is not in the tree fails. The RULE -- a file under
  `managed/Alloy/` or `managed/Graphics/` read whole or written goes through `CacheFile`, which checks each cache file's
  header on read and writes through a temporary name -- is CX0009 (`tools/analyzers/CacheIo.cs`); self-checks are exempt,
  and the frame snapshot, a diagnostic and not a cache, is allowed. The list is read out of `CacheIo.cs`, never restated.
- `content-fixtures.sh`: a `cx_fix*` stage the C# self-checks translate that `tools/content_stage.py`'s `FIXTURE` lacks, or the reverse, fails: the two translations answer to one set of stages.
- `face-normal.sh`: a `.glsl` under `managed/Alloy/Shaders/` that flips a back face's normal inline
  (`gl_FrontFacing ? n : -n`, its negated spelling, or the sign a caller multiplies by) fails, and so does a lit
  main that stops taking its shading normal through `CxFaceNormal`. The flip is one declaration, in
  `cx_lightfrag.glsl`, which a GPU golden runs on the device; a second copy compiles fine and answers to nothing.
  `ALLOWED` in `face-normal.py` names that file and the content stand-in `cx_content_f.glsl`, which the GUI twin
  builds without the light library and so cannot reach the function, and `FLIP_CALLERS` names the lit mains.
- `air-mains.sh`: an air main (a `cx_air*.glsl` with a `main` under `managed/Alloy/Shaders/`) that does not include
  `cx_air.glsl` or call each look `MAINS` in `air-mains.py` names for it, outside a comment, fails, and so does one that
  defines such a look itself (a macro or an overload), a main the list does not name, or one it names that is gone. The looks are `cx_air.glsl`'s, which the air goldens run on the device; a
  main that composes its own compiles fine and answers to nothing.
- `golden-glsl.sh`: a golden under `managed/Alloy/Golden/`, or in any file under `managed/Alloy/` that extends `GpuGolden`, declaring a `CX_*` constant a shipped shader declares (splice it
  with `GpuGolden.Declaration`), indexing `uIn`/`uOut` with a literal stride (use `CX_GOLD_IN`/`CX_GOLD_OUT`), or a shader
  comparing a light record's `w` with 128 (ask `CxLightIsStatic`) counts against `golden-glsl.baseline`, which may only shrink.
- `shader-table.sh`: a `.glsl` under `managed/Alloy/Shaders/` whose text is not the one `ShaderOracle.tsv`'s `source` row
  recorded, or that has no row, or a row whose file is gone, fails in CI and warns elsewhere, so an unfinished shader still
  builds. `ShaderOracle.SelfCheck` compares what the shaders compile to and stays the judge of that. `tools/shader-table.sh`
  re-records the rows from a failing self-check run.
- `sky-schema.sh`: `tools/sky/schema.tsv` is the one declaration of the sky block. A generated file it
  disagrees with -- `managed/Alloy/Shaders/cx_se_block.glsl` or `rust/cx_core/src/alloy/sky/schema_gen.rs` -- fails, as
  does a schema row the generator refuses; `python3 tools/sky/gen.py` rewrites both. So does a hand-written block size
  that disagrees: `BlockFloats` in `managed/Alloy/Pass/SkyEngine.cs` and the length `docs/shader-overrides.md` gives.
