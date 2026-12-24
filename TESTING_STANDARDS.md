# Testing standards

Test rules and verification surfaces; build & run commands live in [`AGENTS.md`](AGENTS.md) and [`BUILDING.md`](BUILDING.md).

## Rust core (`rust/`)

- **Unit & boundary tests:** `cargo test --manifest-path rust/Cargo.toml --offline` (also run by `./build.sh`; `--offline` reads `~/.cargo/registry`, so on a fresh one run `cargo fetch --locked --manifest-path rust/Cargo.toml` once first). Back FFI boundaries, decoders, and parsers with real fixtures or byte-level roundtrips.
- **Miri (UB & FFI safety):** `tools/miri.py` runs in CI (`ci.yml`'s `rust-miri` job) when `rust/` changes, on the pinned nightly `rustup` toolchain it names (`default.nix` ships stable `1.95`); run it when changing `unsafe`/FFI (`tools/miri.py <filter>` for a few tests). It takes the tests of every module of `cx_ffi`, `cx_host`, `cx_vk` and `cx_alloy` whose source holds `unsafe`: only `unsafe` can cause what Miri finds, and `cargo test` runs the rest. None of them opens a real Vulkan loader or device (`cx_alloy` passes run on `fake::FakeDevice`).
- **A Miri test is small:** Miri interprets a loop iteration at hundreds of times its native cost, so a test there crosses the `unsafe` boundary with the smallest fixture that reaches it. The runner fails one that costs over 15 s on Miri's own clock, which counts work and reads the same on every machine: shrink the fixture, or mark a test whose cost is safe code `#[cfg_attr(miri, ignore = "why")]`.
- **Verus & Kani:** `tools/verify-verus.sh` verifies deductive proofs in `rust/cx_core` (`cfg(verus_keep_ghost)`), run in parallel in `ci.yml`'s `rust-verus` job. Kani bounded model checking runs on demand via `.github/workflows/kani.yml` (`cargo kani -p cx_core`) when touching verified core modules or before a release.
- **Non-vacuous specs:** Keep `requires` / `ensures` clauses readable and meaningful — never write vacuous preconditions (`requires false`), over-constrained `assume()`s, or trivial postconditions that don't actually constrain the output.

## C#, native, and Alloy

- **Test surface:** The stub host that `./run-demo.sh` boots (no GPU, no engine) for every self-check; the real client run headless by `tools/live/run-live.sh` from a staged `cx-linux-x64/` for anything only the game can show. The user's own client, saves, and settings are never a test surface.
- **AOT & fast JIT self-checks:**
  - `tools/selfcheck/run.sh --build-only` compiles `managed/` to IL (running analyzers and `BannedSymbols.txt`) in seconds without booting suites — use this while iterating on C#.
  - `tools/selfcheck/run.sh` boots every self-check suite in a JIT host — run it locally when adding/editing a `SelfCheck` suite or verifying logic/GPU goldens covered by one.
  - `./run-demo.sh` boots the staged NativeAOT build in the stub host (plus rot-gate and config-isolation checks); both `./run-demo.sh` and `tools/selfcheck/run.sh` end with `>> <n> SelfCheck lines, none failed` and list any `SKIPPED` suite.
  - CI (`ci.yml`) runs `./run-demo.sh` and `tools/selfcheck/run.sh` (in parallel, parity-checked), `build-win-native.sh`, and `tools/gates/run.sh` on every ready PR, so routine local changes only need fast targeted checks while iterating and a single `./build.sh` at the end (see [`AGENTS.md`](AGENTS.md)). Use `CX_NO_BUILD=1 ./run-demo.sh` when explicitly running the demo against an already-staged build.
- **Shaders:** Run `./check-shaders.py` after shader changes, and after moving a shader's name or a constant it reads between C# and Rust. CI runs it in the `gates` job.
- **Live & Windows:** See [`docs/live-harness.md`](docs/live-harness.md) for `tools/live/run-live.sh` (`--ladder`, `--stock`), and [`BUILDING.md`](BUILDING.md) for `./build-win.sh`, `./run-proton.sh`, and `tools/live/run-proton-live.sh`.
- **Vulkan validation:** `tools/vk/validate.sh` runs synchronization and GPU-assisted validation over the goldens (`tools/vk/report.py` confirms the validation layer actually loaded; `tools/vk/mutants.sh` holds the positive controls, five one-line faults in `rust/cx_vk` and `rust/cx_core` that show whether the layers still catch real hazards; its header says which have been measured on the current sites).
- **Shader path table:** `ShaderOracle.SelfCheck` rebuilds every program's text, SPIR-V, interface and cache key and compares them with `managed/Alloy/Golden/Fixtures/ShaderOracle.tsv`. A shader edit re-records the rows it moves (the file's header says how); a change to the shader path itself never does.
- **Uniform and binding table:** `UniformOracle.SelfCheck` runs the renderer's own fills and binds over a device that makes nothing and compares every block and descriptor with `managed/Alloy/Golden/Fixtures/UniformOracle.tsv`, whose header says how to read a row. A change to a shader's declarations or to a setting re-records the rows it moves; a change to how a block is filled or a binding resolved never does.
- **Scene database table:** `SceneOracle.SelfCheck` plays a fixed script of engine calls through the seam and the fold, with no device and no game, and compares every table's books and every column with `managed/Alloy/Golden/Fixtures/SceneOracle.tsv`, whose header says how to read a row. A column added or a rule changed on purpose re-records the rows it moves; a change to where the tables live or who fills them never does.
- **Texture registry table:** `TexOracle.SelfCheck` plays a fixed script of asks, files, results, resets and device losses through the texture registry, with files, a device and a clock that answer from memory and no worker thread, and compares every slot and every queue with `managed/Alloy/Golden/Fixtures/TexOracle.tsv`, whose header says how to read a row. A rule changed on purpose re-records the rows it moves in its own commit; a change to where the table lives never does.
- **Test props:** Fixtures a self-check needs live beside it under `managed/`. Throwaway scripts or captures go in `.scratch/` (gitignored) — never leave test props in `media/`, `cx-linux-x64/`, or `cx-windows-x64/`.

## Self-checks

- **The independent-oracle rule:** A self-check's expected value comes from an independent oracle — a hand-written literal, golden data/fixture, or a second artifact (embedded GLSL text, build `.tsv`, engine bytes) — never from calling or copying the code under test.
- **Never fake a pass:** Check preconditions with `Expect` before skipping; suites that cannot run on a host (e.g., no Vulkan GPU) call `Checker.Skip`, which logs `SKIPPED` and counts it, never "passed". Name the oracle in the check's `<summary>` when non-obvious.
- **No source-text tests:** No test reads `.cs` source text; structural rules belong in `managed/BannedSymbols.txt` or `tools/analyzers/`.
