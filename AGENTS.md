# AGENTS.md

**NWNCX:EE** (**CX** for short): an optional, drop-in **client** extender for NWN:EE — native bootstrap (`native/`), C# NativeAOT (`managed/`), and an active migration of core modules to Rust (`rust/`). This is the client (`nwmain`), never the server ([`DESIGN.md`](DESIGN.md)).

The Vulkan renderer is called **Alloy** (`managed/Alloy/`, namespace `CX.Alloy`); **vanilla** is the contrast (what the engine's own renderer draws). User-facing surfaces use **NWNCX:EE** / **CX** (`cx.cfg`, `cx.log`, `cx-launch`, `cx_managed.so`, `cx_*.shd`, `CX.*`); internal `CX*`/`CX_*` glue stays as-is (#530).

## Where things are

| File / Path | Holds |
| --- | --- |
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | Load path, adding a service, engine memory reads, the binary, server side, status |
| [`DESIGN.md`](DESIGN.md) | Optional client-only design, unified settings (`Knob<T>`) |
| [`BUILDING.md`](BUILDING.md) | Full build & run guide, CI, staged runtime, `where.sh`, Windows leg, build files |
| [`CODING_STANDARDS.md`](CODING_STANDARDS.md) | Coding rules, compiler analyzers (`tools/analyzers/`), comments & file organization |
| [`TESTING_STANDARDS.md`](TESTING_STANDARDS.md) | Rust tests/formal verification, C# self-checks, live harness, Vulkan validation |
| [`tools/gates/README.md`](tools/gates/README.md) | Repo gates run by `build.sh` and CI |
| [`docs/reverse-engineering.md`](docs/reverse-engineering.md) | `sym.sh` and Ghidra |
| [`docs/agents/issue-tracker.md`](docs/agents/issue-tracker.md) | Private internal planning in Plane (`bin/plane`), public reports on GitHub & Discord |
| [`docs/agents/domain.md`](docs/agents/domain.md) | Public wiki (`nwncxee/cx` wiki), post-mortems, and reference docs (`GLOSSARY.md`, `docs/adr/`) |

Repo skills under `.agents/skills/`: `nwn-cx-forensics` (frame dumps, NWSync textures/materials, `cx.log`, NWN decomp), `cx-discord` (`bin/discord-reports`), and `standards-reviewer` (diff review & FSR/TAA jitter walk).

## Build, verify & run

```sh
nix develop                                                   # pinned toolchain (.#ci and .#gates for CI)
./build.sh                                                    # enters nix develop if present; builds Rust/native/C# NativeAOT -> cx-linux-x64/
./run-demo.sh                                                 # boots staged extender in stub host + rot-gate check
tools/selfcheck/run.sh                                        # fast IL/JIT self-checks inside 2G cap (adds to run-demo.sh, never replaces AOT)
cargo test --manifest-path rust/Cargo.toml --offline          # Rust unit tests (CI also runs Miri over rust/)
tools/verify-verus.sh                                         # Verus deductive proofs over rust/cx_core (Kani runs on demand via kani.yml)
./check-shaders.py                                            # offline GLSL -> SPIR-V compile + spirv-val
tools/gates/run.sh                                            # repo safety gates
./sym.sh [-m] <pat>                                           # search client symbols (-m = mangled)
tools/live/run-live.sh                                        # headless real-client PASS/FAIL + screenshots (docs/live-harness.md)
nix develop .#win -c ./build-win.sh                           # cross-built Windows build (run for any new hook or offset)
```

End reports of work in a worktree or unchecked-out branch with `tools/where.sh <checkout>`. Rebuild first if it says anything other than `CURRENT`.

## Coding invariants

Read [`CODING_STANDARDS.md`](CODING_STANDARDS.md) and [`ARCHITECTURE.md`](ARCHITECTURE.md) before editing managed or native code. Compile-time checks live in `managed/BannedSymbols.txt` (RS0030) and `tools/analyzers/` (CX0001–CX0012); repo safety gates run via `tools/gates/run.sh`.

- Read engine fields through typed views in `CX.Engine`, never `*(T*)(ptr + EngineLayout.X)` ([`ARCHITECTURE.md`](ARCHITECTURE.md#engine-memory-reads)).
- Declare every setting as one `Knob<T>` in a `KnobGroup`, never a `CX_*` env var ([`DESIGN.md`](DESIGN.md#tuning-knobs-adr-0025-amending-0013)).
- Put new mutable state in its lifetime owner (`static` field holding a `...State` class) ([`ARCHITECTURE.md`](ARCHITECTURE.md#adding-a-service)).

## Hard rules

- **No decompiled code in the repository, ever.** Read the dump locally; write what it shows as prose, symbol names, addresses, and constants — never a quoted listing, pseudo-C, or Ghidra `param_N`/`iVarN` names.
- **Internal planning and research notes live privately in Plane (`CX`)** via `bin/plane` ([`docs/agents/issue-tracker.md`](docs/agents/issue-tracker.md)), never in `docs/` or public GitHub/Discord.
- **NEVER GUESS.** Verify engine behavior in Ghidra / the decomp.
- **Hook with funchook, NOT NativeHookRegistry.** Take Before/After/SkipOriginal semantics, not the server C# API.
- **Hot hooks allocate nothing.** Frame, render, and GL-stub hooks run on the render/main loop; input/network hooks are cold.
- **Reuse an existing message opcode; don't invent one.** Unknown packets are ignored server-side, keeping the extender optional.
- **Windows is a supported OS, not a follow-up.** New hooks/offsets ship with `_win` entries (`Nm`, `At()` + `rva`, `LinuxOnly`, `Hole`), `EngineLayout` rows + both OS values in `managed/Framework/Builds/`, and **`sret` argument order** (Itanium passes `(sret, this, ...)`, Win64 passes `(this, sret, ...)` — #456). Verify with `tools/abi/check-win-symbols.py` / `build-win.sh`. Deliberately Linux-only work declares so explicitly; silent omission is forbidden.
- **Check every bug report on Windows too** (`nwmain.exe` in Ghidra, `_win` symbols, Windows build column), or state `unverified` with what was tried.
- **A pass holds the one program field it draws with and no diagnostic-only one.** `/alloy bench` steps knobs, never a pass's program.
- **Shaders for what shaders reach; extender for what they can't.** Lighting/color = `.shd` overrides via hak/NWSync; shadows, render bugs, draw state = Alloy pass or hook.
