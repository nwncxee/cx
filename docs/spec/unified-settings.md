# Unified settings — build spec

The contract for the one settings panel, the knob registry behind it, and the one `cx.cfg`.
Decided on star chart #556 (tickets #557–#568); the decisions are recorded there and in
[ADR 0025](../adr/0025-unified-settings-model.md), as amended by
[ADR 0030](../adr/0030-player-facing-settings-panel.md) (tier by audience, shared submenus,
quality presets). This file assembles them so a build session needs nothing else. Glossary:
`GLOSSARY.md` → *Settings*.

Research it rests on: the research on CX-142 (CX-142)
(live vs restart per feature, with file:line evidence), the research on CX-149 (CX-149)
(present, input and layout at the main menu; the `/settings` seam), and
`docs/prototypes/settings-panel-560/index.html?variant=B` on branch `prototype/settings-panel-560`
(the pinned look). Rejected door: the research on CX-166 §4 (Path A′).

Conventions in the tables: kind **T** toggle · **S** slider · **D** dropdown · **Sw** swatch ·
**X** text · **L** list · **B** button (action row) · **Lk** link row. Tier **U** User ·
**A** Advanced · **C** ChatOnly · **H** Hidden. Effect **L** live · **R** restart. Range ·
default is the declaration's (min–max step · default). Help is written for U rows (mandatory --
the registry demotes a U row that has none); an A row gets a one-liner only where the label is
not enough. A ChatOnly family is one summary row per group: the key list, no help, label = key
where the knob has no player-facing one.

## 1. The registry

```csharp
public abstract class Knob            // metadata: what the panel, cfg, chat and /knobs see
{
    public string Key;                // "grass.density": cfg key, chat form "/grass density"
    public string Name;               // "density": the knob segment chat types after the group
    public KnobGroup Group;
    public string Label;              // "Density"
    public KnobKind Kind;             // Toggle | Slider | Dropdown | Swatch | Button | Text | Link | List
    public Tier Tier;                 // User | Advanced | ChatOnly | Hidden (set once, at declaration)
    public Effect Effect;             // Live | Restart
    public string Section;            // optional header inside the group's rows ("Wind")
    public string Help;               // row help / tooltip; REQUIRED when Tier == User
    public string Hint;               // placeholder of a List's empty add box
    public bool Layout;               // layout-affecting: Dropdown only, by construction
    public bool Disabled;             // a row that exists but cannot be edited yet: greyed, inert
    public Action? Changed;           // side effect after a set; a Button's press
    public abstract string Format();  // cfg / chat / /knobs form
    public abstract bool Parse(string s);
}
public sealed class Knob<T> : Knob
{
    public T V;                       // the live value: what the panel edits and the cfg persists
    public T Boot;                    // bound at construction, never changes; Restart readers read THIS
    public T Default { get; }         // fixed, or the rung of a Ladder's driver
    public readonly T Min, Max, Step; public readonly string Unit;   // Slider (float or int)
    public readonly string[] Choices; public readonly T[] Values;    // Dropdown: labels shown / values stored
    public Knob<T> Ladder(Knob driver, params T[] rungs);            // preset member (below)
}
```

Built-in `T`: `bool` (Toggle), `float`/`int` (Slider, Dropdown), `string` (Text, Dropdown),
`uint` (Swatch, `rrggbbaa`), `TextList` (List). Any other `T` is allowed and supplies its own
Format/Parse (`G.Custom`); the panel renders it by `Kind`. `KnobButton` is the valueless kind
and `KnobLink` an address row -- neither is persisted.

**The knob is the storage.** A feature reads `Grass.Density.V` where it read `_density`: a field
read, hot-path safe. Every `Tune`/`Set` switch and every `|`-joined key list is deleted.

### The group

```csharp
static readonly KnobGroup G = KnobGroup.Declare("grass", category: "Graphics", submenu: "World",
    master: "Grass", masterHelp: "…", order: 340, title: "Grass");   // master -> "grass.enabled", first row
static readonly Knob<float> Density = G.Slider("density", "Density", 0f, 4f, 0.25f, def: 2f, help: "…")
                                       .Ladder(Quality.Grass, 0.75f, 1.25f, 2f, 3f);
```

- **Feature = group = chat command = reset unit = key prefix.** Keys are two-level
  `<group>.<knob>`; `.` is the only structural character, `_` is allowed inside the knob segment.
- `master:` declares `<group>.enabled` as the first row; `masterDefault:`, `masterEffect:` and
  `masterChanged:` are its default, effect and side effect. Optional. A group with no master says
  so in its `header:`.
- `masterTier:` (ADR 0030) puts the master below User: a core feature a player has no reason to
  turn off keeps its `cx.cfg` key and its `/<group> enabled` command and draws no row. While
  such a master is off, the group's rows grey under a strip that names the key and turns it back
  on when pressed (§3).
- `submenu:` is panel placement, not identity: several groups may name one submenu. Each then
  sits under its `title:` heading (default: the submenu name).
- `order:` is one global sort key. Submenus appear in the order of their lowest-ordered group,
  and a shared submenu's groups in this order (ties: declaration order). The declarations leave
  roughly 100 per category and 10 per submenu, so a new group fits between two.
- `parent:` names another group's master BY KEY (`"particles.enabled"`), resolved lazily, so the
  parent may declare later. When an ancestor is off, this group's *value* rows grey out and a
  strip says where to turn it on.
- `G.Section("Wind")` sets the section for knobs declared after it; `G.Section("")` ends one.
  Row order = declaration order; Advanced collapses below User.
- `Status` is the group's **diagnostic** line: bare `/<group>` and `/knobs` print it instead of
  every row's value. Counters, engine state, refusal ledgers -- developer text, never the panel's.
- `PanelStatus` is the line the panel shows atop the group's rows, written for a player
  ("Approved on this server: …", "High, 3 settings changed from it."). Nearly every group has
  none. **A group with no User/Advanced row and no `PanelStatus` has no submenu** at all
  (`KnobPanel.Shown`).
- `knob.ShowIf` hides one row while it returns false (`post.smaa` under `post.aa`); chat and `cx.cfg` still
  reach the knob, and a press that flips it lays the panel out again.
- `G.Bag("w")` holds Hidden dynamic keys (`<group>.w<N>.*`) outside the rows, the command,
  `/knobs` and `Reset`.
- `KnobGroup.Declare` registers the group for enumeration and its generated `/<group>` handler.
  A group that stands down this session still declares, so its rows exist and read
  "restart / unavailable" rather than vanish.

### Quality presets: `Ladder`

`knob.Ladder(driver, rungs…)` makes the knob's `Default` the rung of a dropdown `driver`'s
current choice (`rungs[driver.ChoiceIndex]`), so:

- an **unset** key binds to that rung -- `V`, `Boot` and `Default` all move with the preset, and a
  later release's retune reaches every knob nobody touched;
- a **set of the driver** moves every member to the new rung as a set (`Rung`), dropping the
  player's deviation exactly as a reset does; the cascade is recursive, so
  `quality.preset` → `quality.<area>` → the real knobs;
- `cx.cfg` keeps only what differs from the rung (off-default knobs only, §2), which is what
  makes a preset a default rather than a stamp.

Declared right after the knob, before any reader. A ladder whose rung count does not match the
driver's choices, or whose rung is not a value of this knob, is **refused** (logged, and the
SelfCheck fails). Chat still accepts any in-range value for a ladder dropdown. §4.6 lists every
ladder.

### Binding

- `Settings.Load` stays pre-main and unchanged: it loads the raw dictionary from `Settings.Path`.
- Constructing a knob binds it: look up its key, `Parse` per T, clamp to `[Min,Max]`, set `V` and
  `Boot`. Unparseable → `Default`. A static field is therefore correct on first touch.
- Keys no declaration claims this session (a Windows-only knob on Linux) are preserved on write.
- `.Session()` makes a knob session-only: it binds to its `Default` whatever the file says, is never
  written (nor held by a server policy), and a line an older build saved for it is dropped at the next write.
  For a switch whose effect must not outlive the launch that asked, such as `anim.record`.

### Constraints the registry enforces

- Layout-affecting knobs are dropdowns **by construction**: only the `Dropdown` factory has a
  `layout:` parameter.
- User tier requires help: the factory refuses (logs, demotes to Advanced); the SelfCheck fails on
  it so `run-demo.sh` catches it.
- A Restart knob's `Boot` is immutable after a set (SelfCheck).
- A Button has no value, no default, is never persisted; tier decides row vs command.
- A key declared twice, a knob colliding with a `Bag` prefix, and a refused `Ladder` are
  violations: logged at declaration, and the SelfCheck fails on the recorded list.

### The live lint (`KnobGroup.SelfCheck`)

The suite walks every LIVE declaration, not a throwaway group only, so a real knob that breaks a
rule fails `run-demo.sh` (ADR 0030 §5):

- the three constraints above, over every declared knob;
- **`DevWords = { "A/B", "debug", "diagnostic", "bisect" }`**: no User or Advanced row's label or
  help may contain one. A knob that needs those words is ChatOnly.
- the command gate: `/settings` always dispatches; every generated `/<group>` only when
  `general.commands` is on.

### Threading

Panel/chat set `V` on the input thread; the render thread reads it. A scalar field write is
atomic on x64/Win64 and no two knobs need to change together, so **plain field**: no
`Volatile`, no store-swap (the `KnobPanel.Publish` precedent stays for row lists).
`Changed` runs on the setter's thread.
Ceiling: the day two knobs must flip together, that pair becomes one `Knob<T>` with an object `T`.

### Derived surfaces

- **Chat:** one generated handler per group, whether or not the group is panel content.
  `/<group>` reports (`Status` where it has one, else every row's value, then each link row's
  address), `/<group> <knob> <value>` sets (Toggle accepts on/off/0/1, Dropdown a value, a label,
  a number inside a numeric ladder's span, or an index), `/<group> <button>` presses,
  `/<group> reset` restores every Default. No aliases.
- **cx.cfg:** Format per T: Toggle `0/1`, Slider invariant float / int, Dropdown the stored
  `Values[i]` (`post.tonemap=aces`, `ui.font=14`), Swatch `rrggbbaa`, Text raw, List the items
  joined with `|`.
- **/knobs:** walks groups in declaration order, `key=value (default d) [tier] [restart]` one
  per knob, `(boot b)` when it differs, then every `KnobSurface.Note` supplier. General » About's
  *Copy my settings for a bug report* puts the same text on the clipboard. Gated command.
- **Panel row = the Knob.** No `SetAct` for anything global.

## 2. The file

- The panel writes **`Settings.Path`**, the file `Settings.Load` latched pre-main; never
  `Native.ConfigPath`. The `Ready`/deferral gate leaves the write path. A `-userdirectory`
  client keeps its cx.cfg under the default dir, as its boot keys already do.
- **Off-default knobs only** (`V != Default`). Reset deletes the keys; an untouched knob follows
  a later release's default.
- **Generated:** one fixed header comment ("written by CX; comments are not preserved; edit
  with the client closed"), then one alphabetical list of (off-default declared keys ∪ unknown
  keys verbatim).
- **Read once, pre-main.** No re-read on panel open, no watcher; a hand edit mid-session is
  overwritten by the next write-back, which the header says.
- **Write:** every set restarts a ~1 s trailing timer; the timer fires on a pool thread, walks
  the registry, `Format()`s each knob, writes `cx.cfg.tmp`, then `File.Move(overwrite)`. Last
  writer wins. No write-if-changed compare. The render thread never touches the disk; the input
  thread only arms the timer.
- **Boot holds the writer.** Until the host finishes booting, an arm is counted and dropped, not
  scheduled: boot's own sets are self-checks moving a real knob and putting it back, and no player
  chose any of those values, so the file keeps the text it was read from however long boot takes.
  `cx.log` names the held count when the hold lifts. The one arm that outlives the hold is the
  first run's, where there was no file to keep; off-device the write stands down entirely, because
  there the path is the real user's.
- **Boot keys** are renamed `<group>.<knob>` (`alloy.hdr`, `shadow.size`, `mouselook.sens`)
  with **no legacy read** of the flat name.
- **Restart rows** show `V` with the `↻ restart` badge, amber when `V != Boot`.
- **Retired:** `cx-camera/chat/combattext/dialog/nameplate/quickbar/ui.cfg` writers and their
  `ToText`/`Parse` round-trips; `ConfigFile.Load/Save/Baseline/ReadPath`. Surviving: `ForEachPair`,
  `ReadTextNow`, `Ready` (HotkeyStore's gate).
  `cx-hotkeys.cfg` keeps exactly the `[token=hex]` consent sections.
- No migration code: there are no users yet.

## 3. The panel

Pinned by the #560 prototype, Variant B (Roomy).

- **Geometry:** one centred window ≈70 %×75 % of the screen (width capped in `Em` on wide
  monitors), draggable, not resizable, Escape closes, takes keyboard focus. Columns ≈ 18 / 22 / 60,
  each scrolling independently, scrollbar in the chat window's chrome palette. Within the knob
  column, controls share a fixed right-hand control column width (`ControlColW`) so sliders (with
  or without units), dropdowns, text inputs, key binds, and label/help wrapping align vertically.
- **Header:** title, live search input (`Ctrl+F` or `/`, multi-word matching across all visible
  User and Advanced knobs; highlights matching categories and submenus in the sidebars with
  match-count badges, dims non-matching entries, and filters the active submenu's knob list in
  place to show only matched knobs; clear `×` button and `Esc` to exit search), collapse, close.
- **Categories:** **General · Interface · Camera · Controls · Audio · Graphics**
  (`KnobPanel.KnobCategories`), in that order. A visual `ALLOY ONLY` divider separates
  stock-compatible categories from **Graphics**, and a compact always-visible **Alloy** toggle card
  sits docked at the bottom of the category sidebar showing the renderer's live status (`Vulkan
  active`, `Stock OpenGL`, `↻ Restart: off/on`, or `Unavailable`).
- **Submenus are shared and sliceable.** The middle column lists the category's submenu *names*;
  a group (or individual knobs routed via `KnobGroup.Place` / `InPanel`) joins any submenu by
  `(EffectiveCategory, EffectiveSubmenu)` in `EffectiveOrder`, and a shared submenu heads each
  slice with its `EffectiveTitle`. A group with no User or Advanced row and no `PanelStatus` is not
  panel content (`Shown`).
- **Alloy badges & gating:** Cross-cutting Alloy-only knobs (`AlloyRequirement.Required`) wear an
  `Alloy` pill badge (and partially Alloy-dependent knobs such as Steam Audio raytraced acoustics
  wear `Alloy 3D`). When `alloy.enabled` is off or Vulkan is unavailable, Alloy-required rows dim
  to 42 % and a banner strip explains the state (with a one-click re-enable strip when turned off),
  while all stock-compatible categories remain live and usable.
- **Footer:** bottom bar across the content column (registry mode only), keeping **Reset section**
  safely away from the top-right close `×`. The left side shows `"Changes save automatically"` or
  an amber count of restart-pending settings (with a tooltip naming them). **Reset section** is
  dimmed when the active submenu is already at defaults and requires a two-click confirmation (3 s
  window) to reset only the active submenu's User + Advanced rows.
- **Animations:** mild zero-alloc transitions driven from `KnobPanel.Clock` — smooth wheel
  scrolling, sliding toggle pills with colour interpolation, gliding category/submenu accent bars,
  subtle fade + vertical settle on section switches, and quick dropdown unfold.
- **Row** = label with **one line of help beneath it**, control right-aligned; ≈3.3 em at 14 px
  base (a row without help, or an Advanced row, is compact at 2.4 em). The `(?)` tooltip marker
  appears only on Advanced rows that have help.
- **Master toggle** = boxed first row of its group, bolder label. **Sections** = small-caps
  headers. **Advanced** = ONE collapsed `▸ Advanced` disclosure at the bottom of the submenu;
  open, it holds every group's Advanced rows, each under its `Title` heading in a shared submenu.
- **Greying is per group.** Each group of the submenu carries its own gate -- its own master plus
  every ancestor's through `parent:` -- and an off gate greys that group's *value* rows to 42 %
  and makes them inert. One group's off master never touches another's rows. **Master rows,
  action rows and link rows stay live**, tree-wide, no per-row flag. A `Disabled` or
  server-enforced knob greys on its own.
- **A slice placed away from its group** (`Place` / `InPanel` into another submenu) keeps its group's gate. Its
  master row is elsewhere, so an off master lays the ancestor-shaped strip there too, naming the submenu that holds it.
- **The strip** sits above a group's rows whenever a gate is off, and comes in two shapes:
  an off *ancestor* reads "<Label> is off — these settings apply once it is enabled in
  <Category> » <Submenu>" (plus "(restart)" for a Restart master) and is not pressable; the
  group's own **ChatOnly master** reads "<Label> is off (<key>=0 in cx.cfg) — click here to turn
  it back on" and **pressing it sets the master on** and re-lays out. A gate flipped from chat
  since the layout re-lays out before the next hit test (`StripsStale`).
- **Off-default marker** = blue dot at the row edge + a dot on the submenu name. Hovering a live
  row's dot turns it into a framed `↻` button with a tooltip naming its default (or current quality
  preset rung); clicking it resets that row alone (`Knob.Reset()`), cascading when the row is a
  preset driver. **Reset section** sits in the bottom-right footer (two-click confirm, slice-scoped
  to the active submenu's User + Advanced rows).
- **Restart badge** `↻ restart`, amber when `V != Boot`.
- **Dropdown:** click opens a list; the list scrolls (font size has 27 entries); past 8 entries a
  search row sits above it and typed text filters by substring, Enter picks a lone match (CX-681). Replaces the
  cycle button everywhere.
- **Slider:** inline value box; applies while dragging.
- **Swatch:** expands to R/G/B/A channel rows in place.
- **Status line:** a read-only panel element above a group's rows, and **`PanelStatus` only**
  (Display's "Running: Alloy / Vanilla — <reason>"; Preset's "High, 3 settings changed from
  it."; Hotkeys' "Approved on this server: …"). A group's diagnostic `Status` never reaches the
  panel. A group's `Header` note, where it has one, leads the status line.
- **Link row:** address text; press copies it to the clipboard
  (`SymbolMap.SdlSetClipboardText`, resolved on both platforms), the row flashes "copied".
- **Face:** the panel draws in its own fixed **20 pt design × GUI scale** (the FPS overlay's
  `FacePx` pattern), never in `ui.font`.
- **Apply model:** instant apply, debounced write.

### Doors

1. **`/settings`** — always dispatches, regardless of `general.commands` and of
   `chat.enabled`. Seam: a `Chain` on `CGuiInGameChatPrompt::HandleEnter` (Linux `0x679c50`
   nm; Windows needs an `At` row, the class is not exported) that reads the prompt's edit text,
   runs `CommandRegistry.TryDispatch`, skips the original on a hit. The hotkey observer already
   sits on the same symbol. Consequence: with the gate on, every `/<group>` command dispatches
   from the vanilla prompt too.
2. **The gear** at the main menu: 64 px at 1080p, 24 px inset lower-left, scales with the game
   UI scale, brightens and turns on hover; a glyph-atlas sprite. Main-menu only by requirement.
   Build facts from the research: present and the roll-call already run at the menu (only
   content gates on `InGame`); `SyncUiScale`'s `InGame` guard lifts; the #451 yield
   (`GuiObjectHitCheck` mask 1) would hand every menu press to the viewport-filling
   `CMainMenuBackgroundPanel`, so the gear needs an exemption from the yield; discriminators
   `CClientExoAppInternal+0x98` (live `CMainMenuPanel*`) and `+0x5f0` (reached-menu latch),
   both `Same` on Windows. Owed live checks before the gear ships: `/keydiag` click over empty
   menu background (`gui=` non-zero?); the pixel anchor via `MapGuiSceneToScreen` (sret) at the
   user's resolution; the Windows menu was not looked at.

## 4. The tree

Categories in order: **General · Interface · Camera · Controls · Audio · Graphics**
(`KnobPanel.KnobCategories`). Every group (and optional per-knob `Place()` slice) declares an
`order:`; submenus appear in the order of their lowest-ordered slice, and a shared submenu heads
each slice with its `title`. Stock-compatible categories come first, followed by the `ALLOY ONLY`
divider and **Graphics**. The orders below reflect the reorganized tree (`General`: General +
Character animations, About; `Interface`: Theme & Fonts, Windows & HUD, Chat, Nameplates & Combat,
Quickbar, Radial Menu, Dialog, Inventory, Spellbook, Server Windows (NUI); `Camera`: Chase, Top-down,
Driving, Free & Action; `Controls`: Targeting, Interact, Server Hotkeys; `Audio`: Sound;
`Graphics`: Renderer & Quality, Post-Processing, Lighting, Shadows & Reflections, Environment,
Weather & Storms, Effects & Visuals).

Groups with no User or Advanced row and no `PanelStatus` have no submenu at all: `water`,
`emitsim`, `view`, `models`, `mdl`, `dbtiles`, `knobs`. Their keys, their `/<group>` command and
their `/knobs` lines are unchanged; they are simply not panel content (ADR 0030 §2).

A ChatOnly family is one row per group here — the key list, the kind where it is uniform, and
what the family is for. `/knobs` is the complete list.

### 4.1 General

**General** — group `general` (100), no master. Header: "No master switch: every feature has
its own, and *no CX* is an uninstall."

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|
| general.commands | Enable chat commands | T | off | U | L | — | Lets `/grass`, `/shadow` and the other CX commands work in chat. Off, they go to the server like any other text — some servers use the same names. `/settings` always works. |
| general.hookdebug / pin / resizeat / frametimes / steplog | — | T, S | as declared | C | R, `frametimes` and `steplog` L | — | funchook trace, main-thread affinity, the timed window resize, the per-frame time list in the log, and the step guard's refusals and player position in the log |
| halos.enabled | Light halos | T | on | U | L | — | Group `halos` (104), shared under General » General. Shows glowing halos and lens flares around torches and bright lights. Turn off to disable light halos in both Alloy and the stock OpenGL renderer. |

cx.log is always written: no setting turns it off, and a key an older CX wrote for that is dropped when cx.cfg is read.

**Workshop** — group `workshop` (105), master `workshop.enabled` (on, Restart), `OwnSurface = true` (hidden from the main CX Settings panel; configured in the Mod & Asset Manager's dedicated Settings tab via `/mods` or the `❖` icon beside the settings gear). Per-profile enable toggles, custom titles, linked folders, and dual-tier load order persist alongside cx.cfg in `cx-mods.cfg` (migrating legacy `cx-workshop.cfg`).

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|
| workshop.enabled | Enable CX Mod & Asset Manager | T | on | U | R | — | Mounts Steam Workshop, override/, mods/, development/ (.hak/.erf & folders), and linked git/dev repos with per-profile load order, dependency validation, and live dev hot-reload. Off, the stock client handles mounts. |
| workshop.manage | Open Mod & Asset Manager... (/mods) | B | — | U | L | — | Opens the Mod & Asset Manager (also via /mods when general.commands is enabled) to manage Override and Development packages, switch profiles, resolve overlaps, link external folders, and monitor live hot-reloads. |
| workshop.refresh | Refresh all mod sources | B | — | U | L | — | Re-scans Steam Workshop, override/, mods/, development/, and linked folders. Both Development and Override visual assets reload live even in-module; 2DA/TLK changes apply on next module load. |
| workshop.priority | Workshop/Mods vs local override | D | Below local override / Above local override (stock) · Below local override | U | L | — | Controls whether loose files directly in local override/ win over Override-tier packages (default) or packages override loose files as in the stock client. |
| workshop.dev_priority | Dev packages vs development/ root | D | Below development/ root / Above development/ root · Below development/ root | U | L | — | Controls whether loose files directly in development/ win over managed Dev packages (70M band) or managed Dev packages beat development/ (71M+ band). Both always outrank Override and server NWSync/HAKs. |
| workshop.recursive | Scan nested asset subfolders | T | on | A | L | — | Indexes files placed inside nested subfolders of mod packages and git repositories while ignoring .git, node_modules, and editor swap files. |
| workshop.dev_watch | Live hot-reload in development/ & linked Dev folders | T | off | U | L | — | Automatically detects edited textures, materials, shaders (.shd), models, fonts, and 2DAs in active Development-tier packages and reloads GPU/engine caches live. |
| workshop.dev_reload_toast | Show HUD toast on asset hot-reload | T | on | U | L | — | Shows a brief HUD notice whenever Development assets are hot-reloaded. |
| workshop.metadata | Fetch Steam Workshop names | T | off | A | L | — | Fetches mod titles and descriptions from the Steam Workshop web API for Workshop items not yet cached in cx-mods.cfg. |
| workshop.path | Custom Steam Workshop folder | X | "" | A | R | — | Optional path to a Steam root, steamapps folder, or workshop content/704450 folder. Leave blank for automatic discovery. |
| workshop.scale | Window scale | S | 0.75–2 × step 0.05 · 1 | U | L | — | Scales the Mod & Asset Manager window relative to the game's UI scale. |
| workshop.opacity | Background opacity | S | 0.25–1 step 0.05 · 0.97 | U | L | — | Background opacity of the Mod & Asset Manager window. |
| workshop.x / y / placed | — | S, T | window state | H | L | — | persisted Mod & Asset Manager window position |

**Performance** — group `perf` (107), master `perf.enabled` (off, Restart). Sub-toggles are Advanced and Live. The master also installs the Rust NUI layout solver (hooks on kiwi's five solver entry points): with it off those hooks are absent and `nui.solve` only drives the indexed-substitute path. With it on, `nui.enabled` / `nui.solve` / `nui.solvecheck` are read when a group's solver is reset; a change never moves a solver that is mid-layout.

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|
| perf.enabled | CPU optimizations | T | off | U | R | — | Enables faster client-side CPU paths for data loading, world updates, and UI responsiveness. Off leaves default client paths untouched. |
| perf.twoda | Table lookup optimization | T | on | A | L | Data & Resources | Speeds up repeated game data table lookups. |
| perf.resman | Resource loading optimizations | T | on | A | L | Data & Resources | Master live toggle for client resource loading optimizations. |
| perf.resman_override | Override lookup fast path | T | on | A | L | Data & Resources | Reduces overhead when checking for resource overrides. |
| perf.resman_index | Resource index optimization | T | on | A | L | Data & Resources | Speeds up lookups across mounted game resources. |
| perf.resman_nwsync | NWSync read optimization | T | on | A | L | Data & Resources | Reduces per-read overhead when loading NWSync assets. |
| perf.resman_encap | Archive read optimization | T | on | A | L | Data & Resources | Speeds up reads from encapsulated resource archives. |
| perf.tlk | String table optimization | T | on | A | L | Data & Resources | Speeds up repeated text and string-table lookups. |
| perf.obj_table | Object lookup optimization | T | on | A | L | Data & Resources | Speeds up client game-object lookups. |
| perf.gff_index | Structured data optimization | T | on | A | L | Data & Resources | Speeds up repeated structured game-data lookups. |
| perf.ai_lookat | Creature look-at optimization | T | on | A | L | World & AI | Reduces CPU work spent on nearby creature look-at updates. |
| perf.ai_lookat_stride | Look-at update interval | S | 1–32 frames step 1 · 8 | A | L | World & AI | Update interval in frames for distant idle creatures (1 = every frame). |
| perf.ai_noline | Movement check optimization | T | on | A | L | World & AI | Speeds up creature line-of-movement checks in crowded areas. |
| perf.ai_setwind | Wind update optimization | T | on | A | L | World & AI | Reduces redundant per-object wind state updates. |
| perf.walkmesh_grid | Walkmesh query optimization | T | on | A | L | World & AI | Speeds up terrain and walkmesh height queries. |
| perf.aabb_iterative | Line-of-sight optimization | T | on | A | L | World & AI | Uses a streamlined walkmesh line-of-sight traversal. |
| perf.defer_map_icons | Deferred map icons | T | on | A | L | World & AI | Defers minimap icon setup during area loads until needed. |
| perf.border_index | Area border optimization | T | on | A | L | World & AI | Speeds up area border setup during area transitions. |
| perf.net_crc | Network checksum optimization | T | on | A | L | Network & UI | Speeds up network packet checksum work. |
| perf.net_uncompress_guard | Compressed frame pre-check | T | on | A | L | Network & UI | Adds lightweight checks on compressed network frames. |
| perf.gui_hit_memo | UI hit-test caching | T | on | A | L | Network & UI | Reduces repeated UI hit-test work within a frame. |
| perf.gui_feedback_memo | Hover pick caching | T | on | A | L | Network & UI | Briefly caches stationary cursor world picks. |
| perf.gui_feedback_ttl_ms | Hover pick cache window | S | 0–100 ms step 2 · 16 | A | L | Network & UI | How long a stationary hover pick may be reused (0 disables caching). |
| perf.gui_bubble_sweep | Floating bubble optimization | T | on | A | L | Network & UI | Speeds up layout when many chat or feedback bubbles are onscreen. |

**About** — group `about` (110), no master, no value row. `PanelStatus` (and `Status`) =
`Product.About`: product name + version (`AssemblyInformationalVersion`), author, contact, from
the one `CX.Framework.Product` const set that `HotkeyProtocol.AbuseContact` also reads. Bare
`/about` prints the same three lines, then the link.

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|
| about.releases | Releases | Lk | `Product.Url` | U | — | — | link row: press copies the address |
| about.copy | Copy my settings for a bug report | B | — | U | — | — | Copies every CX setting, and what CX found when it started, to the clipboard -- paste it into a bug report. |
| about.savelog | Save my log for a bug report | B | — | U | — | — | Saves cx-report.log next to cx.log and copies its path. Attach cx-report.log to your report, not cx.log: CX keeps writing cx.log while the game runs, and Discord or the browser refuses a file that changes while it uploads. |
| about.savebundle | Save bug report (.zip) | B | — | U | — | — | Saves a single cx-bugreport.zip next to cx.log containing cx-report.log, settings + GPU/driver info, and the latest framedump (if any), and copies its path. |
| about.updates | Tell me about new CX releases | D | Not answered yet / Yes / No · Not answered yet | U | L | — | Once a session CX asks the CX releases page whether a newer release is out, and shows a badge on the main-menu gear. It never downloads or installs anything. |
| about.updatecopy | Copy download link | B | — | U | — | — | Copies the CX releases page's address. Shown while a newer release stands; its note names the release and its changelog lines. |
| about.updatesum | Copy checksum | B | — | U | — | — | Copies the SHA-256 of this release's zip for your OS. Shown while a newer release stands whose signed notice names that zip; the row shows the zip's name and checksum. |
| about.updatemute1 | Don't tell me about vX.Y.Z | B | — | U | — | — | Hides the badge and this release until a newer one is out. Shown while a newer release stands; the label names it. |
| about.releasekey | Copy release key | B | — | U | — | — | Copies the release key this install trusts, as an `allowed_signers` file for checking a download. Always shown; the row shows each key's fingerprint as `ssh-keygen` prints it. |
| about.updatefound / updateseen / updatemute | — | X | "" | H | L | — | the newest signed release found, the one About was last opened for, and the one muted |

While **Tell me about new CX releases** is unanswered, the main-menu gear wears a badge whose
tooltip asks *Should CX tell you about updates?*, and CX makes no request. On Yes, CX fetches
`cx-update` and `cx-update.sig` from the latest release once a session, off the game thread, and
takes the notice only when one of its built-in keys (`packaging/allowed_signers`) signed it under
the `cx-update` namespace and its version is past the running build's. A newer release the player
neither muted nor opened About for raises the badge (*An update is available: v0.14.0*); a press on the
gear opens General » About, and viewing it takes the badge down until a newer release. The badge
never draws in play. cx.log's first line and the crash report name a newer release a session found.

The `knobs` group — the `/knobs` walk plus every `KnobSurface.Note` supplier (symbol rot,
EngineLayout, font registry state, VRAM, camera feel, post-stack hosting) — has no row and no
`PanelStatus`, so it is a chat surface with **no submenu**. *Copy my settings for a bug report*
puts exactly that text on the clipboard; a refused clipboard logs loudly and never looks like a
copy.

### 4.2 Interface

**Windows & text** — groups `ui` (200), `fps` (202, *FPS overlay*), `nui` (204, *NUI windows*).

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|
| ui.font | Text size | D | 6 … 32 pt, every point · 18 | U | L | — | Size of the text in every CX window and label. Each element may set its own in its Text rows; a chat window on its gear. |
| ui.typeface | Typeface | D | `default` + the base game's own families + every `font.<name>`, installed family and family the loaded content supplies · default | U | L | — | The font every CX window draws with: the built-in DejaVu Sans, a `font.<name>` from cx.cfg, one installed on this machine, one of the base game's own (listed first, under `default`), or one a server's hak or NWSync supplies. Each element may pick its own in its Text rows. Type in the list to search. An older full name (DejaVu Sans Bold) is read as its family, weight and style. The list is open: a saved family the content has not loaded yet is kept and draws the built-in face until it does. A server may hold it, and `ui.weight` and `ui.style`, like every element's typeface, weight and style rows; a typeface hold takes only a listed family (`docs/ui-policy-contract.md`, Fonts). |
| ui.weight | Default weight | D | 100 … 900, by 100 · 400 | U | L | — | Shown while the Typeface is an installed family. How heavy the letters are, for text that asks for no weight of its own: 400 is regular, 700 bold. A family without that weight draws the nearest one it has, as a web browser picks; a `font.<name>`, a hak's font and the built-in face keep their own. |
| ui.style | Default style | D | Normal / Italic · Normal | U | L | — | Shown while the Typeface is an installed family. Upright or italic letters, for text that asks for no style of its own. A family with no italic draws upright. |
| ui.look | Look | D | Game art / Flat colour · Game art | U | L | Look | Every CX window, chat included: Game art wears NWN's own GUI textures and colours (a server may re-skin them or hold this choice); Flat colour draws plain panels in the palette below. Server-holdable. |
| ui.palette | Palette | D (open) | Slate / Ember / Moss / Wine / Ash / Custom / every `cxpal_<id>` found · Slate | U | L | Look | The colours of every CX window in the Flat colour look: a built-in set, Custom, or a palette file (the player's in override/, or the server's content). An id not found yet is kept and draws Slate. Server-holdable. |
| ui.transition | Theme transition | T | on | U | L | Look | Animates a radial sweep across the screen when switching window style or colour palette. Server-holdable. |
| ui.sounds | UI sound effects | T | on | U | L | Look | Plays classic interface click, toggle, and window open/close sounds across CX windows. Server-holdable. |
| ui.stocksounds | Stock window sounds | T | off | A | L | Look | Use the stock sound files for window open/close. Smooch. Shown while UI sound effects is on. Server-holdable. |
| ui.motion | UI animations | D | Full / Crisp / Off · Crisp | U | L | Look | Controls UI glides, fades, and smooth scrolling. Crisp snaps tightly; Off disables UI motion for an instant classic feel. Server-holdable. |
| ui.custom_&lt;role&gt; | the role's label (Window, Accent, Text, ...) | Sw | slate's colour per role (opaque `ff`) | U | L | Custom palette (accordion) | 28 compact rows inside the Custom palette accordion directly under Colour palette (RGBA, including alpha); editable while Palette is Custom. Saved/copied palettes emit `#rrggbb` when opaque and `#rrggbbaa` when translucent. |
| ui.customfrom / customsave / customcopy / custompaste | Copy from previous palette / Save to override folder / Copy palette to clipboard / Paste palette from clipboard | B | | U | | Custom palette (accordion) | Seed Custom from the last palette; write `override/cxpal_<customname>.txt`; copy the palette as file text; import palette text from the clipboard into Custom. |
| ui.customname | Palette file name | X | mine | U | L | Custom palette (accordion) | The id Custom saves under: 1-10 of a-z, 0-9, _. |
| ui.edgesnap | Snap to screen edges | T | on | U | L | — | Dragged CX, server, and built-in game windows stick to the screen edge and to each other. |
| ui.nativemove | Movable game panels | T | off | U | L | — | Drag built-in game panels to reposition them with edge and grid snapping. Hold Alt to drag from anywhere on a panel. Turning this off returns panels to their default positions. Server-holdable. |
| ui.nativereset | Reset game panel positions | B | | U | | — | Returns all moved built-in game panels to their default positions. |
| ui.nativepos | — | X | `""` | H | L | — | Serialized saved screen positions for moved built-in game panels. |
| ui.settingsscale | Settings panel scale | S | 0.75–2 × step 0.05 · 1 | U | L | — | Scales the CX Settings panel relative to the game's UI scale. |
| ui.settingsopacity | Settings panel opacity | S | 0.25–1 step 0.05 · 0.97 | U | L | — | Background opacity of the CX Settings panel. |
| ui.textedit | Modern editing in game text boxes | T | on | U | L | — | The game's own text boxes get selection (mouse drag, double-click, Shift+arrows, Ctrl+A), Ctrl+C/X/V, and Ctrl+arrow/Backspace/Delete by word. Needs the Alloy renderer. |
| ui.streaming | Show streaming progress | T | on | U | L | — | A thin bar at the top of the screen while the area is still arriving after the load screen: textures, geometry and light charts. You can play meanwhile; it hides once everything has landed. Needs the Alloy renderer. |
| ui.hidehudcursor | Hide cursor when HUD is hidden | T | **off** | U | L | — | Hides the mouse cursor while the HUD is toggled off with H in any camera mode. Camera movement and clicking still work normally; the cursor reappears for dialogs, menus, and when the window loses focus. |
| ui.hoverfocus | Focus a window by hovering | T | off | A | L | — | A CX window takes the keyboard when the pointer rests on it, without a click. |
| ui.snap | Snap windows to a grid | T | off | A | L | — | Dragged or resized CX, server, and built-in game windows land on grid points and show an alignment grid. |
| ui.gridpx | Grid size | D | 25 / 50 / 75 / 100 / 150 / 200 px · 50 | A | L | — | Spacing of the grid points, in screen px. |
| ui.consolescale | Console text size | S | 1–3 × step 0.25 · 1.5 | A | L | — | Size of the ~ console and the other text the game prints on screen, over the game's own 14 px grid. Needs the Alloy renderer. |
| ui.consoleoutline | Console text outline | D | Off / Thin / Thick · Thin | A | L | — | A dark edge around the letters of the ~ console and the other text the game prints on screen, so they read over a bright scene. Needs the Alloy renderer. |
| ui.stocktips | Use CX tooltips for game windows | T | **off** | U | L | Tooltips | Draws tooltips on stock game windows (inventory, containers, stores, spellbook, character sheet, quickbar, HUD buttons) with CX's font, colours, look, and fade timings instead of the game's built-in bubble. |
| ui.tipdelay | Tooltip delay | S | 0–2 s step 0.05 · `Tooltip.DelaySec` | A | L | Tooltips | How long the pointer rests on something before its tooltip shows, in every CX window and on the CX quickbar. Moving to a neighbour while one shows skips the wait. |
| ui.tipfadein / tipfadeout | Tooltip fade in / Tooltip fade out | S | 0–1 s step 0.01 · `Tooltip.FadeInSec` / `Tooltip.FadeOutSec` | A | L | Tooltips | How long a tooltip takes to fade in, and to fade out once the pointer leaves. 0 is instant. |
| ui.tipopacity | Tooltip opacity | S | 0.5–1 step 0.05 · 0.98 | A | L | Tooltips | Background opacity of CX tooltips. |
| fps.enabled | Show FPS and ping | T | **off** | U | L | — | Frame rate, frame time and server round-trip in the top-right corner. |
| fps.scale | Overlay scale | S | 0.75–2.5 × step 0.05 · 1 | A | L | — | Scales the FPS and ping overlay. |
| fps.opacity | Background opacity | S | 0–1 step 0.05 · 0.65 | A | L | — | Background opacity of the FPS and ping overlay. Set to 0 for text only. |
| fps.abovenui | Draw above NUI | T | off | A | L | — | Draws over the server's NUI windows and takes clicks where they overlap. |
| fps.x / y / placed | — | S, T | window state | H | L | — | persisted FPS overlay position |
| fps.font / typeface / outline | Text size / Typeface / Text outline | D | 14 · default · off | A | L | Text | the readout's element text rows (below) |
| nui.enabled | Enable CX NUI fixes | T | on | U | L | — | Speed and usability fixes for the windows servers build with NUI. Off, they behave exactly as in the stock client. |
| nui.sounds | Window & button sounds | T | on | U | L | Feel & appearance | Plays classic open, close, click, and scroll sounds when interacting with server windows. |
| nui.shadows | Window drop shadows | T | on | U | L | Feel & appearance | Adds a soft drop shadow behind framed server windows so they feel grounded against the game world. |
| nui.pressfeedback | Instant click feedback | T | on | U | L | Feel & appearance | Shows an immediate pressed inset on server window buttons so clicks feel responsive before the server replies. |
| nui.loader | Wait for server window data | T | on | U | L | Feel & appearance | Holds a newly opened server window briefly so its data arrives before it appears, and shows a clean loading placeholder if the server takes longer. |
| nui.opacity | Window background opacity | S | 0.25–1 step 0.05 · 1 | U | L | Feel & appearance | Background opacity of framed server windows. Text and icons stay fully readable. Needs Alloy. |
| nui.snap | Snap server windows | T | on | U | L | Feel & appearance | Moved or resized server windows snap the way CX windows do, to whatever Snap to screen edges and Snap windows to grid allow. |
| nui.fitscreen | Fit windows to the screen | T | on | U | L | Feel & appearance | Shrinks a movable server window that is larger than your screen, so its title bar cannot end up off-screen and out of reach. A window the server hides by giving it no height stays hidden. |
| nui.smooth | Smooth scrolling | T | on | U | L | — | The mouse wheel glides a NUI list to its new position instead of jumping there. |
| nui.autohide | Hide scrollbars with nothing to scroll | T | on | U | L | — | A NUI list whose content fits shows no scrollbar, instead of a full-length one that does nothing. |
| nui.hoverbars | Show scrollbars only under the mouse | T | off | A | L | — | A NUI list's scrollbar fades out while the pointer is elsewhere and back in when it is over the list. Text boxes keep theirs. |
| nui.colortokens | Color tokens in NUI text | T | on | A | L | — | A server's NUI text shows its colour tokens as colour, the way the game's own windows do. Off, the tokens show as the stock client shows them. |
| nui.itemicons | Item icons in NUI windows | T | on | U | L | — | A server's NUI window can show an item's own icon in its real colours, as the inventory does. Off, those images show the stock error sprite. |
| nui.explain | Explain broken layouts | T | on | A | L | — | Lists the rules that contradict each other and the elements they belong to, instead of only "The constraint can not be satisfied." |
| nui.thumb | Shortest scrollbar handle | S | 0 … 4 × its width, step 0.5 · 2 | A | L | — | A long list's scrollbar handle never gets shorter than this. 0 = stock. |
| nui.cards | Rich cards on NUI elements | T | on | U | L | — | A server can declare a card for a NUI element, such as an item's details, and it shows beside the element while the pointer rests on it. Off, the server's plain tooltip is all you get. |
| nui.heldimage | Show what the server says you are holding | T | on | U | L | — | When a server's NUI window says you picked something up, its image follows the pointer until you place it. Off, nothing follows the pointer. |
| nui.drag | Drag items in server windows | T | on | A | L | — | Hold the mouse button on an item in a server's window and drop it where you want it. Off, a press is a click: you click the item, then click where it goes. |
| nui.modelview | Live models in NUI windows | T | on | A | L | — | A server's NUI window can show a character as a live, animated model, as the character screen does. Off, those images stay empty. |
| nui.cxjson | Settings inside a server's windows | T | on | A | L | — | A server's NUI window can carry CX settings in its own JSON: a card, a live model, a themed frame. Off, those members are ignored and the window is the stock one. |
| nui.hitdebug | Log the NUI element under the pointer | T | off | A | L | — | Writes a line to cx.log each time the pointer moves onto another element of a NUI window: its id, list row and rectangle. For people building windows. |
| nui.cull / solve / solvecheck | — | T | on / on / off | C | L | — | the widget skip, the fast layout solve and its step-by-step check |
| nui.cardfile / cardlatefile / cardlatesec / cardforce / policyprobe / heldprobe | — | X, S | empty, except the late file's 0 s delay | C | L, `heldprobe` R | — | the card and window-property test files a server's lines are read from, the late file's delay, and the held-image probe |

Bare `/nui` prints how many widget draws the skip saved since the last ask, and how many
tableau rows the layout solves visited of how many. The `@item:` contract: a NUI image whose
resref string is `"@item:" + ObjectToString(oItem)` draws that item's own inventory icon
(CX-155).

**Chat** — groups `chat` (210), `snippets` (212, *Shortcuts*, parent `chat.enabled`), `chatlog` (214, *Chat logging*). Chat's
header: "Window animation, background opacity and shape, and tabs are on each window's own gear." The chrome
colours are not chat's: every chat window reads the shared look (`ui.look` / `ui.palette`), so its
background is `PanelBg`, a gradient runs to `NavOn`, the header band is `HeaderBg`, the accent
`Accent`, the typing bar `Input`, the selection `Selected` and the outline `Border`, each at the
alpha that surface draws. Under `ui.look=native` the window wears NUI's own art instead — the
nine-sliced frame, a button per tab, the edit box under the input line, and the engine's 18 px
scrollbar, which the text width reserves and the thumb hit-test shares.

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|
| chat.enabled | Enable the CX chatbox | T | on | U | **R** | — | CX's own chat: multiple windows, tabs, portraits, tells routing. Off, the stock chat window runs. Takes effect at the next launch. |
| chat.tellopen | When a tell arrives | D | nothing / open a tab / open a window · nothing | U | L | — | Where a tell from someone new lands: nowhere special, a new tab in the main window, or its own window. |
| chat.tellname | Name on tell tabs | D | login name / character name · login name | U | L | — | What a tell tab or window is called: the player's login name, or the character they are playing. Shown while tells open a tab or a window. |
| chat.behindwindows | Keep chat behind game windows | T | **off** | U | L | — | Let game panels and NUI windows cover the chat and receive clicks and scrolling. Overrides Draw above NUI. |
| chat.playertip | Player name on portrait hover | T | on | U | L | — | Hovering a portrait in the chat log shows the login name of the player who sent the line. With portraits off, hover the character's name instead. |
| chat.notify | Desktop notification when a player speaks | T | **off** | U | L | — | While the game window is in the background, a line another player's character says to you (talk, whisper, shout, party, tell, or a DM speaking) shows as a desktop notification. Server messages, combat and feedback never do. At most three a second; lines past that raise none. |
| chat.voicemenu | Voice command menu | D | over the chat window / in its own window · over the chat window | U | L | — | Where the menu V opens shows. Over the chat window, it fades in on top of the main chat window. In its own window, drag it by its title to anywhere on the screen and it opens there from then on. |
| chat.voicegrow | Voice command menu grows | D | down / up · down | U | L | — | In its own window, which way the menu grows when a longer list opens. Up keeps its bottom edge where you put it. |
| chat.voicescale | Voice menu scale | S | 0.75–2 × step 0.05 · 1 | A | L | — | Scales the CX voice command menu. |
| chat.voiceopacity | Voice menu opacity | S | 0.25–1 step 0.05 · 0.92 | A | L | — | Background opacity of the CX voice command menu. |
| chat.voicex / voicey / voicebottom / voicew / voiceplaced | — | S, T | 0 / 0 / 0 / 0 / off | H | L | — | where the player dragged the voice command menu's own window, its bottom edge and the width they gave it, and whether they ever did |
| chat.tab | Tab key | D | off / complete names / cycle chat channel · cycle chat channel | U | L | Typing | What Tab does while typing in chat: nothing, finish a name at the cursor (nearest people and creatures first, then everyone online; Shift+Tab steps back), or cycle the active chat channel (Shift+Tab goes backward). |
| chat.markup | Colour emotes, speech and OOC | T | **off** | U | L | Typing | While you type, `*emotes*`, "speech" and ((out of character)) text take their own colours, so a missing closing `*` shows before you send. |
| chat.mouse | Place the cursor with the mouse | T | on | U | L | Editing | Click in the typing bar to move the cursor, drag to select, double-click to select a word, triple-click for the whole line. Shift+click extends the selection. |
| chat.drafts | Keep unsent lines | T | on | U | L | Editing | Escape closes the input without losing what you typed; it is back the next time you open chat. Each tab keeps its own unsent line. |
| chat.stickyshout | Shout | T | off | U | L | Sticky channels | Stay on Shout after sending a message instead of returning to Talk (or the last sticky channel). |
| chat.stickywhisper | Whisper | T | off | U | L | Sticky channels | Stay on Whisper after sending a message instead of returning to Talk (or the last sticky channel). |
| chat.stickyparty | Party | T | off | U | L | Sticky channels | Stay on Party after sending a message instead of returning to Talk (or the last sticky channel). |
| chat.stickydm | DM | T | off | U | L | Sticky channels | Stay on DM after sending a message instead of returning to Talk (or the last sticky channel). |
| chat.histrecall | Up-arrow history | T | off | U | L | History | Up brings back lines you sent earlier and Down walks forward again; off, the arrow keys do nothing in the typing bar. |
| chat.histsave | Remember sent lines between sessions | T | on | U | L | History | Lines you sent stay in the Up-arrow history after a restart, in `cx-chat-history.txt` beside `cx.cfg`; turning this off deletes the file. |
| chat.pairs | Close brackets and quotes | T | on | A | L | Typing | `(` `[` `"` or `*` adds the closing mark; typing it again steps over it; with text selected the mark wraps it. |
| chat.counter | Show a character count | T | off | A | L | Typing | A running count of the characters in the line, at the right end of the typing bar. A line holds up to 4000. |
| chat.delword | Delete whole words with Ctrl | T | on | A | L | Editing | Ctrl+Backspace deletes the word before the cursor, Ctrl+Delete the word after it. |
| chat.undo | Undo and redo | T | on | A | L | Editing | Ctrl+Z takes back the last change to the line, Ctrl+Y (or Ctrl+Shift+Z) puts it back. |
| chat.histsearch | Search history by what you typed | T | on | A | L | History | With text in the line, Up recalls only earlier lines that start with it. |
| chat.emotecol / speechcol / ooccol | Emote / Speech / OOC colour | Sw | e0b872ff / f2f2e6ff / 8c96a0ff | A | L | Markup colours | alpha ignored (text draws opaque) |
| `chat.w<N>.*` (rect, toggles, inputtop, sendch, anim, hold, fade, tau, outline, font, typeface, weight, style, tsfmt, tssrc, align, bgmode, bgopacity, bgangle, bgstart, bgend, autohide, autohideframe, locked, tellshere, clickthrough, abovenui, t<M>.*) | — | per-window state (`KnobBag "w"`) | | H | | — | edited on the window; a submenu reset leaves it alone. A per-window colour key from an older file is counted, logged once and dropped |
| snippets.enabled | Expand chat shortcuts | T | on | U | L | — | Type a shortcut, then a space (or Enter), and it turns into its text. Ctrl+Z right after takes it back. |
| snippets.list | Shortcuts | L | empty, hint `;bow *bows deeply*` | U | L | — | Each entry is the word to type, a space, then what it becomes. Enter adds the next one; clear an entry or press × to remove it. |
| chatlog.enabled | Enable chat log rotator | T | on | U | L | — | Records every chat session to dated plain-text logs (both CX format for the in-game browser and legacy NWN format for DMs and external tools). Never server-holdable. |
| chatlog.open | Open Log Browser (/logs) | B | — | U | — | — | Opens the in-game chat log browser to search, filter, and copy live or archived sessions. |
| chatlog.folder | Open Logs Folder | B | — | U | — | — | Opens your chat logs folder in your file manager and copies its path to the clipboard. |
| chatlog.key | Log Browser hotkey | K | empty (chords) | U | L | — | Key or modifier chord to open or close the in-game chat log browser (works with vanilla chat too). |
| chatlog.layout | Folder layout | D | By server / By server & character / Flat · server | U | L | — | How rotated session log files are organized inside the chat logs folder. |
| chatlog.split | New file per | D | Session / Day · session | U | L | — | Starts a fresh log file on each login or character switch, or appends same-day relogs into one daily file. |
| chatlog.combat | Log combat & feedback | T | on | U | L | — | Includes combat rolls and system feedback lines in saved log files. Turn off for RP-only files. |
| chatlog.areas | Log area transitions | T | on | U | L | — | Inserts area-change dividers into CX logs for easier navigation (legacy NWN logs stay untouched). |
| chatlog.maxmb | Max file size (MB) | S | 0–512 MB step 16 · 512 | A | L | — | Maximum size per log file before rolling to a new part (0 = unlimited). Default 512 MB. |
| chatlog.keepdays | Auto-delete after | D | Forever / 7 days / 30 days / 90 days / 180 days / 1 year · 0 | A | L | — | Automatically deletes archived logs older than this. Forever keeps every session. |
| chatlog.maxtotalmb | Total archive cap | D | Unlimited / 256 MB / 512 MB / 1 GB / 2 GB / 4 GB · 0 | A | L | — | Deletes oldest archived logs when total chat log storage exceeds this cap. |
| chatlog.scale | Browser scale | S | 0.75–2 × step 0.05 · 1 | A | L | — | Scales the in-game chat log browser window. |
| chatlog.opacity | Browser opacity | S | 0.25–1 step 0.05 · 0.96 | A | L | — | Background opacity of the in-game chat log browser window. |
| chatlog.abovenui | Draw above NUI | T | off | A | L | — | The chat log browser draws over server NUI windows and takes clicks where they overlap. |
| chatlog.x / y / w / h / placed | — | S, T | 0 / 0 / 920 / 600 / off | H | L | — | saved position, size (min 520×340), and placement flag for the chat log browser window |

**List** (kind **L**, `KnobKind.List`, `Knob<TextList>`): an immutable string list with value equality. The
panel lays one item row per entry under the label -- a text box and a remove × -- and a trailing empty box
showing the knob's `Hint`, which appends; Enter there appends and opens the next add box; an empty commit
removes an entry. Items take 240 characters (`KnobPanel.ItemMax`; other boxes keep 64) and a box being typed in
scrolls to its end. `cx.cfg` and the chat form hold the items on one line joined with `|`, a `|` or `\` inside
an item escaped with `\`.

`/newwin` / `/closewin` stay (actions). Chat's `SettingsWindow` survives as the per-window
editor: since CX-696 it *is* `KnobPanel` (a row `Source` + `Publish`, `SubFrac = 0`, `Modal`)
with ONE category column -- *Window settings*, one entry per tab (ephemeral Tell tabs stay hidden), *Add new tab...* -- and
the font rows are the window's own (`w<N>.font` / `w<N>.typeface`, absent = follow `ui.font` /
`ui.typeface`; `w<N>.outline` off / thin / thick), drawn from a face of its own on the shared
sheet. Its *Background* section holds `bgopacity` and the fill's shape — `bgmode`, and for a gradient the
direction and the two stops — since the colours it fills with come from the shared look.
The tab bar keeps only the gear: a new window is the panel header's *Copy this window*,
closing is the window category's *Close this window* (two presses; Main has no row). With more
than one window the header also holds a *Window* list, left of *Copy this window*, that switches the
panel (and the focus) to another window -- the one way back to a window set *Click-through*, which
takes no pointer. *Click-through* (`w<N>.clickthrough`) is a row of every window but Main.

**Names & combat text** — groups `nameplate` (220, *Nameplates*), `combattext` (222, *Combat text*).

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|
| nameplate.enabled | Enable CX nameplates and chat bubbles | T | on | U | L | — | Names, health and speech bubbles drawn by CX: sharper text, portraits, stacked lines. Off, the stock game's names and bubbles draw. |
| nameplate.background | Show background box | T | on | U | L | Visibility & style | Draws a themed panel behind names and chat bubbles for readability. Colours follow Interface » Theme & Fonts. |
| nameplate.look | Box style | D | Follow UI theme / Game art / Flat colour / Minimal · Follow UI theme | U | L | Visibility & style | How nameplate and chat bubble boxes are drawn. Follow UI theme matches your global Theme & Fonts setting; Minimal removes borders and drop shadows. |
| nameplate.bgopacity | Background opacity | S | 0.2–1 step 0.05 · 0.8 | A | L | Visibility & style | Background opacity of themed nameplate and chat bubble boxes. |
| nameplate.padding | Box padding | D | Compact / Normal / Spacious · Normal | A | L | Visibility & style | Inner spacing inside nameplate and chat bubble boxes. |
| nameplate.shadow | Drop shadow | T | on | A | L | Visibility & style | Draws a soft exterior drop shadow behind nameplate and chat bubble boxes. |
| nameplate.portraitframe | Frame portraits | T | on | A | L | Visibility & style | Draws a thin themed border around portraits on nameplates and speech cards. |
| nameplate.maxdist | Visible distance | S | 0–100 m step 5 · 45 | U | L | Nameplates and bubbles | Names and bubbles past this distance are not drawn. 0 draws them all. |
| nameplate.portraits | Portrait | T | on | U | L | Nameplates | A portrait beside the name. |
| nameplate.healthband | Show damage level | T | on | U | L | Nameplates | Displays each creature's damage level (such as Uninjured or Badly Wounded) beneath its name, matching the stock game. Off hides the damage level line. |
| nameplate.apart | Keep names apart | T | off | U | L | Nameplates | Nameplates that would overlap move apart and stack. Off, each stays over its creature and they overlap, as in the stock game. |
| nameplate.titles | Titles on their own line | T | on | A | L | Nameplates | A long name's part in brackets, like [Wide-Eyed Machinist], goes on a line of its own. |
| nameplate.whiletalking | Show while talking | T | off | U | L | Nameplates | Hovering or Tab still shows the nameplate of someone talking, under their bubble. The stock game hides it until they finish. |
| nameplate.speaker | Speaker | D | Name and portrait / Name only / Portrait only / Neither (stock) · Name and portrait | U | L | Chat bubbles | Who is talking: their name above the bubble, their portrait beside it. A nameplate shown under the bubble takes over what it already shows. |
| nameplate.queue | Messages kept | D | 1 / 2 / 3 / 4 · 2 | U | L | Chat bubbles | How many recent things someone said stack in their bubble. The stock game keeps 1. |
| nameplate.fadedist | Fade band | S | 0–100 m step 1 · 10 | A | L | Nameplates and bubbles | They fade out over this distance before Visible distance. |
| nameplate.behindwalls | Behind walls | S | 0–100 % step 5 · 100 | U | L | Nameplates and bubbles | How much of a name or bubble still shows while a wall or the ground hides its creature from the camera. 100 % shows it fully, as in the stock game. Alloy only. |
| nameplate.width | Text width | S | 120–480 px step 10 · 300 | A | L | Nameplates and bubbles | The widest a name or a bubble gets before wrapping. |
| nameplate.clicktotell | Click a name to tell | T | off | A | L | Nameplates | Clicking the name starts a tell. Takes the click the world would have had. |
| nameplate.font / typeface / outline | Text size / Typeface / Text outline | D | as UI · default · thin | A | L | Nameplates | the names' element text rows |
| nameplate.channelstyle | Colour by channel | T | on | A | L | Chat bubbles | Shouts, whispers and emotes get their own colour and emphasis. |
| nameplate.bubblefont / bubbletypeface / bubbleoutline | Text size / Typeface / Text outline | D | as UI · default · thin | A | L | Chat bubbles | the bubbles' element text rows |
| nameplate.anim / portraitsize / lines | — | S, D | 0–1000 ms · 180; 2–6 lines · 3; 1–32 · 32 | C | L | — | bubble animation, portrait height, wrapped lines kept per message |
| nameplate.probe | — | B | — | C | — | — | anchor dump on the next frame |
| combattext.enabled | Enable CX combat text | T | on | U | L | — | Damage numbers and combat banners drawn by CX: stacked per target, outlined, animated. Needs CX nameplates, which anchor them. Off, the stock floating text draws. |
| combattext.max | Numbers per target | S | 1–16 · 6 | U | L | — | Damage numbers shown on one creature at once; older ones are dropped. |
| combattext.life | Number lifetime | S | 200–6000 ms step 100 · 1200 | U | L | — | How long a damage number stays. |
| combattext.bannerlife | Banner lifetime | S | 200–6000 ms step 100 · 1500 | A | L | — | How long a banner (*Sneak Attack!*) stays. |
| combattext.bannersize | Banner size | S | 1–4 × step 0.1 · 1.3 | A | L | — | Banner text relative to a damage number. |
| combattext.font / typeface / outline | Text size / Typeface / Text outline | D | as UI · default · thin | A | L | Text | the numbers' and banners' element text rows; the resting size of a number, the peak face follows |
| combattext.rise / stack / lift | — | S | 0–400 px · 52; 0–120 px · 20; 0–300 px · 34 | C | L | — | rise distance, stack spacing, banner lift |

**HUD** — groups `quickbar` (230, *Quickbar & compass*), `radial` (232, *Radial menu*).

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|
| quickbar.enabled | Quickbar and compass changes | T | on | U | L | — | Off, the game's own quickbar and compass are left exactly as they are and the CX quickbar is off. |
| quickbar.replace | Use the CX quickbar | T | **off** | U | L | CX quickbar | CX draws the quickbar in place of the game's: drag it by its grip, show more sets at once, bind keys on it. Clicks, right-click menus and drag and drop stay the game's own. |
| quickbar.hidden | Hide the quickbar | T | off | U | L | CX quickbar | Moves the quickbar off-screen, CX's or the game's. The CX quickbar's keys still work. |
| quickbar.locked | Lock its position | T | off | U | L | CX quickbar | Hides the grip on the bar's left edge, so it cannot be dragged by accident. |
| quickbar.lockslots | Lock its buttons | T | off | U | L | CX quickbar | Stops dragging one button onto another, so the bar's contents cannot be rearranged by accident. Dropping from the inventory or a spellbook still works. |
| quickbar.bind | Bind keys on the bar | B | — | U | — | CX quickbar | Hover a button on the CX quickbar and press a key (with Shift, Ctrl or Alt if you like) to bind it. Backspace clears a button; Esc or a click elsewhere finishes. |
| quickbar.rows | Sets shown | D | 1 (as vanilla) / 2 (+ Shift) / 3 (+ Shift, Ctrl) · 1 | U | L | CX quickbar | More sets show the Shift and Ctrl buttons all the time instead of on the modifier press. One set swaps while Shift or Ctrl is held, as the game's bar does. |
| quickbar.arrange | Arrange sets | D | Stacked / Side by side · Stacked | U | L | CX quickbar | Stacked puts Shift above plain and Ctrl above Shift; side by side lines them up plain, Shift, Ctrl from the left. |
| quickbar.size | Size | S | 0.5–3 × step 0.05 · 1 | U | L | CX quickbar | Scale over the UI font scale. |
| quickbar.cellwidth | Slot width | S | 1–2 × step 0.05 · 1 | U | L | CX quickbar | Width of each CX quickbar button relative to its height; 1× is square, 2× matches vanilla's 2:1 wide buttons. |
| quickbar.opacity | Background opacity | S | 0.2–1 step 0.05 · 0.92 | U | L | CX quickbar | Background opacity of the CX quickbar. |
| quickbar.labels | Show key labels | T | on | U | L | CX quickbar | Each button's key in its corner. |
| quickbar.abovenui | Draw above NUI | T | off | U | L | CX quickbar | The CX quickbar draws over the server's NUI windows and takes the clicks where they overlap. Off, a NUI window covers the CX quickbar. |
| quickbar.typeface / outline | — | D | default · thin | U | L | CX quickbar | the bar's element text rows; unsized, because *Size* scales it |
| quickbar.gapx / gapy | Spacing across / Spacing down | S | 0–24 px step 1 · `QuickbarLayout.GapPx` | A | L | CX quickbar | Space between two buttons side by side, and between two stacked rows, before *Size* scales it. |
| quickbar.keys / shiftkeys / ctrlkeys | Plain keys / Shift set keys / Ctrl set keys | X | F1–F12, then the same with Shift and with Ctrl | A | L | CX quickbar keys | Twelve keys, left to right, space-separated: SDL key names with Ctrl+, Shift+ or Alt+ in front, `-` for none. *Bind keys on the bar* writes these. |
| quickbar.resetkeys | Reset keys to F1-F12 | B | — | A | — | CX quickbar keys | Confirms first. Plain F1..F12, then the same with Shift and with Ctrl, as the game's bar. |
| quickbar.align | Position | D | left / centre / right · centre | A | L | Game's quickbar | Where the game's quickbar sits along the bottom edge. |
| quickbar.bars | Black bars | T | on | A | L | Game's quickbar | Full-width bars beside the game's quickbar and under the chat. |
| quickbar.compass | Show compass | T | on | U | L | — | The compass panel of the stock HUD. Placed in **Interface » Map** under the *Compass* heading (`InPanel`); the key, the `/quickbar` command and the `quickbar.enabled` gate stay this group's. |
| quickbar.x / y / placed | — | S, T | 0 / 0 / off | H | L | — | where the player dragged the CX bar, and whether they ever did |
| radial.enabled | Enable the CX radial menu | T | on | U | L | — | Right-click menus as a nested dropdown drawn by CX. Off, the stock radial menu runs. |
| radial.lock | Lock the layout | T | off | U | L | — | Rows cannot be dragged and right-clicking one opens no edit popup. Turn off to rearrange again. |
| radial.mode | Submenus | D | Cascade beside the row / Drill down in place · cascade | U | L | — | Cascade: a submenu opens beside its row, on hover. Drill down: it replaces the list where it is, on click, with a Back row on top -- the pointer never travels. |
| radial.hotkeys | Number hotkeys | D | 1-9 & Numpad / Numpad only / Off · numbers | U | L | Behavior | Press 1-9 or Numpad 1-9 to pick a row in any CX radial or context menu, showing keycap numbers on rows. |
| radial.tradetop | Promote Buy / Sell in stores | T | on | U | L | Behavior | Moves Buy and Sell to the top of an item's right-click menu (hotkey 1) while a store is open, except on equipped items. Respects custom pinned layouts. |
| radial.opacity | Opacity | S | 0.2–1 step 0.05 · 1 | U | L | Look | The whole menu's opacity. Its colours follow Interface > Look. |
| radial.size | Size | S | 0.75–3 × step 0.05 · 1 | U | L | Look | Scale over the UI scale for the whole menu: rows, icons, text and margins. The menu shrinks itself to fit the screen. |
| radial.anim | Animate | T | on | U | L | Animation | Lists fade and slide in as they open. |
| radial.dwell | Submenu delay | S | 0–600 ms step 10 · 250 | A | L | — | Cascade only: how long the pointer rests on a row before its submenu opens; 0 opens it at once. |
| radial.animms | Animation length | S | 40–400 ms step 10 · 120 | A | L | Animation | How long a list takes to appear. |
| radial.font / typeface / outline | — | D | as UI · default · off | C | L | Text | the menu's element text rows |
| `radial.p<N>.*` (who, root, path, at, fn, param, hide, label, icon, folder, in) | — | pinned / reordered / hidden rows, folders (`KnobBag "p"`) | | H | | — | edited by drag-and-drop in the menu and its row actions; the group reset leaves it alone |

Radial's header: "Drag a row to reorder it, or drag a deep row onto the top list to keep it
there; right-click a row for the same edits, Hide and Reset."

The rearranged layout (CX-692) is content, not settings, exactly as chat's `w<N>.*`: one
`KnobBag` (`radial.p<N>.*`), in-file, no row, no command, reset-proof. Not a separate state
file: the hotkey-consent exemption exists because a token is a secret, not because it is
dynamic. One layout per (server, character): every row carries `who=<server ip:port>|<character
name>` and the menu shows the rows of the identity it opened under, carrying the others through
each save; a row without `who` (a pre-CX-694 file) is adopted by the first identity that loads.
The server half is the connected `ip:port` (`CNetLayer::GetServerNetworkAddress`): a server
that changes address starts a fresh layout, and through the master-server relay every relayed
server shares the relay's address. The character half is the creature's first + last name off
its stats block, not the display name: a disguise (`SetName`) rewrites the override field and
leaves these alone, so it keeps the layout. A real rename starts a fresh one. The servervault
`.bic` resref would be stabler still, but the client keeps no copy of it after login: `CClientExoApp::SetLocalFileName` is called only by the local/DM login sends
(`SendPlayerToServerLogin_LoginLocalCharacter` / `_LoginDMCharacter`, and
`CChooseCharTypePanel::CheckForDefaultCharacter`), and `_LoginServerCharacter` writes its
by-value `CResRef` straight into the message from `CPlayModulePanel::HandlePlayButton` (Ghidra,
2026-09-21); reading it means hooking those three unexported sends. `ponytail:` swap the half
if renames turn out to matter. Each row `p<N>` is one of four things, told apart by `fn`,
`hide` and `folder`:

- a **hoist** (`fn` set): `root=<RootKind>` (`Creature`, `Placeable`, ...), `path=1/4/3/0`
  (the vanilla slot path from the root, the leaf last), `fn=<the leaf handler's Itanium
  name, e.g. _ZN16CClientSpellMenu14RadialMenuCastEl>` (`vt:<off>:<_ZTV>+<n>` for a virtual
  handler, `sub` for a hoisted submenu, `rva:<hex>` on Windows -- the handlers are not
  exported there, so the symbolic half is Linux-only by design), `param=0x<hex>` (the raw
  packed param, the engine's own quickbar identity), `at=<index among the slot rows of the top
  list>`, `label=<the breadcrumb at pin time, "Cast Spell > Wizard > 3 > Fireball">`;
- a **reorder** (`fn` absent): `root`, `path=<the row's own slot path>`, `at=<index within
  its own list>` -- a top-level row moved, or a row moved inside a submenu;
- a **hide** (CX-694, `hide=1`, `fn` absent): `root`, `path=<the row's own slot path>` -- the
  row is dropped from its list; it claims no index. A list's last slot row cannot be hidden, and
  hides that would empty a list are ignored (every row shows), so *Show hidden* stays reachable.
  *Show hidden (N)* in a row's popup drops the list's hides; *Reset layout* drops them too;
- a **folder** (CX-694, `folder=<name>`, no `path`, no `fn`): `root`, `at=<index in the top
  list>` -- a named submenu row of the top list. A hoist carries `in=<folder name>` to sit in
  it; the folder's members are a list of their own for the position model, so a reorder inside
  it never moves a top-level row. One level only (`ponytail:` a folder in a folder is the
  cascade depth the feature exists to remove). Names are unique per root: a rename onto an
  existing name merges the two. *Remove folder* returns the members to the top list. A member is
  a hoist or a **filed slot**: a top-level vanilla row (*Attack*, *Cast Spell*) has a one-step
  path no hoist can walk, so it files as its reorder row carrying `in=<folder name>` -- the slot
  leaves the top list and the folder shows the root's own row for it (a slot the root has no row
  for shows greyed under the label saved at file time). It is the same row kind as a reorder, so
  on the creature kinds (one vptr, self / other / party) it moves whatever sits in that slot,
  never greys. A hide of the slot drops its filing, as it drops a reorder. A slot that already
  carries a self pin at its path (*Everywhere (as self)*) is that pin's row: its popup edits the
  pin, so *Move to ▸* files the self pin, not the slot.

**Also show on** (CX-694): a hoist copied to another root kind is a row of that kind with the
same `path`, `fn` and `param` -- not a synthetic action: the other root must already build the
same subtree, and then the copy is that root's own deep leaf surfaced at its top. It resolves because every world root builds the same subtree
under the same slot with *its* target: slot 1 on the self, other-creature, placeable, door and
ground roots constructs the caster's own `CClientSpellMenu` (`CGuiCreatureMenu::CreateClientSpellMenu`
@0x73b360, `CGuiPlaceableMenu::CreateMenuByID` @0x7ecc30, `CGuiDoorMenu::CreateMenuByID`
@0x7569f0, `CNWCTile::CreateMenuByID` @0x80c160 -- the placeable's with its position and id,
the ground's with `CNWCTile::m_vSpawnPoint` and no object; Ghidra 2026-09-21), and
`CRadialMenu::CreateSubMenu` @0x584790 runs a slot's creator whether or not the slot is
disabled. So *Fireball* pinned from the self menu and shown on *Placeables* fires the
placeable root's own cast leaf at the placeable, through the engine's handler, with no new
native surface. The target rule is the engine's: the spell creators (`CreateSpellSubRadial`
@0x6f0590, `CreateSequentialSpellMenu` @0x6f1f80) call `CClientSpellMenu::TargetIsValid`
@0x6f0450 -- `spells.2da TargetType` & the clicked object's type (self / creature / ground /
item / door / placeable / trigger) -- and `DisableEntry` the leaf when it fails, so a spell that
cannot target what was clicked shows greyed on that root exactly as it would in the vanilla
cast menu there. Not built: casting at the object's *position* when only the ground bit fits
(vanilla has no such fallback either; the *Ground* root carries the same pin). The popup
offers Creatures, Placeables, Doors and Ground: the item root's slot 1 lists the item's own
spells, and the quickbar and chat roots have no target. A row whose subtree does not exist on
the other root (a special ability shown on Placeables) greys there like any stale hoist.
**Show everywhere (as self)** (CX-694): an action the self menu fires is a self action -- its
target is always the local creature -- so it may sit on every root. The popup offers it on a leaf
whose handler is one of a fixed table (`SelfActions`): `CGuiCreatureMenu::RadialMenuUseFeat` /
`Emote` / `ToggleMode` / `QuickChat` / `UseSkill` / `Rest` / `CharacterSheet` and
`CClientSpellMenu::RadialMenuCast` / `CastSpellLikeAbility` / `UseFeat`, each with its Windows
anchor. Picking it writes one row per world root (Creatures -- every other creature's menu too --,
Placeables, Doors, Items, Ground, Traps) with `fn=self:<key>`, `param`, `label`, `icon` (there
is no live leaf to read one from); a walked hoist already at that path turns into the self pin
where it sits. It is offered on a top-level self leaf too (*Character sheet*), whose one-step
path no walked copy could take. The row is fired on a **stand-in** of
the self menu: the engine's own `CGuiCreatureMenu(CNWCCreature* self, Vector)` /
`CClientSpellMenu(Vector, self id, null, build=0)` ctor on `operator new` memory, ring-less,
`m_bAutoDelete` set, torn down with the held root -- so the handler behaves exactly as on the
self menu (a feat that needs a target opens the targeting cursor there too). A spell-class row is
greyed when `TargetIsValid` refuses the spell at self, which is the self menu's own greying of a
hostile-only spell. No count column (uses left are not read). `ponytail:` the table is the
clonability rule; a self-menu leaf outside it (associate commands, party actions) is not offered.
Validation masks bit 37 of the param on both sides: `CreateSpellSubRadial` sets it only while a
spontaneous caster has no uses of the spell left and `CGuiQuickButton::SetButtonSpellMenuID`
@0x6aac50 clears it as transient.

Editing (CX-694): left-drag a row to a gap of its own list to reorder it; drag a deeper row to
a gap of the top list to hoist it there (a Wizard drops *Fireball* onto the top list instead of
walking *Cast Spell > Wizard > 3* each time). A leaf activates on the release of an undragged
press. The right-click popup keeps the same edits as rows (Move to top / Pin to top, Unpin,
Move up, Move down, Hide, Show hidden, Reset layout) for keyboard-free precision, and adds
*Move to ▸* (the root's folders, *Top level* from inside one, *New folder…*) on every row and
*Also show on ▸* on any hoist or deeper row (a top-level slot only as self); a folder row offers
*Rename…*, Move up / down, *Remove folder*. A folder's open list takes drops of any row -- a hoist,
a top-level slot, a deeper vanilla row -- and gives them back to the top list. Naming is typed into the
popup row itself (`ponytail:` ASCII off the SDL keycodes the cascade already swallows; Enter
commits, Esc cancels -- `SDL_TEXTINPUT` is the upgrade when a non-ASCII name matters).

The packed spell param carries the class *slot*, so on a character where the path no longer
yields a leaf with the same `(fn, param)` (or a step's creator declines) the row shows
greyed -- its leaf label, the parents' breadcrumb in the count column -- and is never invoked.
Positions: a row claims `at` (first free index at or after it), the unclaimed vanilla rows
flow in slot order; no rows is vanilla order, *Reset layout* drops the root kind's rows.

**Game windows** — groups `dialog` (240, *Dialog*), `inventory` (242, *Inventory*), `store` (244, *Fast buying & selling*).

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|
| dialog.enabled | Enable the CX dialog window | T | on | U | L | — | Conversations in CX's own window: resizable, scrollable, portrait, animated. Off -- or while the HUD is hidden, as in a cutscene -- the stock dialog panel runs. |
| dialog.lock | Lock position and size | T | off | U | L | — | The window can't be dragged or resized. |
| dialog.maxheight | Height before scrolling | S | 120–800 px step 10 · 320 | U | L | — | The window grows with the text up to this height, then scrolls. The resize grip sets it too. |
| dialog.size | Window scale | S | 0.75–2 × step 0.05 · 1 | U | L | — | Scales the dialog window chrome and spacing relative to the game's UI scale. |
| dialog.opacity | Background opacity | S | 0.25–1 step 0.05 · 0.94 | U | L | — | Background opacity of the dialog window. |
| dialog.justify | Justify text | T | off | U | L | — | Stretch lines to the window width. Off is ragged right. |
| dialog.abovenui | Draw above NUI | T | off | U | L | — | Draws over the server's NUI windows and takes the clicks where they overlap. Off, a NUI window covers it. |
| dialog.anim | Animations | T | on | U | L | — | Text fades in and out between nodes. Off, it snaps. |
| dialog.fadein / fadeout | Fade in / Fade out | S | 0–500 ms step 10 · 180 / 140 | A | L | — | |
| dialog.font / typeface / outline | Text size / Typeface / Text outline | D | as UI · default · off | A | L | Text | the dialog window's element text rows |
| dialog.x / y / w / placed | — | S, T | window state | H | | — | |
| inventory.enabled | Enable the CX inventory window | T | **off** | U | L | — | The inventory in CX's own window: the vanilla layout, sharp at any resolution, tabs or one view scrolling through every page, search. Off, the stock panel runs. |
| inventory.size | Size | S | 0.75–3 × step 0.05 · 1 | U | L | — | Scale over the UI font scale. The window shrinks itself to fit the screen. |
| inventory.opacity | Background opacity | S | 0.25–1 step 0.05 · 0.97 | U | L | — | Background opacity of the inventory and container windows. |
| inventory.mode | Pages | D | Tabs / Scroll · Scroll | U | L | — | Tabs is the vanilla layout (a tab per page); Scroll replaces the tabs with a scrollbar that glides through every page, dividers marking where each begins. |
| inventory.search | Search box | T | on | U | L | — | A box in the title bar that dims every item whose name doesn't match. |
| inventory.dragscroll | Scroll while dragging | T | off | U | L | — | In Scroll mode, holding a dragged item at the top or bottom edge of the backpack or a container scrolls it. Off, the view stays put while you drag; the mouse wheel still scrolls it. |
| inventory.takeall | Take all button | T | on | U | L | — | A Take all button in an open container's title bar: it takes every item into the backpack one at a time, each after the server confirms the last, no faster than a player clicking. |
| inventory.kilograms | Kilograms tooltip | T | off | U | L | — | Hovering the weight shows it in kilograms (1 lb = 0.4536 kg). The window itself keeps the game's pounds. |
| inventory.esccontainerfirst | Esc closes container first | T | on | U | L | — | Pressing Escape while a container is open closes the container first and keeps your inventory open; a second press closes the inventory. Off closes both at once. |
| inventory.dropground | Drag out to drop | T | on | U | L | — | Releasing a dragged item over the world acts as the stock panel does: on the ground it drops there, on another creature it offers a trade, on you or your associate a potion is drunk. Off: only quickbar drops leave the window. |
| inventory.clickgrab | One-click to grab items | T | on | U | L | — | Clicking an item once picks it up onto the cursor so you can move it and click again to place or drop it, matching vanilla inventory behaviour. Holding and dragging still works. |
| inventory.abovenui | Draw above NUI | T | off | U | L | — | Draws over the server's NUI windows and takes the clicks where they overlap. Off, a NUI window covers it. |
| inventory.typeface / outline | — | D | default · off | C | L | Text | the inventory's element text rows; its text size follows its own *Size* row |
| inventory.x / y / placed | — | S, T | window state | H | | — | |
| store.enabled | Enable fast buying & selling | T | on | U | L | — | Adds quick-sell shortcuts for both stock and CX inventory, live sell-price tooltips, bulk stack selling, and optional fast-buy / Shift+Click multi-buy in merchant stores. |
| store.fastbuy | Store click to buy | D | Stock confirm / Shift + Right-click / Single click · **off** | U | L | Buying | Stock confirm keeps vanilla click behaviour. Shift + Right-click buys immediately on Shift+Right-click while keeping the confirm dialog on plain clicks. Single click buys immediately on left-click (dragging still places in a specific slot). |
| store.multibuy | Shift+Left-click to buy multiple | T | **off** | U | L | Buying | Hold Shift and left-click a stackable store item to open a quantity picker and buy multiple copies in a row. |
| store.quicksell | Inventory quick-sell | D | Shift + Right-click / Shift + Left-click / Ctrl + Left-click / Single Left-click / Off · shiftright | U | L | Selling | Shortcut to sell an item straight to an open merchant without dragging or using the radial menu. Works in both the stock inventory and CX inventory, including open bags. |
| store.multisell | Shift+Left-click to sell multiple | T | on | U | L | Selling | Hold Shift and left-click a stacked item while a merchant store is open (or Shift+Right-click if quick-sell uses Shift+Left-click) to open a quantity picker and sell part or all of the stack. |
| store.guardequipped | Protect equipped items from quick-sell | T | on | U | L | Selling | Prevents quick-sell and bulk-sell shortcuts from selling worn equipment so you never accidentally sell your gear. |
| store.tooltips | Show sell prices in inventory tooltips | T | on | U | L | Selling | While a merchant store is open, appends the merchant's offer price (or refusal reason) and your selling shortcuts to CX inventory tooltips. |

#### Spellbook (`spellbook`)

| Key | Label | Kind | Values / default | Tier | Live | Section | Help |
| --- | --- | --- | --- | --- | --- | --- | --- |
| spellbook.enabled | Enable the Spellbook & casting tools | T | **off** | U | L | — | Replaces the stock spellbook with a sharp, globally searchable spellbook with memorization loadouts, plus optional NWN2-style Quickcast widget and configurable multi-page Spell Radial. |
| spellbook.size | Size | S | 0.75–3 × step 0.05 · 1 | U | L | — | Scale over the UI font scale for the spellbook, quickcast, and spell radial. |
| spellbook.opacity | Background opacity | S | 0.25–1 step 0.05 · 0.97 | A | L | — | Background opacity of the spellbook and spell radial windows. |
| spellbook.abovenui | Draw above NUI | T | off | U | L | — | Draws over the server's NUI windows and takes the clicks where they overlap. Off, a NUI window covers it. |
| spellbook.sounds | UI sound effects | T | on | U | L | — | Play crisp GUI audio cues on hover sweep, page switch, assignment, and cast. |
| spellbook.anim | Smooth animations | T | on | A | L | — | Fast tactile command-center animations for radial bloom, hover spring, and cast pulse. |
| spellbook.quickcast | Enable Quickcast widget | T | on | U | L | Quickcast widget | Floating NWN2-style quickcast widget showing currently castable spells grouped by level with remaining uses, search, exclusions, and contextual target filtering. |
| spellbook.qckey | Toggle Quickcast | K | unbound | U | L | Quickcast widget | Hotkey to show or hide the Quickcast widget. |
| spellbook.qccontext | Contextual target filter | D | Off / Dim incompatible / Hide incompatible · Dim incompatible | U | L | Quickcast widget | Highlight spells suited to your current hovered or locked target and dim or hide incompatible ones. |
| spellbook.qcreadyonly | Ready spells only | T | on | U | L | Quickcast widget | Hide spells with 0 casts remaining in the Quickcast widget. |
| spellbook.qccompact | Compact icon grid | T | on | U | L | Quickcast widget | Show spells as a dense icon grid instead of labelled rows. |
| spellbook.qcgrowbottom | Grow spells from bottom | T | off | U | L | Quickcast widget | Anchor spells to the bottom of the Quickcast widget so they grow upward without changing spell level order. |
| spellbook.qcclickthrough | Click-through non-spells | T | off | U | L | Quickcast widget | Pass clicks, hover, and scroll through empty Quickcast space and headers so only spells (and active controls) capture the pointer. |
| spellbook.qcrightself | Right-click casts on self | T | off | U | L | Quickcast widget | Right-clicking a Quickcast spell casts it on yourself at once. Hold Shift while right-clicking to open the spell's menu instead. |
| spellbook.qclock | Lock Quickcast window | T | off | U | L | Quickcast widget | Prevents accidentally dragging or closing the Quickcast widget. |
| spellbook.qcopacity | Background opacity | S | 0–1 step 0.05 · 0.9 | U | L | Quickcast widget | Background opacity of the Quickcast widget (0 = transparent background, 1 = opaque). |
| spellbook.radial | Enable Spell Radial | T | on | U | L | Spell radial | Dedicated pie-ring spellcasting radial with custom pages, infinite-sector mouse flick casting, and 1-8 keybind casting. |
| spellbook.radkey | Open Spell Radial | K | unbound | U | L | Spell radial | Key or modifier+mouse chord to open the Spell Radial at the cursor (e.g. Shift+Mouse3, Mouse4, R). |
| spellbook.buffkey | Run buff sequence key | K | unbound | U | L | Auto-buff | Key or modifier+mouse chord that runs the buff sequence selected on the spellbook's Buffs tab, or stops it while it runs. Each sequence can also have a hotkey of its own, set on the tab. |
| spellbook.radcontext | Radial target awareness | D | Off / Dim incompatible / Highlight recommended · Dim incompatible | U | L | Spell radial | Dim incompatible wedges or highlight recommended ones based on your hovered/locked target. |
| spellbook.radradius | Radial radius | S | 90–220 px step 5 · 135 | U | L | Spell radial | Outer radius of the Spell Radial ring in design pixels. |
| spellbook.typeface / outline | — | D | default · off | C | L | Text | the spellbook's element text rows; its text size follows its own *Size* row |
| spellbook.x / y / placed / qcx / qcy / qcw / qch / qcplaced / qcopen | — | S, T | window state | H | | — | |
| `spellbook.ml<key>.*` | — | memorization loadouts (`KnobBag "ml"`) | | H | | — | per-(server host, character) saved spellbook spreads |
| `spellbook.rp<key>.*` | — | radial profiles (`KnobBag "rp"`) | | H | | — | per-(server host, character) configured multi-page spell radial wedges |
| `spellbook.rn<key>.*` | — | radial page names (`KnobBag "rn"`) | | H | | — | per-(server host, character) custom page names for each radial profile |
| `spellbook.ex<key>.*` | — | quickcast exclusions (`KnobBag "ex"`) | | H | | — | per-(server host, character) excluded spell IDs for Quickcast |
| `spellbook.bs<key>.*` | — | buff sequences (`KnobBag "bs"`) | | H | | — | per-character auto-buff sequences: steps separated by `;`, a spell as `spell,class,domain,meta,flags`, a feat as `f<feat>` or `f<feat>,<sub-feat>`, a spell-like ability as `a<spell>,<caster level>` |
| `spellbook.ba<key>` | — | selected buff sequence (`KnobBag "ba"`) | | H | | — | per-character name of the sequence the Buffs tab has selected |
| `spellbook.bk<key>.*` | — | buff sequence hotkeys (`KnobBag "bk"`) | | H | | — | per-(server host, character) key or chord that runs each sequence, set from the Buffs tab |
| `spellbook.mg<key>` | — | storage migration marks (`KnobBag "mg"`) | | H | | — | per-(server host, character) mark that older per-port entries were copied to the port-less key, so a later delete is not undone |

#### Map (`map`)

| Key | Label | Kind | Values / default | Tier | Live | Section | Help |
| --- | --- | --- | --- | --- | --- | --- | --- |
| map.enabled | Custom area map & minimap | T | **off** | U | L | — | Replaces the stock area map with a resizable, smooth-zooming map, a persistent MMO-style circular or square minimap, tile discovery animations, and a full multiline map-pin editor. |
| map.minimap | Show persistent minimap | T | on | U | L | Minimap | Keeps a compact MMO-style minimap open on your HUD while in-game. |
| map.shape | Minimap shape | D | Circle / Square · Circle | U | L | Minimap | Draws the persistent minimap as a circular compass bezel or a clean square frame. |
| map.label | Minimap label position | D | Below / Above · Below | U | L | Minimap | Places the area name, coordinates, and clock bar below or above the persistent minimap. |
| map.rotate | Rotate minimap with camera | T | off | U | L | Minimap | Rotates the minimap so the direction your camera faces is always up, with orbiting N/E/S/W compass markers. |
| map.minimapsize | Minimap size | S | 140–360 px step 10 · 210 | U | L | Minimap | Diameter (circle) or width (square) of the persistent minimap, in design pixels. |
| map.minimapzoom | Minimap zoom | S | 1–8 × step 0.25 · 3 | U | L | Minimap | Scale of the persistent minimap in pixels per metre. |
| map.scale | Full map scale | S | 0.75–2 × step 0.05 · 1 | U | L | Display & animations | Scales the full area map window chrome and controls relative to the game's UI scale. |
| map.fullopacity | Full map opacity | S | 0.25–1 step 0.05 · 0.97 | A | L | Display & animations | Background opacity of the full area map and pin editor windows. |
| map.opacity | Minimap opacity | S | 0.25–1 step 0.05 · 0.92 | A | L | Minimap | Overall opacity of the persistent minimap when idle. |
| map.movefade | Opacity while moving | S | 0.25–1 step 0.05 · 0.85 | A | L | Minimap | Multiplier applied to minimap opacity while your character is moving. |
| map.lock | Lock minimap position | T | off | U | L | Minimap | Prevents accidentally dragging or resizing the persistent minimap. |
| map.clickthrough | Click-through minimap | T | off | A | L | Minimap | Lets mouse clicks pass through the minimap to the 3D world (hold Alt to interact). |
| map.minimapkey | Toggle minimap key | K | unbound | U | L | Minimap | Optional key or modifier+mouse chord to show or hide the persistent minimap. |
| map.anim | Tile discovery animation | D | Wavefront / Soft fade / Off · Wavefront | U | L | Display & animations | Animates newly discovered tiles with an organic radial wavefront and golden shimmer, a gentle fade, or instant reveal. |
| map.coords | Show coordinates | T | on | U | L | Display & animations | Displays player and cursor world coordinates and tile indices on the map and minimap. |
| map.clock | Minimap clock | D | Local time / Server time / Module time / Off · Local time | U | L | Display & animations | Clock shown on the minimap: your local system time (default), server-pushed time with automatic timescale progression (falls back to module time), NWN module time, or off. |
| map.trail | Show breadcrumb trail | T | off | U | L | Display & animations | Draws a fading trail of your recent footsteps within the current area. |
| map.cameracone | Show camera view cone | T | on | U | L | Display & animations | Draws the camera's field-of-view cone on the full area map. |
| map.grid | Show tile grid | T | off | A | L | Display & animations | Draws subtle 10-metre tile boundaries over explored tiles on the full map. |
| map.edgeindicators | Off-screen rim indicators | T | on | A | L | Display & animations | Shows directional pips along the minimap border pointing toward off-screen party members and server markers. |
| map.clickwalk | Ctrl+Click to walk on map | T | on | A | L | Display & animations | Allows Ctrl+Clicking (or right-click Walk Here) on the map to walk toward that point. |
| map.abovenui | Draw above NUI | T | off | U | L | Display & animations | Draws over the server's NUI windows and takes clicks where they overlap. |
| map.typeface / outline | — | D | default · off | C | L | Text | the area map's element text rows |
| map.x / y / w / h / placed / mm_x / mm_y / mm_placed / sidebar / zoom | — | S, T | window state | H | | — | |

**Units:** "pt" = 1 design px before GUI scale, no DPI maths; the ladder is 6–32 pt everywhere
(`TextRig.MinFontPx` 6 … `MaxFontPx` 32; the atlas ceiling is 96 px effective). Box sizes and
distances stay design px.

**Element text rows** (`TextStyle`): every CX element that draws text declares the same three
rows in its own group, under a section the group names: `<prefix>font` (*Text size*, as UI /
6..32), `<prefix>typeface` (*Typeface*, the `ui.typeface` choices; `default` follows the UI),
`<prefix>weight` (*Default weight*, as UI or 100 to 900; as UI follows `ui.weight`), `<prefix>style` (*Default style*,
as UI, Normal or Italic; as UI follows `ui.style`) and
`<prefix>outline` (*Text outline*, off / thin / thick). Overriding the UI-wide rows for one
element is an enthusiast's dial (ADR 0030), so the tier is **Advanced** for an element drawn
over the world (`nameplate` names and `bubble*`, `combattext`, `dialog`, `fps`) and
**ChatOnly** for a CX window content with the UI rows (`radial`, `inventory` -- typeface and
outline only, its text follows its own *Size* row). As UI + default draws with the UI face;
anything else is a face of its own on the shared sheet: a draw-path miss queues its bake on the
thread pool and the UI face stands in until it lands (a cold caller -- the radial menu opening, a
row set -- bakes in place); a refused bake logs once; every re-bake raises `TextRig.Rebaked`, which
the dialog rebuilds on. The outline is a black halo of one px per level per 18 px of
face, never under a px per level, laid under all of a run's glyphs before their bodies. Each
chat window keeps its own (`w<N>.font` / `typeface` / `outline` on its gear; the outline reaches
the messages, not the tab bar or the input line). A toggle's stored `1`/`0` reads as thin/off, so
the old `nameplate.outline`, `combattext.outline` and `w<N>.outline` keep their meaning. The
settings panel (and the chat gear, which is it), its tooltips and dropdowns, and the Alloy notice
lines draw with the UI face itself: `ui.font` / `ui.typeface` are their rows. The quickbar and the
NUI windows draw no CX text.

### 4.3 Graphics (Alloy Only)

Every group under **Graphics** is declared with `alloyOnly: true` (and `anim` moved to
`General » General` because procedural character animations work on Stock OpenGL too). `alloy.enabled`
is promoted to a **User** restart toggle in **Graphics » Renderer & Quality** and mirrored on the
always-visible sidebar **Alloy** dock card; when disabled or unavailable, Alloy-required rows dim
with an explanatory banner while all stock-compatible categories stay live.

**Renderer & Quality** — groups `alloy` (600, *Alloy renderer*), `ui` console/streaming slice (601,
*Game UI & console*), `quality` (602, *Quality presets*), `lod` (604, *Model detail*). `quality`'s
`PanelStatus` is "High, as set." / "High, 3 settings changed from it." (the ladder members,
recursively, that left their rung). `alloy`'s `PanelStatus` reports why Alloy is inactive when it
is not drawing the world; bare `/alloy` prints the diagnostic `Status`.

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|
| quality.preset | Graphics quality | D | Low / Medium / High / Ultra · High | U | L | — | Sets every area below at once. Low is for integrated graphics; Ultra raises shadow and reflection detail past the defaults. Some changes take effect at the next launch. |
| quality.shadows | Shadows | D | Low / Medium / High / Ultra · High (ladders on `quality.preset`) | U | L | Areas | Shadow resolution, distance, softness and how many lights cast them. |
| quality.lighting | Lighting | D | (the preset ladder) | U | L | Areas | How many lights reach each pixel and how far their light carries. |
| quality.reflections | Reflections | D | (the preset ladder) | U | L | Areas | Reflections of the scene on glossy and wet surfaces. |
| quality.ao | Ambient occlusion | D | (the preset ladder) | U | L | Areas | Contact darkening in corners and under objects (the game's own Ambient Occlusion option still turns it on or off). |
| quality.detail | Model detail | D | (the preset ladder) | U | L | Areas | How far models keep full detail, and how small a model may get before it is skipped. |
| quality.grass | Grass | D | (the preset ladder) | U | L | Areas | How dense grass is and how far it draws. |
| quality.weather | Weather | D | (the preset ladder) | U | L | Areas | Rain and snow density, splashes, and the wet and snowed ground. |
| quality.effects | Effects | D | (the preset ladder) | U | L | Areas | Particles, light halos and other glows. |
| alloy.enabled | Enable Alloy renderer | T | on | **U** | R | — | Use CX's Vulkan renderer for modern lighting, shadows, grass, weather, and post-processing. Turn off to use the game's original OpenGL renderer instead. Requires a restart. Also mirrored in the always-visible sidebar Alloy card. |
| alloy.lowlatency | Low-latency pacing | T | on | U | L | — | Keeps the CPU from queueing frames ahead of the GPU to lower input lag (uses NVIDIA low-latency or AMD Anti-Lag when supported; has no effect on other GPUs). |
| alloy.highlight | Selection highlight | D | glow / outline / mixed · **outline** | U | L | — | How a selected or hovered object is marked: an outline with a light fill, a soft glow around the object, or mixed (outline on placeables, classic glow on creatures and all other objects). |
| alloy.borderfade | Smooth area border recession | T | on | U | L | — | Blend tiles outside the playable area smoothly into darkness indoors or horizon haze outdoors. Off uses the stock game's flat border darkening. |
| alloy.lod | Skip models smaller than | S | 0–8 px step 0.5 · 1.0 | A | L | — | Distant models whose projected size is under this many pixels are not drawn at all. Ladders on `quality.detail`. |
| alloy.ghost | See-through creature thickness | S | 1–3 × step 0.1 · 1.2 | A | L | — | A creature an effect such as Invisibility makes see-through draws as this many layers of itself, so its shape still shows. 1 is the effect's own transparency. A fully invisible creature stays invisible. |
| alloy.texpreview | Low-resolution texture previews | T | on | A | L | — | While an area streams in, every texture first shows a small blurred version of itself, then sharpens when the full one lands. Off: a texture shows white until it has fully loaded. |
| alloy.a2c | Alpha-to-coverage samples | D | off / 2x / 4x / 8x · 4x | A | L | — | Materials that ask for alpha-to-coverage (`NWN_ALPHA_MODE 2`, often hair) get soft, layered edges from this many samples per pixel. Off draws them with the hard cutout edge every other leaf has. |
| alloy.modeltrace | — | T | false | C | live | — | Log preview material routes and failed texture units to cx.log once per distinct result. |
| alloy.gui / border / oit / texcache / bcn / hdr / drawhooks / ownedtex / modelmaterials / pltverify / bcndrip / texsingle / ddsread / rasterread / texdelete / handledrop / maxelements / onequeue / dynblend / gpl / vramcap / spirv / vanillabridge / hostfs / ownskin / clustercap / dumptex / dumpshaders / gpudebug / framediff / paritydump / staleaudit / skipbuckets / enginezones | — | T, S, D, X | as declared | C | mostly R | — | capability gates, budgets and bisects |
| alloy.movie / a2cmask / light / prepass / viz / threads / cull / retest / hldiag / hlchan / poll / prepasskey / prepassfeat / depthequal / idtarget / blenddepth / vislist / washtest / oitviz / cullwatch / lodhyst / hitcheck / animdist / native | — | T, S | as declared | C | L, `hitcheck` **R** | — | live path switches and visualisers, the distance past which a character's limbs animate every second frame, and the native version of a content shader stage |
| alloy.authoredlod | authoredlod | T | on | H | L | — | cfg-only: authored `.lod` alternates are loaded and switched for every object, non-static placeables included, whatever the game's own LOD option says. Off is for debugging; the switch distances still follow the game's LOD scale setting. |
| alloy.consts / framedump / bench / shaderdump / snap / hitbench / water | — | B | — | C | — | — | dumps and measurements (`bench` steps the GPU-cost settings and logs a `[bench]` table; `water` logs connected water bodies and `cx_water.2da` claims for the current area) |
| lod.enabled | Automatic mesh detail | T | on | **C** | L | — | cfg-only: distant walls and floors are drawn from a simplified copy of their own mesh. Off draws every model at full detail at every distance, which is what the game does. |
| lod.px1 | Full detail above | S | 50–2000 px step 10 · 550 | A | L | — | Models wider than this on screen stay at full geometric detail. Higher values simplify models sooner for better performance. Ladders on `quality.detail`. |
| lod.px2 | Lowest detail below | S | 10–1000 px step 10 · 240 | A | L | — | Models smaller than this on screen use the simplest version. Sizes in between use medium detail. Ladders on `quality.detail`. |
| lod.bias | — | S | 0.25–4 · 1 | C | L | — | scales both thresholds |
| lod.leaves | — | T | on | C | L | — | a blended crown built of separate leaf cards draws half, then three tenths, of its cards from far off, each kept card more opaque by the share left out (1 − (1 − a)^gain). Picked by distance alone, as a 12.5 m sphere against `lod.px1` / `lod.px2`; off draws every card at every distance, as the game does. Stock-shader blended foliage only: a custom-shader material, a cutout and a shadow keep every card. |
| lod.smallpx | Small prop cull size | S | 0–16 px step 0.5 · 3.5 | A | L | — | Small props and clutter whose screen radius falls below this size are culled in the distance. 0 disables small-prop culling. Ladders on `quality.detail`. |
| lod.hlod | Distant tile chunk merging | T | on | A | L | — | Merges and simplifies distant 4x4 static tile chunks into coarse proxies to cut draw calls and shading cost on long horizon views. |
| lod.hloddist | Tile chunk merge distance | S | 40–300 m step 10 · 90 | A | L | — | Distance from the camera past which static 4x4 tile chunks switch to simplified merged proxies. Ladders on `quality.detail`. |

**Lighting** — groups `light` (310, *Lights*), `shadow` (312, *Shadows*), `ao` (314, *Ambient
occlusion*), `lightmap` (316, *Baked lighting*), `effects` (318, *Effects*). `light`,
`ao` and `effects` have no master; `ao`'s header: "The game's own Ambient Occlusion video
option turns this on and off." `lighttrace` (320, *Lighting trace*) is a ChatOnly master alone,
so it adds no submenu content.

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|
| light.gain | Point-light brightness | S | 0–4 step 0.05 · 1.00 | U | L | Lights | Scales every placed and carried light. 1 is the stock brightness. |
| light.flicker | Fire flicker | S | 0–2 step 0.05 · 1.00 | U | L | Lights | Animated lights (torches, braziers) keep a steady reach and flicker in brightness instead of pulsing in size. 1 flickers as deep as the pulse was made; 0 is the stock pulse. A light flickers when its model's animation keys its radius or multiplier as a pulse (3+ keys, rising and falling, never 0); day/night ramps and blinks are left alone. |
| light.flickerspeed | Flicker speed | S | 0.1–4 step 0.05 · 1.00 | A | L | Lights | Rate of the flicker; 1 is a fireplace. |
| light.ambient | Ambient light | S | 0–4 step 0.05 · 1.00 | U | L | Lights | Scales the area's ambient fill. 1 is the area author's value. |
| light.sun | Sun and moon | S | 0–4 step 0.05 · 1.00 | U | L | Lights | Scales the area's directional light. 1 is the area author's value. |
| light.sky | Shade under cover | S | 0–1 step 0.05 · 0.25 | U | L | Lights | Outdoors, how much the ambient fill drops where little open sky reaches -- an alley, an arcade, the space under a roof. A vanilla area has one ambient for the whole of it, so 0 is that flat fill back and needs no content change either way. Interiors are unaffected, and this needs Shadows switched on: it reads the same view of the area the shadows are cast from. Water and effects keep the flat fill. |
| light.probe | Reflections from the scene | T | on | U | L | Reflections | Materials with an environment map reflect a capture of the surroundings instead of the stock sphere map. Ladders on `quality.reflections`. |
| light.ssr | Screen-space reflections | T | on | U | L | Reflections | Glossy and rain-wet surfaces also reflect what is on screen -- grass, creatures, anything drawn -- and keep the capture where a reflection leaves the screen. Ladders on `quality.reflections`. |
| light.ssrplanar | Mirror reflections on flat ground | T | off | U | L | Reflections | Wet ground at the player's height reflects a second, mirrored draw of the scene: no holes behind figures, and undersides the camera never sees. Costs a low-resolution redraw of the opaque set, drawn without moving lights, so a street lit by them mirrors darker than it is. |
| light.overbright | Carried-light boost | S | 0–1 step 0.05 · 0 | A | L | Lights | How much of a torch's extra intensity shows at its centre instead of only as reach. 0 is the stock game; 0.5 makes carried lights stand out. |
| light.daylight | Daylight outshines lamps | S | 1–10 step 0.25 · 3 | A | L | Lights | How much brighter full daylight is than a lamp. Lamps and their glow fade as the day brightens and come back at dusk. 1 is the stock game. |
| light.sss | Soft skin lighting | S | 0–1 step 0.05 · 0.25 | A | L | Lights | Light wrapping past the shadow line on characters. 0 is flat; the stock game uses 0.38 at shader quality above medium. |
| light.probesize | Reflection capture size | D | 64 / 128 / 256 / 512 px · 64 | A | R | Reflections | Resolution the surroundings are captured at. Ladders on `quality.reflections`. |
| light.ssrdetail | Screen-space reflection detail | D | full / half / quarter · half | A | L | Reflections | How many reflection rays are traced: one per pixel, per 2x2 or per 4x4 block. Lower is cheaper and noisier. Ladders on `quality.reflections`. |
| light.ambientdir | Directional ambient | S | 0–1 step 0.05 · 0.5 | A | L | Materials | Ambient light takes its direction from the surroundings (sky above, ground below) at the area's own brightness. 0 is the stock sun-facing shading. |
| light.fardist | Point-light distance | S | 0–400 m step 10 · 120 | A | L | Lights | Distance from the camera past which distant point lights smoothly fade out and stop costing GPU time. Wide area fill lights whose radius reaches closer stay lit. 0 disables distance fading. Ladders on `quality.lighting`. |
| light.daylow / dayhigh / wrap / wrapndl / grazing / hot / hotsize / radius / falloff / fadeout / deferred / deferredtiles / deferredwave / tilevolume / blendvolume / oitfoliage / lightrec / probegain / ssrrough / ssrplanarres / hidden / brdf / specaa / binreach / bincap / relevance / floor / fullmodel / reachfade | — | T, S, D | as declared | C | L | — | the lit stage's tuning: the day curve, the sphere-light shape, the deferred path, reflection cost, the modern BRDF (ADR 0026) and the cluster/relevance budgets |
| shadow.enabled | Enable Alloy shadows | T | on | **C** | R | — | cfg-only: real-time sun cascades and point-light shadow cubes. Off, no surface takes a shadow from CX at all. |
| shadow.dist | Sun shadow distance | S | 20–400 m step 10 · 120 | A | L | Sun | How far from you the sun casts shadows. Cost does not depend on area size. Ladders on `quality.shadows`. |
| shadow.size | Sun shadow resolution | D | 512 / 1024 / 2048 / 4096 · 2048 | A | R | Sun | Per-cascade map size. Larger is sharper and slower. Ladders on `quality.shadows`. |
| shadow.sunangle | Sun angular size | S | 0–5 deg step 0.05 · 0.53 | A | L | Sun | How wide the sun looks in the sky, which is what sets how fast its shadows soften away from whatever casts them: 0.53 is the real sun, larger is softer everywhere. 0 turns the blocker search off and every sun shadow takes the fixed, cheapest edge. Ladders on `quality.shadows`. |
| shadow.cubes | Shadow-casting lights | S | 0–64 step 4 · 32 | A | R | Point lights | How many nearby lights cast shadows at once. Lower on a small card. Ladders on `quality.shadows`. |
| shadow.cubesize | Point-light shadow resolution | D | 128 / 256 / 512 / 1024 / 2048 · 512 | A | R | Point lights | Per-face size of each light's shadow cube. Ladders on `quality.shadows`. |
| shadow.cubedist | Point-light shadow distance | S | 0–200 m step 5 · 30 | A | L | Point lights | A light farther than this casts no shadow, and no fragment farther than this reads one; shadows fade over the last quarter. 0 = every light in the budget. Ladders on `quality.shadows`. |
| shadow.soft | Shadow softness | S | 0–16 step 0.25 · 4 | A | L | Point lights | Widest blur of point-light and sun shadows, in shadow-map texels; the blur narrows toward the caster's contact. 0 is hard-edged and cheapest. Ladders on `quality.shadows`. |
| shadow.search | Blocker search taps | S | 1–16 step 1 · 8 | C | L | Point lights | How many taps look for what is casting the shadow, which is what lets the blur narrow toward the caster. Fewer is cheaper and guesses the width off less of the map. Ladders on `quality.shadows`. |
| shadow.cascades / floor / dynsize / dyncount / dynmin / sundyn / discpx / taps / cap / perpixel / deferredres / near / csmbias / fade / fadeslots / mask / maskholes / maskgraded / maskdither / focusdist / staticcap / dynhold / dynfull / sunfull / sunlatch / dynranks / casters / stage / gather / receiver / rebake / split / refreshall / dynsrc / dynevents / flipcollect / trace / detail | — | T, S, D | as declared | C | casters / stage / dynsize / dyncount / sundyn R, rest L | — | cascade count, the per-pixel and mover budgets, the cut-out masks, the bake cadence, the bisects |
| shadow.movers | — | B | — | C | — | — | dump the mover list next frame |
| ao.radius | Radius | S | 0.1–2 m step 0.05 · 0.6 | U | L | — | How far occlusion reaches: 0.6 darkens corners and feet; larger is a room-wide gloom. Ladders on `quality.ao`. |
| ao.strength | Strength | S | 0.5–4 step 0.1 · 2.2 | U | L | — | Multiplied by the game's AO intensity slider. |
| ao.dirs | Slices | S | 1–8 · 1 | A | L | — | Directions each pixel searches for nearby surfaces. More is smoother and slower. Ladders on `quality.ao`. |
| ao.steps | Steps | S | 1–8 · 3 | A | L | — | Samples along each direction. More reaches further out accurately, and costs that much more. Ladders on `quality.ao`. |
| ao.direct / cutout / maxpx / blur / on / map | — | T, S | as declared | C | L | — | the direct term, cutout coverage, the screen-radius cap (ladders on `quality.ao`), the blur, the bypass and the material AO map switch |
| lightmap.enabled | Baked static lighting | T | on | **C** | L | — | cfg-only: static geometry gets its lights baked into a lightmap as the area loads, and the frame stops re-shading it. Off is the live light loop. |
| lightmap.density | Lightmap density | S | 2–32 px/m · 8 | A | L | — | Lightmap texels per metre of world. Each instance's rectangle is capped at a quarter page; a change re-bakes the area. |
| lightmap.gi | Baked indirect bounce | S | 0–1 step 0.05 · 0.35 | A | L | — | Strength of baked 1-bounce indirect fill and static crevice occlusion in shadowed areas. 0 is direct static lighting only; a change re-bakes the area. |
| lightmap.movers | Creature shadows from baked lights | T | on | A | L | — | A creature standing under a baked light casts its shadow on the baked surface. Off is cheaper. |
| lightmap.vram / window / near / tiers / hold / movertaps / disk | — | T, S | as declared | C | L | — | the page pool's memory budget, the baked radius round the player, the density tiers, the loading hold, the creature-shadow diagnostic, the chart cache size |
| effects.halos | Light halo brightness | S | 0–4 step 0.1 · 1 | U | L | — | Brightness of the glow around the lights that flare in Alloy. 1 is vanilla's; 0 draws no halos. Parents on `halos.enabled` and ladders on `quality.effects`. |
| effects.sky / beams / halosize / haloviz | — | T, S | as declared | C | L | — | the sky dome, the light shafts, the halo's size as a multiple of vanilla's flare, the halo visualiser |
| lighttrace.enabled | Trace every area-light change to cx.log | T | off | **C** | L | — | cfg-only diagnostic for area builders: every light, direction and fog packet the server sends, every day/night state change and transition, the lightning flash, and once a second the colours the engine applied to the area's sun next to the ones Alloy rendered -- all under the `[lighttrace]` prefix. Off costs nothing per frame. |

**Image** — group `post` (330), no master (the resolve is the frame). Its `PanelStatus` is empty unless the device refused FSR,
then "FSR 3.1 is off for this session: <why>." Group `dof` (332, *Depth of field*), master `dof.enabled`; its `PanelStatus` is
empty unless the device refused the effect, then "Depth of field is off for this session: <why>."

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|
| post.scale | Render scale | S | 0.25–2.00 step 0.05 · **0.90** | U | L | Anti-aliasing | Size of the 3D frame relative to your screen. Below 1 renders fewer pixels and FSR 3.1 rebuilds the full picture (faster); above 1 supersamples (sharper, slower). The UI is never scaled. The row shows only while `post.aa` is FSR 3.1 (`Knob.ShowIf`); chat reaches it under every choice. |
| post.aa | Anti-aliasing | D | FSR 3.1 / SMAA / Off · **FSR 3.1** | U | L | Anti-aliasing | How edges are smoothed. FSR 3.1 rebuilds the full-resolution picture from the render scale's smaller frame and the frames before it; at render scale 1 it is the anti-aliasing. SMAA smooths each frame on its own, at full resolution: picking it sets the render scale to 1. TAA is no choice: it draws only where FSR cannot, above render scale 1 or on a device that refuses FSR. |
| post.smaa | SMAA quality | D | medium / high / ultra · **high** | U | L | Anti-aliasing | How far SMAA searches along an edge. Higher finds longer edges and costs more. The row shows only while `post.aa` is SMAA (`Knob.ShowIf`). |
| post.aniso | Anisotropic filtering | D | off / 2x / 4x / 8x / 16x · 16x | U | R | Anti-aliasing | How sharp a textured floor or wall stays where it slants away from the camera. Higher is sharper into the distance and costs GPU time in every world pass; off is the blurriest and the cheapest. A sampler is minted with its texture, so the level is read at launch. |
| post.exposure | Exposure | S | 0.25–4 step 0.05 · 1 | U | L | Exposure | Overall brightness before tone mapping. 1 is neutral. |
| post.bloom | Bloom | S | 0–0.5 step 0.01 · 0.06 | U | L | Bloom | Glow around bright lights. 0 is off. |
| post.tonemap | Tone mapping | D | shoulder / aces / neutral · aces | U | L | Tone | How bright values above white are compressed. |
| post.threshold | Bloom threshold | S | 0–4 step 0.05 · 1 | A | L | Bloom | |
| post.knee | Bloom knee | S | 0–1 step 0.05 · 0.5 | A | L | Bloom | |
| post.taasharp | TAA sharpness | S | 0–1 step 0.05 · 0.3 | A | L | Anti-aliasing | Undoes the softness the history blend leaves. 0 = the raw resolve. |
| post.acesmix / tmknee / dither / taablend / taau / halfres / stack / fbpost / toonbands / toonink / toonedge / viz / clearviz / skyraw | — | T, S | as declared | C | L | — | tone-curve details, the TAA history weight and upsample, half-resolution AO, the stock framebuffer effects (gamma, sharpen, vibrance, SMAA, toon) and the visualisers |
| lut.enabled | Color grading (LUT) | T | on | U | L | — | Applies a 3D color look-up table (LUT) for area or server color grading. |
| lut.name | Active LUT | X | "" | A | L | — | 3D LUT resref (`.txt` Adobe `.cube` or `.tga` strip/Hald CLUT) from haks, NWSync, or override. Blank or `none` disables grading. |
| lut.strength | LUT strength | S | 0–1 step 0.05 · 1 | U | L | — | Blend strength of the active color LUT (0 = ungraded, 1 = full grading). |
| lut.fade | LUT transition | S | 0–10 step 0.25 · 0.5 | A | L | — | Seconds to smoothly crossfade when switching LUTs or moving between areas (0 = instant). |
| dof.enabled | Depth of field | T | off | U | L | — | Blurs what is nearer or farther than the focus, keeping the interface sharp. |
| dof.amount | Amount | S | 0–5 step 0.05 · 1 | U | L | — | How quickly the blur grows with distance from the focus. |
| dof.deadzone | Dead zone | S | 0–10 m step 0.1 · 3 | U | L | — | How deep the sharp band around the focus is. |
| dof.focus | Focus type | D | Player Character / Camera Pitch / Dynamic / Mouse · Camera Pitch | U | L | — | What the camera focuses on. Camera Pitch looks farther away the lower the camera sits. Dynamic reads the distance ahead of the camera. Mouse focuses on what is under the mouse. |
| dof.neverblur | Never blur the player | T | on | U | L | — | Keeps your character inside the sharp band, wherever the focus is. |

**Environment** — groups `grass` (640, *Grass*), `fog` (642, *Fog*), `vfog` (644, *Volumetric fog*),
`air` (646, *Air & dust effects*), `water` (648, *Water*; ChatOnly master with User/Advanced fluid water dials).
`weather` (650, *Weather & storms*) sits in its own **Weather & Storms** submenu, and `silhouette` (347,
*Silhouettes*) sits under **World**.

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|
| grass.enabled | Grass | T | on | U | L | — | Grass on the ground: denser than the stock game's, wind-swayed, lit and shadowed. Off, no grass is drawn at all. The game's own Grass option still has to be on either way. |
| grass.shadow | Grass casts shadows | D | none / 1 / 2 / 3 / 4 · 1 | A | L | Field | How many sun cascades the blades are drawn into. More is sharper far away and costlier. Ladders on `quality.grass`. |
| grass.style | Grass style | D | Procedural blades / Game textures · Procedural blades | U | L | Field | Procedural blades: dense, individually shaded 3D blades coloured from the area's grass. Game textures: the area's own grass pictures, as the stock game draws them. Grass textures that look like flowers stay as pictures either way. |
| grass.density | Density | S | 0–4 step 0.25 · 2 | U | L | Field | Blades per patch relative to the stock game. Ladders on `quality.grass`. |
| grass.far | Distance | S | 0–1000 m step 10 · 0 | U | L | Field | How far grass draws. 0 follows the game's Grass Distance option (which stops at 173). |
| grass.push | Parts around characters | S | 0–1 step 0.05 · 0.15 | U | L | Field | Blades bend away from creatures walking through them. 0 is off. |
| grass.wind | Wind strength | S | 0–4 step 0.1 · 1 | A | L | Wind | How far the blades sway. 0 stands them still. |
| grass.bladedensity | Blade density | S | 1–32 · 8 | A | L | Detail | Procedural blades per stock grass tuft, on top of Density. Ladders on `quality.grass`. |
| grass.lod | Full-density radius | S | 5–200 m · 40 | A | L | Detail | Every blade draws inside this. Ladders on `quality.grass`. |
| grass.bladelod | Full-detail blade radius | S | 5–200 m · 18 | A | L | Detail | Procedural blades inside this are smooth curves; past it each is a single triangle. Ladders on `quality.grass`. |
| grass.shade | Full-shading radius | S | 5–200 m · 40 | A | L | Detail | Past this blades skip light and shadow taps. Ladders on `quality.grass`. |
| grass.snowthin / snowfall / snowlook / windspeed / lodmin / lodwidth / lodheight / castwidth / pushradius / pushextent / cull / cullshrink / cullmax / cullheight / tuft / edge / rootao / gtint / width / clump / backlight / sheen / vlight / gviz / maxpatches | — | T, S | as declared | C | L | — | the winter look, the far-field ramp, the push field, the object cull, the blade shape and shading (`vlight` and `maxpatches` ladder on `quality.grass`) |
| weather.enabled | Weather | T | on | U | L | — | Rain and snow drawn by CX: wind-leaning drops and flakes that stop under cover, and ground that wets, puddles and snows over. Off, the game's own rain and snow sheets fall instead. |
| weather.density | Density | S | 0–3 step 0.1 · 1 | U | L | Precipitation | How much rain or snow falls, on top of the weather the area asks for. Ladders on `quality.weather`. |
| weather.wet | Wet surfaces | S | 0–1 step 0.05 · 1 | U | L | Surfaces | Exposed ground and roofs darken and turn glossy in rain, reflecting the sky, and puddles pool in low ground. 0 = off. |
| weather.snow | Snow cover | S | 0–1 step 0.05 · 1 | U | L | Surfaces | Exposed up-facing surfaces whiten in snow, with drifts banked against walls. 0 = off. |
| weather.storm | Thunderstorms | T | on | U | L | Storm | Atmospheric thunderstorms with forked lightning bolts, backlit storm clouds and distance-delayed thunder in areas with lightning. |
| weather.stormflash | Lightning flash | S | 0–2 step 0.05 · 1 | A | L | Storm | How strongly lightning flashes illuminate the world, sky, fog and rain. Lower or set to 0 for gentler flashes. |
| weather.stormbolts | Lightning bolts | T | on | A | L | Storm | Draw 3D forked lightning bolts tearing from storm clouds to the horizon. |
| weather.stormmood | Storm atmosphere | S | 0–1 step 0.05 · 1 | A | L | Storm | Brooding storm darkening and rolling overhead clouds during thunderstorms. 0 = plain rain lighting. |
| weather.stormthunder | Thunder audio | T | on | A | L | Storm | Play close thunder cracks and distant rolling rumbles delayed by each lightning strike's distance. |
| weather.stormcolor | Lightning colour | X | auto | A | L | Storm | Lightning tint: 'auto' reads vanilla gui_lightning / ModelLightning overrides (or electric blue-white by default), or set a hex (#ff3018), RGB (1,0.2,0.1) or name (red, green, violet, gold, cyan). |
| weather.blur | Rain motion blur | S | 0–2 step 0.05 · 1.5 | A | L | Precipitation | How far each rain drop smears along its fall, the way a camera's shutter would draw it. 0 = round drops. |
| weather.drips | Roof drips | S | 0–1 step 0.05 · 0.25 | A | L | Precipitation | Drops fall from roof edges and overhangs while the roofs are wet, and keep falling for the dry-out time after the rain stops. 0 = off. |
| weather.cover | Shelter under roofs | T | on | A | L | Cover | Nothing falls under a roof, an awning or a doorway, and what they shelter stays dry. Off, it rains indoors. |
| weather.tracks | Footprints | T | on | A | L | Footsteps | Every step a creature takes presses a print into snow, sand, dirt, and mud (plus `CxFootprints` materials), which slowly fades back out. |
| weather.footsplash | Footstep splashes | S | 0–1 step 0.05 · 0.8 | A | L | Footsteps | Water kicks up where a creature steps on rain-wet ground: a flick on damp stone, a sheet out of a puddle. Lasts until the ground dries. 0 = off. |
| weather.accum | Soak / settle time | S | 5–600 s step 5 · 60 | A | L | Surfaces | Seconds of full-density weather to fully wet or snow the ground. |
| weather.dry | Dry-out time | S | 10–1800 s step 10 · 180 | A | L | Surfaces | Seconds for wet ground to dry after the rain stops. |
| weather.melt | Melt time | S | 30–7200 s step 30 · 900 | A | L | Surfaces | Seconds for snow cover to melt after the snowfall ends. |
| weather.puddles | Puddles | S | 0–1 step 0.05 · 0.5 | A | L | Surfaces | How much of level ground pools in the rain: low is a few small pools in the dips, high is broad sheets. A server may set it for its own areas. |
| weather.impacts | Splash impacts | S | 0–1 step 0.05 · 0.6 | A | L | Impacts | Water leaps where each drop lands -- on the ground, on roofs, on ledges, wherever the rain reaches. 0 = off. Ladders on `quality.weather`. |
| weather.wetsteps | Wet footstep sounds | T | on | A | L | — | Steps on rain-wet ground make the game's own puddle sound for that creature, until the ground dries. Not under a roof. |
| weather.snowfootsteps | Snow footstep sounds | T | on | A | L | — | Steps on lying snow make the game's own snow sound for that creature, until the snow melts. Not under a roof. |
| weather.flake / bright / opacity / rainspeed / snowspeed / windlean / snowangle / backscatter / soft / count / viz / waterroof / coversoft / coverrange / shelcache / arrive / splash / edgebreak / edgetaps / runoff / shorerim / snowalbedo / snowslope / snowpile / snowpilewidth / snowvary / snowdepth / snowsteps / snowbump / snowsparkle / snowwrap / snowsky / puddle / puddleedge / impactrange / map / mapres / mapcadence / basin / puddledepth / filmrough / filmlights / wetdark / rainrows / snowrows / snowskip / trackfill / stormchance | — | T, S, X | as declared | C | L | — | the fall's look and speed, the cover map, the shelter edge, the snow relief, the wetness map and its puddles, the footprint refill time, the `weathertypes.2da` row lists, and the thunderstorm lightning-chance override (`count`, `splash`, `edgetaps`, `snowsteps`, `mapres`, `mapcadence`, `filmlights` ladder on `quality.weather`) |
| fog.enabled | Fog | T | on | U | L | — | Fog that takes the sky's colour, glows toward the sun and thins with height. Off, every dial below reads 0 and the area author's own flat fog colour draws, as the stock game shows it. |
| fog.sky | Fog takes the sky colour | S | 0–1 step 0.05 · 0.75 | U | L | Colour | How far the fog colour moves from the area's flat colour toward the sky. 0 is the stock look. |
| fog.extintensity | Exterior intensity | S | 0–3x step 0.05 · 1 | A | L | Strength | Multiplier on fog strength outdoors. 1 keeps the area's default fog; 0 disables exterior fog. |
| fog.extdensity | Exterior density | S | 0–3x step 0.05 · 1 | A | L | Strength | Scales how closely authored fog rolls in outdoors. 1 keeps the area's default start distance; higher pulls foggy areas closer. |
| fog.intintensity | Interior intensity | S | 0–3x step 0.05 · 1 | A | L | Strength | Multiplier on fog strength indoors. 1 keeps the area's default fog; 0 disables interior fog. |
| fog.intdensity | Interior density | S | 0–3x step 0.05 · 1 | A | L | Strength | Scales how closely authored fog rolls in indoors. 1 keeps the area's default start distance; higher pulls foggy areas closer. |
| fog.sun | Sun glow in fog | S | 0–2 step 0.05 · 0.35 | A | L | Colour | Fog brightens toward the sun. |
| fog.sunexp | Sun glow tightness | S | 1–64 · 8 | A | L | Colour | Big = tight glow, small = half-sky wash. |
| fog.skyband | Horizon band | S | 0–1 step 0.05 · 0.15 | A | L | Colour | How far above the horizon the sky dome is fogged. |
| fog.height | Height falloff | S | 0–1 step 0.005 · 0 | A | L | Density | Fog thins with height above the floor; 0 = off. |
| fog.floor | Layer floor | S | 0–50 m step 1 · 0 | A | L | Density | Offset above your feet where thinning starts. |
| fog.origin / cull / cullz | — | T, S | as declared | C | L | — | player-origin fog, the fully-fogged geometry cull and its depth |
| vfog.enabled | Volumetric fog | T | off | U | L | — | Fog as a lit volume: sunlight falls through it in shafts, lamps glow in it and it drifts on the wind, built from the area's own fog colour and distance. Replaces the fog above; costs GPU time. Off, the same volume still carries far rain while it rains, and nothing else. |
| vfog.quality | Fog detail | D | Low / Medium / High / Ultra · Medium | A | L | — | How finely the fog volume is divided. Higher shows sharper light shafts and costs more. Ladders on `quality.effects`, a step below it. |
| vfog.haze | Haze in the air | S | 0–0.9 step 0.01 · 0 | A | L | Look | How much of the area's fog hangs in the air close by. More shows stronger shafts and glows; 0 keeps the near air clear. |
| vfog.sun | Sun shafts | S | 0–1 step 0.05 · 0.5 | A | L | Look | How much of the fog's light falls as sunbeams: more is brighter shafts and darker shade between them. 0 is even fog. |
| vfog.lights | Lamp glow | S | 0–4 step 0.05 · 0.15 | A | L | Look | How brightly torches and lamps glow in the fog. |
| vfog.reach | Lamp strength by reach | S | 0–1 step 0.05 · 0.1 | A | L | Look | How much brighter a lamp that reaches further glows, with a hotter core: 0 makes every lamp glow alike, 1 is twice the reach for four times the light. |
| vfog.sky | Fog takes the sky colour | S | 0–1 step 0.05 · 0.5 | A | L | Look | How far the fog's own light moves from the area's fog colour toward the sky's. 0 is the area's colour. |
| vfog.aniso | Forward scattering | S | 0–0.9 step 0.05 · 0.4 | A | L | Shape | How much brighter the fog looks toward a light than away from it. |
| vfog.height | Haze height falloff | S | 0–0.2 /m step 0.005 · 0.08 | A | L | Shape | How fast the haze thins above the ground you stand on; 0 = the same at every height. |
| vfog.floor | Haze floor | S | −20–50 m step 1 · 0 | A | L | Shape | Height above your feet where the haze starts to thin. |
| vfog.noise | Patchiness | S | 0–1 step 0.05 · 0.6 | A | L | Shape | How uneven the haze is; 0 is even haze. |
| vfog.noisesize | Patch size | S | 2–64 m step 1 · 16 | A | L | Shape | Size of the haze's patches. |
| vfog.wind | Drift speed | S | 0–8 m/s step 0.1 · 1.5 | A | L | Shape | How fast the patches drift, along the area's wind. |
| vfog.top | Fog bank height | S | 2–100 m step 1 · 15 | A | L | Shape | How far above the ground the fog reaches before it thins away: it thins by degrees, with no lid, so the sky clears above it and tall things fade out of it. An area whose fog ends past 60 m raises it, up to three times. |
| vfog.aerial | Distance haze | S | 0–1 step 0.05 · 0.5 | A | L | Shape | How much thin haze stands above the fog bank, fading distant hills, treetops and the low sky. 0 leaves everything above the bank clear. |
| vfog.farview | View distance above fog | S | 0–1000 m step 10 · 300 | A | L | Shape | How far from you things that rise out of the fog bank (a cave's ceiling, cliffs, towers) stay drawn. 0 cuts everything at the fog's end, as the stock client does. |
| vfog.temporal / lightshadows / async | — | S, T | as declared | C | L | — | the share of past frames the volume keeps, lamps' shadows in the fog, and async-compute queue scheduling |
| air.enabled | Air & dust effects | T | off | U | L | — | Adds atmospheric air effects per biome: floor dust, forest haze, ground mist, wind wisps, lamplight motes, pollen, leaves, and ambient particles. Draws with Volumetric fog on or off. An area or server hold takes effect at the next area entry; the player's own switch is live. |
| air.floordust | Floor dust & ground veils | T | on | U | L | Air effects (accordion) · Ground & mist | Low volumetric dust on crypt floors and ground-hugging sand, snow, ash, or sea mist veils in outdoor biomes. |
| air.haze | Forest haze | T | on | U | L | Air effects (accordion) · Ground & mist | Soft volumetric atmospheric haze drifting among trees in forested areas. |
| air.mist | Ground & night mist | T | on | U | L | Air effects (accordion) · Ground & mist | Low-lying mist that gathers over outdoor water at night, lingers in swamps, and pools from mist emitters. |
| air.wisps | Wind wisps | T | on | U | L | Air effects (accordion) · Wind | Curling translucent wind ribbons that sweep and swirl across outdoor areas in the breeze. |
| air.streaks | Wind streaks | T | on | U | L | Air effects (accordion) · Wind | Fast wispy spindrift streaks that race across outdoor terrain during breezy weather and gusts. |
| air.windwaves | Wind waves | T | on | U | L | Air effects (accordion) · Wind | Travelling gusts and breathing wind waves that ripple through outdoor grass and surge airborne particles. |
| air.motes | Lamp dust motes | T | on | U | L | Air effects (accordion) · Particles | Fine floating dust specks drifting through torchlight and lamp pools in dusty interiors. |
| air.pollen | Pollen & seed fluff | T | on | U | L | Air effects (accordion) · Particles | Sunlit golden pollen specks and floating dandelion fluff drifting over outdoor meadows by day. |
| air.leaves | Forest leaves | T | on | U | L | Air effects (accordion) · Particles | Tumbling leaves drifting down from forest trees and skittering along the ground in the wind. |
| air.sand | Desert sand | T | on | U | L | Air effects (accordion) · Particles | Blowing sand grains drifting across desert areas. |
| air.frost | Frost crystals | T | on | U | L | Air effects (accordion) · Particles | Falling ice crystals and shimmering frost glints in frozen areas. |
| air.embers | Embers & ash | T | on | U | L | Air effects (accordion) · Particles | Rising glowing embers and falling ash flakes in volcanic and lava areas. |
| air.spores | Swamp spores & fireflies | T | on | U | L | Air effects (accordion) · Particles | Drifting spores and blinking night fireflies in swamps and sewers. |
| air.spray | Coastal sea spray | T | on | U | L | Air effects (accordion) · Particles | Wind-blown sea spray droplets drifting over coastal areas and ships. |
| air.quality | Air motion detail | D | Low / Medium / High · Medium | A | L | — | How lively airborne particles are. Low drifts gently without reacting to gusts, spells, or footsteps. Ladders on `quality.effects`; the one `air` key an area does not hold unless it names it. |
| air.dust | Floor dust amount | S | 0–2 step 0.05 · 1 | A | L | — | Amount of settling floor dust in dusty indoor spaces such as crypts. 0 disables floor dust. A hold outside 0–2 is refused. |
| air.place | — | D | auto / none / crypt / city / forest / meadow / desert / frost / ash / swamp / coastal · auto | C | L | — | which place's air the area takes; `auto` reads its tileset and tiles. Only a hold (`cx.air.place` on an area, or a server's `PolicySet`) picks a place: the player's own value reads the area. |
| silhouette.enabled | Silhouettes for creatures out of sight | T | **off** | U | L | — | A creature your character hears but does not see draws as a solid dark shape, so it reads apart from one under Invisibility. Off, the default, draws them see-through as the stock client does. |
| water.enabled | Water | T | on | **C** | L | — | cfg-only: draw water (the stock water shader, reflecting the finished frame). Off, no water is drawn at all -- there is no stock water pass left behind it. |
| water.fluid | Fluid water simulation | T | off | U | L | — | Replaces stock water with GPU shallow-water fluid simulation: physical waves, shore foam, refracted seabed caustics, subsurface scattering, wakes, and splashes. Off keeps stock water. |
| water.fluid_quality | Fluid simulation detail | D | Low / Medium / High · Medium | A | L | — | Grid resolution, solver substeps, and splash particle budget for simulated fluid water. Ladders on `quality.effects`. |
| water.splashes | Water splashes & spray | T | on | U | L | — | GPU ballistic water droplets and shore spray from wading creatures, spell impacts, and breaking waves, wetting nearby ground on landing. |
| water.wet_lens | Underwater wet-lens droplets | T | on | U | L | — | Water droplets and runoff streaks clinging to the camera lens for a few seconds after surfacing from underwater. |
| water.caustics | Underwater caustics | S | 0–2 step 0.1 · 1 | A | L | — | Brightness of animated light patterns refracted through waves onto submerged riverbeds and shores. 0 = off. |
| water.foam | Shore & crest foam | S | 0–2 step 0.1 · 1 | A | L | — | Intensity of sea foam along shorelines, obstacles, wakes, and breaking wave crests. 0 = off. |
| water.clarity | Water clarity | S | 0.2–3 step 0.1 · 1 | A | L | — | How far light penetrates before deep-water absorption takes over. Lower = murky river or swamp; higher = clear coastal sea. |
| water.force_buoyancy | Force object buoyancy | T | off | A | L | — | Applies one buoyancy level to every swimming creature and water-touching placeable, overriding per-instance, `placeables.2da`, and `cx_water.2da` values. Off at every launch and never saved (session-only). |
| water.force_buoyancy_level | Forced buoyancy level | S | 0–2 step 0.05 · 1 | A | L | — | Buoyancy level applied to every object touching water while Force object buoyancy is on. 0 = still, 1 = normal, 2 = strong. Session-only. |
| water.area | Water area alias | X | "" | C | L | — | Optional template area resref for instanced areas (`CreateArea`/`CopyArea`) so they inherit `cx_water.2da` rows. Empty uses the live area resref. |

**Motion** — groups `anim` (350, *Animation*), `dangly` (352, *Cloaks and hair*), `particles`
(354, *Particles*). `emitsim` (356, *Particle simulation*, parent `particles.enabled`) is a
ChatOnly master alone, so it has no submenu.

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|
| anim.enabled | Procedural animations | T | on | U | L | — | Corrections on top of the game's own animation: feet that stand on the floor that is drawn, strides that match the pace, leaning, body weight and hit reactions. Off, every correction below reads off and characters animate exactly as the stock game plays them. |
| anim.distance / footik / footik_max / footik_tilt / footik_lift / stride / footsteps / syncattach / lookbody / diagonal / pivot / blend / crossfade / curves / lean / mass / follow / aim / hitreact | — | T, S | each defaults on / at its tuned value | C | L | Feet, Body | the individual corrections; one reads on only while both it and the master are |
| anim.record | Record leg frames | T | off | C | L | Developer | Writes each frame's leg-solve inputs to a `cx-legs-<time>.cxlegs` file in the logs folder, for `tools/anim/replay.sh` to grade offline. Only characters the procedural animations are correcting are recorded: it needs Procedural animations on, and a character in range. Off at every launch and never saved to `cx.cfg`. Switching it off, or Procedural animations off, closes the file. A session stops recording at 512 MiB. |
| dangly.enabled | Swaying cloaks and hair | T | on | **C** | L | — | cfg-only: cloaks, hair, banners and other swaying parts move with wind and their own weight. Off, they go rigid -- nothing else sways them. |
| dangly.motion | Motion | D | automatic / stock · automatic | U | L | — | Automatic moves each part the way its own model asks to be moved -- leaves and cloth sway and ring, cloaks swing, hair jiggles. Stock moves every part the way the unmodified game does. |
| dangly.windgain | Wind response | S | 0–3 step 0.05 · 1 | U | L | Forces | How hard moving air pushes a part -- the wind, and the air a moving character runs through. 0 = none. |
| dangly.tilt | Gravity | S | 0–1 step 0.05 · 1 | U | L | Forces | How fully a part on a tipped-over object falls toward the ground. 0 = it keeps hanging the way its model authored it. |
| dangly.breeze | Base breeze | S | 0–2 step 0.05 · 0.5 | U | L | Forces | The least wind an outdoor area blows, so a still one is not frozen: 1 = an area set to weak wind, 2 = strong. 0 = only what the area sets. Automatic motion only. |
| dangly.cage | Freedom of movement | S | 0.5–4 step 0.1 · 1.5 | A | L | Movement | How far hair, body parts and short plants may move from where the model puts them: ×the authored limit. Cloth and tall plants swing freely. Automatic motion only. |
| dangly.strand | Hair swing | S | 0–2 step 0.05 · 1 | U | L | Movement | How freely long hair, braids and tails swing on a moving character, and they rest against the body instead of passing through it. Higher is looser. 0 = held like clothing. Automatic motion only. |
| dangly.sway / swing / jiggle / collide / still | — | T, S | each on / as declared | C | L | — | one kind stood down to stock motion, whether hanging cloth keeps clear of the walls it hangs beside, and the displacement a part has to cross to count as a shadow mover |
| particles.enabled | Particles | T | on | **C** | L | — | cfg-only: draw spell effects, smoke and fire. Off, no particles are drawn at all -- nothing else draws them any more. |
| particles.soft | Soft edges | T | on | U | L | — | Particles fade where they meet geometry instead of cutting through it. Ladders on `quality.effects`. |
| particles.lit | Lit particles | T | on | U | L | — | Smoke and dust take the scene's light. Ladders on `quality.effects`. |
| particles.footdust | Footstep dust | D | 3d / classic / off · 3d | U | L | — | Dust kicked up on dry dirt or sand: 3D replaces classic flat puffs with layered dust wisps and kicked grains; Classic keeps vanilla `fx_step_dust`; Off hides footstep dust. Works even when Enhanced Weather is off. |
| particles.footduststrength | Footstep dust intensity | S | 0–1 step 0.05 · 0.7 | U | L | — | Intensity of 3D footstep dust wisps and kicked grains (shown when `particles.footdust=3d`). 0 = off. Ladders on `quality.effects`. |
| particles.shadows / sort / grid / guard / batch / sampler / diag / viz | — | T, S | as declared | C | batch / sampler R, rest L | — | shadowed particles (ladders on `quality.effects`), the GPU sort, the batch and sampler paths, the visualiser |
| emitsim.enabled | Simulate particles in CX | T | on | **C** | L | — | cfg-only: CX moves, spawns and retires every particle. Off, nothing steps them -- they freeze where they are. |
| impulses.enabled | World impulses | T | on | U | L | — | Spell blasts, projectiles, and combat impacts send physical shockwaves and wakes through grass, cloth, water, particles, weather, fog, and mist. |
| impulses.strength | Impulse strength | S | 0–2 step 0.05 · 1 | U | L | — | Overall intensity of physical world reactions to spell blasts, projectiles, and combat impacts. |
| impulses.grass | Grass & foliage | S | 0–2 step 0.05 · 1 | A | L | Per-system response | How strongly grass blades bend and flatten under spell shockwaves, projectiles, and swings. |
| impulses.cloth | Cloaks, banners & hair | S | 0–2 step 0.05 · 1 | A | L | Per-system response | How strongly cloaks, banners, hair, and swaying plants billow under nearby blasts and impacts. |
| impulses.water | Water ripples | S | 0–2 step 0.05 · 1 | A | L | Per-system response | Strength of expanding surface ripple rings on water from blasts, projectiles, and wading. |
| impulses.particles | Particles & embers | S | 0–2 step 0.05 · 1 | A | L | Per-system response | How strongly nearby fire, smoke, and ambient emitter particles scatter when a shockwave sweeps past. |
| impulses.weather | Rain, snow & fog | S | 0–2 step 0.05 · 1 | A | L | Per-system response | How strongly falling rain, snow, and volumetric fog part and swirl around spell blasts and wakes. |
| impulses.combat | Combat hit & swing impulses | T | on | A | L | Per-system response | Melee blows, critical hits, and weapon swings emit localized gusts into nearby grass, cloth, particles, and mist. |

**Not panel content.** `view`, `models`, `mdl` and `dbtiles` declare ChatOnly knobs and a
diagnostic `Status` only: `/view`, `/models`, `/mdl`, `/dbtiles` and `/knobs` are their whole
surface. Their rows:

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|
| view.cameraloop / wind | — | T | on / on | C | L | — | CX derives each view's viewport, projection and depth range from the camera itself, and runs the wind clock and noise field; off hands either back to the engine |
| models.budget / prefetch / verify | — | T, S | 192 MiB / off / off | C | L | — | the parsed-model memory kept after the last user lets go, the parse-ahead on the area message, and the animation-set comparison against the engine |
| models.compileascii / compileall / compileallascii / compileallvisible | — | B | — | C | — | — | dump resident or all engine-visible models (ASCII-only or all) to the game's `MODELCOMPILER` folder as binary `.mdl` files (mirrors `##compileloadedasciimodels`, `##compileloadedmodels`, `##compileallasciimodels`, `##compileallmodels`) |
| mdl.check | — | T | off | C | L | — | parse every model the engine reads a second time and compare the two trees node for node |

### 4.4 Audio

**Sound** — group `sound` (400). Master `sound.enabled`, live.

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|
| sound.enabled | Enable CX sound (Steam Audio) | T | on | U | L | — | Positional sounds are rendered by Steam Audio: heard from their real direction, muffled by walls, echoing off the area's own geometry. Off, every sound plays as in the stock game. |
| sound.output | Output | D | Automatic / Headphones (HRTF) / Speakers · Automatic | U | **R** | — | Headphones place every sound around your head (HRTF). Speakers pan across your speaker layout, stereo to 7.1. Automatic asks the system whether headphones are connected. |
| sound.layout | Speaker layout | D | Automatic / Stereo / Quad / 5.1 / 7.1 · Automatic | U | **R** | — | The speakers to pan across when Output is Speakers. Automatic takes what the system reports. Play the speaker test after changing it. |
| sound.test | Play speaker test | B | — | U | — | — | A burst of noise from ahead, then right, behind and left of your character's view, one second each. If one comes from the wrong place, your output or speaker layout is set wrong. |
| sound.occlusion | Walls | D | No effect / Block sound / Muffle sound · Muffle | U | L | Space | What a wall between you and a sound does. Muffle lets some of it through, dull, as a real wall does. |
| sound.reverb | Reverb | D | Off / Room / Every sound / Area preset · Room | U | L | Space | Echo from the area's walls, floors and ceilings. Room simulates it once around you; Every sound also gives the four nearest sounds their own echoes, which costs noticeably more CPU. Area preset is the area's authored reverb type instead. |
| sound.ambient / footsteps / combat / spells / voices / other | Ambience / Footsteps / Combat / Spells / Creature voices / Everything else | S | −24…+12 dB step 1 · 0 | U | L | Mix | per-category loudness of positional sound |
| sound.master | Master volume | S | 0–1.5 step 0.05 · 1 | U | L | Mix | Everything the game plays, music and interface included. The stock game has no master volume. |
| sound.ui | UI sounds | S | 0–1.5 step 0.05 · 1 | U | L | Mix | Volume for interface and inventory sounds (button clicks, panels, item pickup and drop). Set to 0 to mute. |
| sound.mutebg | Mute in background | D | Off / When unfocused / When minimized · Off | U | L | Mix | Automatically mutes all game audio when the window loses focus or is minimized. Pairs well with desktop chat notifications. |
| sound.reverblevel | Reverb level | S | −24…+6 dB step 1 · 0 | A | L | Space | How loud the echoes are against the sound itself. |
| sound.pathing | Sound around corners | T | off | A | L | Space | A sound behind a wall still reaches you through the nearest opening, from that direction. Each area is analysed in the background when you enter it. |
| sound.copies | Same sound, at most | S | 0–8 · 2 | A | L | Repetition | How many copies of one sound play at once, nearest first. 0 plays every copy. |
| sound.normalize | Even out loudness | S | 0–1 step 0.05 · 0.5 | A | L | Mix | Moves each sound part of the way to a sensible level for its kind. 0 leaves every sound as recorded. |
| sound.crossfade | Crossfade music and ambience | T | on | A | L | Mix | A new music track or area ambience fades in while the old one fades out. The stock game fades the old one out completely first. |
| sound.rainreverb / curve / air / placeloops / level3d / pitchvariance / randomstart / detune / drift / ambienttreble / duck / compressor / limiter / resampler / rays / bounces / duration / order / rolloff / fade / voices3d / voices2d | — | T, S, D | as declared | C | order / voices3d / voices2d R, rest L | — | the distance model, the repetition fixes, the mix shaping and the simulation's budgets |

### 4.5 Controls

**Chase / Top-down / Driving** — groups `chase` (500) / `topdown` (501) / `driving` (502), one
submenu each, identical rows with per-mode values and each its own master. Header: "The game
has three camera modes, picked under its own Options » Controls » Camera Mode (Chase Cam,
Driving, Top Down; Top Down is the game default). The camera-mode key (`*` by default) flips
between Driving and the other one you picked. Each mode keeps its own settings here."
`PanelStatus` names the live mode.

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|
| `<mode>.enabled` | Enable the CX camera for this mode | T | on | U | L | — | CX shapes this camera mode: smoothing, field of view, offset, camera-relative movement, auto-recenter. Off, the stock camera runs untouched in this mode. |
| `<mode>.fov` | Field of view | S | 10–120 ° step 1 · 45 | U | L | View | Vertical field of view. The game's own is 45. |
| `<mode>.lagpos` | Smoothing | S | 0–2 s step 0.05 · 0 | U | L | Feel | How long the camera takes to catch up with your character and to settle after a turn. 0 is welded, as in the stock game. A set carries `lagrot` and `lagzoom` (floor 0.02) along. |
| `<mode>.offsetx` | Sideways offset | S | −10–10 m step 0.25 · 0 | U | L | Offset | Moves your character off centre; positive puts them on the left. 0 is the stock orbit. |
| `<mode>.offsety` | Height offset | S | −10–10 m step 0.25 · 0 | U | L | Offset | Raises the camera's focus above your character. |
| `<mode>.drive` | Move relative to the camera | T | chase on · topdown off · driving on | U | L | Movement | Forward is where the camera looks, not where your character faces. |
| `<mode>.face` | Face where the camera looks | T | chase on · topdown off · driving on | U | L | Movement | Your character always faces the camera's direction. Forward runs that way, back walks backwards, the strafe keys sidestep, and the turn keys turn you and the camera together. Off: your character turns to face whichever way it moves. |
| `<mode>.recenter` | Swing behind you as you move | T | chase on · topdown off · driving on | U | L | Movement | The camera turns to follow your movement direction instead of the stock chase. |
| `<mode>.mouselook` | Enable CX mouse-look | T | on | U | L | Mouse-look | CX handles the mouse-drag camera: the cursor stays put and the view never stalls at the screen edge. Off, the stock middle-drag orbit runs. |
| `<mode>.right` | Right-drag looks around | T | off | U | L | Mouse-look | Hold the right button and drag to orbit; a still right-click still opens the radial menu. |
| `<mode>.sens` | Sensitivity | S | 0.05–20 × step 0.05 · 1 | U | L | Mouse-look | 1 matches the stock middle-drag. |
| `<mode>.invert` | Invert vertical | T | off | U | L | Mouse-look | Dragging up tilts the view down. |
| `<mode>.action` | Action camera | T | off | U | L | Action camera | Hides the cursor and pins it to a crosshair in the centre of the screen. Moving the mouse turns the camera; whatever the crosshair points at is what you hover, tooltip and click. Left-click acts on it, a right-click opens its menu. The cursor key frees the cursor; the toggle key (`actioncam.key`) switches it on and off in whichever mode you are in. |
| `<mode>.pitchcurve` | Tilt down when zoomed out | S | −10–10 °/m step 0.5 · 0 | A | L | View | Degrees of extra tilt per metre of zoom past the reference distance. Negative lowers the angle instead. 0 leaves the tilt where you put it. |
| `<mode>.siderun` | Turn keys run sideways | T | off | A | L | Movement | With *Face where the camera looks* on: the turn keys run you sideways instead of turning you and the camera. Locked on a target this is always so. |
| `<mode>.rate` | Recenter speed | S | 1–720 °/s step 5 · 360 | A | L | Movement | Fastest swing behind your movement; it eases in near the target. |
| `<mode>.assist` | Aim assist | T | on | A | L | Action camera | The crosshair snaps its aim to the nearest creature, placeable or door within a few pixels of the centre. The camera never moves; only what you point at changes. |
| `<mode>.cursorkey` | Cursor key | X | `Alt` (either Alt) | U | L | Action camera | Held under the action camera, frees the cursor for the game's panels; with `alttoggle` on, a tap frees it until the next tap. An SDL key name or Mouse4 / Mouse5; blank binds nothing. Swallowed while the camera's gate is open, except a modifier key, which the game still sees. The row shows only while that mode's `action` is on (`Knob.ShowIf`); chat reaches it either way. |
| `<mode>.autotarget` | Cast at the crosshair | T | on | A | L | Action camera | A spell, feat or item that asks you to pick a target fires straight away on whatever the crosshair is pointing at. Friendly heals and buffs cast on yourself when nothing is targeted; a ground-targeted spell still asks you to aim it. |
| `<mode>.headtrack` | Head follows the crosshair | T | on | A | L | Action camera | Your character turns their head toward whatever you are aiming at. Only you see it. |
| `<mode>.pinyaw / pinpitch / pindist / pitchref / lagrot / lagzoom / deadzone / idle / grace / idlerate / keyturn / hz / turn / threshold / alttoggle / assistpx / feedback / headyaw / headpitch` | — | T, S | as declared | C | L | — | the view held for a repeatable measurement (-1 = off), the two lag keys *Smoothing* carries, the recenter and heading-send tuning, and the action camera's fine dials |

Build notes: the master is a ninth `Gate` value consulted at the pre-Control recenter and the
post-Control Adjust/SettleCollision; FOV `Camera+0x4c4` has no engine restorer, so off restores
`_fovFirst`, then `_welded = true` + `CameraCut()`. The layer writes the slider whenever the
mode's master is on. Mouse-look is a per-mode toggle, not a group of its own.

**Camera** — group `free` (512, *Free camera*). Master `free.enabled` (default on) allows entering the free camera;
`free`'s header: "Entered from the button below (or /free enter) and left with Escape." `free.togglekey` binds a key that does both.

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|
| free.enabled | Enable free camera | T | **on** | U | L | — | Allows entering the detached free camera from the button below or /free enter. Off, the free camera cannot be entered (a server may also disable it via policy). |
| free.enter | Enter the free camera | B | — | U | — | — | Fly the camera freely: move keys fly, Space/C up and down, Z/X roll, Shift is fast, the wheel sets speed, right-drag looks. Escape returns. Closes this panel. |
| free.togglekey | Toggle free camera key | K | unbound | U | L | — | Optional key that enters the free camera, and leaves it when pressed again. Keys only; the player's own, a server cannot hold it. Ignored while typing or while free.enabled is off. |
| free.exitoncombat | Exit on combat | T | **on** | U | L | — | Exits free camera automatically when entering combat and prevents entering while in combat. Off lets you stay in or enter free camera during combat. |
| free.speed | Fly speed | S | 0.1–200 m/s step 0.5 · 8 | U | L | Feel | How fast the move keys fly the camera; Shift is four times this. |
| free.leash | Range from your character | S | 1–25 m step 1 · 25 | U | L | Feel | The camera stops this far from your character. A server that sets its own camera limit overrides it. |
| free.fov | Field of view | S | 0–120 ° step 1 · 0 | A | L | Feel | 0 keeps the field of view of the mode you came from. |
| free.sens | Look sensitivity | S | 0.05–20 × step 0.05 · 1 | A | L | Feel | On top of Mouse-look's sensitivity. |
| free.turn | Keyboard turn speed | S | 10–720 °/s step 10 · 90 | A | L | Feel | |
| free.roll | Roll on entry | S | −180–180 ° step 5 · 0 | A | L | Feel | |

`Leave()` restores FOV when `free.fov` was set.

The same submenu holds group `actioncam` (513, *Action camera*), no master: the one toggle key for every camera mode, plus the HUD-hidden cursor option. The toggle key flips the live mode's `<mode>.action` and binds nothing in a mode whose `<mode>.enabled` is off, where that mode's action camera stays off too.

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|
| actioncam.key | Action camera toggle key | K | Unbound | U | L | — | Switches the action camera on and off in the camera mode you are in, when that mode's CX camera is on. A key or Mouse4 / Mouse5. An upgrade keeps the key the old per-mode `actionkey` held (Top Down's, else Chase Cam's, else Driving's, else `]`), once. |
| actioncam.hidehudcursor | Hide cursor when HUD is hidden | T | **on** | U | L | — | Under the action camera, hides the crosshair and the mouse cursor while the HUD is toggled off with H (including while holding the cursor key to free the cursor). Camera movement and clicking still work normally. To hide the cursor outside the action camera too, enable Interface » Windows & text » Hide cursor when HUD is hidden. |
| actioncam.migrated | — | T | off | H | L | — | Set once that upgrade has run, so a key the player clears stays cleared. |

**Targeting** — group `tabtarget` (520). Master = the whole mode; off = stock Tab and stock
clicks, the lock and any pending preview cast dropped on the off edge. With it on, its cast
mode supersedes the mode's `autotarget`. Header: "Left-clicking a hostile creature locks it and
(when Left-click attacks enemy is on) also attacks it as in the stock game…"

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|
| tabtarget.enabled | Enable tab-target mode | T | **off** | U | L | — | MMO-style targeting: pick one target with Tab, an ally key, a party portrait, or a left-click, then quickbar spells, feats, items and the attack button fire at it with no second click. Off, Tab and clicks are the stock ones. |
| tabtarget.cast | Cast mode | D | Normal / Quick / Quick with preview · Quick | U | L | — | Normal: press the button, then click a target, as the game always did. Quick: the button fires at once at your locked target; with no target, or for a ground-only spell (or any area spell when Manual aim for area spells is on), the normal targeting cursor stays up. Quick with preview: hold the quickbar key to keep the targeting reticle up -- left-click to place manually, right-click or Escape to cancel, or release the key to fire at your locked target (or at the cursor when manual/ground-targeted). |
| tabtarget.clickattack | Left-click attacks enemy | T | **on** | U | L | — | Left-clicking a hostile creature selects it as your target and starts attacking, matching stock left-click parity. Turn off for pure casters so a single click only locks them without entering melee, while double-left-clicking selectively attacks. |
| tabtarget.manualarea | Manual aim for area spells | T | **off** | U | L | — | Spells, feats and items that can target the ground (such as Fireball, Grease or Web) always keep manual targeting up so you can place them without hitting allies. Pure single-target spells and abilities still quick-cast at your locked target. |
| tabtarget.autotarget | Auto-target next enemy | T | **on** | U | L | — | Automatically locks onto the enemy you are attacking and switches to the next nearby enemy when your target dies. Turn off to keep melee attacks and tab-target selection independent. |
| tabtarget.cyclekey | Cycle key | K | Tab | U | L | — | Tap to lock the candidate nearest the centre of the screen matching Target filter and step through others (Shift steps back). Hold while casting to temporarily switch between automatic and manual targeting without breaking your lock. Keys only, no thumb button. |
| tabtarget.allykey | Cycle ally key | K | Unbound | U | L | — | Tap to cycle through party members (or non-hostile creatures when solo; Shift steps back) without changing Target filter. Hold while casting to temporarily switch between automatic and manual targeting without breaking your lock. Locked allies stay locked even off-camera. Keys only. |
| tabtarget.attackkey | Attack target key | K | Unbound | U | L | — | Starts attacking your locked hostile target (or bashable object) with no mouse click. With no target locked, locks and attacks the nearest hostile creature. Keys only. |
| tabtarget.clearkey | Clear key | K | Backspace | U | L | — | Drops the lock. Keys only. |
| tabtarget.camera | After picking a target | D | Nothing / Turn the camera to it / Lock the camera on it · Turn | U | L | — | Turn: the camera swings once to look at the new target. Lock on: it keeps looking at the target as you both move, until you press the lock key; the turn and strafe keys then run you sideways around the target. |
| tabtarget.lockkey | Lock-on key | K | F | U | L | — | Locks the camera on your current target (hostile or ally), or picks the candidate nearest the middle of the screen if nothing is locked; pressed while locked on, lets go. Keys only. |
| tabtarget.filter | Target filter | D | Hostile creatures / All creatures / Party members / Friendly & neutral · Hostile creatures | U | L | — | Hostile only keeps allies and townsfolk out of a fight so left-clicking them still opens dialogue; All creatures locks any creature; Party members locks only creatures on your party bar; Friendly & neutral locks non-hostile creatures. |
| tabtarget.partylock | Party bar click locks target | T | **on** | U | L | — | Left-clicking a party member's portrait on the party bar locks them as your target instead of opening a /tell prompt, so healers can hold focus on a tank without losing keyboard control. Locked party members stay locked even off-camera. Ctrl+click and right-click keep their stock actions. |
| tabtarget.objects | Include placeables and doors | T | off | U | L | — | Tab and clicks can also lock a lever, chest or door. |
| tabtarget.range | Maximum range | S | 5–80 m step 1 · 30 | U | L | — | Tab ignores anything farther from you than this. |
| tabtarget.tilt | Target within | S | 0–25 ° of the centre step 1 · 12 | A | L | — | The camera keeps your own tilt while the target sits within this many degrees of the middle of the view; past it it tilts just enough to bring it back. 0 always puts the target dead centre. |
| tabtarget.clearafter | Drop lock out of combat | S | 0–60 s step 1 · 5 | U | L | — | Seconds out of combat with no casts before the lock clears on its own, so the next encounter starts fresh. 0 keeps the lock until you clear it or the target leaves. |
| tabtarget.frame | Show target frame | T | on | U | L | — | Shows a movable frame with the locked target's portrait, name and condition while a target is locked. Drag it to move; click the close button to drop the lock. |
| tabtarget.framex | — | S | 0–16384 · 0 | H | L | — | Saved target frame X position (screen px). |
| tabtarget.framey | — | S | 0–16384 · 0 | H | L | — | Saved target frame Y position (screen px). |
| tabtarget.frameplaced | — | T | off | H | L | — | Whether the player has dragged the target frame from its default top-centre position. |

**Movement** — group `walk` (530). Master = the client step guard. Header: "The stock client
tests only where a walk starts, not each step along the server's path, which is how a character
ends up past a closed door." The refusal ledger is the diagnostic `Status`, not a panel line.

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|

**Hotkeys** — group `hotkeys` (540). `PanelStatus` = `Status` = "Approved on this server: F5,
Ctrl+Q …" / none.

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|
| hotkeys.enabled | Enable server hotkeys | T | on | U | L | — | Lets a server bind keys to its own actions, after you approve each one. Off, no key is sent and no approval is asked; keys reach the game only. |
| hotkeys.bind | Bind keys on this server… | B | — | U | — | — | Opens the server's own key-binding window. Greyed outside a server session (`KnobButton.Enabled`). |
| hotkeys.revoke | Revoke every approved key | B (confirm) | — | U | — | — | Forgets every key you approved on this server and tells the server to unbind them. Click again to confirm. |
| hotkeys.forget | Forget every server | B (confirm) | — | U | — | — | Wipes the approvals stored for every server you ever played on; the one you are on now is told to unbind too. Click again to confirm. |
| hotkeys.keydiag | — | T | off | C | L | — | key dispatch trace |
| hotkeys.consent | — | B | — | C | — | — | native consent-modal allocator probe |

Master off gates `Fire/Emit`, `Prompt` (an open modal is `Reset`) and capture; never the hooks
(`LiveMessage` is shared plumbing) and never the `CX_ENABLED` advertise. Inbound
`PresentToken`/`ArmSet` keep being consumed so re-enable is instant. *Forget every server* =
wipe every `[token=…]` section (no packet; #418's fail-closed rule) plus, in session, today's
Revoke-all. Both revoke rows confirm on a second click within 3 s. `MaxArmed` stays a const.

**Interact** — group `interact` (545), its own submenu beside Hotkeys. Kind K is a press-to-bind
key row: a press waits for a key or a thumb button, Backspace unbinds, a key in use warns first.

| key | label | kind | range · default | tier | eff | section | help |
|---|---|---|---|---|---|---|---|
| interact.enabled | Enable the Interact keys | T | on | U | L | — | One key acts on the nearest thing worth acting on: an exit, loot, an item, a door, someone to talk to or an activatable, as clicking it would. Off, every Interact key reaches the game. |
| interact.key | Interact | K | Unbound | U | L | Keys | Runs every rule below in order and acts on the first thing that qualifies. |
| interact.transitionkey | Transition | K | Unbound | U | L | Keys | Takes an area transition within 2m. |
| interact.lootkey | Loot | K | Unbound | U | L | Keys | Opens the nearest corpse or body bag within range. |
| interact.pickupkey | Pick up | K | Unbound | U | L | Keys | Picks up the nearest item on the ground within range. |
| interact.doorkey | Door | K | Unbound | U | L | Keys | Opens or closes the nearest door within range. |
| interact.talkkey | Talk | K | Unbound | U | L | Keys | Talks to the nearest friendly or neutral creature within range. |
| interact.activatablekey | Activatable | K | Unbound | U | L | Keys | Activates the nearest usable placeable within range. |
| interact.transition | Area transitions | T | on | U | L | The Interact key runs | An exit within 2m comes before everything else. |
| interact.loot | Loot | T | on | U | L | The Interact key runs | A corpse or body bag you can loot, within range. |
| interact.pickup | Pick up | T | on | U | L | The Interact key runs | An item on the ground, within range. |
| interact.door | Doors | T | on | U | L | The Interact key runs | A door to open or close, within range. |
| interact.talk | Talk | T | on | U | L | The Interact key runs | A friendly or neutral creature outside your party, within range. |
| interact.activatable | Activatables | T | on | U | L | The Interact key runs | A usable, unlocked, untrapped placeable, within range. |
| interact.range | Range | S | 0–10 m step 0.5 · 10 | U | L | The Interact key runs | How far Interact and its single-rule keys reach, except Transition (always 2m). |
| interact.cycle | Cycle through nearby targets | T | off | A | L | The Interact key runs | Skips objects you already interacted with so repeated presses move through nearby loot or placeables. Off, always acts on the nearest qualifying target. |
| interact.feedbacktext | Show a line | T | on | U | L | When nothing qualifies | A short line at the top of the screen says why nothing happened. |
| interact.feedbacksound | Play a sound | T | on | U | L | When nothing qualifies | A quiet sound plays. |
| interact.sound | Sound | X | gui_nowalk | U | L | When nothing qualifies | The sound's resref. The default is the one the game plays when it refuses a move. The row shows only while `interact.feedbacksound` is on (`Knob.ShowIf`); chat reaches it either way. |

### 4.6 Quality presets

`quality.preset` ladders the eight area dropdowns, and every real knob ladders on its area
(§1 `Ladder`). High is the shipped default, so `cx.cfg` holds only what the player moved off
the preset. Rungs, low / medium / high / ultra:

**quality.shadows** → `shadow.dist` 60 / 90 / 120 / 200 m · `shadow.size` 512 / 1024 / 2048 /
4096 · `shadow.cascades` 2 / 3 / 4 / 4 · `shadow.cubes` 8 / 16 / 32 / 48 · `shadow.cubesize`
128 / 256 / 512 / 1024 · `shadow.cubedist` 15 / 20 / 30 / 50 m · `shadow.soft` 0 / 2 / 4 / 6 ·
`shadow.sunangle` 0 / 0 / 0.53 / 0.53 deg · `shadow.search` 4 / 8 / 8 / 16.

**quality.lighting** → `light.binreach` 0.5 / 0.6 / 0.65 / 1 · `light.bincap` 16 / 24 / 0 / 0
(0 = no cap) · `light.relevance` 0.03 / 0.02 / 0.01 / 0.005 · `light.floor` 0.001 / 0.0005 /
0.0003 / 0.0003 · `light.fardist` 70 / 95 / 120 / 200 m.

**quality.reflections** → `light.probe` off / on / on / on · `light.probesize` 64 / 64 / 64 /
256 · `light.ssr` off / on / on / on · `light.ssrdetail` quarter / quarter / half / half ·
`light.ssrplanarres` eighth / eighth / eighth /
quarter.

**quality.ao** → `ao.radius` 0.5 / 0.6 / 0.6 / 0.8 m · `ao.dirs` 1 / 1 / 1 / 2 · `ao.steps`
2 / 2 / 3 / 4 · `ao.maxpx` 48 / 64 / 130 / 130 px.

**quality.detail** → `lod.px1` 900 / 700 / 550 / 360 px · `lod.px2` 420 / 320 / 240 / 140 px ·
`lod.smallpx` 6 / 4.5 / 3.5 / 1.5 px · `lod.hloddist` 60 / 75 / 90 / 130 m ·
`alloy.lod` 2 / 1.5 / 1 / 0.5 px.

**quality.grass** → `grass.density` 0.75 / 1.25 / 2 / 3 · `grass.bladedensity` 3 / 5 / 8 / 12 ·
`grass.lod` 15 / 25 / 40 / 60 m · `grass.bladelod` 8 / 14 / 18 / 28 m · `grass.shade` 15 / 25 /
40 / 60 m · `grass.vlight` on / on / on / off · `grass.maxpatches` 64 / 96 / 128 / 224.

**quality.weather** → `weather.density` 0.5 / 0.8 / 1 / 1.5 ·
`weather.count` 60000 / 120000 / 200000 / 280000 · `weather.impacts` 0 / 0.35 / 0.6 / 1 ·
`weather.splash` 0 / 1 / 1 / 1 · `weather.edgetaps` 3 / 5 / 8 / 12 · `weather.snowsteps` 4 / 6 /
10 / 16 · `weather.mapres` 1.5 / 2 / 3 / 4 texels/m · `weather.mapcadence` 8 / 6 / 4 / 2 frames
· `weather.filmlights` off / on / on / on.

**quality.effects** → `particles.soft` off / on / on / on · `particles.lit` off / on / on / on ·
`particles.footduststrength` 0 / 0.45 / 0.7 / 1 ·
`particles.shadows` off / off / on / on · `effects.halos` 0 / 1 / 1 / 1 · `air.quality` low / low / medium /
high.

The Low/Medium/Ultra rungs are reasoned from the perf notes and owe an `/alloy bench` pass on
real hardware (ADR 0030).

### 4.7 Commands without a row

Every group keeps its generated `/<group>` command whether or not it has a submenu, so a
ChatOnly-only group is reached exactly as a panel group is: `/water`, `/emitsim`, `/view`,
`/models`, `/mdl`, `/dbtiles`, `/knobs`. `/settings` is exempt from `general.commands`;
everything else is gated by it.

## 5. Feature disable verdicts

A master is a row only where a player has a reason to turn the feature off (ADR 0030 §1). After
CX-111 there is no engine renderer behind Alloy, so the renderer-side masters are ChatOnly: off
is not "the stock one draws", it is "nothing draws". The caveat is what the build must do for
"off" to be what the help says.

| Feature | Master | Tier · effect | What off must do |
|---|---|---|---|
| Alloy | alloy.enabled | U · restart | `AlloyGate` is frozen at boot; off = never install, the game's own renderer draws the world. Exposed in `Graphics » Renderer & Quality` and on the always-visible sidebar Alloy card; turning it off dims Alloy-required rows and leaves every stock-compatible setting usable. |
| Shadows | shadow.enabled | C · restart | caster pool + cascades are boot allocations; off = no surface takes a CX shadow. |
| Water | water.enabled | C · live | off draws no water at all: there is no stock water pass behind it. |
| Particles | particles.enabled | C · live | off draws no particles at all. |
| Particle simulation | emitsim.enabled | C · live | off steps nothing: every particle freezes. Parented on `particles.enabled`. |
| World impulses | impulses.enabled | U · live | off clears and halts global shockwaves and wakes across grass, cloth, water, particles, weather, fog, and air. |
| Cloaks and hair | dangly.enabled | C · live | off leaves the parts rigid; nothing else sways them. |
| Baked lighting | lightmap.enabled | C · live | off is the live light loop (the four DB-mode edges, ADR 0028, still own the tables). |
| Model detail | lod.enabled | C · live | off draws every model at full detail at every distance. |
| Fog | fog.enabled | U · live | every dial reads 0 and the area author's flat fog colour draws. |
| Volumetric fog | vfog.enabled | U · live | off (the default): no volume is built or bound and the `fog` group draws the fog; its textures are freed. Server-holdable. |
| Grass | grass.enabled | U · live | off draws no grass; the game's own Grass option gates both ways. |
| Weather | weather.enabled | U · live | `MasterChanged` hands precipitation back: the game's own rain and snow sheets fall. |
| Procedural animations | anim.enabled | U · live | every `anim.*` correction reads off; the engine's animation plays untouched. |
| Chat | chat.enabled | U · **restart** | `ChatService.Initialize` returns before any install; the hotkey observer's vanilla-focus path keys on `!chat.enabled`. Off = the stock chat window untouched. |
| Chat shortcuts | snippets.enabled | U · live | parented on `chat.enabled`. |
| Dialog | dialog.enabled | U · live | ownership flips per node at `ShowDialogEntry` (engine no-ops replies on null `+0x70`); the other hooks follow; forward while the engine panel is open; 4 trampolines kept. |
| Inventory | inventory.enabled | U · live | off (the default) leaves the stock panel; `MasterChanged` closes the CX window. |
| Map | map.enabled | U · live | off (the default) leaves `CPanelAreaMap` untouched and hides the CX map and HUD minimap; `MasterChanged` closes the CX map, pin editor, and context menu (or closes the stock area map on the on edge). |
| Nameplates | nameplate.enabled | U · live | restore the engine bubble mode via the `_pendingMode` shape, forward the real mode while off, stop the `+0x14c` clear, `Suppressing` is live (combat text reads it). |
| Combat text | combattext.enabled | U · live | `!V` forwards to the stock floating text; needs nameplates, which anchor it. |
| Quickbar | quickbar.enabled | U · live | keep replacing `Reposition` with the stock centre formula. |
| Compass, FPS overlay | quickbar.compass, fps.enabled | U · live | already. `ServerPing` thread never stops. |
| Radial menu | radial.enabled | U · live | off = the stock radial menu; the `p<N>` layout bag is untouched. |
| NUI fixes | nui.enabled | U · live | off = the stock client's own widget, solve and scrollbar behaviour. |
| Sound | sound.enabled | U · live | `SoundService.Master` hands every voice back to the engine's OpenAL path. |
| Camera modes | `<mode>.enabled` | U · live | ninth `Gate` value; restore `_fovFirst`. |
| Mouse-look | `<mode>.mouselook` | U · live | `Release()` on the off edge; per mode, not a group. |
| Tab-target | tabtarget.enabled | U · live | off (the default) = stock Tab and clicks; the lock and a pending preview cast drop on the off edge. |
| Hotkeys | hotkeys.enabled | U · live | gate the actions, never the hooks or the advertise. |
| Interact | interact.enabled | U · live | off = every Interact key reaches the game; no line, no sound. |
| Engine CPU accelerations | perf.enabled | U · restart | `EnginePerfService.Initialize` returns before installing any perf hooks; stock engine paths run untouched. |
| General, About, Preset, Lights, Ambient occlusion, Effects, Image, Free camera | none | — | the header says why. |

Framework facts: the window registry is immutable after frame 1, so every live hide is a
content early-return, never an Unregister.

## 6. Primitives to build

| Primitive | Where | Notes |
|---|---|---|
| Scrollable column | `CX.Ui` | three per panel; also the dropdown list and #572's tab editor |
| Dropdown | `CX.Ui` | replaces `SetKind.Cycle`; list scrolls; `layout:` knobs use it by construction |
| Tooltip | `CX.Ui` | Advanced rows with help (the chat window's panel wraps help under the label since CX-683) |
| Section header, greyed row, off-default dot, restart badge, warning strip, Advanced disclosure | panel | per the prototype |
| Boxed master row | panel | |
| Status line, link row | panel | knob-less elements |
| Two-click confirm | panel | revoke rows, 3 s |
| Main-menu gear | `UiHostService` | glyph-atlas sprite (#425); yield exemption; `SyncUiScale` guard lifted |
| `HandleEnter` chain | `CommandRegistry` | Linux name symbol; Windows `At` row (`tools/abi/check-win-symbols.py`) |
| `KnobGroup` / `Knob<T>` / registry walk / debounced writer | `CX.Framework` | |

## 7. Build order

Each step ships on its own and leaves the client working.

1. **Registry + file.** `Knob<T>`, `KnobGroup`, binding from `Settings.Load`, the debounced
   writer, the generated `/<group>` handlers, `/knobs` as a walk, the command gate. Migrate one
   group end to end (Grass) to prove the shape; SelfCheck for the constraints.
2. **Migrate every group.** Graphics (`*Keys` → knob tables; the three `PassLifecycle` slots
   go), Camera (`CameraConfig` → six groups; `cx-camera.cfg` writer dies), UI (per-feature cfgs
   die; `ui.font` replaces chat's `font`), General + Hotkeys. Delete as you go (§8).
   `lockchat` dies here; `chat.enabled` arrives with the `HandleEnter` chain.
3. **Primitives:** scrollable column, dropdown, tooltip. Dropdown replaces the cycle button in
   chat's per-window panel too.
4. **The panel:** window, three columns, row kinds, master/parent/Advanced/reset/markers,
   `/settings` door, panel face. Delete the three per-feature panels and gears.
5. **The gear:** the three live checks, the yield exemption, the sprite, the anchor.
6. **Docs:** DESIGN.md "Tuning knobs" (already points here), `docs/agents`, `/knobs` mention in
   README if any.

## 8. Deleted

- Names: `/vanilla`, `/draw`, `/probe`, `/halos`, `/sky`, `/beams`, `/framedump`, `/dumpshaders`,
  `/camera` and its subcommands and multi-arg forms, `/post scale`, `/post aotemporal`, `/qbar`,
  `/np`, `/ct`, `/nw`, `/cw`, Quickbar's `/settings`, Nameplate's `settings` subcommand,
  `/keydiag` as a separate name, `lockchat`.
- Code: `PassLifecycle.Tune/Describe/Reset` + the `*Keys` constants, `RenderCommands.Tune`,
  `CameraConfig.ToText/Parse` + `Set` switches, `SetKind.Cycle`, the global half of `SetAct`,
  `DialogSettings`, `NameplateSettings`, `QuickbarSettings` and their gears, the nuklear hotkey
  manager + the Options-panel "Hotkeys" button + their `SymbolMap` rows, `GameGate.Locked` /
  `OwnsFramePresent` and every `lockchat` branch (UiHostService, UiInputService, ChatService,
  FramePump, AlloyGate, CasterPass, AlloyRenderer, Quickbar, Notice, HotkeyInputService),
  `ConfigFile.Load/Save/Baseline`, every `cx-<feature>.cfg` writer, nameplate `mode`, the FOV
  magic zero.
- Files: `cx-camera.cfg`, `cx-chat.cfg`, `cx-combattext.cfg`, `cx-dialog.cfg`,
  `cx-nameplate.cfg`, `cx-quickbar.cfg`, `cx-ui.cfg`. `cx-hotkeys.cfg` shrinks to tokens.
- Boot/live twins collapsed into one knob: `halos`/`halosize` (`halogain` is gone -- `effects.halos`
  IS the brightness), `probe`,
  `renderscale`, `shadows` (+ the feed's `_enabled`), `partbatch`, `partsamp`, `keydiag`,
  the four `mouselook*` boot keys.

## 9. Not in this spec

Installing a release (CX only tells the player one is out), chat's tab editor (#572), Path A-lite
(#571), the hotkey binding UI (#422, server-side), colour picker redesign, resizable panel /
remembered geometry, migration of `cx-*.cfg`.
