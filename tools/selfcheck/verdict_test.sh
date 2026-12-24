#!/usr/bin/env bash
# Self-test for tools/selfcheck/verdict.sh: every spelling of a failure fails, a skip never does whatever it quotes,
# and a log without a suite or with a service that threw is a failure.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
TMP=$(mktemp -d "${TMPDIR:-/tmp}/cx-verdict-test.XXXXXX")
trap 'rm -rf "$TMP"' EXIT
wrong=0
PASS='[cx] Knob.SelfCheck: passed'
SKIP='[cx] GpuGolden.SelfCheck SKIPPED: no Vulkan device (Vulkan loader could not be initialized: ERROR_INITIALIZATION_FAILED)'

# case_is <0|1> <text the verdict must print> <log line>...
case_is() {
  local want=$1 text=$2 rc=0 out; shift 2
  printf '%s\n' "$@" > "$TMP/cx.log"
  out=$(sh "$ROOT/tools/selfcheck/verdict.sh" "$TMP/cx.log") || rc=$?
  if [ "$rc" -ne "$want" ] || ! grep -qF -- "$text" <<< "$out"; then
    echo "FAIL: wanted exit $want and \"$text\", got exit $rc and: $out" >&2; wrong=1
  fi
}
case_is 0 '1 SelfCheck lines, none failed, 0 SKIPPED' "$PASS"
case_is 0 '2 SelfCheck lines, none failed, 1 SKIPPED' "$PASS" "$SKIP"
case_is 0 'ERROR_INITIALIZATION_FAILED' "$PASS" "$SKIP"
case_is 0 'none failed, 1 SKIPPED' '[cx] Fade.LogSelfCheck: SKIPPED: cx.log says ARM FAILED'
case_is 1 'Mip.SelfCheck FAIL: base' "$SKIP" '[cx] Mip.SelfCheck FAIL: base'
case_is 1 'was SKIPPED: no room' '[cx] Mip.SelfCheck FAIL: the upload was SKIPPED: no room'
case_is 1 'Mip.SelfCheck: FAILED' '[cx] Mip.SelfCheck: FAILED'
case_is 1 'had FAILURES' '[cx] Mip.SelfCheck had FAILURES'
case_is 1 'init threw' "$PASS" '[cx] Nui init threw: boom'
case_is 1 'services never ran' '[cx] hello'
[ "$wrong" -eq 0 ] || exit 1
echo ">> verdict_test.sh: all 10 cases passed"
