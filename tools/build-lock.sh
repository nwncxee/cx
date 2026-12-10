#!/usr/bin/env bash
# Run a command under a host-wide CX build lock (shared across git worktrees).
# Usage: tools/build-lock.sh <lock-name> [--log <file>] [--] <cmd> [args...]
# With --log, only the wrapped command's stdout/stderr go to <file>; any lock-wait notice still goes to stderr.
set -uo pipefail
# shellcheck source=tools/build-cache.sh
. "$(dirname "$0")/build-cache.sh"

[ $# -ge 2 ] || { echo "usage: $0 <lock-name> [--log <file>] [--] <cmd> [args...]" >&2; exit 2; }
lock_name=$1; shift
log_file=""
while [ $# -gt 0 ]; do
  case "$1" in
    --log)
      [ $# -ge 2 ] || { echo "!! --log needs a path" >&2; exit 2; }
      log_file=$2; shift 2 ;;
    --) shift; break ;;
    *) break ;;
  esac
done
[ $# -ge 1 ] || { echo "!! missing command" >&2; exit 2; }

if [ -n "$log_file" ]; then
  _cx_run_logged() { "$@" > "$log_file" 2>&1; }
  cx_with_lock "$lock_name" _cx_run_logged "$@"
else
  cx_with_lock "$lock_name" "$@"
fi
