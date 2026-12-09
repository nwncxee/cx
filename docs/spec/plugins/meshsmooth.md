# meshsmooth: mesh smoothing plugin

Source: `plugins-src/meshsmooth/`. Service: `cx.model` v1 (`sdk/services/cx_model.h`, CX side
`managed/Services/Plugins/Host/ModelHost.cs`).

## What it does

PN triangles at load. A triangle with a curved edge is split into a grid (3x3, or 2x2 past the 40000-triangle budget)
on the cubic patch its corner normals describe. An edge curves only where both faces on it agree on its normals, the
normals lie near each face and bend round the edge as an arc does, and the faces are not coplanar, so creases, open
borders, flat tops and card foliage stay straight and nothing cracks. Original vertices keep their indices; split faces
keep their parent's surface and smoothing group and get their own plane; the mesh's bounds grow over the bulge.

Skipped: models whose stated name starts with `c_` or contains `_head`, models with a skin or animated-mesh node, and
meshes that do not render or were authored as walkmeshes.

## cx.model

`model.parsed` fires once per model CX's renderer parses, before the model cache files it, on the parsing thread (the
cache's loader thread; the game thread for the engine-read fallback). The plugin hooks it `CX_AFTER`, copies each
eligible mesh out through `mesh_array`, splits it in its own memory, and writes the result back with `mesh_resize` and
`mesh_set_bounds` only once the split has finished, so a throw leaves the model as parsed. CX checks every mesh a
plugin touched against the invariants it held on first touch and refuses the model if one broke.

## Settings

| row | label | type | default | tier | notes |
|---|---|---|---|---|---|
| `plugin_meshsmooth.smooth` | Smooth rounded models | toggle | on | advanced | read per model: applies to models loaded after a change (was `alloy.smooth`, a restart row) |

## Commands

- `/meshsmooth`: meshes smoothed and models refused since start.
- `/meshsmoothcheck`: the pure-logic checks (icosahedron rounds toward its sphere and stays closed with or without a
  seam on every edge; a hard-edged cube, a flat plate with leaning rim normals and a sheared pole stay as they are).
