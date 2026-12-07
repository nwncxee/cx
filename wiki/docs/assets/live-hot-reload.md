# Live Hot-Reload & Manifests

!!! info "Good to know first"
    Read [Mod & Asset Manager](mod-manager.md) first so you know how the **Override** and **Dev** tiers work.

If you build textures, materials, models, tilesets, or shaders, CX lets you edit files on disk and see the result right inside a running game — without restarting NWN or repackaging a `.hak`.

## Setting up live hot-reload

1. **Put your work in the Dev tier:**
    - Either place your assets in a subfolder under `<UserDir>/development/`, or
    - Keep your project or git repository anywhere on disk and link it via **`/mods` → Dev & Hot-Reload → Link Folder** with **Tier: Dev**.
    - Linked folders that contain `.git` display their current branch (or short commit hash) on a badge and are searchable by branch, while `.git/` itself is never mounted or watched.

2. **Choose automatic watching or manual reload:**
    - Turn on **Watch Dev Folders for Live Reload** (`workshop.dev_watch = 1`) in **`/mods` → Dev & Hot-Reload** (or **Settings**). It is off by default so players who don't edit assets pay zero background file-watching overhead.
    - Or leave watching off and click **Reload Dev Now** (or type `/mods reload` in chat) whenever you save.

3. **Save and inspect:**
    - Under **Alloy**, changes apply right inside the loaded area and show a brief bottom-right notification toast (`workshop.dev_reload_toast = 1`).
    - Under the classic renderer, changes take effect on the next area/module load or client restart.

## What reloads live under Alloy

| File type | Live behavior under Alloy | Notes |
| --- | --- | --- |
| `.dds`, `.tga`, `.plt`, `.txi`, `.bmp` | Textures flush and re-upload right away; grass and environment reflections rebuild automatically. | Appears within a frame or two. |
| `.mtr` | Material properties and referenced textures refresh immediately, including upgrading models when a new `renderhint` needs tangents. | Preserves active runtime material uniforms where applicable. |
| `.shd`, `.glsl` | Recompiles `.mtr` custom shaders (`customShaderVS`/`customShaderFS`) and Alloy stage overrides (`cx_*.shd`) live, reading fresh text straight from disk. | If a shader fails to compile, Alloy keeps the last working version running and shows a red error toast pointing to `cx.log`. |
| `.mdl`, `.wok`, `.pwk`, `.dwk` | Rebuilds live tileset geometry and walkmeshes, static placeables, world objects, body parts, weapons, and GUI dolls; updates grass, shadows, probes, and lightmaps. | No area reload or main-menu trip needed. |
| `.ttf`, `.otf`, `.fnt` | Refreshes font atlases live. | — |
| `.2da` | Reloads live while at the **main menu**. | Editing a `.2da` inside a module shows a warning toast that it will apply on the next module load. |
| `.hak`, `.erf` | Remounts the archive and refreshes all visual assets inside it. | `.2da` and `.tlk` changes inside the archive apply on the next module load. |

Toggling a mod on or off or changing load order and clicking **Apply & Refresh** also calculates exactly which resources changed (including tileset models and textures) and updates the live scene under Alloy.

!!! tip "Best testing habit"
    Make one small change with an obvious expected result, reload, and verify it before stacking more edits. If something fails to compile or load, check the toast or `cx.log`.

## Package manifests (`cx-mod.toml`)

Mods don't need a manifest to work, but dropping a **`cx-mod.toml`** in the root of your mod folder (or clicking **Create `cx-mod.toml`** in the `/mods` inspector) gives it a clean display title, version, auto-sort rules, dependency checks, and file-ignore patterns. `manifest.json` is also supported.

```toml
# CX Mod & Asset Manager manifest
# Load-order note: CX uses top-wins priority.
# `load_after = ["other"]` places this mod ABOVE "other" so its files win.
id = "my_hd_pack"
name = "My HD Environment Pack"
version = "1.2.0"
author = "AuthorName"
description = "High-resolution textures, materials, and custom Alloy shaders."
tags = ["textures", "tilesets", "alloy"]
# priority = 0
# requires = ["base_pack"]
# load_after = ["base_pack"]
# load_before = ["patch_pack"]
# incompatible = ["conflicting_pack"]
# ignore = ["*.psd", "docs/*"]
```

### Supported manifest keys

| Key | Purpose |
| --- | --- |
| `id` | Unique identifier used by dependency and ordering rules. |
| `name` / `title` | Human-readable display name shown in `/mods`. |
| `version`, `author`, `description` | Metadata shown in the inspector. |
| `tags` | Array (or comma-separated string) of tags for search and filtering. |
| `priority` | Integer tie-breaker used by **Auto-Sort**. |
| `requires` / `dependencies` | IDs of mods that must also be active. |
| `load_after` / `loadAfter` | IDs of mods this package should override. Because CX is top-wins, these mods are sorted **below** yours. |
| `load_before` / `loadBefore` | IDs of mods that should override this package (sorted **above** yours). |
| `incompatible` / `conflicts` | IDs of mods flagged as conflicting in the inspector. |
| `ignore` | Glob patterns of files inside the folder to skip when mounting (for example `*.psd`, `docs/*`). |

### Always ignored automatically

You don't need to list common project clutter in `ignore` — CX always skips `.git`, dotfiles and dot-folders, `node_modules`, `__MACOSX`, `__pycache__`, `cx-mod.toml`, `manifest.json`, and editor backup/swap files (`*~`, `#*#`, `.swp`, `.swo`, `.tmp`, `.bak`, `.orig`, `.part`).

Next up: [Alloy and Vulkan](alloy-and-vulkan.md).
