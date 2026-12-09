# bakebounce: bounce light in the lightmap bake

Each placed lamp's light returns once off nearby surfaces during the lightmap bake, softly filling the shadows and
back-facing corners inside that light's reach. Nothing lands past the reach, so a builder's dark stays dark (ADR 0038).
It was CX's `lightmap.bounce` knob; it now lives in `plugins-src/bakebounce`.

## Setting

| key | label | type | range · default | notes |
|---|---|---|---|---|
| `plugin_bakebounce.bounce` | Bounce light | S | 0–0.5 step 0.05 · 0.15 | 0 is off; a change re-bakes the area |

## How it reaches CX

- **`cx.bake` v1** (`sdk/services/cx_bake.h`): the plugin claims the bake during init, sets `uBakePlug.x` to the
  knob and its look version as the key value. CX folds both into the bake cache key only while a plugin owns the
  bake, so a change re-bakes and the keys without the plugin are CX's own.
- **`cx.shader` slot `bake`** (`cx_plug_bake.glsl`, included by `cx_bake_f.glsl`):

  | function | default | bakebounce |
  |---|---|---|
  | `bool CxPlugBakeBackLit(vec4 p)` | `false`: back faces are discarded | `p.x > 0.0` |
  | `vec3 CxPlugBakeAdd(vec4 p, vec3 c, float att)` | `vec3(0.0)` | `p.x * c * att` |

  `p` is `uBakePlug`. The bake draws through its own loose uniform block, so its vector goes through `cx.bake`, not
  `cx.shader`'s `uCxPlug` parameters. The added light writes plane A, decodes along the texel's normal in plane B, and
  a mover never takes it back (plane C).

## Check

`/bakebouncecheck` replies PASS when the plugin owns the bake, its slot text is in, and its GLSL defines both functions.
