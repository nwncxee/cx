# Technical Reference & Glossary

This page maps out the deeper repository specifications, contributor guides, external learning resources, and key terms used across CX.

## Project documentation (in the repository)

| Document | What it covers |
| --- | --- |
| [README & Releases](https://github.com/nwncxee/cx#readme) | Feature overview, install steps, signature verification, and [latest release downloads](https://github.com/nwncxee/cx/releases) |
| [Architecture (`ARCHITECTURE.md`)](https://github.com/nwncxee/cx/blob/main/ARCHITECTURE.md) | Load path, services, tuning knobs (`Knob<T>`), Alloy/Vulkan overview, and client-only design |
| [Building CX (`BUILDING.md`)](https://github.com/nwncxee/cx/blob/main/BUILDING.md) | Toolchain, Nix setup, Linux and Windows cross-builds for contributors |
| [Contributing (`CONTRIBUTING.md`)](https://github.com/nwncxee/cx/blob/main/CONTRIBUTING.md) | Contribution workflow, standards, proof requirements, and PR guidelines |
| [Architecture Decision Records (`docs/adr/`)](https://github.com/nwncxee/cx/tree/main/docs/adr) | Numbered records of lasting architectural and design decisions |
| [UI Policy Contract (`docs/ui-policy-contract.md`)](https://github.com/nwncxee/cx/blob/main/docs/ui-policy-contract.md) | Exact capability numbers, `PolicySet`, `cx_policy`, cards, model views, and component properties |
| [Hotkeys Server Contract (`docs/hotkeys-server-contract.md`)](https://github.com/nwncxee/cx/blob/main/docs/hotkeys-server-contract.md) | Wire protocol and per-server consent token model for server-driven hotkeys (`0x36/0x40`–`0x46`) |
| [Shader Overrides (`docs/shader-overrides.md`)](https://github.com/nwncxee/cx/blob/main/docs/shader-overrides.md) | Full list of overridable Alloy stages and the contracts replacements must satisfy |
| [Live Harness (`docs/live-harness.md`)](https://github.com/nwncxee/cx/blob/main/docs/live-harness.md) | Running local real-client UI showcases and tests without a dedicated server |

Looking for `.mtr` parameters, area variables, or available settings? See [MTR Additions](../assets/mtr-additions.md), [Holdable Settings Reference](../server/holdable-settings.md), and [Settings and First Tour](../getting-started/settings.md) (or run `/knobs` in-game for the live list of every declared setting).

## Helpful external references

- **NWN Lexicon — [NUI Functions](https://nwnlexicon.com/index.php/Category:NUI_Functions) & [NuiCreate](https://nwnlexicon.com/index.php/NuiCreate):** Standard NWScript NUI building blocks.
- **[Anvil Documentation](https://github.com/nwn-dotnet/Anvil):** C# server scripting framework (only needed for the optional Anvil policy path).
- **[Khronos Vulkan Guide](https://docs.vulkan.org/guide/latest/index.html):** Modern Vulkan concepts for graphics programmers.
- **[Khronos glTF PBR Overview](https://www.khronos.org/gltf/pbr):** Visual introduction to metallic/roughness physically based materials.
- **[Steam Audio Documentation](https://valvesoftware.github.io/steam-audio/):** Background on HRTF and geometry-traced spatial audio.

## Quick glossary

Alloy
: CX's optional Vulkan renderer.

Builder intent
: The part of an area's authored lighting Alloy preserves regardless of shading model: a light reaches what the builder made it reach, and what the builder left dark stays dark.

Capability (`cx_cap_*`)
: A versioned device property reported by CX at login so servers can check what features a client supports before using them.

GLSL
: The shading language used to write NWN and Alloy shader source files.

JSON
: Structured text format used by NWN's NUI windows and CX card/policy definitions.

Knob
: CX's name for a registered configuration setting (visible in `/settings`, saved in `cx.cfg`, and inspectable via `/knobs`).

MTR / Material
: A `.mtr` file describing how a surface responds to lighting and weather without writing shader code.

NUI
: Neverwinter Nights' built-in system for server-driven user interface windows.

Paperdoll
: A character preview panel; in CX, rendered as a live animated 3D model view.

Policy (`PolicySet` / `cx_policy`)
: A temporary session-scoped setting pushed by a server (never overwrites the player's `cx.cfg`).

Resref
: NWN's short resource filename (without extension, up to 16 characters).

Shader dump
: The embedded Alloy GLSL stages written out as editable `.shd` files into `cx_shader_dump/` by `/alloy shaderdump` (or `alloy.dumpshaders=1`), serving as the starting point for overrides.

Shader override
: A `cx_*.shd` file placed in `override/`, `development/`, a `.hak`, or NWSync that replaces one of Alloy's embedded stages at load; invalid overrides fall back cleanly with a log line.

SPIR-V
: Compiled binary shader representation executed by Vulkan; Alloy compiles GLSL to SPIR-V at runtime.

Stand down
: A feature whose required symbols, offsets, or device checks fail disables itself cleanly as a unit and runs vanilla, logging the reason rather than running half-live.

Vulkan
: The modern graphics API powering Alloy.
