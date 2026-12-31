# Chatbox

CX replaces the game's chat with its own. It starts out where the game has its chat in multiplayer: two windows at the bottom left, talk in the left one, combat and server messages in the right one, and the line you type in below them. The frame and the controls are CX's; the letters are the game's own font.

If you already changed your CX chat windows, they stay as you left them. The new layout only replaces the old default, for people who never touched it.

## The two windows

- Drag the bar on top of a window to make it taller or shorter. A window you resize this way stays in its place.
- Drag anywhere else on a window to move it. From then on it keeps the place you gave it.
- The windows follow your GUI scale and resolution, and move up when your quickbar needs the room.
- If you made the game's own chat taller, the matching CX window starts out that tall too.
- The mouse wheel moves a few lines at a time. New messages scroll a window only while you are at the newest one.
- Messages fade out after a minute. Scroll the window to bring them back, or turn **Animations** off on its gear page to keep them in sight.

Point at a window and a gear appears at its top right. It opens that window's settings.

## The input line

**Input line**, at the top of the main window's gear page, sets where you type:

| Choice | What you get |
| --- | --- |
| **Always, as a bar of its own** | A line under both chat windows. This is the default. |
| **Always, under this window** | A line attached to the main chat window, which moves with it. |
| **Only while typing** | No line until you press **Enter**. Chat windows from an older CX keep this. |

Click the line, or press **Enter**, to start typing. The button at its left end shows the channel; click it to pick another. **Enter** sends the line and stops typing. Clicking anywhere else stops typing too, and leaves what you wrote in the line.

**Escape** also stops typing. Your text is kept, unless you turn off **Keep unsent drafts** (`chat.drafts`); then **Escape** clears it, as the game does.

Until you move it, the bar is level with the game's compass. To move it, point at it and drag the handle at its right end. Drag the edge to change only its width. **Put the input line back** on the gear page returns it to its place at full width.

**Lock the input line**, below that choice, keeps the bar where it is and takes its handles away. It is separate from the windows' own locks.

## Back to the game's layout

Two buttons on the gear page put your chat where the game has it:

- **Use the game's layout, two windows** is the default described above.
- **Use the game's layout, one window** makes a single window with every message, as the game shows it in single player.

Both replace the chat windows you have now, so they ask for a second click. They only change where the windows are and what each one shows. The look stays CX's.

## Tabs and filters

The left side of the gear page lists the window's tabs, with an entry to add one. A tab shows the channels you turn on for it. **Filter** beside a channel narrows it further, to messages that contain, start with or end with a text of your choice.

Voice commands (**V**) count as **Talk**, because everyone near the speaker gets them. The game's own chat files them with tells.

**Copy this window** opens a second window with the same settings. **When a tell arrives** (`chat.tellopen`), under **`/settings` → Interface → Chat**, gives each player who writes to you a tab or a window of their own.

Every window has its own text size, typeface, outline, background and lock on its gear page. See [UI anchor points](settings.md#ui-anchor-points) for how windows keep their place when the resolution changes, and [Chat Logs](chat-logs.md) for reading old sessions.

To use the game's own chat, turn off **Enable CX chatbox** (`chat.enabled`) under **`/settings` → Interface → Chat**. If you turn it off or on during a game, the change takes effect when you are back at the main menu.
