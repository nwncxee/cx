# Building and running CX


    nix-shell           # default.nix / shell.nix: the pinned toolchain (`direnv allow` opens it automatically; `nix develop -f . ci` is what CI builds in, `nix develop -f . gates` the gate jobs; `tools/update-pins.sh` updates `nix/pins.lock`)
    ./build.sh          # enters `nix develop -f shell.nix` itself where nix exists; sizes the AOT threads to free memory. Else needs: .NET 10 SDK, rustc 1.95 / cargo, clang 21, gcc 15, ld.lld, zlib, cmake, pkg-config, audio headers, glslang
    ./run-demo.sh       # boots the framework in a stub host + proves the rot refusal (no game needed; CX_NO_BUILD=1 skips rebuilding; CI runs it on every PR)
    tools/selfcheck/run.sh --build-only  # fast C# IL compile + analyzers without booting suites
    tools/selfcheck/run.sh  # boots self-checks in a JIT host (CI runs both this and run-demo.sh on every ready PR)
    cargo test --manifest-path rust/Cargo.toml --offline  # Rust unit tests (.cargo/config.toml sets target-dir to build/rust-target; CI also runs Miri over rust/); --offline needs the crates once: `cargo fetch --locked --manifest-path rust/Cargo.toml`
    tools/verify-verus.sh   # Verus deductive proofs over rust/cx_core (Kani runs on demand via kani.yml)
    ./sym.sh [-m] <pat> # search client symbols; -m = mangled (for Install)
    tools/live/run-live.sh  # boots the REAL client headless into a playable area and grades the session
                            # PASS/FAIL + screenshots; nothing reaches the desktop, nothing of the user's
                            # is touched. Runbook + limits: docs/live-harness.md

Per-machine paths -- the game, the decomp dump, the Ghidra project, content corpora, the Windows SDK --
resolve through `tools/paths.py`: the environment, then `local.env` (gitignored; copy `local.env.example`),
then a stock default (your Steam library). `$NWN_DECOMP` and `$GHIDRA_PROJECT` below name those keys. No tracked file names one machine's path; `local-paths.sh` refuses it.

CI runs nothing on a draft pull request: its `changes` job fails first, and marking it ready starts the run.
On a ready one, `tools/ci-changes.sh` maps the changed paths to the jobs they reach: the Linux build for a path
on either of its lists, the Windows build for one on `both`, and neither for any other path (an allowlist, not
"unknown paths build"). CI's build runs `build.sh --no-gates --no-rust-tests`: the rule gates run in `gates` and the Rust
tests in `rust-tests` beside it, and `selfcheck` builds with `--libs-only`, which stops before the managed build. When
`build.sh` or a script it calls reads a new file, add it to `tools/ci-changes.sh`; when `build-win-native.sh` does, put it on `both`.

`build.sh` stages a runtime folder `cx-linux-x64/` (launcher + 2 `.so` + the audio runtime) and a flat zip
of its contents -- the install is "unpack into bin/linux-x86". It refuses to build (exit 3, naming the pid)
while a live process maps a file under this checkout's `cx-linux-x64/`, because restaging that folder swaps
the libraries out from under a running client; a build in another checkout or worktree is fine, each stages
its own folder, so the check is `tools/no-loaded-runtime.sh` and not "is a client running".
Launch the real client:  `NWN_BIN=/path/to/nwmain-linux ./cx-linux-x64/cx-launch`
(Steam: put `"<abs>/cx-launch" %command%` in the game Launch Options.)
A tree whose code fingerprint (`tools/codehash.py`: comments lexed out of C#, Markdown outside `third_party/` left out) matches the staged
build's keeps it after the gates, and `where.sh` calls it CURRENT, so a comment-only commit
skips the AOT publish.
Every report of code work that sits in a worktree or a branch the user has not checked out ends with the output of
`tools/where.sh <checkout>`: its absolute path, whether its `cx-linux-x64/` is the build of that commit
(`build.sh` stamps `BUILT_FROM`), and the exact run command. Rebuild once before reporting when it says `STALE` or `NOT BUILT`.

First build fetches the funchook submodule and its nested diStorm if missing, then builds it. It also fetches AMD's FidelityFX SDK
source (about 200 MB, pinned in `tools/deps.json`) once, for FSR 3.1 and depth of field.

`rust/` takes crates from crates.io (`rust/cx_vk`: ash and a few no_std helpers), pinned with their checksums by
`rust/Cargo.lock`; the repository holds no `vendor/` directory. Every Nix shell but `gates` sets `CX_CARGO_VENDOR` to
a store copy of exactly those crates (`importCargoLock` in `default.nix`, `nix build -f . cargoVendor`), and
`tools/cargo-src.sh`, sourced by every script that runs cargo, turns it into `--config` source replacement plus
`--locked`, so builds stay `--offline`. Without Nix (`build-win-native.sh`, a release runner, Miri) the scripts run
`cargo fetch --locked` first. The renderer's native libraries come the same way: the Nix shells fetch
`libshaderc_shared.so` / `libvma.so` (`CX_VK_NATIVE`, and `shaderc_shared.dll` / `vma.dll` as `CX_VK_NATIVE_WIN`
in `win`) out of their NuGet packages, pinned by `tools/nuget-native.sha256`; without Nix they come from the
`dotnet publish` output, checked against the same digests. That file is where the four libraries' bytes are pinned,
and for VMA it is the only pin: its package is a `PackageDownload`, which `managed/packages.lock.json` does not
record. `build.sh`, `build-win.sh` and `build-win-native.sh` check each library against it as they stage it, and
`default.nix` takes its fetch hashes from it; `tools/selfcheck/run.sh` loads what the IL build dropped without
checking, so a digest is proven by a staged build, not by a self-check run. The two package versions are written
in both `default.nix` and `managed/cx_managed.csproj`, held equal by `tools/gates/vk-native-versions.sh`; a bump
changes both, and the digests.

Local worktrees share a content-addressed build cache in `${XDG_CACHE_HOME:-$HOME/.cache}/cx-build` (`tools/build-cache.sh`) for funchook, xatlas, FidelityFX SDK/shaders/objects, and unchanged Rust builds (`libcx_rs.a`, `libcxrs.so`), and serialize `dotnet` (`csc`/`ilc`), Rust builds and self-check boots across worktrees via host-wide `flock`s (`tools/build-lock.sh`; run `cargo test` as `tools/build-lock.sh rust cargo test ...`) with Workstation GC (`DOTNET_gcServer=0`) so parallel sessions never spin-livelock or race on RAM. Override the cache path with `CX_BUILD_CACHE`, disable it with `CX_BUILD_CACHE=0` (it is off automatically when `CI` is set, so CI keeps `actions/cache` and releases build from scratch), and disable locking with `CX_NO_LOCK=1`.

Every version-bound number (EngineLayout offsets, SymbolMap `At()` RVAs, build keys) lives in
`managed/Framework/Builds/<name>.tsv`, one complete file per supported client build; code
only declares. A new NWN client build = a new file, generated by `tools/update/newbuild.py`;
runbook `docs/update-day.md`. Snapshot each shipped build
(`tools/update/snapshot.sh`) while it is installed -- Steam overwrites it.

Windows leg (#48), cross-built on Linux -- no Windows box involved (dev loop only):

    nix develop -f . win -c ./build-win.sh  # version.dll (the AOT image IS the proxy) + the audio runtime -> cx-windows-x64/
    ./build-win-native.sh  # same, natively under MSVC + Git Bash: what the release workflow ships (#504)
    ./run-proton.sh     # drops them beside bin/win32/nwmain.exe, runs it under Proton (throwaway prefix)

`win` (`nix develop -f . win`) is the default shell plus a pinned Windows 10 SDK + MSVC lib tree (`nix build -f . winsdk`, fetched by xwin). For new hooks or offsets, run `tools/abi/check-win-symbols.py` (<1s) locally; CI's `windows` job builds `build-win-native.sh` on every ready PR, so `build-win.sh` is only needed locally when touching `#if WINDOWS` / `bootstrap_win.c` / Windows linker code, testing under Proton, or explicitly requested. `SDK`/`MSVC` override. Alloy renders on Windows too (#456); its Windows refusal, if any, is `EngineLayout.Require` -- an unresolved offset row anywhere stands it down.
