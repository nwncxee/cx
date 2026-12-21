#!/usr/bin/env bash
# Refuses a managed library whose OpenSSL shim opens libssl at an absolute path. .NET's shim asks the loader for
# libssl.so.3 by name; a toolchain that patched it to one store path aborts the client wherever that file is
# missing or binds to another libcrypto. Also refuses one linked without the dlopen wrapper (native/cxssl.c): its
# dlopen calls are rewritten to __wrap_dlopen, so without the wrapper the library does not load at all and the client
# starts as the stock game. Usage: ssl-by-name.sh <cx_managed.so>
set -uo pipefail
lib=${1:?usage: ssl-by-name.sh <library>}
[ -f "$lib" ] || { echo "!! ssl-by-name: $lib does not exist" >&2; exit 2; }
hits=$(LC_ALL=C grep -aoE '/[[:graph:]]*/libssl\.so[.0-9]*' "$lib" | sort -u)
[ -z "$hits" ] || {
  printf '!! %s opens libssl at a fixed path, so the client aborts on a machine without it:\n%s\n' "$lib" "$hits" >&2
  echo "!! link the NativeAOT runtime pack from nuget.org (managed/cx_managed.csproj NetCoreTargetingPackRoot)" >&2
  exit 1
}
LC_ALL=C grep -aq 'libssl\.so\.3' "$lib" || { echo "!! ssl-by-name: $lib names no libssl.so.3 at all" >&2; exit 1; }
if nm -D --undefined-only "$lib" | grep -q '__wrap_'; then
  echo "!! $lib was linked without the dlopen wrapper (build/libcxssl.a): it has an undefined __wrap_ symbol and will not load" >&2
  exit 1
fi
