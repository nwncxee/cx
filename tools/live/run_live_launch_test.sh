#!/usr/bin/env bash
# run-live.sh and run-proton-live.sh launch checks, offline: stub gamescope/pgrep/proton record what they were
# started with, so these need no client, GPU or display. Run: tools/live/run_live_launch_test.sh (exit 0 when
# every check passes).
#
# - gamescope never sees the caller's LD_LIBRARY_PATH. A dev shell's (a newer or older libstdc++ first on
#   the path) stopped gamescope before it started an Xwayland; the client still gets the caller's value.
# - A run queued behind another run's lock says so at once, instead of sitting silent for up to 40 minutes.
# - Both harnesses refuse by default when nwmain-linux or nwmain.exe is already running, accept --beside-client
#   to start anyway while still serializing on live.lock, record the perf warning in their startup output and
#   summary, and never signal or kill an existing client they did not launch.
# - Both harnesses refuse before starting anything when python3 cannot import Xlib.
# - A queued run names the run it waits for. A run that is killed, told to stop or past its turn stops its client,
#   removes the keys it copied and lets the next one start.
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
T=$(mktemp -d)
HOLDER=""
OTHER_PID=""
trap '[ -n "$HOLDER" ] && kill "$HOLDER" 2>/dev/null; [ -n "$OTHER_PID" ] && kill "$OTHER_PID" 2>/dev/null; rm -rf "$T"' EXIT

# Whether this machine has python-xlib is not this test's business either: one stub that imports, one that cannot.
mkdir -p "$T/xlib/Xlib" "$T/no-xlib/Xlib"
touch "$T/xlib/Xlib/__init__.py"
echo 'raise ImportError("stub")' > "$T/no-xlib/Xlib/__init__.py"
export PYTHONPATH="$T/xlib"
mkdir -p "$T/stage" "$T/win-stage" "$T/nwn/bin/linux-x86" "$T/nwn/bin/win32" "$T/nwn/data/lcv" "$T/user" "$T/bin" "$T/cache"
touch "$T/stage/libcx.so" "$T/win-stage/version.dll" \
    "$T/nwn/bin/linux-x86/nwmain-linux" "$T/nwn/bin/win32/nwmain.exe" "$T/nwn/data/lcv/fighter.bic"
cat > "$T/stage/cx-launch" <<'SH'
#!/bin/sh
env > "$STUB_OUT.client"
if [ -n "${STUB_LIFECYCLE:-}" ]; then
    mkdir -p "$(dirname "$XTOOL_LOG")"
    echo "first frame presented -- hook is LIVE" > "$XTOOL_LOG"
    echo "$$" > "$STUB_OUT.client_pid"
    if [ "$STUB_LIFECYCLE" = keepalive ]; then
        exec sleep 60
    fi
    exec sleep 4
fi
SH
cat > "$T/bin/proton" <<'SH'
#!/bin/sh
env > "$STUB_OUT.client"
if [ -n "${STUB_LIFECYCLE:-}" ]; then
    mkdir -p "$STEAM_COMPAT_DATA_PATH/pfx/drive_c/cxuser/logs"
    echo "first frame presented -- hook is LIVE" > "$STEAM_COMPAT_DATA_PATH/pfx/drive_c/cxuser/logs/cx.log"
    echo "$$" > "$STUB_OUT.client_pid"
    [ "$STUB_LIFECYCLE" = keepalive ] && exec sleep 60
    exit 0
fi
SH
cat > "$T/bin/steam-run" <<'SH'
#!/bin/sh
exec "$@"
SH
chmod +x "$T/stage/cx-launch" "$T/bin/proton" "$T/bin/steam-run"
# A stamp whose code fingerprint is this tree's: the stage counts as this tree's build.
{ git -C "$ROOT" rev-parse HEAD; echo "code $(python3 "$ROOT/tools/codehash.py" "$ROOT")"; } > "$T/stage/BUILT_FROM"
cat > "$T/bin/gamescope" <<'SH'
#!/bin/sh
env > "$STUB_OUT.env"
while [ "$#" -gt 0 ] && [ "$1" != -- ]; do shift; done
shift
if [ -n "${STUB_LIFECYCLE:-}" ]; then
    echo "Starting Xwayland on :99"
    "$@"
    exit $?
fi
exec "$@"
SH
# The player's own game, if one is open, is not this test's business: only the client name lookups are stubbed.
cat > "$T/bin/pgrep" <<'SH'
#!/bin/sh
case "$*" in
    "-x nwmain-linux")
        out=""
        [ -n "${STUB_OTHER_LINUX:-}" ] && out="$STUB_OTHER_LINUX"
        if [ -n "${STUB_OUT:-}" ] && [ -s "$STUB_OUT.client_pid" ]; then
            cpid=$(cat "$STUB_OUT.client_pid")
            if [ -n "$out" ]; then out="$out
$cpid"; else out="$cpid"; fi
        fi
        [ -n "$out" ] && { printf '%s\n' "$out"; exit 0; }
        exit 1
        ;;
    '-x nwmain\.exe')
        [ -n "${STUB_OTHER_WIN:-}" ] && { printf '%s\n' "$STUB_OTHER_WIN"; exit 0; }
        exit 1
        ;;
esac
PATH=${PATH#*:} exec pgrep "$@"
SH
chmod +x "$T/bin/gamescope" "$T/bin/pgrep"

fail=0
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; fail=1; fi; }

hold_lock() {
    mkdir -p "$T/cache/cx-build-slots"
    ( exec 9>"$T/cache/cx-build-slots/live.lock"; flock 9; exec sleep 30 ) &
    HOLDER=$!
    for _ in $(seq 1 50); do flock -n "$T/cache/cx-build-slots/live.lock" true || break; sleep 0.1; done
}

release_lock() {
    kill "$HOLDER" 2>/dev/null; wait "$HOLDER" 2>/dev/null; HOLDER=""
}

# run <name> [env assignments...] [-- extra run-live args...]: one --menu run against the stubs
run() {
    local name=$1; shift
    local env_args=() extra_args=()
    while [ $# -gt 0 ]; do
        if [ "$1" = "--" ]; then shift; extra_args=("$@"); break; fi
        env_args+=("$1"); shift
    done
    env -u LD_LIBRARY_PATH PATH="$T/bin:$PATH" XDG_CACHE_HOME="$T/cache" NWN_DIR="$T/nwn" NWN_USER_DIR="$T/user" \
        STUB_OUT="$T/$name" ${env_args+"${env_args[@]}"} \
        "$ROOT/tools/live/run-live.sh" --menu --stage "$T/stage" --out "$T/out-$name" ${extra_args+"${extra_args[@]}"} \
        > "$T/$name.log" 2>&1
}

# run_proton <name> [env assignments...] [-- extra run-proton-live args...]
run_proton() {
    local name=$1; shift
    local env_args=() extra_args=()
    while [ $# -gt 0 ]; do
        if [ "$1" = "--" ]; then shift; extra_args=("$@"); break; fi
        env_args+=("$1"); shift
    done
    env -u LD_LIBRARY_PATH PATH="$T/bin:$PATH" XDG_CACHE_HOME="$T/cache" NWN_DIR="$T/nwn" PROTON="$T/bin/proton" \
        STUB_OUT="$T/$name" ${env_args+"${env_args[@]}"} \
        "$ROOT/tools/live/run-proton-live.sh" --menu --seconds 0 --stage "$T/win-stage" --out "$T/out-$name" ${extra_args+"${extra_args[@]}"} \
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
hold_lock
run queued &
RUNNER=$!
sleep 2
check "a queued run says it waits on another run's lock" 'grep -q "waiting" "$T/queued.log"'
check "a queued run has not started while it waits" '[ ! -f "$T/queued.env" ]'
release_lock
wait "$RUNNER"
check "a queued run starts once the lock is free" '[ -f "$T/queued.env" ]'

# Without python-xlib every key and screenshot fails, minutes in: both harnesses say so up front instead.
run no-xlib PYTHONPATH="$T/no-xlib"; rc=$?
check "run-live refuses without python-xlib (exit 2) and names it" '[ "$rc" = 2 ] && grep -q "python-xlib" "$T/no-xlib.log"'
check "run-live starts nothing without python-xlib" '[ ! -f "$T/no-xlib.env" ]'
run_proton proton-no-xlib PYTHONPATH="$T/no-xlib"; rc=$?
check "run-proton-live refuses without python-xlib (exit 2) and names it" \
    '[ "$rc" = 2 ] && grep -q "python-xlib" "$T/proton-no-xlib.log"'
check "run-proton-live starts nothing without python-xlib" '[ ! -f "$T/proton-no-xlib.env" ]'

# ---- run-live.sh: --beside-client -----------------------------------------------------------------
run refuse-linux STUB_OTHER_LINUX=999999; rc=$?
check "run-live refuses by default when nwmain-linux is running (exit 2)" '[ "$rc" = 2 ]'
check "run-live refusal names nwmain-linux and --beside-client" \
    'grep -q "nwmain-linux" "$T/refuse-linux.log" && grep -q -- "--beside-client" "$T/refuse-linux.log"'
check "run-live does not launch gamescope when refusing nwmain-linux" '[ ! -f "$T/refuse-linux.env" ]'

run refuse-win STUB_OTHER_WIN=999998; rc=$?
check "run-live refuses by default when nwmain.exe is running (exit 2)" '[ "$rc" = 2 ]'
check "run-live refusal names nwmain.exe" 'grep -q "nwmain.exe" "$T/refuse-win.log"'
check "run-live does not launch gamescope when refusing nwmain.exe" '[ ! -f "$T/refuse-win.env" ]'

# --beside-client still queues on the machine-wide live.lock.
hold_lock
run beside-queued STUB_OTHER_LINUX=999999 -- --beside-client &
RUNNER=$!
sleep 2
check "run-live --beside-client still waits on live.lock" 'grep -q "waiting" "$T/beside-queued.log"'
check "run-live --beside-client has not started while lock is held" '[ ! -f "$T/beside-queued.env" ]'
release_lock
wait "$RUNNER"
check "run-live --beside-client starts once lock is free" '[ -f "$T/beside-queued.env" ]'

# Full run beside an existing dummy process: picks our own client, writes summary notice, never kills the other process.
sleep 60 &
OTHER_PID=$!
run beside-with-other STUB_LIFECYCLE=keepalive STUB_OTHER_LINUX="$OTHER_PID" -- --seconds 1 --beside-client
our_pid=$(cat "$T/beside-with-other.client_pid" 2>/dev/null)
check "run-live --beside-client selects its own client pid, not the external client" \
    '[ -n "$our_pid" ] && [ "$our_pid" != "$OTHER_PID" ] && grep -qxF "run-live: client pid $our_pid" "$T/beside-with-other.log"'
check "run-live --beside-client logs startup notice when another client was running" \
    'grep -qxF "run-live: beside     yes (nwmain-linux running at start -- not comparable for perf)" "$T/beside-with-other.log"'
check "run-live --beside-client writes perf notice to summary.txt when another client was running" \
    'grep -qxF "beside client   yes (nwmain-linux running at start -- not comparable for perf)" "$T/out-beside-with-other/summary.txt"'
check "run-live --beside-client never signals or kills the external client" 'kill -0 "$OTHER_PID" 2>/dev/null'
kill "$OTHER_PID" 2>/dev/null; wait "$OTHER_PID" 2>/dev/null; OTHER_PID=""

run beside-alone STUB_LIFECYCLE=1 -- --seconds 1 --expect-exit 6 --beside-client
check "run-live --beside-client logs startup notice when no other client was running" \
    'grep -qxF "run-live: beside     yes (no other client at start -- not comparable for perf)" "$T/beside-alone.log"'
check "run-live --beside-client writes perf notice to summary.txt when no other client was running" \
    'grep -qxF "beside client   yes (no other client at start -- not comparable for perf)" "$T/out-beside-alone/summary.txt"'

run normal-summary STUB_LIFECYCLE=1 -- --seconds 1 --expect-exit 6
check "run-live without --beside-client omits the beside client summary line" \
    '[ -f "$T/out-normal-summary/summary.txt" ] && ! grep -q "^beside client" "$T/out-normal-summary/summary.txt"'

# ---- run-proton-live.sh: --beside-client symmetry -------------------------------------------------
mkdir -p "$T/out-proton-refuse-linux"
touch "$T/out-proton-refuse-linux/keepme"
run_proton proton-refuse-linux STUB_OTHER_LINUX=999999; rc=$?
check "run-proton-live refuses by default when nwmain-linux is running (exit 2)" '[ "$rc" = 2 ]'
check "run-proton-live refusal names nwmain-linux and --beside-client" \
    'grep -q "nwmain-linux" "$T/proton-refuse-linux.log" && grep -q -- "--beside-client" "$T/proton-refuse-linux.log"'
check "run-proton-live does not start gamescope or wipe --out on refusal" \
    '[ ! -f "$T/proton-refuse-linux.env" ] && [ -f "$T/out-proton-refuse-linux/keepme" ]'

run_proton proton-refuse-win STUB_OTHER_WIN=999998; rc=$?
check "run-proton-live refuses by default when nwmain.exe is running (exit 2)" '[ "$rc" = 2 ]'
check "run-proton-live refusal names nwmain.exe" 'grep -q "nwmain.exe" "$T/proton-refuse-win.log"'
check "run-proton-live does not start gamescope when refusing nwmain.exe" '[ ! -f "$T/proton-refuse-win.env" ]'

hold_lock
run_proton proton-beside-queued STUB_OTHER_WIN=999998 -- --beside-client &
RUNNER=$!
sleep 2
check "run-proton-live --beside-client still waits on live.lock" 'grep -q "waiting" "$T/proton-beside-queued.log"'
check "run-proton-live --beside-client has not started while lock is held" '[ ! -f "$T/proton-beside-queued.env" ]'
release_lock
wait "$RUNNER"
check "run-proton-live --beside-client starts once lock is free" '[ -f "$T/proton-beside-queued.env" ]'

sleep 60 &
OTHER_PID=$!
run_proton proton-beside-with-other STUB_LIFECYCLE=1 STUB_OTHER_WIN="$OTHER_PID" -- --beside-client; rc=$?
check "run-proton-live --beside-client exits 0 beside an existing client" '[ "$rc" = 0 ]'
check "run-proton-live --beside-client prints startup and summary perf notice (with other client)" \
    '[ "$(grep -cxF "run-proton-live: beside yes (nwmain.exe running at start -- not comparable for perf)" "$T/proton-beside-with-other.log")" -eq 2 ]'
check "run-proton-live --beside-client never signals or kills the external client" 'kill -0 "$OTHER_PID" 2>/dev/null'
kill "$OTHER_PID" 2>/dev/null; wait "$OTHER_PID" 2>/dev/null; OTHER_PID=""

run_proton proton-beside-alone STUB_LIFECYCLE=1 -- --beside-client; rc=$?
check "run-proton-live --beside-client exits 0 with no other client" '[ "$rc" = 0 ]'
check "run-proton-live --beside-client prints startup and summary perf notice (no other client)" \
    '[ "$(grep -cxF "run-proton-live: beside yes (no other client at start -- not comparable for perf)" "$T/proton-beside-alone.log")" -eq 2 ]'

run_proton proton-normal STUB_LIFECYCLE=1; rc=$?
check "run-proton-live without --beside-client exits 0 and omits beside notice" \
    '[ "$rc" = 0 ] && ! grep -q "run-proton-live: beside" "$T/proton-normal.log"'

# ---- a turn on the lock: who holds it, how it ends ----------------------------------------------
# The pid of the harness itself behind a run started with "run NAME &" (the job is a wrapper around it).
harness_pid() {
    local pid
    for _ in $(seq 1 50); do
        for pid in $(PATH=${PATH#"$T/bin:"} pgrep -f -- "run-(proton-)?live.sh .*--out $T/out-$1( |\$)"); do
            [ "$(cat "/proc/$pid/comm" 2>/dev/null)" != env ] && [ -f "$T/$1.client_pid" ] && { echo "$pid"; return; }
        done
        sleep 0.2
    done
}
lock_free() { flock -n "$T/cache/cx-build-slots/live.lock" true; }
# until_true SECONDS CONDITION
until_true() { for _ in $(seq 1 $(($1 * 5))); do eval "$2" && return 0; sleep 0.2; done; return 1; }

run named STUB_LIFECYCLE=keepalive CX_LIVE_LABEL=first-session -- --seconds 60 &
RUNNER=$!
NAMED=$(harness_pid named)
run waiter LIVE_TICK_SECONDS=1 &
WAITER=$!
sleep 4
check "a queued run names the holder's label, folder and pid" \
    'grep -q "first-session" "$T/waiter.log" && grep -qF "$PWD" "$T/waiter.log" && grep -q "pid $NAMED" "$T/waiter.log"'
check "a queued run says how many are queued, and says it again" '[ "$(grep -c "1 queued" "$T/waiter.log")" -ge 2 ]'

# The holder is killed outright: no trap of its own runs.
touch "$T/out-named/home/.local/share/Neverwinter Nights/cdkey.ini"
kill -KILL "$NAMED"; wait "$RUNNER" 2>/dev/null
check "a killed run's client is stopped" 'until_true 10 "! kill -0 \$(cat \"$T/named.client_pid\") 2>/dev/null"'
check "a killed run's copied cd key is removed" \
    'until_true 5 "[ ! -e \"$T/out-named/home/.local/share/Neverwinter Nights/cdkey.ini\" ]"'
check "the next in the queue starts after a killed run" 'until_true 10 "[ -f \"$T/waiter.env\" ]"'
wait "$WAITER"

run termed STUB_LIFECYCLE=keepalive -- --seconds 60 &
RUNNER=$!
TERMED=$(harness_pid termed)
until_true 20 'grep -q settling "$T/termed.log"'
before=$SECONDS
kill -TERM "$TERMED"; wait "$RUNNER"; rc=$?
check "TERM ends a run within 5 s, as a failure" '[ "$rc" = 143 ] && [ $((SECONDS - before)) -lt 5 ]'
check "TERM frees the lock and stops the client" 'lock_free && ! kill -0 "$(cat "$T/termed.client_pid")" 2>/dev/null'

run too-long -- --seconds 400; rc=$?
check "a run longer than a turn is refused and told of --long-slot (exit 2)" \
    '[ "$rc" = 2 ] && grep -q -- "--long-slot" "$T/too-long.log" && [ ! -f "$T/too-long.env" ]'

# A wait that outlasts the turn, which no estimate sees coming.
run cut STUB_LIFECYCLE=keepalive LIVE_TURN_SECONDS=40 -- --seconds 6 --expect-exit 90; rc=$?
check "a run past its turn is cut (exit 2) and says so" '[ "$rc" = 2 ] && grep -q "cut at 40 s" "$T/cut.log"'
check "a cut run frees the lock and stops the client" 'lock_free && ! kill -0 "$(cat "$T/cut.client_pid")" 2>/dev/null'

run long-slot STUB_LIFECYCLE=1 LIVE_TURN_SECONDS=1 -- --seconds 1 --expect-exit 6 --long-slot 60
check "--long-slot runs past the usual turn" '[ -f "$T/out-long-slot/summary.txt" ]'

run_proton proton-named STUB_LIFECYCLE=keepalive CX_LIVE_LABEL=windows-session -- --seconds 100 &
RUNNER=$!
NAMED=$(harness_pid proton-named)
run proton-waiter LIVE_TICK_SECONDS=1 &
WAITER=$!
sleep 3
check "a run queued behind the Windows harness names its holder" 'grep -q "windows-session" "$T/proton-waiter.log"'
kill -KILL "$NAMED"; wait "$RUNNER" 2>/dev/null
check "a killed Windows run's client is stopped" 'until_true 10 "! kill -0 \$(cat \"$T/proton-named.client_pid\") 2>/dev/null"'
check "the next in the queue starts after a killed Windows run" 'until_true 10 "[ -f \"$T/proton-waiter.env\" ]"'
wait "$WAITER"
run_proton proton-too-long -- --seconds 400; rc=$?
check "the Windows harness refuses a run longer than a turn (exit 2)" '[ "$rc" = 2 ] && grep -q -- "--long-slot" "$T/proton-too-long.log"'
check "nothing holds the lock at the end" 'lock_free'

exit $fail
