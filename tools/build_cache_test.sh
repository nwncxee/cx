#!/usr/bin/env bash
# Self-test for tools/build-cache.sh and tools/build-lock.sh:
# - host-wide lock serializes concurrent runs and announces the holder on stderr
# - build-lock.sh --log sends command output to the log file while lock-wait notices stay on stderr
# - cache hit skips builder and restores files + directories verbatim
# - concurrent cold cache misses invoke the builder exactly once (second waits and restores)
# - set -e aborts inside a builder are NOT swallowed and do NOT populate the cache
# - a failing builder's status also reaches a caller that tests it, and a failed copy is a miss
# - CI=true (without CX_BUILD_CACHE) and CX_BUILD_CACHE=0 disable the local cache
# - pruning retains only CX_CACHE_KEEP newest keys per slot
# - a checkout whose FidelityFX came from the cache prepares it anew once the patch changes
# - tools/selfcheck/run.sh compiles Rust under the lock build.sh compiles it under, with the cache and without
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d "${TMPDIR:-/tmp}/cx-build-cache-test.XXXXXX")
trap 'rm -rf "$TMP"' EXIT

fail() { echo "FAIL: $*" >&2; exit 1; }

# 1. Serialization + lock-wait message + --log separation.
lock_dir="$TMP/locks"
timeline="$TMP/timeline.log"
log1="$TMP/cmd1.log"
log2="$TMP/cmd2.log"
err2="$TMP/cmd2.err"
CX_BUILD_LOCK_DIR="$lock_dir" bash "$ROOT/tools/build-lock.sh" dotnet --log "$log1" -- \
  bash -c 'echo start1 >> "$1"; echo out1; sleep 0.6; echo end1 >> "$1"' _ "$timeline" &
pid1=$!
sleep 0.15
CX_BUILD_LOCK_DIR="$lock_dir" bash "$ROOT/tools/build-lock.sh" dotnet --log "$log2" -- \
  bash -c 'echo start2 >> "$1"; echo out2; echo end2 >> "$1"' _ "$timeline" 2>"$err2" &
pid2=$!
wait "$pid1"
wait "$pid2"

got_order=$(tr '\n' ' ' < "$timeline")
[ "$got_order" = "start1 end1 start2 end2 " ] || fail "lock did not serialize: '$got_order'"
grep -q "waiting for lock 'dotnet' (held by pid " "$err2" || fail "missing lock-wait stderr notice: $(cat "$err2")"
[ "$(cat "$log1")" = "out1" ] || fail "unexpected log1: $(cat "$log1")"
[ "$(cat "$log2")" = "out2" ] || fail "unexpected log2: $(cat "$log2")"
! grep -q "waiting for lock" "$log2" || fail "lock-wait message leaked into command log"

# 2. Cache miss -> build -> store -> second worktree restores without rebuilding (files + dirs).
cache="$TMP/cache"
wt1="$TMP/wt1"
wt2="$TMP/wt2"
mkdir -p "$wt1" "$wt2"
count_file="$TMP/build_count"
echo 0 > "$count_file"

run_in_wt() {
  local wt=$1 key=$2
  (
    cd "$wt"
    # shellcheck disable=SC2030 # subshell-scoped env on purpose
    export CX_BUILD_CACHE="$cache"
    unset CI
    # shellcheck source=tools/build-cache.sh
    . "$ROOT/tools/build-cache.sh"
    # shellcheck disable=SC2329 # invoked indirectly via cx_cache_fetch_or_build
    _builder() {
      local n
      n=$(cat "$count_file")
      echo $((n + 1)) > "$count_file"
      mkdir -p build/sub
      printf 'payload-%s\n' "$key" > build/artifact.a
      printf 'nested-%s\n' "$key" > build/sub/file.h
    }
    cx_cache_fetch_or_build test-slot "$key" _builder build/artifact.a build/sub
  )
}

run_in_wt "$wt1" keyA >/dev/null
[ "$(cat "$count_file")" = 1 ] || fail "expected 1 build on cold miss"
out_hit=$(run_in_wt "$wt2" keyA)
[ "$(cat "$count_file")" = 1 ] || fail "expected cache hit to skip builder"
grep -q "restored test-slot from local cache" <<< "$out_hit" || fail "missing restore message: $out_hit"
[ "$(cat "$wt2/build/artifact.a")" = "payload-keyA" ] || fail "restored file content mismatch"
[ "$(cat "$wt2/build/sub/file.h")" = "nested-keyA" ] || fail "restored dir content mismatch"

# 3. Two concurrent worktrees on the same cold key build exactly once.
wt3="$TMP/wt3"
wt4="$TMP/wt4"
mkdir -p "$wt3" "$wt4"
conc_count="$TMP/conc_count"
echo 0 > "$conc_count"

run_conc() {
  local wt=$1
  (
    cd "$wt"
    # shellcheck disable=SC2030,SC2031 # subshell-scoped env on purpose
    export CX_BUILD_CACHE="$cache"
    unset CI
    # shellcheck source=tools/build-cache.sh
    . "$ROOT/tools/build-cache.sh"
    # shellcheck disable=SC2329 # invoked indirectly via cx_cache_fetch_or_build
    _slow_builder() {
      local n
      n=$(cat "$conc_count")
      echo $((n + 1)) > "$conc_count"
      sleep 0.4
      mkdir -p build
      echo "shared-once" > build/shared.a
    }
    cx_cache_fetch_or_build conc-slot keyConc _slow_builder build/shared.a
  )
}
run_conc "$wt3" >/dev/null 2>&1 & p3=$!
run_conc "$wt4" >/dev/null 2>&1 & p4=$!
wait "$p3"
wait "$p4"
[ "$(cat "$conc_count")" = 1 ] || fail "concurrent cold misses built $(cat "$conc_count") times instead of 1"
[ "$(cat "$wt3/build/shared.a")" = "shared-once" ] || fail "wt3 missing artifact"
[ "$(cat "$wt4/build/shared.a")" = "shared-once" ] || fail "wt4 missing artifact"

# 4. Failing builder under set -e aborts immediately and does NOT populate the cache.
wt5="$TMP/wt5"
mkdir -p "$wt5"
rc=0
bash -e -c '
  cd "$1"
  export CX_BUILD_CACHE="$2"
  unset CI
  . "$3/tools/build-cache.sh"
  _bad_builder() {
    mkdir -p build
    echo partial > build/bad.a
    false
    echo should-not-run > build/after_fail.a
  }
  cx_cache_fetch_or_build bad-slot keyBad _bad_builder build/bad.a
' _ "$wt5" "$cache" "$ROOT" || rc=$?
[ "$rc" -ne 0 ] || fail "failing builder unexpectedly succeeded"
[ ! -f "$wt5/build/after_fail.a" ] || fail "set -e was suppressed inside builder!"
[ ! -e "$cache/entries/bad-slot/keyBad" ] || fail "failed build populated cache!"

# 4b. A caller that tests the result turns set -e off, so the builder's status has to come back through the store: the
# older artifact on disk is neither reported as built nor stored under the new key.
wt4b="$TMP/wt4b"
mkdir -p "$wt4b/build"
echo older > "$wt4b/build/lib.so"
for lock in 0 1; do
  rc=0
  # shellcheck disable=SC2030,SC2031 # subshell-scoped env on purpose
  out4b=$(
    cd "$wt4b"
    export CX_BUILD_CACHE="$cache" CX_NO_LOCK=$lock
    unset CI
    # shellcheck source=tools/build-cache.sh
    . "$ROOT/tools/build-cache.sh"
    # shellcheck disable=SC2329 # invoked indirectly via cx_cache_fetch_or_build
    _refused() { return 7; }
    cx_cache_fetch_or_build tested-slot keyTested _refused build/lib.so 2>&1 || exit $?
  ) || rc=$?
  [ "$rc" -eq 7 ] || fail "a failed builder came back as $rc in a tested call (CX_NO_LOCK=$lock)"
  grep -q "building tested-slot failed (exit 7)" <<< "$out4b" || fail "a failed builder was not named: $out4b"
  [ ! -e "$cache/entries/tested-slot/keyTested" ] || fail "an older artifact was stored for a failed build"
done

# 4c. An entry that cannot be copied back is a miss, not a restored artifact.
wt4c="$TMP/wt4c"
mkdir -p "$wt4c"
out4c=$(
  cd "$wt4c"
  # shellcheck disable=SC2030,SC2031 # subshell-scoped env on purpose
  export CX_BUILD_CACHE="$cache"
  unset CI
  # shellcheck source=tools/build-cache.sh
  . "$ROOT/tools/build-cache.sh"
  # shellcheck disable=SC2329 # invoked indirectly via cx_cache_restore
  cp() { return 1; }
  cx_cache_restore test-slot keyA build/artifact.a build/sub 2>&1 && echo hit || echo miss
)
[ "$(tail -n 1 <<< "$out4c")" = miss ] || fail "a copy that failed was reported as restored: $out4c"
[ ! -e "$wt4c/build/artifact.a" ] || fail "a failed restore left an artifact"

# 5. CI=true (without explicit CX_BUILD_CACHE) and CX_BUILD_CACHE=0 both disable cache.
ci_enabled=$(
  unset CX_BUILD_CACHE
  # shellcheck disable=SC2030 # subshell-scoped env on purpose
  export CI=true
  # shellcheck source=tools/build-cache.sh
  . "$ROOT/tools/build-cache.sh"
  cx_cache_enabled && echo yes || echo no
)
[ "$ci_enabled" = no ] || fail "cache must default to disabled under CI=true"

off_enabled=$(
  # shellcheck disable=SC2030,SC2031 # subshell-scoped env on purpose
  export CX_BUILD_CACHE=0
  unset CI
  # shellcheck source=tools/build-cache.sh
  . "$ROOT/tools/build-cache.sh"
  cx_cache_enabled && echo yes || echo no
)
[ "$off_enabled" = no ] || fail "CX_BUILD_CACHE=0 must disable cache"

# 6. Pruning caps completed entries per slot to CX_CACHE_KEEP.
prune_cache="$TMP/prune-cache"
wt6="$TMP/wt6"
mkdir -p "$wt6"
for k in k1 k2 k3 k4; do
  (
    cd "$wt6"
    # shellcheck disable=SC2030,SC2031 # subshell-scoped env on purpose
    export CX_BUILD_CACHE="$prune_cache"
    # shellcheck disable=SC2030,SC2031 # subshell-scoped env on purpose
    export CX_CACHE_KEEP=2
    unset CI
    # shellcheck source=tools/build-cache.sh
    . "$ROOT/tools/build-cache.sh"
    # shellcheck disable=SC2329 # invoked indirectly via cx_cache_fetch_or_build
    _mk() { mkdir -p build; echo "$k" > build/out.a; }
    cx_cache_fetch_or_build prune-slot "$k" _mk build/out.a >/dev/null
  )
  sleep 0.05
done
kept=$(find "$prune_cache/entries/prune-slot" -mindepth 1 -maxdepth 1 -type d | wc -l)
[ "$kept" = 2 ] || fail "expected 2 pruned entries, found $kept"
[ -d "$prune_cache/entries/prune-slot/k3" ] && [ -d "$prune_cache/entries/prune-slot/k4" ] \
  || fail "pruning did not keep newest entries k3/k4"

# 7. The cache gives tools/ffx/prepare.sh back what it made and the download's stamp, but not the download. A checkout that
# has only those prepares FidelityFX anew when its patch changes. A tiny SDK stands in for AMD's.
make_ffx_tree() {
  local wt=$1
  mkdir -p "$wt/tools/ffx" "$wt/native/ffx"
  cp "$ROOT/tools/build-cache.sh" "$ROOT/tools/deps.py" "$wt/tools/"
  cp "$ROOT/tools/ffx/prepare.sh" "$ROOT/tools/ffx/stamp.sh" "$wt/tools/ffx/"
  cp "$TMP/deps.json" "$wt/tools/"
  echo 'import pathlib, sys; out = pathlib.Path(sys.argv[3]); out.mkdir(parents=True); (out / "made.h").write_text("made")' > "$wt/tools/ffx/ffx_shaders.py"
}
patch_ffx() { printf -- '--- a/sdk/pass.h\n+++ b/sdk/pass.h\n@@ -1 +1 @@\n-amd\n+%s\n' "$2" > "$1/native/ffx/sdk-1.1.4.patch"; }
prepare_ffx() {
  # shellcheck disable=SC2030,SC2031 # subshell-scoped env on purpose
  (unset CI; CX_BUILD_CACHE="$cache" CX_DEPS_CACHE="$TMP/deps" bash "$1/tools/ffx/prepare.sh" python3 true)
}
mkdir -p "$TMP/deps" "$TMP/sdk/FidelityFX-SDK-1.1.4/sdk"
echo amd > "$TMP/sdk/FidelityFX-SDK-1.1.4/sdk/pass.h"
tar -czf "$TMP/deps/sdk.tar.gz" -C "$TMP/sdk" FidelityFX-SDK-1.1.4
sdk_sha=$(sha256sum "$TMP/deps/sdk.tar.gz" | cut -d' ' -f1)
printf '{"%s": {"url": "", "sha256": "%s", "file": "sdk.tar.gz"}, "%s": {"url": "", "sha256": "%s", "file": "sdk.tar.gz"}}\n' \
  ffx-sdk "$sdk_sha" vulkan-headers "$sdk_sha" > "$TMP/deps.json"
for wt in "$TMP/ffx1" "$TMP/ffx2"; do make_ffx_tree "$wt"; patch_ffx "$wt" ours; done
prepare_ffx "$TMP/ffx1" >/dev/null
out7=$(prepare_ffx "$TMP/ffx2")
grep -q "restored ffx-prepared from local cache" <<< "$out7" || fail "the second checkout did not take FidelityFX from the cache: $out7"
rm -rf "$TMP/ffx2/build/deps/FidelityFX-SDK-1.1.4" # vulkan-headers stands for the same archive here
patch_ffx "$TMP/ffx2" newer
prepare_ffx "$TMP/ffx2" >/dev/null || fail "FidelityFX from the cache was not prepared anew for another patch"
[ "$(cat "$TMP/ffx2/build/ffx/sdk/pass.h")" = newer ] || fail "FidelityFX was prepared with the older patch"

# 8. tools/selfcheck/run.sh compiles Rust under build.sh's 'rust' lock, with the cache and without. Stand-ins take the
# toolchain's place, and the one for cargo writes down whether the lock was held when it was called, then fails the run.
wt8="$TMP/wt8"
saw8="$TMP/cargo8.log"
mkdir -p "$wt8/tools/selfcheck" "$wt8/tools/engine" "$wt8/build/selfcheck-native" "$wt8/build/selfcheck/bin/Release/net10.0/linux-x64" \
  "$wt8/sdk/host/fxr/1"
cp "$ROOT/tools/build-cache.sh" "$ROOT/tools/cargo-src.sh" "$wt8/tools/"
cp "$ROOT/tools/selfcheck/run.sh" "$wt8/tools/selfcheck/"
echo 'echo key8' > "$wt8/tools/rust-key.sh"
touch "$wt8/tools/engine/views.py" "$wt8/build/selfcheck/bin/Release/net10.0/linux-x64/cx_managed.dll" "$wt8/sdk/host/fxr/1/libhostfxr.so" \
  "$wt8"/build/libcx{atlas,meshopt,thunk,sig,fsr}.a
touch "$wt8"/build/selfcheck-native/lib{funchook,cxatlas,cxmeshopt,cxthunk,cxsig}.so
printf '#!/bin/sh\nexit 0\n' > "$wt8/sdk/dotnet"
# shellcheck disable=SC2016 # expanded by the stand-in
printf '#!/bin/sh\nif flock -n "$CX_BUILD_LOCK_DIR/rust.lock" true; then echo free; else echo held; fi >> "$CARGO_SAW"\nexit 1\n' > "$wt8/sdk/cargo"
chmod +x "$wt8/sdk/dotnet" "$wt8/sdk/cargo"
for use_cache in "$cache" 0; do
  : > "$saw8"
  # shellcheck disable=SC2030,SC2031 # subshell-scoped env on purpose
  out8=$(unset CI CX_NO_LOCK; IN_NIX_SHELL=1 CX_BUILD_CACHE=$use_cache CX_BUILD_LOCK_DIR="$lock_dir" CX_CARGO_VENDOR="$TMP" CARGO_SAW="$saw8" \
    PATH="$wt8/sdk:$PATH" bash "$wt8/tools/selfcheck/run.sh" 2>&1) && fail "the self-check went on after cargo failed: $out8"
  [ "$(cat "$saw8")" = held ] || fail "the self-check compiled Rust outside the 'rust' lock (CX_BUILD_CACHE=$use_cache, cargo saw '$(cat "$saw8")'): $out8"
done

echo ">> build_cache_test.sh: all 10 checks passed"
