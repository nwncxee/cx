#!/usr/bin/env bash
# Regression: the CX inventory puts part stacks of the same item together and sorts the backpack in the order and from the
# corner picked in its menu, on the Linux client against the module's own server. The grade reads the server's count of each
# stack and the window's requests in cx.log.
# Exit 0 when every check holds, 1 when one does not, 2 when the run could not be made.
#
#   tools/live/inventory_order_regression.sh [--out DIR]
# Given potions in stacks of 4, 5 and 3, gems in stacks of 6 and 2, two part stacks of kits with other tags, two of arrows with
#   other properties, armor, swords, and a ring worth more than all of them
# When the player picks Value, Bottom right and Merge stacks in the Sort menu, sorts all pages, and sorts them again
# Then the potions and gems are put together before anything moves, the kits are tried once and the arrows never, the ring goes
#   to the bottom right corner, and the second sort asks for nothing
set -u
# shellcheck disable=SC2016 # each check is a condition check() evals
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# shellcheck source=tools/live/inventory_key_run.sh
. "$ROOT/tools/live/inventory_key_run.sh"
out="$ROOT/.scratch/inventory-order"
while [ $# -gt 0 ]; do
    case "$1" in
        --out) out="${2:?--out needs a folder}"; shift 2 ;;
        *) echo "inventory-order: unknown argument $1" >&2; exit 2 ;;
    esac
done
# Centres at the harness's 1280x720, scale 1: the Sort button, and the menu's last two rows, which have no number.
sort="665,577" from="760,681" merge="760,707"
menu="move:$sort;sleep:300;click:$sort;sleep:600"
keys="sleep:20000;key:i;sleep:3000;shot:$out/mess.png;$menu;key:9;sleep:600;shot:$out/orders.png;key:3;sleep:400"
keys="$keys;$menu;move:$from;sleep:300;click:$from;sleep:600;shot:$out/corners.png;key:4;sleep:400"
keys="$keys;$menu;move:$merge;sleep:300;click:$merge;sleep:400;$menu;shot:$out/menu.png;key:2;sleep:14000;shot:$out/sorted.png"
keys="$keys;$menu;key:2;sleep:6000;shot:$out/again.png;sleep:25000"
inventory_run "$ROOT/tools/live/run-live.sh" "$out" "$keys" --showcase invorder --cfg 'chat.enabled=0' --cfg 'inventory.mode=tabbed' || exit $?
markers="$out/showcase-markers.txt"
stacks="$(grep -oE '^CXSHOW: final [a-z0-9_]+=[0-9]+' "$markers" | sed 's/.*final //' | sort | tr '\n' ' ')"
ring="$(grep -oE '^CXSHOW: dearest [0-9a-f]+' "$markers" | sed 's/.*dearest //')"
[ -n "$stacks" ] && [ -n "$ring" ] || { echo "the backpack was never filled or never counted (see $markers)"; exit 2; }
fail=0
check() { if eval "$2"; then echo "ok    $1"; else echo "FAIL  $1"; fail=1; fi; }
asked="$(grep -aoE '\[inv\] act (Merge|Move|Refused) oid=0x[0-9a-f]+ mask=0x0 x=[0-9]+ y=[0-9]+' "$INV_LOG" | sed 's/.*act //')"
merges="$(printf '%s\n' "$asked" | grep -c '^Merge')"
want="nw_it_gem001=8 nw_it_medkit001=3 nw_it_medkit001=4 nw_it_mpotion001=10 nw_it_mpotion001=2 nw_wamar001=20 nw_wamar001=30"
check "the potions and gems were put together, the kits and arrows not ($stacks)" '[ "$(printf "%s" "$stacks" | tr " " "\n" | grep -E "gem|medkit|potion|wamar" | tr "\n" " " | sed "s/ $//")" = "$want" ]'
check "that took four requests, one of them for the kits ($merges)" '[ "$merges" = 4 ]'
check "they came before any move" '[ "$(printf "%s\n" "$asked" | head -4 | grep -c "^Merge")" = 4 ]'
check "the ring went to the bottom right corner" 'printf "%s\n" "$asked" | grep -E "^Move oid=0x[0-9a-f]*$ring " | tail -1 | grep -q "x=9 y=5$"'
check "the second sort had nothing to do" '[ "$(printf "%s\n" "$asked" | tail -1 | cut -d" " -f1)" = Refused ] && [ "$(printf "%s\n" "$asked" | grep -c "^Refused")" = 1 ]'
check "the menu's choices were saved" '[ "$(grep -rhsoE "^inventory\.(sortby|sortfrom|sortmerge) *= *\"?(value|bottomright|1|true)\"?\$" "$out" --include=cx.cfg | sort -u | wc -l)" = 3 ]'
exit "$fail"
