# Area Map & Persistent Minimap

!!! info "Good to know first"
    The CX Area Map & Minimap is **off by default**. Turn it on under **`/settings` → Interface → Map → Custom area map & minimap** (`map.enabled`). It works on both **Alloy (Vulkan)** and the classic **OpenGL** renderer, and follows your active **Interface → Look** theme and fonts.

When enabled, CX replaces NWN:EE's stock area map with a resizable, smooth-zooming map window and adds a persistent MMO-style HUD minimap — while keeping full vanilla NWN:EE networking and map-pin compatibility.

## Full Area Map

Opening your area map (with `M` or the stock HUD button) opens the CX Area Map instead of the stock panel:

- **Smooth pan & cursor-centered zoom:** Drag anywhere on the map to pan, scroll the mouse wheel to zoom toward the cursor, or press **`Home`** (or click **Follow**) to recenter and lock onto your character.
- **Seam-free tile grid & custom tilesets:** Explored tiles render on a shared pixel lattice with exact tile orientation and no limit on distinct tile textures per area. Turn on **Show tile grid** (`map.grid`) for subtle 10-metre tile boundaries.
- **Collapsible searchable sidebar:** Toggle the pin & marker drawer to search across area pins, player pins, party members, and server-pushed markers. Clicking an entry centers the map on it.
- **Markers & interactions:**
  - **Area pins** (revealed only once their tile is explored, matching vanilla) send the standard click event when clicked.
  - **Player pins** can be added, edited, deleted, or **dragged to reposition** directly on the map.
  - **Party members & associates** stay visible over fog of war (red for party members, green for your own associates), matching vanilla.
  - **Ctrl+Click** (or right-click **Walk Here**) walks toward that point (`map.clickwalk`).
  - **Alt+Click** (or right-click **Ping Location**) drops a temporary sonar ping visible on your map (and notifies CX-aware servers so they can relay party pings).
  - **DM jump:** Dungeon Masters can click (or right-click **DM Jump** / **DM Jump All Players**) exactly as in the stock map.
- **Snapping & resize:** Drag the title bar to snap against screen edges, the UI grid, and other CX windows (such as chat, dialog, inventory, or the minimap). Drag the bottom-right corner grip to resize.

## Persistent MMO Minimap

With **Show persistent minimap** (`map.minimap`, on by default) enabled, a compact minimap stays docked on your HUD while in-game (defaulting to the **bottom-right** corner):

- **Circle or Square shape (`map.shape`):** Choose a circular compass bezel with smooth antialiased clipping and orbiting **N / E / S / W** badges, or a framed square minimap. **Clock only** leaves the map out (see [Just the clock](#just-the-clock)).
- **North-Up or Camera-Rotate (`map.rotate`):** Keep north fixed at the top, or rotate the map smoothly with your camera heading.
- **Centered on you or kept inside the area (`map.withinarea`):** By default your character is always in the middle. Turn on **Keep minimap inside the area** and the map stops at the area's edges instead of scrolling on into empty space, and an area that fits is centered. Zoom all the way out to see the whole area at once. Also in the right-click menu and as `/minimap area`.
- **Movable label bar (`map.label`):** Place the area name, coordinates, and clock pill **below** (default) or **above** the minimap — configurable in `/settings`, the right-click menu, or `/minimap above` / `/minimap below`.
- **Snapping & drag-to-resize:** When unlocked (`map.lock` off), drag the minimap anywhere on screen with automatic snapping to screen edges, grid, and other CX windows. Hover to reveal a chatbox-style diagonal resize grabber on the inner screen-facing corner (for example, top-left when docked bottom-right) and drag to resize smoothly between `140` and `360` px while keeping the docked corner pinned.
- **Hover-reveal rim buttons:** Hover the minimap to reveal quick controls for **Expand full map (`M`)**, **Zoom in (`+`)**, **Zoom out (`-`)**, **Quick pin (`P`)**, and **Toggle rotation (`R`)**. Scroll the mouse wheel over the minimap to zoom.
- **MoveFade & click-through:** Dim the minimap automatically while moving (`map.movefade`) and brighten on hover, or enable **Click-through minimap** (`map.clickthrough`) to let clicks pass through to the 3D world (hold **`Alt`** to temporarily interact with it).
- **Off-screen rim indicators (`map.edgeindicators`):** Directional pips along the minimap border point toward off-screen party members and server markers.
- **Hotkey toggle (`map.minimapkey`):** Bind any key or modifier+mouse chord to show or hide the persistent minimap on demand.

### Flexible clock (`map.clock`)

The minimap label bar includes a configurable clock:

- **Local time** *(default)* — Your local system time (`HH:MM`).
- **Server time** — Displays server-pushed time (which advances smoothly via the server's timescale without polling), falling back to module time if the server has not pushed a clock.
- **Module time** — The current NWN module hour (`HH:00`).
- **Off** — Hides the clock.

Hover the label bar at any time to see **Local**, **Server** (when provided by the server), and **Module** time side by side. You can also switch modes from the minimap right-click menu or `/minimap clock <local|server|module|off>`.

### Just the clock

To keep the time on screen without a minimap, turn on **Custom area map & minimap** (`map.enabled`) and set **Minimap shape** to **Clock only** (`map.shape`, the minimap's right-click menu, or `/minimap clockonly`). A small clock takes the minimap's place, just above the game's compass until you drag it somewhere else. It snaps, locks and anchors as the minimap does, and shows the time **Minimap clock** is set to; with that set to **Off** it shows your local time. A server that disables the area map hides the clock too.

The game's own compass can be moved as well: turn on **Movable game panels** (`ui.nativemove`) and drag it.

## Tile Discovery Animations

Newly explored tiles animate onto both the full map and minimap (`map.anim`):

- **Wavefront** *(default)* — Single tiles discovered while walking bloom softly into place; multi-tile and whole-area reveals (such as `ExploreAreaForPlayer`) sweep outward from your character in an organic radial wavefront with a theme-colored shimmer ring.
- **Soft fade** — A gentle fade-in without a wavefront ring.
- **Off** — Instant reveal.

Run `/minimap wave` in-game to preview the wavefront animation on your currently explored tiles.

## Multiline Map Pins and Legacy Server Compatibility

CX preserves the exact NWN:EE map-pin network protocol and replaces the stock single-line pin box with a full **64 KiB word-wrapped, scrollable multiline editor** featuring clipboard copy/paste, keyboard and mouse selection, undo/redo, and a live character/line counter.

This works seamlessly on servers — including older pre-EE style servers — that repurpose player map pins as free-text input fields (for example, character bios, crafting descriptions, or notes). Newly added pins wait for the server's confirmation echo rather than creating local ghost pins.

## Server Map Restrictions

Both the full map and the persistent minimap respect server map restrictions:

- If a server disables the area map via `SetGuiPanelDisabled(..., GUI_PANEL_MINIMAP, TRUE)`, attempting to open the full map is refused (firing the standard disabled-panel event to the server), and the persistent minimap is hidden until the server re-enables the map. A server can also disable the map for one area only; then both come back when you leave it.
- A CX-aware server can also hold specific exploration-assist knobs off (such as `map.minimap=0`, `map.coords=0`, `map.trail=0`, or `map.clickwalk=0`) for the current session without touching your `cx.cfg`. See [Area Map & Minimap (Server Policy)](../server/map-and-minimap.md).

## Chat Commands

Requires **Enable chat commands** (`general.commands`) to be turned on:

| Command | What it does |
| --- | --- |
| `/minimap` | Toggles the persistent minimap on or off. |
| `/minimap circle` / `square` | Switches minimap shape between circular and square. |
| `/minimap clockonly` | Replaces the minimap with a small movable clock. |
| `/minimap above` / `below` | Moves the minimap area/coords/clock pill above or below the map. |
| `/minimap clock <local\|server\|module\|off>` | Changes the minimap clock mode. |
| `/minimap rotate` | Toggles camera-follow rotation vs. North-Up. |
| `/minimap area` | Toggles keeping the minimap inside the area vs. always centered on you. |
| `/minimap lock` | Locks or unlocks dragging and resizing the minimap. |
| `/minimap wave` | Replays the tile discovery wavefront preview across explored tiles. |
| `/mappin [text]` | Drops a map pin at your current position (with no text, opens the multiline pin editor). |

## Settings Reference (`map.*`)

All settings live under **`/settings` → Interface → Map** and apply live:

| Key | Label | Default | Server hold | What it does |
| --- | --- | --- | --- | --- |
| `map.enabled` | Custom area map & minimap | `off` | Holdable | Master switch for the CX area map and persistent minimap. |
| `map.minimap` | Show persistent minimap | `on` (`off` with **Window layout** set to **Like the game**) | Disable-only | Keeps the compact HUD minimap open while in-game. |
| `map.shape` | Minimap shape | `Circle` (`Circle` / `Square`) | Holdable | Circular compass bezel or framed square minimap. |
| `map.label` | Minimap label position | `Below` (`Below` / `Above`) | Holdable | Places the area name, coordinates, and clock bar below or above the minimap. |
| `map.rotate` | Rotate minimap with camera | `off` | Holdable | Rotates the minimap to match camera facing, with orbiting N/E/S/W badges. |
| `map.withinarea` | Keep minimap inside the area | `off` | Holdable | Stops the minimap at the area's edges and centers an area that fits, instead of always centering on your character. |
| `map.minimapsize` | Minimap size | `210 px` (`140`–`360`) | Holdable | Diameter (circle) or width (square) of the minimap in design pixels. |
| `map.minimapzoom` | Minimap zoom | `3.0×` (`0.25`–`8.0`) | Holdable | Minimap scale in pixels per metre (also adjusted with the mouse wheel). |
| `map.opacity` | Minimap opacity | `0.92` (`0.25`–`1.0`) | Holdable | Idle opacity of the persistent minimap. |
| `map.movefade` | Opacity while moving | `0.85` (`0.25`–`1.0`) | Holdable | Opacity multiplier while moving; restores to full opacity on hover. |
| `map.lock` | Lock minimap position | `off` | Player-only | Prevents dragging or resizing the persistent minimap. |
| `map.clickthrough` | Click-through minimap | `off` | Player-only | Passes mouse clicks through the minimap to the 3D world (hold `Alt` to interact). |
| `map.minimapkey` | Toggle minimap key | unbound | Player-only | Key or modifier+mouse chord to show or hide the persistent minimap. |
| `map.anim` | Tile discovery animation | `Wavefront` (`Wavefront` / `Soft fade` / `Off`) | Holdable | Discovery animation style for newly explored tiles. |
| `map.coords` | Show coordinates | `on` | Disable-only | Shows world coordinates and tile indices on the map and minimap. |
| `map.clock` | Minimap clock | `Local time` (`Local time` / `Server time` / `Module time` / `Off`) | Holdable | Selects the clock shown on the minimap label bar. |
| `map.trail` | Show breadcrumb trail | `off` | Disable-only | Draws a fading trail of recent footsteps in the current area. |
| `map.grid` | Show tile grid | `off` | Holdable | Draws 10-metre tile boundaries over explored tiles on the full map. |
| `map.edgeindicators` | Off-screen rim indicators | `on` | Holdable | Shows border pips pointing toward off-screen party members and server markers. |
| `map.clickwalk` | Ctrl+Click to walk on map | `on` | Disable-only | Enables Ctrl+Click (and right-click Walk Here) movement from the map. |
| `map.abovenui` | Draw above NUI | `off` | Holdable | Draws map windows above server NUI windows where they overlap. |
| `quickbar.compass` | Show compass | `on` | Holdable | Shows or hides the stock HUD compass. Listed here under the *Compass* heading; it belongs to the quickbar group, so it applies while **Enable quickbar & compass tweaks** is on. |

Are you a server builder looking to push custom markers, illustrated map overlays, sonar pings, or synchronized server time? See [Area Map & Minimap (Server Policy)](../server/map-and-minimap.md).
