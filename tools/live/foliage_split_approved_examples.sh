#!/usr/bin/env bash
# Approved examples (approved-spec) for the CX-775 foliage split, on the real client. CX775-7 is perf_ab.sh on the
# perf-forest showcase against a base checkout whose managed/ and native/ are PR #457 at 36d42205; CX775-8 runs the
# leaves showcase twice from this checkout, with Alloy and with it off, and leaves_grade.py compares the two. Each
# example prints its own PASS or FAIL line. Exit 0 when both pass, 1 when one fails, 2 when a run could not be made.
#
#   nix develop -f shell.nix -c bash CAP 2900 6G -- tools/live/foliage_split_approved_examples.sh --base DIR [--rounds N] [--only 7|8]
# (inside the dev shell, as run-live.sh needs; CAP is cap.sh)
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
BASE=""; ROUNDS=3; ONLY=""
while [ $# -gt 0 ]; do
    case "$1" in
        --base) BASE="$2"; shift 2 ;;
        --rounds) ROUNDS="$2"; shift 2 ;;
        --only) ONLY="$2"; shift 2 ;;
        *) echo "foliage-split: unknown option $1" >&2; exit 2 ;;
    esac
done
worst=0
note() { [ "$1" -gt "$worst" ] && worst=$1; }

# Given a forest of base-game trees ahead of the player, at noon in clear weather
# When the frame draws
# Then cx.log reports less GPU time per frame than PR #457 as it stands (36d42205), on the same view and settings
if [ "$ONLY" != 8 ]; then
    "$ROOT/tools/live/perf_ab.sh" --base "$BASE" --base-rev 36d42205 --label "the forest" --expect less --rounds "$ROUNDS" \
        -- --showcase perf-forest
    note $?
fi

# Given two base-game trees, one behind the other, their leaves overlapping on screen
# When the frame draws
# Then where a front leaf is solid the tree behind does not show through it, and its soft edges still blend, as with Alloy off
if [ "$ONLY" != 7 ]; then
    OUT="$(mktemp -d "${TMPDIR:-/tmp}/cx-leaves.XXXXXX")"
    # one still frame to compare: no temporal smoothing, no bloom or shadow from the other tree reaching the front one
    still=(--cfg post.aa=off --cfg post.scale=1 --cfg post.bloom=0 --cfg shadow.enabled=0)
    # sound off in both: with Alloy off, CX sound puts up a banner about the missing geometry mid-scene
    quiet=(--cfg sound.enabled=0)
    # a run's own PASS/FAIL grades the session, not the trees: the grader reads the shots and exits 2 when one is missing
    "$ROOT/tools/live/run-live.sh" --showcase leaves --out "$OUT/alloy" "${still[@]}" "${quiet[@]}" >"$OUT/alloy.log" 2>&1
    "$ROOT/tools/live/run-live.sh" --showcase leaves --out "$OUT/vanilla" --cfg alloy.enabled=0 "${quiet[@]}" >"$OUT/vanilla.log" 2>&1
    python3 -I "$ROOT/tools/live/leaves_grade.py" "$OUT/alloy/shots" "$OUT/vanilla/shots"
    rc=$?
    note $rc
    [ "$rc" = 2 ] && echo "foliage-split: a leaves run made no shots, or its trees did not overlap (the grader's line above; see $OUT/*.log)" >&2
    echo "  shots in $OUT"
fi
exit $worst
