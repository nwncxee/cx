# What CX Does

!!! info "Good to know first"
    Nothing beyond how to launch and play *Neverwinter Nights: Enhanced Edition*.

CX runs alongside the NWN:EE game client. It is not a separate game, a module, or a server you have to join — it enhances your local client on whatever single-player module or multiplayer server you already play.

## Graphics (Alloy)

CX can draw the 3D world through **Alloy**, its own Vulkan renderer. Alloy adds modern lighting and atmosphere while also improving performance on modern GPUs:

- Real-time shadows, HDR with bloom, and GPU texture streaming
- Volumetric fog, per-area air effects and ground mist, GPU fluid water simulation, and 3D color-grading LUTs
- Denser grass that grows in tufts and takes the color of the ground under it, improved wind physics, weather that wets or snows over surfaces, and footprints on snow, sand, dirt, and mud

Alloy is completely optional. You can switch it off and use the game's classic renderer while keeping CX's other features, though graphics effects like volumetric fog, air/ground mist, and custom window styling require Alloy.

## Interface and camera

CX faithfully keeps the stock interface working while adding quality-of-life improvements (such as smoother NUI scrolling and better text input), plus optional modern replacements you can scale and restyle individually:

- [Chatbox](chatbox.md) that starts as the game's own chat and adds tabs, filters, more windows and voice commands
- Quickbar (multi-row layouts: stacked, side by side, or loose independent bars, each horizontal or vertical, with hover keybinding)
- Conversation window
- [Inventory window](inventory.md) that moves whole pages between your backpack, bags and chests with their layout kept, sorts the backpack around the places you lock, and searches every page of an open container
- [Spellbook replacer, NWN2-style Quickcast widget, and multi-page Spell Radial](spellbook.md)
- [Examine windows](examine.md) that stay open, compare two items, and let you copy their text
- [Area map replacer & persistent MMO-style minimap](map.md)
- Overhead nameplates & chat bubbles
- Radial menu & dedicated panels for CX settings and mod management

Camera upgrades include smoothing, field-of-view and anchor controls for true third-person play (which can fit themselves to each character's height), an [Action Camera](action-camera.md) mode, and a [Photo Mode](photo-mode.md) for screenshots, with a toolset to set the sky and grade the colors.

## Sound

CX integrates **Steam Audio** for 3D spatial sound with HRTF (making sound direction much clearer on headphones). Reverb is traced from each area's geometry so caves echo like caves, walls muffle sounds behind them (as your character hears it, wherever the camera is), harsh soundscapes are tamed, and music and ambience crossfade smoothly, also from one area to the next: rain that falls in both never stops for the load.

## Server and module features

Servers can take advantage of CX when a player has it installed — adding rich hover tooltips, live 3D character paperdolls and creature previews inside NUI windows, item icons, custom window frames, or per-area atmosphere settings.

## What happens without CX?

CX is optional by design:

- **For players:** Uninstalling CX returns you straight to the stock client. No save files or server accounts depend on it.
- **For server builders:** Servers should always check what the connected client supports and keep a usable fallback for players on the stock client. Every CX feature degrades cleanly when built that way.

Ready to try it? Head to [Install and Set Up](install.md) — or if you're building server UI, jump straight to [Server NUI Primitives](../server/nui-primitives.md).
