#!/usr/bin/env bash
# run-live.sh's launch, offline: a stub gamescope records what it was started with, so these need no client,
# GPU or display. Run: tools/live/run_live_launch_test.sh (exit 0 when every check passes).
#
# - gamescope never sees the caller's LD_LIBRARY_PATH. A dev shell's (a newer or older libstdc++ first on
#   the path) stopped gamescope before it started an Xwayland; the client still gets the caller's value.
# - A run queued behind another run's lock says so at once, instead of sitting silent for up to 40 minutes.
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
T=$(mktemp -d)
HOLDER=""
trap '[ -n "$HOLDER" ] && kill "$HOLDER" 2>/dev/null; rm -rf "$T"' EXIT

mkdir -p "$T/stage" "$T/nwn/bin/linux-x86" "$T/nwn/data/lcv" "$T/user" "$T/bin" "$T/cache"
touch "$T/stage/libcx.so" "$T/nwn/bin/linux-x86/nwmain-linux" "$T/nwn/data/lcv/fighter.bic"
printf '#!/bin/sh\nenv > "$STUB_OUT.client"\n' > "$T/stage/cx-launch"
chmod +x "$T/stage/cx-launch"
# A stamp whose code fingerprint is this tree's: the stage counts as this tree's build.
{ git -C "$ROOT" rev-parse HEAD; echo "code $(python3 "$ROOT/tools/codehash.py" "$ROOT")"; } > "$T/stage/BUILT_FROM"
cat > "$T/bin/gamescope" <<'SH'
#!/bin/sh
env > "$STUB_OUT.env"
while [ "$#" -gt 0 ] && [ "$1" != -- ]; do shift; done
shift
exec "$@"
SH
# The player's own game, if one is open, is not this test's business: only the name lookup is stubbed.
cat > "$T/bin/pgrep" <<'SH'
#!/bin/sh
[ "$*" = "-x nwmain-linux" ] && exit 1
PATH=${PATH#*:} exec pgrep "$@"
SH
chmod +x "$T/bin/gamescope" "$T/bin/pgrep"

fail=0
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; fail=1; fi; }

# run <name> [env assignments...]: one --menu run against the stubs; its output lands in $T/<name>.log
run() {
    local name=$1; shift
    env -u LD_LIBRARY_PATH PATH="$T/bin:$PATH" XDG_CACHE_HOME="$T/cache" NWN_DIR="$T/nwn" NWN_USER_DIR="$T/user" \
        STUB_OUT="$T/$name" "$@" "$ROOT/tools/live/run-live.sh" --menu --stage "$T/stage" --out "$T/out-$name" \
        > "$T/$name.log" 2>&1
}

for case in unset "garbage=/nonexistent/lib:" "devshell=$T/devshell-lib"; do
    name=${case%%=*}; value=${case#*=}
    if [ "$name" = unset ]; then run "$name"; else run "$name" LD_LIBRARY_PATH="$value"; fi
    check "gamescope starts ($name LD_LIBRARY_PATH)" '[ -f "$T/$name.env" ]'
    check "gamescope gets no LD_LIBRARY_PATH ($name)" '[ -f "$T/$name.env" ] && ! grep -q "^LD_LIBRARY_PATH=" "$T/$name.env"'
    if [ "$name" = unset ]; then
        check "the client gets no LD_LIBRARY_PATH when the caller had none" \
            '[ -f "$T/$name.client" ] && ! grep -q "^LD_LIBRARY_PATH=" "$T/$name.client"'
    else
        check "the client keeps the caller's LD_LIBRARY_PATH ($name)" \
            '[ -f "$T/$name.client" ] && grep -qxF "LD_LIBRARY_PATH=$value" "$T/$name.client"'
    fi
done

# Another run holds the machine-wide lock: this one says it is waiting, then starts once the lock is free.
flock "$T/cache/cx-build-slots/live.lock" sleep 30 &
HOLDER=$!
mkdir -p "$T/cache/cx-build-slots"
for _ in $(seq 1 50); do flock -n "$T/cache/cx-build-slots/live.lock" true || break; sleep 0.1; done
run queued &
RUNNER=$!
sleep 2
check "a queued run says it waits on another run's lock" 'grep -q "waiting" "$T/queued.log"'
check "a queued run has not started while it waits" '[ ! -f "$T/queued.env" ]'
kill "$HOLDER" 2>/dev/null; wait "$HOLDER" 2>/dev/null; HOLDER=""
wait "$RUNNER"
check "a queued run starts once the lock is free" '[ -f "$T/queued.env" ]'

exit $fail
