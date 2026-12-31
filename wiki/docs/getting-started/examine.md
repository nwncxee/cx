# Examine Windows

Examining something opens a CX window instead of the game's own panel. This covers items, creatures, placeables, doors, traps, spells and feats. The text is what the server sent, line for line, with its colours.

The windows do not block the game. You can keep walking and fighting while they are open. One you open from the level-up panel, with the **?** on a feat or a spell, stands over that panel, and **Escape** closes it first.

The name stands at the top beside the picture. Lines that read `name: value`, such as an item's statistics and properties or the facts of a spell, are shown as a table. Only the layout is CX's: the words, their order and what you copy stay as sent.

## Several windows

Each examine opens its own window, up to four for creatures, objects, spells and feats. One more replaces the oldest. Set the number under **`/settings` → Interface → Examine** (`examine.max`), or turn **Several windows at once** off (`examine.multiple`) to go back to one.

Examining the same thing again updates the window that already shows it.

The **pin** in the title bar keeps a window. Escape skips it, and a new examine takes another window first.

## Comparing two items

Items open in at most two windows, side by side. While both are open, CX compares them:

- **Statistics** such as weight and base damage are compared where both items have them.
- **Properties** are compared as they are shown. An unidentified item compares by what you can see of it.

A line that differs has a coloured strip and a short note at the right:

| Note | Meaning |
| --- | --- |
| `+2`, `-5%` | This item's number minus the other's |
| `vs 2d6` | What the other item has instead |
| `only here` | The other item does not have this property |

Green is better and red is worse. CX uses them only where the line itself has a plus or minus sign, and an accent colour everywhere else. Hover over a line to read the other item's line in full.

A third item replaces the one you opened last, so the first stays open to compare with. Pin the second window to replace the first instead. Turn the comparison off with `examine.compare`.

## Copying text

- Drag over text to select it. Double-click takes a word, triple-click a line, and Shift+click extends the selection.
- **Ctrl+C** copies the selection. With nothing selected it copies the whole text of the window under the pointer.
- **Ctrl+A** selects everything in the window under the pointer.

With CX's examine windows off, the game's own examine, spell and feat panels take the same selection and **Ctrl+C** (`ui.textedit`). Selecting there needs the Alloy renderer. Without it, **Ctrl+C** copies the whole panel.

## Size and place

**Window scale** under **`/settings` → Interface → Examine** (`examine.size`, 0.75 to 3) makes the windows and everything in them larger or smaller. **Ctrl+mouse wheel** over a window does the same. The text size, typeface and outline are set on the same page.

At a scale of 1 a window has the size of the game's own examine panel, and longer text scrolls. The windows snap, follow the look you chose, and remember their place like every other CX window. **Reset positions** under **Interface → Examine** puts them all back.

To use the game's own panels, turn off **CX examine windows** (`examine.enabled`).
