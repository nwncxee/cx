# shellcheck shell=bash
# Sourced by the scripts that run cargo on rust/. CX_CARGO_SRC holds the source arguments every cargo call there
# takes: --locked, so the build is the one rust/Cargo.lock pins, and inside a Nix shell the crates.io sources
# default.nix vendors from that lock (CX_CARGO_VENDOR), so --offline needs no network and no vendor/ directory.
# Source replacement goes through --config: cargo reads no [source] table from the environment.
# cx_cargo_fetch fills ~/.cargo/registry from the lock where there is no vendor (native Windows CI, a release
# runner without Nix), before a build that runs --offline; Cargo.lock's checksums pin what it downloads.
# shellcheck disable=SC2034  # read by the script that sources this file
CX_CARGO_SRC=(--locked)
if [ -n "${CX_CARGO_VENDOR:-}" ]; then
  CX_CARGO_SRC+=(--config 'source.crates-io.replace-with="vendored-sources"'
    --config "source.vendored-sources.directory=\"$CX_CARGO_VENDOR\"")
fi
cx_cargo_fetch() {
  [ -n "${CX_CARGO_VENDOR:-}" ] || cargo fetch --locked --manifest-path rust/Cargo.toml
}
# What the shipped artifacts add to a plain build: cx_vk's `ffx` feature, which resolves the FidelityFX leaf at
# link time. The static library leaves those symbols to the image that links it beside libcxfsr.a / cxfsr.lib
# (NativeAOT); the Linux cdylib (tools/selfcheck, tools/rastercheck) is its own image, so it takes the archive
# on its link line, with libm and libgcc_s, which the SDK's objects call and a Rust cdylib does not pull in.
# shellcheck disable=SC2034  # read by the script that sources this file
CX_CARGO_SHIP=(--features ffx)
# shellcheck disable=SC2034
CX_CDYLIB_LINK=(-- -C "link-arg=$PWD/build/libcxfsr.a" -C link-arg=-lm -C link-arg=-lgcc_s)
