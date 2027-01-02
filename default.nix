# NWNCX:EE build, CI and dev toolchain, as a plain Nix file.
#
#   nix-shell                              # default dev shell (or `direnv allow`)
#   nix develop -f shell.nix -c <cmd>      # one command in the default shell
#   nix develop -f . ci -c <cmd>           # CI / gates / win shells (default, ci, gates, win)
#   nix build -f . openal --no-link        # packages (openal, winsdk, cargoVendor, vkNative, vkNativeWin, osslsigncode)
#
# Never add a flake.nix: Nix copies every tracked file of a flake's repository
# into the store, again for each commit and each edit. A plain file copies only
# the paths it reads (nix/pins.lock, tools/deps.json, tools/build-openal.sh, rust/Cargo.lock,
# tools/nuget-native.sha256).
{
  system ? "x86_64-linux",
}:
let
  # nix/pins.nix names the inputs and nix/pins.lock the revisions; tools/update-pins.sh moves them.
  # The asserts below fail evaluation when a lock bump moves a compiler or runtime off the major version the build scripts expect.
  lock = (builtins.fromJSON (builtins.readFile ./nix/pins.lock)).nodes.nixpkgs.locked;
  nixpkgs = builtins.fetchTarball {
    url = "https://github.com/${lock.owner}/${lock.repo}/archive/${lock.rev}.tar.gz";
    sha256 = lock.narHash;
  };
  pkgs = import nixpkgs {
    inherit system;
    config = { };
    overlays = [ ];
  };
  inherit (pkgs) lib;
  llvm = pkgs.llvmPackages_21;

  # census.py imports compression.zstd, which is new in Python 3.14.
  pythonBase = pkgs.python314;
  pythonDev = pythonBase.withPackages (ps: [
    ps.xlib
    ps.numpy
    ps.pillow
  ]);

  expect =
    what: want: have:
    lib.assertMsg (lib.versions.major have == want || lib.versions.majorMinor have == want)
      "${what} is ${have}, the build expects ${want}. Fix the pin in nix/pins.lock or update the build first.";

  pinned =
    assert expect ".NET SDK" "10" pkgs.dotnet-sdk_10.version;
    # cc and c++ are clang. build.sh calls gcc by name for OpenAL Soft, which clang 21 fails to build
    # against libstdc++ 15.
    assert expect "gcc" "15" pkgs.stdenv.cc.cc.version;
    assert expect "clang" "21" llvm.clang.version;
    assert expect "rustc" "1.95" pkgs.rustc.version;
    assert expect "Python" "3.14" pythonBase.version;
    true;

  # tools/gates/run.sh and check-shaders.py, which CI's gates job runs after it
  gatesPackages = [
    pkgs.glslang
    pkgs.spirv-tools
    pythonBase
    pkgs.git
    pkgs.actionlint
    pkgs.shellcheck
    pkgs.zizmor
  ];

  # build.sh and run-demo.sh. The libraries go in buildInputs so pkg-config and CMake find
  # OpenAL Soft's PipeWire, PulseAudio and ALSA backends, and the run-demo stub links sqlite and zstd.
  ciPackages = [
    pkgs.dotnet-sdk_10
    pkgs.rustc
    pkgs.cargo
    llvm.clang
    llvm.lld
    pkgs.cmake
    pkgs.gnumake
    pkgs.pkg-config
    pkgs.git
    # build.sh compiles FSR's shaders (tools/ffx/ffx_shaders.py).
    pkgs.glslang
    # build.sh runs tools/gates/run.sh, and its workflows gate needs all three.
    pkgs.actionlint
    pkgs.shellcheck
    pkgs.zizmor
  ];
  ciLibraries = [
    pkgs.zlib
    pkgs.pipewire
    pkgs.libpulseaudio
    pkgs.alsa-lib
    pkgs.sqlite
    pkgs.zstd
  ];

  # build-win.sh (clang-cl comes with llvm.clang), check-shaders.py, check-win-symbols.py, the release
  # publish step and the tools/ scripts.
  devPackages = [
    llvm.llvm
    pkgs.spirv-tools
    pkgs.jq
    pkgs.curl
    pkgs.zip
    pkgs.unzip
    pkgs.file
    pkgs.sqlite
    pkgs.zstd
    # tools/release/sign.sh signs SHA256SUMS/cx-update with ssh-keygen and checks version.dll's Authenticode signature.
    pkgs.openssh
    pkgs.osslsigncode
  ];

  # CX-320: the Vulkan side of the toolchain, dev shells only -- none of it reaches cx-linux-x64/ or the
  # zip. The headers are for a future native translation unit. The LOADER and vulkaninfo are the
  # machine's, deliberately: a nixpkgs loader dlopens the ICD's driver library by soname and nix's glibc
  # does not read /etc/ld.so.cache, so on a foreign distro it finds the ICD JSON and then no driver
  # behind it (measured here: ERROR_INCOMPATIBLE_DRIVER, where /usr/bin/vulkaninfo reports 1.4.363).
  vulkanPackages = [
    pkgs.vulkan-headers
  ];

  pins = lib.importJSON ./tools/deps.json;

  # build.sh's libopenal.so.1, built by the same script from the same pinned source. Nix keeps it in the
  # store, so it compiles once per pin and toolchain. CI pulls it from the binary cache, which a
  # maintainer refills by hand (docs/binary-cache.md). No fixup: the file stays byte-for-byte what
  # tools/build-openal.sh links.
  openal = pkgs.stdenv.mkDerivation {
    pname = "cx-openal-soft";
    version = lib.head (builtins.match "openal-soft-(.*)\\.tar\\.gz" pins.openal-src.file);
    src = pkgs.fetchurl { inherit (pins.openal-src) url sha256; };
    nativeBuildInputs = [
      pkgs.cmake
      pkgs.pkg-config
    ];
    buildInputs = [
      pkgs.pipewire
      pkgs.libpulseaudio
      pkgs.alsa-lib
    ];
    dontUseCmakeConfigure = true;
    buildPhase = "JOBS=$NIX_BUILD_CORES bash ${./tools/build-openal.sh} . build $out/lib/libopenal.so.1";
    dontInstall = true;
    dontFixup = true;
  };

  # Minimal no_std+alloc Windows MSVC sysroot built once per rustc pin for build-win.sh (no crates.io access).
  rustWinStd = pkgs.stdenvNoCC.mkDerivation {
    name = "cx-rust-win-std-${pkgs.rustc.version}";
    nativeBuildInputs = [ pkgs.rustc ];
    dontUnpack = true;
    buildPhase = ''
      outlib="$out/lib/rustlib/x86_64-pc-windows-msvc/lib"
      mkdir -p "$outlib"
      ln -s "${pkgs.rustc}/lib/rustlib/x86_64-unknown-linux-gnu" "$out/lib/rustlib/x86_64-unknown-linux-gnu"
      flags="--edition=2024 --crate-type=rlib --target=x86_64-pc-windows-msvc -C opt-level=3 -C panic=abort -C target-feature=+crt-static"
      RUSTC_BOOTSTRAP=1 rustc --crate-name core $flags "${pkgs.rustPlatform.rustLibSrc}/core/src/lib.rs" -o "$outlib/libcore.rlib"
      RUSTC_BOOTSTRAP=1 rustc --crate-name compiler_builtins $flags \
        --cfg 'feature="compiler-builtins"' --cfg 'feature="mem"' --cfg f16_enabled --cfg f128_enabled \
        --extern core="$outlib/libcore.rlib" \
        "${pkgs.rustPlatform.rustLibSrc}/compiler-builtins/compiler-builtins/src/lib.rs" -o "$outlib/libcompiler_builtins.rlib"
      RUSTC_BOOTSTRAP=1 rustc --crate-name alloc $flags \
        --extern core="$outlib/libcore.rlib" \
        --extern compiler_builtins="$outlib/libcompiler_builtins.rlib" \
        "${pkgs.rustPlatform.rustLibSrc}/alloc/src/lib.rs" -o "$outlib/liballoc.rlib"
    '';
    dontInstall = true;
    dontFixup = true;
  };

  # rust/'s crates.io dependencies, one fixed-output fetch per Cargo.lock entry and each pinned by that entry's
  # checksum, so cargo builds --offline with no vendor/ directory in the repository. tools/cargo-src.sh points
  # cargo at it through CX_CARGO_VENDOR. Git dependencies would need outputHashes here; rust/ has none.
  cargoVendor = pkgs.rustPlatform.importCargoLock { lockFile = ./rust/Cargo.lock; };

  # The renderer's native libraries (shaderc, VMA), taken out of the NuGet packages that ship them, each pinned
  # by the SHA-256 of the extracted file in tools/nuget-native.sha256 -- the digest build.sh already checks --
  # rather than of the .nupkg, which nuget.org may re-sign. A version bump here goes with new digests there.
  nugetNativeSums =
    let
      rows = map (builtins.match "([0-9a-f]{64})  (.+)") (
        lib.splitString "\n" (builtins.readFile ./tools/nuget-native.sha256)
      );
    in
    lib.listToAttrs (
      map (m: lib.nameValuePair (lib.elemAt m 1) (lib.elemAt m 0)) (lib.filter (m: m != null) rows)
    );
  nugetNative =
    { id, version }:
    rid: file:
    pkgs.fetchurl {
      name = file;
      url = "https://api.nuget.org/v3-flatcontainer/${id}/${version}/${id}.${version}.nupkg";
      downloadToTemp = true;
      nativeBuildInputs = [ pkgs.unzip ];
      postFetch = ''unzip -p "$downloadedFile" "runtimes/${rid}/native/${file}" > "$out"'';
      sha256 = nugetNativeSums.${file};
    };
  nugetShaderc = {
    id = "silk.net.shaderc.native";
    version = "2.23.0";
  };
  nugetVma = {
    id = "vortice.vulkanmemoryallocator";
    version = "1.9.0";
  };
  vkNative = pkgs.linkFarm "cx-vk-native-linux-x64" {
    "libshaderc_shared.so" = nugetNative nugetShaderc "linux-x64" "libshaderc_shared.so";
    "libvma.so" = nugetNative nugetVma "linux-x64" "libvma.so";
  };
  vkNativeWin = pkgs.linkFarm "cx-vk-native-win-x64" {
    "shaderc_shared.dll" = nugetNative nugetShaderc "win-x64" "shaderc_shared.dll";
    "vma.dll" = nugetNative nugetVma "win-x64" "vma.dll";
  };

  # build-win.sh's Windows 10 SDK and MSVC libraries, fetched from Microsoft by xwin and pinned by hash.
  # Building it accepts Microsoft's licence for whoever builds it, so it stays out of the binary cache.
  winSdkVersion = "10.0.19041";
  winMsvcVersion = "14.44.17.14";
  winsdk = pkgs.stdenvNoCC.mkDerivation {
    name = "cx-winsdk-${winSdkVersion}-msvc-${winMsvcVersion}";
    nativeBuildInputs = [ pkgs.xwin ];
    SSL_CERT_FILE = "${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt";
    buildCommand = ''
      xwin --accept-license --cache-dir "$TMPDIR/xwin" --arch x86_64 --manifest-version 17 \
        --sdk-version ${winSdkVersion} --crt-version ${winMsvcVersion} \
        splat --copy --use-winsysroot-style --preserve-ms-arch-notation --output "$out"
    '';
    outputHashMode = "recursive";
    outputHashAlgo = "sha256";
    outputHash = "sha256-fA6dZyonH/Yydb1r9nFjhcTbSMICFTMLDjStI8/2vkc=";
  };

  shellEnv = {
    OPENAL_LIB = "${openal}/lib/libopenal.so.1";
    # run-demo.sh's host: cx_managed.so opens libicu by name, as the release build does, and NixOS has none.
    ICU_LIB = "${pkgs.icu}/lib";
    DOTNET_ROOT = "${pkgs.dotnet-sdk_10}/share/dotnet";
    DOTNET_CLI_TELEMETRY_OPTOUT = "1";
    DOTNET_NOLOGO = "1";
    DOTNET_SKIP_FIRST_TIME_EXPERIENCE = "1";
    RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";
    # tools/cargo-src.sh: cargo reads crates.io sources from here instead of the network.
    CX_CARGO_VENDOR = "${cargoVendor}";
    # build.sh stages libshaderc_shared.so and libvma.so from here when it is set.
    CX_VK_NATIVE = "${vkNative}";
  };

  devShell = shellEnv // {
    packages = [ pythonDev ] ++ ciPackages ++ devPackages ++ vulkanPackages;
    buildInputs = ciLibraries;
    # CX-320: the validation layers are a DEBUGGING tool, never a shipped one -- ADD, so the system
    # loader keeps whatever layers the box already has, and nothing is enabled until a run asks for it
    # (VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation, or the layer named in the instance's own list).
    # The machine's loader loads this nix-built layer fine; only the loader itself has to be the box's.
    VK_ADD_LAYER_PATH = "${pkgs.vulkan-validation-layers}/share/vulkan/explicit_layer.d";
  };

  defaultShell = pkgs.mkShell devShell;
in
assert pinned;
{
  # The pinned package set, for scripts that pull one more tool without a flake.
  inherit pkgs openal winsdk cargoVendor vkNative vkNativeWin;
  # tools/release/sign.sh builds this when osslsigncode is not on PATH, so it runs outside the dev shell.
  inherit (pkgs) osslsigncode nixfmt;

  shell = defaultShell;
  default = defaultShell;

  # check-shaders.py builds rust/cx_shader_check, which loads shaderc from CX_VK_NATIVE.
  gates = pkgs.mkShell {
    packages = gatesPackages ++ [
      pkgs.rustc
      pkgs.cargo
    ];
    inherit (shellEnv) CX_CARGO_VENDOR CX_VK_NATIVE;
  };

  ci = pkgs.mkShell (
    shellEnv
    // {
      packages = [ pythonBase ] ++ ciPackages;
      buildInputs = ciLibraries;
    }
  );

  # The default shell plus the Windows SDK and MSVC tree build-win.sh needs.
  win = pkgs.mkShell (
    devShell
    // {
      # run-proton.sh's Proton when Steam has none installed; on NixOS it runs under the system's steam-run.
      PROTON_GE = "${pkgs.proton-ge-bin.steamcompattool}/proton";
      RUST_WIN_SYSROOT = "${rustWinStd}";
      SDK = "${winsdk}/Windows Kits/10";
      SDKVER = winSdkVersion;
      MSVC = "${winsdk}/VC/Tools/MSVC/${winMsvcVersion}";
      # build-win.sh stages shaderc_shared.dll and vma.dll from here.
      CX_VK_NATIVE_WIN = "${vkNativeWin}";
    }
  );
}
