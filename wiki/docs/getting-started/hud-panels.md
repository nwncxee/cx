# Action Queue & Effects List

!!! info "Good to know first"
    Both panels are **off by default**. Each has its own page under **`/settings` → Interface**: **Action Queue → Enable CX action queue** (`actionqueue.enabled`) and **Effects List → Enable CX effects panel** (`activeeffects.enabled`). Each one works on its own.

The game's action queue and effect icons tell you very little. The queue is a row of small icons with no names, and the effect icons give no name, no time and no hint of when they run out, apart from a flash near the end. The client knows more than that, so CX shows it:

1. **Action queue**: what your character is doing and what comes next, by name, with the spell, the target, how far away the target is, how long each action has waited or run, and how long the same kind of action took before.
2. **Effects list**: every effect on you, by name, how long it has been on you, whether it is about to run out, and roughly how long it has left once CX has seen the same effect run out before.

While a CX panel is drawing, the game's own one is hidden. If the CX panel stops for any reason, the game's own comes back within a second.

## Where the panels sit

With **Window layout** set to **Like the game** (**Interface** > **Windows & HUD**, and what the **Recommended** setup uses), the panels are where the game has its own until you move them: the action queue at the top left, the effects beside your portrait.

With **CX's own** layout, both panels sit in the middle of the screen until you move them: the action queue just above the centre and the effects list just below it, so they never overlap. If a panel's default spot would cover the chat window's starting place (on a small screen such as 1280x720), it steps sideways just past the chat window. Drag the strip of dots above a panel to move it; it snaps to screen edges and to other CX windows. A panel dropped at the top of the screen sits flush against the edge, with its strip underneath instead. **Lock position** in a panel's right-click menu hides the strip and keeps the panel where it is. **Reset position** in a panel's settings (or `/actionqueue resetpos`, `/activeeffects resetpos`) puts it back there.

Once moved, a panel keeps its distance to a screen point when the game window changes size, measured to the corner it grows from (where its first action or effect sits). **Anchor point** (Advanced) picks that point. On **Auto**, the default, it is the nearest corner, edge middle or the centre each time you drop the panel, so one dropped at the bottom right stays at the bottom right on a bigger screen and one in the middle stays in the middle. Picking a point pins the panel where it stands, measured from that point instead, even one you never moved. Left on **Auto**, a panel you never moved keeps its first place on any screen.

## Where the numbers come from

Neither the game nor the server tells the client how long an action or an effect lasts. CX does not guess or ship a table of durations. It watches what happens this session and learns from it:

- When an action of a given kind finishes, CX records how long it ran. The next action of the same kind then shows an estimate.
- When an effect runs out, CX records how long it was on you. If the game flashed it before it ended, CX also records how long before the end the flash started. The next time the same effect is on you, either one gives an estimate.

Two marks tell you how far to trust a number:

- **~** means an estimate rather than a measurement. It draws in a different colour, and the tooltip shows what it is based on: how many times CX has seen it, and the shortest and longest. **~4.2s left** reads as "about 4.2 seconds left, going by what CX saw before".
- **>=** means "at least this long". An effect that was already on you when you logged in or when the panel started has an unknown start, so CX can only say how long it has seen it. CX does not learn a lifetime from such an effect.

The tooltips hold only the data; these two marks are explained here and nowhere else.

What CX has learned lasts until you quit the game. **Forget learned timings** in either panel's right-click menu or settings drops it at once.

## Preview

Both panels have a **Preview** (in the panel's settings, at the top of Display, and in its right-click menu). It plays a made-up queue or set of effects on a loop, so you can try display modes, animations and overflow settings without waiting for the real thing. A **Preview** tag sits above the panel while it runs, or under a panel at the top of the screen.

- The rows are real entries from the game's own tables: actions from `actions.2da` and spells from the spell table for the queue, icons from `effecticons.2da` for the effects list. If CX finds no usable rows it says so and the preview stays off.
- The preview shows even when there is nothing real to show, and replaces the real rows while it runs.
- Hover, tooltips, the right-click menu, scrolling and paging all work. Clicks send nothing: cancelling a previewed action or clicking a previewed effect only animates.
- It is for this session only. It is never saved, no server can hold it, and it turns itself off when you leave the game.
- From chat: `/actionqueue preview 1` and `/activeeffects preview 1` (and `0` to stop).

## Animation

Each panel has an **Animation** section and an **Animation** submenu in its right-click menu:

| Style | What rows do when they come and go |
| --- | --- |
| **None** | Appear and vanish at once. |
| **Fade** | Fade in and out. |
| **Slide** | Slide in along the way the panel grows, and out the same way. |
| **Pop** (default) | Scale up from small, with a slight overshoot, and shrink away. |
| **Slide + Fade** | Both. |

**Entrance length**, **Exit length** and **Slide and scroll length** (Advanced) set how long each takes. The last one also sets how long rows take to move to a new place and how long a scroll or page turn takes. The interface motion setting (`ui.motion`) scales all of them, and **Off** there stops every animation. The effects list also has **Expiring pulse**: how fast the glow on an effect the game is flashing beats, or **0** to hold it steady.

## Wrapping and overflow

Each panel decides how many rows go on a line and what happens when there are more than fit:

- **Actions per line** / **Effects per line**: how many rows sit on one line before a new line starts. **0** keeps one line.
- **Actions shown** / **Effects shown**: how many are in view at once, counted one by one in every display and overflow mode. With 8 effects per line and 4 shown you get one line of 4; with 4 per line and 6 shown, a line of 4 and a line of 2. **0** shows as many as fit. The setting hides under **Grow**, which has no limit but the screen, and in **Ticker**, which shows one.
- **When there are too many**:

| Mode | What happens to rows past the limit |
| --- | --- |
| **Grow** | Every row is shown, wrapping into new lines, and the panel grows until the screen is full. Then the rest are counted, as in **Count**. |
| **Fade + scroll** | A fixed window over the rows. The mouse wheel scrolls it while the pointer is over the panel (and only then, so the camera keeps the wheel elsewhere). The edge row with more beyond it fades out. Rows sliding in or out are cut off at the window's edge. |
| **Pages** | A page at a time, with a **2/3** indicator in a strip of its own under the rows (over them when the panel grows up), as wide as the panel. Click its left or right half, or turn the wheel over the panel, to change page. Rows slide to the new page and are cut off at the window's edge while they move. |
| **Count** | The first rows, then a **+N** badge for the rest, at the start of a strip under the rows (over them when the panel grows up). |

How the modes meet the display modes:

- **Icon strip** and **List** (queue), and **Icons** (effects), wrap and scroll a line or a row at a time as described above.
- In the effects list's **List**, **Bars** and **Text** modes, lines become columns side by side: **Effects per line** is how tall a column is.
- **Focus** ignores the per-line setting and lays the queue out on one line.
- **Ticker** shows one action. **Fade + scroll** and **Pages** step through the rest one at a time; **Grow** and **Count** show a **+N** count of what is queued after it, under the line.

### Fitting the screen

A panel never runs off the screen or under the quickbar. When its rows would, it shows as many as fit and treats the rest the way **When there are too many** says, so a **Fade + scroll** window or a page holds fewer rows, and **Count** and **Grow** count more. The page indicator and the **+N** badge always fit too. In the queue's **List**, finished actions are the first to go. Only the screen edge and the quickbar count, and with a loose CX quickbar every row of it counts: other parts of the game's interface, such as the minimap or the party bar, do not.

The panel never moves to make room. It stays where you put it (or in the middle until you move it), and holds fewer rows when there is less room.

The action queue counts (**Count**) by default and the effects list grows (**Grow**). The right-click menu's **When there are too many** submenu switches between them.

## Action queue

### Display modes

| Mode | What it shows |
| --- | --- |
| **Icon strip** | A row of icons, all the same size, with a ring in the theme's accent colour around the current action. |
| **List** | One line per action: icon, name, target, distance and timing. Finished actions stay underneath, faded, for a while. They hide while the queue scrolls or pages, so the list keeps one place. |
| **Focus** | The current action large, with a progress bar once an estimate exists; the queue small beside it. |
| **Ticker** | One line of text for the current action. |

**Grow toward** (Right, Left, Down or Up) sets which way the queue extends from the current action. Both panels grow right until you pick another way. A wrapped line starts again at the side the panel grows from. List and Ticker run down (Right, Down) or up (Left, Up).

### What each action shows

- Its **name**, and the **spell** when it is a cast.
- Its **target**, and how far away the target is, updated live. A target that has gone shows **(gone)**.
- **Waiting time** before it starts, then **running time** once it does.
- With an estimate: the time left as **~4.2s**, and a progress bar or ring. An action running longer than ever before shows how far over it is, as **+1.3s**, in a warning colour.
- A **special attack** gets its own mark.
- An action you asked to cancel shows **cancel** until the server drops it.
- In List mode, a finished action shows why it left: **done**, **cancelled**, **cleared** (the whole queue went at once) or **dropped** (it went without starting).

The tooltip lists the action, spell, target and distance, how long it has waited and run, and the estimate with the number of runs and the shortest and longest.

### Mouse

- **Left-click** an action to cancel it.
- **Right-click** an action for **Cancel this**, **Cancel everything after this** and **Cancel all**.
- **Right-click** anywhere on the panel for **Display mode**, **Direction**, **Animation**, **When there are too many**, **Preview**, **Lock position**, **Forget learned timings** and **Open settings**.
- **Mouse wheel** over the panel scrolls or turns pages in **Fade + scroll** and **Pages**.
- **Drag** the strip above the panel to move it. **Lock position** hides the strip.

The space between icons does not take clicks: a click there goes to the game.

## Effects list

### Display modes

| Mode | What it shows |
| --- | --- |
| **Icons** | A grid of effect icons, wrapping after **Effects per line**. |
| **List** | Icon, name and time on one line per effect. |
| **Bars** | A line per effect with a bar for the estimated time left. |
| **Text** | Names and times only, in compact lines. |

**Order** sets how effects are sorted: **Oldest first**, **Newest first**, **By name**, or **Expiring first** (least estimated time left first, then flashing ones).

### What each effect shows

- Its **name**, from the game's own effect list, so effects a server adds show their own names.
- **How long it has been on you**, or **>=** and the time since CX first saw it when the start is unknown.
- That it is **expiring** when the game flashes it, and for how long it has been flashing.
- With an estimate: **~** and the time left, and a bar in Bars mode.
- How many times it was **refreshed** (recast before it ran out), shown as **x1** after the first recast, **x2** after the second, and so on.
- An effect that ran out stays, faded, for **Keep expired effects** (2 seconds by default) so you notice it went.

### Mouse

- **Left-click** an effect to do what clicking the game's own icon does. The click goes to the server, which decides what happens.
- **Right-click** an effect for **Send click to server** and **Hide this effect** (not in the preview).
- **Right-click** anywhere on the panel for **Display mode**, **Order**, **Direction**, **Animation**, **When there are too many**, **Preview**, **Show all hidden effects**, **Forget learned timings**, **Lock position** and **Open settings**.
- **Mouse wheel** over the panel scrolls or turns pages in **Fade + scroll** and **Pages**.

Hidden effects are left out of the panel; a line at the bottom says how many are hidden right now. The list lives in **Hidden effect icons** (`activeeffects.hidden`), as row numbers from the game's effect icon table. Turn on **Show raw ids** to see each effect's number in its tooltip.

## Keys and commands

Each panel has a **Show or hide key** (`actionqueue.key`, `activeeffects.key`). It hides the panel for this session and brings the game's own back; press it again to show the CX panel. **Esc** closes a panel's open menu.

Chat commands (need `general.commands`):

- `/actionqueue` prints the action queue's settings. `/actionqueue <setting> <value>` sets one, for example `/actionqueue mode focus`, `/actionqueue overflow pages` or `/actionqueue preview 1`. `/actionqueue resetpos` puts the panel back in the middle, `/actionqueue forget` forgets learned durations, and `/actionqueue reset` restores every default.
- `/activeeffects` does the same for the effects list: for example `/activeeffects mode bars`, `/activeeffects sort expiring first`, `/activeeffects preview 1`, `/activeeffects resetpos` and `/activeeffects forget`. The right-click menu's **Show all hidden effects** empties the hidden list.

The show or hide key has no chat form; bind it under the panel's settings.

## Servers

A server can hold any of these settings for a session, as it can other Interface settings (see [Holdable Settings](../server/holdable-settings.md)), except **Preview**, which is yours alone and never saved. Saved window positions stay yours.

## Settings reference (`actionqueue.*`)

| Key | Label | Default | What it does |
| --- | --- | --- | --- |
| `actionqueue.enabled` | Enable CX action queue | `off` | Replaces the game's action queue with the CX panel. |
| `actionqueue.preview` | Preview | `off` (this session only) | Plays a made-up queue on a loop. |
| `actionqueue.mode` | Display | `Icon strip` (`Icon strip` / `List` / `Focus` / `Ticker`) | How the queue is drawn. |
| `actionqueue.direction` | Grow toward | `Right` (`Right` / `Left` / `Down` / `Up`) | Which way queued actions extend from the current one. |
| `actionqueue.size` | Icon size | `40 px` (`16`–`128`, step 2) | The current action's icon size before UI scale. |
| `actionqueue.backdrop` | Background | `Subtle` (`None` / `Subtle` / `Panel`) | What is drawn behind the icons and text. |
| `actionqueue.estimates` | Show time estimates | `on` | Shows learned estimates, marked ~. |
| `actionqueue.showids` | Show raw ids | `off` | Adds the action kind, spell row and target id to tooltips. |
| `actionqueue.wrap` | Actions per line | `0` (`0`–`32`, 0 = one line) | Actions before a new line starts, in Icon strip and List. |
| `actionqueue.max` | Actions shown | `10` (`0`–`64`, 0 = as many as fit) | How many queued actions are in view at once, counted one by one. Never more than fit on the screen. Hidden under Grow and in Ticker. |
| `actionqueue.overflow` | When there are too many | `Count` (`Grow` / `Fade + scroll` / `Pages` / `Count`) | What happens to actions past **Actions shown** or past what fits on the screen. Grow counts the rest once the screen is full. |
| `actionqueue.history` | Finished actions kept | `5` (`0`–`32`) | Finished actions that stay visible, faded, under the queue in List. Hidden while the queue scrolls or pages, and the first to go when the screen runs out of room. |
| `actionqueue.anim` | Animation | `Pop` (`None` / `Fade` / `Slide` / `Pop` / `Slide + Fade`) | How rows come and go. |
| `actionqueue.enterms` | Entrance length | `220 ms` (`0`–`2000`) | How long a new row takes to arrive. |
| `actionqueue.exitms` | Exit length | `320 ms` (`0`–`2000`) | How long a row takes to leave. |
| `actionqueue.slidems` | Slide and scroll length | `300 ms` (`0`–`2000`) | How long rows take to move, scroll or turn a page. |
| `actionqueue.font` / `typeface` / `weight` / `style` / `outline` | Text | as UI, thin outline | The panel's text style. Rows grow with the text. |
| `actionqueue.sounds` | Click sounds | `on` | Plays the interface click on cancel and menu picks. |
| `actionqueue.anchor` | Anchor point | `Auto` (`Auto` or one of the nine points) | The screen point a moved panel keeps its distance to when the game window resizes (Advanced). |
| `actionqueue.locked` | Lock position | `off` | Keeps the panel in place and hides the drag strip. |
| `actionqueue.abovenui` | Draw above NUI | `off` | Draws the panel over server NUI windows. |
| `actionqueue.key` | Show or hide key | unbound | Hides or shows the panel for this session. |
| `actionqueue.hidestock` | Hide the game's action queue | `on` | Hides the game's own queue while the CX panel draws. |

## Settings reference (`activeeffects.*`)

| Key | Label | Default | What it does |
| --- | --- | --- | --- |
| `activeeffects.enabled` | Enable CX effects panel | `off` | Replaces the game's effect icons with the CX panel. |
| `activeeffects.preview` | Preview | `off` (this session only) | Plays a made-up set of effects on a loop. |
| `activeeffects.mode` | Display | `Icons` (`Icons` / `List` / `Bars` / `Text`) | How effects are drawn. |
| `activeeffects.sort` | Order | `Oldest first` (`Oldest first` / `Newest first` / `By name` / `Expiring first`) | How effects are sorted. |
| `activeeffects.direction` | Grow toward | `Right` (`Right` / `Left` / `Down` / `Up`) | Which way the panel grows from its corner. |
| `activeeffects.size` | Icon size | `40 px` (`16`–`128`, step 2) | Each icon's size before UI scale. |
| `activeeffects.backdrop` | Background | `Subtle` (`None` / `Subtle` / `Panel`) | What is drawn behind the icons and text. |
| `activeeffects.estimates` | Show time estimates | `on` | Shows learned estimates, marked ~. |
| `activeeffects.showids` | Show raw ids | `off` | Adds each effect's icon table row to its tooltip. |
| `activeeffects.wrap` | Effects per line | `8` (`0`–`32`, 0 = one line) | Effects before a new line (Icons) or column (List, Bars, Text) starts. |
| `activeeffects.max` | Effects shown | `0` (`0`–`64`, 0 = as many as fit) | How many effects are in view at once, counted one by one. Never more than fit on the screen. Hidden under Grow. |
| `activeeffects.overflow` | When there are too many | `Grow` (`Grow` / `Fade + scroll` / `Pages` / `Count`) | What happens to effects past **Effects shown** or past what fits on the screen. Grow counts the rest once the screen is full. |
| `activeeffects.anim` | Animation | `Pop` (`None` / `Fade` / `Slide` / `Pop` / `Slide + Fade`) | How rows come and go. |
| `activeeffects.enterms` | Entrance length | `260 ms` (`0`–`2000`) | How long a new row takes to arrive. |
| `activeeffects.exitms` | Exit length | `300 ms` (`0`–`2000`) | How long a row takes to leave. |
| `activeeffects.slidems` | Slide and scroll length | `350 ms` (`0`–`2000`) | How long rows take to move, scroll or turn a page. |
| `activeeffects.pulsems` | Expiring pulse | `900 ms` (`0`–`3000`, 0 = steady) | How long one beat of the glow on a flashing effect takes. |
| `activeeffects.font` / `typeface` / `weight` / `style` / `outline` | Text | as UI, thin outline | The panel's text style. Rows grow with the text. |
| `activeeffects.sounds` | Click sounds | `on` | Plays the interface click on clicks and menu picks. |
| `activeeffects.anchor` | Anchor point | `Auto` (`Auto` or one of the nine points) | The screen point a moved panel keeps its distance to when the game window resizes (Advanced). |
| `activeeffects.locked` | Lock position | `off` | Keeps the panel in place and hides the drag strip. |
| `activeeffects.abovenui` | Draw above NUI | `off` | Draws the panel over server NUI windows. |
| `activeeffects.key` | Show or hide key | unbound | Hides or shows the panel for this session. |
| `activeeffects.linger` | Keep expired effects | `2000 ms` (`0`–`10000`) | How long an effect that ran out stays, faded. |
| `activeeffects.hidden` | Hidden effect icons | empty | Effect icon row numbers left out of the panel. |
| `activeeffects.hidestock` | Hide the game's effect icons | `on` | Hides the game's own icons while the CX panel draws. |
