# Server NUI Primitives

!!! info "Good to know first"
    You only need to know that NWN:EE has a built-in **NUI** system for drawing custom interface windows. No code is required to follow this overview.

NUI is the window system Neverwinter Nights uses for custom menus, character sheets, journals, and inventories. A server describes a window in JSON and sends it to the client; the client draws it.

CX extends ordinary NUI windows with richer visual building blocks — without forcing you to replace NUI or install a server-side plugin. A server that sends no CX instructions gets stock NUI windows, and players on the stock client keep playing normally.

![A spell card in a Baldur's Gate 3 style window](../images/theme-bg3.webp)

## What's in the set

- **[Rich Tooltips (Cards)](rich-tooltips.md)** — Custom hover panels beside any NUI element, with tabs, gradients, icons, sections, footers, and side-by-side comparisons.
- **[Model Views & Paperdolls](model-views.md)** — Live, lit, animated 3D models inside any NUI image (`@model:<key>`): the player's paperdoll, any creature, item, or bare model, with optional drag-to-turn and scroll-to-zoom.
- **Item Icons** — `@item:<hex>` and `@look:<hex>` image names that draw an item's actual icon in its own colors.
- **The Held Image** — An image that follows the player's cursor while dragging or carrying an item between slots, with instant client-side pickup feedback (`held.pick.*`) before the server even replies.
- **Window Render Keys** — Per-window opacity, fade-in/fade-out, and hiding the stock frame and title bar (`nui.<id>.background=0`) so your window can bring its own custom skin.

Everything can be driven from plain **NWScript** by adding a `"cx"` member to the NUI JSON you already build, or sent as `key=value` policy lines from a server extension (Anvil / NWNX). See [Using CX From Your Server](using-from-your-server.md) for both paths and capability checks.

## The held image

Use `held.image` to show an icon under the pointer when a player picks something up in your UI, and clear it with `held.image=` when they put it down:

```text
held.image=iit_belt
held.size=160
held.opacity=1
```

- **Any image source works:** A texture resref (up to 16 characters), an `@item:` or `@look:` icon, or a live `@model:` view.
- **Instant response on high-latency servers:** Set `held.pick.<id>=<image>` on clickable elements so the cursor picks up a translucent preview the instant the player clicks, while waiting up to `held.confirm` ms for your server's confirmed `held.image`.
- **Automatic cleanup:** If the window where the hold started closes, CX drops the held image automatically so a lost message can never stick an icon to the player's cursor.

| Key | What it does | Default |
| --- | --- | --- |
| `held.image=<image>` | Shows `<image>` under the pointer. An empty value clears it. | none |
| `held.size=<px>` | Size per inventory cell that the art fills (`8`–`128`). | `32` |
| `held.opacity=<0-1>` | Opacity of a confirmed held image. | `0.9` |
| `held.dx`, `held.dy` | Pixel offset right and down from the pointer (`-256` to `256`). | `0` |
| `held.cursor=<id>` | Cursor ID from `cursors.2da` (`0`–`293`) shown while holding, or `none`. The default Use cursor (`25`) looks like the regular arrow; pick another ID (like `7` for Attack) if you want a visible cursor change. | `25` (Use) |
| `held.grace=<ms>` | How long a hold survives while no NUI window is drawing (`0`–`60000`; `0` never drops it). | `500` |
| `held.pick.<id>=<image>` | Shows `<image>` immediately when element `<id>` is pressed. Supports `<prefix>*` wildcards. | none |
| `held.confirm=<ms>` | How long an optimistic pick waits for your server's `held.image` (`50`–`10000`). | `1000` |
| `held.pickopacity=<0-1>` | Opacity while a pick is still waiting for server confirmation. | `0.55` |

## Window render keys

Window render keys target a window by the string ID you passed to `NuiCreate` (for example `"chr"` in `NuiCreate(oPC, jWin, "chr")`):

```text
nui.chr.background=0
```

![A window with the stock frame hidden, beside the same window with it](../images/window-background.webp)

`background=0` hides the stock title bar, border, and background fill so only your widgets and custom draw-list artwork appear. That's how the themed windows on [Rich Tooltips](rich-tooltips.md#theme-gallery) draw their own frames.

!!! note "Requires Alloy"
    Window render keys require Alloy to be active. Check `cx_cap_nuirender >= 1` before relying on them.

**How `background=0` differs from stock NUI flags:** Stock NUI's `transparent` and `border=false` leave the title bar visible whenever a window has a title, close button, or collapse button — and removing all three makes the window unmovable. `background=0` hides the title bar visually while **keeping the window draggable** along that top strip (and keeping the hidden close button's hit area if enabled), so you can paint your own header and close button cleanly over it.

| Key | What it does |
| --- | --- |
| `nui.<id>.opacity=<0-1>` | Sets overall opacity for the entire window. |
| `nui.<id>.background=<0-1>` | Controls visibility of the stock title bar, frame, and fill (`0` hides them). |
| `nui.<id>.fadein=<ms>` | Fades the window in from transparent when it opens. |
| `nui.<id>.fadeout=<ms>` | Fades the window out smoothly when it closes. |
| `nui.<id>.*=` | Clears all render keys for that window. |

## Session lifetime & testing

- **One-session lifetime:** Policy settings live only for the current session and reset cleanly on logout — they never overwrite the player's `cx.cfg`. Players with chat commands enabled can run `/policy` to inspect active holds and any rejected lines.
- **Prototype without a server:** CX's [live harness](https://github.com/nwncxee/cx/blob/main/docs/live-harness.md) (under *Showcases*) feeds policy files straight to a real client so you can design cards, themes, and paperdolls locally before writing a line of server code. Every screenshot in this section comes from one of those showcases.

For the exact wire format and limits, see the [UI policy contract](https://github.com/nwncxee/cx/blob/main/docs/ui-policy-contract.md).

Next: learn how to wire these into NWScript and keep vanilla clients happy in [Using CX From Your Server](using-from-your-server.md).
