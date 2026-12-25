#!/usr/bin/env bash
# The positive controls for tools/vk/validate.sh: each mutant below is one line changed in the transfer-queue path or
# the bindless one, and a run counts as proof only when the mutated tree leaves a validation message the unmutated
# tree does not. "Fail on any message" is worth nothing on its own -- a layer that never loaded fails nothing -- so
# this is the check that the passes can still see a real fault.
#
# It edits the working tree, rebuilds, runs one validation pass and puts the file back, for each mutant in turn. Slow
# (a build plus a pass each), by hand, never in CI. Run it OUTSIDE the Nix dev shell, from a clean tree. A run cut short --
# Ctrl-C, a closed terminal, the box out of memory -- puts the mutated file back on its way out, so an interrupted
# sweep does not leave a mutant in the tree for the next build to stage.
#
#   tools/vk/mutants.sh [--out DIR] [--only NAME] [--list]
#   --only  run one mutant by name: acquire, wait, order, release or bindless
#   --list  print the mutants and exit
#
# Caught means a message id the unmutated tree does not leave, so the sweep compares id SETS: a mutant whose only
# effect is more of an id a dirty baseline already holds reads NOT CAUGHT. Run it on a baseline that validates clean.
#
# CX_GPU_LOCK and CX_BUILD_WRAP guard the card and the memory on a shared box; see the two below.
#
# Each mutant names the pass it belongs to: the four transfer ones are synchronization validation's (pass a), the
# bindless one GPU-assisted validation's (pass b), whose instrumented shaders are what see a descriptor read.
#
# Each mutant keeps the build warning-free, so a line that would leave a function unused is turned off by its
# condition instead of removed. What each one breaks, in rust/cx_vk and rust/cx_core:
#   acquire   update.rs flush_acquires returns at once: an image the transfer queue released is never acquired
#   wait      sync.rs: the graphics submit waits on value 0 of the transfer timeline, which has always passed
#   order     transfer.rs record_fills: a repeat fill of one buffer is no longer ordered after the first
#   release   transfer.rs record_fills returns before its release barriers, as if there were one queue family
#   bindless  translator.rs: the emitted index guard returns the index unclamped
#
# Measured on these sites on an RTX 3070 (driver 595.112.07) under layer 1.4.341:
#   acquire   NOT     by the pass, and run-demo fails: GpuGolden.MoveBackFound reads the image still tracked in its
#                     transfer layout. The tracker only settles an image where it acquires it, so every later use
#                     transitions from the layout the image is really in and no layout fault is left for the layer;
#                     what stays wrong is the queue family that owns it, which the layer does not check. The golden
#                     is what holds this one.
#   wait      CAUGHT  SYNC-HAZARD-READ-RACING-WRITE, SYNC-HAZARD-WRITE-RACING-WRITE, VUID-vkCmdDraw-None-09600
#   release   CAUGHT  VUID-vkQueueSubmit2-commandBuffer-03879
#   order     NOT     the pass stays silent, so nothing holds the order of repeat fills of one buffer on this hardware
#   bindless  NOT     by the pass: GPU-AV's own control is still owed -- it wants a mutant that leaves the emitted
#                     text alone and reads past the table
# So the sweep exits non-zero on three. Read it as the record of which faults each pass sees, not as a check to make
# green by weakening a mutant.
set -uo pipefail
cd "$(dirname "$0")/../.." || exit 2

# name ~ pass ~ file ~ anchor ~ the line to change ~ what it becomes (empty: the line is removed)
# The anchor is empty when the line is in the file once. Where two functions hold the same line it is the signature
# of the one meant (mutate.py --after), so the mutant cannot land in the other.
MUTANTS=(
  "acquire~a~rust/cx_vk/src/execute/update.rs~~    if b.exec.update.acquire.is_empty() {~    if b.exec.update.acquire.is_empty() || !b.exec.update.acquire.is_empty() {"
  "wait~a~rust/cx_vk/src/device/sync.rs~~                .value(plan.join_transfer as u64)~                .value(0)"
  "order~a~rust/cx_vk/src/resources/transfer.rs~~            if s.sent[run..i].iter().any(|q| q.buffer == p.buffer) {~            if s.sent[run..i].iter().any(|q| q.buffer == p.buffer) && false {"
  "release~a~rust/cx_vk/src/resources/transfer.rs~fn record_fills(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer, s: &ShipScratch) {~    if tfam == gfam {~    if tfam == gfam || tfam != gfam {"
  "bindless~b~rust/cx_core/src/graphics/vk/glsl/translator.rs~~        sb.push_str(\"uint cxTex2DAt(uint i) { return i < cxBindlessCap ? i : 0u; }\\n\");~        sb.push_str(\"uint cxTex2DAt(uint i) { return i; }\\n\");"
)

out=""; only=""
while [ $# -gt 0 ]; do
  case "$1" in
    --out) out=$2; shift 2 ;;
    --only) only=$2; shift 2 ;;
    --list) for m in "${MUTANTS[@]}"; do IFS='~' read -r n p f _ _ _ <<<"$m"; printf '%-9s pass %s  %s\n' "$n" "$p" "$f"; done; exit 0 ;;
    -h|--help) awk 'NR > 1 { if (!/^#/) exit; print }' "$0"; exit 0 ;;
    *) echo ">> unknown argument: $1" >&2; exit 2 ;;
  esac
done
# A name that is no mutant would skip every one of them and leave rc 0, which reads as a clean sweep of nothing.
if [ -n "$only" ]; then
  named=0
  for m in "${MUTANTS[@]}"; do IFS='~' read -r n _ _ _ _ _ <<<"$m"; [ "$only" = "$n" ] && named=1; done
  [ "$named" = 1 ] || { echo ">> refusing: --only $only names no mutant; tools/vk/mutants.sh --list has them" >&2; exit 2; }
fi
[ -n "${IN_NIX_SHELL:-}" ] && { echo ">> refusing: run this outside the Nix dev shell, where the goldens SKIP" >&2; exit 2; }
git diff --quiet || { echo ">> refusing: the working tree is dirty -- a mutant has to be the only change in it" >&2; exit 2; }
[ -n "$out" ] || out=$(mktemp -d "${TMPDIR:-/tmp}/cx-vk-mutants.XXXXXX")
mkdir -p "$out"
echo ">> work dir: $out"

# A mutant is live in the tree for a whole build plus a validation pass -- minutes -- and a run cut short in that
# window would leave it there for the next build to stage. These two name the file that is mutated right now, and
# nothing else writes them.
mutated_name=""; mutated_file=""
unmutate() {
  [ -n "$mutated_name" ] || return 0
  cp "$out/$mutated_name.orig" "$mutated_file" && echo ">> put $mutated_file back" >&2
  mutated_name=""
}
trap unmutate EXIT
trap 'unmutate; exit 130' INT
trap 'unmutate; exit 143' TERM

# A pass's distinct message ids, so a mutant counted as caught is caught by a NEW id and not by one the unmutated
# tree already leaves.
# report.py reads the log, not a grep here: a layer log carries object names out of the engine and is not text, and
# `grep -oP` over one prints nothing at all, which reads exactly like a clean log.
ids() { python3 -I tools/vk/report.py --ids "$1" 2>/dev/null | sort -u; }
# On a box where other work shares the card and the memory, each step runs behind its own guard: CX_GPU_LOCK is a lock
# file one GPU job at a time is taken under, CX_BUILD_WRAP a command each build is run through (the box's build-slot
# limiter, since a NativeAOT build takes GBs). The two are separate because a build wants the CPU while the card is
# idle, and holding the card through six builds would starve everything else of it.
gpu=(); [ -n "${CX_GPU_LOCK:-}" ] && gpu=(flock "$CX_GPU_LOCK" env CX_LIVE_LOCK_HELD=1)
wrap=(); read -r -a wrap <<<"${CX_BUILD_WRAP:-}"
build() { "${wrap[@]}" nix develop -f shell.nix -c ./build.sh > "$1" 2>&1; }
validate() { "${gpu[@]}" tools/vk/validate.sh "$@"; }

echo ">> baseline: building and running both passes on the unmutated tree"
build "$out/base-build.log" || { echo ">> the baseline build failed, see $out/base-build.log" >&2; exit 2; }
validate --out "$out/base" > "$out/base-validate.log" 2>&1
base_rc=$?
# The baseline is what every mutant is judged against, so it has to be a run the layer was actually in: against an
# empty id set -- a missing log, a layer that never loaded -- comm reports every id of every mutant as new, and the
# whole sweep reads CAUGHT having proved nothing. This notice is the layer saying it is in the instance.
LAYER_LOADED=WARNING-CreateInstance-status-message
for p in a b; do
  ids "$out/base/pass-$p/validation.log" > "$out/base-ids-$p"
  grep -qxF "$LAYER_LOADED" "$out/base-ids-$p" || {
    echo ">> refusing: the baseline pass $p left no $LAYER_LOADED, so the layer was not in that run and a mutant" >&2
    echo ">>   compared against it would read CAUGHT on every id it leaves -- see $out/base-validate.log" >&2
    exit 2; }
done
echo ">>   pass a left $(wc -l < "$out/base-ids-a") distinct id(s), pass b $(wc -l < "$out/base-ids-b") (validate exit $base_rc)"
[ "$base_rc" = 0 ] || echo ">>   note: the unmutated tree is not clean; a mutant still counts only on an id these do not hold"

rc=0
for m in "${MUTANTS[@]}"; do
  IFS='~' read -r name pass file anchor old new <<<"$m"
  [ -z "$only" ] || [ "$only" = "$name" ] || continue
  echo
  echo ">> mutant $name (pass $pass): $file"
  cp "$file" "$out/$name.orig" 2>/dev/null || { echo ">>   FAIL: no $file -- the control is stale" >&2; rc=1; continue; }
  mutated_name=$name; mutated_file=$file
  if ! python3 -I tools/vk/mutate.py ${anchor:+--after "$anchor"} "$file" "$old" ${new:+"$new"}; then
    echo ">>   FAIL: the mutant did not apply, so this control checks nothing" >&2
    unmutate; rc=1; continue
  fi
  ok=1
  if build "$out/$name-build.log"; then
    validate --out "$out/$name" --pass "$pass" > "$out/$name-validate.log" 2>&1
    ids "$out/$name/pass-$pass/validation.log" > "$out/$name-ids"
    found=$(comm -13 "$out/base-ids-$pass" "$out/$name-ids")
    if [ -n "$found" ]; then
      echo ">>   CAUGHT by: $(tr '\n' ' ' <<<"$found")"
    else
      echo ">>   NOT CAUGHT: pass $pass left no id the unmutated tree does not -- see $out/$name-validate.log" >&2
      ok=0
    fi
  else
    echo ">>   FAIL: the mutated tree did not build, so the mutant proves nothing -- see $out/$name-build.log" >&2
    ok=0
  fi
  unmutate
  [ "$ok" = 1 ] || rc=1
done

echo
echo ">> putting the tree back and rebuilding it"
git diff --quiet || { echo "!! the tree is still mutated -- restore it by hand" >&2; exit 1; }
build "$out/restore-build.log" || { echo "!! the restored tree did not build, see $out/restore-build.log" >&2; exit 1; }
[ $rc -eq 0 ] && echo ">> every mutant was caught." || echo ">> a mutant went uncaught -- see the logs under $out" >&2
exit $rc
