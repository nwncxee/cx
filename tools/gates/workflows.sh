#!/usr/bin/env bash
# reaches: .github/workflows/* .github/actions/* tools/gates/* default.nix shell.nix nix/*
# Every workflow under .github/workflows/ passes actionlint (valid YAML and expressions, known runner labels,
# run: scripts with no shellcheck warning) and zizmor's offline security audits (no cache feeding a release,
# no persisted checkout token, no template injection); zizmor audits the composite actions under .github/actions/
# too, which actionlint does not read.
cd "$(dirname "$0")/../.." || exit 1
if ! command -v actionlint >/dev/null || ! command -v shellcheck >/dev/null || ! command -v zizmor >/dev/null; then
  # Outside the dev shell, borrow default.nix's pinned gates shell once.
  [ -z "$GATES_IN_SHELL" ] && command -v nix >/dev/null &&
    GATES_IN_SHELL=1 exec nix develop -f . gates --command bash tools/gates/workflows.sh
  echo "!! workflows: actionlint, shellcheck and zizmor must be on PATH; run inside the dev shell (nix-shell or nix develop -f . gates)" >&2
  exit 1
fi
SHELLCHECK_OPTS=--severity=warning actionlint .github/workflows/*.yml ||
  { echo "!! workflows: actionlint refused a workflow (above)" >&2; exit 1; }
zizmor --offline --quiet .github/ ||
  { echo "!! workflows: zizmor refused a workflow (above)" >&2; exit 1; }
