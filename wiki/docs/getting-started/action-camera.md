# Action Camera

In action camera the mouse turns the view and a crosshair in the middle of the screen does the aiming, as in most third-person games. Each camera mode (Chase, Top-down, Driving) has its own switch for it.

Open `/settings` and go to **Camera**. On the page of the camera mode you play in, turn on **Enable CX camera for this mode** and the action camera below it. **Camera > Photo & Action > Action camera** has the settings on this page, and a key to switch the action camera on and off while you play. Hold the cursor key (Alt by default) to get the mouse cursor back for a moment.

## When the cursor comes back by itself

Some things need a cursor, so the action camera gives it back without a key and takes it again afterwards. Each of the three has a switch, and all three are on by default.

| Setting | The cursor is free |
| --- | --- |
| **While a window is open** (`actioncam.freeonwindow`) | while a conversation, the inventory, a shop, the character sheet, the journal, the spellbook, the map, an examine window or another window that Escape closes is up |
| **While choosing a target** (`actioncam.freeontarget`) | while a spell, feat or item waits for you to click a creature or a place |
| **While the game is paused** (`actioncam.freeonpause`) | until the game goes on |

The cursor appears where the crosshair was, so clicking at once picks what you were aiming at. If you close a window with a click, the camera waits until you let go of the button.

**Quickcast** counts from when you open it until you close it or lock its position. One that was already open when you started the game is treated as part of the HUD and leaves the camera alone.

Windows a server draws do not count, because many of them stay on screen all the time. Use the cursor key for those.

With **Quick with preview** as the cast mode, the camera keeps the mouse while you hold the key, since you aim that cast by looking.

## Hiding the crosshair

**Show crosshair** (`actioncam.crosshair`) hides the crosshair, the brackets around a target and the marks for your actions. Aiming works the same without them.

## Walls and floors

**Keep the camera out of** (`actioncam.keepclear`) is off by default. It has two steps:

- **The floor** stops the camera from sinking under the ground when you look up. It slides towards your character instead. Walls stay as they are, so the game's keyholing still works.
- **The floor and walls** also moves the camera closer when a wall stands between it and your character. It moves in at once, and back out slowly after the way has been clear for a moment.

Only the area's tiles and static placeables count. Creatures, weapons, doors and placeables a script can change never move the camera. Trees that are part of a tile do count.

If a server has switched camera collision off for you, this setting does nothing there.
