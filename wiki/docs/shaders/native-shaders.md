# Native Shaders & Shims

!!! info "Good to know first"
    Read [Custom Shaders](index.md) first. Native shaders are written in GLSL 4.60 (compiled to SPIR-V by Alloy).

A **native shader** is a CX-specific companion to one of your stock shaders. Name it `cx_` plus the stock shader's resref (for example `cx_puddle_fs.shd` beside `puddle_fs.shd`).

- **CX players** automatically run the `cx_` version.
- **Stock clients** never look for `cx_` files and keep running your original shader unchanged.
- **Length limit:** NWN resrefs max out at **16 characters** including `cx_`, so the stock shader's name can be at most **13 characters**.

| Stock shader | Native companion | Behavior |
| --- | --- | --- |
| Either half of a `.mtr` pair | `cx_<vs>` or `cx_<fs>` | Any half without a `cx_` file runs its stock version normally. |
| Sky material `customShaderFS` | `cx_<fs>` | Outputs **linear HDR light** instead of clamped display color (so a sun at `40.0` blooms naturally). |
| Post chain (`fsfbpostpr`) | `cx_fsfbpostpr` | Runs in display space like the stock post chain. |

Native shaders are compiled with `CX_NATIVE` defined. On top of everything stock shaders can do, a native shader can declare `#pragma cx_*` directives at the top of the file to:

- Allocate persistent **GPU images** (`tex2d`, `tex3d`, or viewport-sized `view`) kept across frames.
- Run **compute passes** once at creation or every frame before drawing.
- Supply an area **fog horizon color** (`cx_fog`) or a full-frame HDR **overlay** (`cx_overlay`).

## Example: Rain on a puddle

A compute pass simulates ripples in a `128 × 128` texture each frame, and the fragment shader tilts the water normal using that height field. Stock clients see the same puddle, flat.

**Material (`.mtr`):**

```text
customshaderVS puddle_vs
customshaderFS puddle_fs
texture0 my_puddle_texture
parameter float vTint 0.55 0.60 0.65 1.0
```

**Stock shaders (`puddle_vs.shd` and `puddle_fs.shd`):**

```glsl
// puddle_vs.shd
#define SHADER_TYPE 1
#include "inc_standard"

void main()
{
    ApplyStandardShader();
}
```

```glsl
// puddle_fs.shd
#define SHADER_TYPE 2
#define LIGHTING 1
#include "inc_standard"

uniform vec4 vTint;

void main()
{
    FragmentColor = vec4(1.0);
    SetupStandardShaderInputs();
    FragmentColor.rgb *= vTint.rgb;
    ApplyStandardShader();
    gl_FragColor = FragmentColor;
}
```

**Native companion (`cx_puddle_fs.shd`):**

```glsl
// cx_puddle_fs.shd
#pragma cx_image waves tex2d 128 128 rg16f history
#pragma cx_pass frame puddle_rain waves

#define SHADER_TYPE 2
#define LIGHTING 1
#include "inc_standard"

uniform vec4 vTint;
uniform sampler2D waves;    // bound automatically by name

void main()
{
    FragmentColor = vec4(1.0);
    SetupStandardShaderInputs();

    // Tile the simulation across 2 x 2 metres of world space.
    vec2 uv = vPosWorld.xy * 0.5;
    vec2 t = 1.0 / vec2(textureSize(waves, 0));
    float dx = texture(waves, uv + vec2(t.x, 0.0)).r - texture(waves, uv - vec2(t.x, 0.0)).r;
    float dy = texture(waves, uv + vec2(0.0, t.y)).r - texture(waves, uv - vec2(0.0, t.y)).r;
    vFragmentNormal = normalize(vFragmentNormal - vec3(dx, dy, 0.0) * 2.0);

    FragmentColor.rgb *= vTint.rgb;
    ApplyStandardShader();
    gl_FragColor = FragmentColor;
}
```

**Compute pass (`puddle_rain.shd`):**

```glsl
// puddle_rain.shd: r = current height, g = previous frame's height.
layout(local_size_x = 8, local_size_y = 8) in;

layout(rg16f) uniform writeonly image2D waves;   // this frame (write)
uniform sampler2D waves_prev;                    // last frame (read)
uniform int cxFrame;
uniform int cxFresh;

float HeightAt(ivec2 p, ivec2 size)
{
    return texelFetch(waves_prev, (p + size) % size, 0).r;
}

void main()
{
    ivec2 p = ivec2(gl_GlobalInvocationID.xy);
    ivec2 size = imageSize(waves);
    if (any(greaterThanEqual(p, size)))
        return;

    // A freshly created image holds zeros: start with calm water.
    if (cxFresh != 0)
    {
        imageStore(waves, p, vec4(0.0));
        return;
    }

    vec2 last = texelFetch(waves_prev, p, 0).rg;
    float around = HeightAt(p + ivec2(1, 0), size) + HeightAt(p - ivec2(1, 0), size)
                 + HeightAt(p + ivec2(0, 1), size) + HeightAt(p - ivec2(0, 1), size);
    float h = (around * 0.5 - last.g) * 0.985;

    // Drop a raindrop every 4th frame at a pseudo-random texel.
    if ((cxFrame & 3) == 0)
    {
        uvec2 r = uvec2(uint(cxFrame) * 747796405u + 2891336453u,
                        uint(cxFrame) * 2654435761u + 1013904223u);
        ivec2 drop = ivec2((r >> 8u) % uvec2(size));
        if (distance(vec2(p), vec2(drop)) < 1.5)
            h -= 0.6;
    }
    imageStore(waves, p, vec4(h, last.r, 0.0, 0.0));
}
```

Ship all four `.shd` files. `history` allocates a ping-pong copy exposed as `waves_prev`, `cx_pass frame` dispatches `puddle_rain.shd` across `waves` before anything draws, and every shader finds `waves` purely by uniform name. *(A production effect would also scale its step by frame delta time so ripple speed is frame-rate independent.)*

## Native shims: replace only one function

For large shaders, duplicating the entire file into `cx_<name>.shd` creates two copies to maintain. Instead, write a **shim** that `#include`s the stock shader and overrides just one function:

**Stock shader (`puddle_fs.shd`) with a hook:**

```glsl
#define SHADER_TYPE 2
#define LIGHTING 1
#include "inc_standard"

uniform vec4 vTint;

#ifdef PUDDLE_SURFACE_ELSEWHERE
vec3 PuddleNormal(vec3 n);
#else
vec3 PuddleNormal(vec3 n)
{
    float t = float(worldtimerTimeOfDay) * 0.001;
    vec2 p = vPosWorld.xy;
    vec2 slope = 0.03 * vec2(cos(p.x * 3.0 + t * 1.7), cos(p.y * 2.3 - t * 1.3));
    return normalize(n - vec3(slope, 0.0));
}
#endif

void main()
{
    FragmentColor = vec4(1.0);
    SetupStandardShaderInputs();
    vFragmentNormal = PuddleNormal(vFragmentNormal);
    FragmentColor.rgb *= vTint.rgb;
    ApplyStandardShader();
    gl_FragColor = FragmentColor;
}
```

**Shim (`cx_puddle_fs.shd`):**

```glsl
#pragma cx_image waves tex2d 128 128 rg16f history
#pragma cx_pass frame puddle_rain waves

#define PUDDLE_SURFACE_ELSEWHERE
#include "puddle_fs"

uniform sampler2D waves;

vec3 PuddleNormal(vec3 n)
{
    vec2 uv = vPosWorld.xy * 0.5;
    vec2 t = 1.0 / vec2(textureSize(waves, 0));
    float dx = texture(waves, uv + vec2(t.x, 0.0)).r - texture(waves, uv - vec2(t.x, 0.0)).r;
    float dy = texture(waves, uv + vec2(0.0, t.y)).r - texture(waves, uv - vec2(0.0, t.y)).r;
    return normalize(n - vec3(dx, dy, 0.0) * 2.0);
}
```

Rules for shims:

- Define your guard macro *before* `#include`ing the stock shader, and write the replacement function *after* it (everything the stock file declares is then in scope).
- Do **not** add a second `main()` — the included stock `main()` runs and calls your replacement.
- Put `#pragma cx_*` lines directly in the `cx_` shim file (pragmas inside `#include`d files are ignored).
- Under CX, the combined file compiles as GLSL 4.60 (translated to SPIR-V for Vulkan), while stock clients compile only your untouched stock shader.
- For tiny one-line tweaks, the stock shader can check `#ifdef CX_NATIVE` directly.

**Sky shim note:** Because a native sky returns linear HDR light while a stock sky ends in display color, convert at the end of the stock `main()` before adding HDR elements like a sun:

```glsl
#ifdef CX_NATIVE
    gl_FragColor.rgb = pow(clamp(gl_FragColor.rgb, 0.0, 1.0), vec3(2.2));
#endif
```

## `#pragma cx_*` reference

```glsl
#pragma cx_image   <name> tex2d <width> <height> <format> [flags]
#pragma cx_image   <name> tex3d <width> <height> <depth> <format> [flags]
#pragma cx_image   <name> view <divisor> <format> [flags]
#pragma cx_pass    once|frame|probe <pass resref> <image>
#pragma cx_fog     <image> <x> <y>
#pragma cx_overlay <image>
#pragma cx_shade   <image>
```

- Separate every token with spaces (write `128 128`, never `128x128`).
- Pragmas are parsed only from the native shader's own text, not included files.
- `<name>`: uniform name up to 31 characters, must not start with `gl_`.
- `view <divisor>`: scales with the viewport (`divisor` `1`–`8`, rounded up).
- **Formats:** `rgba8`, `rgba16f`, `rgba32f`, `rg16f`, `rg8`, `r16f`, `r32f`, `r8`, `r11f_g11f_b10f`.
- **Pass timing:** `once` runs whenever images are created (including window resizes, module changes, or device resets). `frame` runs at the start of every frame the shader is active, in declaration order. `probe` runs only just before the area's reflections are captured, for an image that only the capture reads.

| Image flag | Behavior |
| --- | --- |
| `history` | Allocates a second copy holding last frame's contents, readable as `<name>_prev`. Requires a `frame` pass writing the image. |
| `mips` | Generates a full mipmap chain, rebuilt after every pass that writes the image. |
| `clamp` | Clamps UV sampling at edges (`tex2d`/`tex3d` repeat by default; `view` always clamps). |

### Reading & writing images

Declare a uniform matching the image's name:

- **`sampler2D` / `sampler3D`** — reads with linear filtering (and mips if enabled) across material halves, compute passes, shadows, and reflections.
- **`image2D` / `image3D`** — reads/writes texels via `imageLoad` / `imageStore` (matching the pragma's `layout(...)` format). Up to **6** per drawing shader and **8** per compute pass.
- Fragment shaders can also write to images (combine with `layout(early_fragment_tests) in;` to record visible pixels — useful for checking whether a roof hides the sun before drawing a lens flare on the next frame).

### Built-in frame uniforms

Declare only the ones you use (stock clients leave them at `0`):

| Uniform | Value |
| --- | --- |
| `int cxFrame` | Frame counter incremented by 1 every frame |
| `int cxMain` | `1` in the main player view; `0` in reflections or the environment cube |
| `int cxFresh` | `1` when images have no valid prior frame (just created, or shader wasn't drawn last frame) |
| `mat4 cxInvVp` | Clip-to-world matrix for the main view, without TAA jitter |
| `mat4 cxPrevVp` | Previous frame's world-to-clip matrix (for reprojecting `history` images) |
| `vec3 cxEye` | Camera world position |
| `ivec2 cxView` | Main viewport size in pixels |
| `int cxOverlay` | `1` on frames where a native `cx_overlay` is active |

Compute passes also receive standard engine uniforms (module calendar like `moduleHour`, weather, scriptable uniforms, fog, time of day, and camera).

### Frame lifecycle

1. Before drawing, Alloy creates any missing images (rebuilding `view` images on resize) and runs `once` passes.
2. For every native shader active last frame or this frame, Alloy swaps `history` copies and runs `frame` passes.
3. The scene draws.

If nothing draws a native shader (for instance, an outdoor sky while you're indoors), its passes stop running from the next frame on. When it becomes visible again, `cxFresh` is `1` for one frame.

## Example: Native HDR sky with horizon fog

**Stock sky (`mysky.shd`):**

```glsl
#include "inc_common"

void main()
{
    vec3 dir = normalize(vPosWorld - m_view_inv[3].xyz);
    float up = clamp(dir.z, 0.0, 1.0);
    gl_FragColor = vec4(mix(vec3(0.70, 0.76, 0.84), vec3(0.20, 0.38, 0.72), up), 1.0);
}
```

**Native sky (`cx_mysky.shd`) + compute pass (`mysky_band.shd`):**

```glsl
// cx_mysky.shd
#pragma cx_image skyBand tex2d 64 1 rgba16f clamp
#pragma cx_pass frame mysky_band skyBand
#pragma cx_fog skyBand 0 0

uniform sampler2D skyBand;
uniform vec3 cxEye;

void main()
{
    vec3 dir = normalize(vPosWorld - cxEye);
    vec3 sky = texture(skyBand, vec2(clamp(dir.z, 0.0, 1.0), 0.5)).rgb;
    // Linear HDR light: values above 1.0 bloom naturally.
    vec3 sunDir = normalize(vec3(0.3, 0.4, 0.6));
    float sun = smoothstep(0.9995, 0.9998, dot(dir, sunDir));
    gl_FragColor = vec4(sky + vec3(40.0, 37.0, 31.0) * sun, 1.0);
}
```

```glsl
// mysky_band.shd: writes sky gradient by hour; texel 0 is the horizon color for fog.
layout(local_size_x = 64) in;
layout(rgba16f) uniform writeonly image2D skyBand;

void main()
{
    int i = int(gl_GlobalInvocationID.x);
    if (i >= imageSize(skyBand).x)
        return;
    float up = (float(i) + 0.5) / float(imageSize(skyBand).x);
    float day = smoothstep(5.0, 8.0, float(moduleHour))
              * (1.0 - smoothstep(18.0, 21.0, float(moduleHour)));
    vec3 c = mix(vec3(0.55, 0.62, 0.74), vec3(0.06, 0.18, 0.52), sqrt(up));
    imageStore(skyBand, ivec2(i, 0), vec4(c * mix(0.02, 1.0, day), 1.0));
}
```

- **`#pragma cx_fog <image> <x> <y>`:** Picks one texel of a `tex2d` image (in linear light, written by a `frame` pass) as the horizon color that area fog blends into, avoiding a mismatched seam between ground fog and a custom sky. Read back asynchronously (reaches fog 2 frames later). One per module.
- **`#pragma cx_shade <image>`:** Hands the world the shadow of your sky's clouds: a `tex2d 32 33 r32f` image, written by a `frame` pass, of 32 x 32 ground cells (the share of sunlight that gets through, 0 to 1) and a last row that places them: world x and y of the first cell's centre, cells per metre, then the metres the light moves in x and y per metre up. Everything the area's sun lights takes it. Read back asynchronously, 2 frames late. One per module.
- **`#pragma cx_overlay <image>`:** Adds a `tex2d` or `view` image (written by a `frame` pass) as linear light over both scene and sky after tone mapping — ideal for lens flares, screen frost, or vignettes. One per module. If your stock post chain draws a fallback version, declare `uniform int cxOverlay;` inside `#ifdef CX_ALLOY` and skip it while `cxOverlay == 1`.

## Debugging, fallbacks & limits

If a native shader fails (bad pragma, compile error, mismatched uniform type, or limit exceeded), Alloy logs the reason once and automatically falls back to your stock shader so the player never sees a broken frame. The fallback persists until module change or toggling `/alloy native 0` → `/alloy native 1`.

- `grep StageResources cx.log` — shows native shader setup and refusal reasons.
- Periodic `[alloy]` log lines include a `native stages:` summary (passes run, memory used, and any `FELL BACK:` reason).
- `/alloy native 0` / `/alloy native 1` — toggle native shaders live to A/B compare against stock.
- `/alloy` — prints GPU pass timing (`native passes`).
- `/alloy snap` — dumps every native image into `cx_snap/` (beside `cx.cfg`) as `<set>_native_<image>.cxi` and logs uniform/binding state.
- **Offline check (source repo):** `CX_CONTENT_STAGES=<your folder> ./check-shaders.py` validates pragmas and compiles native shaders + passes using CX's exact rules.

**Reading `.cxi` dumps in Python:** A `.cxi` file starts with a header line `CXI <width> <height> <depth>` followed by 32-bit float RGBA texels (bottom row first):

```python
import numpy as np

def load_cxi(path):
    head, _, body = open(path, "rb").read().partition(b"\n")
    _, w, h, d = head.split()
    return np.frombuffer(body, "<f4").reshape(int(d), int(h), int(w), 4)  # [depth, row, col, rgba]
```

### Hard limits

| Resource | Limit |
| --- | --- |
| Native shaders per module | 32 |
| Images per native shader | 32 |
| Passes per native shader | 32 |
| `tex2d` max side | 4,096 px |
| `tex3d` max side | 256 px |
| Total image memory across all native shaders | 512 MiB |
| `cx_fog` / `cx_overlay` / `cx_shade` per module | 1 each |

Next: want to restyle Alloy's own built-in renderer stages? See [Replacing Alloy's Shaders](replacing-alloy-shaders.md).
