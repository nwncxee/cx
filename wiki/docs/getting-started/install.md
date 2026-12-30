# Install and Set Up

!!! info "Good to know first"
    You only need to know where your *Neverwinter Nights: Enhanced Edition* installation folder lives.

Download the zip for your operating system from the [official CX releases page](https://github.com/nwncxee/cx/releases/latest). Avoid repackaged archives from third-party sites — GitHub builds every official release directly from tagged source and signs its checksums.

## Installation

=== "Windows"

    1. Open the folder containing `nwmain.exe`:
        - **Steam:** `<Steam>\steamapps\common\Neverwinter Nights\bin\win32\`
        - **GOG:** `<GOG Games>\Neverwinter Nights Enhanced Edition\bin\win32\`
    2. Extract `cx-windows-x64-<version>.zip` into that folder.
    3. Start the game normally. No launch options are needed.

    !!! note "Windows Defender false positives"
        Windows Defender occasionally quarantines `version.dll`. That is a false positive — add `version.dll` to Defender's exclusions if it gets flagged.

    **To uninstall:** Delete `version.dll`, `cx_openal.dll`, `phonon.dll`, `shaderc_shared.dll`, and `vma.dll` from `bin\win32\`. Check the [README](https://github.com/nwncxee/cx#windows) if you are on a newer release with an updated file list.

=== "Linux"

    1. Open the folder containing `nwmain-linux` (in Steam: right-click *Neverwinter Nights* → **Manage** → **Browse local files**, then open `bin/linux-x86/`).
    2. Extract `cx-linux-x64-<version>.zip` into `bin/linux-x86/`.
    3. Configure how you launch the game:
        - **Steam:** Right-click *Neverwinter Nights* → **Properties** → **General** → **Launch Options**, and enter:

            ```sh
            ./cx-launch %command%
            ```

        - **Non-Steam:** Run `./cx-launch` directly from `bin/linux-x86/`.

    **To uninstall:** Clear the Steam launch option (or stop using `./cx-launch`).

=== "macOS"

    macOS is not currently supported.

## Check that CX started

When the game reaches the main menu, look for a line of CX credits in the **upper-left corner**. The first time, a window also asks [how much CX should change](first-launch.md). You can open the settings panel by clicking the **gear icon** in the lower-left corner of the main menu or by typing `/settings` in chat once in-game.

If CX didn't load, check `cx.log` in your NWN `logs` folder (next to `nwn.ini`) and see the [troubleshooting and bug-report section](https://github.com/nwncxee/cx#reporting-a-problem) of the README.

## Verifying a download

Every official release ships `SHA256SUMS` and `SHA256SUMS.sig`, signed with the maintainer's key. You can also verify GitHub build attestations (for Linux zips) and the Windows Authenticode signature on `version.dll`. For the exact verification commands, see [Checking a download is genuine](https://github.com/nwncxee/cx#checking-a-download-is-genuine) in the README.

## Two separate choices to keep in mind

- **CX** is the client extender as a whole.
- **Alloy** is CX's optional Vulkan renderer.

Turning Alloy off does not uninstall CX — you keep the mod manager, audio, camera, and interface features, while the game falls back to its classic renderer. If a visual feature (like volumetric fog, Air, or custom NUI backgrounds) doesn't appear, check first whether Alloy is enabled.

Next up: [First Launch: Choosing a Setup](first-launch.md).
