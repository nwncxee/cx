# ADR-0072: The setup choices decide which features start on

Category: Interface.

## Status

Proposed 2026-12-30.

## Context

CX has some twenty features that replace a part of the game, each with a switch of its own (ADR 0046). A new player met all of
them at once, in the mix we ship. Some players want only the bug fixes, some only the windows, some only the graphics, and
`cx.cfg` could not say any of that: it holds what differs from the defaults (ADR 0044), so a player who had switched everything
off got every feature a later release turned on.

## Decision

- **Two saved choices drive the switches**, as the graphics preset does (ADR 0052). `setup.interface` is the game's own, the
  basic windows or everything, and each CX window's master ladders on it. `setup.camera` is the game's own or CX's, for the
  camera modes. What we ship by default is the basic windows and CX's camera, the mix CX had before the choice existed.
- **A third says where the windows are.** `setup.layout` is CX's own or like the game's: the place a window has until the player
  moves it. The setups for a new player use the game's places, so a window that CX replaces opens where the old one did. Only
  the places are the game's: the windows keep CX's look. A setup in CX's own layout also hides the game's compass, whose
  corner the minimap takes. That is written, not a rung, or players who never chose would lose their compass. The game has
  no minimap, so in its layout CX's starts off; that is a rung.
- **A setup that turns the windows on also puts them in place.** It forgets where the player had moved them, which
  puts the chat back to two windows, and in the game's layout shows one quickbar row at 1x with the game's wide slots, or
  the setup would not be what its card says. The setup before it is saved and one button brings it back.
- **Graphics and sound need no choice of their own.** Each hangs from one switch, `alloy.enabled` and `sound.enabled`.
  The two recommended setups also switch on the graphics effects that ship off, such as volumetric fog and simulated
  water. Those are written too, not rungs. A self-check fails for a new one that is not on that list.
- **A new feature says where it belongs.** A self-check fails for a master that follows neither choice and is not listed with
  the reason why it may stay as it is.
- **A setup window at the main menu makes the choices** on the first launch. A player who skips it gets the bug fixes alone. A
  player who had a `cx.cfg` before the window existed sees it once, and skipping changes none of their settings.

## Consequences

Moving a choice resets the switches under it, also those the player had set by hand, as picking a graphics preset does.

A feature added later is off for a player who chose the game's own, and on for the others where its ladder says so.

The bug fixes have no switch here. They are on in every setup.
