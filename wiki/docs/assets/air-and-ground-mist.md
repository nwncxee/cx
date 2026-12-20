# Air and Ground Mist

!!! info "Good to know first"
    Requires **Alloy**. Players only need to know how to open `/settings`; module builders may also want to know how area local variables work.

**Air** (`air`) adds living atmospheric detail to areas under Alloy: floor dust in crypts, night mist over water, forest canopy haze, sunlit pollen and falling leaves, lamplit dust motes, drifting desert sand, embers, bog fireflies, and gusting wind ribbons.

- **Off by default:** `air.enabled` starts off (`0`). Turn it on in **`/settings` → Graphics → Environment → Air & dust**, in `cx.cfg`, per area via module variables, or from a server via policy. Expand **Air effects** beneath it to toggle any individual effect on or off.
- **Independent of Volumetric Fog:** Air and ground mist work whether `vfog.enabled` is on or off. They complement each other, but they are separate settings.
- **Replaces stock ground-fog puffs cleanly:** When Air is enabled, vanilla ground-fog emitters (like `tnp_gmist` and `silm_fog_*`) feed into Alloy's smooth ground-mist layer instead of drawing overlapping flat particle cards. Turning Air off restores the stock puffs right away.

## Place presets

Every area resolves to a **place** (`crypt`, `forest`, `meadow`, `city`, `desert`, `frost`, `ash`, `swamp`, `coastal`, or `none`), plus optional `winter` and `water` modifiers:

| Place | Ground layer | Air particles & atmosphere | Outdoor wind effects |
| --- | --- | --- | --- |
| `crypt` | Floor dust (gathers along walls, scales with area fog) | Fine dust motes lit inside lamp light | — |
| `forest` | Night mist near outdoor water at night | Canopy haze; falling and skittering leaves (paused in winter) | Wind ribbons & spindrift (`Medium`/`High`) |
| `meadow` | Night mist near outdoor water at night | Daytime golden pollen and seed fluff (paused at night and in winter) | Wind ribbons & spindrift (`Medium`/`High`) |
| `city` | Night mist near outdoor water at night | — | Wind ribbons & spindrift (`Medium`/`High`) |
| `desert` | Warm low wind-skimmed sand veil | Drifting sand grains and ochre dust flecks | Low sand spindrift (wind ≥ 0.20 m/s) & warm ribbons |
| `frost` | Cool low snow spindrift veil | Tumbling 6-point frost crystals and icy glints | Low snow spindrift (wind ≥ 0.20 m/s) & cool ribbons |
| `ash` | Smoky ash haze with low warm cinder glow | Rising embers and slow falling ash flakes | Ash-tinted spindrift & ribbons (`Medium`/`High`) |
| `swamp` | Persistent damp bog mist day and night (thickens near water) | Floating olive spores by day; blinking fireflies outdoors at night | Damp sage spindrift & ribbons (`Medium`/`High`) |
| `coastal` | Light sea-mist haze near the deck or shore | Glistening sea-spray droplets | Salt-spray spindrift (wind ≥ 0.20 m/s) & cool ribbons |
| `none` | None | None | — |

!!! note "Some areas are meant to look clear"
    Clean indoor spaces (like taverns, castle interiors, and city interiors) intentionally default to `none`. Not seeing particles in every room doesn't mean Air is broken — test it in a crypt, forest, or swamp first.

## Wind, movement, and spell reactions

When **Air detail** (`air.quality`) is set to **Medium** or **High**, the atmosphere reacts to what happens in the scene:

- **Wind ribbons & gusts:** Outdoor wind above `0.20 m/s` spawns curling wind ribbons that follow slopes and steer around walls. Stronger wind (`>= 0.40 m/s`) or sudden shifts create spindrift streaks and gust fronts that tear through floor dust.
- **Walkers:** Creatures moving through floor dust or night mist part a path and leave fading wake trails that slowly close behind them.
- **Spell projectiles:** Fast spell projectiles (like Fireball traveling across the room) carve smooth slipstreams through the mist without triggering an early blast.
- **Explosions & shockwaves:** Detonations launch an expanding shockwave ring that pushes a rolling crest outward, clears a cavity behind it, picks up the spell's tint, stops cleanly against walls, and scatters nearby motes and dust.

At **Low** detail, air drifts gently without reacting to gusts, walkers, or spells.

## Settings (`cx.cfg` and `/settings`)

| Key | Label | Kind | Default | Tier | What it does |
| --- | --- | --- | --- | --- | --- |
| `air.enabled` | Air & dust effects | Toggle | `off` | User | Master switch for Air and ground mist (applies immediately). |
| `air.floordust` | Floor dust & ground veils | Toggle | `on` | User (`Air effects`) | Crypt floor dust and ground-hugging sand, snow, ash, or sea mist veils. |
| `air.haze` | Forest haze | Toggle | `on` | User (`Air effects`) | Soft volumetric atmospheric haze drifting among forest trees. |
| `air.mist` | Ground & night mist | Toggle | `on` | User (`Air effects`) | Night mist over water, persistent swamp bog mist, and emitter-placed ground mist. |
| `air.wisps` | Wind wisps | Toggle | `on` | User (`Air effects`) | Curling translucent outdoor wind ribbons. |
| `air.streaks` | Wind streaks | Toggle | `on` | User (`Air effects`) | Fast wispy outdoor spindrift streaks in breezy weather and gusts. |
| `air.windwaves` | Wind waves | Toggle | `on` | User (`Air effects`) | Travelling gusts and breathing wind waves across grass and airborne particles. |
| `air.motes` | Lamp dust motes | Toggle | `on` | User (`Air effects`) | Floating dust specks inside torchlight and lamp pools in dusty interiors. |
| `air.pollen` | Pollen & seed fluff | Toggle | `on` | User (`Air effects`) | Sunlit golden pollen and dandelion fluff in daytime meadows. |
| `air.leaves` | Forest leaves | Toggle | `on` | User (`Air effects`) | Falling tree leaves and wind-skittering ground leaves in forests. |
| `air.sand` | Desert sand | Toggle | `on` | User (`Air effects`) | Blowing sand grains in desert areas. |
| `air.frost` | Frost crystals | Toggle | `on` | User (`Air effects`) | Falling ice crystals and frost glints in frozen areas. |
| `air.embers` | Embers & ash | Toggle | `on` | User (`Air effects`) | Rising glowing embers and falling ash flakes in volcanic and lava areas. |
| `air.spores` | Swamp spores & fireflies | Toggle | `on` | User (`Air effects`) | Drifting spores and night fireflies in swamps and sewers. |
| `air.spray` | Coastal sea spray | Toggle | `on` | User (`Air effects`) | Wind-blown sea spray droplets over coastal areas and ships. |
| `air.quality` | Air motion detail | Dropdown | `Medium` (`Low` / `Medium` / `High`) | Advanced | Scales particle density (`Low` 0.35×, `Medium` 0.75×, `High` 1.0×) and turns movement/spell reactivity on at `Medium`/`High`. Follows `quality.effects`. |
| `air.dust` | Floor dust amount | Slider | `1` (`0`–`2`, step `0.05`) | Advanced | Multiplies floor dust density where an area lays dust (`0` disables floor dust). |
| `air.place` | Place | Dropdown | `auto` | ChatOnly | Overrides the area's detected place (`auto` reads the area). Only takes effect when held by an area variable or server policy. |

*(Older `cx.cfg` files that still contain `vfog.mist` automatically migrate that value to `air.enabled` on load.)*

## How an area picks its place

When an area loads, CX decides its place in this order:

1. **Area variable or server policy:** An explicit `cx.air.place` (local/single-player) or server `air.place=...` value other than `auto`.
2. **Tileset table:** CX's built-in tileset overrides, merged with an optional custom `cx_airplace.2da`.
3. **Automatic tile detection:**
    - Any `Lava` tile corner (indoors or outdoors) → `ash`
    - Interior or underground area → `crypt`
    - Outdoor area with ≥ 50% `Trees` or `Forest` tile corners → `forest`
    - Outdoor area with ≥ 50% `Desert` corners → `desert`
    - Outdoor area with ≥ 50% `Swamp`, `Marsh`, `Bog`, or `Mire` corners → `swamp`
    - Any other outdoor area → `meadow`

CX also detects two modifiers automatically:

- **Winter:** From a `winter` tileset entry or any `Snow` tile corner (pauses daytime pollen and falling leaves).
- **Water:** From any outdoor `Water` corner or `Stream`, `River`, `Dock`, or `Sandbank` tile edge (enables night mist in `city`, `forest`, `meadow`, and `coastal` areas; `swamp` holds mist day and night).

### Built-in tileset defaults & custom `cx_airplace.2da`

CX includes overrides for stock tilesets whose flags would otherwise misclassify:

- **`city`:** `tcn01` (City Exterior), `tcm02` (Medieval City 2)
- **`desert`:** `ttd01` (Desert)
- **`frost`:** `tti01` (Frozen Wastes)
- **`ash`:** `tii01` (Hell / Inferno)
- **`swamp`:** `tds01` (Sewers)
- **`coastal`:** `tss13` (Sea Ships)
- **`none`:** `tin01` / `tni01` (City Interiors), `tic01` / `tni02` (Castle Interiors), `twc03` (Fort Interior), `tsw01` (Steamworks), `dag01` (Lizardfolk Interior)
- **`winter`:** `trs02` (Early Winter 2 — flags winter while letting tiles pick `forest`, `meadow`, or `city`)

Custom modules and servers (via `.hak` or NWSync) can ship a **`cx_airplace.2da`** with `Tileset` and `Place` columns to override built-in rows or add custom tilesets:

```text
2DA V2.0

   Tileset  Place
0  ttr01    forest
1  tin01    none
```

CX merges your rows over the built-in defaults, so you only need to list the tilesets you want to change. Modules without `cx_airplace.2da` keep the defaults cleanly with no missing-file log spam.

## Controlling Air per area or server

### Single-player & locally hosted modules

Set local variables on the area in the toolset (**Area Properties → Advanced → Variables**):

- `cx.air.enabled` (`int`: `0` or `1`)
- `cx.air.place` (`string`: e.g. `crypt`, `swamp`, `none`, or `auto`)
- `cx.air.dust` (`float`: `0.0` to `2.0`)
- `cx.air.<effect>` (`int`: `0` or `1`) for any individual Air effect toggle (`floordust`, `haze`, `mist`, `wisps`, `streaks`, `windwaves`, `motes`, `pollen`, `leaves`, `sand`, `frost`, `embers`, `spores`, `spray`)

Naming any `cx.air.*` variable locks the Air group for that area (switching Air on unless `cx.air.enabled` is `0`, and keeping unnamed dials at defaults; `air.quality` stays unlocked for the player's hardware unless you set it).

!!! warning "Single-player only for area variables"
    Area local variables in `.git` are only visible to the client in single-player or locally hosted games — NWN never sends area local variables to remote multiplayer clients. The bundled **Moonglow Toolset plugin** (`moonglow/nwncx/`) writes these same area variables (for volumetric fog and module verification) and likewise applies to single-player modules only.

### Multiplayer servers

On a multiplayer server, send `air.*` policy lines when a player enters an area — first clearing the previous area's holds with `air.*=`, then setting `air.enabled=1`, `air.place=crypt`, or `air.dust=0.5`.

Note that server-held `air.*` changes take effect on the **next area entry** (while the player's own Air switch acts immediately). See:

- [Server Settings (NWScript)](../server/server-settings-nwscript.md)
- [Server Settings (C# / Anvil)](../server/server-settings-anvil.md)
- [Holdable Settings Reference (area variables & Moonglow plugin)](../server/holdable-settings.md#single-player-area-variables-and-moonglow-plugin)

Next: if you want specific surfaces to resist rain/snow or use modern PBR properties, read [MTR Additions](mtr-additions.md).
