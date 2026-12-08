#!/usr/bin/env bash
# Content hash of every input that builds rust/cx_ffi (used to skip rebuilding unchanged Rust artifacts,
# including when restored from CI cache where checkout file mtimes are newer than cached binaries).
set -euo pipefail
cd "$(dirname "$0")/.."
{
  rustc --version
  sha256sum .cargo/config.toml managed/Framework/Builds/*.tsv
  find rust -type f \( -name '*.rs' -o -name 'Cargo.toml' -o -name 'Cargo.lock' \) -print0 \
    | LC_ALL=C sort -z | xargs -0 sha256sum
} | sha256sum | cut -d' ' -f1
