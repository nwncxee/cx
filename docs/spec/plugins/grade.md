# Grade & haze (plugin `grade`)

A native plugin (`plugins-src/grade/`) carrying the player's colour grade and outdoor distance haze. It was CX's
`post.contrast`, `post.saturation`, `fog.haze` and `fog.hazesun`; with the plugin off, the frame is CX's own (no grade,
clear air).

## Rows

Saved as `plugin_grade.<key>`. None is per server or held by a server (the built-in rows were not `.AllowServer()`).

| key | label | kind | range · default | tier | help |
|---|---|---|---|---|---|
| contrast | Contrast | S | 0.5–1.5 step 0.05 · 1 | U | Spreads the picture's tones apart around mid-grey after tone mapping. 1 is neutral. |
| saturation | Saturation | S | 0–2 step 0.05 · 1 | U | How strong colours are after tone mapping. 1 is neutral, 0 is greyscale. |
| haze | Distance haze (m) | S | 0–1000 step 25 · 400 | A | Outdoors, far scenery fades softly into the sky's colour, glowing toward the sun. The value is how far until it is mostly hazed; 0 is off. Interiors are never hazed. |
| hazesun | Haze sun glow | S | 0–1 step 0.05 · 0.1 | A | How much brighter the haze is looking toward the sun. |

`/gradecheck` runs the plugin's pure-logic checks (packing, the grade curve on the CPU, the slot texts).

## Seams in CX

| slot | included by | functions | values it reads |
|---|---|---|---|
| `grade` (`cx_plug_grade.glsl`) | `cx_resolve_f`, after the tonemap, before the overlay | `vec3 CxPlugGrade(vec3 c)` | `CX_GRADE`: the `cx.grade` service's vec4, pushed as `uCxGradeX..W` (the post chain binds no pass block, so `uCxPlug` does not reach it) |
| `haze` (`cx_plug_haze.glsl`) | `cx_fog` (so every fogged stage, the additive emitters and the deferred lamps) | `float CxHazeT(vec3 world)`, `vec3 CxHaze(vec3 lin, vec3 world)` | `uFogHaze.x` (1 outdoors under a measured sky, not a capture, not blind, enhanced fog on), `uFogHazeColor` (that sky, LINEAR), `uFogSun.xyz`, `uEyePos`; the plugin's own `CX_PLUG_HAZE` (cx.shader parameter `haze`) |

The plugin packs zero as neutral in every lane: `CX_GRADE` = (contrast − 1, saturation − 1, 0, 0); `CX_PLUG_HAZE` =
(1 / distance or 0, sun glow, Henyey-Greenstein g 0.6, 0).

## cx.grade (version 1)

`sdk/services/cx_grade.h`: `set(x, y, z, w)` stores the vector the resolve pushes; any time, no allocation; a
non-finite lane resets it to zero.
