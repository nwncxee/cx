#!/usr/bin/env bash
# Runs every self-check from the managed sources compiled to IL (no NativeAOT publish),
# booted in a JIT host that carries a known client build-id, as ./run-demo.sh's stub does. It ends on the verdict
# run-demo.sh ends on (tools/selfcheck/verdict.sh). CI runs both ./run-demo.sh (NativeAOT) and
# tools/selfcheck/run.sh on every ready PR. Auto-enters the dev shell (`nix develop -f shell.nix`) when IN_NIX_SHELL is unset and nix is
# available; run under a memory cap on a shared machine.
#
#   tools/selfcheck/run.sh [--out DIR] [--no-build | --build-only]
#   --out         the build folder (default build/selfcheck)
#   --no-build    boot what --out already holds
#   --build-only  compile managed/ to IL (with views + analyzers) and exit without booting suites
#
# Exit 0 when no self-check failed (or --build-only succeeded), 1 when one failed, 2 for a setup problem.
set -uo pipefail
cd "$(dirname "$0")/../.." || exit 2
repo=$PWD
orig_args=("$@")
out=$repo/build/selfcheck
build=1
boot=1
while [ $# -gt 0 ]; do
  case "$1" in
    --out)
      [ $# -ge 2 ] || { echo ">> --out needs a directory" >&2; exit 2; }
      out=$(realpath -m -- "$2"); shift 2 ;;
    --no-build) build=0; shift ;;
    --build-only) boot=0; shift ;;
    -h|--help) awk 'NR > 1 { if (!/^#/) exit; print }' "$0"; exit 0 ;;
    *) echo ">> unknown argument: $1" >&2; exit 2 ;;
  esac
done
[ "$build" = 1 ] || [ "$boot" = 1 ] || { echo ">> --no-build and --build-only cannot be combined" >&2; exit 2; }
if [ -z "${IN_NIX_SHELL:-}" ] && command -v nix >/dev/null 2>&1; then
  echo ">> entering the dev shell (nix develop -f shell.nix)..."
  exec nix --extra-experimental-features nix-command develop -f "$repo/shell.nix" --command "$repo/tools/selfcheck/run.sh" ${orig_args[@]+"${orig_args[@]}"}
fi
command -v dotnet >/dev/null || { echo ">> no dotnet on PATH: run this inside the dev shell (nix-shell)" >&2; exit 2; }
bin=$out/bin/Release/net10.0/linux-x64
mkdir -p "$out"
# shellcheck source=tools/build-cache.sh
. "$repo/tools/build-cache.sh"

if [ "$build" = 1 ]; then
  python3 tools/engine/views.py || { echo ">> FAIL: tools/engine/views.py failed" >&2; exit 1; }
  echo ">> compiling managed/ to IL (no NativeAOT)..."
  props=(-p:DirectoryBuildPropsPath="$repo/tools/selfcheck/jit.props"
         -p:CxJitOut="$out"
         # PublishAot writes the image's feature switches into the runtimeconfig, which keeps the JIT run on the
         # image's code paths; one of them refuses the native host this build is loaded by, and it alone goes back on.
         -p:_EnableConsumingManagedCodeFromNativeHosting=true)
  # One process, Workstation GC, no build server, and serialized across worktrees so concurrent csc runs never livelock.
  _build_selfcheck_managed() {
    DOTNET_gcServer=0 dotnet build managed/cx_managed.csproj -c Release --disable-build-servers -m:1 -nologo -v:q -clp:ErrorsOnly \
      -p:UseSharedCompilation=false "${props[@]}" > "$out/build.log" 2>&1
  }
  if ! cx_with_lock dotnet _build_selfcheck_managed; then
    echo ">> FAIL: the managed build failed:"
    errs=$(grep -iE 'error' "$out/build.log" | sort -u | head -20 || true)
    if [ -n "$errs" ]; then printf '%s\n' "$errs"; else tail -20 "$out/build.log"; fi
    exit 1
  fi
  if [ "$boot" = 0 ]; then
    echo ">> managed IL build OK ($bin/cx_managed.dll)"
    exit 0
  fi
fi
[ -f "$bin/cx_managed.dll" ] || { echo ">> no $bin/cx_managed.dll: run without --no-build first" >&2; exit 2; }

dotnet_root=$(dirname "$(readlink -f "$(command -v dotnet)")")
fxr=$(printf '%s\n' "$dotnet_root"/host/fxr/*/libhostfxr.so | sort -V | tail -1)
[ -f "$fxr" ] || { echo ">> no libhostfxr.so under $dotnet_root/host/fxr" >&2; exit 2; }
# Shared by every --out, so separate output folders do not rebuild funchook and FSR each time.
native=$repo/build/selfcheck-native
mkdir -p "$native"

# The libraries the AOT image links in statically (DirectPInvoke) are found by name at run time under a JIT, so each
# static archive build.sh made becomes a shared one here. Rebuilt only when its archive is newer.
shim() {
  local name=$1; shift
  local so=$native/lib$name.so stale=0
  [ -f "$so" ] || stale=1
  for a in "$@"; do
    [ -f "$repo/build/$a" ] || { echo ">> no build/$a: run ./build.sh once in this checkout for the native libraries" >&2; exit 2; }
    [ "$repo/build/$a" -nt "$so" ] && stale=1
  done
  [ "$stale" = 1 ] || return 0
  (cd "$repo/build" && c++ -shared -o "$so" -Wl,--whole-archive "$@" -Wl,--no-whole-archive -ldl) \
    || { echo ">> could not link $so" >&2; exit 2; }
}
# funchook's static build hides every symbol, so it is built shared, once, from the same submodule.
if [ ! -f "$native/libfunchook.so" ]; then
  funchook_key=$(cx_funchook_key)
  _build_funchook_shared() {
    [ -d third_party/funchook/distorm/src ] || git submodule update --init --recursive third_party/funchook
    cmake -S third_party/funchook -B "$native/funchook-build" -DFUNCHOOK_BUILD_SHARED=ON -DFUNCHOOK_BUILD_STATIC=OFF \
      -DFUNCHOOK_BUILD_TESTS=OFF -DCMAKE_BUILD_TYPE=Release >/dev/null \
      && cmake --build "$native/funchook-build" -j2 >/dev/null && cp -L "$native/funchook-build/libfunchook.so" "$native/"
  }
  cx_cache_fetch_or_build funchook-shared-linux "$funchook_key" _build_funchook_shared build/selfcheck-native/libfunchook.so \
    || { echo ">> could not build funchook shared" >&2; exit 2; }
fi
shim cxatlas libcxatlas.a
shim cxmeshopt libcxmeshopt.a
shim cxthunk libcxthunk.a
shim cxsig libcxsig.a
shim cxaudio libcxaudio.a
if [ "$build" = 1 ]; then
  rust_key=$(bash tools/rust-key.sh) || { echo ">> FAIL: could not hash Rust inputs" >&2; exit 1; }
  if [ ! -f "$repo/build/libcxrs.so" ] || [ "$(cat "$repo/build/libcxrs.so.key" 2>/dev/null)" != "$rust_key" ]; then
    if ! cx_cache_restore rust-linux "$rust_key" build/libcxrs.so build/libcxrs.so.key; then
      _build_cxrs_so() {
        cargo rustc --manifest-path rust/Cargo.toml --target-dir build/rust-target --release --offline --quiet -p cx_ffi --lib --crate-type cdylib \
          || return 1
        if ! cmp -s build/rust-target/release/libcx_rs.so "$repo/build/libcxrs.so" 2>/dev/null; then
          cp build/rust-target/release/libcx_rs.so "$repo/build/libcxrs.so"
        fi
        echo "$rust_key" > "$repo/build/libcxrs.so.key"
      }
      cx_cache_fetch_or_build rust-cdylib-linux "$rust_key" _build_cxrs_so build/libcxrs.so build/libcxrs.so.key \
        || { echo ">> FAIL: could not build libcxrs.so" >&2; exit 1; }
    fi
  fi
fi
[ -f "$repo/build/libcxrs.so" ] || { echo ">> no build/libcxrs.so: run without --no-build (or ./build.sh) first" >&2; exit 2; }
if ! cmp -s "$repo/build/libcxrs.so" "$native/libcxrs.so" 2>/dev/null; then
  cp "$repo/build/libcxrs.so" "$native/libcxrs.so"
fi
# FSR's objects are compiled with their symbols hidden, its C API too: that one file is rebuilt visible and linked
# beside the rest, whose symbols only it calls.
if [ ! -f "$native/libcxfsr.so" ] || [ "$repo/build/libcxfsr.a" -nt "$native/libcxfsr.so" ]; then
  [ -f build/libcxfsr.a ] || { echo ">> no build/libcxfsr.a: run ./build.sh once in this checkout" >&2; exit 2; }
  fsr_so_key=""
  if [ -f build/libcxfsr.a.key ]; then
    fsr_so_key=$( { cat build/libcxfsr.a.key; c++ --version | sed -n '1p'; } | sha256sum | cut -d' ' -f1 )
  fi
  _build_cxfsr_so() {
    # shellcheck source=tools/ffx/cxxflags.sh disable=SC1091 # the flags file is linted on its own
    . tools/ffx/cxxflags.sh
    local objs=() o
    for o in build/ffx/obj/*.o; do [ "${o##*/}" = cxfsr.o ] || objs+=("$o"); done
    c++ "${FFX_CXXFLAGS[@]}" -c native/ffx/cxfsr.cpp -o "$native/cxfsr.o" \
      && c++ -shared -o "$native/libcxfsr.so" "$native/cxfsr.o" "${objs[@]}"
  }
  cx_cache_fetch_or_build ffx-shared-linux "$fsr_so_key" _build_cxfsr_so build/selfcheck-native/libcxfsr.so \
    || { echo ">> could not link libcxfsr.so" >&2; exit 2; }
  touch "$native/libcxfsr.so"
fi

# The demo's stub host (tools/stub-host.sh), hosting the runtime itself: the rot gate reads this executable's build-id.
host=$out/nwmain-selfcheck
bash tools/stub-host.sh "$host" native/selfcheck_host.c || exit 2

# Its own HOME, as run-demo.sh gives the demo: a player's cx.cfg would move the defaults the suites assert. The
# home outlives the run so the Vulkan pipeline cache is warm next time; its cx.cfg and last log go every run.
home=$out/home
nwn="$home/.local/share/Neverwinter Nights"
rm -rf "$nwn/cx.cfg" "$nwn/logs"; mkdir -p "$home"
log="$nwn/logs/cx.log"
# The Vulkan loader the machine's own vulkaninfo runs with, found on its runpath: the dev shell's glibc resolves no
# soname, and a NixOS loader sits at no fixed path. With it the GPU goldens run; a machine with none SKIPs them.
vkdir=""
if vi=$(command -v vulkaninfo) && command -v readelf > /dev/null; then
  for d in $(readelf -d "$(readlink -f "$vi")" 2> /dev/null | sed -n 's/.*[Rr]unpath: \[\(.*\)\]/\1/p' | tr ':' ' '); do
    if [ -e "$d/libvulkan.so.1" ]; then vkdir=$d; break; fi
  done
fi
echo ">> booting the self-checks in the JIT host..."
HOME="$home" XDG_DATA_HOME="$home/.local/share" DOTNET_ROOT="$dotnet_root" LD_LIBRARY_PATH="$native:$bin${vkdir:+:$vkdir}" \
  "$host" "$fxr" "$bin/cx_managed.runtimeconfig.json" "$bin/cx_managed.dll" > "$out/host.log" 2>&1
rc=$?
[ -f "$log" ] || { echo ">> FAIL: the host wrote no cx.log (exit $rc):"; tail -20 "$out/host.log"; exit 1; }
cp "$log" "$out/cx.log"
echo ">> $out/cx.log"
sh tools/selfcheck/verdict.sh "$out/cx.log" || exit 1
[ "$rc" = 0 ] || { echo ">> FAIL: the host exited $rc:"; tail -20 "$out/host.log"; exit 1; }
