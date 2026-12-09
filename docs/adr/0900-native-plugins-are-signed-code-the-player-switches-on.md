# ADR-0900: Native plugins are signed code the player switches on

Category: Security.

## Status

Accepted 2026-12-09. Supersedes the fork's ADR-0065 (plugins are data, never code). Fork-numbered (09xx) so upstream's
own ADR numbers never collide with it.

## Context

- F1: On 2026-12-09, the fork's features (snow depth, AI textures, DLSS, mesh smoothing, looks) needed to live outside
  CX's own files, so each could ship, update and be switched off on its own, and upstream merges stopped conflicting.
- F2: CX is NativeAOT and cannot load managed assemblies, so a plugin that runs logic has to be a native library.
- F3: The CX maintainer allowed hook points wherever the fork needs them, and asked that nothing unsafe ship publicly
  without guards; a sandboxed (WASM) runtime remains the long-term aim.

## Decision

A plugin may be a native library (`"kind": "native"` in its `plugin.json`), reached only through the C table in
`sdk/cx_plugin.h`. CX loads one only when all of these hold:

- the plugins master and the plugin's own row are on (both off by default, both take effect at the next start);
- an index signed by a key in `packaging/plugin_signers` vouches for its manifest, library and helper files byte for byte (one
  signature from any listed key is enough), or the player turned on developer mode;
- the library is for this OS, and CX loads a copy of the exact bytes it checked, never the folder's file; its helpers
  (other libraries, models) are copied beside that copy, so the library finds only checked helpers.

CX never downloads a plugin, and no server message can install, enable or configure one beyond what a knob's
server hold already allows. A plugin registers hooks, knobs and commands only inside `cx_plugin_init`; afterwards
the hook points close and its engine hooks commit with CX's own.

## Consequences

A native plugin runs with the game's full rights: a signed index and the player's switch are the only guards, and a
faulty plugin can crash the client. The hook points are named and versioned (ABI 1), so a sandboxed runtime can
later serve the same points.

## Guard

NativeHost.SelfCheck drives the host table as a plugin does (order of before, replace and after; registration
closing after init; per-server knobs). Plugin.SelfCheck refuses an unsigned or changed library outside developer mode.
