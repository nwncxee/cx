# UI policy: what a CX-aware server may set, and how

**Status:** built on the client (`managed/Framework/ServerPolicy.cs`), and the reference server implements the server end.
The inventory window (`managed/Services/Inventory/`) reads it too.

The player configures CX with knobs (ADR 0025). A server may lay a **policy** over that configuration for the
length of a session, the way a directory policy sits over a workstation's own settings: it can **hold** any knob
at a value, and it can set **component properties** no knob exposes (hide the gold view, relabel a slot, move a
button, route an action to the server). The player's own values are never overwritten: they stay underneath,
`cx.cfg` keeps only them, and they come back the moment the policy lets go.

## Settings in the window JSON (stock NWScript)

A server that only has stock NWScript drives every primitive below from the NUI window JSON it already builds. Add a `"cx"` member
to the window object or to an element, with `JsonObjectSet`, before `NuiCreate`. A stock client ignores the member and shows the
window unchanged. CX turns each member into the policy line of the same name in the rest of this document, so the keys, values
and limits there apply as written. Nothing is sent at login: the settings arrive with the window each time it opens, and are
released when it closes.

| where | member | becomes |
| --- | --- | --- |
| an image or draw list image named `@model:<key>` | `"model": {"target": "player", "drag": 1, "yaw": 270}` | `model.<key>.<setting>` for each setting ([Model views](#model-views)) |
| any element with an `id` | `"card": [ ... ]` (a card object or an array of them) | `card.<id>` ([Cards](#cards)) |
| any element with an `id` | `"pick": "<image>"` | `held.pick.<id>` ([Optimistic pick](#optimistic-pick)) |
| the window object | `"background": 0`, `"fadein": 150`, `"fadeout"`, `"opacity"` | `nui.<window id>.<member>` ([NUI window render keys](#nui-window-render-keys)) |
| the window object | `"cardstyle": { ... }` | `cardstyle` ([Style](#style)) |
| the window object | `"key.enter": "<element id>"` | `nui.<window id>.key.<chord>` ([Window keys](#window-keys)) |
| the window object | `"held": {"size": 40, ...}` | `held.<member>` ([`held.image`](#heldimage-an-image-under-the-pointer)) |

- A model view takes its key from the image's `@model:<key>` name, so the image must say it. A settings list of numbers is written
  as a JSON array (`"rot": [0, 90, 0]`), a switch as `true` or `false`.
- A card needs the element's `id`. Cards in a list share one `id`, as in [Cards](#cards).
- Use letters, digits and underscores in the window id, the id you give `NuiCreate`. CX reads it as written.
- `"background": 0` hides the title bar and frame, and the window still drags by its hidden title bar. Stock NUI cannot do that.

### Bound values

A setting may be NUI's own bind form, `{"bind": "doll_yaw"}`. It takes the value every time NWScript calls `NuiSetBind` on that
name, and releases the key when the value is `null`. No element has to use the bind: CX registers the name with the window, so the
server gets no `unknown-bind` event.

A stock client sends the server an `unknown-bind` event each time `NuiSetBind` sets a name only a `"cx"` member uses. Ignore it.

CX reads the server's updates only. A value the player changes in the window, such as a slider on the same bind, does not move the
setting.

### Session policy without a window (`cx_policy`)

To apply or release session-scoped policy holds (such as `vfog.*`, `air.*`, `ui.palette`, or component properties) from stock NWScript without opening a visible window, send a top-level `"cx_policy"` member to `NuiCreate`:

```json
{"cx_policy": {"vfog.*": null, "vfog.enabled": 1, "vfog.haze": 0.3, "vfog.top": 40}}
```

- **Gate on `cx_cap_policy`:** Always check `GetPlayerDeviceProperty(oPC, "cx_cap_policy") >= 1` right before calling `NuiCreate`. Never send `cx_policy` to a client without it: a vanilla NWN:EE client (or an older CX client) sees no `"root"` layout and displays NWN:EE's `"Error"` window. Like `PolicySet`, `cx_policy` is server-authoritative and cannot be disabled with `nui.enabled` or `nui.cxjson`.
- **No window opens:** CX intercepts `cx_policy` at construction, suppresses initialization and rendering completely, and accepts an empty or non-empty `sId` (using a stable id such as `"cx_policy"` is recommended so repeated `NuiCreate` calls replace any prior carrier window server-side).
- **Session-scoped lifetime:** Holds applied through `cx_policy` behave identically to `PolicySet` (`0x36` / `0x47`) and **survive `NuiDestroy`**, window replacement, and area transitions until released (`null`, `""`, `<prefix>.*`, or `*`) or the next login.
- **Three payload forms:**
  - **JSON object:** `{"key": value, ...}` taking numbers, booleans (`true` -> `1`, `false` -> `0`), strings, numeric arrays (`[0, 90, 0]`), `null` / `""` to release, `{"bind": "name"}` for per-key live updates, or raw JSON objects/arrays for `card.*`, `cardstyle`, `nameplatestyle` and `sky.*` keys (emitted verbatim without double-stringifying; `[]` opts an item/element out of cards while `null`/`""` releases the key). Object keys are applied wildcard-first (`*`, then `<prefix>.*`, then all remaining keys) so a single call can cleanly reset a group before applying new holds.
  - **`PolicySet` string:** `{"cx_policy": "vfog.*=\nvfog.enabled=1\nvfog.haze=0.3\n"}`, parsed line-by-line in exact order.
  - **Whole-payload bind:** `{"cx_policy": {"bind": "policy"}}`, registering a persistent carrier so subsequent `NuiSetBind(oPC, nToken, "policy", ...)` calls can push either JSON objects or `PolicySet` strings (or `JsonNull()` as a no-op) without recreating the window.
- **Refusals:** Invalid keys, unholdable knobs, out-of-range values, or malformed lines/values are recorded in `/policy` and reported back as `refused` NUI events (`element = "cx"`) while the carrier window remains open. A refusal whose cause is the player's own machine is the exception: it is listed in `/policy` but never sent (see [Events from CX](#events-from-cx)).

### Events from CX

CX reports to the server as a NUI event with the element id `cx`, which reaches the module's NUI event script when the window has one.

| event type | payload |
| --- | --- |
| `refused` | a JSON array `[kind, key, value, reason]`, the same row `/policy` lists under `refused:` |

`NuiGetEventType()` is `refused`, `NuiGetEventElement()` is `cx` and `NuiGetEventPayload()` is the array. A member CX cannot read
is refused when the window opens. A setting it reads later, such as a `zoom` that is not two numbers, is refused when the model view loads.

A refusal caused by what is installed on the player's machine is **not** sent. Today that is a typeface hold (`ui.typeface`,
`<element>.typeface`) naming a family the client does not list. The server gets no event, the same as when the hold is
taken, so it cannot probe which fonts a player has one line at a time. The refusal is still logged and listed by `/policy`,
whose reason says it was kept local. Refusals of what the server itself sent (a bad value, a LUT, model or 2DA row it
named) are sent as before.

### Limits

- CX reads a window's settings when it opens. A group sent later with `NuiSetGroupLayout` keeps them, and CX does not read `"cx"` members inside it.
- A window's keys are released 3 s after it stops updating.
- `PolicySet` lines keep working. A key both set wins from whichever came last.
- A player who turns off `nui.cxjson` (Advanced) gets the stock window for visual `"cx"` members; headless `cx_policy` holds remain active.

## Stock panel switches (`SetGuiPanelDisabled`)

`SetGuiPanelDisabled(oPC, GUI_PANEL_*, TRUE)` is not CX policy, but CX replaces some of the panels it switches, so
the replacements obey it. Nothing has to be sent to CX and no capability has to be checked: the client reads the
engine's own record of what you disabled.

| panel | CX window it also switches |
|---|---|
| `GUI_PANEL_MINIMAP` | the area map, its pin editor and menu, and the persistent minimap (per area when `oTarget` is an area) |
| `GUI_PANEL_INVENTORY` | the CX inventory window |
| `GUI_PANEL_GOLD_INVENTORY` | the gold button in the CX inventory |
| `GUI_PANEL_SPELLBOOK` | the CX spellbook window (not the quickcast bar or the spell radial, which cast as the quickbar does) |
| `GUI_PANEL_EXAMINE_*` | the CX examine window of that kind (item, creature, placeable, door; per object when `oTarget` is one). The engine still decides whether one opens |
| `GUI_PANEL_RADIAL_*` | unchanged: CX draws these menus but the engine still decides whether one opens |

The other panels (journal, character sheet, player list, compass, level up, barter gold) have no CX replacement.

- A disabled panel's window closes, is not drawn and takes no input until you enable the panel.
- An attempt to open one sends `GUIEVENT_DISABLED_PANEL_ATTEMPT_OPEN` (14) with the panel number, as a stock client does.
- `PopUpGUIPanel` opens a panel over your own disable, as on a stock client, and it stays open until it is closed.
- `ActionExamine` does the same for the examine panels: a disable stops the player's own examines, not the ones you start.
- The engine forgets every disable when the module unloads, and so does CX. Send them again at each login.

A CX window added later that replaces a stock panel is covered by naming the panel on its `Window` (`ARCHITECTURE.md`,
"A window that replaces a stock panel").

## Wire

One message family, the existing CX device major (AGENTS.md: reuse an opcode; a stock client discards an unknown
minor with one trace line, the research on CX-152 §6.6).

| direction | major | minor | payload (at offset 3) |
|---|---|---|---|
| server → client | `0x36` | `0x47` `PolicySet` | UTF-8 lines of `key=value`, `\n`-separated |
| client → server | `0x36` | `0x48` `UiEvent` | ASCII `action;arg;arg…` |

Send `PolicySet` only to a client that advertised `cx_enabled = 1` (`docs/hotkeys-server-contract.md`). Messages
accumulate; send as many as you like.

### Capabilities: what this client can draw

At login, beside `cx_enabled`, the client advertises its release and the NUI capabilities it can draw at that moment,
as device properties (`GetPlayerDeviceProperty`, names lowercase):

| property | value |
|---|---|
| `cx_version` | `major * 1000000 + minor * 1000 + patch`; `0.7.0` is `7000`, `0` for an unversioned build |
| `cx_cap_itemicon` | `1`: `@item:<hex>` images draw the item's own icon. The server sends a backpack item to the client only while the player's inventory panel is open, so draw a backpack item with `@look:` at any other time |
| `cx_cap_lookicon` | `1`: `@look:<hex>` images draw a described item (base item, parts, colours). A look whose icon the client cannot compose -- an unknown row, no item built, or icon art it cannot read uncompressed -- draws the base item's own `DefaultIcon` instead, the icon a client without this capability is sent, and the engine's error sprite only when that row names none |
| `cx_cap_card` | `11`: the client draws the cards declared in `card.<key>` lines (see [Cards](#cards)) on NUI elements and on stock or CX inventory, container, store, barter and quickbar items (`card.@item:<hex>` and `card.@item:*`), automatically hides the underlying NUI, stock or CX tooltip while a card matches, accepts raw JSON objects/arrays for `card.*` and `cardstyle` in `cx_policy`, and reads the `cardstyle` line and the style fields of [Style](#style), including a role identifier (`@accent`) in place of a colour, `look` for the game's own GUI art, and the glow, diagonal and pulse shape fields. `11` adds keys for one window (`card.<window id>!<id>`), [cards sent on demand](#cards-sent-on-demand) and `{timer.<id>}` in a card's text. Older values are listed below |
| `cx_cap_colortext` | `1`: NWN's colour tokens (`<cRGB>text</c>`, the three bytes after `<c` being the red, green and blue) colour the text of NUI labels, buttons, text blocks and titles, as they do in the stock game's own text. Without it a NUI window shows the token's letters, so send plain text. A text field the player types in always shows them. Live while the knobs `nui.enabled` and `nui.colortokens` are on |
| `cx_cap_palette` | `1`: the client reads `cxpal_<id>.txt` palette files from your content and offers them as `ui.palette` choices (see [Palettes](#palettes)) |
| `cx_cap_nuirender` | `1`: the `nui.<id>.*` render keys below apply. Live only while Alloy draws NUI, so a client with Alloy off never advertises it |
| `cx_cap_modelview` | `11`: `@model:<key>` NUI images, cards and the held image draw a live model, or a picture of one with `still` (see [Model views](#model-views)), live only while Alloy draws and the knobs `nui.enabled` and `nui.modelview` are on, so a client with Alloy off never advertises it. Older values are listed below |
| `cx_cap_heldimage` | `4`: the `held.image` policy key shows an image under the pointer (`nui.enabled`, `nui.heldimage`), with `held.opacity`, `held.dx` and `held.dy`, and takes `@model:<key>` and the resref of a PNG. `3` holds a PNG and draws nothing: an older client, or one that draws no model views (`cx_cap_modelview`). `2` held a `@model:` name and drew nothing. `1` drew it at a fixed 0.9 opacity, centred on the pointer |
| `cx_cap_heldpick` | `3`: the `held.pick.<id>` and `held.confirm` keys show a pick at once (needs the NUI element hit test as well), with `held.pickopacity` and keys for one window (`held.pick.<window id>!<id>`). `2` had no keys for one window. `1` showed a pick at a fixed 0.55 opacity |
| `cx_cap_menu` | `2`: the client draws the rows of `menu.open` and `menu.row.<n>` at the point you name and answers with `menu;<row id>` (see [Item menu](#item-menu)), and shows a `card.@menu:<row id>` card beside the hovered row. `1` showed no cards on rows. Live while `nui.enabled` is on |
| `cx_cap_drag` | `2`: the client drags the elements declared in `drag.<id>` lines and answers a release with `drop;<pressed id>;<id under the pointer>;<pressed window id>;<window id under the pointer>`, also over no element or on Escape (see [Drag and drop](#drag-and-drop)), and takes keys for one window (`drag.<window id>!<id>`). `1` sent the two element ids alone and had no keys for one window. Needs the NUI element hit test, and the knobs `nui.enabled` and `nui.drag` |
| `cx_cap_timer` | `1`: the client draws the timers declared in `timer.<id>` lines over NUI elements (see [Element overlays](#element-overlays)). This and the next three need the NUI element hit test, and `nui.enabled` on |
| `cx_cap_flipbook` | `1`: the client plays the flipbooks and flashes of `flip.<id>` lines over NUI elements (see [Element overlays](#element-overlays)) |
| `cx_cap_filter` | `1`: a `filter.<input id>` line fades elements out as the player types in that text field (see [Element overlays](#element-overlays)). Needs the NUI text hooks as well |
| `cx_cap_press` | `1`: `press.<id>=0` and `nui.<window id>.press=0` take the press wash and the press sound off (see [Element overlays](#element-overlays)) |
| `cx_cap_textwrap` | `1`: `wrap.<id>=1` breaks the rows of a multi-line text field by CX's rules, and keeps the caret on the row the player sees (see [Text fields that wrap](#text-fields-that-wrap)). Needs the NUI element hit test, the NUI text hooks, and `nui.enabled` on |
| `cx_cap_windowkeys` | `1`: `nui.<window id>.key.<chord>` lines press a window's elements from the keyboard, and a click on an element a `capture.<id>` line names asks for one key (see [Window keys](#window-keys)). `2`: a chord may be on any key, a capture takes any key and the mouse buttons that do not click, and its event carries the hotkey code. Needs the NUI element hit test, and `nui.enabled` on |
| `cx_cap_photomode` | `1`: the player has CX's own photo mode (`photo.enabled` on and its hooks resolved), so a server with a photo camera of its own can leave the camera to the client |
| `cx_cap_place` | `1`: `place.open` lets the player stand a see-through model on the ground and answers with `place;<x>;<y>;<z>;<yaw>` (see [Placing a model](#placing-a-model)). Live only while Alloy draws, so a client with Alloy off never advertises it |
| `cx_cap_policy` | `1`: headless `{"cx_policy": ...}` NUI JSON applies session-scoped policy holds without opening a window, including `PolicySet` text and `{"bind": ...}` live updates (see [Session policy without a window (`cx_policy`)](#session-policy-without-a-window-cx_policy)). Live whenever the window hooks resolved (not gated on `nui.enabled` or `nui.cxjson`, matching `PolicySet`) |
| `cx_cap_map` | `1`: the CX area map & persistent minimap is active (`map.enabled` on and hooks resolved), supporting custom markers (`map.marker.<id>`), custom illustrated map overlays (`map.overlay` / `map.overlay.<area_resref>`), transient pings (`map.ping`), zero-polling server clock sync (`map.time`), header overrides (`map.title` / `map.subtitle`), and click/marker/ping `UiEvent`s (see [Area map & minimap](#area-map--minimap)) |
| `cx_cap_lut` | `1`: 3D color-grading LUTs are active (Alloy capable, HDR resolve configured, and `lut.enabled` on), supporting server-shipped `.txt` (Adobe `.cube`) and `.tga` (2D strip or Hald CLUT) 3D LUTs via `lut.*` knobs, per-area `lut.area.<area_resref>` policy rules, and `cx_lut.2da` (see [Color grading (LUT)](#color-grading-lut)) |
| `cx_cap_snow` | `1`: Alloy draws and `weather.enabled` is on, so the client follows `snow.ground`, `snow.area.<area_resref>` and `cx_snow.2da` (see [Snow on the ground](#snow-on-the-ground)) |
| `cx_cap_nameplate` | `1`: CX overhead nameplates & chat bubbles are active (`nameplate.enabled` on and hooks resolved), integrating with the active UI theme (`ui.look` / `ui.palette` / `ui.motion`) and supporting the `nameplatestyle` JSON policy key and holdable `nameplate.*` styling knobs (see [Nameplates & chat bubbles](#nameplates--chat-bubbles)) |
| `cx_cap_sky` | the version of the CX sky engine that can draw (`1` the first; `2` adds `sky.over.*`, `sky.wind`, `sky.meteors`, `sky.report`, the `fade` of `sky.blend`, `seconds` of `sky.clock`, `rain`/`snow`/`dust` of `sky.weather`, `trail`/`spread`/`light` of `sky.tears` and their fields): Alloy draws on Vulkan, the screen is Alloy's, and the engine has not failed to build on this machine. The `sky.*` lines of [Sky engine](#sky-engine) drive it. The player's `sky.engine` knob is not part of the predicate: a player who switched the engine off still advertises it and keeps the area's sky |

A property is sent only while the capability is live: its hooks resolved and its knob (`nui.enabled`,
`nui.itemicons`, `nui.cards`) is on. **Absent or `0` means the client does not draw it**; send the vanilla version (a plain
image, or none). A new capability adds a `cx_cap_<name>` row here when it ships, and its value rises when its
wire form changes. A knob toggled mid-session advertises the whole set again, a withdrawn capability as `0`; whether the
server keeps the latest value for a repeated name is unconfirmed, so re-read the property when it matters.

#### Older values

A client that sends an older value reads less. Each line says what that value lacks next to the one above it.

`cx_cap_card`:

- `10` had no keys for one window, no `fetch` and no `{timer.<id>}`.
- `9` showed cards on NUI elements only (not stock or CX inventory, container, store, barter or quickbar items), did not match `card.@item:*` prefixes, did not suppress the underlying NUI or stock tooltip when a card matched, and required stringified values for `card.*` / `cardstyle` in `cx_policy`.
- `8` drew a glow that faded in a straight line over rings 1 px wide, a diagonal gradient whose middle corners were an even mix of its two colours, and a pulse on a sine wave: no `glowfalloff`, `glowstep`, `diagmix` or `pulseshape`. It listed none of its ceilings: it made an item for every distinct `@look:` and baked a face for every text size, without limit, and it cut an icon or image resref over 16 characters to 16 without saying so.
- `7` had no `look` field: a card was always drawn in flat colour, never in the game's own GUI art, whatever the player's `ui.look`.
- `6` took no role identifier (`@accent`, `@panelbg/f2`) where a colour goes, and the colours it left alone were fixed: a card drew
  the same greys whatever look and palette the player had chosen.
- `5` always drew the nearest ring of a `glow` at half the colour's opacity: no `glowalpha`.
- `4` took no `@model:<key>` image `src`.
- `3` had no style fields and no `cardstyle`; its spacing, colours, pulse, width range, size ladder, placement and delay were fixed.
- `2` gave `header`, `subtitle`, `headline`, `flavour` and `footer` their own sizes and dimming, and framed `icons` by default.
- `1` had no `card.<prefix>*` keys, no `loading` block and no `[]`.

`cx_cap_modelview`:

- `10` had no `still`: it draws such a view live, and only eight at once. It had no `fitface` either.
- `9` had no `parts` and no `colors`, so a doll could show another head or hair colour only once the creature itself wore it.
- `8` had no `vfx=all`, so it had to be sent the effect rows again each time the target's effects changed.
- `7` took `bg`, `lightcolor` and `lightambient` as numbers only, not as `#RRGGBB` or `#RRGGBBAA`.
- `6` had no `rot` and drew an item in the pose its file was authored in (a sword end-on). It framed a body built from parts on
  bounds the engine does not keep, so `fit` and `fitzone` did nothing with Alloy on and framed a metre-high box with it off. It
  framed everything else on the engine's bounds, which also cover dummies and emitters.
- `5` took only a hand item in `wear`, one at a time.
- `4` drew only a creature (the player or an object id) and played no named animation. It drew a creature whose model is not made
  of body parts as nothing, had no `fit`, and stood its camera at fixed defaults, so a large model overflowed its image.
- `3` showed one view at a time: with two windows open only the last loaded had its doll, and a card or the held image drew
  nothing for `@model:`.
- `2` had no `zoom`, `clip`, `pitch`, `light*`, `dragrange`, `vfxmute`, or body part in a `vfx` row.
- `1` had no `drag` and no `vfx`.

### `PolicySet` lines

| line | meaning |
|---|---|
| `inventory.mode=tabbed` | a key naming a declared knob **holds** it at that value (validated as the knob would validate chat input, and a slider's value outside its range is refused rather than clamped; a bad value is refused and logged). Knobs are denied by default and explicitly opted in via `AllowServer()` / `AllowServerDisableOnly()`: safe live visual, UI, camera, and gameplay knobs in **Graphics**, **Interface**, and **Controls** (for example `vfog.*`, `air.*`, `ui.look`, `actionqueue.*` and `activeeffects.*` (all but their session-only `preview`), `photo.enabled=0` (the old key `free.enabled=0` holds it too), `interact.enabled=0`, `tabtarget.enabled=0`, `silhouette.enabled=0`) are holdable; `hotkeys.enabled` and `snippets.enabled` are disable-only (`0` or release; a server may never force them on); and **General**, **Audio**, **Workshop**, `quality.*` hardware presets, `[restart]` knobs, hidden window coordinates/state, `chat.histsave`, `chat.notify`, `snippets.list`, `lightmap.disk`/`vram`/`hold`, and local-file/diagnostic knobs stay the player's alone. A typeface is held only at a name the client lists, so a font your hak or NWSync supplies is held once that content has loaded (see [Fonts](#fonts)). A key setting, a press-to-bind key or a text key row such as `quickbar.keys`, is never held at Escape or Mouse1-3: a row naming one in any chord is refused whole |
| `inventory.gold.visible=0` | any other key is a component property |
| `inventory.gold.visible=` | an empty value releases the key |
| `inventory.*=` | releases every key under the prefix |
| `drag.<window id>!*=` | releases every key of that family written for that window, in any family whose keys take a `<window id>!`. With a value, a `!*` key is a declaration like any other |
| `*=` | releases everything |

At most 512 lines per message; a larger one is refused whole. The client holds at most 4096 properties, and a new key past that is refused. Knob side effects a hold triggers run on the next
frame, never inside the inbound handler. Every hold and property is **session state**: the
client drops them all at the next login (`HotkeyHandshakeService`), and nothing reaches `cx.cfg`. A module that
wants a policy for the whole session sends it on every login.

The player sees held knobs greyed in `/settings`; `/policy` lists every key the server holds, with the player's own
value beside each held knob; `/knobs` marks them `[server; yours …]`.

### Refused lines: `/policy` says which and why

A line the client does not take is not silent. `/policy` ends with a `refused:` block, one row per key:
`[kind] key=value -- reason`. The kinds are `line` (no `=`, or a message over 512 lines), `knob` (not a knob a server may
hold, or a value it does not take), `card`, `style` (`cardstyle`), `held`, `window` (`nui.<id>.*`), `model`
(`model.<key>.<setting>`) and `property` (any other key a window reads and cannot use). A setting that is out of range is
clamped, not refused; a refusal is a value the client could not read at all, so the default stands.

- One row per key, with the latest reason. A key sent again with a good value, or released, loses its row; `*=` and a
  new login clear them all.
- Bounded: 64 rows and 8192 bytes of text. Key, value and reason are cut at 96, 64 and 160 characters. When a ceiling is
  hit the oldest row goes and the block says how many were dropped.
- Properties are checked when a window reads them, so a bad `model.<key>.zoom` shows up once the image loads, not when
  the line arrives.
- Each row has an event form, `refused;<kind>;<key>;<reason>`, for a later change that sends it to the server as a
  `UiEvent`. Nothing sends it yet.

### `held.image`: an image under the pointer

`held.image=<image>` shows that image centred on the pointer, above every NUI window, and swaps the engine cursor
to `held.cursor` (the `Use` cursor unless the server names another) while it is up. Send it when the player picks something up in a NUI
window, and `held.image=` when they place it. The image never takes a click: the press that places it reaches the
NUI window underneath.

`<image>` is a texture resref, `@item:<hex>`, `@look:<hex>` or `@model:<key>`, spelled as in a NUI image. Any other name (a malformed
resref, a `@model:` with no key, a resref over 16 characters) holds the cursor and draws nothing, and `/policy` lists the value under `held.image`. The image is `held.size` px (32 unless set) for each inventory cell its art fills, at the GUI scale.
A resref may be a TGA, DDS, KTX or PNG. A PNG is drawn `held.size` px on its longer side in its own proportions; one that is interlaced or over 1024 px draws nothing, and the log says so.
A `@model:<key>` is the model view of that key (see [Model views](#model-views)), `held.size` px on its longer side and in the view's own proportions.
It counts toward the 8 live views, and its doll is built when the hold starts and taken down 1.5 s after it ends.

The hold ends on an empty value, on `held.image=` released by `*=`, and at the next login. It also ends by itself, so a
lost empty line cannot leave a ghost:

- when the NUI window the pointer was over as the hold began is closed, even while other NUI windows stay open;
- when no NUI widget has drawn for `held.grace` ms (half a second unless set), which covers a hold that began with the pointer over no NUI window.

A client with `cx_cap_heldimage` absent or `0` ignores the key, so keep the plain NUI drag for it.

#### Optimistic pick

A server a long way off answers a pick late. Declare what a pick shows and CX shows it on the press, before the answer:

| line | meaning |
|---|---|
| `held.pick.<id>=<image>` | pressing the element whose JSON `id` is `<id>` shows `<image>` at once |
| `held.pick.<prefix>*=<image>` | the same for every element whose `id` starts with `<prefix>`; the longest prefix wins, and an exact `<id>` beats a prefix |
| `held.pick.<window id>!<id>=<image>` | the same, exact or `<prefix>*`, for the elements of one window: the one whose NUI window id is `<window id>`. It beats every key without a window |
| `held.confirm=<ms>` | how long to wait for the answer, 50-10000, default 1000 |
| `held.size=<px>` | the held image's size for each inventory cell its art fills, 8-128 at UI scale 1, default 32 |
| `held.cursor=<id>` | the engine cursor (`cursors.2da` `CursorID`) shown while something is held, or `none` to leave the cursor alone, default 25 (`Use`). The stock `Use` art is the same as the default arrow, so name another id, such as 7 (`Attack`), for a change the player sees. The engine takes ids 0 to 293 and ignores a larger one, so a larger value is listed in `/policy` and the default shows |
| `held.grace=<ms>` | how long an unanswered pick outlives a NUI that draws nothing, 0-60000, `0` never drops it, default 500. A hold the server sent itself is not dropped by it: that one lasts until another `held.image` line or the window it began over is gone |
| `held.opacity=<0-1>` | how opaque a confirmed hold is, clamped to 0-1, default 0.9 |
| `held.pickopacity=<0-1>` | how opaque a pick still waiting for the server is, clamped to 0-1, default 0.55 |
| `held.dx=<px>`, `held.dy=<px>` | where the image sits against the pointer: px right and down of dead centre at UI scale 1, clamped to -256..256, default 0 |

Declare them when the window opens, like cards. `<image>` has the forms `held.image` takes. `held.pick.*=` releases every pick,
`held.pick.<window id>!*=` every pick of one window, and an empty value releases one. Only a left press counts, and only on an element with an `id`.

The pick shows as a pending hold: dimmer than a confirmed one, with the same cursor swap. It ends in one of three ways:

- `held.image=<image>` confirms it and replaces the pending image, which may be a different one.
- `held.image=` clears it. Send that when the server refuses the pick.
- No `held.image` line within `held.confirm` ms drops it. Only a line for `held.image` itself answers; a change to any other key does not.

A client without `cx_cap_heldpick` ignores the `held.pick` keys, so keep sending `held.image` as before.

## Fonts

Every `.ttf` a hak, the module or NWSync supplies joins the client's Typeface lists while that content is loaded,
listed under the family name its own name table gives (never its resref), beside the fonts installed on the machine.
The base game's own `.ttf` fonts (Neverwinter Nights EE Default, NWN_Main_Text, JetBrains Mono and the rest) are
listed too, at the top of every list under `default` and `game chat`; a family your content ships under one of their
names replaces the game's files and keeps that place. A loose file in `override/` is not listed. A family you ship in
several files (a regular, a bold, an italic) takes the weight and style rows the way an installed family does, by the
nearest weight; a family of one file draws that file as it is, whatever weight or style is asked. Your family wins over
an installed one of the same name.

Two names stand for whatever copy of a game font wins by resref, a loose one in `override/` included, as they do for the
game itself:

| name | draws |
|---|---|
| `default` | `fnt_default`. CX's own DejaVu Sans stands in for its bold, light and slanted letters, and for the whole font when the file cannot be drawn. |
| `game chat` | `fnt_default_hr` while the player's Large Font option is on, `fnt_default` while it is off. The lists call it "Game chat font". |

So a hak or an `override/` file that replaces `fnt_default` changes every CX window left on `default`, along with the
game's own text. `DejaVu Sans` is listed on every machine, because CX ships it.

The game's classic bitmap fonts are listed with them: any `fnt_*.txi` glyph table whose atlas, a `.dds` or `.tga` of the
same name, draws every letter from A to Z in both cases. Each has one weight and no italic. The game's own go by these
names, and any other goes by its resref:

| resref | listed as |
|---|---|
| `fnt_dialog` | Classic Dialog |
| `fnt_dialog16x16` | Classic Dialog Small |
| `fnt_dialog_big16` | Classic Dialog Medium |
| `fnt_dialog32x32` | Classic Dialog Large |
| `fnt_galahad14` | Classic Galahad |
| `fnt_console` | Classic Console |
| `fnt_13pp_chat01` | Classic Chat |
| `fnt_helvetica` | Classic Helvetica |
| `fnt_stonehenge` | Classic Stonehenge |

Dialog Large, Chat, Helvetica and Stonehenge have a `.txi` in the game's data but no atlas, so they appear only when your
content ships one. An atlas or `.txi` you ship under one of these resrefs replaces the game's. At text size 18 and UI
scale 1 a glyph draws one pixel per GUI pixel its `.txi` asks for, and at larger sizes at the nearest whole multiple, so
letters stay sharp but the text does not grow at every step. A letter the font lacks is drawn from the UI's default font.
Double-byte fonts (`isdoublebyte 1`, the `fnt_dbcs*` files) are not offered.

To make every CX window draw your font, ship it and hold the rows:

```
ui.typeface=Old Fell
ui.weight=700
ui.style=Italic
```

An element the player set to a typeface of its own escapes `ui.typeface`; hold its own rows too (`dialog.typeface=Old Fell`).
A chat window's gear values are not knobs and are not held. A hold that names a family the client does not list is refused,
and `/policy` says so. That refusal is not sent back as a `refused` event: it would tell the server which fonts the player has.

## Item menu

A client advertising `cx_cap_menu` draws the rows you send instead of opening a NUI menu of its own. It draws them
above every NUI window, with its labels in the NUI skin's default font (the first `[[fonts]]` entry of the
`nui_skin.tml` the client loaded, yours over NWSync included) at that font's size and the game's UI scale, with its `spacing_h` between glyphs and, under `pixel_snap`, every glyph on a whole pixel. Send
`menu.look` and `menu.rowheight` so it looks like the NUI menu it replaces; without them it is a plain list in the stock
skin's colours:

| line | meaning |
|---|---|
| `menu.open=<x>;<y>` | open the menu at that point in client pixels; an empty value closes it |
| `menu.open=pointer` | open the menu where the player's pointer is. A server knows which element was pressed but not the pixel, so this is the form to send after a right press on an element |
| `menu.row.<n>=<id>;<label>;<icon>;<enabled>[;<rule>]` | one row, drawn in the order of `<n>`. `<id>` comes back on a pick, `<icon>` is a texture resref and may be empty, and `<enabled>` `0` greys the row. `<rule>` `1` starts a group: a rule is drawn along the row's top. An empty value releases that row |
| `menu.look=<fill>;<edge>;<stripe>;<text>;<hover fill>;<hover edge>;<rule>` | the rows' colours, each `#RRGGBB` or `#RRGGBBAA`, or empty for the stock skin's. Each row is drawn as a list row of its own: the fill, a stripe down its left (`menu.layout` sets its width, 3 units without it), a 1 px edge; the hovered row takes the hover fill and edge. There is no body or frame behind the rows. An empty value gives the stock look back |
| `menu.rowheight=<units>` | the row height in NUI units at UI scale 1, above 0 and at most 128; empty follows the font |
| `menu.layout=<stripe>;<lead>;<icon inset>;<label gap>;<trail>` | the row's geometry in NUI units at UI scale 1, each 0 to 128: the stripe's width, where the icon starts, how far it stands in from the row's top and bottom, the gap before the label, and the room after the longest label. Empty lays rows out from the font |

`menu.look`, `menu.rowheight` and `menu.layout` outlast a closed menu, so send them once per session or with every
open. A group's rule is drawn along its first row's top, with no gap of its own.

Send the rows first, then `menu.open`. A label is cut at 64 characters, an icon name past 16 is dropped, and a menu
carries at most 64 rows; a row with no id or no label is refused and listed in `/policy`. `menu.*=` closes the menu and
releases every row at once, which is also what a new session does.

The player's answer comes back as a [UiEvent](#wire):

- `menu;<row id>` -- that row was picked. The menu closes itself; send the next one when you are ready.
- `menu;` -- the menu was closed with no pick (Escape, or a click away). Nothing moved.

A [card](#cards) declared as `card.@menu:<row id>` shows beside the row while the pointer rests on it, a greyed row
included, so it can say why the row is off. `card.@menu:<prefix>*` covers every row whose id starts so. `@menu:` and the row's id
together are at most 64 bytes, or the row shows no card. Needs `cx_cap_menu` `2` and `cx_cap_card`. The cards are held apart from the
menu: `menu.*=` does not release them.

A client that does not advertise `cx_cap_menu` ignores these keys, so open your own NUI menu for it.

## Drag and drop

A client advertising `cx_cap_drag` carries an item between the elements you declared draggable:

| line | meaning |
|---|---|
| `drag.<id>=1` | the element whose JSON `id` is `<id>` may be dragged; an empty value releases it |
| `drag.<prefix>*=1` | the same for every element whose `id` starts with `<prefix>`; the longest prefix wins, and an exact `<id>` beats a prefix |
| `drag.<window id>!<id>=1` | the same, exact or `<prefix>*`, for the elements of one window: the one whose NUI window id is `<window id>` |

`drag.*=` releases every declaration and `drag.<window id>!*=` every one of that window, so send that when the window closes:
at most 256 `drag` keys are held at once, and as many `held.pick` keys. Once the pointer moves, the image the pressed element drew follows it, above every
NUI window, until the release or an Escape. Declare `held.pick.<id>` for the element to carry another image instead,
such as `@item:<hex>` when the element draws an item over a plate. The image follows the `held.` look keys, at
`held.opacity`, and no `held.confirm` or `held.grace` ends it. A press on a draggable element shows its `held.pick`
image only once the drag moves, so a plain click there shows nothing.

The press that starts a drag still reaches your window as the stock client's click, so it may already have picked the
item. The gesture comes back as one [UiEvent](#wire) at its end:

- `drop;<pressed id>;<id under the pointer>;<pressed window id>;<window id under the pointer>` -- run the pick and the place your click handler already makes, with the
  same checks a click gets.
- `drop;<pressed id>;;<pressed window id>;<window id under the pointer>` -- released over a window of yours, but on none of its
  elements with an `id`: a gap, a label, the frame. Put down any pick the press made, so the window is as it was before the press.
- `drop;<pressed id>;;<pressed window id>;` -- released over none of your windows. Put the pick down too, or take it as "away",
  if letting go outside means something in your window.
- `drop;<pressed id>;;<pressed window id>;!cancel` -- Escape while carrying. Put the pick down and change nothing.
- Nothing at all -- a press and release in place is the click the stock client sent you.

A window id is the one you gave `NuiCreate`, empty for a window without one; over no element an id longer than 51 bytes is cut there.
`cx_cap_drag` `1` ended every form before the window ids, so it cannot tell a release over nothing from an Escape.

A client that does not advertise `cx_cap_drag` sends no `drop`, so keep your click-to-pick, click-to-place entry: it is
what the drop calls anyway.

### Value forms

Booleans `1/0/true/false/on/off/yes/no`; numbers invariant-culture floats; strings verbatim to the end of the line.

### Routes and `UiEvent`

A component action is routed by `<action>.route`:

| value | effect |
|---|---|
| `engine` (default) | the engine's own message, exactly as the stock panel sends it |
| `deny` | nothing is sent; the player is told "The server does not allow that here." |
| `server` | CX sends `UiEvent` `<action>;<oid hex>;<mask hex>;<x>;<y>;<other oid hex>` and does nothing else -- the server decides |

Every `<oid hex>` in a `UiEvent` is the CLIENT's id: the server's own id with `0x80000000` ORed in
(`CNWSMessage::WriteOBJECTIDServer` sets `CGameObjectArray::LISTTYPE_MASK` on every valid id it sends; the engine's
own reader, `ReadOBJECTIDServer`, masks it back off with `& 0x7fffffff`). A server handler does the same before
`StringToObject`. `7f000000` (OBJECT_INVALID) is sent as is.

`server` is the hook point: the server sees exactly what the player tried and can run its own logic (confirm a
drop, move an item by script, refuse with its own message).

## Placing a model

A client advertising `cx_cap_place` shows a see-through model that follows the pointer over the ground until the player puts it down:

```
place.open={"model":"plc_chair","range":10}
```

| field | meaning |
|---|---|
| `model` | the model's resref, 1 to 16 letters, digits or `_` |
| `appearance` | instead of `model`: a row of `placeables.2da`, whose `ModelName` is shown |
| `scale` | the model's size, 0.01 to 100, default 1 |
| `yaw` | its turn at the start in degrees, -360 to 360, counter-clockwise seen from above; at 0, the default, the model stands as its file has it |
| `snap` | the degrees one wheel notch turns it by, 0 to 180, default 15; 0 turns nothing |
| `range` | how far from the player it may be put, in metres, 0 to 1000; no limit when absent |
| `x`, `y`, `z` | all three or none: where it stands until the pointer moves |
| `lift` | metres above the ground at the start, -50 to 50, default 0 |

The wheel turns the ghost, and shift with the wheel lifts it by 0.05 m a notch. The ghost stands on the walkable ground under the
pointer, under water on its bed, and passes over creatures and placeables. Past `range` it is tinted red, and a click there does
nothing. The player's answer comes back as one [UiEvent](#wire), which ends the placement:

- `place;<x>;<y>;<z>;<yaw>` -- a left click. Metres and degrees with three decimals and a point, the lift included in `z`, the yaw from 0 up to 360.
- `place;` -- Escape, a right click, or a ghost that can no longer stand because its area is gone.

`place.open=` ends it with no event, as `place.*=` and a new login do. A second `place.open` replaces the first, also with no event.
To let the player put down several, send `place.open` again after each answer. Send `place.open=` when the player leaves the area.

Clicks and the wheel over a NUI window, a game panel or a CX window stay that window's, and Escape closes an open window first. A
value CX cannot read, a `placeables.2da` row with no model and a model the client does not have are refused, and `/policy` lists them; a refused value
leaves the placement before it alone.

**Check everything again on the server.** The event is what a client says: compare the area, the distance, the ground and the
player's right to build before you create the object, and ignore a `place` you did not ask for. `yaw` turns the model itself, and
a placeable made with facing 90 shows its model unturned: send `yaw` = facing - 90, and create the object with facing = `yaw` + 90. Read a
standing placeable's facing with `GetFacing`: `GetLocation` gives it mirrored (360 - facing).

## Element overlays

CX draws over a NUI element, or leaves something of its own off it, by the `id` the element has in the window's JSON. The
server sends one line and the client animates it: no bind updates while a timer runs.

Every `<id>` below is one of these, and the first that names the element wins:

1. `<window id>!<id>`, the element of one window, by the id you gave `NuiCreate`
2. `<window id>!<prefix>*`, the longest prefix first
3. `<id>`
4. `<prefix>*`, the longest prefix first

Letter case does not matter. The lines are session state like every other: an empty value releases a key, `timer.<prefix>*=`
releases that key and every key that starts so (`timer.slot_*=` also `timer.slot_3`, but not `timer.inv!slot_3`, which starts
with its window), and a new login releases all. A line may come before its window opens. Times count on the
client's clock from the moment the line arrives. A timer, flipbook, press or wrap key is at most 128 bytes, and 256 keys of each
are held; a value the client cannot read is refused and the one before it stays.

An overlay is drawn over the element's rectangle, cut to the part of the window that scrolls it and to what no other window
covers, so a text wider than its element is cut at the element's edges. Nothing is drawn while the element is not. An open
combo list of the same window does not cover an overlay.

### Timers

`timer.<id>=<JSON>`, for a client with `cx_cap_timer`:

```text
timer.slot_3={"left":12000,"total":30000,"format":"seconds","sweep":"#000000A0"}
timer.duel!clock={"left":90000,"at":"t","done":"Time!","bar":{"color":"@accent","h":4}}
```

| field | meaning | default |
|---|---|---|
| `left` | ms left when the line arrives, required, at most 366 days | |
| `total` | ms of the whole time, for the sweep, the bar and counting up | `left` |
| `format` | `clock`: `m:ss`, `h:mm:ss` from an hour. `seconds`: whole seconds. `short`: `45s`, `3m`, `2h`, `1d`. `none`: no text before 0 | `clock` |
| `count` | `down` shows the time left, rounded up. `up` shows the time passed, rounded down, and stops at `total` | `down` |
| `prefix`, `suffix` | text around the time, 32 bytes each | none |
| `done` | the whole text at 0, 64 bytes | the time at 0 |
| `hide` | `true`: nothing is drawn at 0 | `false` |
| `at` | where the text stands: `c`, `t`, `b`, `l`, `r`, `tl`, `tr`, `bl`, `br` | `c` |
| `size` | text size, 0.25-8; `1` is 16 px times the game's UI scale | `1` |
| `color` | text colour: `#RRGGBB`, `#RRGGBBAA` or a role (`@accent`) | white |
| `shadow` | a dark edge behind the text | `true` |
| `sweep` | a colour that shades the share `left`/`total` of the element, cleared clockwise from the top | none |
| `bar` | `{"color":..,"back":..,"h":4,"at":"b"}`: a bar as long as the share left, along the bottom (`b`) or the top (`t`), 1-64 px high | none |
| `paused` | `true`: the time stands still at `left` | `false` |

CX sends nothing when a timer reaches 0: the server owns the expiry. Send the line again to correct or restart it.
`{timer.<id>}` in a card's text shows the same text (see [Text markup](#text-markup)).

### Flipbooks and flashes

`flip.<id>=<JSON>`, for a client with `cx_cap_flipbook`. It plays once from the moment the line arrives, stretched over the
element:

```text
flip.slot_3={"frames":["fx_a1","fx_a2","fx_a3"],"ms":60,"flash":{"color":"#FFFFFF80","ms":300}}
```

| field | meaning | default |
|---|---|---|
| `frames` | 1-32 texture resrefs | none |
| `ms` | ms a frame shows, or an array with one number for each frame, 1-60000 | `80` |
| `loop` | `1`: starts over after the last frame, until released | `0` |
| `hold` | `1`: the last frame stays | `0` |
| `tint` | a colour the frames are multiplied by | white |
| `flash` | `{"color":..,"ms":400}`: the colour fades out over the element once. Without `frames` it is all that is drawn. Left out while the player's `ui.motion` is `off` | none |

### Live filters

`filter.<input id>=<JSON>`, for a client with `cx_cap_filter`. As the player types in the text field `<input id>`, elements that do
not match are drawn faded, at once and in place, with no message to the server:

```text
filter.search={"target":"slot_*","text":{"slot_1":"long sword fire","slot_2":"short sword"},"fade":0.15}
```

| field | meaning | default |
|---|---|---|
| `target` | `<prefix>*`: the elements of the field's own window it covers, required | |
| `text` | the search words of each element by its id, in lower case, required | |
| `fade` | the opacity of an element that does not match, 0-1 | `0.15` |

An element matches when its words contain every word typed. An element `target` covers and `text` leaves out matches nothing. An
empty field shows all. A faded element shows no card and still takes clicks. At most 512 entries and 48,000 bytes, and 16
filters at once; more is refused.

### No press feedback

`press.<id>=0` takes CX's press wash and press sound off an element, and `nui.<window id>.press=0` off a whole window
(`cx_cap_press`). `press.<id>=1` keeps them for an element of such a window.

### Text fields that wrap

`wrap.<id>=1` lays out the multi-line text field `<id>` by CX's rows (`cx_cap_textwrap`):

- A row breaks after its last space, or inside a word that is wider than the field. No letter is cut at the edge.
- Up, Down, Home, End and a click go by the rows on the screen, and the four keys select while Shift is held. Ctrl+Home and
  Ctrl+End go to the start and the end of the text.
- The field scrolls to the caret after a key or a paste.

The text itself gains no newline, so the bind's value and the field's length limit stay as they were. A line break the player typed
is still a line break. At a wrapped row's end the caret stands before the row's last character: the place after it is the start
of the next row. `wrap.<id>=0` leaves a field out that a `<prefix>*` key names. A text over 65,536 bytes wraps as it does without
the key.

A stock client wraps a multi-line field too, unless its JSON has `"wordwrap": false`. `wrap.<id>=1` wraps a field with that flag
as well. Without the key the last letter of a row inside a long word is cut, selected text can move to
another row, Home and End go to the ends of the whole text, and Up and Down can skip a row. A server needs no line breaks
of its own for clients without CX.

## Cards

A card is a panel CX draws beside a NUI element — or beside an item in the stock or CX inventory, container, store,
barter or quickbar windows — while the pointer rests on it: an item's details, a comparison, any text and icons the
server wants shown. The server declares it once, in a `card.<key>` line of `PolicySet` or `cx_policy`, when the window
opens or the item is presented. Never send one on hover; where there are too many to send ahead, let CX
[ask for each](#cards-sent-on-demand). CX lays out what the line says and adds no design of its own.

A client that does not advertise `cx_cap_card` draws no cards. From `cx_cap_card` `10` on, CX automatically suppresses
the underlying NUI tooltip (`nk_tooltip`), stock game-window tooltip bubble, or CX inventory/quickbar tooltip whenever a
non-empty card matches the hovered target, so a server can keep a vanilla fallback tooltip on the same element without
double tooltips. Older clients (`cx_cap_card` 9 and below) did not hide NUI tooltips under a card.

### Keys

A card is found by the element or item the pointer is over. CX tries these keys in order and draws the first card it finds:

| line | matches |
|---|---|
| `card.<window id>!<id>#<row>`, `card.<window id>!<id>`, `card.<window id>!<prefix>*` | the elements of one window: the one whose NUI window id is `<window id>`. Tried first, in this order |
| `card.<id>#<row>` | the element whose JSON `id` is `<id>`, in row `<row>` (counted from 0) of the list that holds it |
| `card.<id>` | the element whose JSON `id` is `<id>`, in any row |
| `card.@item:<hex>` | an element drawing that item's `@item:` image, or that item in a stock or CX inventory, container, store, barter or quickbar slot |
| `card.@item:*` | wildcard/placeholder fallback for any `@item:<hex>` with no exact card (exact `card.@item:<hex>` wins; `card.@item:<hex>=[]` opts an item out) |
| `card.@look:<hex>` | an element that draws that `@look:` image |
| `card.<prefix>*` | an element whose JSON `id` starts with `<prefix>`: the longest declared prefix wins. Tried last |
| `card.@menu:<row id>` | the row of the [item menu](#item-menu) with that id |

- The element's `id` is the token. A stock client ignores it. Give each element that has a card its own `id`: the
  last element to declare a duplicate wins.
- A list builds its row template once, so every row shares one `id`. Use `<id>#<row>` for a card per row and `<id>`
  for the rest.
- `<hex>` of an `@item:` key is the item's `ObjectToString`, lowercase, with no leading zeros.
- A `@look:` key matches on its first 96 bytes, which is as much of the image name as CX keeps.
- Keys compare without regard to case, so ids that differ only by case share a card. A key is at most 96 bytes, its
  `<window id>!` included, and a client holds at most 256, besides the [cards sent on demand](#cards-sent-on-demand).

`card.<key>=[]` (an array of no cards) declares that the key has no card. It is a held key like any other, and it ends the
search: a matching `card.<prefix>*` does not show for that element. An empty value is not that. It releases the key.

A new `card.<key>` line replaces the cards of that key. An empty value, `card.*=` and a new login clear them. A
declaration CX refuses is logged, and its key keeps no card.

### The value

The value is JSON, on one line (a line break inside a text is the JSON escape `\n`), in UTF-8, at most 12,000 bytes.
It is one card object or an array of one to four. Several cards draw side by side, left to right, in the order
declared. A field CX does not know is ignored. A field it knows with the wrong type, a colour that does not parse or
a count or length over a limit (see [Limits](#limits)) is **refused**, and the whole line with it. A size that has a range is
**clamped** into it instead.

A colour is `"#RRGGBB"` or `"#RRGGBBAA"`, or in a card, a style and a `<c=>` markup tag a **role identifier**: `"@accent"`, or `"@accent/80"` for
a hex opacity (see [Style](#style)). Anything else is not a colour: not `#RGB`, not `0x` and not a number. Every colour a server sends reads the
same way, in a card, a style, a `<c=>` markup tag and a model view's `bg`, `lightcolor` and `lightambient`; the model view settings also keep their
number forms and take no role identifier. No other key a server sends is a colour: the `nui.<id>.*` render keys, the inventory and held-image keys take numbers and text, and the swatch
knobs (a colour written without the `#`) are the player's alone.

| card field | meaning |
|---|---|
| `width` | design px, clamped to the style's range (160-480 unless it says otherwise), default 300 |
| `bg` | a colour, or `{"from": colour, "to": colour, "dir": "v" or "h"}` for a gradient (`v`: top to bottom, the default) |
| `border` | the frame, a colour (see [Style](#style) for its thickness and edges) |
| `tab` | a label on a tab above the card's top left corner |
| `tabcolor` | the tab's background colour |
| `item` | the item's hex id, for `{item.name}` and `{item.stack}` in this card; without it they use the item the element draws as an `@item:` image |
| `blocks` | the blocks, drawn top to bottom |
| `images` | up to 4 images placed against a corner: `src`, `w`, `h` (px, clamped to 1-1024, default the style's `imagesize`, 64), `at` (`tl`, `tr`, `bl`, `br`, `t`, `b`, `l`, `r`, `c`, default `tr`; any other value is refused), `alpha` (0-1, default 1), `dx`, `dy` (px right and down from the corner, clamped to -1024..1024; a push out of the card makes the image overflow it), `crop` (`[left, top, width, height]` as fractions of a texture's width and height from its top-left corner: only that part is drawn, stretched to `w` x `h`. `[0, 0, 1, 0.78125]` is a portrait's painting without the filler under it. Every value 0-1, width and height above 0, inside the texture; anything else is refused, and so is a crop on an `@` image) |

Every block has a `type`. Text blocks read `text` (markup, below), `size` (default 1), `color`, `dim`, `italic`, `weight`
(100 to 900), `style` (`normal` or `italic`) and `pulse`, all off unless declared. `style` draws the typeface's own
italic or upright letters; `italic` slants them, as `<i>` does; the fields a type reads are listed here.

| type | draws | fields |
|---|---|---|
| `text` | wrapped text | `text` |
| `status` | an icon beside wrapped text | `icon`, `text`, `px` (icon size, clamped to 4-256, default the style's `statuspx`, 22), `frame` (a frame round the icon) |
| `divider` | a thin rule across the full card | `color` |
| `icons` | a row of icons, wrapping | `icons` (up to 16 names, more is refused), `px` (clamped to 4-256, default the style's `iconspx`, 28), `frame` (a frame round each icon) |
| `section` | blocks on a tinted band across the full card | `blocks`, `tint` |
| `footer` | a band at the foot: `left` text and `right` text on one line | `left`, `right`, `tint`, `size` |

- `size` is a multiple of the player's text size, snapped to the style's `sizes` (0.7, 0.85, 1, 1.15, 1.3, 1.6 or 2 unless it says otherwise).
- `dim` lowers the colour's opacity to the style's `dimalpha` (60%).
- `pulse` fades the block's text between the style's `pulsemin` (35%) and full opacity every `pulseperiod` (1.2 s). `loading` is a `text` block with `pulse` on.
- A `section` holds blocks, and sections nest two deep.
- A block with an unknown `type` draws as `text`. With no `text` it draws nothing.

### Style

Every look value of a card is a field of the style. A server that sets none gets a card in the player's own look (see below). The
same fields can sit on a card (for that card), or in one `cardstyle=<JSON object>` line (for every card). A card's own field beats
the style's, and the style's beats the default. `cardstyle` can come before or after the card lines: cards already held are laid
out again against it. `cardstyle=` restores the defaults and so does `*=`; `card.*=` leaves the style alone. A style CX refuses is
logged and the defaults apply. Lengths are design px (they scale with the UI), colours are `#RRGGBB` or `#RRGGBBAA`, and a length
outside its range is clamped.

**Colours follow the player's look.** The player picks one look for every CX window with two knobs: `ui.look` (`native`, the game's own
GUI art, or `flat`) and `ui.palette` (`slate`, `ember`, `moss`, `wine`, `ash`). A colour field a server does not set follows that choice,
so a card sits in the same chrome as the rest of CX: `color` is the look's text colour, `bg` its panel background at the same opacity as
before, `border` its border, `frameline` its edge highlight and `tabcolor` its darkest ground. The washes are unchanged: `divider`,
`footerband`, `framefill` and `dimcolor` are the same translucent white and black whatever the look. A field the server **does** set is
drawn exactly as sent.

**A card can wear the game's own GUI art.** `look` decides: `auto` (the default) follows the player's `ui.look`, `native` asks for the art
whatever the player chose, `flat` asks for colour. It sits in `cardstyle` or on one card, not on a block -- the art is the card's ground,
not a line's. Drawn native, the card's background and border are the stock window art (`nui_windowh`, nine-sliced with the engine's
insets), its tab is the stock header art, and a framed icon's box is the window art again, so **`bg`, `border`, `border2`, `corners`,
`glow`, `framefill` and `frameline` are ignored**: whatever colours the server set for those are not drawn. Everything else still
applies -- text and run colours (roles included), `shadow` under the glyphs, every spacing, size and placement field, `divider`,
`footerband` and a `section` tint. If the art is missing (a client whose GUI haks do not carry it), the card falls back to flat colour
with the colours as sent, as every other CX window does. A client advertising `cx_cap_card` 7 or less ignores `look` and draws flat.

A colour may also name a role instead of a value, so server content moves with the look too: `"@accent"` is the role identifier, and
`"@accent/80"` the same role at a hex opacity (`00`-`ff`). It is resolved every time the card is drawn, so a player changing `ui.look` or
`ui.palette` re-colours the cards on screen. The roles are
`@panelbg`, `@border`, `@headerbg`, `@catbg`, `@subbg`, `@colborder`, `@navon`, `@accent`, `@accent2`, `@input`, `@selected`, `@tx`, `@tx2`,
`@tx3`, `@grip`, `@hi`, `@toggleoff`, `@frame`, `@frame2`, `@track`, `@listbg`, `@masterbg`, `@stripbg`, `@stripborder`, `@warn`, `@off`,
`@badgeframe` and `@ok` (case does not matter). A role no client knows refuses the line, like any bad colour, so send a role only to a
client advertising `cx_cap_card` 7 or better. Both knobs are server-holdable if you would rather decide the look yourself: `PolicySet`
lines `ui.look=native` and `ui.palette=ember`.

| field | meaning | range | default |
|---|---|---|---|
| `width` | the card's width | `minwidth`-`maxwidth` | 300 |
| `minwidth`, `maxwidth` | the range `width` clamps to | 32-2000 | 160, 480 |
| `sizes` | the text sizes `size` and `<s=>` snap to (each a baked face), up to 12 numbers | 0.25-6 | 0.7, 0.85, 1, 1.15, 1.3, 1.6, 2 |
| `pad` | the padding round the card | 0-256 | 10 |
| `gap` | the space after a `status` or `icons` block | 0-256 | 4 |
| `textgap` | the space after a `text` block | 0-256 | 2 |
| `statusgap` | between a `status` icon and its text | 0-256 | 6 |
| `icongap` | between the icons of an `icons` row | 0-256 | 4 |
| `frameinset` | between a frame and its icon | 0-256 | 2 |
| `dividermargin`, `dividerthick` | the space above and below a `divider`, and its thickness | 0-256 | 3, 1 |
| `sectionpad` | the padding inside a `section` band | 0-256 | 6 |
| `footerpad` | the padding above and below a `footer` | 0-256 | 5 |
| `footersplit` | the share of the footer's width the `left` text gets | 0.05-0.95 | 0.62 |
| `statuspx`, `iconspx` | the default icon size of a `status` and an `icons` block | 4-256 | 22, 28 |
| `imagesize` | the default `w` and `h` of an image | 1-1024 | 64 |
| `leading` | line height as a multiple of the text's | 0.5-4 | 1 |
| `slant` | how far italic text leans | -1 to 1 | 0.2 |
| `tabx`, `tabpad`, `tabextra`, `tabdrop` | the tab's left offset, its side padding, the height it adds to the line, and the text's drop from its top | 0-256 | 8, 6, 4, 2 |
| `look` | the chrome the card wears: `auto` (the player's `ui.look`), `native` (the game's GUI art), `flat` (colour) | word | `auto` |
| `color` | the default text colour | colour | `@tx` |
| `bg` | as in the card table above (`dir` also takes `d`, top left to bottom right). Without `to` the fill is flat, and `to` may be clear | colour or object | `@panelbg/f2` |
| `border` | the frame's colour | colour | `@border` |
| `borderw` | the frame's thickness | 0-256, at least 1 px drawn; an empty `sides` draws no frame | 1 |
| `sides` | which edges the frame draws: any of `t r b l` | text | `trbl` |
| `border2`, `border2w`, `border2inset` | a second frame inside the first (a double border): colour, thickness and inset | colour, 0-256, 0-256 | none, 1, 3 |
| `corners`, `cornerlen`, `cornerw` | bracket marks in the four corners: colour, arm length and thickness | colour, 0-256 | none, 12, 2 |
| `glow`, `glowspread`, `glowalpha` | a soft light outside the card: its colour, how many px it spreads, and the share of the colour's opacity the nearest ring has (each ring out is fainter) | colour, 0-64, 0-1 | none, 8, 0.5 |
| `glowfalloff`, `glowstep` | how the rings fade: the exponent of the fade from the nearest ring to the farthest (1 is a straight line, 2 drops faster at first, below 1 holds the light longer), and the width of each ring in screen px (not scaled with the UI) | 0.1-8, 1-16 | 1, 1 |
| `diagmix` | with `dir` `d`, how much of the `to` colour the two middle corners carry: 0 is `from`, 1 is `to`, 0.5 an even mix | 0-1 | 0.5 |
| `shadow`, `shadowdx`, `shadowdy` | a drop shadow under every glyph | colour, -16..16 | none, 1, 1 |
| `divider` | the `divider`'s colour | colour | `#FFFFFF` at 19% |
| `footerband` | the `footer`'s band | colour | `#000000` at 40% |
| `framefill`, `frameline`, `framew` | the fill, line and thickness of an icon's frame | colour, colour, 0-256 | `#000000` at 40%, `@grip/c0`, 1 |
| `tabcolor`, `tabtext` | the tab's background, and its text (the default text colour when absent) | colour | `@masterbg/b0` |
| `dimcolor`, `dimalpha` | what a `dim` block with no colour of its own draws in, and its opacity | colour (RGB used), 0-1 | `#FFFFFF`, 0.6 |
| `pulsemin`, `pulseperiod` | a `pulse` block's faintest opacity, and ms for one full fade out and back | 0-1, 100-60000 | 0.35, 1200 |
| `pulseshape` | the wave the fade follows: `sine`, `triangle` (straight lines up and down) or `square` (full for the first half of the period, then the faintest) | word | `sine` |

The blocks take some of the same fields to override the card for one block: `after` (the space after it), `pad` (a `section` or
`footer`), `margin` and `thick` (a `divider`), `spacing` (an `icons` row's gap, or a `status` icon's), `inset`, `framefill` and
`frameline` (a framed icon), and `align` (`left`, `center`, `right`) on a text or `status`. Images take `alpha` (0-1) and more
anchors: `t`, `b`, `l`, `r` and `c` centre along the edge.

Placement and timing are read from the first card of a key, and from the style when it names none:

| field | meaning | range | default |
|---|---|---|---|
| `side` | the element's edge the cards sit against: `right`, `left`, `above`, `below` | word | `right` |
| `flip` | go to the opposite side when this one has no room | true or false | true |
| `offset` | the distance from the element | -256..256 | 8 |
| `cardgap` | the distance between cards | -256..256 | 8 |
| `align` | along that edge: `start` (tops level with the element, or lefts), `center`, `end` | word | `start` |
| `dx`, `dy` | a further shift right and down | -1000..1000 | 0 |
| `delay` | seconds before a card shows; `0` shows at once, below 0 or absent follows the player's own tooltip delay | -1..30 | the player's |
| `fadein`, `fadeout` | seconds for the fades; below 0 or absent follows the player's | -1..10 | the player's |

The group is kept on screen whatever the placement says.

### Data that arrives late

A server a long way off sends its card lines after the window is open, so the pointer can rest on an element before the
element's card exists. Send one small stand-in per id family when the window opens, and the real cards when they are ready:

- `card.<prefix>*` shows for every element of the family until a better key matches. Give empty cells and slots `card.<id>=[]`, so
  the stand-in does not show for them.
- The card on screen is swapped in place when its key gains a better match, or the key's own line changes. CX redraws it with no hide, no
  new wait and no fade, and places it again if its size changed.
- `{item.name}` and `{item.stack}` fill a stand-in with real data and need no round trip, because the client already knows the item.
- A `pulse` block can mark what is still on its way.

### Cards sent on demand

A window with hundreds of items need not send hundreds of cards. Declare a stand-in with `"fetch": 1`, usually on a
prefix, and CX asks for an element's own card when a player looks at it:

```
card.inv!cell_*={"fetch":1,"blocks":[{"type":"loading","text":"{item.name}"}]}
```

1. The stand-in shows like any other card.
2. Once the pointer has rested on the element for the card's `delay`, CX sends the [UiEvent](#wire)
   `cardfetch;<window id>;<element id>;<row or empty>`. Sweeping over a grid asks for nothing.
3. Answer with the ordinary line for that element: `card.<id>`, `card.<id>#<row>`, either with `<window id>!` in front, or
   `card.@item:<hex>` (or `@look:`) for the image it draws. It replaces the stand-in in place, with no hide and no new wait.

Each element, and each row of a list, is asked for once, whatever the answer. The answers are held apart from the
declared keys, at most 256 of them. The one unused the longest makes room for a new one and is asked for again when the player
returns to it, so answers never use up the declared keys. While a stand-in is held, a line for a new key it covers is held
with the answers, even when CX did not ask for it. An answer to a key you declared yourself replaces that card and stays a
declared key.

When an item changes, send its card again, or release its key (`card.<id>=`): the next look asks for it again. To start
over with many, send their stand-in again: CX drops the answers for the elements it covers and asks for each again on the next
look. `card.*=` and a new login release them all.

`fetch` is `1` or `0`, on a single card object. In an array of cards, or with any other value, the line is refused. An
element with no `id` cannot be named, so its stand-in shows and nothing is asked. A client with `cx_cap_card` `10` or less
ignores `fetch`, so send it the cards themselves.

### Text markup

| markup | effect |
|---|---|
| `<c=#RRGGBB>...</c>` | colour (`#RRGGBBAA` for opacity, or a role: `<c=@accent>`, `<c=@accent/80>`) |
| `<s=1.6>...</s>` | size, snapped to the sizes above |
| `<i>...</i>` | italic: the letters are slanted, unless the player's face is already italic |
| `<b>...</b>` | bold: weight 700 |
| `<w=600>...</w>` | weight 100 to 900, the nearest the player's typeface has; a typeface of one weight draws its own |
| `<n>...</n>` | upright, whatever the player's Default style |
| `<icon=NAME>` | an inline icon, as tall as its line |
| `<br>` or a newline | a line break |
| `<<` | a literal `<` |

A tag CX does not know, or one with a value that does not parse, stays in the text as typed. Text wraps at the card's
width. A single word wider than the card runs past its edge.

`{item.name}` and `{item.stack}` in any text, icon name or image `src` become the name and stack size the client
knows for the card's item: its own `item`, or else the one the element draws as an `@item:` image. Both are empty
when the client does not know the item.

`{timer.<id>}` in the same places becomes the text the timer declared as `timer.<id>` shows at that moment, and the card
follows it while it is on screen. It is empty when there is no such timer. Write `<id>` as the timer's key is written.

### Images and icons

An icon or image `src` is a texture resref (up to 16 characters; a longer one refuses the card, and `/policy` lists it), `@item:<hex>`, `@look:<hex>` or `@model:<key>`. `@item:` draws that item's
inventory icon in its own colours. `@look:` draws the icon of an item described by its appearance, in the form a NUI
`@look:` image takes. CX makes one throwaway item for each distinct look the declared cards name, when the declaration
arrives, and ends it when no declared card names the look any more or the card is released. A name that does not resolve
draws nothing, never an error sprite. `@model:<key>` draws the model view of that key stretched to the image's `w` x `h` (see
[Model views](#model-views)); a card names it in an `images` entry or an `icons` row. The doll is built while the card is on screen and
taken down 1.5 s after it is not, so the first frame of a card shows no doll until it has been drawn once.
A key with no stand-in shows nothing meanwhile, and `standin` is not used in a card.

### Limits

These refuse the line (or, for keys held, the new key):

| limit | value |
|---|---|
| cards per key | 4 |
| keys held | 256, besides 256 cards sent on demand, which are never refused for want of room |
| bytes per key | 96 |
| bytes per line | 12,000 |
| blocks per card (sections' blocks included) | 48 |
| section depth | 2 |
| characters per text | 400 |
| runs (styled pieces) per text | 48 |
| icons per `icons` block | 16 |
| images per card | 4 |
| icon name or `src` | 120 characters; a texture resref (no `@` prefix) 16 |
| distinct `@look:` images across the cards held | 64 (a card that would take the cards held past it is refused) |
| distinct text sizes across the cards held | 24 (a card that would take the cards held past it is refused, and a restyle that does drops the card; a size no held card uses is released) |

These are clamped into their range and the card still draws:

| field | range |
|---|---|
| card `width` | the style's `minwidth`-`maxwidth`, 160-480 unless set |
| `px` of a `status` or `icons` block | 4-256 |
| image `w`, `h` | 1-1024 |
| image `dx`, `dy` | -1024 to 1024 |
| `size` of a text | snapped to the nearest of the style's `sizes` |

### Where and when it shows

CX puts the cards to the right of the element, 8 px off it, with their tops level. When they do not fit there it puts
them to the left, and it moves them as far as it takes to stay on screen. The style's `side`, `flip`, `offset`, `align` and
`dx`, `dy` change all of that. A card is drawn above NUI and takes no
input: the pointer and keys go to the window underneath.

A card shows once the pointer has rested on the element for `ui.tipdelay` (or the style's `delay`), and fades in and out with the other CX
tooltips (or the style's `fadein` and `fadeout`). Moving to another element that has a card skips the wait. It hides when the pointer leaves the element,
the window closes, or the list scrolls the element out of view.

`nui.cards` turns cards off. The capability is withdrawn with it. The debug knobs for people building cards and windows
are in `docs/live-harness.md`.

## NUI window render keys

A server sets render properties per NUI window, keyed by the window id it gave `NuiCreate`. Send them only to a client that
advertised `cx_cap_nuirender`. A stock client has no such keys and draws the window unchanged, and so does a CX client with
Alloy off.

| key | meaning |
|---|---|
| `nui.<id>.opacity=0.6` | the whole window, 0-1 |
| `nui.<id>.background=0` | the engine's own title bar, frame and body fill, 0-1. At 0 only the widgets and the server's draw list draw, the window still drags by its hidden title bar, and a press where its hidden close button sits closes it. A `transparent` window keeps its title bar and frame, so they fade too. A window with no title, close or collapse button, `border=false` and `transparent` has nothing to fade, and a server rect the size of the window stays |
| `nui.<id>.fadein=150` | ms from invisible to the window's opacity, from the frame it opens |
| `nui.<id>.fadeout=150` | ms the window takes to fade away after it closes |

The keys are session state like every other `PolicySet` line. `nui.<id>.*=` releases a window's keys.

A fade out draws the window's last frame again, without the images in it: their textures are freed with the window. A
window's own popups (an open combo list) are not in that frame.

## Window keys

For a client with `cx_cap_windowkeys`. `nui.<window id>.key.<chord>=<element id>` lets a key press an element of your window:

```text
nui.confirm.key.enter=btn_ok
nui.confirm.key.escape=btn_cancel
nui.shop.key.ctrl+f=btn_find
```

In the window's own JSON the same lines are `"cx": {"key.enter": "btn_ok", "key.escape": "btn_cancel"}`, and they go when the window
closes. At most 256 lines are held. A window id or an element id takes up to 64 bytes.

A chord is one key with `ctrl+`, `shift+` and `alt+` in front as needed. The keys:

| Name | Key |
|---|---|
| `enter`, `escape`, `space`, `tab`, `0` to `9`, `a` to `z`, `f1` to `f12` | as named. The keypad's Enter is `enter` too |
| `f13` to `f24`, `insert`, `delete`, `home`, `end`, `pageup`, `pagedown`, `left`, `right`, `up`, `down`, `backspace`, `capslock`, `pause`, `printscreen`, `scrolllock`, `numlock` | as named |
| `kp0` to `kp9`, `kpdivide`, `kpmultiply`, `kpminus`, `kpplus`, `kpperiod` | the keypad's, with Num Lock on or off |
| `-`, `[`, `/` and every other printable ASCII character | the key that types it without Shift. `+` is written `plus` |
| `sdl<number>` | any other key, by its SDL keycode in decimal, such as `sdl233` for `é` |

With `cx_cap_windowkeys` = `1` only the first row works, and any other chord is refused. Three characters mean something else in a
line or an event: write `=` as `sdl61` and a plain `*` as `sdl42`, and expect `;` as `sdl59` from a capture.

Right Alt is `alt`, as left Alt is. Windows reports AltGr as left Ctrl with right Alt, and that is `alt` as well, not `ctrl+alt`.
Version 1 took no chord with right Alt.

- The topmost window on screen that declares the chord takes the key. If it has no element of that id, the key goes on to the game.
- A key a window takes goes no further: no hotkey of the game or of CX sees it. Holding it down presses once.
- While a text field has the focus no key presses anything, except plain `enter` and `escape` in a field of a single line. A chat line
  being typed, a dialog of the game's own and a CX window that has the keyboard come first too.

The element's events arrive as they do for a left click, from `mousedown` and `mouseup`, with `click` between them for a button
or an element CX does not find in the layout you sent to `NuiCreate`. They differ from a real click in three ways:

- `NuiGetEventPayload()` is a JSON null, so there is no mouse position, and reading `mouse_btn` gives 0, the left button.
- `NuiGetEventArrayIndex()` is -1, also inside a list.
- A check box, slider or combo box does not change its value.

A press on an element whose `enabled` or `visible` is `false` in the layout does nothing. CX does not read a **bound** `enabled` or
`visible`. Release the key while the element is off, or check the state in your event script.

### Asking for one key

`capture.<id>=1` is for an options window where the player binds a key. A left click on the element starts a wait: CX shows its
"Press a key" box over the element, and the next chord goes no further and comes back as the [UiEvent](#wire)
`keycapture;<window id>;<element id>;<chord>;<code>`. The chord is written as above, the modifiers in the order `ctrl+shift+alt+`. The
code is the decimal number a hotkey on that chord is armed by (`docs/hotkeys-server-contract.md`, "Keycodes"): arm it and the
same press fires it. The click itself still sends its own events.

Any key ends the wait, and so does any mouse button but the left and the right one, with any of Ctrl, Shift and Alt held. A modifier
alone does not. `mouse3` is the middle button, `mouse4` and up the others. A mouse button is a capture's answer only, and a
`nui.<window id>.key.` line refuses it.

- Escape, a click anywhere else or a switch to another program sends `keycapture;<window id>;<element id>;;`, with the chord and the code empty.
  CX's own question whether the server may use a hotkey sends the same when it opens. Escape with a modifier held is a chord like any other.
- The wait comes before a chat line or a text field left open, before the windows of CX and before every key bound in CX or the
  game. A dialog of the game's own and a cutscene come first.
- Version 1 took only the first row of keys above, sent no code and left the `;` before it out: `keycapture;<window id>;<element id>;<chord>`.
  A mouse button ended its wait without a chord.
- If the window closes or the line is released, the wait ends and nothing is sent.

`<id>` takes the four forms of [Element overlays](#element-overlays) and is released the same way, and `capture.<id>=0` takes an
element out of a prefix. At most 256 lines are held. Without a click on such an element CX reports no key at all.

## Model views

`@model:<key>` as the name of a NUI image shows a copy of a creature as a live, animated, lit model on a transparent
background, redrawn every frame by Alloy into the image's own texture. NUI draws it like any other image. Send it only to a
client that advertises `cx_cap_modelview`, and send the plain image (a portrait) to every other one. Alloy draws a model
view and nothing else does, so a client with Alloy off withdraws the capability and no model view draws there.

The same name works as a card's image or icon and as the `held.image` value (see "Where it goes, and how many" below).

The key is any text. CX keeps its first 48 characters, so a longer key never matches its `model.<key>.<setting>` lines:
keep keys short. Its settings are policy lines, `model.<key>.<setting>`, and a client reads them when
the image loads and again whenever the policy changes. A window can open before its lines arrive, so the view shows its
stand-in until they do.

| setting | value | default |
|---|---|---|
| `target` | what the doll shows: `player`; the hex object id of a creature (NWScript `ObjectToString`); `app:<row>`, a row of `appearance.2da` in decimal (0-65535), built with every part, colour and head at 0 (a row the client's `appearance.2da` does not have shows the stand-in); `model:<resref>`, any model by name (1-16 letters, digits and underscores; a model the client does not have shows the stand-in); or `item:<look>`, an item shown on its own, where `<look>` is an `@look:` string or the hex object id of an item the client knows (a look whose base item the client lacks, or whose model files it lacks, shows the stand-in, and so does an id that is not a creature or an item). Empty releases it | no one: the view shows the stand-in |
| `standin` | a texture resref (a TGA, plain or RLE) | nothing: the image is transparent |
| `standinrect` | `x,y,w,h` in the stand-in's own pixels, counted from its top-left corner. Only that part is shown. A rectangle that does not fit inside the stand-in is ignored | the whole stand-in |
| `wear` | an `@look:` string, or the hex object id of an item the client knows, or several of them split on spaces, commas or semicolons. Each goes where its base item fits (a hand, the body, the head, the cloak), in place of what the target wears there. Up to 8 items; the rest are left out and listed by `/policy`. A look the client cannot build, by the checks `target` names, and text that is neither a look nor a hex id are left out and listed by `/policy`. An id the client does not know yet is looked up again every half second, and after 10 s it is listed by `/policy` and no longer looked for until the line is sent again. Empty releases them | nothing |
| `parts` | `name=number,name=number,...`: body parts the doll shows in place of its target's (see Another head, another colour). Empty releases them | the target's |
| `colors` | `skin=n,hair=n,tattoo1=n,tattoo2=n`, any of them: colours the doll shows in place of its target's, each 0-255, a row of that palette. Empty releases them | the target's |
| `size` | `<w>x<h>` pixels, 1-1024 each. Read when the image loads | the stand-in's size, else `256x256` |
| `angle` | the camera's view angle in degrees, 1-170 | `30` |
| `dist` | camera distance from the creature, in metres, 0-1000. The starting distance when `zoom` is set | the distance that fits the whole model (see `fit`) |
| `height` | camera height above the creature's feet, in metres, -1000 to 1000 | the height of the middle of the model (see `fit`) |
| `fit` | `0` stops the framing: a `dist` or `height` that is not set is `4` and `0.9`. A positive number, 0.1-10, frames the model and scales the room left round it, so `1.5` stands the camera further back than `1` | `1` |
| `fitzone` | `lo,hi`: frame only this slice of a creature's height, as fractions with 0 the floor and 1 the top, so `0.75,1` is head and shoulders. The slice is no wider than it is tall, and no wider than the image's shape leaves room for, so a head slice fills a portrait image. A body made of parts is looked at along its head's own axis. `lo` must be below `hi`. Needs a creature target (`player`, an id or `app:`); anything else frames the whole model | the whole model |
| `rot` | `x,y,z`: the model's own turn in degrees, each -360 to 360, about the x axis, then the y, then the z of the view (x right, y toward the viewer, z up). It turns the model, not the camera: `yaw` and `pitch` still move the camera round the turned model, and the doll is framed as it is shown. An item is stood up first (see below); `rot` turns it from there. Anything that is not three numbers is no turn | `0,0,0` |
| `fitface` | `1`: frame a creature's face: its head, wherever on the body it is, with half as much again round it. A body made of parts wears its head as a model of its own, and that is framed. In a creature that is one model (a dragon, a cow, most monsters) the head is the node the `HEAD_NAME` column of their `appearance.2da` row names, else a node with `head` in its name, measured in the standing pose. One with no head, such as an ooze, is framed as if this were not set, so leave `fitzone` out to see it whole | `0` |
| `yaw` | degrees round the creature. `0` sees its right side, `90` its back, `180` its left, `270` its front. Past a full turn it wraps | `0` |
| `drag` | degrees the doll turns for each pixel a left drag that began on the image travels sideways, up to `10`. `0` turns drag off. The turn adds to `yaw` and lasts until the window closes | `0` |
| `bg` | `r,g,b,a`, each 0-1 (a missing one is 0), or a colour: `#RRGGBB` (opaque) or `#RRGGBBAA`. A malformed value is the default | `0,0,0,0` |
| `anim` | `0` leaves the doll still. An animation name (a letter, then letters, digits and underscores, up to 32) plays that animation, any the model has, for example `creadyr` (a combat stance), `ctaunt` or `cconjure1`; a name the model lacks leaves the doll in its rest pose and the client logs it once. Anything else is the creature's own idle. A creature's idle is part of the creature, so changing between the idle and another value rebuilds the doll | `1` |
| `animspeed` | the rate a named animation plays at, 0.05-8 times its own | `1` |
| `animloop` | `0` plays a named animation once and leaves the doll in its rest pose. Any other number loops it | `1` |
| `vfx` | `row[:part],row[:part],...`: the `visualeffects.2da` rows the doll wears, each on a body part (0-255, default 0), up to 16. `0` is the hand node, `1` the impact node, `2`-`11` the ground nodes `monster0`-`monster9`, any other number the root. A row on two parts is worn twice. A part that is not a row, and a row past the end of the client's `visualeffects.2da`, are skipped, logged once and listed by `/policy` (see [Refused lines](#refused-lines-policy-says-which-and-why)). A new value replaces the old set. Empty releases it. `all` on its own (any case) copies the target's effects instead of a list (see Visual effects) | none |
| `vfxmute` | `1` starts none of the sounds the doll's effects carry (their impact one-shot and their looping sound) | `0` |
| `pitch` | degrees the camera tips down in place, -89 to 89. Negative looks up. The camera does not move | `0` |
| `clip` | `near,far`: the camera's clip distances in metres, `near` 0.001 or more, `far` 100000 or less. `near` must be below `far`, or the default stands | `0.1,2000` |
| `zoom` | `min,max`: a scroll over the image moves the camera between these distances in metres (0.01-1000, `min` no greater than `max`). Scroll up comes nearer. The first scroll starts from `dist`. The view takes the scroll, so the window under it does not. No `zoom` means no scroll | none |
| `zoomstep` | metres one scroll notch moves the camera, 0.01-10 | `0.25` |
| `still` | any number but `0` makes the view a picture drawn once, and again when it would look different (see Still views). It takes none of the eight live views | `0` |
| `dragrange` | `min,max` degrees (-360 to 360) the drag turn stays inside, counted from `yaw`: `-45,45` turns a quarter either way and stops. `drag` still sets the speed and `0` still turns the drag off. No `dragrange` turns freely | none |
| `light` | `engine` shows the doll in the engine's character-preview light. `server` shows it in the light the three settings below describe. Anything else is the default | `engine` |
| `lightcolor` | `r,g,b` of a server light, each 0-4, or a colour: `#RRGGBB` or `#RRGGBBAA`, each channel 0-1 as written and the alpha ignored. A malformed colour is the default | `1,1,1` |
| `lightdir` | `x,y,z`: the direction the light comes from, in the view's own frame (x right, y up, z toward the viewer), each -1000 to 1000. It is made unit length; all zero is the default | `0.35,0.5,0.8` |
| `lightambient` | `r,g,b` added whatever the surface faces, each 0-4, or a colour in the same hex form as `lightcolor` | `0.25,0.25,0.25` |

**Framing.** Unless `fit` is `0`, the camera stands where the whole model is in view: the model's bounding box is covered by a
sphere, and the camera is as far from it as that sphere needs at the view `angle`, in the narrower of the image's two directions,
with a tenth to spare. It looks level at the middle of the box, so `yaw` and `pitch` turn the same frame. A `dist` or a `height` the server
sets replaces its half of the framing, a `zoom` replaces the distance once the player scrolls, and the box is read from the
model as built, so a pose that reaches beyond the rest pose, such as a hell hound rearing in `ctaunt`, leaves the frame: raise `fit` for such a doll.
The box is the geometry the doll draws, read from the model files (every mesh that renders, through its node's place in the model), not the engine's bounds, which also hold dummies and emitters. A creature built from body parts (a player race, `MODELTYPE` `P` in `appearance.2da`) has no bounds the engine keeps, so its box comes from its row: standing on the floor,
`HEIGHT` tall and twice `PERSPACE` wide (0.4 of its height when `PERSPACE` is empty). `fit` and `fitzone` work on that box, with Alloy on or off.

**Items stand up.** An item doll is shown the way a person holds it for a look: its longest side vertical, its thinnest side toward the viewer, the middle one across, so a
sword stands tip up with its blade face on. The pose comes from the size of the geometry the item draws, not from a table: a side within 15% of another counts as equal and keeps its
own axis, so a round or nearly cubic item is shown as authored. The engine has no such preview (its item pictures are icons; it lies a dropped item down by a per-base-item
turn about 90 degrees), so this rule is CX's. Use `rot` to change it.

**Stand-in.** The image holds the stand-in until the doll has been built and drawn once, and holds it again when the doll is
taken down. A stand-in of another size than `size` is stretched to it. With no `standin`, the image is transparent, and a
name that fails to load never draws the engine's error sprite. CX adds no stand-in of its own. Portraits (`po_*_h`) work: some
are RLE-compressed TGAs, and the engine's reader decodes them. Use `standinrect` to leave out a blank strip, for example
`0,0,256,400` for a 256x512 portrait whose art fills the top 400 rows.

**Where it goes, and how many.** The name works in any NUI image, a `NuiImage` or a `NuiDrawListImage` (use `NUI_ASPECT_STRETCH`
and a rectangle of the view's shape, so the doll is not distorted), in a card's image or icon, and as the held image. Each view is its own
doll: two windows with `@model:` images each show their own, and a window with several shows them all. Images that name the same key share
its settings, and each image NUI loads for it is a view with a doll. A card or the held image naming a key a window shows has a doll of its own, and may differ in size.

**Eight at once.** At most 8 live model views are alive at the same time across NUI images, cards and the held image, beside up to 32 still ones. A ninth stays
what it was: a NUI image keeps its stand-in and a card or the held image draws nothing, and the client logs the refusal once. A view
is alive while its NUI image is, and a card's or the held image's for 1.5 s after the last frame that drew it, so a card
that is off screen frees its doll. Each doll costs a creature, a scene and a texture of the view's `size`, so keep the views a window
needs small.

**Still views.** `model.<key>.still=1` is made for grids of thumbnails, 24 hairstyles or a page of creatures:

```text
model.hair1.still=1
model.hair1.target=player
model.hair1.size=96x128
model.hair1.yaw=270
model.hair1.fitzone=0.75,1
model.hair1.parts=head=1
```

- CX builds the doll, draws it until its model, textures and shaders are all there, keeps that picture and takes the doll down with its creature,
  scene and items. A still costs one image of its `size` from then on.
- Up to 32 stills are open at once across NUI images, cards and the held image, beside the 8 live views. A 33rd keeps its stand-in and gets its
  picture when another closes. The client logs the first one that had to wait.
- One doll is built a frame and at most 6 stand at once, so a page fills in tile by tile, first come first served, and opening it does not stall the game.
- A still is drawn again when a setting its picture depends on changes, when it is loaded at another `size`, or when a creature target (`player` or an id) changes its look,
  its material values, its held items or its helmet, or when one of those items changes its model or colours or the helmet its material values. It shows its old picture until the new one is there. The same lines sent again draw nothing, except a `wear` or `item:` that names a hex id, which is looked up again.
- Finished pictures are kept, up to 96 of them or 48 MB, least recently used out first. A still that asks for one of them shows it at once, whatever its key is, so
  paging back is instant and two tiles with the same settings and size are drawn once. The pictures go when the player leaves the server.
- An image under another key that opens where a still closed within the last half second shows that one's picture until its own is there. A window that is
  rebuilt with new keys does not blink.
- The idle is the start of the standing animation, the same in every still, so the heads of a page stand level. A named `anim` is shown about half a second in (at `animspeed` 1), or later if the model's files were slow to load. `anim=0` is the rest pose.
- `drag`, `dragrange`, `zoom`, `zoomstep`, `vfx` and `vfxmute` do nothing on a still.
- A picture that could not be finished in 1.5 seconds, because a texture had not loaded, and one with a `wear` id the client does not know yet, is shown as it is and drawn again up to three times.
  When nothing at all could be drawn in four tries, the still shows its stand-in.
- `still` can change while the image is open: `0` or an empty value makes it a live view as soon as one of the eight is free.
- Send `still` with the other lines before the window or in its `cx` block. An image that loads before its `still` line starts out as a live view.

**What follows.** The doll follows the target's body, head, colours and armour as the server sends them, and what the
target holds in either hand: an equip or an unequip shows within a frame. Weapons and shields are copies. CX builds a
throwaway item from the real one's base item, model parts and colours, so the target's own items are never moved,
equipped or freed. The helmet is a copy too, so the doll shows it and its head the moment the target puts it on or takes it off. Closing the window takes the doll down with every copy and its cost with it.

**Targets that are not creatures.** `app:<row>` builds a throwaway creature from the row alone, so a creature type with a body made of
parts (a player race) shows its default parts. `model:<resref>` shows the model itself, with the animations it carries. `item:<look>` shows the item
as the engine draws it on the ground, a composite weapon whole. `wear` and `vfx` apply to the creature targets and `app:`; a `model:` or
`item:` doll has no hands to wear in. A creature whose model lacks a hand node draws that hand's item at its root. Each of these costs
what a creature doll costs.

**Another head, another colour.** `parts` and `colors` change the doll and nothing else, so a window can show the player with a head or a hair colour they have not
chosen yet:

```text
model.me.target=player
model.me.parts=head=12,tail=0
model.me.colors=hair=40
```

They go on last, over the target's own look and over `wear`. Everything they do not name follows the target as it changes. They need a
`target` that is a creature (`player`, an id or `app:`); a `model:` or an `item:` has no body and ignores them. A creature whose model is not
built from body parts has none of the body parts to change.

| name in `parts` | number |
|---|---|
| `neck`, `torso`, `belt`, `pelvis`, `lshoulder`, `rshoulder`, `lbicep`, `rbicep`, `lforearm`, `rforearm`, `lhand`, `rhand`, `lthigh`, `rthigh`, `lshin`, `rshin`, `lfoot`, `rfoot` | the part's model number, 0-65535. It replaces the armour's part there as well as the body's |
| `robe` | the robe's model number, 0-65535. `0` takes the robe off. A robe hides the parts under it, as `parts_robe.2da` says |
| `head` | the head's model number, 0-65535. A helmet still covers it |
| `wings`, `tail` | a row of `wingmodel.2da` or `tailmodel.2da`; `0` is none. A cloak that hides them still does |
| `phenotype` | a row of `phenotype.2da`, 0-255 |

- A number with no model file leaves a gap at that part, as it does in `wear`.
- Of two numbers for one name the last wins.
- An entry with an unknown name, a number out of range or a row the client's table does not have is left out, the others stand, and
  `/policy` lists the first such entry.
- A change dresses the doll again where it stands, as a change of the target does. The doll is not taken down, and the same values sent
  again do nothing. A named `anim` starts over.

**Previewing an item.** `model.<key>.wear` puts items the target does not wear on the doll: any number, split on spaces, commas or
semicolons, each an `@look:` string or the hex id of an item the client knows. An item goes where its base item fits: a weapon or
shield in the hand slot, armour in place of the body, a helmet on the head, a cloak on the back. The last item for a slot wins, and
releasing the key brings back what the target wears. Send an item's look as the `@look:` string the server already builds for
`@look:` icons; a hex id is looked up again twice a second until the client knows the item. Armour takes the item's model parts and
colours (its per-part colours too, from an `@look:`), a cloak its model and colours. A preview costs a throwaway item per hand and
helmet. An `@look:` the client cannot build is left out, never swapped for the engine's stand-in model, and logged once: a base item
the client's `baseitems.2da` lacks, a model file the base item's model type loads and the game does not have (`<class>_<nnn>`, or `<class>_b_<nnn>`, `_m_` and `_t_` for a
composite weapon), a cloak number past the end of `cloakmodel.2da`, or an item visual effect past the end of its table. Armour part numbers are not
checked by CX: the engine's body builder turns each part number into a model file name, skips a part whose file is missing
(the body shows a gap there) and reads its tables with their row counts checked, so a part number past what the game has costs a gap and nothing else. A helmet number with no model leaves the doll as it was.

**Visual effects.** The doll copies the target's looks, not its effects, so it wears none unless `vfx` lists them.
With `vfx=all` the doll wears what its target shows, read from the target's effect list every frame, so the server need not send the line again when
an effect comes or goes. An effect is copied when the client has shown it (one that is hidden, for example while its creature is faded out, is
left out), when it lasts (a one-shot impact is over in a moment and would restart on every hit) and when it has no source object (a beam from another
creature has no end on the doll). An effect with no model of its own counts: the engine shows a colour change or a glow without one. Each effect
brings its row, its body part and its own visual transform, so one the server scaled, moved or turned (`EffectVisualEffect`'s `fScale`,
`vTranslate` and `vRotate`) is worn the same size and in the same place on the doll; an effect a `vfx` list names is worn untransformed, since the
list names rows and nothing else. Several copies of one row on one part are each worn, each with its own transform, as a server that puts a
piece on a character more than once sends them; a copy with the same row, part and transform as one already read counts once. The first 16 are kept. An effect added to the target is added to the
doll. Any other change puts the doll's effects on again, which restarts them: one ending, and also the server editing a transform, which it does by
taking the effect away and adding one with the same row and part. `vfxmute` applies as it does to a list. `all` needs a
creature target (`player` or an id); an `app:` doll has no effects to follow and wears none. The client logs `NuiModelVfx: mirroring N effects from the
target` when the doll changes. The list and the transforms are read at the same offsets on Linux and on Windows, so nothing in this feature is Linux-only.
CX cannot tell a permanent effect from a temporary one, because both reach the client the same way. The server knows,
and lists the ones that belong to the character's look, usually the permanent ones. An effect that adds light, such as
a fire ring, writes its square into the image's alpha as well as its light. Alloy draws a doll that has such a draw twice,
over black and over white, and reads each pixel's coverage from the difference, so on a transparent or translucent `bg` the
fire covers what it lights and the window shows through the rest. With Alloy off the engine draws the doll itself, and a view
that names `vfx` or `wear` on a transparent or translucent `bg` gets the same two passes, so the result is the same. The doll's effects play their sounds where the doll stands, which is not where the player is.

**Lighting.** With Alloy on, a server light shades the doll as texture * (`lightambient` + `lightcolor` * the larger of 0 and the surface
normal dotted with `lightdir`) + what the model glows on its own, in linear light. Every view has its own light. With Alloy off the engine's
character-preview light shades the doll, whatever `light` says, because the engine cannot take another.

A shiny part (a helm, a blade) takes its reflectivity from the texture's alpha and reflects the environment map its creature names. A
creature that names none, or one that does not load, gets the grey the engine bakes in with environment maps off, so the part reads as
plain grey metal.

**Zoom and drag.** `zoom` and `drag` start only on the image's own rectangle, while the doll is built. A drag that began there keeps
turning the doll until the button comes up, wherever the pointer goes, even outside the game window. `dist` is the starting distance; the
player's scroll replaces it until the window closes, and a `zoom` that changes pulls it back inside the new range.

**Limits.** Eight live views and 32 still ones at a time. A card's or the held image's view takes its settings from the same `model.<key>.` lines, but
not `standin`, `standinrect`, `drag` and `zoom`: those need a NUI image to stand in or take the pointer. A creature target
must be a creature the client knows. A `wear` item that fits none of a hand, the body, the head and the cloak is ignored, logged and listed by `/policy`. The engine draws a cloak only
while the client's cloak option is on, so a doll shows none with it off.

## The inventory window's keys

Knobs (all holdable): `inventory.enabled`, `inventory.size`, `inventory.mode`, `inventory.kilograms` (a kilograms tooltip on the weight)
(`tabbed`/`scrolled`), `inventory.search`, `inventory.dragscroll`, `inventory.dropground`, `inventory.clickgrab`, `inventory.movepage` (the
Move page buttons, the box round items and shift-click on a bag), `inventory.sort` (the Sort button, its menu and the locked
places), `inventory.sortby` (`fit`/`kind`/`value`/`weight`/`name`), `inventory.sortfrom` (`topleft`/`topright`/`bottomleft`/`bottomright`),
`inventory.sortcolumns`, `inventory.sortunusable`, `inventory.sortunidentified` (how a sort arranges the items),
`inventory.sortmerge` (put stacks of the same item together before a sort; off by default), `inventory.sortreturn` (a gained item goes back to
the place locked for it), `inventory.movepace` (seconds, 0.5 to 5: the least time between two requests while Sort, Move page or Take all
works through many items, or gained items go back), `inventory.esccontainerfirst`.

An item the player locked is not sold, whatever `inventory.sell` says: the client sends neither the request nor the event, and tells
the player how to unlock it. Hold `inventory.sort=0` and nothing counts as locked. When the player gains a locked item again, the
window moves it back to its place with one `move`, under the same limits as a sort, and at most three times in five minutes for one
place. To find the item it may first have the pages it can be on read, one at a time, also at most three times in five minutes.
Hold `inventory.sortreturn=0` to stop that; `deny` on `inventory.move` stops it too, with no word to the player.

Sort and Move page ask for one thing at a time, a page, a move or a merge, and never sooner than `inventory.movepace` after the last. Once a
move is answered they also wait twice as long as the answer took, up to 5 s, so they slow down with a busy server. Hold a higher
`inventory.movepace` for a server that has many players, hold `inventory.sort=0`, `inventory.movepage=0` or `inventory.takeall=0` to
take a button away, or route `inventory.move`, `inventory.take` and `inventory.put` to `deny`. A sort leaves stacks as they are while
`inventory.merge` is on `deny`. The engine's own merge compares the tag, look, charges, usable properties and the number of other
properties of two stacks, not what those others are, so hold `inventory.sortmerge=0` if your items differ in nothing else. CX does
not ask for a merge when the names or the prices for one differ.

The player can also give a page to a group of items they know by name, which CX matches with the name as shown, its color tokens
taken out. The groups are the player's own (`inventory.group.*` in `cx.cfg`): a server can neither read nor hold them.

Components, each with `.visible` (bool), `.label` (string), `.dx` / `.dy` (design px, the vanilla panel's scale:
one backpack cell is 33):

| id | what |
|---|---|
| `title` | title bar and its text |
| `close` | the close button |
| `refresh` | the refresh button left of the close button: every backpack and container page in view, and the worn slots when no container is open, are asked of the server again (one press a second) |
| `search` | the search box and the clear button in it; a search asks for every page of an open container, one at a time |
| `equip` | the whole equipment area (hiding it hides every slot) |
| `slot.<id>` | one equip slot: `head chest boots arms righthand lefthand cloak leftring rightring neck belt arrows bullets bolts` |
| `backpack` | the item grid |
| `scroll` | the scrollbar of the scrolled mode (in place of the tabs) |
| `tabs` | the page tabs |
| `ac` | the armour class, at the foot of the armour slot |
| `gold`, `weight` | the bottom-bar texts (`gold.label` / `weight.label` are the unit suffixes) |
| `movepage` | the backpack's Move page button, between the weight and the gold; a container's is off with the knob `inventory.movepage` |
| `sort` | the Sort button right of it, which opens the sort menu |
| `goldbutton` | the drop-gold button right of the gold (hidden with `gold`; `.label` is its tooltip); it opens the CX amount prompt |

The loot pane (an open container, attached beside the window) takes `inventory.loot.label`: one title for every
container in place of the container's own name.

Window-wide properties:

| key | effect |
|---|---|
| `inventory.backpack.pages=N` | only pages 1..N are shown, scrolled to, or accept drops (1-6) |
| `inventory.readonly=1` | no drag, no quick-move, no take from a container; the item radial (examine included) still works |
| `ui.skin.<part>=<resref>` | re-point one piece of the game-art skin every CX window wears (see below) |

Actions for `.route`: `inventory.equip`, `inventory.unequip`, `inventory.move`, `inventory.merge`,
`inventory.split` (shift-click a stack: half), `inventory.drop`, `inventory.use`, `inventory.radial` (`x;y` are the
click's screen point for `use` and `radial`), `inventory.barter`, `inventory.gold`, `inventory.quickbar`, and for an open
container `inventory.take` (out of it: to a backpack cell, or `x;y` = `255;255` when the server picks, from a
double-click or ctrl-click) and `inventory.put` (into it, from the backpack or elsewhere in it), and for an open store
`inventory.buy` (a store item dragged onto the window: to the backpack cell under it, `255;255` when that is taken or
the drop is on the frame; `engine` buys it with no confirm, as the stock drop does), and for an open trade
`inventory.reclaim` (an item dragged off the player's own side of the trade onto the window, placed as a bought one is);
items moved together are routed one by one, as `move`, `take` or `put`, and out of a bag into a chest as `take` (`x;y` a
free backpack cell or `255;255`) and then `put`, each once the game's own answer to the one before has come. A route of
`server` sends no such answer: an item then counts as moved once it shows at its cell in an open grid, and the rest are
given up when it has not after 20 seconds, so use `deny` or hold `inventory.movepage=0` where a script moves the items; a
sort sends each of its moves as `move` in the same way, and `deny` on it refuses the sort;
for `move`, `unequip`, `take`, `put`, `buy` and `reclaim` they are the target cell in the wire's form, the game's own: column, and global row counted from each
page's bottom -- the backpack's 6-row pages, a container's 5-row ones -- and `take` / `put` name the container as the
other oid).

World actions -- an item dragged out of the window, or gold carried out of the gold prompt, released over the world --
are resolved by the stock drop rules first, then routed: `inventory.drop` (the ground, at the point), `inventory.use` (a
potion on the player or the player's associate, in the world or on their party-bar portrait), `inventory.barter` (a backpack item on another creature), `inventory.gold` (the ground, a
creature, a placeable, the grid of an open placeable container or a usable ground item), `inventory.sell` (a backpack item released over an open store's item
box; `engine` sells it with no confirm, as the stock drop does), `inventory.offer` (a backpack item released over the
player's side of an open trade; `engine` offers it at the cell under the point, as the stock drop does). `deny` on `inventory.gold` also refuses the gold button itself. Their
`server` event appends the world point:
`<action>;<oid hex>;<mask hex>;<amount>;0;<target oid hex>;<x>;<y>;<z>` (the item and its source slot mask; for gold
the oid is the target and `amount` the gold; `7f000000` = the ground). An item released over a quickbar button routes
`inventory.quickbar` with the button's slot (0-35, three rows of 12) in `amount`; `engine` assigns it as the stock
quickbar's own drop does. An item dragged out of a container drops or is used like a worn one (no barter, no quickbar,
as the stock drag).

### The skin

The native look dresses every CX window from one set of parts, so one key re-points a piece everywhere it is drawn.
The common chrome, NUI's own art with the insets the engine draws it at (the button hover face insets 7 px, the rest
3 px; the scrollbar thumb is a sub-rect of `nui_scrollv` tiled down the bar):

`frame header tab button buttonhot buttonon buttononhot close edit trough thumb up down slider`

Then the parts a window brings of its own -- the inventory's `cell slot gold goldhot goldcursor lootcell
sil.<slot id>`, the quickbar's `slot grip`:

```
ui.skin.frame=my_window
ui.skin.sil.head=my_helm_ghost
```

A skin part the client does not have refuses the **whole** skin (logged with every missing name, a notice on
screen, the window draws its flat look): alias only art you ship (research: CX-152).

## Palettes

The flat look's colours are a palette: a built-in one, the player's Custom one, or one your content ships. A palette
is a text file named `cxpal_<id>.txt` -- `<id>` 1-10 of `a-z`, `0-9` and `_`, so the resref fits the engine's 16 --
in a hak, the module or NWSync (plain `.txt` is restype 10, which `nwn_erf` and `nwn_nwsync_write` both carry). The
client lists every one it can see when a module loads or an NWSync manifest changes, and offers each under
Interface > Look > Palette by its `name`.

```
# lines are key=value; # starts a comment
name=Westmarch
base=ember            # optional: a built-in palette the roles you leave out come from (slate when absent)
accent=#8a5a2b
panelbg=#140e0a
tx=#efe2c8
```

Every other key is a role, the same lowercase names a card colour takes after `@` ([Style](#style)), each with a
`#RRGGBB` or `#RRGGBBAA` colour (alpha scales each flat surface's opacity; `#RRGGBB` is opaque). A file with one bad line is refused whole and logged; the player keeps their palette. To make it
the session's palette, hold the knob: `PolicySet` line `ui.palette=westmarch`. A client that has not found the file
yet draws Slate until it does. Your content wins over a player's own `override/cxpal_<id>.txt` of the same id, as
it does for every resource.

Players make palettes too: Custom under Look edits every role (including alpha), *Save to override folder* writes
`override/cxpal_<id>.txt`, and *Copy palette to clipboard* gives the same text to share (opaque roles write `#rrggbb`
and translucent roles write `#rrggbbaa`); a file dropped into
`override/` is listed on the next module load.

## Day and night

A server that runs its own day/night system can switch the client's dawn/dusk shaping off and have the
transition done its way:

```
daynight.server=1
```

A component property, not a knob: the day/night renderer knobs stay the player's (only `vfog.*` is holdable, see
[Volumetric fog](#volumetric-fog)). Send nothing and the client keeps
vanilla's shaping exactly, which is what vanilla content is built against.

Vanilla crossfades the area's two palettes -- ambient, diffuse, fog colour, fog amount -- over the module's
dawn and dusk hour, and shapes the result: direct light scaled by `|2t-1|`, so it is gone at the midpoint;
half the missing light moved into ambient; shadows faded out and back in; the light's body switched from sun
to moon at the midpoint, while the shadows are invisible. Two fixed palettes need that. A server computing
its own twilight gets it on top of its own curve, at the engine's whole hours.

While the key is held:

- **No midpoint dip.** Direct light and shadows stay at full strength across the whole transition, and
  nothing is added to ambient.
- **No flip-back, and no restart.** The dawn-hour state arriving on an area already lit for day does not put
  it back to night: the transition crossfades from what is on screen, so a state that only repeats what the
  area shows is a visual no-op. A repeated time-of-day state or a second `Area_ChangeDayNight` cannot rewind
  the transition either (see the clock below).
- **No pop at the body change.** The light direction turns along the short arc from one body to the other
  over the transition instead of cutting at the midpoint.
- **Cuts become crossfades.** A palette change that arrives with no fade of its own -- the client re-applying
  a whole palette, or a transition cut short -- crossfades over **0.5 s** from what is on screen. Changes
  that do carry a fade keep the server's own length, as they already do.
- **The beam tint follows dusk down** instead of running negative for the hour.

### The transition clock

Within one transition the clock's **fraction** never decreases: a rewound clock is written back, and the
clock written is the engine's own, the same one the skybox crossfade and the tile day/night animations read.
That is the point -- all three stay in step with the light instead of replaying with it. The flip side is
that owned mode does move an engine field, so "the engine's own clock, untouched" is not true here.

The hold is a fraction, not an elapsed time, so a server that changes a transition's **length** changes how
much wall-clock time is left. A 20-minute dusk half done, re-sent as a 10-second one, finishes in 5 seconds
rather than 10 minutes; the same dusk re-sent as a 20-minute one takes 10 more minutes. How long a transition
takes is the server's to say. What owned mode refuses is being sent back to the start.

### What does not change

The skybox crossfade, the ambient sounds, the tile day/night animations, the area's `isNight` flag and the
shadow-light count are all still the engine's, driven by the clock above. So are fades the server sends:
while a light-direction or colour fade is in flight it wins for those frames, because it is the server's own
instruction. The lightning flash keeps its own dimming of the shadow tint, because outside a transition owned
mode does not write that global at all. And taking the key mid-transition is not a jump -- the client starts
from the shaped value it was showing and crossfades on from there.

The price is native work per transition frame: re-applying the light runs the engine's own setters, and those
build console-command text and interpret it (two `sprintf`s and two parses for the sun's colours, two more
for the fog). It is the same path the engine's own transition takes, once more per frame, and it buys the
whole of the above. Outside a transition and outside a cut crossfade nothing is pushed at all.

The server end of the same problem is running one day/night clock instead of two. Nothing here replaces that;
it stops the client fighting a server that has its own.

## Volumetric fog

A server can pick the fog its players see. The `vfog` group is holdable whole:

```
vfog.enabled=1
vfog.haze=0.1
```

`vfog.enabled=1` replaces the fog with a lit volume: sunlight falls through it in shafts, lamps glow in it and its
haze drifts on the area's wind. It is built from what the area already sends -- the fog colour, start and end, the
day/night state, the sun and the lights -- so no content changes with it. The far fog still hides everything at eye
level past the area's fog end, as the stock fog does, so a module's clip distance means what it did; above the ground it
thins away by degrees (`vfog.top`, `vfog.aerial`) and the sky shows through it, and what rises out of it stays drawn
out to `vfog.farview`. `vfog.*=` hands every key
back to the player, and a server that sends nothing leaves the player's own choice; the switch is off by default.

The volume costs GPU time, and how much is the player's call through their effects quality (`vfog.quality` ladders on
it). Holding `vfog.quality` overrides that call; hold the switch and the look, and leave the detail to the player.

In single player an area can carry its own fog as `cx.vfog.*` local variables ([Holdable Settings Reference](https://nwncxee.github.io/cx/server/holdable-settings/#single-player-area-variables-and-moonglow-plugin)). A server
wanting fog per area sends the lines above from its extender when a player enters the area.

## Sky engine

When a client advertises `cx_cap_sky` 1 or more, a server can replace the area's sky dome with CX's own: an atmosphere,
volumetric clouds and weather, a sun, a moon with phases, a turning star field, lightning, a comet and the Tears of
Selune. The server says where the bodies are and how fast they turn; the client turns them and eases the weather between
states, so a clock needs one line per change, not one per frame.

| key | value | meaning |
|---|---|---|
| `sky.driver` | `server` \| `none` | `server` draws the engine while the player's `sky.engine` knob is `auto` (the default) |
| `sky.profile.<id>` | JSON object of schema fields | a named look; id 1..32 of `a-z0-9_`, at most 16 held. Fields and ranges are the generated table in `wiki/docs/server/sky-engine-fields.md` (`tools/sky/schema.tsv`); engine-written state fields are refused |
| `sky.over.<id>` | `{"fields","weight","fade","order","ease"}` | `fields` (schema fields, as a profile) laid over the drawn blend at `weight` 0..1 (default 1), eased from what shows over `fade` s, `ease` `smooth`\|`linear`; lowest `order` first, then arrival. At most 16; ids as a profile's; a field a new line omits fades out; an empty value removes it at once |
| `sky.blend` | `{"a","b","w","fade"}` | profile `a` blended toward `b` (default `a`) by `w` 0..1 (default 0), eased from what is on screen over `fade` s; an id with no profile draws the defaults. An id may name a look; a profile sent under the same id wins over it |
| `sky.look` | a look's id, a plain word (ASCII case ignored) | draw one of the looks of `cx_skylooks.2da` (below), as `sky.blend={"a":"<id>"}` would. While held it wins over `sky.blend`, which is kept. An id the looks do not hold is refused with the held ids in the reason. A local `sky.look` or `sky.blend` hides the server's lines for both |
| `sky.clock` | `{"hour","rate","seconds"}` | game hour now; it advances `rate` game hours per real second. `seconds` is a shared count of real seconds that places everything the engine animates alike on every client. With no line the hour is 12 and still |
| `sky.sun`, `sky.moon` | `{"dir","axis","rate","at"}`, moon adds `"phase"` 0..1 | the body is at `dir` at game hour `at` and turns `rate` rad per game hour about `axis`. With `dir`: `axis` defaults to the south pole `[0,-0.866,-0.5]` (a positive rate moves east to west), `rate` to 0, `at` to the clock's hour on arrival. Without `dir` (or with no line) the body keeps the built-in arc, a turn a day with the sun at `[0,-0.5,0.866]` at 12 and the moon 5 degrees nearer the pole than opposite it, and the fields given change it. The moon with no line, or with no phase, is full (0.5); a negative phase draws no moon and no Tears. Her face is lit from her phase wherever she stands, unless the line gives both `dir` and `phase`: then the sun lights her where it stands |
| `sky.stars` | `{"axis","angle","rate","at"}` | the star field's turn, `angle` at hour `at`; `axis` defaults to `[0,0.866,0.5]`, which turns the stars with the built-in sun at a positive rate. With `angle`, `rate` defaults to 0 and `at` to the clock's hour; without it (or with no line) the field keeps the built-in turn, 0 at 12 and a turn a day |
| `sky.scene` | `{"sun","moon","phase","stars","cover","storm","tint"}` | a still sky set by hand: `sun`, `moon` `[azimuth, elevation]` in degrees (azimuth clockwise from north, elevation -90..90), `phase` 0..1 or negative for no moon, `stars` a turn in degrees, `cover`, `storm` 0..1 and `tint` RGB applied at once. A field it names overrides the matching fine key while the line is held; each line is the whole scene |
| `sky.wind` | `{"from","speed","way","was","fade"}` | the wind that carries the clouds: `from` degrees clockwise from north, `speed` 0..120 m/s, `way` km come so far, `was` the `[from, speed]` it eases from over `fade` s |
| `sky.meteors` | `{"rate","radiant","light","seed","count","fade"}` | a shower: `rate` 0..240 a minute, `radiant` a direction in the star field's frame (absent: every way), `light` 0..4, `count` fallen so far |
| `sky.weather` | `{"cover","storm","rain","snow","dust","tint","fade"}` | eases from what is on screen to the targets over `fade` s; an omitted field keeps its target |
| `sky.flash` | `{"power","azimuth","kind","thunder","hold","seed","seconds"}` | a strike request to the storm system (`Weather.Storm`), taken once within 1 s of arrival: `kind` `bolt`\|`sheet`\|`any`, `azimuth` degrees clockwise from north (absent: in view), `thunder` false when the server plays its own. `hold` pins the strike at its peak with no new thunder; a line of only `hold` strikes nothing. A line no storm system takes (thunderstorms off) draws the engine's own sheet, `seconds` long (0.5 by default), falling as `(1-t)^2`. The same line again while it shows is the same strike |
| `sky.tears` | `{"on","seed","trail","spread","light"}` | the Tears of Selune: on (seed 0) with no line; `on` defaults to true and `seed` to 0, `{"on":false}` hides them. `trail` -180..180 degrees behind her along her path (0: round her), `spread` 0.1..12, `light` 0..4 |
| `sky.comet` | `{"seed","seconds","brightness","start"}` | one comet over `seconds`, starting `start` s from arrival |
| `sky.report` | a whole number >= 0 | answered in device properties: `cx_sky_state` (1 idle, 2 drawing, 3 switched off, 4 failed), `cx_sky_refused` (server lines refused since the last), `cx_sky_held` (FNV-1a 32 with the top bit dropped, over the server's held lines as `key=value\n` sorted by key, without `sky.flash`, `sky.comet`, `sky.report`), then `cx_sky_report`, the number asked |

Directions are in the area's frame (x east, y north, z up) and are normalised; angles are radians. An empty value
releases a key, `sky.*=` releases the group. The `sky.*` lines are session state, cleared at login with the rest of
the policy.

A refused line (unknown key or field, bad JSON, out of range, the 17th profile) changes nothing and is listed under
`refused:` in `/policy` as kind `property` with its reason. The group is quiet: an applied line writes nothing to
the client log, because a weather script may send one a minute.

The player's `/sky <key>=<value>` sets a local line, which overrides the server's line for the same key until
`/sky clear` (or an empty local value). The server's line is still validated, refused or kept while overridden, and
takes over again when the local one goes. `/sky sun|moon|stars|weather ...` merge fields into the player's local
`sky.scene` line (the merge is Rust's, `SkySession::local_scene`), `/sky hour` sets a local `sky.clock`, and `/sky
flash|comet|tears` send those keys locally. `/sky look <id>` sets a local `sky.look`, which hides the server's
`sky.look` and `sky.blend` alike (the two decide together what draws), and `/sky look` or `/sky looks` prints where
the looks came from, each refusal, and the looks (`LookSet::report` and `LookSet::list`). `/sky` alone prints the
state, marks a drawn look `(built-in)`, `(sent profile)` or `(missing: defaults)`, and says where the looks came from.
The `sky.engine` knob (`auto`, `on`,
`off`) is the player's and is not holdable. Where it draws, the engine replaces every sky role of the area except the
fog-tinted band; interiors keep their stock drawing. Rationale: ADR-0068.

### Looks (`cx_skylooks.2da`)

A look is a named profile the client holds without a server sending it. The looks are one 2DA V2.0, resref
`cx_skylooks`: CX embeds its own (`tools/sky/cx_skylooks.2da`, `include_str!` in `cx_core::alloy::sky::looks`), and
the file the game's resource order finds first (module, hak, override, NWSync) replaces that set whole. There is no
merge, so a server that wants CX's looks beside its own copies their rows. With no such resource CX's own are held.
`SkyEngine.SyncLooks` (C#) only fetches the bytes, on the game thread, when `NwSyncReader.ContentEdge` or
`GameGate.InModule` changes; it is called before the sky stages and before a sky line, `/sky` or `/sky looks` is
handled. Rust (`LookSet::parse`) parses and checks, and `SkySession::set_looks` swaps the set and replays the held
lines, so a drawn look is resolved in the new set; an id the new set lacks draws the defaults and `/sky` marks it
`(missing: defaults)`.

Columns: `Label` (the id, 1..32 of `a-z0-9_`), `Description` (quoted, 1..200 characters) and any profile field by its
schema name, in any order. A cell is `****`, a number, or a vector's or array prefix's numbers comma-joined with no
spaces. The rules are a `sky.profile` line's (shared helpers in `looks.rs`). Refused with a reason naming the file, the
row and the column, while the rest loads: an unknown, state-field or repeated column (the column is ignored); a row
with the wrong cell count, a malformed or repeated label, the label `default`, a bad description, a cell with the
wrong count of numbers, a non-number, a non-finite `f32` or a value out of range, or past 24 looks (the row is
refused). A file that is not a 2DA V2.0, lacks `Label` or `Description`, or will not read leaves only `default`.
`default` is the schema defaults, always held, and cannot be restyled by a row. Looks do not count toward the 16
profiles, and a `sky.profile.<id>` sent under a look's id wins over it. The client logs one
`SkyEngine: looks <n> look(s) from <file>, <m> refused` line per read, then one `SkyEngine: looks refused: ...` line
per refusal. `tools/sky/gen.py` reads CX's file by the same rules (the `sky-schema` gate refuses a refused row), and
`tools/sky/cx_skylooks.outcome` and `tools/sky/looks_cases.outcome` hold the Rust and Python readers to one reading.

## Area map & minimap

When a client advertises `cx_cap_map=1` (`map.enabled` on and hooks resolved), servers can customize the player's
area map and persistent HUD minimap through `PolicySet` or `cx_policy` without altering the stock NWN:EE map-pin
networking contract (`0x20/0x02`, `0x20/0x05`, `0x20/0x03`, GUI events `7`, `8`, `9`, and `14`, and `DisableGuiPanel(2)`):

| key | value | meaning |
|---|---|---|
| `map.marker.<id>` | JSON object | Places a custom server marker (`area` resref or `"*"`, numeric `x`/`y`, optional `label`, `note`, `icon` resref, `shape`: `diamond`/`circle`/`star`/`triangle`/`flag`/`skull`, `color` `#RRGGBB`/`#RRGGBBAA`, `radius` world-metre zone circle, `pulse`, `reveal` default `true`, `edge` default `true`, `clickable`). Up to 128 markers; empty value removes one, `map.marker.*=` clears all. |
| `map.overlay` / `map.overlay.<area_resref>` | resref or JSON object | Renders a custom illustrated map texture over the area bounds. JSON form accepts `{"resref": "...", "alpha": 0.1..1.0, "fog": true\|false}`. When `fog` is `true` (default), the custom artwork reveals tile-by-tile under the player's fog-of-war discovery animation. Up to 32 overlays. |
| `map.ping` | JSON object | Emits a transient animated sonar ping (`area` resref or `"*"`, numeric `x`/`y`, optional `label`, `color`, `duration` 1..15 s). |
| `map.time` | JSON object or `HH:MM[:SS][@scale]` | Anchors a server clock so the minimap clock (`map.clock=server`) advances locally without polling. JSON accepts `time` (`"HH:MM"` or `"HH:MM:SS"`), `hour` + optional `minute`/`second`, or `unix` + optional `tz` (UTC offset in minutes, `-840..840`), plus optional `scale` / `timescale` (`0..3600`, default `1.0`, `0` freezes the clock; e.g. `30` for 2 real minutes per in-game hour) and `label` (up to 20 chars, e.g. `"UTC"` or `"IC"`). Shorthand accepts `"14:30"` or `"14:30@30"`. Send once on login (and on time jumps); empty value clears. Servers can also hold `map.clock=server` to display server time by default while still letting players see Local, Server, and Module time on pill hover. |
| `map.title` / `map.subtitle` | string | Overrides the map header title or adds a region/status subtitle beside the exploration percentage. |
| `map.click.route` | `engine` \| `deny` \| `server` | When `server`, clicking the map emits `UiEvent` `map;click;<area_resref>;<x>;<y>`. |
| `map.minimap`, `map.coords`, `map.trail`, `map.clickwalk` | `0` (disable-only) | Servers may hold exploration-assist knobs off (for example, hiding the persistent minimap or coordinates in a maze/hardcore dungeon) without forcing them on. When the server disables the area map via `SetGuiPanelDisabled(..., GUI_PANEL_MINIMAP, TRUE)` without holding `map.minimap=0`, the full map refuses to open (`GUIEVENT 14`) and the persistent minimap is hidden until the panel is enabled again (or, for a disable that names an area, until the player leaves it). See [Stock panel switches](#stock-panel-switches-setguipaneldisabled). |

**Outbound `UiEvent`s (`0x36 / 0x48`):**

- `map;marker;<id>` — emitted when the player clicks a `clickable: true` custom marker.
- `map;ping;<area_resref>;<x>;<y>` — emitted when the player pings a location (Alt+Click or right-click *Ping Location*), letting servers relay party pings back via `map.ping`.
- `map;click;<area_resref>;<x>;<y>` — emitted when `map.click.route=server` and the player clicks the map.

## Color grading (LUT)

When a client advertises `cx_cap_lut=1`, a server can ship custom 3D color LUTs in its haks or NWSync and select them globally or per area.

**Asset formats** (resolved by resref, 1–16 lowercase `[a-z0-9_]`, trying `.txt` then `.tga`):

- **`.txt` (Adobe / Iridas `.cube` 3D LUT):** standard text `.cube` file packed as `.txt` (`ResType 10`), supporting `LUT_3D_SIZE` `2..65` (e.g. `17`, `33`, `65`), `DOMAIN_MIN`, `DOMAIN_MAX`, `LUT_3D_INPUT_RANGE`, `TITLE`, and `#` comments.
- **`.tga` (lossless 24-bit or 32-bit TGA, uncompressed or RLE):** either a 2D horizontal strip (`N²×N`, `N` in `2..64`, e.g. `256×16` or `1024×32`, blue slices left-to-right, red across, green down) or a Hald CLUT square (`L³×L³`, `L` in `2..8`, e.g. `64×64` for 16³ or `512×512` for 64³). Both bottom-up and top-down TGA origins are handled automatically.

**Policy keys and knobs** (both `PolicySet` and `cx_policy`):

| key | value | meaning |
|---|---|---|
| `lut.enabled` | `0` \| `1` | Master switch (default `1`). |
| `lut.name` | `<resref>` \| `none` | Active global LUT resref, or `none` to disable; empty releases the hold. |
| `lut.strength` | `0..1` | Blend strength (default `1.0`). |
| `lut.fade` | `0..10` | Crossfade duration in seconds when changing LUTs or moving between areas (default `0.5`, `0` = instant). |
| `lut.area.<area_resref>` | `<resref>`, `none`, or JSON | Per-area LUT rule (up to 256 areas). JSON form: `{"resref": "lut_crypt", "strength": 0.85, "fade": 1.0}` (`strength` and `fade` optional). Empty value releases one area; `lut.area.*=` releases all area rules. |

**Static content table (`cx_lut.2da`):** servers and single-player modules can also ship `cx_lut.2da` with columns `Area` (area resref or `*` default), `Lut` (resref or `none`/`****`), and optional `Strength` and `Fade` columns.

**Precedence (highest to lowest):**
1. `lut.area.<current_area_resref>` (per-area server policy)
2. Server-held `lut.name` (dynamic `PolicySet` / `cx_policy` hold, or single-player `.git` `cx.lut.name`)
3. `cx_lut.2da` exact area row, then `*` wildcard row
4. Player's local `lut.name` knob

Setting `none` at any higher level explicitly disables LUT grading without falling through to lower levels.

Photo mode's Color tab, where a player builds a LUT, shows the player's look in place of 3 and 4 while photo mode is on. It never shows over 1 or 2, and it is off while `lut.enabled` is held at 0. Outside photo mode the order above always decides.

## Snow on the ground

Without any of this the snow in an area is automatic: the client works out the amount, the two drift patterns and the mix between them, the wind and the condition from the area's resref and the module date alone, so every client in the area agrees. The date is the one the game sends with each area and on each change. When a client advertises `cx_cap_snow=1`, a server may direct any part of it.

| Key | Value | Meaning |
|---|---|---|
| `snow.ground` | JSON object | The snow wherever the player is. |
| `snow.area.<area_resref>` | JSON object | The snow in one area (up to 256 areas). The resref is 1..16 letters, digits or `_`; case does not matter. |

Every field is optional, and `null` is the same as leaving it out:

| Field | Range | Meaning |
|---|---|---|
| `cover` | `0..1` | How much snow lies. |
| `seed` | whole, `0..2147483647` | The drift pattern, in place of the day's. |
| `wind` | `-360..360` | Where the wind that laid the drifts blew from, in degrees clockwise from north, as `from` of `sky.wind`. |
| `roads` | `0..1` | How clear roads are kept (automatic: `1`). |
| `condition` | `0..1` | Powder to crust. |
| `melt` | `10..86400` | Seconds a full cover takes to melt, in place of `weather.melt`. |

A line is the whole of what its key asks for: the next one replaces it, and an empty value releases it. `snow.area.*=` releases every area, `snow.*=` everything. A line with an unknown field, a field given twice, or a number out of range is refused whole, and the last good line stays; `/policy` says why.

**Static content table (`cx_snow.2da`):** columns `Area` (an area's resref, a tileset's, or `*`), `Cover`, `Seed`, `Wind`, `Roads`, `Condition`, `Melt`, in any order and all but `Area` optional. `****` leaves a field to the next row down. Here a number out of range is brought into it, and a cell that is no number is left out.

Precedence, field by field:
1. `snow.area.<current_area_resref>`
2. `snow.ground`, or in single player the area variable `cx.snow.ground`
3. `cx_snow.2da`: the area's row, the tileset's row, `*`
4. Automatic

A `cover` from 1, from 2 (not in an interior) or from the area's own row holds that much snow on the ground although none is falling. From a tileset's row or `*` it says only how much settles while it snows. A change eases in; within three seconds of the player's arrival it is taken at once. The player's `weather.snow` strength scales what is drawn, and `weather.enabled` off draws none of it.

## Nameplates & chat bubbles

When a client advertises `cx_cap_nameplate=1` (`nameplate.enabled` on and hooks resolved), overhead nameplates and chat bubbles follow the player's active UI theme (`ui.look`, `ui.palette`, custom palettes, server `cxpal_*.txt` palettes, and `ui.motion`) and can be themed or styled per session via holdable `nameplate.*` knobs and the `nameplatestyle` JSON policy key (`PolicySet` or `cx_policy`).

**Holdable styling knobs** (`nameplate.*`):

| key | values | default | meaning |
|---|---|---|---|
| `nameplate.look` | `auto` \| `native` \| `flat` \| `minimal` | `auto` | Box rendering style (`auto` follows `ui.look`, `native` draws nine-slice game art, `flat` draws themed panel chrome with border/bevel, `minimal` draws a palette-tinted translucent box without border, bevel, or shadow). |
| `nameplate.padding` | `compact` \| `normal` \| `spacious` | `normal` | Inner box padding preset (plate/bubble design px: `3/4`, `4/5`, `6/7`). |
| `nameplate.shadow` | `0` \| `1` | `1` | Exterior grounded drop shadow behind nameplate and bubble boxes (off by default in `minimal`). |
| `nameplate.portraitframe` | `0` \| `1` | `1` | 1 px themed border framing portraits on nameplates and speech cards. |
| `nameplate.bgopacity` | `0.2..1.0` | `0.80` | Background opacity of themed boxes and native skin frames. |

**`nameplatestyle` policy key** (JSON object, up to 4096 UTF-8 bytes; accepts raw JSON object in `cx_policy`, empty value or `null` resets to theme/knob defaults):

Every colour field accepts `"#RRGGBB"`, `"#RRGGBBAA"`, `"@role"`, or `"@role/AA"` using the 28 UI palette roles (`@panelbg`, `@border`, `@headerbg`, `@colborder`, `@accent`, `@accent2`, `@tx`, `@hi`, etc.) — `@role` tokens re-resolve live whenever the player changes palette or theme. Unknown keys are ignored; invalid types, unknown roles, or bad values are refused under `[style]` and revert to defaults.

| field | type / range | default | meaning |
|---|---|---|---|
| `look` | `"auto"` \| `"native"` \| `"flat"` \| `"minimal"` | unset (`auto`) | Overrides `nameplate.look` when not `"auto"`. Falls back from `"native"` to `"flat"` if skin art is unavailable. |
| `bg` | colour or `{"from": colour, "to": colour, "dir": "v"\|"h"\|"d"}` | `@panelbg` × `bgopacity` | Nameplate box fill (solid or vertical/horizontal/diagonal gradient); also used by bubbles unless `bubblebg` is set. |
| `bubblebg` | colour or `{from, to, dir}` | inherits `bg` | Chat bubble / speech card box fill and speech tail fill. |
| `diagmix` | `0..1` | `0.5` | Middle-corner mix ratio for `"d"` diagonal gradients. |
| `border` | colour | `@border` (`flat`/`native`), none (`minimal`) | Box border colour (and speech tail angled edge colour). |
| `borderw` | `0..8` | `1` (`flat`/`native`), `0` (`minimal`) | Border thickness in design px. |
| `sides` | subset of `"trbl"` (`""` = none) | `"trbl"` | Which box edges draw a border. Bottom border splits cleanly across the speech tail throat. |
| `bevel` | bool | `true` (`flat`), `false` (`native`/`minimal`) | Subtle 1 px raised bevel inset inside flat box borders. |
| `shadow` | bool | `nameplate.shadow` (`false` in `minimal`) | Exterior grounded drop shadow. |
| `shadowspread` | `0..16` | `4` | Drop shadow spread in design px. |
| `corners` | colour | unset | Optional decorative corner bracket colour. |
| `cornerlen` | `0..24` | `6` | Corner bracket arm length in design px. |
| `cornerw` | `0..4` | `1` | Corner bracket arm thickness in design px. |
| `pad` | `0..24` | from `nameplate.padding` | Nameplate inner padding in design px. |
| `bubblepad` | `0..24` | from `nameplate.padding` | Chat bubble / speech card inner padding in design px. |
| `portraitgap` | `0..24` | `8` | Gap between portrait and text column in design px. |
| `tailh` | `0..20` | `9` | Speech tail height in design px (`0` hides the tail). |
| `tailw` | `0..32` | `12` | Speech tail base width in design px. |
| `portraitframe` | bool | `nameplate.portraitframe` | 1 px border around portraits. |
| `portraitborder` | colour | `border` or `@border` | Portrait frame colour. |
| `headerbg` | colour | `@headerbg/70` (`flat`), `@headerbg/55` (`native`), none (`minimal`) | Subtle header band tint behind speaker name on speech cards. |
| `divider` | colour | `@colborder` (`flat`), `@border/99` (`native`) | Rule colour separating speaker name from spoken body on speech cards. |
| `dividerthick` | `0..4` | `1` (`flat`/`native`), `0` (`minimal`) | Speech card header divider thickness in design px (`0` hides it). |
| `text` | colour | `@tx` | Default colour for untagged bubble and override text (never overrides inline `<cRGB>`, channel emphasis, reaction colours, or damage bands). |
| `oldertextalpha` | `0.1..1.0` | `0.65` | Opacity multiplier for older stacked bubble lines above the newest message. |

## Example

```
inventory.gold.visible=0
inventory.backpack.pages=4
inventory.drop.route=server
inventory.title.label=Satchel
inventory.mode=tabbed
```

Hides the gold view, limits the backpack to four pages, hands every ground-drop to the server as
`inventory.drop;<oid>;0;0;0;7f000000`, renames the window and holds it in tabbed mode (the player's own mode returns at the next
login).

## Server side

The reference server implements the server end: it writes `PolicySet` and reads `UiEvent` beside its hotkeys handler.
