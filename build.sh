#!/usr/bin/env bash
set -e
cd "$(dirname "$0")"
# On a machine with Nix, outside the dev shell, the toolchain is default.nix's: enter it, so `./build.sh` is the
# whole command there as everywhere else. `nix develop` / `nix-shell` and CI set IN_NIX_SHELL; a machine without nix uses its own.
if [ -z "${IN_NIX_SHELL:-}" ] && command -v nix >/dev/null 2>&1; then
  echo ">> entering the dev shell (nix develop -f shell.nix)..."
  exec nix --extra-experimental-features nix-command develop -f shell.nix --command ./build.sh "$@"
fi
# Up front, so a client that has this checkout's staged runtime loaded costs a second rather than a build.
bash tools/no-loaded-runtime.sh
mkdir -p build
# shellcheck source=tools/build-cache.sh
. tools/build-cache.sh
# shellcheck source=tools/cargo-src.sh
. tools/cargo-src.sh
# Bare `-j` is unbounded under make: OpenAL Soft then forks every TU at once and OOMs the host.
if [ -z "${JOBS:-}" ]; then
  JOBS=$(awk -v cpus="$(nproc)" '/^MemAvailable:/ {
    n = int($2 / 1572864); if (n < 1) n = 1; if (n > cpus) n = cpus; print n; found = 1
  } END { if (!found) print cpus }' /proc/meminfo 2>/dev/null || nproc)
fi

# A fresh clone or a git worktree starts with the submodule and its nested diStorm empty.
# packaging/licenses.sh and tools/codehash.py still read the submodule tree even on a cache hit.
[ -d third_party/funchook/distorm/src ] || git submodule update --init --recursive third_party/funchook
if [ ! -f build/libfunchook.a ] || [ ! -f build/libdistorm.a ]; then
  funchook_key=$(cx_funchook_key)
  _build_funchook() {
    echo ">> building funchook (once)..."
    # Static, and PIC because it gets linked into the shared cx_managed.so (DirectPInvoke; see the csproj).
    cmake -S third_party/funchook -B build/funchook \
      -DFUNCHOOK_BUILD_SHARED=OFF -DFUNCHOOK_BUILD_STATIC=ON -DCMAKE_POSITION_INDEPENDENT_CODE=ON \
      -DFUNCHOOK_BUILD_TESTS=OFF -DCMAKE_BUILD_TYPE=Release >/dev/null
    cmake --build build/funchook -j"$JOBS" >/dev/null
    cp -a build/funchook/libfunchook.a build/funchook/libdistorm.a build/
  }
  cx_cache_fetch_or_build funchook-static-linux "$funchook_key" _build_funchook build/libfunchook.a build/libdistorm.a
fi

# #206: the extraction boundary. managed/Alloy/Scene/ holds the RE knowledge -- which engine field means
# what -- and that is the part a future backend would not rewrite, so it stays free of GL. A call that has
# to live there says why on its own line with a `gl-ok:` marker.
# ...including the `using static` that would let every call through as a bare name.
if grep -rnE '\bGl\.|using static .*\bGl;' managed/Alloy/Scene/ | grep -v 'gl-ok:'; then
  echo "!! Alloy/Scene must not call GL (see the lines above; #206). Move it to the submission side," >&2
  echo "!! or keep it and write the reason on the same line as a 'gl-ok: <why>' comment." >&2
  exit 1
fi

# #443 (#429 section 2's exit criterion), widened to all of managed/ by CX-36: an engine offset lives in
# EngineLayout and nowhere else, so that the unresolved counter is the truth. Graphics/ is GL enums only. The declaration form an offset takes here is a
# hex-valued integer const -- anything matching that has to say on its own line why it is NOT a place in
# memory (a GL enum, a shader-param index, a bit mask, a sentinel value).
if grep -rnE '(const|readonly)[[:space:]]+(int|uint|long|ulong|byte|ushort|short|nint)\b[^;]*0x' \
     --include='*.cs' --exclude-dir=Graphics --exclude='EngineLayout*.cs' --exclude=Views.g.cs managed/ \
     | grep -v 'not-an-offset:'; then
  echo "!! bare hex constant under managed/ (see the lines above; #443, CX-36). An engine offset belongs in" >&2
  echo "!! managed/Framework/EngineLayout.cs with a class and a form; anything else says why on the same" >&2
  echo "!! line as a 'not-an-offset: <why>' comment." >&2
  exit 1
fi

# #447 (#429 section 3): a symbol's Windows resolution is DECLARED, never absent. A missing _win key used to
# mean both "never looked" and "deliberately Linux-only"; now every `public const string` in SymbolMap.cs
# carries a row -- Nm(), At(), LinuxOnly("why") or Hole("why") -- and only Hole counts against the port.
# The census must see EVERY declarator, not the first per line: `public const string A = "a", B = "b";`
# and its continuation lines hid five constants from the first draft of this gate (and from the sweep that
# filled the table), which the Proton log then reported as unresolved. Read declarators, not lines.
missing=$(comm -23 \
  <(tr '\n' ' ' < managed/Framework/SymbolMap.cs | grep -oP 'public const string\s+\K[^;]*' \
      | grep -oP '(\w+)(?=\s*=\s*")' | sort -u) \
  <(sed -n '/Dictionary<string, Win> _win/,/^    };/p' managed/Framework/SymbolMap.cs \
      | grep -oP '^\s*\[\K\w+' | sort -u))
if [ -n "$missing" ]; then
  echo "!! symbol constant with no Windows row (#447):" >&2
  # shellcheck disable=SC2001 # a prefix on every line of a list, which ${//} cannot anchor
  echo "$missing" | sed 's/^/!!   /' >&2
  echo "!! every symbol in SymbolMap.cs resolves to Nm(), At(), LinuxOnly(\"why\") or Hole(\"why\")." >&2
  exit 1
fi

# #673: the vendored xatlas + its C shim, static and PIC like funchook (DirectPInvoke "cxatlas"). Rebuilt
# only when its source content or compiler changes. XA_MULTITHREADED=0 keeps a mesh's chart byte-identical
# across runs and keeps libstdc++ out of the link; -fno-exceptions/-fno-rtti for the same reason.
xatlas_key=$( { c++ --version | sed -n '1p'; sha256sum native/xatlas/xatlas.cpp native/xatlas/xatlas.h native/cxatlas.cpp; } | sha256sum | cut -d' ' -f1 )
if [ ! -f build/libcxatlas.a ] || [ "$(cat build/libcxatlas.a.key 2>/dev/null)" != "$xatlas_key" ]; then
  _build_xatlas() {
    echo ">> building xatlas (libcxatlas.a)..."
    c++ -std=c++14 -O2 -fPIC -fno-exceptions -fno-rtti -DNDEBUG -DXA_MULTITHREADED=0 -c native/xatlas/xatlas.cpp -o build/xatlas.o
    c++ -std=c++14 -O2 -fPIC -fno-exceptions -fno-rtti -DNDEBUG -DXA_MULTITHREADED=0 -c native/cxatlas.cpp -o build/cxatlas.o
    rm -f build/libcxatlas.a build/libcxatlas.a.key && ar rcs build/libcxatlas.a build/xatlas.o build/cxatlas.o
    echo "$xatlas_key" > build/libcxatlas.a.key
  }
  cx_cache_fetch_or_build xatlas-linux "$xatlas_key" _build_xatlas build/libcxatlas.a build/libcxatlas.a.key
fi

# Vendored meshoptimizer (native/meshoptimizer/, MIT) behind native/cxmeshopt.cpp (DirectPInvoke "cxmeshopt").
# MESHOPTIMIZER_ALLOC_EXPORT routes allocations to malloc/free in cxmeshopt.cpp, keeping libstdc++ out of the link.
meshopt_srcs=(native/meshoptimizer/vcacheoptimizer.cpp native/meshoptimizer/overdrawoptimizer.cpp native/meshoptimizer/vfetchoptimizer.cpp native/meshoptimizer/simplifier.cpp native/cxmeshopt.cpp)
meshopt_key=$( { c++ --version | sed -n '1p'; sha256sum native/meshoptimizer/meshoptimizer.h "${meshopt_srcs[@]}"; } | sha256sum | cut -d' ' -f1 )
if [ ! -f build/libcxmeshopt.a ] || [ "$(cat build/libcxmeshopt.a.key 2>/dev/null)" != "$meshopt_key" ]; then
  _build_meshopt() {
    echo ">> building meshoptimizer (libcxmeshopt.a)..."
    local objs=() src base
    mkdir -p build/meshopt
    for src in "${meshopt_srcs[@]}"; do
      base=$(basename "$src" .cpp)
      c++ -std=c++14 -O2 -fPIC -fno-exceptions -fno-rtti -DNDEBUG -DMESHOPTIMIZER_ALLOC_EXPORT -c "$src" -o "build/meshopt/$base.o"
      objs+=("build/meshopt/$base.o")
    done
    rm -f build/libcxmeshopt.a build/libcxmeshopt.a.key && ar rcs build/libcxmeshopt.a "${objs[@]}"
    echo "$meshopt_key" > build/libcxmeshopt.a.key
  }
  cx_cache_fetch_or_build meshopt-linux "$meshopt_key" _build_meshopt build/libcxmeshopt.a build/libcxmeshopt.a.key
fi

# The C wrappers for engine functions that throw (native/cxthunk.c, DirectPInvoke "cxthunk"). Unwind tables are
# the point: a C++ exception thrown by the wrapped function unwinds through this frame.
if [ ! -f build/libcxthunk.a ] || [ native/cxthunk.c -nt build/libcxthunk.a ]; then
  cc -O2 -fPIC -fasynchronous-unwind-tables -c native/cxthunk.c -o build/cxthunk.o
  rm -f build/libcxthunk.a && ar rcs build/libcxthunk.a build/cxthunk.o
fi

# The release-notice verifier: Monocypher's Ed25519 and SHA-512 (third_party/monocypher, DirectPInvoke "cxsig").
MC=third_party/monocypher
if [ ! -f build/libcxsig.a ] || [ $MC/monocypher.c -nt build/libcxsig.a ] || [ $MC/monocypher-ed25519.c -nt build/libcxsig.a ]; then
  cc -O2 -fPIC -I$MC -c $MC/monocypher.c -o build/monocypher.o
  cc -O2 -fPIC -I$MC -c $MC/monocypher-ed25519.c -o build/monocypher-ed25519.o
  rm -f build/libcxsig.a && ar rcs build/libcxsig.a build/monocypher.o build/monocypher-ed25519.o
fi

# Typed engine views (managed/Framework/Engine/Views.g.cs) and Rust host engine codegen (rust/cx_host/src/engine/engine_gen.rs)
# are generated from EngineLayout*/SymbolMap/Builds BEFORE Cargo builds cx_host.
python3 tools/engine/views.py

# FSR 3.1 upscaling: AMD's FidelityFX SDK fetched, patched and its shaders generated, then libcxfsr.a built from it.
# Before the Rust build: the cdylib below links the archive in (tools/cargo-src.sh).
bash tools/ffx/prepare.sh python3 glslang
bash tools/ffx/build-lib.sh

# Verified Rust worker decoders and compute cores (rust/, DirectPInvoke "cxrs"). Cargo targets live under build/
# so tools/codehash.py never hashes build outputs; cdylib feeds tools/selfcheck/run.sh and tools/rastercheck.
rust_key=$(bash tools/rust-key.sh)
if [ ! -f build/libcx_rs.a ] || [ ! -f build/libcxrs.so ] || [ "$(cat build/libcx_rs.a.key 2>/dev/null)" != "$rust_key" ]; then
  _build_rust() {
    echo ">> building Rust core (libcx_rs.a, libcxrs.so)..."
    cx_cargo_fetch
    local tests=(cargo test --manifest-path rust/Cargo.toml --target-dir build/rust-target "${CX_CARGO_SRC[@]}" --offline --quiet)
    if [ -n "${CI:-}" ]; then
      # A CI runner has the machine to itself, so the tests build beside the libraries (cargo locks debug/ and release/
      # apart) and without what a one-off build never reads: debug info and incremental state. A dev box runs them in
      # turn, because several checkouts often build there at once and the two together can exhaust its memory.
      local tests_pid tests_rc=0 ship_rc=0
      CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 "${tests[@]}" > build/rust-tests.out 2>&1 &
      tests_pid=$!
      cx_cargo_ship_linux || ship_rc=$?
      echo ">> Rust libraries: exit $ship_rc; waiting for the Rust tests..."
      wait "$tests_pid" || tests_rc=$?
      cat build/rust-tests.out
      echo ">> Rust tests: exit $tests_rc"
      [ "$ship_rc" -eq 0 ] && [ "$tests_rc" -eq 0 ] || return 1
    else
      "${tests[@]}"
      cx_cargo_ship_linux
    fi
    cp build/rust-target/release/libcx_rs.a build/libcx_rs.a
    cp build/rust-target/release/libcx_rs.so build/libcxrs.so
    echo "$rust_key" > build/libcx_rs.a.key
    echo "$rust_key" > build/libcxrs.so.key
  }
  cx_cache_fetch_or_build rust-linux "$rust_key" _build_rust build/libcx_rs.a build/libcx_rs.a.key build/libcxrs.so build/libcxrs.so.key
fi

# CX-57: the pinned audio runtime (tools/deps.json, fetched by tools/deps.py: sha256-checked, cached in
# ~/.cache/cx-deps). OpenAL Soft is built from its release source into its own shared object -- LGPL-2.1, so it
# ships beside us rather than inside us -- by tools/build-openal.sh. Steam Audio's libphonon.so is Valve's
# binary, shipped as is.
python3 tools/deps.py openal-src build/deps
python3 tools/deps.py steamaudio build/deps/sa
OAL=build/deps/openal-soft-1.25.2
# The dev shells set OPENAL_LIB to the copy Nix built from the same pin and script, once per pin.
if [ -n "${OPENAL_LIB:-}" ]; then
  install -D -m 644 "$OPENAL_LIB" build/openal/libopenal.so.1
elif [ ! -f build/openal/libopenal.so.1 ]; then
  echo ">> building OpenAL Soft 1.25.2 (once)..."
  JOBS=$JOBS bash tools/build-openal.sh "$OAL" build/openal-build build/openal/libopenal.so.1 > build/openal-build.log 2>&1 \
    || { echo "!! OpenAL Soft build failed:"; tail -20 build/openal-build.log; exit 1; }
fi
# The dlopen cx_managed.so links (native/cxssl.c, -Wl,--wrap=dlopen): libssl deep-binds, out of the engine's OpenSSL.
if [ ! -f build/libcxssl.a ] || [ native/cxssl.c -nt build/libcxssl.a ]; then
  echo ">> building the libssl wrapper (libcxssl.a)..."
  cc -O2 -fPIC -c native/cxssl.c -o build/cxssl.o
  rm -f build/libcxssl.a && ar rcs build/libcxssl.a build/cxssl.o
fi

# Typed engine views (Views.g.cs + engine_gen.rs) were already regenerated before the Rust build above.

# CX-192: every rule a script can check is a gate under tools/gates/ (after views.py: the
# engine-views gate reads the generated members). CI runs the same runner.
# --no-gates: the release build, whose tagged tree already passed them on its pull request, and the pull-request
# build, whose gates and regression tests run in jobs of their own beside it.
# They run once per exact tree: ./run-demo.sh starts with a ./build.sh of its own, and the tree it passed on is recorded.
if [ "$1" != --no-gates ]; then
  TREE=$(python3 tools/codehash.py --tree)
  if [ "$(cat build/CHECKED 2>/dev/null)" = "$TREE" ]; then
    echo ">> the gates already passed on this exact tree"
  else
    bash tools/gates/run.sh
    echo "$TREE" > build/CHECKED
  fi
fi

# A tree whose code is the staged build's -- only comments in .cs files or Markdown moved -- keeps that build,
# after the gates. Taken
# before the publish, so an edit made while it runs is not stamped as built.
CODE=$(python3 tools/codehash.py)
bash tools/keep-staged.sh "$CODE" && exit 0

CX_VERSION=$(git describe --tags --always --dirty 2>/dev/null || echo dev)
# The AOT compiler's peak grows with its threads: past 10G unbounded on 12 cores, 3.6G at 2. One thread per 3 GiB
# free when the build starts keeps it inside what the machine has; IlcMaxParallelism set by hand wins.
# Serialized across worktrees via the host-wide dotnet lock so two csc/ilc processes never contend on CPU/RAM
# (and MemAvailable is sampled after any queued build frees its memory). Workstation GC on dotnet avoids
# Server GC's all-core barrier spin-livelock when another managed workload shares the host.
_build_managed() {
  if [ -z "${IlcMaxParallelism:-}" ]; then
    IlcMaxParallelism=$(awk -v cpus="$(nproc)" '/^MemAvailable:/ {
      n = int($2 / 1048576 / 3); if (n < 1) n = 1; if (n > cpus) n = cpus; print n }' /proc/meminfo)
    export IlcMaxParallelism
  fi
  echo ">> building managed lib (C# NativeAOT -> cx_managed.so, $IlcMaxParallelism AOT thread(s))..."
  # Quiet on success, but NEVER swallow a failure: discarding stderr here once hid a compile error behind a
  # stale staged .so, and run-demo.sh happily booted the old build.
  # No build server: VBCSCompiler outlives the compile and holds its memory while ILC runs.
  if ! DOTNET_gcServer=0 dotnet publish managed/cx_managed.csproj -c Release -o build --disable-build-servers -p:UseSharedCompilation=false \
       -p:RestoreLockedMode=true -p:InformationalVersion="$CX_VERSION" -p:IlcMaxParallelism="$IlcMaxParallelism" > build-managed.log 2>&1; then
    echo ">> managed build FAILED:"; grep -E "error|rror" build-managed.log | head -20; return 1
  fi
}
cx_with_lock dotnet _build_managed
bash tools/ssl-by-name.sh build/cx_managed.so || exit 1

echo ">> building native bootstrap (libcx.so)..."
cc -shared -fPIC -O2 -o build/libcx.so native/bootstrap.c -ldl

echo ">> staging runtime dir (cx-linux-x64/)..."
# One ready-to-run/ship folder: the wrapper loads the .so files beside it. The zip holds its
# CONTENTS, not the folder, so "unpack into bin/linux-x86" is literally the whole install.
OUT=cx-linux-x64
# Asked again at the one line that rewrites the folder: the build above takes minutes, and a client can be
# started in them.
bash tools/no-loaded-runtime.sh
rm -rf "$OUT" && mkdir -p "$OUT"
cp -a build/libcx.so build/cx_managed.so "$OUT/"
cp build/openal/libopenal.so.1 build/deps/sa/libphonon.so "$OUT/"
# CX-320: the Vulkan toolchain's native halves, shipped beside us like the audio runtime -- shaderc because it
# is 9 MB with its own notices, VMA because it is a C++ TU we do not compile. The Nix shells fetch them out of
# their NuGet packages (default.nix, CX_VK_NATIVE); without Nix the publish above drops them in build/ (NuGet
# runtimes/linux-x64/native). Named, not globbed: a source that stops providing one of them has to fail here
# rather than ship an install that is missing it.
vk_native=${CX_VK_NATIVE:-build}
for lib in libshaderc_shared.so libvma.so; do
  [ -f "$vk_native/$lib" ] || { echo "!! $vk_native/$lib is missing -- the Vulkan toolchain libraries did not restore" >&2; exit 1; }
  want=$(awk -v f="$lib" '$2 == f { print $1; exit }' tools/nuget-native.sha256)
  [ -n "$want" ] || { echo "!! tools/nuget-native.sha256 has no entry for $lib" >&2; exit 1; }
  printf '%s  %s\n' "$want" "$vk_native/$lib" | sha256sum -c - >/dev/null || { echo "!! $vk_native/$lib SHA-256 mismatch against tools/nuget-native.sha256" >&2; exit 1; }
  # Inside a Nix shell the copy staged is the store's, so the one the publish dropped in build/ -- what a runner
  # without Nix stages, the release's -- is checked too: a csproj that stops providing it fails here, not on a tag.
  if [ "$vk_native" != build ]; then
    [ -f "build/$lib" ] || { echo "!! the publish dropped no build/$lib -- managed/cx_managed.csproj no longer provides it" >&2; exit 1; }
    printf '%s  %s\n' "$want" "build/$lib" | sha256sum -c - >/dev/null || { echo "!! build/$lib (from the publish) SHA-256 mismatch against tools/nuget-native.sha256" >&2; exit 1; }
  fi
  # The store copy is read-only; the staged one stays writable like the rest of the folder.
  cp "$vk_native/$lib" "$OUT/" && chmod u+w "$OUT/$lib"
done
cp packaging/cx-launch "$OUT/cx-launch"
sed "s/@VERSION@/$CX_VERSION/g" packaging/README.txt > "$OUT/README.txt"
packaging/licenses.sh "$OUT/LICENSES.txt"
chmod +x "$OUT/cx-launch"

python3 -c "import shutil; shutil.make_archive('$OUT', 'zip', '$OUT')"
# Written after the zip, so it ships in nothing: tools/where.sh reads it to say which commit the folder runs.
{ git rev-parse HEAD; [ -n "$(git status --porcelain --untracked-files=no --ignore-submodules=all)" ] && echo dirty; echo "code $CODE"; } > "$OUT/BUILT_FROM" 2>/dev/null || true
echo ">> artifacts ($OUT/, $OUT.zip):"
ls -1 "$OUT"
