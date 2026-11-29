#!/usr/bin/env bash
# tools/deps_regression.sh keeps its cases and waits on nothing (CX-633, E9). Oracle: the regression's own verdict.
# No clock bound: a shared runner's speed is not the regression's behaviour.
set -uo pipefail
cd "$(dirname "$0")/.." || exit 2
# E9
# Given tools/deps_regression.sh
# When it runs
# Then it passes with the same cases
bash tools/deps_regression.sh || { echo "!! deps E9: the regression failed" >&2; exit 1; }
echo "deps approved examples: E9 passes"
