#!/usr/bin/env bash
# The CI path map: reads a pull request's changed paths on stdin, one per line, and prints which jobs they reach.
# build: build.sh, run-demo.sh, and tools/selfcheck/run.sh (Linux build and checks). windows: build-win-native.sh.
# A path no list names reaches neither job; it is docs, media or a tool no build reads. When build.sh or a
# script it calls reads a new file, add it to linux; when build-win-native.sh does, add it to windows too.
set -euo pipefail
# Read by both builds.
both=(
  'managed/*'
  'native/*'
  'rust/*'
  'third_party/*'
  'tools/analyzers/*'
  'tools/ffx/*'
  tools/deps.json
  tools/deps.py
  tools/build-cache.sh
  tools/cargo-src.sh
  tools/nuget-native.sha256
  tools/rust-key.sh
  global.json
  nuget.config
  build-win-native.sh
  packaging/licenses.sh
  packaging/README-win.txt
  packaging/allowed_signers
  LICENSE
  .gitmodules
  .github/workflows/ci.yml
  .github/actions/ffx-cache/action.yml
  .github/actions/build-cache/action.yml
  .cargo/config.toml
  tools/ci-changes.sh
)
# Read only by the Linux build. LICENSE and third_party/ are above because licenses.sh copies their notices.
linux=(
  build.sh
  run-demo.sh
  default.nix
  shell.nix
  'nix/*'
  'tools/engine/*'
  'tools/gates/*'
  tools/build-openal.sh
  tools/build-lock.sh
  tools/no-loaded-runtime.sh
  tools/codehash.py
  tools/keep-staged.sh
  tools/ssl-by-name.sh
  tools/stub-host.sh
  tools/where.sh
  'tools/selfcheck/*'
  packaging/cx-launch
  packaging/README.txt
)
matches() { # <path> <pattern>...
  local f=$1 p; shift
  # shellcheck disable=SC2053 # $p is a glob pattern on purpose
  for p in "$@"; do [[ $f == $p ]] && return 0; done
  return 1
}
build=false windows=false
while IFS= read -r f; do
  [ -n "$f" ] || continue
  if matches "$f" "${both[@]}"; then build=true windows=true
  elif matches "$f" "${linux[@]}"; then build=true
  fi
done
echo "build=$build"
echo "windows=$windows"
