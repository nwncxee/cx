# Technical Reference & Glossary

This page maps out the deeper repository specifications, contributor guides, external learning resources, and key terms used across CX.

## Project documentation (in the repository)

| Document | What it covers |
| --- | --- |
| [README & Releases](https://github.com/nwncxee/cx#readme) | Feature overview, install steps, signature verification, and [latest release downloads](https://github.com/nwncxee/cx/releases) |
| [Architecture (`ARCHITECTURE.md`)](https://github.com/nwncxee/cx/blob/main/ARCHITECTURE.md) | How the client extender boots, hooks engine functions, manages Alloy/Vulkan, and structures services |
| [Building CX (`BUILDING.md`)](https://github.com/nwncxee/cx/blob/main/BUILDING.md) | Toolchain, Nix setup, Linux and Windows cross-builds for contributors |
| [Design (`DESIGN.md`)](https://github.com/nwncxee/cx/blob/main/DESIGN.md) | Client-only design rules and unified `Knob<T>` settings architecture |
| [Codebase Glossary (`GLOSSARY.md`)](https://github.com/nwncxee/cx/blob/main/GLOSSARY.md) | Detailed internal codebase terminology |
| [UI Policy Contract (`docs/ui-policy-contract.md`)](https://github.com/nwncxee/cx/blob/main/docs/ui-policy-contract.md) | Exact capability numbers, `PolicySet`, `cx_policy`, cards, model views, and component properties |
| [Area Settings (`docs/area-settings.md`)](https://github.com/nwncxee/cx/blob/main/docs/area-settings.md) | Per-area local variables, place detection rules, `cx_airplace.2da`, and the Moonglow Toolset plugin |
| [Materials Spec (`docs/spec/materials.md`)](https://github.com/nwncxee/cx/blob/main/docs/spec/materials.md) | Complete `.mtr` parameter rules, PBR channel packing, and texture slot interactions |
| [Unified Settings Spec (`docs/spec/unified-settings.md`)](https://github.com/nwncxee/cx/blob/main/docs/spec/unified-settings.md) | Complete census of every configuration knob |
| [Shader Overrides (`docs/shader-overrides.md`)](https://github.com/nwncxee/cx/blob/main/docs/shader-overrides.md) | Full list of overridable Alloy stages and the contracts replacements must satisfy |
| [Live Harness (`docs/live-harness.md`)](https://github.com/nwncxee/cx/blob/main/docs/live-harness.md) | Running local real-client UI showcases and tests without a dedicated server |

## Helpful external references

- **NWN Lexicon — [NUI Functions](https://nwnlexicon.com/index.php/Category:NUI_Functions) & [NuiCreate](https://nwnlexicon.com/index.php/NuiCreate):** Standard NWScript NUI building blocks.
- **[Anvil Documentation](https://github.com/nwn-dotnet/Anvil):** C# server scripting framework (only needed for the optional Anvil policy path).
- **[Khronos Vulkan Guide](https://docs.vulkan.org/guide/latest/index.html):** Modern Vulkan concepts for graphics programmers.
- **[Khronos glTF PBR Overview](https://www.khronos.org/gltf/pbr):** Visual introduction to metallic/roughness physically based materials.
- **[Steam Audio Documentation](https://valvesoftware.github.io/steam-audio/):** Background on HRTF and geometry-traced spatial audio.

## Quick glossary

Alloy
: CX's optional Vulkan renderer.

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

SPIR-V
: Compiled binary shader representation executed by Vulkan; Alloy compiles GLSL to SPIR-V at runtime.

Vulkan
: The modern graphics API powering Alloy.
