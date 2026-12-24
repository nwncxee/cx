#!/usr/bin/env bash
# reaches: rust/* managed/* tools/gates/*
# A gob's external data is an untyped pointer: a GUI control, a creature, an item, or on some level-up page gobs an
# address on the engine's stack. native_panels.rs called each one as a CGuiObject and crashed the client on level-up.
# So only the files below name the field. Each either declares it, keeps the pointer without following it, or follows
# it after checking the gob's external data type.
cd "$(dirname "$0")/../.." || exit 2
allowed=(
  # declare the field, its accessors or its vtable slots
  rust/cx_host/src/engine/engine_gen.rs
  rust/cx_host/src/engine/seam_vtables_gen.rs
  managed/Framework/Engine/Views.g.cs
  managed/Framework/EngineLayout.cs
  managed/Alloy/Seam/SeamVtables.g.cs
  # keep the pointer for the engine, or check the field's offset
  managed/Alloy/Db/TextSlots.cs
  managed/Alloy/Seam/Facade.Parts.cs
  managed/Alloy/Seam/Facade.SelfCheck.cs
  managed/Alloy/Seam/ObjectSlots.cs
  managed/Alloy/Seam/StringSlots.cs
  # follow it: a creature
  rust/cx_host/src/services/anim/pose.rs
  # follow it: a placeable
  managed/Alloy/CreatureParity.cs
  managed/Alloy/Scene/PlaceableHold.cs
)
hits=$(git -c color.grep=never grep --untracked -nIE \
  -e '\bexternal_data(_ptr)?\(|\bGobExternalData\b' -e '\bExternalData\b|\bGetExternalData\(' \
  -- 'rust/*.rs' 'managed/*.cs' "${allowed[@]/#/:!}"); rc=$?
[ "$rc" -gt 1 ] && { echo "!! gob-external-data: grep failed ($rc), so nothing was checked" >&2; exit 2; }
[ "$rc" -eq 1 ] && exit 0
echo "$hits" >&2
echo "!! gob-external-data: Gob::externalData read above. It need not be a CGuiObject, or a live object at all;" >&2
echo "   a new reader is listed in this gate with what makes its pointer safe" >&2
exit 1
