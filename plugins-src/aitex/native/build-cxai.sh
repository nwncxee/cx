#!/usr/bin/env bash
# Builds build/cxai.dll, the aitex plugin's ONNX Runtime loader, a helper its plugin.json lists beside cx_aitex.dll.
# Needs what build-win.sh sets up: build/winsdk (the mirrored Windows SDK, its libs and include overlay) and clang-cl,
# plus ONNX Runtime with DirectML placed in build/deps/AI (include/, bin/*.dll, the .onnx models, licenses/).
set -euo pipefail
cd "$(dirname "$0")/../../.."
W=build/winsdk
AI=build/deps/AI
[ -f "$W/vfs.yaml" ] || { echo ">> no $W: run build-win.sh once first" >&2; exit 2; }
[ -d "$AI/include" ] || { echo ">> no $AI/include: place ONNX Runtime (DirectML) there" >&2; exit 2; }
WABS=$(cd "$W" && pwd)
WINC="/I$WABS/inc/um /I$WABS/inc/shared /I$WABS/inc/ucrt /I$WABS/inc/msvc -Xclang -ivfsoverlay -Xclang $WABS/vfs.yaml -w"
# shellcheck disable=SC2086
clang-cl -LD -std:c++17 -O2 -MT -GS- -EHs-c- -GR- -DNDEBUG $WINC -I"$AI/include" plugins-src/aitex/native/cxai.cpp \
  -Fe:build/cxai.dll -fuse-ld=lld-link -link -libpath:"$WABS/lib" kernel32.lib
echo ">> build/cxai.dll; ship it with $AI/bin/onnxruntime.dll, $AI/bin/DirectML.dll and $AI/*.onnx in plugins/aitex/,"
echo ">> each listed in plugin.json's helpers and vouched for by the signed index, and $AI/licenses/* beside them"
