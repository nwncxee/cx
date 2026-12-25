#!/usr/bin/env bash
# Regression: the inventory search reaches every page of an open chest, in the Linux client. The showcase invsearch has the
# PC open a chest of six pages or more 8 s in, the item named CXSHOW Needle after 205 rings. The grade reads the pages the
# server sent before and after the typing (cx.log); found.png shows the needle scrolled into view with the rest dimmed, and
# cleared.png the empty box after a click on its clear button. Exit 0 when every check holds, 1 when one does not, 2 when the
# run could not be made.
#
#   tools/live/inventory_search_regression.sh [--out DIR]
# Given an open chest with pages the server has not sent
# When the player types an item's name in the inventory's search box
# Then the window asks for every page and scrolls the chest to the item
set -u
# shellcheck disable=SC2016 # each check is a condition check() evals
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# shellcheck source=tools/live/inventory_key_run.sh
. "$ROOT/tools/live/inventory_key_run.sh"
out="$ROOT/.scratch/inventory-search"
while [ $# -gt 0 ]; do
    case "$1" in
        --out) out="${2:?--out needs a folder}"; shift 2 ;;
        *) echo "inventory-search: unknown argument $1" >&2; exit 2 ;;
    esac
done
# The search box and its clear button at the harness's 1280x720, in the centred window's title bar.
box="594,139" clear="719,139"
keys="sleep:15000;shot:$out/loot.png;click:$box;sleep:300;type:needle;sleep:12000;shot:$out/found.png;click:$clear;sleep:800;shot:$out/cleared.png"
inventory_run "$ROOT/tools/live/run-live.sh" "$out" "$keys" --showcase invsearch --cfg 'chat.enabled=0' || exit $?
grep -q '^CXSHOW: stuffed ' "$out/showcase-markers.txt" 2>/dev/null || { echo "the chest was never filled (see $out/showcase-markers.txt)"; exit 2; }
pages="$(grep -aoE '\[inv\] loot page [0-9]+ arrived \(0x[0-9a-f]+, [0-9]+ pages' "$INV_LOG" | tail -1 | grep -oE '[0-9]+ pages' | grep -oE '[0-9]+')"
sent="$(grep -aoE '\[inv\] loot page [0-9]+ arrived' "$INV_LOG" | grep -oE '[0-9]+' | sort -un | wc -l)"
fail=0
check() { if eval "$2"; then echo "ok    $1"; else echo "FAIL  $1"; fail=1; fi; }
check "the chest has pages out of view (${pages:-0}, three show at once)" '[ "${pages:-0}" -gt 3 ]'
check "the server sent every page ($sent of ${pages:-0})" '[ "$sent" = "${pages:-0}" ]'
echo "log:"; grep -aE '\[inv\] loot (open|page)' "$INV_LOG" | sed 's/.*\[inv\]/ /' | head -40
echo "look at $out/found.png and $out/cleared.png"
exit "$fail"
