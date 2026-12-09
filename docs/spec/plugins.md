# Plugins

A plugin is a folder CX reads at start. A **shader** plugin is data: a manifest and one display-space stage. A
**native** plugin is a library CX calls through `sdk/cx_plugin.h` (ADR-0900). This page is the format a plugin author
writes to.

## Install

Plugins live in a `plugins` folder beside `cx.cfg`, one subfolder per plugin, named after the plugin's id:

    plugins/
      index.txt          one line per vouched file
      index.txt.sig      the index's signature
      vignette/
        plugin.json
        stage.glsl

The player copies a plugin folder in by hand; CX downloads nothing. Each plugin that loads gets its own row
under Graphics > Plugins, off until the player switches it on. `/plugins` (and the Plugins panel) lists what
loaded and why anything was refused.

## Trust

A plugin loads only when `index.txt` is signed by a key built into CX (`packaging/plugin_signers`, under the
`cx-plugins` namespace) and lists the SHA-512 of its `plugin.json` and of its stage or library and each helper, at its exact version.
One signature from any listed key is enough. A
maintainer reviews a plugin, adds its lines and signs the index with `tools/plugins/sign-index.sh`.

`plugins.developer` (off) loads unsigned plugins too, for authors testing their own; the panel and `cx.log` mark
each as UNSIGNED.

## plugin.json

Strict JSON: an unknown field, a missing one or a value out of bounds refuses the plugin.

| field | rule |
|---|---|
| `id` | 2 to 24 lowercase letters and digits, a letter first; equals the folder name |
| `version` | `major.minor.patch` |
| `kind` | `shader` or `native` |
| `name`, `license` | 1 to 48 printable characters; shown on the plugin's row |
| `stage` | shader only: a `.glsl` file name in the plugin's own folder |
| `library` | native only: a `.dll` (Windows) or `.so` (Linux) file name in the plugin's own folder |
| `helpers` | native only, optional: up to 8 `.dll`, `.so`, `.onnx` or `.bin` file names in the plugin's own folder that the library loads from beside itself |
| `knobs` | shader only: up to 8 sliders, each `key`, `label`, `min`, `max`, `step`, `default`, `uniform` |

A knob's `key` is 1 to 16 lowercase letters and digits; it becomes `plugin_<id>.<key>` in `cx.cfg` and a slider
on the plugin's row. Its `uniform` (`u`, a capital, then letters and digits) is the float the stage reads.

## The stage

The stage defines `vec4 CxStage(vec4 c)`: it takes the colour the stack hands it, display-referred, and returns
the colour to pass on. It may read `vUV` (0..1 across the frame), `uSrc` and `uDepth` (the frame and its
depth, through `texture`), `gl_FragCoord`, and the knob uniforms, which CX declares. It runs after the built-in
grading stages and before anti-aliasing, on Vulkan only.

Refused before compiling: the preprocessor, `layout`, `uniform`, `buffer`, any sampler or image declaration,
`gl_` names other than `gl_FragCoord`, `main`, `while` and `do`, non-ASCII text, over 32 KB. A stage that does
not compile sits the session out.

`examples/plugins/vignette` is a complete plugin.

## Native plugins

A native plugin's folder holds `plugin.json` and its library. Its row under Graphics > Plugins is off until the
player switches it on, and like the master it takes effect at the next start: until then its library is not even
read into memory. CX loads a copy of the bytes the index vouched for, from the OS temp folder, never the file in the
plugin folder. The library and its helpers are copied together, under their own names, into one folder named by the
hash of all their bytes, so a helper the library loads from beside its own module is the checked copy.

The library exports one function, `int cx_plugin_init(const CxHost* host, CxPlugin self)`, which CX calls once,
before any engine hook is live. Everything else goes through `host`:

| member | what it does |
|---|---|
| `log` | a line in `cx.log` under the plugin's id |
| `on` | a callback on a hook point, before, after or instead of its work |
| `point_declare`, `point_fire`, `point_after` | a point of the plugin's own, `<id>.<name>`, for other plugins |
| `engine_symbol`, `engine_hook` | any engine function CX maps, by its Linux mangled name, on both OSes; hooks chain by priority |
| `knob_toggle`, `knob_slider`, `knob_int`, `knob_choice`, `knob_text` | rows on the plugin's settings page, saved as `plugin_<id>.<key>` |
| `knob_get_*`, `knob_on_change` | read a row, or hear it change |
| `command` | a chat command, `/<name>` |

Registration (points, hooks, knobs, commands) is open only during `cx_plugin_init`.

A knob tier ORed with `CX_KNOB_PER_SERVER` keeps one value per server address: the row shows the value for the
server the player is on and swaps when they reach another, starting at the knob's default.

### Hook points

| point | context | fires |
|---|---|---|
| `frame.start` | `CxFrameCtx` | at the start of each frame |
| `frame.prepresent` | `CxFrameCtx` | after CX's windows, before the present |
| `frame.postpresent` | `CxFrameCtx` | after the present |
| `area.loaded` | `CxAreaCtx` | after an area finishes loading, per-server rows already swapped |
| `model.parsed` | `CxModelCtx` (`sdk/services/cx_model.h`) | after a model parses, before the cache files it; loader thread |
| `frame.compute` | `CxPassRec` (`sdk/services/cx_pass.h` v2) | a plugin's compute step, after the light clusters and before the depth prepass; never in a capture. Declared with `cx.pass` `compute()`, not `on` |

A BEFORE callback returning `CX_SKIP` skips the work and any REPLACE. A point takes one REPLACE. Each point holds up
to 16 callbacks per phase.

`examples/native-plugins/hello` is a complete native plugin.

### Look slots (cx.shader, cx.look)

Each is `managed/Alloy/Shaders/cx_plug_<slot>.glsl`; its head comment is the contract and its default does nothing.
`plugins-src/looks` fills them all ([looks.md](plugins/looks.md)).

| slot | function | stage |
|---|---|---|
| `sway` | `vec3 CxPlugSway(CxDraw d, vec3 p)` | vertex stages (no parameters) |
| `leaf` | `bool CxPlugLeaf(CxDraw d, vec3 N, vec3 V, float sunVis, float sunFade, inout vec3 sun, inout vec3 sunSpec, inout vec3 sunSss, inout float occl, out vec4 viz)` | lit |
| `rim` | `vec3 CxPlugRim(CxDraw d, vec3 N, vec3 V, float sunVis)` | lit |
| `seam` | `vec3 CxPlugSeam(vec3 N, vec3 dp1, vec3 dp2, vec3 world, int draw)` | lit |
| `detail` | `vec3 CxPlugDetail(vec3 N, vec2 uv, vec2 tapDx, vec2 tapDy, vec3 dp1, vec3 dp2, vec2 du1, vec2 du2, int feat, int slots, int draw)` | lit |
| `contact` | `float CxPlugContact(vec3 world, vec3 ng, float viewW)` | lit |
| `wlook` | `void CxPlugWaterLook(CxDraw d, vec3 V, inout vec3 N, inout vec3 albedo, inout float film, inout float filmRough, inout float filmF0)` | lit |
| `water` | `CxPlugWaterNormal`, `CxPlugWaterAlpha`, `CxPlugWaterSpec`, `CxPlugWaterShore` | owned water |
| `tblend` | `vec3 CxPlugTileBlend(ivec2 px, vec2 size)` | reflection history (parameters loose) |
| `wake` | `vec3 CxPlugWakeNormal(vec3 N, vec2 surf, vec3 surfN, out float foam)`, `vec3 CxPlugWakeFoam(vec3 lit, float foam, float ice, vec3 light)` | owned water; the wake plugin (a follow-up) fills it |

The per-draw data these slots read is the record's look lanes (`CxDraw.leaf.xy`), filled by the one classifier a
plugin registers through `cx.look` (`sdk/services/cx_look.h`).

A slot may also sample the one image a `cx.pass` v2 compute step publishes, through `#include "cx_plug_images.glsl"`
(`CX_PLUG_IMAGE_<NAME>`, unit 28), and the creatures near a point come from `cx.creature` (`sdk/services/cx_creature.h`).

#### Writing slot GLSL

- Read parameters only after `#include "cx_plug_params.glsl"`, and published images only after
  `#include "cx_plug_images.glsl"`. Do not include `cx_pass.glsl` from a slot: the parameters text includes it where
  the stage has the block, and leaves it out where the stage declares the parameters loose (`CX_PLUG_LOOSE`, today only
  the reflection history behind `tblend`).
- `#include` resolves only CX's own libraries. A file of the plugin's own (looks' `decode.glsl`) must be spliced into the text by the plugin before `splice()`; CX never sees it by name.
- A slot's text lands in every stage that includes that slot, all plugins at once. Top-level names must not clash with
  CX's or with another slot's, and a function the stage cannot reach (a fragment-only builtin in a vertex slot) fails
  that program's compile.

The in-tree plugins keep their GLSL in `plugins-src/<id>/glsl/`, embedded into the plugin. `PluginShaders.SelfCheck`
(`tools/selfcheck/run.sh`) embeds the same files, registers every plugin's slots, parameters, pass and compute texts
at once through the real `cx.shader` and `cx.pass` paths, and compiles every Alloy program, graphics and compute, to
SPIR-V. A new plugin text belongs in its `glsl/` folder and in that check's table.
