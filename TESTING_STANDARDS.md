# Testing standards

How testing and verification are done in this repo.

## Rust core (`rust/`)

- **Unit & boundary tests:** `cargo test --manifest-path rust/Cargo.toml --offline` (also run by `./build.sh`). Back FFI boundaries, decoders, and parsers with real fixtures or byte-level roundtrips.
- **Miri (UB & FFI safety):** `cargo +nightly miri test --manifest-path rust/Cargo.toml` — runs in CI when `rust/` changes (`ci.yml`'s `rust-verify` job).
- **Verus (deductive proofs):** `tools/verify-verus.sh` — verifies state-machine and invariant proofs in `rust/cx_core` (`cfg(verus_keep_ghost)`), also run in `rust-verify`.
- **Kani (bounded model checking):** `.github/workflows/kani.yml` (`cargo kani -p cx_core`) — run manually when touching verified core modules or before a release.
- **Non-vacuous specs:** Keep `requires` / `ensures` clauses readable and meaningful — never write vacuous preconditions (`requires false`), over-constrained `assume()`s, or trivial postconditions that don't actually constrain the output.

## C#, native, and Alloy

- **Test surface:** The stub host that `./run-demo.sh` boots (no GPU, no engine) for every self-check; the real client run headless by `tools/live/run-live.sh` from a staged `cx-linux-x64/` for anything only the game can show. The user's own client, saves, and settings are never a test surface.
- **AOT & fast JIT self-checks:** Run `./build.sh`, then `./run-demo.sh` — passing ends with `>> <n> SelfCheck lines, none failed` and lists any `SKIPPED` suite. `tools/selfcheck/run.sh` (inside `nix develop`) compiles `managed/` to IL and boots the same self-checks in a JIT host inside a 2G cap; it speeds up iteration alongside `./run-demo.sh`, never replaces NativeAOT verification.
- **Shaders & repo gates:** `./check-shaders.py` (GLSL → SPIR-V + `spirv-val`) and `tools/gates/run.sh` (safety gates; also run by `build.sh` and CI). CI also runs `tools/approved-examples.sh` for analyzer and build-tool regression scripts.
- **Live & Windows:** `tools/live/run-live.sh` (`--ladder` for the scripted ladder, `--stock` for a client without CX; runbook in `docs/live-harness.md`). Windows: `nix develop .#win -c ./build-win.sh`, `./run-proton.sh`, and `tools/live/run-proton-live.sh`.
- **Vulkan validation:** `tools/vk/validate.sh` runs synchronization and GPU-assisted validation over the goldens (`tools/vk/report.py` confirms the validation layer actually loaded; `tools/vk/mutants.sh` holds positive controls proving the validation layers still catch real hazards).
- **Test props:** Fixtures a self-check needs live beside it under `managed/`. Throwaway scripts or captures go in `.scratch/` (gitignored) — never leave test props in `media/`, `cx-linux-x64/`, or `cx-windows-x64/`.

## Self-checks

- **The independent-oracle rule:** A self-check's expected value comes from an independent oracle — a hand-written literal, golden data/fixture, or a second artifact (embedded GLSL text, build `.tsv`, engine bytes) — never from calling or copying the code under test.
- **Never fake a pass:** Check preconditions with `Expect` before skipping; suites that cannot run on a host (e.g., no Vulkan GPU) call `Checker.Skip`, which logs `SKIPPED` and counts it, never "passed". Name the oracle in the check's `<summary>` when non-obvious.
- **No source-text tests:** No test reads `.cs` source text; structural rules belong in `managed/BannedSymbols.txt` or `tools/analyzers/`.
