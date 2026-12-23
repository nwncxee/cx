#!/usr/bin/env bash
# managed/Alloy/Golden/Fixtures/ShaderOracle.tsv records a hash of every shader file's text, and ShaderOracle.SelfCheck
# refuses a file whose row is stale -- at the end of a full build, in CI's longest job. This compares the same hashes in
# the tree, so an edit that did not re-record its rows (or a merge of an edit and a table that never met) fails CI's gates
# job in minutes. Outside CI it only warns: a shader is built and looked at many times before its rows are worth recording.
# reaches: managed/Alloy/Shaders/* managed/Alloy/Golden/Fixtures/ShaderOracle.tsv
cd "$(dirname "$0")/../.." || exit 2
table=managed/Alloy/Golden/Fixtures/ShaderOracle.tsv
[ -f "$table" ] || { echo "!! no $table" >&2; exit 1; }
recorded=$(awk -F'\t' '$1 == "source" { print $2 "\t" $3 }' "$table" | LC_ALL=C sort)
built=$(cd managed/Alloy/Shaders && sha256sum -- *.glsl | awk '{ print $2 "\t" substr($1, 1, 16) }' | LC_ALL=C sort)
[ -n "$recorded" ] && [ -n "$built" ] || { echo "!! shader-table: no source row or no shader read" >&2; exit 1; }
[ "$recorded" = "$built" ] && exit 0
echo "!! shader files whose recorded row in $table is stale, missing or left over:" >&2
LC_ALL=C comm -3 <(printf '%s\n' "$recorded") <(printf '%s\n' "$built") | awk '{ print "   " $1 }' | sort -u >&2
echo "   before a pull request: tools/selfcheck/run.sh, then tools/shader-table.sh, and commit the rows the edit moves" >&2
[ -z "${CI:-}" ]
