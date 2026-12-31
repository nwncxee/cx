#!/usr/bin/env bash
# Regression: locked items of the CX inventory, on the Linux client against the module's own server. A locked item that is
# gained again goes back to its place, an item that comes and goes over and over does not make the client send moves without
# end, and a store gets no locked item. The showcase invlock gives, takes and drops the items and opens the store. The grade
# reads the ids it marks, the window's requests in cx.log and the player's gold. Exit 0 when every check holds, 1 when one
# does not, 2 when the run could not be made.
#
#   tools/live/inventory_lock_regression.sh [--out DIR]
# Given a sword, an armor, a helmet and a potion, sorted to the top of page I and locked there
# When the sword is dropped and picked up, a copy replaces it, all four are taken and given again in another order, the armor
#   is once more while the player looks at page II, and the sword is then taken and given six more times
# Then each of them goes back to its place in one move, three times for the sword, and never after that
# When a store opens, and the player drags the sword onto it, sells it by Shift+right-click and by its menu, Alt+clicks its empty
#   place and sells it by Shift+right-click again, and then does the same with the potion, which is in its place
# Then each is sold only after the Alt+click
set -u
# shellcheck disable=SC2016 # each check is a condition check() evals
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# shellcheck source=tools/live/inventory_key_run.sh
. "$ROOT/tools/live/inventory_key_run.sh"
out="$ROOT/.scratch/inventory-lock"
while [ $# -gt 0 ]; do
    case "$1" in
        --out) out="${2:?--out needs a folder}"; shift 2 ;;
        *) echo "inventory-lock: unknown argument $1" >&2; exit 2 ;;
    esac
done
# Centres at the harness's 1280x720, scale 1: the Sort button, the first cell of page I, where the sword's place is, and the
# first of its last row, where the server puts what the player gains. A menu row is picked by the number shown on it.
sort="665,577" place="477,378" potion="642,395" gained="476,540" empty="740,480" tab1="808,378" tab2="808,411"
menu="move:$sort;sleep:300;click:$sort;sleep:600"
sell() { echo "move:$1;sleep:500;keydown:Shift_L;sleep:200;rclick:$1;sleep:200;keyup:Shift_L"; }
unlock() { echo "move:$1;sleep:300;keydown:Alt_L;sleep:200;click:$1;sleep:200;keyup:Alt_L;sleep:600"; }
drag="move:$gained;sleep:400;down:$gained;sleep:200;move:486,530;sleep:200;move:470,470;sleep:200;move:420,430;sleep:200"
drag="$drag;move:300,400;sleep:200;move:180,385;sleep:600;up:180,385"
keys="sleep:15000;key:i;sleep:2500;$menu;key:1;sleep:7000;$menu;key:5;sleep:800;move:$empty;sleep:500;shot:$out/locked.png"
keys="$keys;sleep:14500;move:$place;sleep:1200;shot:$out/dropped.png;move:$empty;sleep:20000;shot:$out/ghosts.png;sleep:7000;shot:$out/back.png"
keys="$keys;click:$tab2;sleep:9000;shot:$out/page2.png;click:$tab1;sleep:1000;shot:$out/page1.png"
keys="$keys;sleep:20000;shot:$out/store.png;$drag;sleep:2500;shot:$out/refused.png;$(sell "$gained");sleep:3000"
keys="$keys;move:$gained;sleep:300;rclick:$gained;sleep:900;shot:$out/radial.png;key:1;sleep:1500"
keys="$keys;$(unlock "$place");shot:$out/unlocked.png;$(sell "$gained");sleep:3000;shot:$out/sold.png"
keys="$keys;$(sell "$potion");sleep:1500;shot:$out/potion.png;$(unlock "$potion");$(sell "$potion");sleep:3000;shot:$out/both.png;sleep:2000"
inventory_run "$ROOT/tools/live/run-live.sh" "$out" "$keys" --showcase invlock --cfg 'chat.enabled=0' --cfg 'inventory.mode=tabbed' || exit $?
markers="$out/showcase-markers.txt"
grep -q '^CXSHOW: store open ' "$markers" 2>/dev/null || { echo "the script never ran to its end (see $markers)"; exit 2; }
fail=0
check() { if eval "$2"; then echo "ok    $1"; else echo "FAIL  $1"; fail=1; fi; }
# The markers are sorted, and ids count up: the ids of the items given under a tag, and the cells one of them was sent to, both
# in order; the player's gold while they have the sword and the potion (1) or not (0), and the two others.
ids() { sed -nE "s/^CXSHOW: give $1 ([0-9a-f]+).*/\1/p" "$markers"; }
cells() { grep -aoE "\[inv\] act Move oid=0x8?0*$1 [^,]*" "$INV_LOG" | sed -E 's/.* x=(-?[0-9]+) y=(-?[0-9]+) .*/\1,\2/'; }
nth() { ids "$1" | sed -n "$2p"; }
held() { sed -nE "s/^CXSHOW: has sword=$1 armor=1 helm=1 potion=$2 gold=([0-9]+).*/\1/p" "$markers"; }
swords="$(ids CXSHOW_sword | wc -l)"
home="$(cells "$(nth CXSHOW_sword 1)" | tail -1)"
check "the sword picked up again went back to its place ($home of $(cells "$(nth CXSHOW_sword 1)" | tr '\n' ' '))" '[ -n "$home" ] && [ "$(cells "$(nth CXSHOW_sword 1)" | tail -2 | sort -u | wc -l)" = 1 ] && [ "$(cells "$(nth CXSHOW_sword 1)" | wc -l)" -ge 2 ]'
check "a copy of it took the place in one move ($(cells "$(nth CXSHOW_sword 2)"))" '[ "$(cells "$(nth CXSHOW_sword 2)")" = "$home" ]'
for tag in sword armor helm potion; do
    n=2; [ "$tag" = sword ] && n=3
    first="$(cells "$(nth "CXSHOW_$tag" 1)" | tail -1)" again="$(cells "$(nth "CXSHOW_$tag" "$n")")"
    check "the $tag given back with the others went to its place in one move ($first, $again)" '[ -n "$first" ] && [ "$again" = "$first" ]'
done
check "the armor given back while page II was in view did too ($(cells "$(nth CXSHOW_armor 3)"))" '[ -n "$(cells "$(nth CXSHOW_armor 3)")" ] && [ "$(cells "$(nth CXSHOW_armor 3)")" = "$(cells "$(nth CXSHOW_armor 1)" | tail -1)" ]'
late=0
for ((i = 4; i <= swords; i++)); do late=$((late + $(cells "$(nth CXSHOW_sword "$i")" | wc -l))); done
check "the sword that kept coming and going was left alone ($late moves for $((swords - 3)) swords)" '[ "$swords" = 9 ] && [ "$late" = 0 ]'
check "the player was told so once" '[ "$(grep -ac "\[inv\] act Refused" "$INV_LOG")" = 1 ]'
check "the server refused no move" '! grep -aqE "\[inv\] move of 0x[0-9a-f]+ answered 2" "$INV_LOG"'
check "the locked sword was not sold, three times, nor the locked potion" '[ "$(grep -ac "\[inv\] not sold" "$INV_LOG")" = 4 ]'
check "each was once it was unlocked, and nothing else (gold $(held 1 1), $(held 0 1), $(held 0 0))" '[ -n "$(held 1 1)" ] && [ "$(held 0 1)" -gt "$(held 1 1)" ] && [ "$(held 0 0)" -gt "$(held 0 1)" ] && [ "$(grep -c "^CXSHOW: has " "$markers")" = 3 ]'
exit "$fail"
