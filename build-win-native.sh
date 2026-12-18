#!/usr/bin/env bash
# Native Windows build of version.dll (#504): MSVC + the Windows SDK on the machine itself, under Git
# Bash inside a VS developer shell (cl, cmake, dotnet on PATH). This is what releases ship;
# build-win.sh is the Linux cross-build, a developer tool only.
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p build

if [ ! -f build/funchook.lib ] || [ ! -f build/distorm.lib ]; then
  # funchook's Windows page allocator only walks UP from the target; with the NativeAOT GC reservation
  # sitting right above nwmain.exe it leaves rel32 range and the jump truncates. Applied in place.
  if ! git -C third_party/funchook apply --reverse --check ../../native/funchook-win-rel32.patch 2>/dev/null; then
    git -C third_party/funchook apply ../../native/funchook-win-rel32.patch
  fi
  echo ">> building funchook.lib (MSVC)..."
  # Static: it is linked into cx_managed.dll (DirectPInvoke; see the csproj), not shipped beside it.
  cmake -S third_party/funchook -B build/funchook-win -A x64 \
    -DCMAKE_POLICY_DEFAULT_CMP0091=NEW -DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded \
    -DFUNCHOOK_BUILD_SHARED=OFF -DFUNCHOOK_BUILD_STATIC=ON -DFUNCHOOK_BUILD_TESTS=OFF >/dev/null
  cmake --build build/funchook-win --config Release >/dev/null
  cp build/funchook-win/Release/funchook.lib build/funchook-win/Release/distorm.lib build/
fi

echo ">> compiling the version.dll proxy half (native/bootstrap_win.c -> .obj)..."
# Dash flags: Git Bash rewrites /nologo-style args into C:/Program Files/Git/nologo paths.
cl -nologo -c -O2 -GS- native/bootstrap_win.c -Fobuild/bootstrap_win.obj
cl -nologo -c -O2 -MT -GS- native/cxthunk.c -Fobuild/cxthunk_win.obj   # the throwing-function wrappers (see build.sh)
# The release-notice verifier (see build.sh).
cl -nologo -c -O2 -MT -GS- -Ithird_party/monocypher third_party/monocypher/monocypher.c -Fobuild/monocypher_win.obj
cl -nologo -c -O2 -MT -GS- -Ithird_party/monocypher third_party/monocypher/monocypher-ed25519.c -Fobuild/monocypher-ed25519_win.obj
lib -nologo -out:build/cxsig.lib build/monocypher_win.obj build/monocypher-ed25519_win.obj
# Verified Rust worker core (rust/cx_ffi): static CRT (/MT) to match NativeAOT.
# One value for the key and the build, so a changed flag is a changed key.
rust_flags="-C target-feature=+crt-static"
rust_key=$(RUSTFLAGS="$rust_flags" bash tools/rust-key.sh)
if [ ! -f build/cx_rs.lib ] || [ "$(cat build/cx_rs.lib.key 2>/dev/null)" != "$rust_key" ]; then
  echo ">> building Rust core (cx_rs.lib, MSVC)..."
  # No Nix here, so no vendor: fetch the crates.io crates rust/Cargo.lock pins, then build offline from them.
  # shellcheck source=tools/cargo-src.sh
  . tools/cargo-src.sh
  cx_cargo_fetch
  RUSTFLAGS="$rust_flags" cargo build --manifest-path rust/Cargo.toml --target-dir build/rust-target "${CX_CARGO_SRC[@]}" --release --offline --quiet -p cx_ffi "${CX_CARGO_SHIP[@]}"
  cp build/rust-target/release/cx_rs.lib build/cx_rs.lib
  echo "$rust_key" > build/cx_rs.lib.key
fi
# #673: xatlas for version.dll (see build.sh for the flags' reasons); /MT to match NativeAOT's static CRT.
xatlas_key=$( { { cl 2>&1 || true; } | sed -n '1p'; sha256sum native/xatlas/xatlas.cpp native/xatlas/xatlas.h native/cxatlas.cpp; } | sha256sum | cut -d' ' -f1 )
if [ ! -f build/cxatlas.lib ] || [ "$(cat build/cxatlas.lib.key 2>/dev/null)" != "$xatlas_key" ]; then
  echo ">> building xatlas (cxatlas.lib, MSVC)..."
  cl -nologo -c -O2 -MT -GS- -EHs-c- -GR- -DNDEBUG -DXA_MULTITHREADED=0 native/xatlas/xatlas.cpp -Fobuild/xatlas_win.obj
  cl -nologo -c -O2 -MT -GS- -EHs-c- -GR- -DNDEBUG -DXA_MULTITHREADED=0 native/cxatlas.cpp -Fobuild/cxatlas_win.obj
  rm -f build/cxatlas.lib build/cxatlas.lib.key
  lib -nologo -out:build/cxatlas.lib build/xatlas_win.obj build/cxatlas_win.obj
  echo "$xatlas_key" > build/cxatlas.lib.key
fi

# Vendored meshoptimizer (see build.sh); /MT to match NativeAOT's static CRT.
meshopt_srcs=(native/meshoptimizer/vcacheoptimizer.cpp native/meshoptimizer/overdrawoptimizer.cpp native/meshoptimizer/vfetchoptimizer.cpp native/meshoptimizer/simplifier.cpp native/cxmeshopt.cpp)
meshopt_key=$( { { cl 2>&1 || true; } | sed -n '1p'; sha256sum native/meshoptimizer/meshoptimizer.h "${meshopt_srcs[@]}"; } | sha256sum | cut -d' ' -f1 )
if [ ! -f build/cxmeshopt.lib ] || [ "$(cat build/cxmeshopt.lib.key 2>/dev/null)" != "$meshopt_key" ]; then
  echo ">> building meshoptimizer (cxmeshopt.lib, MSVC)..."
  mkdir -p build/meshopt_win
  objs=()
  for src in "${meshopt_srcs[@]}"; do
    base=$(basename "$src" .cpp)
    cl -nologo -c -O2 -MT -GS- -EHs-c- -GR- -DNDEBUG -DMESHOPTIMIZER_ALLOC_EXPORT "$src" -Fo"build/meshopt_win/$base.obj"
    objs+=("build/meshopt_win/$base.obj")
  done
  rm -f build/cxmeshopt.lib build/cxmeshopt.lib.key
  lib -nologo -out:build/cxmeshopt.lib "${objs[@]}"
  echo "$meshopt_key" > build/cxmeshopt.lib.key
fi

# CX-57: the pinned audio runtime and the mixer (see build-win.sh).
python tools/deps.py openal-src build/deps
python tools/deps.py openal-win build/deps/win
python tools/deps.py steamaudio build/deps/sa
OAL=build/deps/openal-soft-1.25.2
if [ ! -f build/cxaudio.lib ] || [ native/cxaudio.cpp -nt build/cxaudio.lib ]; then
  echo ">> building the audio core (cxaudio.lib, MSVC)..."
  cl -nologo -c -std:c++17 -O2 -MT -GS- -EHs-c- -GR- -DNDEBUG -Ithird_party/steamaudio -I"$OAL/include" \
    native/cxaudio.cpp -Fobuild/cxaudio_win.obj
  lib -nologo -out:build/cxaudio.lib build/cxaudio_win.obj
fi

# CX-394: FSR 3.1 (see build.sh), its shaders compiled by Khronos' pinned glslang.exe.
python tools/deps.py glslang-win build/deps/win
bash tools/ffx/prepare.sh python build/deps/win/glslang.exe
fsr_key=$( { { cl 2>&1 || true; } | sed -n '1p'; sha256sum native/ffx/cxfsr.cpp native/ffx/compat.h tools/ffx/sources.txt build/ffx/shaders/.stamp; } | sha256sum | cut -d' ' -f1 )
if [ ! -f build/cxfsr.lib ] || [ "$(cat build/cxfsr.lib.key 2>/dev/null)" != "$fsr_key" ]; then
  echo ">> building FSR 3.1 (cxfsr.lib, MSVC)..."
  F=build/ffx/sdk
  FI="-Ibuild/deps/Vulkan-Headers-vulkan-sdk-1.4.363.0/include -I$F/include -I$F/include/FidelityFX/host -I$F/src/shared"
  FI="$FI -I$F/src/backends/shared -I$F/src/components -Ibuild/ffx/shaders"
  mkdir -p build/ffx/objw && rm -f build/ffx/objw/*.obj
  for src in $(sed "s|^|$F/src/|" tools/ffx/sources.txt) native/ffx/cxfsr.cpp; do
    cl -nologo -c -std:c++17 -O2 -MT -GS- -EHs-c- -GR- -DNDEBUG -D_HAS_EXCEPTIONS=0 -DFFX_FSR3UPSCALER -DFFX_DOF \
      $FI "$src" -Fo"build/ffx/objw/$(basename "$src" .cpp).obj"
  done
  rm -f build/cxfsr.lib build/cxfsr.lib.key
  lib -nologo -out:build/cxfsr.lib build/ffx/objw/*.obj
  echo "$fsr_key" > build/cxfsr.lib.key
fi

# tools/abi/check-win-symbols.py needs llvm-undname and a real nwmain.exe; a CI runner has neither.
echo ">> skipping the symbol check (no nwmain.exe here; build-win.sh runs it on the dev box)" >&2

echo ">> building cx_managed.dll (NativeAOT win-x64, MSVC link)..."
CX_VERSION=$(git describe --tags --always --dirty 2>/dev/null || echo dev)
if ! dotnet publish managed/cx_managed.csproj -c Release -r win-x64 -o build/win --disable-build-servers \
     -p:UseSharedCompilation=false -p:RestoreLockedMode=true -p:InformationalVersion="$CX_VERSION" > build-managed-win.log 2>&1; then
  echo ">> managed win build FAILED:"; grep -E "error" build-managed-win.log | head -20; exit 1
fi

OUT=cx-windows-x64
rm -rf "$OUT" && mkdir -p "$OUT"
# nwmain.exe imports VERSION.dll and the loader takes the copy beside the exe first; the audio runtime rides
# beside it (build-win.sh says why cx_openal.dll is renamed).
cp build/win/cx_managed.dll "$OUT/version.dll"
cp build/deps/win/soft_oal.dll "$OUT/cx_openal.dll"
cp build/deps/sa/phonon.dll "$OUT/phonon.dll"
# CX-320: the Vulkan toolchain's native halves, dropped in build/win/ by the publish above (NuGet
# runtimes/win-x64/native). They ship beside version.dll, the way the audio runtime does. Named, not
# globbed: a publish that stops copying one has to fail here rather than ship an install missing it.
for lib in shaderc_shared.dll vma.dll; do
  [ -f "build/win/$lib" ] || { echo "!! build/win/$lib is missing -- the Vulkan toolchain packages did not restore" >&2; exit 1; }
  want=$(awk -v f="$lib" '$2 == f { print $1; exit }' tools/nuget-native.sha256)
  [ -n "$want" ] || { echo "!! tools/nuget-native.sha256 has no entry for $lib" >&2; exit 1; }
  printf '%s  %s\n' "$want" "build/win/$lib" | sha256sum -c - >/dev/null || { echo "!! build/win/$lib SHA-256 mismatch against tools/nuget-native.sha256" >&2; exit 1; }
  cp "build/win/$lib" "$OUT/"
done
BUILDS=$(awk -F'\t' '$1 == "name" { printf "%s%s", sep, $2; sep = ", " }' managed/Framework/Builds/*.tsv)
sed "s/@VERSION@/$CX_VERSION/g; s/@BUILDS@/$BUILDS/g" packaging/README-win.txt > "$OUT/README.txt"
packaging/licenses.sh "$OUT/LICENSES.txt"
# Contents, not the folder: the README says "unpack here" and that has to be true.
python -c "import shutil; shutil.make_archive('$OUT', 'zip', '$OUT')"
echo ">> artifacts ($OUT/, $OUT.zip):"; ls -1 "$OUT"
