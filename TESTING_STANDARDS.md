# Testing standards

Test rules and verification surfaces; build & run commands live in [`AGENTS.md`](AGENTS.md) and [`BUILDING.md`](BUILDING.md).

## Rust core (`rust/`)

- **Unit & boundary tests:** `cargo test --manifest-path rust/Cargo.toml --offline` (also run by `./build.sh`). Back FFI boundaries, decoders, and parsers with real fixtures or byte-level roundtrips.
- **Miri (UB & FFI safety):** Runs in CI (`ci.yml`'s `rust-verify` job) when `rust/` changes using pinned nightly `rustup` toolchain `nightly-2026-04-14` (`flake.nix` ships stable `1.95`); run `cargo +nightly-2026-04-14 miri test --manifest-path rust/Cargo.toml` when changing `unsafe`/FFI.
- **Verus & Kani:** `tools/verify-verus.sh` verifies deductive proofs in `rust/cx_core` (`cfg(verus_keep_ghost)`), also run in `rust-verify`. Kani bounded model checking runs on demand via `.github/workflows/kani.yml` (`cargo kani -p cx_core`) when touching verified core modules or before a release.
- **Non-vacuous specs:** Keep `requires` / `ensures` clauses readable and meaningful — never write vacuous preconditions (`requires false`), over-constrained `assume()`s, or trivial postconditions that don't actually constrain the output.

## C#, native, and Alloy

- **Test surface:** The stub host that `./run-demo.sh` boots (no GPU, no engine) for every self-check; the real client run headless by `tools/live/run-live.sh` from a staged `cx-linux-x64/` for anything only the game can show. The user's own client, saves, and settings are never a test surface.
- **AOT & fast JIT self-checks:** Passing `./run-demo.sh` ends with `>> <n> SelfCheck lines, none failed` and lists any `SKIPPED` suite. `tools/selfcheck/run.sh` boots the same self-checks from an IL compile in a JIT host to speed up iteration; it adds to `./run-demo.sh` and never replaces NativeAOT verification.
- **Shaders & CI regression scripts:** Run `./check-shaders.py` after shader changes, and `tools/approved-examples.sh` when changing `tools/` or `tools/analyzers/` (CI runs `tools/gates/run.sh` and `tools/approved-examples.sh` in separate jobs).
- **Live & Windows:** See [`docs/live-harness.md`](docs/live-harness.md) for `tools/live/run-live.sh` (`--ladder`, `--stock`), and [`BUILDING.md`](BUILDING.md) for `./build-win.sh`, `./run-proton.sh`, and `tools/live/run-proton-live.sh`.
- **Vulkan validation:** `tools/vk/validate.sh` runs synchronization and GPU-assisted validation over the goldens (`tools/vk/report.py` confirms the validation layer actually loaded; `tools/vk/mutants.sh` holds positive controls proving the validation layers still catch real hazards).
- **Test props:** Fixtures a self-check needs live beside it under `managed/`. Throwaway scripts or captures go in `.scratch/` (gitignored) — never leave test props in `media/`, `cx-linux-x64/`, or `cx-windows-x64/`.

## Self-checks

- **The independent-oracle rule:** A self-check's expected value comes from an independent oracle — a hand-written literal, golden data/fixture, or a second artifact (embedded GLSL text, build `.tsv`, engine bytes) — never from calling or copying the code under test.
- **Never fake a pass:** Check preconditions with `Expect` before skipping; suites that cannot run on a host (e.g., no Vulkan GPU) call `Checker.Skip`, which logs `SKIPPED` and counts it, never "passed". Name the oracle in the check's `<summary>` when non-obvious.
- **No source-text tests:** No test reads `.cs` source text; structural rules belong in `managed/BannedSymbols.txt` or `tools/analyzers/`.
