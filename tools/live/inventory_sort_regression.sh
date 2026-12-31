#!/usr/bin/env bash
# Regression: the CX inventory sorts the whole backpack, finds it sorted the second time, and brings a locked item back to
# its place, on the Linux client against the module's own server. The showcase invsort fills the backpack with items of
# several sizes and holes between them. The grade reads the server's count of the items and the window's moves in cx.log.
# Exit 0 when every check holds, 1 when one does not, 2 when the run could not be made.
#
#   tools/live/inventory_sort_regression.sh [--out DIR]
# Given a backpack of 18 items on two pages, with holes between them
# When the player sorts all pages, turns the wheel meanwhile, sorts them again, locks one single item, drags it away and has it
#   put back
# Then the server moves items for the first sort and none for the second, one place is saved, the dragged item comes back in a
#   single move, and none is refused or lost (the screenshots show the order, which NWScript cannot read)
set -u
# shellcheck disable=SC2016 # each check is a condition check() evals
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# shellcheck source=tools/live/inventory_key_run.sh
. "$ROOT/tools/live/inventory_key_run.sh"
out="$ROOT/.scratch/inventory-sort"
while [ $# -gt 0 ]; do
    case "$1" in
        --out) out="${2:?--out needs a folder}"; shift 2 ;;
        *) echo "inventory-sort: unknown argument $1" >&2; exit 2 ;;
    esac
done
# Centres at the harness's 1280x720, scale 1 (the window's top at y 128): the Sort button, the first cell of page I, a cell
# of its last rows and the tab of page III. A menu row is picked by the number shown on it.
sort="665,577" first="477,378" tab3="808,444"
menu="move:$sort;sleep:300;click:$sort;sleep:600"
keys="sleep:20000;key:i;sleep:3000;shot:$out/mess.png;$menu;shot:$out/menu.png;key:2;sleep:250;scroll:$first,-3;shot:$out/sorting.png;sleep:8000;shot:$out/sorted.png"
keys="$keys;$menu;key:2;sleep:4000"
keys="$keys;$menu;key:4;sleep:400;click:$first;sleep:600;shot:$out/locked.png;key:Escape;sleep:300"
keys="$keys;move:$first;sleep:400;down:$first;sleep:200;move:500,400;sleep:200;move:700,420;sleep:200;move:$tab3;sleep:600;up:$tab3;sleep:3000;shot:$out/dragged.png"
keys="$keys;$menu;key:8;sleep:600;shot:$out/kinds.png;key:Escape;sleep:300;key:3;sleep:6000;shot:$out/back.png;sleep:15000"
inventory_run "$ROOT/tools/live/run-live.sh" "$out" "$keys" --showcase invsort --cfg 'chat.enabled=0' --cfg 'inventory.mode=tabbed' || exit $?
markers="$out/showcase-markers.txt"
held="$(grep -oE '^CXSHOW: count t=[0-9]+ pack=[0-9]+' "$markers" | tail -1 | sed 's/.*pack=//')"
[ -n "$held" ] && [ "$held" -gt 0 ] || { echo "the backpack was never filled or never counted (see $markers)"; exit 2; }
fail=0
check() { if eval "$2"; then echo "ok    $1"; else echo "FAIL  $1"; fail=1; fi; }
answered() { grep -acE "\[inv\] move of 0x[0-9a-f]+ answered $1" "$INV_LOG"; }
# The sorts' moves, before and after the second one said there was nothing to do; a drag by hand is not among them.
said="$(grep -aoE '\[inv\] move of 0x[0-9a-f]+ answered [12]|\[inv\] act Refused.*' "$INV_LOG")"
before="$(printf '%s\n' "$said" | sed '/act Refused/,$d' | grep -c answered)"
behind="$(printf '%s\n' "$said" | sed '1,/act Refused/d' | grep -c answered)"
check "the first sort moved items ($before moves for $held items)" '[ "$before" -gt 0 ]'
check "the second sort had nothing to do" '[ "$(printf "%s\n" "$said" | grep -c "act Refused")" = 1 ]'
check "the item dragged away came back in one move ($behind moves after the sorts)" '[ "$behind" = 1 ]'
check "the server refused none ($(answered 2))" '[ "$(answered 2)" = 0 ]'
check "the backpack held its $held items throughout" '[ "$(grep -cE "^CXSHOW: count t=" "$markers")" = 1 ]'
check "one place was saved" 'grep -rqsE "^inventory\.lock\.[^=]*\.at *= *\"?[0-9]+(\.[0-9a-f]+){5}\"?\$" "$out"'
exit "$fail"
