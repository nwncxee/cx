#!/usr/bin/env bash
# Cross-builds every plugin under plugins-src/ for Windows and stages each as <out>/<id>/: plugin.json, its
# NativeAOT library and the helpers its manifest lists (ADR 0900). Run by build-win.sh, which has already set up
# build/winsdk (the mirrored SDK and include overlay) and the clang-cl/lld-link toolchain this reuses.
# A plugin whose helpers cannot be built here (no vendor SDK in build/deps) is left out and says so: a manifest
# naming a missing helper would only be refused at load.
set -euo pipefail
cd "$(dirname "$0")/../.."
OUT="${1:?usage: tools/plugins/build-win.sh <out-dir>}"
W=build/winsdk
[ -f "$W/vfs.yaml" ] || { echo "!! no $W: run build-win.sh first" >&2; exit 2; }
WABS=$(cd "$W" && pwd)
WINC="/I$WABS/inc/um /I$WABS/inc/shared /I$WABS/inc/ucrt /I$WABS/inc/msvc -Xclang -ivfsoverlay -Xclang $WABS/vfs.yaml -w"
AI=build/deps/AI
DLSS=build/deps/DLSS
VKH=build/deps/Vulkan-Headers-vulkan-sdk-1.4.363.0/include
mkdir -p "$OUT" build/plugins-win

# Helpers: native halves the C# plugins load from beside themselves.
helpers_aitex() {
  [ -d "$AI/include" ] && [ -f "$AI/cx_upscale.onnx" ] || { echo "no ONNX Runtime in $AI"; return 1; }
  bash plugins-src/aitex/native/build-cxai.sh >/dev/null || { echo "cxai.dll did not build"; return 1; }
  cp build/cxai.dll "$AI"/bin/*.dll "$AI"/*.onnx "$1/" || return 1
  mkdir -p "$1/licenses" && cp "$AI"/licenses/* "$1/licenses/" || return 1
}
helpers_dlss() {
  [ -f "$DLSS/lib/nvsdk_ngx_s.lib" ] || { echo "no NVIDIA NGX SDK in $DLSS"; return 1; }
  # shellcheck disable=SC2086
  clang-cl -LD -std:c++17 -O2 -MT -GS- -EHsc -DNDEBUG $WINC -I"$VKH" -I"$DLSS/include" plugins-src/dlss/native/cxdlss.cpp \
    -Fe:build/cxdlss.dll -fuse-ld=lld-link -link -libpath:"$WABS/lib" "$DLSS/lib/nvsdk_ngx_s.lib" \
    libcpmt.lib advapi32.lib user32.lib kernel32.lib >/dev/null || { echo "cxdlss.dll did not build"; return 1; }
  cp build/cxdlss.dll "$DLSS/bin/nvngx_dlss.dll" "$1/" || return 1
  cp "$DLSS/LICENSE.txt" "$1/LICENSE-NVIDIA-DLSS.txt" || return 1
}

for dir in plugins-src/*/; do
  id=$(basename "$dir")
  ls "$dir"*.csproj >/dev/null 2>&1 || continue
  lib=$(python3 -c "import json,sys; print(json.load(open(sys.argv[1]))['library'])" "$dir/plugin.json")
  stage="build/plugins-win/$id"
  rm -rf "$stage" && mkdir -p "$stage"
  echo ">> plugin $id ($lib)"
  # the same global linker properties build-win.sh passes for cx_managed.dll
  if ! dotnet publish "$dir" -c Release -r win-x64 -o "build/plugins-win/$id.pub" \
       -p:CppLinker=lld-link -p:CppLibCreator=llvm-lib -p:WinLib="$WABS/lib" > "build/plugins-win/$id.log" 2>&1; then
    echo "!! $id: publish FAILED (build/plugins-win/$id.log)"; grep -E " error " "build/plugins-win/$id.log" | head -5; exit 1
  fi
  built=$(find "build/plugins-win/$id.pub" -maxdepth 1 -iname "$lib" | head -1)
  [ -n "$built" ] || { echo "!! $id: publish wrote no $lib"; exit 1; }
  cp "$built" "$stage/$lib"
  cp "$dir/plugin.json" "$stage/"
  if declare -F "helpers_$id" >/dev/null; then
    if ! why=$("helpers_$id" "$stage"); then echo "   $id left out: $why"; rm -rf "$stage"; continue; fi
  fi
  missing=$(python3 -c "import json,os,sys; m=json.load(open(sys.argv[1])); print(' '.join(h for h in m.get('helpers',[]) if not os.path.isfile(os.path.join(sys.argv[2],h))))" "$stage/plugin.json" "$stage")
  if [ -n "$missing" ]; then echo "   $id left out: no $missing"; rm -rf "$stage"; continue; fi
  rm -rf "${OUT:?}/$id" && cp -r "$stage" "$OUT/$id"
done
echo ">> plugins staged in $OUT:"; ls -1 "$OUT"
