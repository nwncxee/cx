#!/usr/bin/env bash
# Frame-rate run on a saved game: boots the real client headless (run-live.sh --menu), loads the save through
# the Load panel, soaks, and prints the steady-state frame, GPU and zone averages from the CX log.
#
#   tools/live/perf-save.sh --saves DIR [--soak N] [--label NAME] [--cfg 'key=value' ...]
#   tools/live/perf-save.sh --showcase perf-grass [...]   # a scenario's own scene instead of a save
#   --aniso N sets the anisotropic filtering mode, in the engine's options and in Alloy's own samplers (post.aniso). --override DIR copies its files into the throwaway override/ (e.g. a cx_*.shd shader variant).
#   --keys SCRIPT runs (xtool grammar) once the area has settled, e.g. "key:Return;type:/alloy bench;key:Return"
#   --passtime loads VK_LAYER_CX_passtime (tools/gpu-passtime) and prints GPU ms per debug label over the last
#     1000 presents: live frames, a timestamp at each label edge, (gaps) = a parent's time no child label claims.
#
#   --connect HOST:PORT --login SCRIPT joins a running server instead: SCRIPT (xtool grammar) gets from the character
#     panel to the login, and the soak starts when the log names an area other than the menu's backdrop.
#
# DIR holds ONE save folder (it is preselected on the Load panel). The user's real cx.cfg is passed through so
# knobs match play; each --cfg replaces that key. Click points are pixel constants for 2544x1378 at the
# copied settings.tml's UI scale. Steady state = every reporting period after the first two in the area.
#
# --showcase NAME hosts tools/live/showcase/NAME.{nss,policy} instead, so a scene the saves do not hold -- a
# grass area, say -- is measurable: the script walks the PC and settles the scene itself, and no save is needed.
set -uo pipefail
umask 077
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
# shellcheck source=tools/live/live-turn.sh
. "$ROOT/tools/live/live-turn.sh"
SAVES=""; SHOW=""; SOAK=90; LABEL="run"; OVERRIDES=(); EXTRA=""; OVR=""; LIVE=(); PASSTIME=0; CONNECT=""; LOGIN=""
while [ $# -gt 0 ]; do
    case "$1" in
        --saves) SAVES="$2"; shift 2 ;;
        --showcase) SHOW="$2"; shift 2 ;;
        --soak)  SOAK="$2"; shift 2 ;;
        --label) LABEL="$2"; shift 2 ;;
        --cfg)   OVERRIDES+=("$2"); shift 2 ;;
        --keys)  EXTRA="$2;"; shift 2 ;;
        --override) OVR="$2"; shift 2 ;;
        --aniso) LIVE+=(--aniso "$2"); shift 2 ;;
        --passtime) PASSTIME=1; shift ;;
        --connect) CONNECT="$2"; shift 2 ;;
        --login) LOGIN="$2"; shift 2 ;;
        *) echo "perf-save: unknown option $1" >&2; exit 2 ;;
    esac
done
[ -n "$SHOW" ] || [ -n "$CONNECT" ] || [ -d "$SAVES" ] || { echo "perf-save: --saves DIR, --showcase NAME or --connect HOST:PORT required" >&2; exit 2; }
pgrep -x nwmain-linux >/dev/null && { echo "perf-save: a client is running" >&2; exit 3; }

USER_CFG="$(python3 "$ROOT/tools/paths.py" NWN_USERDIR 2>/dev/null || echo "$HOME/.local/share/Neverwinter Nights")/cx.cfg"
declare -A over=()
for o in ${OVERRIDES+"${OVERRIDES[@]}"}; do over["${o%%=*}"]=1; done
args=()
if [ -f "$USER_CFG" ]; then
    while IFS= read -r l; do
        [[ -z "$l" || "$l" == \#* ]] && continue
        [ -n "${over["${l%%=*}"]+x}" ] && continue
        args+=(--cfg "$l")
    done < "$USER_CFG"
fi
for o in ${OVERRIDES+"${OVERRIDES[@]}"}; do args+=(--cfg "$o"); done

SAFE_LABEL=$(printf '%s' "$LABEL" | tr -c 'A-Za-z0-9._-' '_')
OUT="$(mktemp -d "${TMPDIR:-/tmp}/cx-perf-${SAFE_LABEL}-XXXXXX")"
chmod 700 "$OUT"
half=$(( SOAK * 500 ))
if [ "$PASSTIME" = 1 ]; then
    "$ROOT/tools/gpu-passtime/build.sh" >/dev/null || { echo "perf-save: the passtime layer did not build" >&2; exit 2; }
    export VK_ADD_LAYER_PATH="$ROOT/build/passtime${VK_ADD_LAYER_PATH:+:$VK_ADD_LAYER_PATH}"
    # the client's layers only: gamescope is a Vulkan app too, and the layer loaded into it crashes it
    export LIVE_CLIENT_LAYERS="VK_LAYER_CX_passtime${VK_INSTANCE_LAYERS:+:$VK_INSTANCE_LAYERS}"
    export PASSTIME_OUT="$OUT/passtime.txt" DISABLE_GAMESCOPE_WSI=1
fi
if [ -n "$OVR" ]; then
    mkdir -p "$OUT/home/.local/share/Neverwinter Nights/override" && cp "$OVR"/* "$OUT/home/.local/share/Neverwinter Nights/override/" || exit 2
fi
# A save arrives through the Load panel's two clicks; a showcase's own script puts the PC where it wants it, so
# the clicks go and the settle is the script's own jump and camera snap instead.
if [ -n "$CONNECT" ]; then
    mode=(--connect "$CONNECT" --seconds 6)
    script="${LOGIN};waitlog:AreaSettings: '(?!a_newchar):300000;sleep:20000;${EXTRA}sleep:$half;shot:$OUT/shot.png;sleep:$half"
elif [ -n "$SHOW" ]; then
    mode=(--showcase "$SHOW" --seconds $(( SOAK + 25 )))
    script="sleep:25000;${EXTRA}sleep:$half;shot:$OUT/shot.png"
else
    mode=(--menu --saves "$SAVES" --seconds 6)
    script="click:1269,705;sleep:3000;click:1410,914;sleep:20000;${EXTRA}sleep:$half;shot:$OUT/shot.png;sleep:$half"
fi
# The layer rewrites its report every 300 presents over a window of the last 1000, and the run ends by quitting
# through the UI -- so the main menu, which presents far faster than the game, overwrites the report with its own
# GUI-only frames before the process goes. The measurement is the last report written while the world still drew.
if [ "$PASSTIME" = 1 ]; then
    mkdir -p "$OUT"
    ( while sleep 2; do grep -q '^vulkan frame' "$OUT/passtime.txt" 2>/dev/null && cp "$OUT/passtime.txt" "$OUT/passtime-world.txt"; done ) &
    keeper=$!
fi
# A soak longer than one turn on the client lock has to ask for it. A login may wait out its 300 s waitlog first.
slot=$(( SOAK + $(live_key_seconds "$LOGIN;$EXTRA") + 120 ))
[ -n "$CONNECT" ] && slot=$(( slot + 300 ))
[ "$slot" -gt "$LIVE_TURN_SECONDS" ] && LIVE+=(--long-slot "$slot")
"$ROOT/tools/live/run-live.sh" "${mode[@]}" --width 2544 --height 1378 --out "$OUT" --keep \
    ${args+"${args[@]}"} ${LIVE+"${LIVE[@]}"} --keys "$script" > "$OUT.harness.log" 2>&1
rc=$?
[ -n "${keeper:-}" ] && kill "$keeper" 2>/dev/null
if grep -q 'waitlog TIMED OUT' "$OUT/xtool.log" 2>/dev/null; then
    echo "perf-save: the run never reached the world: $(grep 'waitlog TIMED OUT' "$OUT/xtool.log") ($OUT)" >&2
    exit 1
fi

python3 -I "$ROOT/tools/live/perf_save_grade.py" "$OUT/cx.log" "$LABEL" "$rc" "$OUT"
if [ "$PASSTIME" = 1 ]; then
    if [ -f "$OUT/passtime-world.txt" ]; then cat "$OUT/passtime-world.txt"
    elif [ -f "$OUT/passtime.txt" ]; then
        echo "perf-save: no report named 'vulkan frame' -- the world's labels never reached one; the last report as written:"
        cat "$OUT/passtime.txt"
    else echo "perf-save: --passtime wrote no report ($OUT/passtime.txt) -- grep '[passtime]' $OUT/engine-stdout.log"; fi
fi
