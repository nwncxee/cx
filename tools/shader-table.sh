#!/usr/bin/env bash
# Re-records managed/Alloy/Golden/Fixtures/ShaderOracle.tsv from the rows a failing ShaderOracle.SelfCheck left, keeping
# the file's own head. For a change to a shader or to the pinned shaderc only: a row a shader-path change moves is the
# fault the table is for. Read the diff before committing it.
#
#   tools/shader-table.sh [actual.tsv]   (default: what the last tools/selfcheck/run.sh left)
set -euo pipefail
cd "$(dirname "$0")/.."
table=managed/Alloy/Golden/Fixtures/ShaderOracle.tsv
rows=${1:-"build/selfcheck/home/.local/share/Neverwinter Nights/cache/cx/shaders/oracle/actual.tsv"}
[ -s "$rows" ] || { echo "!! no $rows: a failing tools/selfcheck/run.sh writes it" >&2; exit 1; }
tmp=$(mktemp); trap 'rm -f "$tmp"' EXIT
{ grep '^#' "$table"; grep -v '^#' "$rows"; } > "$tmp"
cat "$tmp" > "$table"
git --no-pager diff --stat -- "$table"
