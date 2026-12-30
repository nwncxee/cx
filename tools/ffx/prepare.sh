#!/usr/bin/env bash
# FSR 3.1's and FidelityFX DoF's sources for the native builds: AMD's SDK 1.1.4 fetched (tools/deps.json), patched
# (native/ffx/sdk-1.1.4.patch) into build/ffx/sdk, and its Vulkan shader headers generated into
# build/ffx/shaders. Each step reruns only when the content of its inputs changed (tools/ffx/stamp.sh).
# The caller compiles: tools/ffx/build-lib.sh.
# Usage: tools/ffx/prepare.sh <python> <glslang>
set -euo pipefail
cd "$(dirname "$0")/../.."
. tools/ffx/stamp.sh
# shellcheck source=tools/build-cache.sh
. tools/build-cache.sh
PY=$1; GLSLANG=$2
"$PY" tools/deps.py vulkan-headers build/deps
ffx_want=$("$PY" -c "import json; print(json.load(open('tools/deps.json'))['ffx-sdk']['sha256'])")
if [ "$(cat build/deps/.ffx-sdk.sha256 2>/dev/null || true)" = "$ffx_want" ]; then
  patched=$(inputs_hash native/ffx/sdk-1.1.4.patch build/deps/.ffx-sdk.sha256 tools/ffx/prepare.sh tools/ffx/stamp.sh)
  if ! stale build/ffx/sdk/.patched "$patched"; then
    shaders=$(inputs_hash tools/ffx/ffx_shaders.py build/ffx/sdk/.patched)
    if ! stale build/ffx/shaders/.stamp "$shaders"; then
      exit 0
    fi
  fi
fi

prep_key=$( {
  printf '%s\n' "$ffx_want"
  inputs_hash native/ffx/sdk-1.1.4.patch tools/ffx/prepare.sh tools/ffx/stamp.sh tools/ffx/ffx_shaders.py
  "$GLSLANG" --version 2>&1 | sed -n '1,2p'
} | sha256sum | cut -d' ' -f1 )

_prepare_ffx() {
  # The local cache gives back the download's stamp but not the download, and deps.py goes by the stamp.
  [ -d build/deps/FidelityFX-SDK-1.1.4/sdk ] || rm -f build/deps/.ffx-sdk.sha256
  "$PY" tools/deps.py ffx-sdk build/deps
  local patched shaders
  patched=$(inputs_hash native/ffx/sdk-1.1.4.patch build/deps/.ffx-sdk.sha256 tools/ffx/prepare.sh tools/ffx/stamp.sh)
  if stale build/ffx/sdk/.patched "$patched"; then
    rm -rf build/ffx/sdk && mkdir -p build/ffx
    cp -r build/deps/FidelityFX-SDK-1.1.4/sdk build/ffx/sdk
    (cd build/ffx && patch -p1 -s < ../../native/ffx/sdk-1.1.4.patch)
    echo "$patched" > build/ffx/sdk/.patched
  fi
  shaders=$(inputs_hash tools/ffx/ffx_shaders.py build/ffx/sdk/.patched)
  if stale build/ffx/shaders/.stamp "$shaders"; then
    echo ">> generating FSR 3.1's and DoF's shader permutations (once)..."
    rm -rf build/ffx/shaders
    "$PY" tools/ffx/ffx_shaders.py "$GLSLANG" build/ffx/sdk build/ffx/shaders
    echo "$shaders" > build/ffx/shaders/.stamp
  fi
}
cx_cache_fetch_or_build ffx-prepared "$prep_key" _prepare_ffx build/deps/.ffx-sdk.sha256 build/ffx/sdk build/ffx/shaders
