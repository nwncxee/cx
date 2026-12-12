# Alloy and Vulkan

!!! info "Good to know first"
    No graphics programming background is needed here — just knowing that a **renderer** is the part of the software that draws the 3D world on your screen.

**Alloy** is CX's optional **Vulkan** renderer. When Alloy is turned on, it draws the game world through its own modern rendering pipeline instead of NWN:EE's original OpenGL renderer.

## What Alloy adds

Alloy brings modern lighting, atmosphere, and GPU performance improvements to existing NWN areas and modules:

- **Lighting & shadows:** Real-time shadows, physically based material response, HDR rendering, and bloom.
- **Atmosphere & weather:** Volumetric fog, per-area air effects and ground mist, GPU fluid water simulation, improved wind physics, rain/snow that visibly wets or covers exposed surfaces, and creature footprints on snow, sand, dirt, and mud.
- **World & performance:** Denser grass, GPU texture streaming, and lower CPU draw overhead.
- **Server UI extras:** Custom NUI window backgrounds/fades and custom lighting inside 3D model views.

## Alloy vs. the classic renderer

Under the hood, NWN:EE's engine still runs its normal game logic while Alloy is active — CX simply intercepts the engine's OpenGL draw calls and renders the scene through Vulkan instead, with no OpenGL context needed.

If you switch Alloy off (or if your GPU/driver cannot initialize Vulkan), CX cleanly falls back to the game's original OpenGL renderer. You still keep CX's mod manager, Steam Audio, camera options, and interface features, while Alloy-only graphics features step aside.

## Three layers to keep separate

When you start customizing how areas, armor, or spells look, it helps to separate three terms that often get mixed together:

| Layer | What it is | When you touch it |
| --- | --- | --- |
| **Material (`.mtr`)** | A text file describing how a surface responds to light, weather, and footprints (metalness, roughness, sheen, rain/snow opt-outs, `CxFootprints`). | **Start here** for surface look, PBR tuning, weather behavior, or footprint overrides. No code required. |
| **Shader (`.shd` / GLSL)** | A small GPU program that computes geometry, lighting, or post-processing. | Only when a `.mtr` property can't achieve the effect you want. |
| **Vulkan & SPIR-V** | The graphics API Alloy runs on (**Vulkan**) and the compiled shader bytecode (**SPIR-V**) it executes. | Handled automatically by CX — you still write shader source in GLSL, and Alloy compiles it to SPIR-V at runtime. |

!!! note "How stock OpenGL 3.3 shaders work under Alloy"
    NWN:EE's stock renderer uses **OpenGL 3.3** and its own classic shading model, while Alloy runs on **Vulkan** using a different HDR rendering pipeline (compiling **GLSL 4.60** to **SPIR-V** at runtime).

    - **Stock content shaders** (`.mtr` material shaders, sky shaders, and post-chain forks) are **translated** by Alloy into its own pipeline automatically. If a specific module shader hits a translation gap, reporting it with `cx.log` lets it be fixed quickly.
    - **Stock pipeline overrides** (Workshop shader packs that replace NWN:EE's built-in OpenGL stages) are skipped under Alloy, since those stages don't exist in Alloy's pipeline.

    See [Custom Shaders](../shaders/index.md#how-alloy-handles-stock-shaders) for full details.

## Where to go next

- Want to see one of Alloy's flagship atmosphere features in action? Read [Air and Ground Mist](air-and-ground-mist.md) or [Fluid Simulation](fluid-simulation.md).
- Want to tune how armor, stone, water, or cloth react to light and weather? Read [MTR Additions](mtr-additions.md).
- Ready to write custom GPU effects? Jump to [Custom Shaders](../shaders/index.md).
