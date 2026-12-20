# NWNCX:EE Moonglow Toolset plugin

A [Moonglow Toolset](https://github.com/jadzziaa/moonglow-toolset) plugin (API 0.3, Luau) for editing and checking
area-level `cx.*` local variables.

## What it adds

- **Plugins > NWNCX:EE Area Settings...** — edits an area's **Enhanced fog** (`cx.fog.*`) or **Volumetric fog**
  (`cx.vfog.*`) variables as one Undo step. Choose between the player's own settings (clears variables), the feature
  with custom values, or off (`cx.fog.enabled=0` / `cx.vfog.enabled=0`). Air (`cx.air.*`) variables are not in the
  form yet; set them by hand and expect *Verify Module* to flag them.
- **Build > Verify Module** — adds *NWNCX:EE area variables name real settings*, flagging any `cx.*` variable that
  names no known setting or has a bad type or out-of-range value.

> **Single player only.** Area local variables in `.git` are only visible to the client in single-player or locally
> hosted games. Remote multiplayer clients never receive area local variables; multiplayer servers should push
> settings via `cx_policy` or `PolicySet` instead.

## Install

Copy this folder into Moonglow's plugins directory (or zip it with `mg plugin pack` and use **Plugins > Install Plugin
from File**), then enable it:

- **Linux:** `~/.local/share/moonglow/plugins/`
- **Windows:** `%APPDATA%\Moonglow\plugins\`

## Adding a feature

`settings.luau` mirrors the knob group declarations in `managed/` (key, kind, range, and default). Add a new table
entry there to expose another holdable feature; quality presets are intentionally omitted so hardware detail stays
the player's choice.
