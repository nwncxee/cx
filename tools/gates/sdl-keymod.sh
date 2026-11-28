#!/usr/bin/env bash
# reaches: managed/*.cs tools/gates/*
# The SDL_Keymod masks are declared once, in SdlKeymod (managed/Framework/Engine/SdlEvent.cs). A file that declares
# its own Kmod constant fails: the copies drift apart, and #398's review found ten of them.
cd "$(dirname "$0")/../.." || exit 2
hits=$(grep -rnE --include='*.cs' '(const|static +readonly) +(int|short|ushort|uint) +[^;]*\bKmod[A-Za-z]* *=' managed); rc=$?
[ "$rc" -gt 1 ] && { echo "sdl-keymod: grep failed ($rc), so nothing was checked" >&2; exit 2; }
[ "$rc" -eq 1 ] && exit 0
printf '%s\n' "$hits"
echo "sdl-keymod: use SdlKeymod.Shift / .Ctrl / .LAlt (CX.Engine), never a local Kmod constant" >&2
exit 1
