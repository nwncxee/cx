# Mod & Asset Manager

!!! info "Good to know first"
    It helps to know what NWN's `override` folder and `.hak` packages are. No programming experience is needed.

NWN:EE can pull game files from several places at once — Steam Workshop subscriptions, `override/`, `mods/`, `userpatch.ini`, `development/`, and `.hak`/`.erf` archives. CX brings all of them into one visual manager where you can toggle mods on or off, set their load order, spot file conflicts, and save profiles.

!!! tip "Building assets or shaders?"
    For automatic live hot-reload while editing files and writing `cx-mod.toml` manifests, see [Live Hot-Reload & Manifests](live-hot-reload.md).

## Opening the manager

- Click the **`❖`** icon beside the settings gear (`⚙`) at the main menu or while the in-game Options panel is open. (A badge appears when changes are waiting to be applied.)
- Or type `/mods` in chat. `/mods` works even when other CX chat commands are turned off.

### Chat commands

| Command | What it does |
| --- | --- |
| `/mods` | Opens the Mod & Asset Manager window. |
| `/mods dev` / `/mods dev on` / `/mods dev off` | Mutes or restores all active **Development** tier mods without changing their order. |
| `/mods reload` (or `/mods dev reload`) | Immediately rescans and reloads active Dev assets. |
| `/mods refresh` | Rescans all mod sources and refreshes the game's file search paths. |
| `/mods profile <name>` | Switches to a saved mod profile by name. |
| `/mods status` | Prints mounted source counts, overlaps, and scan timing in chat. |

## What's inside `/mods`

The window is organized into five tabs:

1. **Mod Manager** — Active and inactive mod lists (switchable between **Override** and **Dev** tiers), drag-and-drop ordering, source filters (`All`, `WS`, `OVR`, `MOD`, `DEV`, `HAK`, `LNK`), search (by name, ID, git branch, or tag), collapsible colored dividers, profile switcher with clipboard share codes (`CXMODS1;...`), **Auto-Sort**, and a right-hand inspector showing metadata, warnings, and overlaps.
2. **All Overlaps** — Lists every file provided by more than one active mod (filterable by `All`, `Override`, `Dev`, or `2DA Only`), showing which mod wins and letting you jump straight to it.
3. **Dev & Hot-Reload** — Controls live folder watching, muting Dev packages, linking external folders or git repositories, and viewing the live reload feed.
4. **Status & Paths** — Shows detected Steam Workshop locations, where `cx-mods.cfg` is saved, priority summary, and a copyable diagnostic report.
5. **Settings** — All `workshop.*` manager settings, plus a **Test Toast** button.

## How load order works

When two active mods supply a file with the same name, **top wins** — row #1 overrides row #2, and so on.

CX separates mods into two priority tiers:

- **Override Tier** (Steam Workshop mods, subfolders in `override/` or `mods/`, and `.hak`/`.erf` files placed there):
    - By default (**Below local override**), loose files dropped directly into `override/` win over managed packages. You can flip this to **Above local override** in **Settings** if you want managed packages to beat loose files instead.
    - On multiplayer servers, the server's NWSync downloads and HAKs still take precedence over the Override tier.
- **Development Tier** (subfolders or `.hak`/`.erf` archives in `development/`, plus external folders linked under **Dev**):
    - Outranks both the Override tier **and** server NWSync/HAKs, so creators can test local textures, models, or shaders in any module or server.
    - By default (**Below `development/` root**), loose files directly inside `development/` beat managed Dev packages; you can flip this in **Settings** as well.

## Alloy vs. classic renderer

The Mod & Asset Manager works in **both** renderers as long as **Enable CX Mod & Asset Manager** (`workshop.enabled`) is on. Two things behave differently depending on which renderer is active:

| Capability | With Alloy on | With Classic renderer |
| --- | --- | --- |
| Mod discovery, `/mods` UI, profiles, load order, overlap checks | Supported | Supported |
| Linux uppercase filename & misplaced-subfolder fixes | Supported | Supported |
| Remounting mods at the main menu & reloading `.2da` / fonts | Supported | Supported |
| **Live visual hot-reload inside a loaded area** | **Applies live** | Applies on next area/module load or restart |
| **Shader overrides (`.shd`)** | Supports `.mtr` custom shaders and Alloy `cx_*.shd` overrides; ignores vanilla pipeline `.shd` packs | Runs vanilla `.shd` overrides normally |

!!! note "Why Workshop shader packs don't apply under Alloy"
    NWN:EE's stock renderer runs an OpenGL 3.3 pipeline with a different shading architecture from Alloy's Vulkan pipeline, so Workshop mods that override NWN's built-in pipeline `.shd` files cannot run under Alloy. The `/mods` inspector flags packages containing vanilla pipeline `.shd` files so you can tell right away why they have no effect while Alloy is on.

    By contrast, **content shaders** (`.mtr` custom shaders, sky shaders, and post-chain forks) are automatically translated by Alloy, and native `cx_*.shd` shaders / Alloy stage overrides run natively — see [Custom Shaders](../shaders/index.md#how-alloy-handles-stock-shaders).

## Automatic discovery & Linux fixes

At startup and on refresh, CX automatically locates:

- **Steam Workshop (`704450`):** Finds native Steam installs on Windows and Linux (including Steam Deck, Flatpak, Snap, extra Steam library drives via `libraryfolders.vdf`, and Windows registry paths). You can also point **Custom Steam Workshop Folder** (`workshop.path`) at any Steam root, `steamapps`, or `workshop/content/704450` folder.
- **Local folders & `userpatch.ini`:** Subfolders and `.hak`/`.erf` packages inside `<UserDir>/override/`, `<UserDir>/mods/`, and `<UserDir>/development/`, entries configured in `userpatch.ini`, plus any linked external folders.
- **Case & folder cleanup:** On Linux, uppercase filenames or extra nested folders often break stock mods because NWN expects lowercase names directly in a root folder. CX fixes uppercase filenames and misplaced subfolders virtually in memory — without touching the mod files on disk.
- **Workshop titles:** If a Workshop mod only has a numeric ID, CX fetches its title and description in the background from the Steam Web API and caches it locally (controlled by `workshop.metadata`).

## Profiles & settings

Your active list, load order, separators, custom titles, linked folders, and named profiles are saved in **`cx-mods.cfg`** next to `cx.cfg` (older `cx-workshop.cfg` files are migrated automatically).

All manager settings live under **`/mods` → Settings** (or in `cx.cfg`):

| Key | Label | Default | Effect | What it does |
| --- | --- | --- | --- | --- |
| `workshop.enabled` | Enable CX Mod & Asset Manager | `1` (on) | Restart | Enables CX's multi-source mod manager, `/mods`, and live hot-reload. When off, the stock engine loader runs. |
| `workshop.priority` | Override Tier Precedence | `0` (`Below local override`) | Live | `0`: loose files in `override/` beat Override packages. `1`: Override packages beat loose `override/` files. |
| `workshop.dev_priority` | Development Tier Precedence | `0` (`Below development/ root`) | Live | `0`: loose files in `development/` beat Dev packages. `1`: Dev packages beat loose `development/` files. |
| `workshop.recursive` | Scan Nested Asset Subfolders | `1` (on) | Live | Recursively indexes nested subfolders while skipping `.git`, `node_modules`, and editor swap files. |
| `workshop.dev_watch` | Watch Dev Folders for Live Reload | `0` (off) | Live | Automatically watches active Dev folders and linked repos for file edits. |
| `workshop.dev_reload_toast` | Show HUD Toasts | `1` (on) | Live | Shows non-blocking bottom-right notifications for live reloads, shader compile errors, and mod actions. |
| `workshop.metadata` | Fetch Steam Workshop Names | `0` (off) | Live | Fetches missing Workshop titles and descriptions in the background and caches them in `cx-mods.cfg`. |
| `workshop.path` | Custom Steam Workshop Folder | `""` | Restart | Optional custom path to a Steam root, `steamapps`, or `workshop/content/704450` directory. |

Next: if you create mods, textures, or shaders, read [Live Hot-Reload & Manifests](live-hot-reload.md). Otherwise continue to [Alloy and Vulkan](alloy-and-vulkan.md).
