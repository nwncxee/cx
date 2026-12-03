#!/usr/bin/env bash
# Regression check for the ground mist's place in the frame: the airdust showcase (a crypt's dust at noon, then an
# outdoor area at 23:00 under the night mist), graded off the one line cx.log says where the dust lay.
#   Given the night mist over an outdoor area with grass, a cloaked PC and the blended class in view
#   When the frame draws
#   Then cx.log says the air's dust lies over every world pass of the frame, and never that a world pass drew over it
# Exit 0 PASS, 1 FAIL, 2 when a run itself could not be made.
#
#   tools/live/air_order_regression.sh [--out DIR]
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OUT=""
while [ $# -gt 0 ]; do
    case "$1" in
        --out) OUT="${2:-}"; shift 2 ;;
        *) echo "air-order: unknown argument $1" >&2; exit 2 ;;
    esac
done
[ -n "$OUT" ] || OUT="$ROOT/.scratch/air-order-$(date +%s)"
"$ROOT/tools/live/run-live.sh" --showcase airdust --cfg chat.enabled=0 --seconds 90 --out "$OUT"
rc=$?
[ -f "$OUT/cx.log" ] || { echo "air-order: the run left no cx.log (run-live exit $rc, $OUT)"; exit 2; }
under="$(grep -a "world pass(es) drew over the air's dust" "$OUT/cx.log" | head -1)"
if [ -n "$under" ]; then echo "FAIL: $under ($OUT)"; exit 1; fi
if ! grep -aq "the air's dust lies over every world pass of the frame" "$OUT/cx.log"; then
    echo "FAIL: cx.log never says where the dust lay, so no dust was laid this run ($OUT)"; exit 1
fi
echo "PASS: the air's dust lies over every world pass of the frame ($OUT)"
exit 0
