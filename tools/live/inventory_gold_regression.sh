#!/usr/bin/env bash
# Regression (#923): gold taken from the CX inventory's gold button and clicked onto an open chest's grid goes into the
# chest, on the Linux client against the module's own server. The showcase invgold gives the PC 500 gold and has it open
# an empty chest 8 s in; the keys press the gold button, type 120, confirm, and click the loot pane's grid. The grade
# reads the server's record of the purse and the chest. Exit 0 when every check holds, 1 when one does not, 2 when the
# run could not be made.
#
#   tools/live/inventory_gold_regression.sh [--out DIR]
# Given an open chest and the CX inventory, and a purse of at least 120 gold
# When the player carries 120 gold from the gold prompt and clicks the chest's grid
# Then the server takes 120 gold out of the purse and the chest holds it
set -u
# shellcheck disable=SC2016 # each check is a condition check() evals
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# shellcheck source=tools/live/inventory_key_run.sh
. "$ROOT/tools/live/inventory_key_run.sh"
out="$ROOT/.scratch/inventory-gold"
while [ $# -gt 0 ]; do
    case "$1" in
        --out) out="${2:?--out needs a folder}"; shift 2 ;;
        *) echo "inventory-gold: unknown argument $1" >&2; exit 2 ;;
    esac
done
# The gold button and a cell of the loot grid at the harness's 1280x720, the loot pane beside the centred window.
button="809,576" cell="881,206"
keys="sleep:13000;shot:$out/loot.png;move:$button;sleep:400;down:$button;sleep:150;up:$button;sleep:800"
keys="$keys;key:1;sleep:150;key:2;sleep:150;key:0;sleep:400;shot:$out/prompt.png;key:Return;sleep:500"
keys="$keys;move:$cell;sleep:400;shot:$out/carry.png;down:$cell;sleep:150;up:$cell;sleep:5000;shot:$out/after.png"
inventory_run "$ROOT/tools/live/run-live.sh" "$out" "$keys" --showcase invgold --cfg 'chat.enabled=0' || exit $?
markers="$out/showcase-markers.txt"
held() { grep -oE "^CXSHOW: $1 .*" "$markers" 2>/dev/null | sort | tail -1 | grep -oE "$2=[0-9]+" | cut -d= -f2; }
purse="$(held before purse)" chest="$(held before chest)"
[ -n "$purse" ] && [ -n "$chest" ] || { echo "the chest was never opened (see $markers)"; exit 2; }
purse_after="$(held gold purse)" chest_after="$(held gold chest)"
fail=0
check() { if eval "$2"; then echo "ok    $1"; else echo "FAIL  $1"; fail=1; fi; }
check "the window sent the gold to the container" 'grep -aqE "\[inv\] gold 120 -> container 0x" "$INV_LOG"'
check "the server took 120 out of the purse ($purse, ${purse_after:-unchanged})" '[ "${purse_after:-$purse}" = "$((purse - 120))" ]'
check "the chest holds 120 more ($chest, ${chest_after:-unchanged})" '[ "${chest_after:-$chest}" = "$((chest + 120))" ]'
echo "server:"; grep -E '^CXSHOW: (before|gold)' "$markers" | sed 's/^/  /'
exit "$fail"
