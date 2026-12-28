# AGENTS.md

**NWNCX:EE** (**CX** for short): an optional, drop-in **client** extender for NWN:EE — native bootstrap (`native/`), C# NativeAOT (`managed/`), and an active migration of core modules to Rust (`rust/`: `cx_core`, `cx_host`, `cx_vk`, `cx_alloy`, `cx_ffi`). This is the client (`nwmain`), never the server ([`ARCHITECTURE.md`](ARCHITECTURE.md)).

The Vulkan renderer is called **Alloy** (`managed/Alloy/`, namespace `CX.Alloy`); **vanilla** is the contrast (what the engine's own renderer draws). User-facing surfaces use **NWNCX:EE** / **CX** (`cx.cfg`, `cx.log`, `cx-launch`, `cx_managed.so`, `cx_*.shd`, `CX.*`); internal `CX*`/`CX_*` glue stays as-is.

## Where things are

| File / Path | Holds |
| --- | --- |
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | Load path, adding a service, tuning knobs (`Knob<T>`), engine memory reads, the binary, server side, status |
| [`BUILDING.md`](BUILDING.md) | Full build & run guide, CI, staged runtime, `where.sh`, Windows leg, build files |
| [`CODING_STANDARDS.md`](CODING_STANDARDS.md) | Coding rules, compiler analyzers (`tools/analyzers/`), comments & file organization |
| [`TESTING_STANDARDS.md`](TESTING_STANDARDS.md) | Rust tests/formal verification, C# self-checks, live harness, Vulkan validation |
| [`tools/gates/README.md`](tools/gates/README.md) | Repo gates run by `build.sh` and CI |
| [`docs/reverse-engineering.md`](docs/reverse-engineering.md) | `sym.sh` and Ghidra |
| [`docs/agents/workflow.md`](docs/agents/workflow.md) | GitHub Issues & Discord (`bin/discord-reports`), planning notes, old `CX-<n>` references, wiki, and reference docs |

Repo skills under `.agents/skills/` (symlinked at `.claude/skills` for Claude Code): `nwn-cx-forensics` (frame dumps, NWSync textures/materials, `cx.log`, NWN decomp), `cx-discord` (`bin/discord-reports`), and `standards-reviewer` (diff review & FSR/TAA jitter walk).

## Build, verify & run

**Default verification loop:** iterate with fast targeted checks below, then run `./build.sh` **once at the very end** when code or shaders changed. **Do not run `tools/selfcheck/run.sh`, `./run-demo.sh`, or `./build-win.sh` by default** — CI (`ci.yml`) runs all of them (including native MSVC Windows builds, gates, and Rust Miri/Verus) on every ready PR.

| When | Command |
| --- | --- |
| Iterating on C# (`managed/`) | `tools/selfcheck/run.sh --build-only` (fast IL compile + `BannedSymbols.txt` + CX0001–CX0015; no NativeAOT, no suite boot) and `tools/gates/run.sh --for <path>` |
| Iterating on Rust (`rust/`) | `tools/build-lock.sh rust cargo test --manifest-path rust/Cargo.toml --offline` (the lock is `build.sh`'s own: one Rust build at a time on this machine, because two exhaust its memory; add a test filter while iterating; `--offline` reads `~/.cargo/registry`: on a fresh one, run `cargo fetch --locked --manifest-path rust/Cargo.toml` once first; + `tools/verify-verus.sh` when touching verified `cx_core` proofs) |
| Iterating on shaders (`managed/Alloy/Shaders/`) | `./check-shaders.py` |
| Adding/changing hooks or offsets (`SymbolMap.cs`, `EngineLayout*.cs`, `Builds/*.tsv`) | `tools/abi/check-win-symbols.py` (<1s; checks `_win` exports, RVAs, `sret`) |
| Adding/editing a `SelfCheck` suite, or testing logic/GPU goldens covered by one | `tools/selfcheck/run.sh` |
| Final step (once, after code/shader edits are finished) | `./build.sh` (auto-enters `nix develop -f shell.nix`, runs gates, builds Rust/native/C# NativeAOT -> `cx-linux-x64/`; keeps staged build on docs/comment-only changes) |
| Only when editing `#if WINDOWS` / `bootstrap_win.c` / Windows linker code, or asked | `nix develop -f . win -c ./build-win.sh` |
| Only when explicitly asked | `CX_NO_BUILD=1 ./run-demo.sh` (CI runs it on every PR) |
| Only when a change must be verified in-game, or asked | `tools/live/run-live.sh` (headless real-client PASS/FAIL + screenshots, [`docs/live-harness.md`](docs/live-harness.md)) |

Also: `nix-shell` / `direnv allow` (pinned toolchain in `default.nix`/`shell.nix`; `nix develop -f . ci` and `nix develop -f . gates` for CI; `tools/update-pins.sh` updates `nix/pins.lock`) and `./sym.sh [-m] <pat>` (search client symbols, `-m` = mangled).

End reports of code work in a worktree or unchecked-out branch with `tools/where.sh <checkout>`. If it says `STALE` or `NOT BUILT` after code changes, run `./build.sh` once before reporting.

## Coding invariants

Read [`CODING_STANDARDS.md`](CODING_STANDARDS.md) and [`ARCHITECTURE.md`](ARCHITECTURE.md) before editing managed or native code. Compile-time checks live in `managed/BannedSymbols.txt` (RS0030) and `tools/analyzers/` (CX0001–CX0015); repo safety gates run via `tools/gates/run.sh`.

- Read engine fields through typed views in `CX.Engine`, never `*(T*)(ptr + EngineLayout.X)` ([`ARCHITECTURE.md`](ARCHITECTURE.md#engine-memory-reads)).
- Declare every setting as one `Knob<T>` in a `KnobGroup`, never a `CX_*` env var except `CX_MANAGED` for native bootstrap ([`ARCHITECTURE.md`](ARCHITECTURE.md#tuning-knobs)).
- Put new mutable state in its lifetime owner (`static` field holding a `...State` class) ([`ARCHITECTURE.md`](ARCHITECTURE.md#adding-a-service)).

## Hard rules

- **New code is Rust-only unless C# is necessary.** Write new features, services, state machines, parsers, and hook logic in `rust/` (`cx_core` for pure/Verus-verified logic, `cx_host` for live hooks/runtime, `cx_vk` for the Vulkan backend -- the device, its objects, submits and the swapchain -- `cx_alloy` for Alloy render passes ported to Rust, and `cx_ffi` for the C ABI). Only edit `managed/` when touching an existing unmigrated C# subsystem (e.g., `Alloy/`, `Rhi/`), adding a thin `RustHost` bridge / `Knob<T>` declaration / self-check (`managed/Graphics/Vulkan/VkBackend*.cs` is such a bridge over `cx_vk`: device work goes in Rust, not there), or when a C#-only runtime surface makes C# unavoidable — do not add new standalone logic or services in C#.
- **No decompiled code in the repository, ever.** Read the dump locally; write what it shows as prose, symbol names, addresses, and constants — never a quoted listing, pseudo-C, or Ghidra `param_N`/`iVarN` names.
- **Internal planning and research notes stay private, outside the repository** ([`docs/agents/workflow.md`](docs/agents/workflow.md)), never in `docs/` or public GitHub/Discord.
- **Engine behavior is verified, not assumed.** Before code or a diagnosis depends on how the engine behaves, check it in Ghidra / the decomp.
- **Hook with funchook, NOT NativeHookRegistry.** Take Before/After/SkipOriginal semantics, not the server C# API.
- **Hot hooks allocate nothing.** Frame, render, and GL-stub hooks run on the render/main loop; input/network hooks are cold.
- **Reuse an existing message opcode; don't invent one.** Unknown packets are ignored server-side, keeping the extender optional.
- **Windows is a supported OS, not a follow-up.** New hooks/offsets ship with `_win` entries (`Nm`, `At()` + `rva`, `LinuxOnly`, `Hole`), `EngineLayout` rows + both OS values in `managed/Framework/Builds/`, and **`sret` argument order** (Itanium passes `(sret, this, ...)`, Win64 passes `(this, sret, ...)`). Verify hooks/offsets locally with `tools/abi/check-win-symbols.py` (<1s); only run `build-win.sh` locally when touching `#if WINDOWS` / `bootstrap_win.c` / Windows linker code or when asked (CI builds Windows natively on every ready PR). Deliberately Linux-only work declares so explicitly; silent omission is forbidden.
- **Check every bug report on Windows too** (`nwmain.exe` in Ghidra, `_win` symbols, Windows build column), or state `unverified` with what was tried.
- **A pass holds the one program field it draws with and no diagnostic-only one.** `/alloy bench` steps knobs, never a pass's program.
- **Shaders for what shaders reach; extender for what they can't.** Lighting/color = `.shd` overrides via hak/NWSync; shadows, render bugs, draw state = Alloy pass or hook.
