#!/usr/bin/env bash
# Local content-addressed cache and cross-worktree lock for heavy build artifacts.
# Sourced by build.sh, tools/selfcheck/run.sh, tools/ffx/prepare.sh, and tools/ffx/build-lib.sh.
#
# Cache root: $CX_BUILD_CACHE, else ${XDG_CACHE_HOME:-$HOME/.cache}/cx-build.
# Set CX_BUILD_CACHE=0|off|none to disable. Automatically disabled when CI is set (and CX_BUILD_CACHE
# is unset) so CI keeps its actions/cache layout and release.yml never reads or writes a local cache.
# Lock root: $CX_BUILD_LOCK_DIR, else <cache-root>/locks (or ~/.cache/cx-build/locks when cache is off).
# Set CX_NO_LOCK=1 to disable locking.

[ -n "${_CX_BUILD_CACHE_LOADED:-}" ] && return 0
_CX_BUILD_CACHE_LOADED=1

_cx_cache_init() {
  local xdg="${XDG_CACHE_HOME:-$HOME/.cache}"
  if [ -n "${CX_BUILD_CACHE+x}" ]; then
    case "$CX_BUILD_CACHE" in
      ""|0|off|OFF|false|FALSE|none|NONE) CX_CACHE_ROOT="" ;;
      *) CX_CACHE_ROOT="$CX_BUILD_CACHE" ;;
    esac
  elif [ -n "${CI:-}" ]; then
    CX_CACHE_ROOT=""
  else
    CX_CACHE_ROOT="$xdg/cx-build"
  fi
  if [ -n "${CX_BUILD_LOCK_DIR:-}" ]; then
    CX_LOCK_DIR="$CX_BUILD_LOCK_DIR"
  elif [ -n "$CX_CACHE_ROOT" ]; then
    CX_LOCK_DIR="$CX_CACHE_ROOT/locks"
  else
    CX_LOCK_DIR="$xdg/cx-build/locks"
  fi
  CX_CACHE_KEEP="${CX_CACHE_KEEP:-12}"
  if cp --help 2>/dev/null | grep -q -- '--reflink'; then
    _CX_CP_FLAGS=(-a --reflink=auto)
  else
    _CX_CP_FLAGS=(-a)
  fi
}
_cx_cache_init

cx_cache_enabled() {
  [ -n "$CX_CACHE_ROOT" ]
}

# Serialize a command or shell function across concurrent worktrees using flock.
# Usage: cx_with_lock <lock-name> <cmd> [args...]
cx_with_lock() {
  local name=$1; shift
  if [ "${CX_NO_LOCK:-0}" = 1 ] || ! command -v flock >/dev/null 2>&1; then
    "$@"
    return $?
  fi
  mkdir -p "$CX_LOCK_DIR"
  local lock_file="$CX_LOCK_DIR/$name.lock"
  local timeout="${CX_LOCK_TIMEOUT:-1800}"
  local fd
  # Subshell guarantees FD release on any exit (including set -e) without putting "$@" inside a
  # conditional expression (which would silently disable set -e inside builder functions).
  (
    exec {fd}<>"$lock_file"
    if ! flock -n "$fd"; then
      local holder
      holder=$(head -n 1 "$lock_file" 2>/dev/null || true)
      echo ">> waiting for lock '$name'${holder:+ (held by $holder)}..." >&2
      if ! flock -w "$timeout" "$fd"; then
        echo "!! timed out after ${timeout}s waiting for lock '$name'" >&2
        exit 1
      fi
    fi
    printf 'pid %s in %s\n' "$$" "$PWD" > "$lock_file" 2>/dev/null || true
    # Close the lock FD in the inner subshell so no child/daemon can accidentally retain the lock.
    (
      eval "exec ${fd}>&-"
      "$@"
    )
  )
}

# Content key for third_party/funchook + toolchain (empty if unkeyable or dirty, e.g. patched in place).
cx_funchook_key() {
  local rev=""
  if [ -d third_party/funchook/.git ] || [ -f third_party/funchook/.git ]; then
    [ -z "$(git -C third_party/funchook status --porcelain 2>/dev/null)" ] || return 0
    if [ -d third_party/funchook/distorm/.git ] || [ -f third_party/funchook/distorm/.git ]; then
      [ -z "$(git -C third_party/funchook/distorm status --porcelain 2>/dev/null)" ] || return 0
    fi
    rev=$(git -C third_party/funchook rev-parse HEAD 2>/dev/null || true)
  fi
  if [ -z "$rev" ]; then
    rev=$(git ls-tree HEAD third_party/funchook 2>/dev/null | awk '{print $3}' || true)
  fi
  [ -n "$rev" ] || return 0
  {
    printf '%s\n' "$rev"
    cc --version | sed -n '1p'
    cmake --version | sed -n '1p'
  } | sha256sum | cut -d' ' -f1
}

# Restore one or more repo-relative files/directories from <slot>/<key>. Returns 0 on hit, 1 on miss.
cx_cache_restore() {
  local slot=$1 key=$2; shift 2
  cx_cache_enabled && [ -n "$key" ] || return 1
  local entry="$CX_CACHE_ROOT/entries/$slot/$key"
  [ -f "$entry/.complete" ] || return 1
  local p
  for p in "$@"; do
    [ -e "$entry/$p" ] || return 1
  done
  touch "$entry/.complete" 2>/dev/null || true
  for p in "$@"; do
    mkdir -p "$(dirname "$p")"
    rm -rf -- "$p"
    # A copy that fails is a miss. Callers ask inside an 'if', where set -e does not stop on it.
    if ! cp "${_CX_CP_FLAGS[@]}" "$entry/$p" "$p"; then
      rm -rf -- "$@"
      echo "!! could not restore $slot from the local cache; building it" >&2
      return 1
    fi
  done
  echo ">> restored $slot from local cache"
  return 0
}

_cx_cache_prune() {
  local slot_dir=$1 keep_key=$2
  local keep="${CX_CACHE_KEEP:-12}"
  [ "$keep" -gt 0 ] 2>/dev/null || return 0
  local entries=()
  local f dir name
  while IFS= read -r f; do
    [ -n "$f" ] || continue
    dir=$(dirname "$f")
    name=$(basename "$dir")
    [ "$name" = "$keep_key" ] && continue
    entries+=("$dir")
  done < <(find "$slot_dir" -mindepth 2 -maxdepth 2 -name '.complete' -printf '%T@\t%p\n' 2>/dev/null | sort -rn | cut -f2-)
  local max_others=$((keep - 1))
  local i
  for ((i = max_others; i < ${#entries[@]}; i++)); do
    rm -rf -- "${entries[$i]}" 2>/dev/null || true
  done
}

# Store one or more repo-relative files/directories into <slot>/<key> atomically.
cx_cache_store() {
  local slot=$1 key=$2; shift 2
  cx_cache_enabled && [ -n "$key" ] || return 0
  local slot_dir="$CX_CACHE_ROOT/entries/$slot"
  local entry="$slot_dir/$key"
  if [ -f "$entry/.complete" ]; then
    touch "$entry/.complete" 2>/dev/null || true
    return 0
  fi
  mkdir -p "$slot_dir"
  local tmp="$slot_dir/.tmp-${key}-$$"
  rm -rf -- "$tmp"
  mkdir -p "$tmp"
  local p
  for p in "$@"; do
    if [ ! -e "$p" ]; then
      rm -rf -- "$tmp"
      return 0
    fi
    mkdir -p "$tmp/$(dirname "$p")"
    if ! cp "${_CX_CP_FLAGS[@]}" "$p" "$tmp/$p"; then
      rm -rf -- "$tmp"
      echo "!! could not copy $p into the local cache; $slot is not stored" >&2
      return 0
    fi
  done
  touch "$tmp/.complete"
  if [ -e "$entry" ]; then
    rm -rf -- "$tmp"
  elif ! mv "$tmp" "$entry" 2>/dev/null; then
    rm -rf -- "$tmp"
  fi
  _cx_cache_prune "$slot_dir" "$key"
}

_cx_builder_ended() {
  [ "$1" -eq 0 ] || echo "!! building $2 failed (exit $1); nothing stored in the local cache" >&2
}

# Restore <relpath>... from <slot>/<key>, or build once under a per-key lock and populate the cache.
# A builder that fails fails this call with its own status and stores nothing: what lies at <relpath> is then an
# older build's. A caller that tests the result ('|| ...') turns set -e off inside the builder, so such a builder
# ends each step in '|| return 1'.
# Usage: cx_cache_fetch_or_build <slot> <key> <builder-fn> <relpath>...
cx_cache_fetch_or_build() {
  local slot=$1 key=$2 builder=$3; shift 3
  if cx_cache_restore "$slot" "$key" "$@"; then
    return 0
  fi
  if ! cx_cache_enabled || [ -z "$key" ]; then
    "$builder"
    return $?
  fi
  # shellcheck disable=SC2329 # invoked indirectly via cx_with_lock
  _cx_cache_locked_build() {
    if cx_cache_restore "$slot" "$key" "$@"; then
      return 0
    fi
    # Bare, in a subshell with an exit trap: a test around it would turn set -e off inside the builder.
    # shellcheck disable=SC2064 # the slot's name now, not when the trap runs
    ( trap "_cx_builder_ended \$? '$slot'" EXIT; "$builder" )
    local rc=$?
    [ "$rc" -eq 0 ] || return "$rc"
    cx_cache_store "$slot" "$key" "$@"
  }
  cx_with_lock "cache-${slot}-${key}" _cx_cache_locked_build "$@"
}
