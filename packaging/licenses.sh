#!/usr/bin/env bash
# Writes LICENSES.txt ($1) from the repo's LICENSE plus the verbatim notices of every
# third-party library linked into the shipped binaries.
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
{
  echo "NWNCX:EE -- licenses"
  echo "==============================="
  echo
  echo "The extender itself is MIT licensed. It links funchook (GPLv2+ with a linking"
  echo "exception), diStorm3 (BSD 3-clause), xatlas (MIT), meshoptimizer (MIT), Monocypher (BSD 2-clause or CC0) and FSR 3.1 and depth of field from AMD's"
  echo "FidelityFX SDK 1.1.4 (MIT, with CX's patches in native/ffx), and embeds the SMAA lookup"
  echo "tables (MIT) and the DejaVu Sans font (Bitstream Vera license). It ships, as separate"
  echo "unmodified libraries, OpenAL Soft 1.25.2 (LGPL-2.1: libopenal.so.1 / cx_openal.dll,"
  echo "source at https://github.com/kcat/openal-soft/releases/tag/1.25.2 -- replace the file"
  echo "with any compatible build of your own), Steam Audio 4.8.1 (Apache-2.0:"
  echo "libphonon.so / phonon.dll, https://github.com/ValveSoftware/steam-audio), Google"
  echo "shaderc (Apache-2.0: libshaderc_shared.so / shaderc_shared.dll, which carries glslang"
  echo "and SPIRV-Tools inside it) and the Vulkan Memory Allocator (MIT: libvma.so / vma.dll)."
  echo "It links these Rust crates from crates.io: ash (the Vulkan bindings),"
  echo "arrayvec, bitflags, bytemuck, hashbrown, regex (with regex-automata and regex-syntax), rustc-hash and"
  echo "smallvec, each offered under MIT or Apache-2.0 (bytemuck also Zlib) and used here under MIT. regex-syntax"
  echo "carries tables made from the Unicode Character Database (Unicode licence). Their notices follow in full."
  echo
  echo "----- NWNCX:EE (MIT) -----"; echo
  cat "$here/LICENSE"; echo
  echo "----- funchook (https://github.com/kubo/funchook) -----"; echo
  cat "$here/third_party/funchook/LICENSE"; echo
  echo "----- diStorm3 (https://github.com/gdabah/distorm) -----"; echo
  cat "$here/third_party/funchook/distorm/COPYING"; echo
  echo "----- xatlas (https://github.com/jpcy/xatlas) -----"; echo
  cat "$here/native/xatlas/LICENSE"; echo
  echo "----- meshoptimizer (https://github.com/zeux/meshoptimizer) -----"; echo
  cat "$here/native/meshoptimizer/LICENSE"; echo
  echo "----- Monocypher (https://monocypher.org) -----"; echo
  cat "$here/third_party/monocypher/LICENCE.md"; echo
  echo "----- AMD FidelityFX SDK (https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK) -----"; echo
  cat "$here/third_party/fidelityfx/LICENSE.txt"; echo
  echo "CX's patch to it carries four fixes found by xplane-fsr3 (https://github.com/JonathanOrr/xplane-fsr3):"; echo
  cat "$here/third_party/xplane-fsr3/LICENSE.txt"; echo
  echo "----- SMAA (https://github.com/iryoku/smaa) -----"; echo
  cat "$here/third_party/smaa/LICENSE.txt"; echo
  echo "----- DejaVu fonts (https://dejavu-fonts.github.io) -----"; echo
  cat "$here/third_party/dejavu/LICENSE.txt"; echo
  echo "----- OpenAL Soft (https://github.com/kcat/openal-soft) -----"; echo
  cat "$here/build/deps/openal-soft-1.25.2/COPYING"; echo
  echo "OpenAL Soft carries these inside it:"; echo
  cat "$here/build/deps/openal-soft-1.25.2/LICENSE-pffft"; echo
  cat "$here/build/deps/openal-soft-1.25.2/BSD-3Clause"; echo
  cat "$here/build/deps/openal-soft-1.25.2/fmt-11.2.0/LICENSE"; echo
  echo "----- Steam Audio (https://github.com/ValveSoftware/steam-audio) -----"; echo
  cat "$here/third_party/steamaudio/LICENSE.md"; echo
  cat "$here/third_party/steamaudio/THIRDPARTY.md"; echo
  echo "----- shaderc (https://github.com/google/shaderc) -----"; echo
  cat "$here/third_party/shaderc/LICENSE.txt"; echo
  echo "shaderc carries these inside it:"; echo
  echo "glslang (https://github.com/KhronosGroup/glslang):"; echo
  cat "$here/third_party/shaderc/LICENSE-glslang.txt"; echo
  echo "SPIRV-Tools (https://github.com/KhronosGroup/SPIRV-Tools):"; echo
  cat "$here/third_party/shaderc/LICENSE-spirv-tools.txt"; echo
  echo "SPIRV-Headers (https://github.com/KhronosGroup/SPIRV-Headers):"; echo
  cat "$here/third_party/shaderc/LICENSE-spirv-headers.txt"; echo
  echo "----- Vulkan Memory Allocator (https://github.com/GPUOpen-LibrariesAndSDKs/VulkanMemoryAllocator) -----"; echo
  cat "$here/third_party/vma/LICENSE.txt"; echo
  # libvma.so / vma.dll are copied unchanged out of the Vortice.VulkanMemoryAllocator NuGet package, whose nuspec
  # puts the whole package under MIT with its packager's copyright. The file shipped is a part of that package, so
  # the packager's notice goes with it, beside the notice of the allocator it was built from.
  echo "The libvma.so / vma.dll shipped are the builds inside the Vortice.VulkanMemoryAllocator package"
  echo "(https://github.com/amerkoleci/Vortice.Vulkan), unmodified:"; echo
  cat "$here/third_party/vortice/LICENSE.txt"; echo
  # The crates linked into libcx_rs / cx_rs.lib (rust/Cargo.lock), each under the MIT option of its licence; the
  # other licence texts they offer sit beside the MIT one in third_party/rust-crates/<crate>/. The proc-macro and
  # build-time crates (bytemuck_derive, proc-macro2, quote, syn, unicode-ident) run in the compiler only and ship
  # in no binary, so they need no notice.
  for crate in ash:https://github.com/ash-rs/ash \
    arrayvec:https://github.com/bluss/arrayvec \
    bitflags:https://github.com/bitflags/bitflags \
    bytemuck:https://github.com/Lokathor/bytemuck \
    hashbrown:https://github.com/rust-lang/hashbrown \
    regex:https://github.com/rust-lang/regex \
    regex-automata:https://github.com/rust-lang/regex \
    regex-syntax:https://github.com/rust-lang/regex \
    rustc-hash:https://github.com/rust-lang/rustc-hash \
    smallvec:https://github.com/smallvec/smallvec; do
    echo; echo "----- ${crate%%:*} (${crate#*:}) -----"; echo
    cat "$here/third_party/rust-crates/${crate%%:*}/LICENSE-MIT"
  done
  echo; echo "regex-syntax's Unicode tables (https://www.unicode.org/license.txt):"; echo
  cat "$here/third_party/rust-crates/regex-syntax/LICENSE-UNICODE"
} > "$1"
