#!/usr/bin/env bash
# Regression: a helmet hidden when equipped leaves the CX inventory's head slot when it is taken off, in the Linux
# client. The server never tells the client's creature that such a helmet came off, since it never showed it. The
# showcase invhelm wears one; the key opens the window at 15 s and the PC takes the helmet off at 30 s. The grade reads the
# head slot the window drew (cx.log) and the server's marks; worn.png and off.png keep the doll for a look. Exit 0 when
# every one holds, 1 when one does not, 2 when the run could not be made.
#
#   tools/live/inventory_helm_regression.sh [--out DIR] [--stage DIR]
# Given the CX inventory is open with a hidden helmet worn
# When the helmet is taken off
# Then the head slot is empty and the helmet shows in the backpack
set -u
# shellcheck disable=SC2016 # each check is a condition check() evals
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# shellcheck source=tools/live/inventory_key_run.sh
. "$ROOT/tools/live/inventory_key_run.sh"
out="$ROOT/.scratch/inventory-helm" stage=()
while [ $# -gt 0 ]; do
    case "$1" in
        --out) out="${2:?--out needs a folder}"; shift 2 ;;
        --stage) stage=(--stage "${2:?--stage needs a folder}"); shift 2 ;;
        *) echo "inventory-helm: unknown argument $1" >&2; exit 2 ;;
    esac
done
keys="sleep:15000;key:i;sleep:6000;shot:$out/worn.png;sleep:20000;shot:$out/off.png;sleep:3000"
inventory_run "$ROOT/tools/live/run-live.sh" "$out" "$keys" --showcase invhelm --cfg 'chat.enabled=0' "${stage[@]}" || exit $?
markers="$out/showcase-markers.txt"
grep -q '^CXSHOW: before head CXSHOW_worn$' "$markers" 2>/dev/null || { echo "the helmet was never worn (see $markers)"; exit 2; }
grep -q '^CXSHOW: after head empty$' "$markers" || { echo "the server still has the helmet worn (see $markers)"; exit 2; }
fail=0
check() { if eval "$2"; then echo "ok    $1"; else echo "FAIL  $1"; fail=1; fi; }
heads="$(grep -aoE '\[inv\] worn/stat .* head=0x[0-9a-f]+' "$INV_LOG" | sed 's/.*head=0x//' | uniq)"
check "the head slot drew the worn helmet" '[ -n "$(printf "%s\n" "$heads" | grep -v "^7f000000$")" ]'
check "the head slot is empty once it is off" '[ "$(printf "%s\n" "$heads" | tail -1)" = 7f000000 ]'
echo "head slot drawn, in order:"; printf '  0x%s\n' $heads
exit "$fail"
