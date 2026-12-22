#!/usr/bin/env bash
# Content hash of every input that builds rust/cx_ffi (used to skip rebuilding unchanged Rust artifacts,
# including when restored from CI cache where checkout file mtimes are newer than cached binaries).
# The crates.io crates count through Cargo.lock: every build runs --locked (tools/cargo-src.sh) and both the Nix
# vendor and cargo fetch check each crate against the lock's checksum, so the lock pins their content.
# RUSTFLAGS counts as the caller's cargo will see it: a leg that passes flags on its cargo line (the static CRT on
# native Windows) calls this with the same value, so changing them rebuilds.
set -euo pipefail
cd "$(dirname "$0")/.."
{
  rustc --version
  cargo --version
  printf 'RUSTFLAGS=%s\n' "${RUSTFLAGS:-}"
  # The Linux cdylib links libcxfsr.a in (tools/cargo-src.sh); absent on the Windows legs, whose library does not.
  if [ -f build/libcxfsr.a.key ]; then cat build/libcxfsr.a.key; fi
  sha256sum .cargo/config.toml tools/cargo-src.sh managed/Framework/Builds/*.tsv
  # rust/cx_core/build.rs writes the embedded shader table from these.
  find managed/Alloy/Shaders -type f -name '*.glsl' -print0 | LC_ALL=C sort -z | xargs -0 sha256sum
  find rust -type f \( -name '*.rs' -o -name 'Cargo.toml' -o -name 'Cargo.lock' \) -print0 \
    | LC_ALL=C sort -z | xargs -0 sha256sum
} | sha256sum | cut -d' ' -f1
