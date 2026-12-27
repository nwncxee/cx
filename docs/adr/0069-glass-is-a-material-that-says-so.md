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

`tools/live/showcase/glass` is the area that shows the parameters side by side, with a stock surface as the control.
