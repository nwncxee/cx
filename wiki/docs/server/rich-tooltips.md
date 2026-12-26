# Rich Tooltips

!!! info "Good to know first"
    Know how to create an ordinary NUI window and assign an element ID with `NuiId`. Read [Using CX From Your Server](using-from-your-server.md) for how to attach `"cx"` members or send policy lines.

A **card** is a rich hover panel that opens beside a NUI element — or beside an item in stock or CX inventory, container, store, barter, or quickbar windows — when the player rests the pointer over it. Use cards for item details, side-by-side gear comparisons, spell descriptions, or active effects. You control every color, border, gap, font size, and placement — CX imposes no visual theme of its own.

!!! tip "Replacing tooltips on stock & CX game windows"
    You don't need a custom NUI inventory to use rich cards. For a dedicated NWScript & C# walkthrough of item cards on stock and CX inventory, container, store, barter, and quickbar windows (plus `ui.stocktips`), see [Replacing Game Tooltips](replacing-game-tooltips.md).

![An item card on a fantasy character sheet](../images/card-solasta.webp)

!!! tip "Fallback for vanilla clients"
    Check `cx_cap_card` before relying on cards. Starting with `cx_cap_card >= 10`, CX **automatically suppresses** the underlying NUI tooltip (`NuiTooltip`), stock game-window tooltip bubble, or CX inventory/quickbar tooltip whenever a matching card is active — so you can keep a vanilla fallback tooltip on the same element without double tooltips. (Clients with `cx_cap_card <= 9` did not hide stock NUI tooltips.)

## Building your first card

Start with any NUI element and give it a unique ID via `NuiId`. Here is a 52 × 52 pixel equipment slot with ID `eq1`:

```c
json jSlot = NuiImage(JsonString(sIcon), JsonInt(NUI_ASPECT_FIT), JsonInt(NUI_HALIGN_CENTER), JsonInt(NUI_VALIGN_MIDDLE));
jSlot = NuiId(NuiWidth(NuiHeight(jSlot, 52.0), 52.0), "eq1");
```

Then define its card when the window opens (either in the element's `"cx": {"card": ...}` JSON or as a `card.<id>` policy line):

```text
card.eq1=[{"width":300,"tab":"Rare","blocks":[{"type":"text","size":1.3,"text":"Pink Diamond","color":"#f2e6c8"},{"type":"text","dim":true,"text":"Gem, carried"},{"type":"divider"},{"type":"status","icon":"is_light","text":"Focus for <c=#8fd0c0>Arcane Ward</c>","px":22},{"type":"status","icon":"ir_cast","text":"Once per rest, cast <c=#f2e6c8>Shield</c> without a slot","px":22},{"type":"text","italic":true,"dim":true,"text":"It hums when spells are cast nearby."},{"type":"footer","left":"Weight 0.1","right":"<c=#e9c46a>500 gp</c>"}]}]
```

- **Send cards when the window opens** — never wait for a hover event.
- **Stock & CX item windows (`cx_cap_card >= 10`):** Declare `card.@item:<hex>` (lowercase `ObjectToString` without leading zeros) or a `card.@item:*` fallback to show rich cards when hovering items in stock or CX inventory, containers, stores, barter windows, or quickbars. Through headless `cx_policy`, pass the card JSON object/array (or `cardstyle` object) directly via `JsonObjectSet` without double-stringifying. See [Replacing Game Tooltips](replacing-game-tooltips.md) for full NWScript and C# examples.
- **Side-by-side comparisons:** Put up to **4 card objects** inside the `[ ... ]` array to draw them next to each other.
- **Clearing cards:** Send `card.<id>=[]` to remove a card from one element (and suppress any matching prefix such as `card.@item:*`), `card.<id>=` (or `null` in `cx_policy`) to release the key, or `card.*=` to clear every card.

## Content blocks & inline markup

Cards stack **blocks** from top to bottom:

| Block type | What it draws |
| --- | --- |
| `text` | Wrapped text (`size`, `color`, `dim`, `italic`, `pulse`) |
| `status` | An icon next to wrapped text |
| `divider` | A thin horizontal rule |
| `icons` | A wrapping row of icons |
| `section` | Nested blocks inside a tinted band |
| `footer` | A bottom band with `left` and `right` text |

Inside text fields, you can use lightweight inline tags:

- `<c=#RRGGBB>` or `<c=#RRGGBBAA>` — text color (6 or 8 hex digits), closed with `</c>`
- `<s=1.3>` — text scale
- `<i>` — italic text
- `<icon=NAME>` — inline icon
- `<br>` — line break
- `{item.name}` and `{item.stack}` — automatically filled from what the client knows about the card's item
- `{timer.<id>}` — what the timer declared as `timer.<id>` shows right now, kept current while the card is up (`cx_cap_card >= 11`)

## Card images

The `images` array pins up to **4 images** to a card's corners or edges. Each `src` can be a texture resref, an `@item:` or `@look:` icon, or a live [model view](model-views.md):

```text
card.img=[{"width":260,"bg":"#101418f2","images":[{"src":"@model:card","w":120,"h":150,"at":"tr","dx":10,"dy":10}],"blocks":[{"type":"text","size":1.3,"text":"A card with a doll","color":"#ffd24a"},{"type":"text","text":"The doll is drawn by the card."}]}]
```

## Styling every card (`cardstyle`)

Instead of repeating colors and padding on every tooltip, send one `cardstyle` line for your whole theme. Individual card fields override `cardstyle`, and anything you omit keeps its default:

```text
cardstyle={"bg":"#14171d","border":"#a58a52","pad":12,"color":"#e8dcc0","dimcolor":"#9a9078","tabcolor":"#a58a52","tabtext":"#14171d","divider":"#a58a5266","footerband":"#a58a5222"}
```

`cardstyle` controls:

- **Colors:** text, dimmed text, background (solid or directional/diagonal gradient), borders, dividers, footer band, rarity tab, and icon frames.
- **Spacing:** padding, per-block gaps, icon and divider spacing, line height, and footer split.
- **Frames & effects:** border thickness and edges, inner second border, corner brackets, outer glow (spread, ring width, falloff), and text shadows.
- **Sizing & pulse:** min/max width, text size ladder, default icon/image sizes, and pulse wave (`sine`, `triangle`, or `square`).

Send `cardstyle=` to restore the defaults. Every visual style field, range, and default is documented in the [Style table of the UI policy contract](https://github.com/nwncxee/cx/blob/main/docs/ui-policy-contract.md#style).

## Placement and timing

`cardstyle` also sets where cards appear and how fast they fade in. This cyberpunk-styled card opens to the right (6 px gap), appears immediately, and fades in over 50 ms:

```text
cardstyle={"bg":"#07070af6","border":"#fcee09","borderw":2,"corners":"#00f0ff","cornerlen":16,"cornerw":3,"pad":12,"color":"#e8e8ee","dimcolor":"#8a8a96","tabcolor":"#fcee09","tabtext":"#07070a","divider":"#fcee0988","footerband":"#fcee0922","side":"right","offset":6,"delay":0,"fadein":0.05,"fadeout":0.05,"leading":1.05}
```

![A card with corner brackets that shows at once](../images/card-cyberpunk.webp)

Cards automatically stay inside the screen bounds.

| Field | What it does | Default |
| --- | --- | --- |
| `side` | Edge of the element to attach to: `right`, `left`, `above`, or `below` | `right` |
| `flip` | Flips to the opposite side if there isn't enough room | `true` |
| `offset` | Pixels between the element and the card (`-256` to `256`) | `8` |
| `cardgap` | Pixels between side-by-side cards (`-256` to `256`) | `8` |
| `align` | Alignment along the chosen edge: `start`, `center`, or `end` | `start` |
| `dx`, `dy` | Extra pixel nudge right and down (`-1000` to `1000`) | `0` |
| `delay` | Seconds to wait before showing (`0`–`30`; `0` is instant) | player's tooltip delay |
| `fadein`, `fadeout` | Fade durations in seconds (`0`–`10`) | player's setting |

## Lists & slow-arriving data

- **NUI lists:** Every row in a NUI list shares the same element ID. Give each row its own card using `card.<id>#<row>`, numbered from `0`.
- **Placeholder cards for slow queries:** If your server loads item stats lazily after a window opens, send a wildcard prefix fallback first, then replace individual rows as data arrives:

```text
card.row*=[{"width":260,"tab":"ITEM","blocks":[{"type":"text","size":1.3,"text":"Stash item","color":"#fcee09"},{"type":"text","dim":true,"text":"Select it to see the full spec."}]}]
```

- **Cards sent on demand (`cx_cap_card >= 11`):** With hundreds of items, add `"fetch":1` to the prefix's placeholder. Once a player's pointer has rested on an element for the card's delay, CX sends the UiEvent `cardfetch;<window id>;<element id>;<row or empty>`, once per element. Answer with the ordinary `card.<id>` line and it replaces the placeholder. CX keeps up to 256 such cards apart from the 256 keys and drops the one unused the longest, which it asks for again when needed. Send the placeholder again to have every card under it asked for anew.
- **One window only (`cx_cap_card >= 11`):** `card.<window id>!<id>` (or `<prefix>*`) matches elements of that NUI window alone and beats a key without a window.
- **Rows of the item menu (`cx_cap_menu >= 2`):** `card.@menu:<row id>` shows beside the row of the server-driven menu with that id.

The longest matching prefix wins, and an exact ID always beats a prefix. If the player is already hovering when the real card arrives, it swaps in seamlessly (add `"pulse": true` to a loading line if you want a subtle pulse while waiting).

## Theme gallery

Every look below is built from the exact same `cardstyle` and window keys (their full scripts and policy files live in `tools/live/showcase/`):

| | |
| --- | --- |
| ![Baldur's Gate 3 style spell card](../images/theme-bg3.webp) | ![Diablo style inventory card](../images/theme-diablo.webp) |
| ![Dragon Age style dialogue card](../images/theme-dragonage.webp) | ![Mass Effect style codex card](../images/theme-masseffect.webp) |
| ![Pathfinder style spellbook card](../images/theme-pathfinder.webp) | ![SWTOR style gear comparison](../images/theme-swtor.webp) |

## Limits

Lines exceeding a hard limit are rejected whole and listed under `/policy` (with the reason); out-of-range numeric sizes are clamped to the nearest valid value.

- **4** cards per key; **256** card keys total, plus **256** cards sent on demand; **96 bytes** max key length; **12,000 bytes** max line length
- **48** blocks per card; sections nested at most **2** levels deep; **400** characters per text field
- **16** icons per `icons` block; **4** images per card
- **64** distinct `@look:` images and **24** distinct text sizes across all active cards
- Texture resrefs must be **16 characters** or fewer

For every field, range, and edge case, see the [Cards section of the UI policy contract](https://github.com/nwncxee/cx/blob/main/docs/ui-policy-contract.md#cards).

Next: replace stock inventory and quickbar tooltips in [Replacing Game Tooltips](replacing-game-tooltips.md), or add live 3D characters, creatures, and items with [Model Views & Paperdolls](model-views.md).
