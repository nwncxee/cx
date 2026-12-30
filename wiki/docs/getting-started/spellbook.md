# Spellbook, Quickcast & Spell Radial

!!! info "Good to know first"
    The CX Spellbook suite is **off by default**. Turn it on under **`/settings` → Interface → Spellbook → Enable the Spellbook & casting tools** (`spellbook.enabled`).

When enabled, CX replaces NWN:EE's stock spellbook with connected casting tools designed to make managing large spell lists fast and readable:

1. **CX Spellbook** — A sharp, searchable spellbook with memorization loadouts.
2. **Quickcast Widget** — A floating, NWN2-style cast-ready spell bar.
3. **Spell Radial** — A configurable multi-page pie ring for instant mouse-flick or hotkey casting.
4. **Auto-buff** — Named sequences of spells, feats and spell-like abilities, set up on the spellbook's **Buffs** tab, that CX uses on you in order.

All three share your CX UI scale (`spellbook.size`), sound cues (`spellbook.sounds`), and smooth animations (`spellbook.anim`), and can be toggled individually.

## CX Spellbook

Opening your spellbook (using NWN's normal spellbook key or button) brings up the CX Spellbook window instead of the stock panel:

- **Class tabs & 0–9 level strip:** Switch between spellcasting classes and spell circles in one click, supporting both prepared and spontaneous casters (including spontaneous metamagic).
- **Global search:** Type in the search box to filter spells across all spell levels at once — level pills highlight where matches live so you don't have to hunt circle by circle.
- **Live metamagic pills:** Toggle metamagic feats directly while browsing or memorizing spells.
- **Memorization loadouts:** Save, apply, or delete named memorization presets from the loadout dropdown. Loadouts are stored **per server and per character** in `cx.cfg` (servers that share an address share them, see [One character on several servers](#one-character-on-several-servers)), and applying a loadout preserves matching readied slots instead of needlessly wiping them.
- **Drag-and-drop & right-click actions:** Drag spells straight onto your quickbar, or right-click any spell to cast, cast on self, examine its description, assign it to a Spell Radial page, or add it to a buff sequence. Sub-spell abilities (such as *Shadow Conjuration* or *Protection from Alignment*) expand cleanly into sub-menus.

### One character on several servers

CX files loadouts, Spell Radial profiles, buff sequences, and Quickcast exclusions under the server's address and the character. The port is not part of that address, so a world that runs several servers on one address and different ports shows the same data for a character on all of them.

Earlier versions did include the port, which gave the same character a separate, empty set on each of those servers. The first time such a character logs in after updating, CX copies what was saved under every port of that address into the shared set. Where two servers both had an entry of the same name, the one from the server you are logging in to is kept. The copy happens once per character, and the old per-port entries are left in `cx.cfg`.

Servers on different addresses still keep separate data.

### Disguises and renames

On a server that keeps your characters for you (a server vault, as most persistent worlds have), CX knows a character by its file there and not by its name. A disguise, a new name, or a title added to the name leaves your loadouts, radial profiles, sequences, and hidden spells as they were.

Earlier versions went by the name, so every disguise had a separate set. The first time you wear a name after updating, CX copies what was saved under it into the character's one set. If the character already has an entry of the same name, that one is kept, and hidden spells are copied only while the character has none. The old entries are left in `cx.cfg`.

A character is still known by its name in single player, on a server that takes characters from your own computer, and as a DM. That also goes for a character you have just made on a server, until the next time you log in with it.

## NWN2-Style Quickcast Widget

The **Quickcast** widget is a floating HUD panel that lists your currently castable spells grouped by spell level with remaining cast counts — ideal for spontaneous casters or anyone who doesn't want to fill every quickbar page.

### Opening & controlling Quickcast

- **Hotkey / mouse chord:** Bind **Toggle Quickcast** (`spellbook.qckey`) under **`/settings` → Interface → Spellbook** to any key or modifier+mouse chord (for example `Shift+Q` or `Mouse4`).
- **Chat command:** Type `/quickcast` (or `/qc`) in chat (requires `general.commands`).
- **Right-click a spell** in Quickcast to cast, cast on self, examine, add it to a Spell Radial page or a buff sequence, or **Hide from Quickcast** (per-character exclusions are great for hiding spells you never cast in combat). With metamagic feats this hides only the version you clicked, so you can hide Haste and keep extended Haste. **Hide All Versions from Quickcast** hides the spell in every form. To bring a hidden spell back, show excluded spells from the window's right-click menu, then right-click the spell.
- **Right-click to cast on yourself:** turn on **Right-click casts on self** (`spellbook.qcrightself`, also in the Quickcast window's right-click menu) and a right-click on a spell casts it on you at once, with no trip to your character. **Shift+right-click** opens the spell's menu instead. A hostile spell that cannot target its caster still opens the menu, and a spell with sub-spells asks which one first.
- **Right-click the Quickcast window** to toggle **Lock Quickcast** (prevents accidental dragging or closing), switch between **Compact Icon Grid** and **List View**, list the lowest or the highest spell level first, show/hide expended or excluded spells, or adjust background opacity (`0%`–`100%`).

### Island mode

Turn on **Island mode** (`spellbook.qcisland`, also in the Quickcast right-click menu) and Quickcast stops being a window. It has no frame and no size to set: it takes the space its spells need, and grows and shrinks as you gain and spend them, much like the [action queue and the effects list](hud-panels.md).

- **It grows from one corner**, which stays where you put it. **Island grows toward** (`spellbook.qcgrow`) picks the direction. On **Auto**, the default, it grows away from the nearest side of the screen, so an island at the bottom right grows up and to the left.
- **Island icons per line** (`spellbook.qcperline`) sets how many icons of one level sit side by side before another line starts. In the list view the island is as wide as its longest row.
- **Move it** by the strip of dots on its edge. **Lock Quickcast** hides the strip. A locked island with no spells to show is not drawn at all.
- **Right-click a level label** or the strip for the Quickcast menu. The empty space between spells belongs to the game. **Click-Through Non-Spells** passes the level labels through too.
- If the spells would run off the screen or under the quickbar, the island moves over to make room, and scrolls only once the screen is full.

The window and the island each remember their own place, so you can switch back and forth.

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

## Auto-buff Sequences

A buff sequence is a named list of spells, feats and spell-like abilities that CX uses on you in order. Sequences are client-side: they work on any server, and each cast is an ordinary cast that the server checks like any other.

### Building a sequence

1. Drag a spell from a class tab onto the **Buffs** tab to add it to the selected sequence, or right-click a spell in the CX Spellbook or in Quickcast and open **Add to Buff Sequence**. The submenu lists your sequences; pick the one the spell goes to, or **New Sequence** to start another (named `buffs`, `buffs_2`, and so on). A spell with sub-spells then asks which one to add; metamagic comes along with the spell you right-clicked.
2. Open the spellbook's **Buffs** tab, next to the class tabs. Each sequence is a pill; click one to select it, or **+ New** to name another (names are stored in lower case, with `_` for a space).
3. To add a feat or a spell-like ability, click **+ Feat / Ability** above the step list and pick it from **Feats** or **Spell-like Abilities**. A feat that offers a choice, such as Wild Shape and its forms, opens onto the choices, and the step keeps the one you pick. It goes to the selected sequence, and its row carries a **Feat** or **Ability** tag.
4. Each row shows the step and how many uses of it you have left. Drag a row to reorder it (a line shows where it will land), or use **^** and **v**; **x** removes a step. Dragging a row onto another sequence's pill moves the step there. **Del** deletes the selected sequence.

Hostile spells and abilities cannot be added. A sequence holds up to 64 steps and is saved per character in `cx.cfg`.

Which feats are offered: those your character has a limited number of uses of, and that the game uses on yourself without asking for a target, such as Barbarian Rage or Divine Might. A feat with unlimited uses, a combat mode such as Power Attack, and a feat that needs a target are not offered, because a sequence moves on when it sees a step's uses drop. The choices a feat offers are read from the server's own rules, so a server's custom feats work the same way.

A character with no spellcasting class has the Buffs tab too: for them the spellbook opens straight onto it.

### Hotkeys

Every sequence can have its own hotkey. Select the sequence on the Buffs tab, click **Key**, and press the key, with Ctrl, Shift or Alt held if you want a chord. **Escape** leaves the hotkey as it was; **Backspace** or **Delete** removes it. A chord another sequence already used moves to the selected one.

The **Run buff sequence key** setting (`spellbook.buffkey`) is one more hotkey, for whichever sequence is selected on the tab.

### Running a sequence

- Press the sequence's hotkey, click **Run** on the Buffs tab, or type `/autobuff` in chat. `/autobuff <name>` runs a sequence by name, `/autobuff list` names them, and `/autobuff stop` stops the run.
- `/autobuff feats` lists the feats and spell-like abilities a sequence can take, with their uses left, and `/autobuff add <name>` adds one of them to the selected sequence.
- Only one sequence runs at a time. Pressing a hotkey while a different sequence is running starts nothing: a red line at the top of the screen names the sequence still running. Pressing the running sequence's own hotkey stops it, as does the tab's **Stop** button.
- CX sends one cast at a time and waits until the server has spent it before sending the next, so the run keeps pace with your character and never floods the action queue.
- A step with no uses left is skipped, and the closing message says how many were.
- Moving, or anything else that cancels the cast in progress, ends the run: CX reports the step that was not used after about 15 seconds. An area change ends it at once.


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
| `spellbook.qcisland` | Island mode | `off` | Quickcast has no window: it takes the space its spells need and grows from one corner. |
| `spellbook.qcgrow` | Island grows toward | `Auto` (`Auto` / `Down and right` / `Down and left` / `Up and right` / `Up and left`) | Which way the island grows. Auto grows away from the nearest side of the screen. |
| `spellbook.qcperline` | Island icons per line | `8` (`0`–`32`, 0 = as many as fit) | Icons of one level side by side before another line starts. |
| `spellbook.qccompact` | Compact icon grid | `on` | Displays Quickcast as a dense icon grid instead of labelled rows. |
| `spellbook.qcascending` | Lowest spell level first | `off` | Lists Quickcast spell levels from cantrips down to level 9 instead of from level 9 down to cantrips. |
| `spellbook.qcrightself` | Right-click casts on self | `off` | Right-clicking a Quickcast spell casts it on yourself at once; Shift+right-click opens its menu. |
| `spellbook.qclock` | Lock Quickcast window | `off` | Prevents accidentally dragging or closing Quickcast. |
| `spellbook.qcopacity` | Background opacity | `0.90` (`0`–`1`) | Quickcast background opacity (`0` = transparent, `1` = opaque). |
| `spellbook.radial` | Enable Spell Radial | `on` | Enables the multi-page pie-ring Spell Radial. |
| `spellbook.radkey` | Open Spell Radial | unbound | Key or modifier+mouse chord to open the Spell Radial at the cursor. |
| `spellbook.radcontext` | Radial target awareness | `Dim incompatible` (`Off` / `Dim incompatible` / `Highlight recommended`) | Dims incompatible wedges or highlights recommended ones for your current target. |
| `spellbook.radradius` | Radial radius | `135 px` (`90`–`220`) | Outer radius of the Spell Radial ring in design pixels. |
| `spellbook.buffkey` | Run buff sequence key | unbound | Key or modifier+mouse chord that runs the buff sequence selected on the Buffs tab, or stops it while it runs. Each sequence can also have its own hotkey, set on the tab. |
