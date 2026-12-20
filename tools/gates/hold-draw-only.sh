#!/usr/bin/env bash
# reaches: managed/*.cs rust/*.rs managed/Framework/Builds/* tools/gates/*
# The loading hold (managed/Alloy/Pass/LightmapBake.Hold.cs) is a picture drawn over the frame. It may not keep
# anything from the engine or the server: twice it did (the AreaLoaded send, #452; then CGuiAreaLoadscreen::Update,
# which held back the engine's input, its drive packets and the load-screen-finished GUI event) and each time play
# broke on servers. Three checks keep it a picture:
#   1. nothing in the tree names CGuiAreaLoadscreen::Update as a hook target;
#   2. the hold installs no engine hook of its own;
#   3. its AreaLoaded observer forwards the send as its first statement.
cd "$(dirname "$0")/../.." || exit 2
hold=managed/Alloy/Pass/LightmapBake.Hold.cs
[ -f "$hold" ] || { echo "hold-draw-only: $hold is gone; point this gate at the hold's new home" >&2; exit 2; }
status=0

hits=$(grep -rnE --include='*.cs' --include='*.rs' --include='*.tsv' 'CGuiAreaLoadscreen6Update|LoadscreenUpdate' managed rust); rc=$?
[ "$rc" -gt 1 ] && { echo "hold-draw-only: grep failed ($rc), so nothing was checked" >&2; exit 2; }
if [ "$rc" -eq 0 ]; then
  printf '%s\n' "$hits"
  echo "hold-draw-only: CGuiAreaLoadscreen::Update is the engine's alone -- hooking it delays input and a server-visible GUI event" >&2
  status=1
fi

hits=$(grep -nE 'HookService|\.(Install|Chain)[A-Z][A-Za-z]*\(' "$hold"); rc=$?
[ "$rc" -gt 1 ] && { echo "hold-draw-only: grep failed ($rc), so nothing was checked" >&2; exit 2; }
if [ "$rc" -eq 0 ]; then
  printf '%s\n' "$hits"
  echo "hold-draw-only: the loading hold draws and reads; it installs no engine hook" >&2
  status=1
fi

first=$(awk '/private static void OnSendAreaLoaded\(IntPtr msg\)/ { f = 1; next } f && /^[[:space:]]*\{[[:space:]]*$/ { next } f { gsub(/^[[:space:]]+|[[:space:]]+$/, ""); print; exit }' "$hold")
if [ "$first" != "Forward(msg);" ]; then
  echo "hold-draw-only: OnSendAreaLoaded must begin with Forward(msg); (found: ${first:-no such method})" >&2
  status=1
fi
exit "$status"
