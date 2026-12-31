#!/usr/bin/env bash
# Regression: the player makes a group of items by name in the CX inventory, gives it a page, and a sort takes the items of that
# name there, on the Linux client against the module's own server. The grade reads the window's requests in cx.log and the saved
# settings.
# Exit 0 when every check holds, 1 when one does not, 2 when the run could not be made.
#
#   tools/live/inventory_item_groups_regression.sh [--out DIR]
# Given a potion, a sword and a gem with "Mending" in their names, one name colored whole and one in the middle of the word,
#   among four other items
# When the player adds a group in Edit item groups, types "mending" under The name contains, turns page III on for it, and sorts
#   all pages twice
# Then those three items go to page III and no other item does, the second sort asks for nothing, and the group is saved
set -u
# shellcheck disable=SC2016 # each check is a condition check() evals
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# shellcheck source=tools/live/inventory_key_run.sh
. "$ROOT/tools/live/inventory_key_run.sh"
out="$ROOT/.scratch/inventory-item-groups"
while [ $# -gt 0 ]; do
    case "$1" in
        --out) out="${2:?--out needs a folder}"; shift 2 ;;
        *) echo "inventory-item-groups: unknown argument $1" >&2; exit 2 ;;
    esac
done
# Centres at the harness's 1280x720, scale 1: the Sort button, and in the panel Add a group, the first empty box under The name
# contains, page III's switch once scrolled to the end, and the close button; then the backpack's third page.
sort="665,577" add="802,338" box="724,454" page="901,303" close="931,149" third="807,443"
menu="move:$sort;sleep:300;click:$sort;sleep:600"
keys="sleep:20000;key:i;sleep:3000;shot:$out/before.png;$menu;key:8;sleep:600;key:8;sleep:1500;click:$add;sleep:1500"
keys="$keys;click:$box;sleep:500;type:mending;sleep:500;key:Return;sleep:900;shot:$out/group.png;scroll:740,400,-40;sleep:1500"
keys="$keys;click:$page;sleep:800;shot:$out/page.png;click:$close;sleep:1000;$menu;key:2;sleep:12000;click:$third;sleep:2500"
keys="$keys;shot:$out/third.png;$menu;key:8;sleep:600;shot:$out/menu.png;key:Escape;sleep:400;key:Escape;sleep:600;$menu;key:2;sleep:6000"
inventory_run "$ROOT/tools/live/run-live.sh" "$out" "$keys" --showcase invgroups --cfg 'chat.enabled=0' --cfg 'inventory.mode=tabbed' || exit $?
markers="$out/showcase-markers.txt"
mending="$(grep -oE '^CXSHOW: mending [0-9a-f]+' "$markers" | sed 's/.*mending //' | sort | tr '\n' ' ')"
[ "$(printf '%s' "$mending" | wc -w)" = 3 ] || { echo "the backpack was never filled (see $markers)"; exit 2; }
fail=0
check() { if eval "$2"; then echo "ok    $1"; else echo "FAIL  $1"; fail=1; fi; }
asked="$(grep -aoE '\[inv\] act (Move|Refused) oid=0x[0-9a-f]+ mask=0x0 x=[0-9]+ y=[0-9]+' "$INV_LOG" | sed 's/.*act //')"
# Page III is rows 12 to 17.
there="$(printf '%s\n' "$asked" | grep -E '^Move .* y=1[2-7]$' | sed -E 's/^Move oid=0x80*([0-9a-f]+) .*/\1/' | sort | tr '\n' ' ')"
check "the three named items went to page III and nothing else did ($there)" '[ "$there" = "$mending" ]'
check "the second sort had nothing to do" '[ "$(printf "%s\n" "$asked" | tail -1 | cut -d" " -f1)" = Refused ] && [ "$(printf "%s\n" "$asked" | grep -c "^Refused")" = 1 ]'
check "the group was saved" 'grep -rhsqE "^inventory\.group\.0\.0 *= *\"?contains:mending\"?$" "$out" --include=cx.cfg'
exit "$fail"
