#!/usr/bin/env bash
# Builds every program the renderer ships as the extender does, offline (rust/cx_shader_check). check-shaders.py runs it.
# shaderc comes from CX_VK_NATIVE, which the Nix shells set, else from build/, where build.sh leaves it.
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=tools/cargo-src.sh
. tools/cargo-src.sh
cx_cargo_fetch
tools/build-lock.sh rust cargo build --manifest-path rust/Cargo.toml --target-dir build/rust-target "${CX_CARGO_SRC[@]}" --offline --quiet \
  -p cx_shader_check
exec build/rust-target/debug/cx_shader_check "${CX_VK_NATIVE:-build}"
