#!/usr/bin/env bash
# No flake.nix anywhere in the repository, and no workflow, composite action or script calling nix against
# this repository as a flake (Nix copies every tracked file of a flake into the store on every commit and edit).
cd "$(dirname "$0")/../.." || exit 2
exec python3 tools/gates/no-flake.py
