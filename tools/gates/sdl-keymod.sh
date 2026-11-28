#!/usr/bin/env bash
# reaches: managed/*.cs tools/gates/*
# The SDL_Keymod masks are declared once, in SdlKeymod (managed/Framework/Engine/SdlEvent.cs). A file that declares
# its own Kmod constant fails: the copies drift apart, and #398's review found ten of them. An argument names
# another tree to check.
cd "$(dirname "$0")/../.." || exit 2
tree="${1:-managed}"
hits=$(grep -rnE --include='*.cs' 'const +(int|ushort|uint) +[^;]*\bKmod[A-Za-z]* *=' "$tree")
[ -z "$hits" ] && exit 0
printf '%s\n' "$hits"
echo "sdl-keymod: use SdlKeymod.Shift / .Ctrl / .LAlt (CX.Engine), never a local Kmod constant" >&2
exit 1
