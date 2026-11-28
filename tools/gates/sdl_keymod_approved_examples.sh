#!/usr/bin/env bash
# The sdl-keymod gate refuses a local copy of the SDL modifier masks and never passes a tree it could not read (#398).
# Oracle: hand-written C# lines and the gate's own exit codes, run on a throwaway tree that holds only the gate, so
# the real tree is never touched.
set -uo pipefail
cd "$(dirname "$0")/../.." || exit 2
rc=0
fail() { echo "!! sdl-keymod: $*" >&2; rc=1; }
tmp=$(mktemp -d)
trap 'chmod -R u+rwx "$tmp"; rm -rf "$tmp"' EXIT
tree() { rm -rf "$tmp/t"; mkdir -p "$tmp/t/tools/gates" "$tmp/t/managed"; cp tools/gates/sdl-keymod.sh "$tmp/t/tools/gates/"; }
gate() { out=$(bash "$tmp/t/tools/gates/sdl-keymod.sh" 2>&1); code=$?; }

# E1
# Given a .cs file under managed/ declares its own const int KmodShift = 0x0003
# When the gate runs
# Then it fails and names the file and line
tree
printf 'class A\n{\n    private const int KmodShift = 0x0003;\n}\n' > "$tmp/t/managed/A.cs"
gate
[ "$code" = 1 ] || fail "E1: a const int Kmod copy exited $code, not 1"
grep -q 'managed/A.cs:3:' <<< "$out" || fail "E1: the refusal does not name managed/A.cs:3: $out"

# E2
# Given a file declares static readonly ushort KmodCtrl = 0x00C0
# When the gate runs
# Then it fails
tree
printf 'class B { static readonly ushort KmodCtrl = 0x00C0; }\n' > "$tmp/t/managed/B.cs"
gate
[ "$code" = 1 ] || fail "E2: a static readonly Kmod copy exited $code, not 1"

# E3
# Given the tree holds only SdlKeymod's own masks
# When the gate runs
# Then it passes
tree
mkdir -p "$tmp/t/managed/Framework/Engine"
cp managed/Framework/Engine/SdlEvent.cs "$tmp/t/managed/Framework/Engine/"
gate
[ "$code" = 0 ] || fail "E3: SdlKeymod alone exited $code, not 0: $out"

# E4
# Given grep cannot read managed/
# When the gate runs
# Then it exits 2, and does not pass
tree
rmdir "$tmp/t/managed"
gate
[ "$code" = 2 ] || fail "E4: a missing managed/ exited $code, not 2"

[ $rc = 0 ] && echo "sdl-keymod approved examples: E1 to E4 pass"
exit $rc
