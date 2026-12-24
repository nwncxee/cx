#!/usr/bin/env bash
# Regression: a potion dragged from the CX inventory onto a henchman's portrait on the party bar is used on the henchman,
# as the stock panel's drag does, in the Linux client. The showcase invportrait empties the PC's backpack, gives it one
# potion of cure light wounds (bottom-left cell) and adds a henchman with 5 hit points; the key opens the CX window at
# 15 s and the drag runs at 18 s. The server's marks give the henchman's hit points and the potion's holder before and after.
# Exit 0 PASS, 1 FAIL, 2 when the run could not be made.
#
#   tools/live/inventory_portrait_regression.sh [--out DIR]
# Given a hurt henchman on the party bar and a healing potion in the CX inventory window
# When the player drags the potion onto the henchman's portrait
# Then the potion is used on the henchman: it is gone and the henchman has more hit points
set -u
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# shellcheck source=tools/live/inventory_key_run.sh
. "$ROOT/tools/live/inventory_key_run.sh"
out="$ROOT/.scratch/inventory-portrait"
[ "${1:-}" = --out ] && out="${2:?--out needs a folder}"
# The harness's 1280x720 with the window centred: the bottom-left backpack cell, then the henchman's portrait at the right
# edge, under the player's own and the panel buttons.
potion="476,540" portrait="1220,210"
drag="move:$potion;sleep:400;down:$potion;sleep:200;move:486,530;sleep:200;move:700,400;sleep:200;move:1100,200;sleep:200"
drag="$drag;move:$portrait;sleep:600;shot:$out/over.png;up:$portrait"
inventory_run "$ROOT/tools/live/run-live.sh" "$out" "sleep:15000;key:i;sleep:3000;$drag;sleep:4000;shot:$out/after.png;sleep:26000" \
    --showcase invportrait --cfg 'chat.enabled=0' || exit $?
markers="$out/showcase-markers.txt"
hp() { grep -oE "^CXSHOW: $1 friend hp -?[0-9]+" "$markers" 2>/dev/null | grep -oE -- '-?[0-9]+$'; }
before="$(hp before)" after="$(hp after)"
grep -q '^CXSHOW: friend .* joined' "$markers" 2>/dev/null && grep -q '^CXSHOW: before potion held' "$markers" \
    && [ -n "$before" ] && [ -n "$after" ] || { echo "the henchman or the potion never arrived (see $markers)"; exit 2; }
if [ "$after" -gt "$before" ] && grep -q '^CXSHOW: after potion gone' "$markers"; then echo "PASS the potion healed the henchman: $before -> $after hit points"
else echo "FAIL henchman $before -> $after hit points, $(grep -o 'after potion .*' "$markers"), drop logged $(grep -ac '\[inv\] act Drop' "$INV_LOG") time(s) ($INV_LOG)"; exit 1; fi
