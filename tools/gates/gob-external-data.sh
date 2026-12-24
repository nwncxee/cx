#!/usr/bin/env bash
# reaches: rust/* tools/gates/*
# A gob's external data is an untyped pointer: a GUI control, a creature, an item, or on some level-up page gobs an
# address on the engine's stack. native_panels.rs called each one as a CGuiObject and crashed the client on level-up.
# So Rust reads the field only in engine_gen.rs, which declares the accessors, and pose.rs, which takes it for a creature.
cd "$(dirname "$0")/../.." || exit 2
hits=$(git -c color.grep=never grep --untracked -nIE '\bexternal_data(_ptr)?\(|\bGobExternalData\b' -- 'rust/*.rs' \
  ':!rust/cx_host/src/engine/engine_gen.rs' ':!rust/cx_host/src/services/anim/pose.rs'); rc=$?
[ "$rc" -gt 1 ] && { echo "!! gob-external-data: grep failed ($rc), so nothing was checked" >&2; exit 2; }
[ "$rc" -eq 1 ] && exit 0
echo "$hits" >&2
echo "!! gob-external-data: Gob::externalData read above. It need not be a CGuiObject, or a live object at all;" >&2
echo "   a new reader is listed in this gate with what makes its pointer safe" >&2
exit 1
