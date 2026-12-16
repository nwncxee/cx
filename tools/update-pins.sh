#!/usr/bin/env bash
# Moves the Nix inputs in nix/pins.lock to their latest revisions (args pass through to `nix flake update`, e.g. `nixpkgs`).
# Runs nix/pins.nix as a flake in a scratch directory so the repository itself never has a flake.nix.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cp "$root/nix/pins.nix" "$tmp/flake.nix"
cp "$root/nix/pins.lock" "$tmp/flake.lock"
nix --extra-experimental-features 'nix-command flakes' flake update "$@" --flake "path:$tmp"
cp "$tmp/flake.lock" "$root/nix/pins.lock"
