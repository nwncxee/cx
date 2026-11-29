#!/usr/bin/env bash
# A frame-time A/B on the real client: perf-save.sh from a BASE checkout whose managed/ and native/ equal BASE_REV
# (its staged cx-linux-x64/ built) and from this one, alternating, ROUNDS times, with the same perf-save options
# after --; each run's figure is the median GPU time per frame from cx.log's last [vkgpu] lines. The verdict is on
# the paired difference base - this: "less" passes when it is two standard errors clear of zero, "no-worse" when
# this build is at most two standard errors plus 0.05 ms slower. Exit 0 PASS, 1 FAIL, 2 when a run could not be
# made or is not comparable.
#
#   tools/live/perf_ab.sh --base DIR --base-rev SHA --label NAME --expect less|no-worse [--rounds N] -- PERF-SAVE-ARGS...
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
BASE=""; BASE_REV=""; LABEL=""; ROUNDS=3; EXPECT=""
while [ $# -gt 0 ]; do
    case "$1" in
        --base) BASE="$2"; shift 2 ;;
        --base-rev) BASE_REV="$2"; shift 2 ;;
        --label) LABEL="$2"; shift 2 ;;
        --rounds) ROUNDS="$2"; shift 2 ;;
        --expect) EXPECT="$2"; shift 2 ;;
        --) shift; break ;;
        *) echo "perf-ab: unknown option $1" >&2; exit 2 ;;
    esac
done
[ -n "$BASE_REV" ] && git -C "$BASE" diff --quiet "$BASE_REV" HEAD -- managed native 2>/dev/null \
    && [ -z "$(git -C "$BASE" status --porcelain -- managed native)" ] && [ -f "$BASE/cx-linux-x64/cx_managed.so" ] \
    || { echo "perf-ab: --base must be a clean checkout whose managed/ and native/ equal $BASE_REV, with its cx-linux-x64/ built" >&2; exit 2; }
[ -f "$ROOT/cx-linux-x64/cx_managed.so" ] || { echo "perf-ab: this checkout has no built cx-linux-x64/" >&2; exit 2; }
case "$EXPECT" in less|no-worse) ;; *) echo "perf-ab: --expect less or no-worse" >&2; exit 2 ;; esac
[ -n "$LABEL" ] || { echo "perf-ab: --label NAME is required" >&2; exit 2; }

# One perf-save run from checkout $1, labelled $2; echoes its GPU ms per frame, or fails.
run() {
    local out rc gpu
    out="$("$1/tools/live/perf-save.sh" --label "$2" "${@:3}")"
    rc=$?
    [ "$rc" = 3 ] && { echo "perf-ab: a client is already running" >&2; return 1; }
    if grep -q "VRAM OVER BUDGET" <<<"$out"; then echo "perf-ab: run $2 oversubscribed VRAM -- not comparable" >&2; return 1; fi
    gpu="$(python3 -I - "$(sed -n 's/^  out \([^ ]*\) .*/\1/p' <<<"$out")/cx.log" <<'PY'
import re, statistics, sys
try: lines = open(sys.argv[1], encoding="utf-8", errors="replace").read().splitlines()
except OSError: sys.exit(0)
g = [float(m.group(1).replace(",", ".")) for l in lines if (m := re.search(r"\[vkgpu\] ([\d.,]+) ms GPU per frame", l))]
g = g[-max(1, min(len(g) - 2, 8)):] if g else []
if g: print(f"{statistics.median(g):.3f}")
PY
)"
    [ -n "$gpu" ] || { echo "perf-ab: run $2 reported no GPU time:" >&2; echo "$out" >&2; return 1; }
    echo "$gpu"
}

pairs=()
for r in $(seq 1 "$ROUNDS"); do
    b="$(run "$BASE" "ab-base-$r" "$@")" || exit 2
    t="$(run "$ROOT" "ab-this-$r" "$@")" || exit 2
    echo "round $r: base $b ms, this $t ms GPU per frame"
    pairs+=("$b" "$t")
done
python3 -I - "$EXPECT" "$LABEL" "$BASE_REV" "${pairs[@]}" <<'PY'
import math, statistics, sys
expect, label, rev, xs = sys.argv[1], sys.argv[2], sys.argv[3], [float(x) for x in sys.argv[4:]]
d = [b - t for b, t in zip(xs[::2], xs[1::2])]
m, sd, n = statistics.mean(d), statistics.stdev(d) if len(d) > 1 else 0.0, len(d)
se2 = 2 * sd / math.sqrt(n)
ok = m > se2 if expect == "less" else -m <= se2 + 0.05
print(f"{'PASS' if ok else 'FAIL'}: {label} costs {m:.3f} ms less GPU per frame than {rev} "
      f"(sd {sd:.3f} over {n} rounds, expected {expect})")
sys.exit(0 if ok else 1)
PY
