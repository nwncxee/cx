# Custom Shaders

!!! info "Good to know first"
    Comfortable with GLSL and graphics pipelines. Read [Alloy and Vulkan](../assets/alloy-and-vulkan.md) and [MTR Additions](../assets/mtr-additions.md) first — many surface and weather tweaks can be done in a `.mtr` file with zero shader code.

CX draws the game through **Alloy**, its **Vulkan** renderer. Alloy's own shaders are written in **GLSL 4.60** and compiled to **SPIR-V** at runtime, whereas NWN:EE's stock renderer uses **OpenGL 3.3 (GLSL 330)** and a different rendering architecture.

## How Alloy handles stock shaders

Because the stock renderer and Alloy follow different rendering principles (such as deferred/clustered HDR lighting and Alloy's own pipeline layout versus NWN:EE's classic forward shading), stock `.shd` files cannot simply be fed to Vulkan as-is. Alloy handles them in two distinct ways:

- **Content shaders are translated automatically:** Shaders attached to game content — `.mtr` material pairs (`customShaderVS` / `customShaderFS`), sky shaders, and post-processing forks (`fsfbpostpr.shd`) — are read and **translated** by Alloy at runtime. Alloy remaps their engine uniforms, `inc_standard` includes, and `ApplyStandardShader()` hooks into GLSL 4.60 / SPIR-V so they fit Alloy's shading and lighting model.
- **Stock pipeline overrides are ignored:** Mods that replace NWN:EE's own built-in OpenGL 3.3 pipeline shaders (such as Workshop lighting or renderer packs) have no effect under Alloy, because Alloy does not execute those stock pipeline stages. To modify Alloy's built-in stages directly, see [Replacing Alloy's Shaders](replacing-alloy-shaders.md).

!!! tip "Found a shader that doesn't translate?"
    Content shader translation covers the vast majority of community shaders, but unusual GLSL 3.3 patterns or custom tricks can occasionally hit a gap. When Alloy cannot translate a shader, it logs the exact reason in `cx.log` (`NOT RUN`) and falls back to a safe default instead of breaking the frame. If one of your module's shaders fails or looks wrong, [open a GitHub issue](https://github.com/nwncxee/cx/issues) with the `.shd`/`.mtr` files and `cx.log` — translation gaps are usually quick to fix once reported.

## Three ways to customize shaders

1. **Keep using your stock content shaders (this page):** Material pairs (`customShaderVS` / `customShaderFS`), sky shaders, and post-chain forks (`fsfbpostpr.shd`) written for stock NWN are translated and run under Alloy automatically.
2. **Ship a CX-native version ([Native Shaders & Shims](native-shaders.md)):** Place `cx_<name>.shd` beside `<name>.shd`. CX runs the native shader (with persistent GPU images, compute passes, and HDR light), while stock clients quietly load your original shader unchanged.
3. **Replace Alloy's own stages ([Replacing Alloy's Shaders](replacing-alloy-shaders.md)):** Dump Alloy's built-in lighting, water, grass, shadow, bloom, or tone-mapping stages with `/alloy shaderdump` and ship modified `.shd` overrides.

## Setup & iteration workflow

Before editing shaders, turn on **Enable chat commands** (`general.commands`) in `/settings` → **General** so you can run `/alloy` diagnostic commands. `cx.log` is always written automatically in your NWN `logs` folder — no setting is needed to enable it.

**Where to put files:**

- **Shipping to players:** Package `.shd` files in a `.hak` or over NWSync just like on the stock client.
- **Fast iteration without restarting:** Place shaders in `<UserDir>/development/` or a linked git folder in `/mods`, turn on **Watch Dev Folders for Live Reload** (or press **Reload Dev Now** / type `/mods reload`), and Alloy recompiles `.shd` edits live inside a running module. See [Live Hot-Reload & Manifests](../assets/live-hot-reload.md).
- **Single-player quick test:** `override/` works locally (on servers, server HAKs take precedence over `override/`). Without Dev hot-reload, restart the client after editing a shader.

!!! tip "Least invasive change first"
    1. Check whether a [`.mtr` parameter](../assets/mtr-additions.md) already covers what you want.
    2. Identify the shader source and resref (`<= 16` characters).
    3. Make one small change in a known test scene and keep the original handy so you can revert or compare cleanly.

## Stock shaders under Alloy

### Material shaders (`customShaderVS` / `customShaderFS`)

Any `.mtr` naming both `customShaderVS` and `customShaderFS` compiles its own programs in the background the first time a mesh using that material draws (and caches the compiled result). While compiling, the mesh draws with Alloy's standard lit shader.

- **Vertex half:** Runs after Alloy's own vertex setup. Outputs (`gl_Position`, `vPosWorld`, `vPosView`, `vVertexNormal`, etc.) start pre-populated with Alloy's values — leave untouched ones alone and modify only what you need. Animated geometry (like swaying foliage) also updates its own shadow.
- **Fragment half:** Starts with Alloy's standard inputs already loaded (`FragmentColor`, `vFragmentNormal`, `fSpecularity`, `fRoughness`, `fMetallicness`, `SpecularColor`). Your call to `ApplyStandardShader()` splits the shader into two phases:
    - **Before `ApplyStandardShader()`:** Shapes surface color, normal, and material properties.
    - **After `ApplyStandardShader()`:** Runs on the lit color in display space, just like on the stock client.
    - **Your own copy of `ApplyStandardShader()`:** If your shader calls `ComputeLighting()` itself, Alloy lights it at that call. Light you add straight afterwards (a glow, for example) is treated as self-illumination and stays in the faster deferred path. Any other change to the lit color draws in the forward path.
    - **Neither call:** Your shader lights itself and Alloy draws its output as-is.

Shaders that run code after `ApplyStandardShader()`, or read per-light arrays (`numLights`, `lightPosition`, `lightColor`), automatically draw in Alloy's forward path. The alpha left in `FragmentColor` controls coverage.

**What your shader can read:** Standard engine varyings, `texUnit0`–`texUnit10` with `textureNBound` flags, noise texture, environment cube, material/fog/camera/player/wind uniforms, module calendar, per-light arrays, scriptable uniforms (`scriptableInt1`, `scriptableVec1`, etc.), and stock helper functions. `CX_ALLOY` is defined, so `#ifdef CX_ALLOY` compiles only under Alloy.

**Parameters:** Uniforms read matching case-sensitive `parameter` lines from the `.mtr` (up to **1024 parameters** per shader pair):

- 1 value → `float`; 2–4 values → `vec4`; `parameter int` → `int`.
- `vec2` and `vec3` are not fed (matching stock NWN), keeping their GLSL defaults.
- `SetMaterialShaderUniformInt` and `SetMaterialShaderUniformVec4` override parameters per object at runtime.

**Differences from the stock client:**

- Meshes with authored UV sets `1`–`3` (`tverts1`–`tverts3`) pass them through `vTcIn1`–`vTcIn3`; meshes without extra UV sets read `(0, 0)`, matching vanilla GL's disabled-attribute default.
- Stock noise and hash helpers (`NoiseSimplex2D`, `Random`, etc.) behave equivalently but return different values unless you include the engine's own file for them.
- The vertex half can sample `texUnit0`–`texUnit10`; the noise texture and environment cube are fragment-only.

**Checking translation in `cx.log`:**

- `grep "mtr shader:" cx.log` — lists every material shader pair and what Alloy did with it.
- `grep "Alloy content pair" cx.log` — shows which halves ran and any approximations; pairs that couldn't run are marked `NOT RUN` with the reason.

### Sky shaders

A sky material's `customShaderFS` runs whole as written for stock NWN: standard engine inputs in, display-space color out through `gl_FragColor`.

### Spell targeting and area markers

A server's own `inc_target.shd` runs in Alloy's lit shaders, on the ground, creatures and grass, just like on the stock client. Area markers drawn from it with scriptable uniforms (such as the red danger zones of a boss attack) show up under Alloy too. The file may include `inc_framebuffer`, but it cannot call its functions: Alloy has no finished frame to read at that point. If the file doesn't compile, `cx.log` says `the server's inc_target.shd does not compile` and Alloy draws its own targeting shape instead.

### The post-processing chain

A fork of `fsfbpostpr.shd` (or `inc_postpr.shd`) runs whole in display space, so post-process effects driven by scriptable uniforms (such as ground spell indicators) keep working under Alloy too. It can read every value the game's `inc_common.shd` and `inc_uniforms.shd` give a post shader. If it doesn't compile, `cx.log` says `the fbpost stage did not build` with the compiler's error above it, and none of its effects draw.

Next: add persistent GPU images, compute passes, and HDR lighting with [Native Shaders & Shims](native-shaders.md).
