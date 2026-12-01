#!/usr/bin/env bash
# Runs the analyzer, build, and tool regression scripts under tools/.
# CI's examples job runs this alongside the build; run it by hand when changing tools/ or tools/analyzers/.
# Of tools/live/, only a grader's regression runs here: it grades recorded lines, and the others start a client.
cd "$(dirname "$0")/.."
shopt -s nullglob
rc=0
tests=(tools/*_approved_examples* tools/gates/*_approved_examples* tools/analyzers/*_approved_examples*
  tools/release/*_approved_examples* tools/*_regression* tools/analyzers/*_regression*
  tools/release/*_regression* tools/live/*_grade_regression*)
# An empty list would report every example as passing, so it is a failure rather than a quiet success.
[ ${#tests[@]} -gt 0 ] || { echo "!! no approved-examples scripts found" >&2; exit 1; }
for t in "${tests[@]}"; do
  bash "$t" || { echo "!! approved examples failed: $t" >&2; rc=1; }
done
python3 tools/discord_reports_test.py || { echo "!! approved examples failed: tools/discord_reports_test.py" >&2; rc=1; }
exit $rc
