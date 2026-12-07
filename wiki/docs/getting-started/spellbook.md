# Spellbook, Quickcast & Spell Radial

!!! info "Good to know first"
    The CX Spellbook suite is **off by default**. Turn it on under **`/settings` → Interface → Spellbook → Enable the Spellbook & casting tools** (`spellbook.enabled`).

When enabled, CX replaces NWN:EE's stock spellbook with three connected casting tools designed to make managing large spell lists fast and readable:

1. **CX Spellbook** — A sharp, searchable spellbook with memorization loadouts.
2. **Quickcast Widget** — A floating, NWN2-style cast-ready spell bar.
3. **Spell Radial** — A configurable multi-page pie ring for instant mouse-flick or hotkey casting.

All three share your CX UI scale (`spellbook.size`), sound cues (`spellbook.sounds`), and smooth animations (`spellbook.anim`), and can be toggled individually.

## CX Spellbook

Opening your spellbook (using NWN's normal spellbook key or button) brings up the CX Spellbook window instead of the stock panel:

- **Class tabs & 0–9 level strip:** Switch between spellcasting classes and spell circles in one click, supporting both prepared and spontaneous casters (including spontaneous metamagic).
- **Global search:** Type in the search box to filter spells across all spell levels at once — level pills highlight where matches live so you don't have to hunt circle by circle.
- **Live metamagic pills:** Toggle metamagic feats directly while browsing or memorizing spells.
- **Memorization loadouts:** Save, apply, or delete named memorization presets from the loadout dropdown. Loadouts are stored **per server and per character** in `cx.cfg`, and applying a loadout preserves matching readied slots instead of needlessly wiping them.
- **Drag-and-drop & right-click actions:** Drag spells straight onto your quickbar, or right-click any spell to cast, cast on self, examine its description, or assign it to a Spell Radial page. Sub-spell abilities (such as *Shadow Conjuration* or *Protection from Alignment*) expand cleanly into sub-menus.

## NWN2-Style Quickcast Widget

The **Quickcast** widget is a floating HUD panel that lists your currently castable spells grouped by spell level with remaining cast counts — ideal for spontaneous casters or anyone who doesn't want to fill every quickbar page.

### Opening & controlling Quickcast

- **Hotkey / mouse chord:** Bind **Toggle Quickcast** (`spellbook.qckey`) under **`/settings` → Interface → Spellbook** to any key or modifier+mouse chord (for example `Shift+Q` or `Mouse4`).
- **Chat command:** Type `/quickcast` (or `/qc`) in chat (requires `general.commands`).
- **Right-click a spell** in Quickcast to cast, cast on self, examine, add it to a Spell Radial page, or **Hide from Quickcast** (per-character exclusions are great for hiding spells you never cast in combat).
- **Right-click the Quickcast window** to toggle **Lock Quickcast** (prevents accidental dragging or closing), switch between **Compact Icon Grid** and **List View**, show/hide expended or excluded spells, or adjust background opacity (`0%`–`100%`).

### Contextual target filtering

Turn on **Contextual target filter** (`spellbook.qccontext`) to dim or hide spells that don't make sense for your current hovered or locked target — for example, dimming offensive spells while targeting an ally, or dimming buffs while targeting a hostile creature.

## Configurable Spell Radial

The **Spell Radial** is a dedicated 8-wedge × 8-page pie ring that pops open right at your cursor for rapid casting.

### Opening & casting

- **Hotkey / mouse chord:** Bind **Open Spell Radial** (`spellbook.radkey`) under **`/settings` → Interface → Spellbook** to any key or modifier+mouse chord (for example `Shift+Mouse3`, `Mouse4`, or `R`). Pressing the hotkey again closes it.
- **Chat command:** Type `/spellradial` (or `/srad`) in chat.
- **Mouse-flick casting:** Move the cursor outward into any wedge's sector and click (or release if opened with a mouse button). Sectors extend infinitely outward, so fast flicks stay accurate.
- **Keyboard casting:** Press **`1`–`8`** (or **Numpad `1`–`8`**) to cast the corresponding wedge immediately. Hold **`Shift`** while pressing `1`–`8` to force-cast on yourself.
- **Sub-spells:** Wedges assigned to a parent spell with sub-spells open a sub-radial ring. Press **`Backspace`** (or click the center hub) to step back out, or **`Esc`** to close.
- **Move while open:** WASD, `Q`/`E` strafe, and arrow keys pass straight through to the game while the Spell Radial (or its context menu) is open, except while actively typing an inline page or profile rename.

### Pages, profiles & organizing wedges

- **Cycle pages:** Scroll the mouse wheel, click the center hub, or press **`Tab`** / **`Shift+Tab`** to flip through your 8 pages.
- **Assign or edit wedges:** Right-click any wedge (or click an empty wedge) to assign a spell, clear the slot, switch profiles, or rename/clone profiles.
- **Rename pages:** Press **`F2`** while the Spell Radial is open to rename the active page inline, or run `/spellradial rename <1-8> <name>` (and `/spellradial renameprofile <name>` for profiles).
- **Target awareness:** With **Radial target awareness** (`spellbook.radcontext`, defaults to *Dim incompatible*), wedges automatically dim when incompatible with your hovered/locked target — or switch it to *Highlight recommended* to spotlight matching spells.
- **Per-character storage:** Radial profiles, wedge layouts, and custom page names are saved per server and per character in `cx.cfg`.

## Settings reference (`spellbook.*`)

All settings live under **`/settings` → Interface → Spellbook** (and apply live):

| Key | Label | Default | What it does |
| --- | --- | --- | --- |
| `spellbook.enabled` | Enable the Spellbook & casting tools | `off` | Master switch for the CX Spellbook, Quickcast widget, and Spell Radial. |
| `spellbook.size` | Size | `1.0×` (`0.75`–`3.0`) | Scales the Spellbook, Quickcast, and Spell Radial over the base UI font scale. |
| `spellbook.abovenui` | Draw above NUI | `off` | Draws Spellbook windows above server NUI windows when they overlap. |
| `spellbook.sounds` | UI sound effects | `on` | Plays UI audio cues on hover sweep, page switch, assignment, and cast. |
| `spellbook.anim` | Smooth animations | `on` | Enables radial bloom, hover spring, and cast pulse animations. |
| `spellbook.quickcast` | Enable Quickcast widget | `on` | Enables the floating NWN2-style Quickcast HUD widget. |
| `spellbook.qckey` | Toggle Quickcast | unbound | Key or modifier+mouse chord to show/hide Quickcast. |
| `spellbook.qccontext` | Contextual target filter | `Off` (`Off` / `Dim incompatible` / `Hide incompatible`) | Dims or hides Quickcast spells incompatible with your hovered or locked target. |
| `spellbook.qcreadyonly` | Ready spells only | `on` | Hides spells with `0` remaining casts in Quickcast. |
| `spellbook.qccompact` | Compact icon grid | `on` | Displays Quickcast as a dense icon grid instead of labelled rows. |
| `spellbook.qclock` | Lock Quickcast window | `off` | Prevents accidentally dragging or closing Quickcast. |
| `spellbook.qcopacity` | Background opacity | `0.90` (`0`–`1`) | Quickcast background opacity (`0` = transparent, `1` = opaque). |
| `spellbook.radial` | Enable Spell Radial | `on` | Enables the multi-page pie-ring Spell Radial. |
| `spellbook.radkey` | Open Spell Radial | unbound | Key or modifier+mouse chord to open the Spell Radial at the cursor. |
| `spellbook.radcontext` | Radial target awareness | `Dim incompatible` (`Off` / `Dim incompatible` / `Highlight recommended`) | Dims incompatible wedges or highlights recommended ones for your current target. |
| `spellbook.radradius` | Radial radius | `135 px` (`90`–`220`) | Outer radius of the Spell Radial ring in design pixels. |
