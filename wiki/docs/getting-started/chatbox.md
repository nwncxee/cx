# Chatbox

CX replaces the game's chat with its own. It starts out looking and working like the chat you know: the same place, size, frame, font and input line. Everything it adds, such as tabs, filters and more windows, stays out of sight until you point at the top of the window.

If you already changed your CX chat windows, they stay as you left them. The game's look only replaces the old default, for people who never touched it.

## What works as in the game

- Drag the bar on top of the window to make it taller or shorter. Click the bar to fold the window down to it, and click again to open it.
- The mouse wheel and the arrows of the scrollbar move one line at a time. New messages scroll the window only while you are at the newest one.
- The window follows your GUI scale and resolution. It splits in two after the main menu's **Multiplayer** button and is one window after **New** or **Load**, as the game does it.
- Its height and the size of its letters come from the game's own settings, **Large Font** included.

Point at the top of the window and a header appears above the bar, with the tabs, a gear for the window's settings and a cross on the windows you can close. Drag the header to move the window, and the grip in its top corner to change the width.

## The input line

**Input line**, at the top of the main window's gear page, sets where you type:

| Choice | What you get |
| --- | --- |
| **Always, as the game's bar** | A line of its own across the screen, above the quickbar. This is the default. |
| **Always, under this window** | A line attached to the main chat window, which moves with it. |
| **Only while typing** | No line until you press **Enter**. Chat windows from an older CX keep this. |

Click the line, or press **Enter**, to start typing. The button at its left end shows the channel; click it to pick another. **Enter** sends the line and stops typing. Clicking anywhere else stops typing too, and leaves what you wrote in the line.

**Escape** also stops typing. Your text is kept, unless you turn off **Keep unsent drafts** (`chat.drafts`); then **Escape** clears it, as the game does.

The game's bar can be moved. Point at it and drag the handle at its right end, or drag the edge to make the bar narrower. **Put the input line back** on the gear page returns it to its place at full width.

## Going back to the game's layout

Two buttons on the gear page set up your chat the way the game does:

- **Use the game's layout** makes one window where the game has it.
- **Use the game's layout, split** makes two: talk on the left, combat and server messages on the right.

Both replace the chat windows you have now, so they ask for a second click.

**Look like the game's chat** changes only how one window looks. Turn it off to give that window CX's own frame and header, or turn it on for a window you placed yourself.

## Tabs and filters

The left side of the gear page lists the window's tabs, with an entry to add one. A tab shows the channels you turn on for it. **Filter** beside a channel narrows it further, to messages that contain, start with or end with a text of your choice.

**Copy this window** opens a second window with the same settings. **When a tell arrives** (`chat.tellopen`), under **`/settings` → Interface → Chat**, gives each player who writes to you a tab or a window of their own.

Every window has its own text size, typeface, outline, background and lock on its gear page. See [UI anchor points](settings.md#ui-anchor-points) for how windows keep their place when the resolution changes, and [Chat Logs](chat-logs.md) for reading old sessions.

To use the game's own chat, turn off **Enable CX chatbox** (`chat.enabled`) under **`/settings` → Interface → Chat**. If you turn it off or on during a game, the change takes effect when you are back at the main menu.
