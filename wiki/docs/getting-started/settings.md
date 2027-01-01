# Settings and First Tour

!!! info "Good to know first"
    Have CX installed and running. If you haven't set it up yet, start with [Install and Set Up](install.md).

Every CX feature is modular and controlled from one place. You can explore everything visually before touching a config file or typing a chat command.

## Opening settings

- **Main menu:** Click the **gear icon** in the lower-left corner.
- **In-game:** Type `/settings` in chat (or open the Options menu).

Most changes apply immediately; settings that need a client restart are clearly marked in the panel.

## Seeing a change while you make it

Many settings change something in the middle of the screen, right where the panel sits. Four things help you watch the change without closing the panel:

- **Hold Space to peek.** While the panel is open, hold the **Peek key** (`ui.peekkey`, Space by default) and the panel disappears; let go and it comes back as it was. It takes no clicks or keys while hidden. While you type in a field or a search box, the key types as usual. The bottom of the panel shows the key as a reminder. Rebind it under **Interface → Theme & fonts**.
- **See-through sliders.** While you drag a slider, everything but the title bar and that slider fades away, so the slider and the scene behind it stay in view. Turn it off with **See-through while dragging** (`ui.seethrough`). The fade follows `ui.motion`, and with motion off it is instant.
- **Collapse it.** The ▾ button in the title bar folds the panel down to its title. Folded, the panel takes no keys at all, Esc included, so you can play behind it and unfold it when you're done.
- **Move it once.** Drag the panel by its title bar and it opens there from then on. When the game window changes size it keeps its distance to the nearest corner, edge middle or centre, as other CX windows do ([UI anchor points](#ui-anchor-points)). **Reset settings panel position** (`ui.settingsrecentre`) puts it back in the middle.

## Moving the camera's anchor point

Under **Camera**, each camera mode has a **Sideways offset** (`chase.offsetx`) and a **Height offset** (`chase.offsety`), for a view over the shoulder. Top-down and Driving have their own (`topdown.*`, `driving.*`).

**Fit offset to character height** (`chase.offsetfit`, off by default) keeps that view the same on every character. CX measures how high your character's head stands, including any resizing the server applies, and raises or lowers the camera to match. When you switch from a dwarf to a minotaur, the camera moves up with the head, and nothing needs setting again. With it on, the height offset means what it says on a human: if you tuned yours on a much shorter or taller character, you may want to adjust it once. With it off, every character gets the same offset.

With both offsets at 0 the camera sits where the game puts it, and this setting does nothing.

## Choosing a font

**Interface → Theme & fonts → Typeface** (`ui.typeface`) sets the font of every CX window, and most windows have a Typeface row of their own. The list starts with `default`, then **Game chat font**, then the game's own fonts, then the fonts installed on your computer. A server's hak can add more while you play there.

- `default` is the font the game itself uses. In a window's own Typeface row it means the font you picked for all of them. Bold, light and italic text in `default` is drawn in DejaVu Sans, because the game's font has no such letters.
- **Game chat font** is what the game's own chat draws in: one font while the game's **Large Font** option is on, another while it is off.
- **DejaVu Sans** comes with CX, so it is always in the list. It is the font CX windows used before they moved to the game's own; pick it if you liked that look better.

The game's fonts include the classic bitmap ones: **Classic Dialog**, **Classic Dialog Small**, **Classic Dialog Medium**, **Classic Galahad** and **Classic Console**. These are small pictures of letters, drawn pixel for pixel, so they behave a little differently:

- They have one weight and no italic. **Default weight** and **Default style** do nothing to them.
- They grow in whole steps: normal size, then double, then triple. A small change to the text size or UI scale may not change them at all.
- Letters they don't have, such as Cyrillic, are drawn in the default font.

## Frame generation

**Frame generation** (`post.framegen`, off by default) adds an extra picture between every two the game draws, using AMD FSR 3.1. Motion looks smoother on a fast screen, and it works on any graphics card that runs Alloy, not only AMD's.

- **It works best from about 60 real frames per second.** The extra pictures are guesses made from the frames around them. The further apart those are, the more often a guess is wrong, and you see it as a shimmer around moving things.
- **It doesn't make the game respond faster.** To put a picture between two frames, CX has to finish the newer one first and then hold it back. In our tests that added about 15 ms between your input and the screen. NVIDIA Reflex and AMD Anti-Lag stay on to keep it down.
- **With vertical sync on, the game draws at most half your screen's refresh rate**, since every second refresh shows an extra picture. On a 60 Hz screen that means 30 real frames, so leave it off there, or turn vertical sync off.
- **It costs some graphics time and memory.** If your card is already at its limit, the real frame rate drops a little when you turn it on.

The FPS overlay shows both numbers, as in `72 FPS (FG: 144 FPS)`: first the frames the game draws, then what reaches your screen. Frame generation pauses by itself in menus, on loading screens and during movies.

## Cloak physics

**Cloak physics** (`dangly.cloak`, off by default, under **Cloth & hair physics**) lets cloaks hang and swing by their own weight. They trail behind a runner, swing in when you stop, follow a turn a moment late, and blow in the wind of the area. Without it, a cloak plays the fixed movements made for each animation.

- **Sitting, kneeling, lying and riding characters keep the game's movements**, and so do characters far from the camera.
- **Only cloaks with the full set of bones swing**, which is all of the game's own. Some community cloaks have fewer and stay as they are.
- **A cloak doesn't react to walls or to other characters.** In fast weapon swings an arm, a leg or a long weapon can still touch it.

## Area change effect

**Area change effect** (`ui.areaswap`, off by default) replaces the loading screen between two areas. The area you leave comes apart, and the one you enter builds up in its place once what is around you is there ([While an area loads](#while-an-area-loads)). The picture keeps moving while the game is busy loading.

| Style | What you see |
| --- | --- |
| **Off** | The game's own loading screen. |
| **Mist** | The old area breaks into flakes that drift off into mist, and the new one gathers out of it. |
| **Tiles** | Both areas come apart and go up slab by slab, over a floor of light. |
| **Sketch** | The old area turns into a drawing on paper. The new one is drawn, then coloured. |
| **Embers** | The old area burns away and the new one burns through the ash. |
| **Fade** | A plain fade out and back in. Nothing moves across the screen. |
| **Just load** | Your last view stays still, a little darker, with a thin progress line, until the new area is there. |

If moving pictures make you feel ill, pick **Just load**. A server can choose a style for you or draw one of its own, but once you have picked Just load yourself, neither changes what you see.

Server owners: `ui.areaswap` can be held like other settings, by number (`0` Off to `6` Just load), and a `cx_areachange.shd` in your hak or NWSync replaces the look. See [the area change](https://github.com/nwncxee/cx/blob/main/docs/shader-overrides.md#the-area-change) for how to write one.

## While an area loads

With Alloy on, the loading screen or your area change effect stays up until the textures around your character are in. It goes as soon as they are, or once none has arrived for three seconds. When only a few are missing, the loading screen does not wait for them. **Wait for nearby textures** (`ui.loadwait`, under **Graphics → Renderer & Quality → Game UI & console**) is the longest it may stay: 20 seconds by default, and 0 turns the wait off.

A key, a click or a step ends the wait at once. So does a conversation, a message box or a cutscene, so that you don't miss it. Ctrl, Shift and Alt on their own don't, and you can switch to another window meanwhile. The server hears that you have arrived before the wait starts.

Textures further away go on loading while you play. Until a surface has its texture it is plain grey, so leaves and railings can look like solid squares for a moment. Particles stay invisible until theirs are in, and so do the glows that a material file sets up. A white surface means that its texture is missing from your files or could not be read.

The first time you enter a module after an update of CX, your graphics driver or the server's shaders, the wait can take longer while the driver prepares them. If you end it early, water can be missing and a server's own materials look plain until theirs are ready. When a server turns the CX sky on, the area keeps its own sky until the new one is ready, then changes over at once. A sky that the server made itself has a plain one in its place until then.

CX keeps the lighting it has baked on disk, so an area you come back to loads faster. `lightmap.disk` in `cx.cfg` is the space it may use: 8192 MiB by default, from 64 to 65536. When that is full, the files unused for longest are deleted, about a tenth at a time and only while nothing is loading. On a nearly full disk CX keeps less, so that 2 GiB stay free.

## Settings, knobs, and `cx.cfg`

You'll see three related terms across this wiki:

- **Settings panel:** The visual menu you open with `/settings`. This is the easiest way to configure CX.
- **Knob:** CX's internal name for a single configuration value (for example `air.enabled` or `vfog.haze`).
- **`cx.cfg`:** The plain text file (in your NWN user folder next to `nwn.ini`) where CX saves your choices. You never have to edit it by hand, though power users and module testers can.

## Sharing and backing up your setup

Buttons under **General** in `/settings` turn your setup into text and back:

- **Copy my setup** puts it on the clipboard. Send it to a friend, or save it in a text file as a backup.
- **Paste a setup** reads the setup on the clipboard and shows which parts it would change: **Graphics**, **Interface options**, **Window positions**, **Chat windows**, **Keys**, **Camera and controls**, **Sound** and **General**. Switch off the parts you don't want, then press **Use these parts**. Nothing changes before that, and **Cancel** leaves everything as it was.
- **Undo the last paste** brings back the whole setup you had before, whichever parts you took. Press it again to swap back. CX keeps that setup in `cx-before-paste.cfg`, next to `cx.cfg`.

A part you take is replaced whole: a setting of it the text doesn't mention goes back to its default, so you get that part as the other player has it, not a mix of the two. A part the text says nothing about starts switched off. When you restore your own backup, switch those on too to get everything back as it was.

Most changes show at once, and the panel says how many need a restart. A CX window you already have open may keep its place until you open it again.

The text looks like `cx.cfg`, one `setting=value` per line, so you can read it before you paste it, or cut lines you don't want to send. Leave its first and last line in: they are how CX notices that part of the text got lost, and it then changes nothing. You can also paste the contents of a whole `cx.cfg`.

| In the text | Left out, and never changed by a paste |
| --- | --- |
| Every setting you can see in the panel, keys and graphics included | Your chat log folder and the two settings that delete old logs |
| Where your windows sit, and how big they are | Whether CX checks for updates |
| Your chat windows, tabs and text filters | Your list of text shortcuts |
| | Whether chat commands are on, and whether your chat history is saved |
| | Spell loadouts, radial pages and anything else saved per character |
| | Settings of the mod manager, debug settings, and the check on compressed network data |

!!! tip "Posting it on Discord"
    Put the text in a code block (three backticks above and below), or send it as a file. Outside a code block, Discord eats the underscores and some settings no longer match.

Text shortcuts stay out because CX sends one the moment you press Enter, so a shortcut from a stranger could run a command you never saw. To back up everything, shortcuts included, copy `cx.cfg` itself.

Filters and tab names are your own words, so read them over before you post a setup in public. If a friend's PC is much faster than yours, switch **Graphics** off.

## Useful chat commands

| Command | What it does |
| --- | --- |
| `/settings` | Opens the CX settings panel. Works even when chat commands are disabled. |
| `/mods` | Opens the [Mod & Asset Manager](../assets/mod-manager.md). Also works even when chat commands are disabled. |
| `/logs` | Opens the [chat log browser](chat-logs.md) (also supports `close`, `folder` and `flush`). |
| `/quickcast` (`/qc`) | Toggles the NWN2-style [Quickcast widget](spellbook.md#nwn2-style-quickcast-widget) when `spellbook.enabled` is on. |
| `/spellradial` (`/srad`) | Opens the [Spell Radial](spellbook.md#configurable-spell-radial) (also supports `rename` and `renameprofile`). |
| `/minimap` | Toggles or configures the persistent [Minimap](map.md#persistent-mmo-minimap) (`circle`, `square`, `clockonly`, `above`, `below`, `clock`, `rotate`, `area`, `lock`, `wave`). |
| `/mappin [text]` | Drops a map pin at your current location (or opens the multiline [pin editor](map.md#multiline-map-pins-and-legacy-server-compatibility) with no text). |
| `/policy` | Lists any settings currently held by the server or current area, plus any rejected lines. |
| `/knobs` | Lists every available setting key, its allowed range, and whether it requires a restart. |

!!! note "Enabling chat commands"
    Diagnostic and per-knob commands (like `/policy`, `/knobs`, and `/alloy`) require **Enable chat commands** (`general.commands`) to be turned on under **General** in `/settings`. `/settings` and `/mods` always work regardless.

## A good first test

Change one visible option at a time in a familiar area so you can clearly see what each feature does:

1. Try a quick UI or camera tweak (for example, the custom chatbox or camera smoothing).
2. If you want to see what **Alloy** changes, compare the same area with Alloy on versus off.
3. Experiment with lighting, shadows, or [Air and Ground Mist](../assets/air-and-ground-mist.md) once you have a feel for the baseline scene.

## UI anchor points

Movable CX windows (chat windows, the CX quickbar, minimap, Quickcast widget, FPS & ping overlay, tab-target frame, action queue, effects list, settings panel, inventory, examine windows, dialog, spellbook, chat log browser, mod manager, voice menu, and movable native game panels) automatically anchor to the nearest screen corner, edge, or centre when you move or resize them. When the game window changes size or resolution, each window stays relative to that point instead of drifting with the top-left corner, and temporarily shrinking the window clamps it on screen without losing its saved size or position.

To pin a window to a specific corner, edge, or centre instead of **Auto**:

- **Chat windows:** Click the window's gear icon (or select a click-through window from the **Window** dropdown at the top of chat settings) and change **Anchor**.
- **HUD widgets:** Open `/settings` and set **Anchor point** / **Minimap anchor** / **Quickcast anchor** / **Target frame anchor** (under Advanced settings) for the quickbar, minimap, Quickcast widget, FPS overlay, or tab-target frame, and **Anchor point** under **Action Queue** or **Effects List** for those panels, which anchor the corner they grow from ([HUD panels](hud-panels.md#where-the-panels-sit)).

## Locking windows in place

Once your windows are where you want them, you can stop a stray drag from moving them:

- **One server window:** right-click its title bar and pick **Lock position**. CX remembers the window by the name the server gave it, so it is still locked the next time it opens. Right-click the title bar again and pick **Unlock position** to move it. A window the server gave no name has no such menu.
- **Everything at once:** turn on **Lock windows in place** (`ui.lockwindows`, off by default) under **Interface → Windows & HUD**, or pick **Lock all windows** in the same right-click menu. CX windows, server windows and the game panels you can move all stay put until you turn it off.
- **One CX panel:** the action queue, effects list, minimap, Quickcast widget, quickbar and chat windows each have a lock of their own.

You can still resize a window while **Lock windows in place** is on, and a locked server window too. Locking server windows needs **Improve server windows (NUI)** (`nui.enabled`), which is on by default.

## Chat window header and stretching

Chat windows in the game's own look already stretch from the bar on top: see [Chatbox](chatbox.md). This part is about windows in CX's look.

Drag the grip in a chat window's bottom-right corner to resize it. To pull it taller from the top instead, as in the stock chat, turn on **Stretch chat from the top edge** (`chat.stretchtop`, off by default) under **Chatbox** in `/settings`. Each chat window's header then gets a full-width grab bar above its tabs. Drag the bar anywhere along its length, and the bottom of the window stays where it is. The bar works on a locked window too; the lock still stops moving it and resizing it by the corner. With **Auto-hide header** on, the bar hides with the rest of the header until the pointer is over the window.

A window with a single tab has no tab row: the messages fill it, and its gear icon appears over their top-right corner while the pointer is over the window. Drag the window anywhere by its text to move it. The tabs appear as soon as there are two, for example when a tell opens its own. A tell window shows the player's name next to the gear.

## When a setting is greyed out

A multiplayer server — or a single-player module's area variables — can temporarily lock certain Graphics, Interface, or Controls settings for the current area or play session (such as setting area fog or disabling photo mode for balance).

When that happens:

- Those rows appear greyed out in `/settings`.
- Your personal settings in `cx.cfg` are **never overwritten** — they come right back as soon as you leave the area or log out.
- Typing `/policy` shows exactly what is being held alongside your own saved value.

Players can stop here and explore! If you manage mods or build game assets, continue to the [Mod & Asset Manager](../assets/mod-manager.md).
