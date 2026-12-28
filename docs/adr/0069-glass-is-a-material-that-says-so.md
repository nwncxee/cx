# ADR-0069 — Glass is a material that says so

Category: Architecture.

## Status

Proposed 2026-12-27.

## Context

The stock game has no glass. What looks like it is an ordinary blended surface, some of them with an environment map, and
nothing in the content tells a window from a ghost, a banner or a spell effect. A renderer that guesses would change the look of
content nobody asked it to touch.

## Decision

- **`CxTransmission` in a `.mtr` is the only switch.** A material without it takes the path it always took, and its compiled
  shaders do not change by a byte. The names and meanings follow glTF's transmission, volume and IOR extensions.
- **Glass is a draw class of its own**, after every other surface of the world and ahead of the particles and the
  volumetric air. Its pass reads a copy of the scene so far, made anew for each layer of panes that overlap on the screen, up to
  `glass.layers`.
- **It fails back to the blended surface.** With `glass.enabled` off, or when the program or the copy is refused, the material is
  classed by its texture and alpha like any other. An author therefore keeps a texture that also looks right as a plain one.
- **What is behind the glass is what is on the screen.** A bent ray that leaves it, or lands on something nearer than the glass,
  reads straight through instead.

## Consequences

Each layer costs a copy of the picture with its mips, so a room of overlapping panes costs more than a street of windows that
do not. Panes hidden behind a wall are planned like the others, for the plan does not test depth.

Glass casts no shadow, is not in probe captures or planar reflections, and writes no motion vectors. Blended surfaces in front of
a pane are composited behind it, and particles and glows behind a pane are laid over it, for they come after it. Model views draw
it as the blended surface. Each is a step of its own on top of this one.

## Addendum 2026-12-28: panes, far light and rooms

`CxPaneMask`, `CxDiffuseTransmission`, `CxBacking` with its colour and glow, `CxSolid` and `CxDispersion` ride in the four floats
of the draw record that hold a specular colour, for glass takes its own from its index. They are packed as whole numbers, so the
record does not grow and the pass binds nothing new. The price is that the frame of a masked pane cannot have a
`CustomSpecularColor`.

A solid body (`CxSolid`) is the ellipsoid that fits its mesh's local box, and the shader follows the light through it. The box is
packed over the room's words and the thickness, for a body has neither. The record's last place looked free, since glass writes no
motion vectors, but the stage itself reads it to tell whether a part has come to rest. A mesh merged out of several nodes, or a
skinned one, has no such box and falls back to `CxThickness`. `CxDispersion` splits only the ray that leaves the body.

The mask holds back a clear coat on other materials too. That is shaded in the lit stage, whose text therefore changed; a material
without a mask gets the same value from it.

A room behind a pane is laid out in world metres from the pane's plane, not from its texture. It is not in the scene: it replaces
what the copy shows, takes the pane's own fog, and lies to neither the depth buffer nor the probe.

## Addendum 2026-12-28: a picture of its own for CX

A texture that suits glass looks wrong as a plain surface, so one `texture0` could not serve both clients, and a `.mtr` alone could
not say what `cx_materials.2da` could. `texture13` and `texture14` are drawn by CX in the place of `texture0` and `texture1`, for
any material and whether glass is on or off; the engine's parser ends at `texture10` and drops them. A row of the table that states
one of the lower two takes the place of the picture as well, and a mesh a row keeps off glass loses both pictures.

`tools/live/showcase/glass` is the area that shows the parameters side by side, with a stock surface as the control.
