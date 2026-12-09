# transitions (native plugin) and cx.highlight

Every area transition in view is tinted, not only the one under the cursor. The plugin decides which outlines light
and in what colour; CX keeps the trigger prisms, the transition read and the decal pass, and serves them as the
`cx.highlight` service.

## Without the plugin

CX lights what the stock client lights: the trigger under the cursor, in the colour and lift the game set
(`AurPartTriggerSetHighlight` / `SetHighlightParams`), drawn by Alloy's stencil-free decal pass
(`cx_hilitetrig_f.glsl`). Area transitions no longer show while not hovered.

## Settings

Saved as `plugin_transitions.<key>` in `cx.cfg`, on the plugin's page under Graphics > Plugins.

| key | label | kind | range · default | help |
|---|---|---|---|---|
| always | Always show area transitions | T | on | Every area transition in view is tinted, not only the one under the cursor. The one under the cursor stays at full strength. Off, only the hovered one shows, as in the stock client. |
| strength | Strength when not hovered | S | 0.1–1 step 0.05 · 0.6 | How strongly a transition you are not pointing at is tinted, compared with the one under the cursor. |

These replace the built-in `transitions.enabled` and `transitions.strength`; an old `cx.cfg` value is not carried over.

## The plan

Once per world frame, on the game thread:

1. Every prism in the engine's highlight bucket (`LIT` and `HALF`) with a visible alpha is the hovered one. It
   stages first, in its own colour; with `always` its alpha is raised to at least the idle tint's, so a fading hover
   never dips below the rest. Its colour and lift become the idle tint's.
2. With `always`, every other bucketed prism in a world scene whose trigger CX reads as an area transition stages in
   the idle tint: the last hovered colour (a pale blue, 0.35/0.45/1, until one is hovered), alpha 0.45 × `strength`,
   and its own lift or the last hovered one's (1 m until one is hovered).

Prisms whose trigger is not yet known stay dark until CX reads it (at most once a second).

`/transitionscheck` runs the plan over prisms written out in the plugin and replies passed or the failures.

## cx.highlight (version 1)

`sdk/services/cx_highlight.h`, `sdk/dotnet/Services/CxHighlight.cs`.

| member | what it does |
|---|---|
| `count()` | prisms listed now |
| `get(i, out)` | fills a `CxHighlightTrigger`: flags, outline point count, the game's colour, the lift, the box |
| `outline(i, xyz, cap)` | copies the outline's points; returns how many it has |
| `submit(i, r, g, b, a, h)` | stages prism `i`'s outline in that colour, `h` metres above and below |
| `submit_outline(xyz, n, r, g, b, a, h)` | stages an outline of the plugin's own |
| `staged()` | outlines staged so far this frame |

Flags: `CX_HIGHLIGHT_LIT`, `_HALF` (both: the engine's highlight bucket), `_WORLD` (a world scene), `_TRANSITION`
and `_GENERIC` (the client's trigger object says it is, or is not, an area transition, and not a trap; neither: not
yet known).

Hook point `cx.highlight.frame` (`CxHighlightFrameCtx { int32_t triggers; }`): fires once per world frame on the game
thread, before the frame draws. Its work is the stock choice above. A REPLACE, or a BEFORE returning `CX_SKIP`,
stages the frame itself; an AFTER adds to the stock choice. `submit` and `submit_outline` return -1 outside the
point. Caps: 32 outlines and 2048 points per frame (-2 past either); an outline of under three points is -3.

The highlight brings no GLSL of its own: the decal pass reads only the staged outlines and colours, so there is no
`cx.shader` slot for it.
