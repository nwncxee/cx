![NWNCX:EE: Neverwinter Nights: Enhanced Edition Client Extender](images/banner.webp)

# Welcome to NWNCX:EE (CX)

**NWNCX:EE** (**CX**) is a free, open-source, optional add-on for the *Neverwinter Nights: Enhanced Edition* client. It adds a modern Vulkan renderer (**Alloy**), a visual mod manager, spatial 3D audio, camera and interface upgrades, and richer UI building blocks for servers — while leaving you free to play on any existing server, with or without CX installed.

You don't need to know how CX is built to use it. Pick the path that matches what you want to do.

## Choose a path

**I want to play with CX**
:   Start with [What CX Does](getting-started/what-cx-does.md), then follow [Install and Set Up](getting-started/install.md) and [Settings and First Tour](getting-started/settings.md). Also check out the [Area Map & Minimap](getting-started/map.md) and, for spellcasters, [Spellbook, Quickcast & Spell Radial](getting-started/spellbook.md).

**I install mods, build modules, or work with game assets**
:   Start with the [Mod & Asset Manager](assets/mod-manager.md). If you create textures, models, or area atmosphere, continue with [Live Hot-Reload & Manifests](assets/live-hot-reload.md), [Air and Ground Mist](assets/air-and-ground-mist.md), [Fluid Simulation](assets/fluid-simulation.md), [Color Grading (3D LUTs)](assets/color-grading-luts.md), [MTR Additions](assets/mtr-additions.md), and the [PBR & Asset Standard](assets/pbr-asset-standard.md).

**I build server interfaces or manage a server**
:   Start with [Server NUI Primitives](server/nui-primitives.md), then [Using CX From Your Server](server/using-from-your-server.md). From there, jump into [Rich Tooltips](server/rich-tooltips.md), [Model Views & Paperdolls](server/model-views.md), [Area Map & Minimap](server/map-and-minimap.md), [Sky Engine](server/sky-engine.md), or [Server Settings (NWScript)](server/server-settings-nwscript.md).

**I write shaders or graphics mods**
:   Read [Alloy and Vulkan](assets/alloy-and-vulkan.md) and [MTR Additions](assets/mtr-additions.md) first, then move on to [Custom Shaders](shaders/index.md).

**I want to contribute to CX itself**
:   Head to the [Technical Reference & Glossary](reference/index.md) for links to the repository architecture, build guide, and protocol specs.

## How this wiki is organized

Pages flow in reading order from player setup through asset creation, server scripting, and shader development. Technical pages open with a short note on what helps to know first, keep working NWScript/JSON/GLSL examples close to the task that needs them, and link out to the repository's formal specs when you need every edge case.

!!! tip "Downloads and release notes"
    For the latest build and download-verification steps, always check the [official releases page](https://github.com/nwncxee/cx/releases) and the [project README](https://github.com/nwncxee/cx#readme).
