# shellcheck shell=bash
# Sourced by run-live.sh and run-proton-live.sh after isolate.sh: one run's turn on the machine-wide client lock.
#
# The lock belongs to a small keeper process, not to the harness. Every child of a shell inherits its open lock, so a
# harness killed outright used to leave the lock with whatever it had started, and the queue stood still. The keeper
# watches the harness. Once the harness is gone, however it died, the keeper kills what the run started, removes the
# keys it copied, and lets go. It also cuts a turn that runs past its time.
#
#   live_plan WHO SECONDS LONG_SLOT           refuses (2) a run that will not fit a turn
#   live_take_turn WHO TAG OUT [FILE...]      waits for the lock; FILEs are removed when the turn ends
#   live_wait COMMAND...                      runs a command that a signal may interrupt
#   live_release                              ends the turn; call it from the caller's own EXIT trap

# A turn's length, and how often a waiting run says who it waits for.
LIVE_TURN_SECONDS="${LIVE_TURN_SECONDS:-300}"
LIVE_TICK_SECONDS="${LIVE_TICK_SECONDS:-60}"
LIVE_QUEUE_SECONDS=2400
# Booting the client and quitting it, on top of what the run asks for.
LIVE_OVERHEAD_SECONDS=30
LIVE_LIB_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# Process $1's start time in clock ticks: with the pid, it names one process for good.
live_ticks() { sed 's/^.*) //' "/proc/$1/stat" 2>/dev/null | awk '{print $20}'; }

# Is process $1, started at $2, still running? A zombie is not.
live_running() {
    local stat
    stat=$(sed 's/^.*) //' "/proc/$1/stat" 2>/dev/null) || return 1
    [ -n "$stat" ] && [ "${stat%% *}" != Z ] && [ "$(awk '{print $20}' <<<"$stat")" = "$2" ]
}

live_clock() { printf '%dm%02ds' $(($1 / 60)) $(($1 % 60)); }

# The seconds an xtool key script takes at least: its sleeps, held keys and drags, and a tenth of a second a screenshot.
# A waitlog step ends when its line comes, so it counts for nothing here.
live_key_seconds() {
    printf '%s' "$1" | awk -v RS=';' '
        { gsub(/^[ \t\n]+|[ \t\n]+$/, ""); split($0, p, ":") }
        p[1] == "sleep" { ms += p[2] }
        p[1] == "hold"  { ms += (p[3] == "" ? 300 : p[3]) }
        p[1] == "rel"   { split(p[2], r, ","); ms += r[3] * r[4] }
        p[1] == "shot"  { ms += 100 }
        END { printf "%d\n", (ms + 999) / 1000 }'
}

# Sets LIVE_CAP, the seconds this run may hold the lock, and LIVE_EXPECT, what it should need.
live_plan() {
    local who=$1 seconds=$2 slot=$3
    case "$slot" in *[!0-9]*) echo "$who: --long-slot needs a number of seconds" >&2; return 2 ;; esac
    LIVE_CAP=${slot:-$LIVE_TURN_SECONDS}
    LIVE_EXPECT=$((seconds + LIVE_OVERHEAD_SECONDS))
    [ "$LIVE_EXPECT" -gt "$LIVE_CAP" ] || return 0
    if [ -n "$slot" ]; then
        echo "$who: this run needs about ${LIVE_EXPECT}s, more than --long-slot $slot" >&2
    else
        echo "$who: this run needs about ${LIVE_EXPECT}s and a turn on the client lock is ${LIVE_CAP}s: split it, or pass --long-slot SECONDS" >&2
    fi
    return 2
}

# One line on who holds the lock and how many runs wait for it, this one included.
live_queue_line() {
    local -A h=()
    local k v queued held=""
    while IFS='=' read -r k v; do [ -n "$k" ] && h[$k]=$v; done 2>/dev/null < "$LIVE_HOLDER"
    queued=$(awk -v inode=":$(stat -c %i "$LIVE_LOCK")\$" '$2 == "->" && $3 == "FLOCK" && $7 ~ inode' /proc/locks 2>/dev/null | wc -l)
    if [ -n "${h[keeper]:-}" ] && live_running "${h[keeper]}" "${h[keeper_ticks]:-}"; then
        held="held $(live_clock $(($(date +%s) - h[since]))) of about $(live_clock "${h[expect]}") (cut at $(live_clock "${h[cap]}"))"
        held="$held by ${h[who]} pid ${h[pid]}${h[label]:+, ${h[label]}}, started in ${h[from]}, output ${h[out]}"
    else
        held="holder unknown (a harness too old to say, or a run being cleaned up)"
    fi
    echo "$LIVE_WHO: another live run holds the client lock -- waiting for it (up to $((LIVE_QUEUE_SECONDS / 60)) min), $queued queued; $held"
}

# Blocks on the lock once, so a run keeps its place in the queue, and prints the queue line every tick meanwhile.
live_queue() {
    local ended rc
    flock -w "$LIVE_QUEUE_SECONDS" 9 &
    LIVE_WAITER=$!
    sleep 0.2
    while :; do
        live_queue_line
        sleep "$LIVE_TICK_SECONDS" 9>&- &
        LIVE_TICK=$!
        wait -n -p ended "$LIVE_WAITER" "$LIVE_TICK"; rc=$?
        [ "${ended:-}" = "$LIVE_WAITER" ] && break
    done
    kill "$LIVE_TICK" 2>/dev/null
    LIVE_WAITER="" LIVE_TICK=""
    [ "$rc" = 0 ] || { echo "$LIVE_WHO: waited $((LIVE_QUEUE_SECONDS / 60)) min for the client lock -- giving up" >&2; return 1; }
}

# Takes the lock and hands it to a keeper. From here on INT, TERM and the keeper's cut all end the run at once.
live_take_turn() {
    local record
    LIVE_WHO=$1 LIVE_TAG=$2
    local out=$3
    shift 3
    LIVE_SCRUB=("$@")
    LIVE_LOCK="${CX_LIVE_LOCK:-${XDG_CACHE_HOME:-$HOME/.cache}/cx-build-slots/live.lock}"
    LIVE_HOLDER="${LIVE_LOCK%.lock}.holder"
    mkdir -p "$(dirname "$LIVE_LOCK")"
    trap live_release EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM
    trap 'echo "$LIVE_WHO: cut at $LIVE_CAP s, the end of its turn on the client lock: split the run, or pass --long-slot SECONDS" >&2; exit 2' USR1
    exec 9>>"$LIVE_LOCK"
    flock -n 9 || live_queue || exit 2

    # The label is whatever names the caller to the others in the queue: an agent's session id when its tool sets one.
    record="who=$LIVE_WHO
pid=$$
label=$(tr '\n' ' ' <<<"${CX_LIVE_LABEL:-${CLAUDE_CODE_SESSION_ID:+session $CLAUDE_CODE_SESSION_ID}}" | sed 's/ *$//')
from=${PWD//$'\n'/ }
out=${out//$'\n'/ }
since=$(date +%s)
expect=$LIVE_EXPECT
cap=$LIVE_CAP"
    # Its own session, so a signal to the harness's group misses it, and no shared output, so no reader waits on it.
    # shellcheck disable=SC2016 # expanded by the keeper's own shell
    setsid bash -c '. "$1/isolate.sh"; . "$1/live-turn.sh"; shift; live_keep "$@"' cx-live-keeper \
        "$LIVE_LIB_DIR" "$$" "$(live_ticks $$)" "$LIVE_CAP" "$LIVE_TAG" "$LIVE_HOLDER" "$record" "$@" \
        </dev/null >/dev/null 2>&1 &
    LIVE_KEEPER=$!
    for _ in $(seq 1 100); do
        grep -qx "keeper=$LIVE_KEEPER" "$LIVE_HOLDER" 2>/dev/null && { exec 9>&-; return 0; }
        sleep 0.05
    done
    echo "$LIVE_WHO: the lock's keeper never started" >&2
    exit 2
}

# The keeper. It inherited the lock on fd 9, and its exit is what frees it.
live_keep() {
    local owner=$1 ticks=$2 cap=$3 tag=$4 holder=$5 record=$6 deadline
    shift 6
    printf 'keeper=%s\nkeeper_ticks=%s\n%s\n' "$$" "$(live_ticks $$)" "$record" > "$holder.$$" && mv -f "$holder.$$" "$holder"
    deadline=$((SECONDS + cap))
    while live_running "$owner" "$ticks" && [ "$SECONDS" -lt "$deadline" ]; do sleep 0.5 9>&-; done
    if live_running "$owner" "$ticks"; then
        kill -USR1 "$owner" 2>/dev/null
        for _ in $(seq 1 20); do live_running "$owner" "$ticks" || break; sleep 0.5 9>&-; done
        live_running "$owner" "$ticks" && kill -KILL "$owner" 2>/dev/null
    fi
    # Again for a moment: a client still between fork and exec carries no tag yet.
    for _ in 1 2 3 4; do live_end "$tag" "$@"; sleep 0.5 9>&-; done
    rm -f "$holder"
}

# Kills every process of run $1 and removes the files after it.
live_end() {
    live_sweep "$1"
    shift
    [ $# -eq 0 ] || rm -f -- "$@" 2>/dev/null
}

# A shell runs its traps only between foreground commands, so anything long goes through here.
live_wait() {
    local rc
    "$@" &
    LIVE_CHILD=$!
    wait "$LIVE_CHILD"; rc=$?
    LIVE_CHILD=""
    return $rc
}

live_release() {
    local pid
    for pid in ${LIVE_CHILD:-} ${LIVE_WAITER:-} ${LIVE_TICK:-}; do kill -KILL "$pid" 2>/dev/null; done
    [ -n "${LIVE_KEEPER:-}" ] || return 0
    live_end "$LIVE_TAG" "${LIVE_SCRUB[@]}"
    # The record goes first: once the keeper is gone the next run may have written its own.
    rm -f "$LIVE_HOLDER"
    kill -KILL "$LIVE_KEEPER" 2>/dev/null
    wait "$LIVE_KEEPER" 2>/dev/null
    LIVE_KEEPER=""
}
