#!/usr/bin/env bash
# Regression: a page of a chest moves into a closed bag, out of it again, into the backpack and back into the chest with its
# layout kept, on the Linux client against the module's own server. The showcase invgroup gives the PC one empty magic bag
# and opens a chest three times; the keys open the bag in between, which closes the chest. The grade reads the server's
# record of what the chest, the bag and the backpack hold (inc_group marks every change) and the window's moves in cx.log.
# Exit 0 when every check holds, 1 when one does not, 2 when the run could not be made.
#
#   tools/live/inventory_group_regression.sh [--out DIR]
# Given a chest with ten items of several sizes, an empty bag opened once, and the CX inventory
# When the player presses Move page and clicks the bag, shift-clicks the bag and clicks the chest, moves the page to the
#   backpack's second page, that page to the third, and the third back to the chest, and last drags a box with Alt from an
#   amulet to a sword and drags the items in it to the backpack
# Then the server moves all ten items each time, and last the five in the box, and refuses none (the screenshots show the layout,
#   which NWScript cannot read)
set -u
# shellcheck disable=SC2016 # each check is a condition check() evals
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# shellcheck source=tools/live/inventory_key_run.sh
. "$ROOT/tools/live/inventory_key_run.sh"
out="$ROOT/.scratch/inventory-group"
while [ $# -gt 0 ]; do
    case "$1" in
        --out) out="${2:?--out needs a folder}"; shift 2 ;;
        *) echo "inventory-group: unknown argument $1" >&2; exit 2 ;;
    esac
done
# Centres at the harness's 1280x720, scale 1 (the window's top at y 128, the loot pane beside it): the bag in the backpack's
# bottom left corner, the two Move page buttons, tabs II and III, and the middle cells of a backpack and a chest page.
bag="493,527" lootmove="963,139" packmove="602,577" tab2="808,411" tab3="808,444" packmid="576,444" lootmid="947,240"
# On the chest's page as it is filled: the left amulet, the right sword, and the armor under the amulets.
amulet="914,206" sword="1013,260" armor="930,280"
click() { echo "move:$1;sleep:300;click:$1"; }
opened="waitlog:inv. loot open:60000;sleep:1500"
openbag="$(click "$bag");sleep:80;click:$bag;$opened"
keys="waitlog:inv. loot open:120000;sleep:1500;shot:$out/chest.png;$openbag;shot:$out/bag.png"
keys="$keys;$opened;$(click "$lootmove");move:$bag;sleep:500;shot:$out/overbag.png;click:$bag;sleep:3000;shot:$out/packed.png"
keys="$keys;$openbag;shot:$out/bagfull.png"
keys="$keys;$opened;move:$bag;sleep:300;keydown:Shift_L;sleep:200;click:$bag;sleep:200;keyup:Shift_L;move:$lootmid;sleep:500;shot:$out/overchest.png"
keys="$keys;click:$lootmid;sleep:3000;shot:$out/unpacked.png"
keys="$keys;$(click "$lootmove");sleep:300;$(click "$tab2");sleep:1500;move:$packmid;sleep:500;shot:$out/overpage.png;click:$packmid;sleep:3000;shot:$out/page2.png"
keys="$keys;$(click "$packmove");sleep:300;$(click "$tab3");sleep:1500;move:$packmid;sleep:500;click:$packmid;sleep:3000;shot:$out/page3.png"
keys="$keys;$(click "$packmove");move:$lootmid;sleep:500;shot:$out/overback.png;click:$lootmid;sleep:3000;shot:$out/back.png"
keys="$keys;keydown:Alt_L;sleep:200;move:$amulet;sleep:200;down:$amulet;sleep:200;move:960,230;sleep:200;move:$sword;sleep:300;shot:$out/box.png"
keys="$keys;up:$sword;sleep:200;keyup:Alt_L;sleep:300;move:$armor;sleep:200;down:$armor;sleep:200;move:800,350;sleep:200;move:$packmid;sleep:500"
keys="$keys;shot:$out/overboxed.png;up:$packmid;sleep:3000;shot:$out/boxed.png;sleep:18000"
inventory_run "$ROOT/tools/live/run-live.sh" "$out" "$keys" --showcase invgroup --cfg 'chat.enabled=0' --cfg 'inventory.mode=tabbed' || exit $?
markers="$out/showcase-markers.txt"
counts="$(grep -oE '^CXSHOW: count t=[0-9]+ .*' "$markers" | sort | sed 's/^CXSHOW: count t=[0-9]* //')"
held="$(printf '%s\n' "$counts" | head -1 | sed -E 's/chest=([0-9]+).*/\1/')"
[ -n "$held" ] && [ "$held" -gt 0 ] || { echo "the chest was never filled or never counted (see $markers)"; exit 2; }
fail=0
check() { if eval "$2"; then echo "ok    $1"; else echo "FAIL  $1"; fail=1; fi; }
after() { printf '%s\n' "$counts" | grep -qx "$1"; }
answered() { grep -acE "\[inv\] move of 0x[0-9a-f]+ answered $1" "$INV_LOG"; }
check "the closed bag took all $held items" 'after "chest=0 bag=$held pack=0"'
check "the chest took them out of the closed bag" '[ "$(printf "%s\n" "$counts" | grep -cx "chest=$held bag=0 pack=0")" -ge 3 ]'
check "the backpack's second page held them all" 'after "chest=0 bag=0 pack=$held"'
check "the chest had them back" '[ "$(printf "%s\n" "$counts" | grep -E "=$held( |\$)" | tail -1)" = "chest=$held bag=0 pack=0" ]'
check "the box that began on an item took five to the backpack" '[ "$(printf "%s\n" "$counts" | tail -1)" = "chest=$((held - 5)) bag=0 pack=5" ]'
# Five journeys, the one out of the bag into the chest by way of the backpack.
check "the server moved each item six times, and five once more ($(answered 1) for $((held * 6 + 5)))" '[ "$(answered 1)" = "$((held * 6 + 5))" ]'
check "the server refused none ($(answered 2))" '[ "$(answered 2)" = 0 ]'
check "nothing was said to stay behind" '! grep -aq "\[inv\] act Refused" "$INV_LOG"'
echo "server:"; printf '%s\n' "$counts" | sed 's/^/  /'
exit "$fail"
