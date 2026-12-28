# ADR-0070 — Effect materials are particles that ask

Category: Architecture.

## Status

Proposed 2026-12-28.

## Context

A stock effect adds small textures to the finished picture. What it adds is clamped at white, it hides nothing, its flipbook steps
from frame to frame, and however well it is painted it stays a card that turns to the camera. The renderer can do more, but
[ADR-0065](0065-blend-what-vanilla-blends.md) holds: stock content looks as it does in the stock game. Which effect should look like
what is for the content to say, in files the stock client can read too.

## Decision

- **`CxEffect` in a `.mtr` is the only switch, and there is no setting.** It gives the particles of an emitter a look, which the
  other `CxEffect*` lines shape. The emitter still says how many particles there are, where they go and for how long.
- **A material reaches an emitter by the name the emitter gives its texture, and by nothing else.** The engine loads the `.mtr` of
  that name for an emitter as it does for a mesh (`Material::LoadTextures` @0x5c76d0), and draws its `texture0`. Alloy now does the
  same, with `texture13` ahead of it. Content that wants a new look ships a model of its own whose emitter names its material; the
  stock client draws the same model with the picture in `texture0`.
- **One premultiplied draw both glows and hides.** Such a group goes into the linear scene with the blended smoke, whatever its
  emitter's own blend was. The number of its look stands in the grouping key where the emissive does, so the proved grouping code
  did not change.
- **`CxEffectVolume` makes a particle a ball of gas in the room.** The card is only what bounds it on the screen: each pixel marches
  the ball in world space, through lumps cut from the air's tiling noise, up to where the scene stands in it. The sun, the room and
  its own fire light each step. It reads no texture.
- **Gas is ordered by distance.** The engine draws the nearest emitter first and adds the bright ones over the whole picture, which
  nobody sees on thin cards. While a ball of gas is in view, effects with gas are drawn from far to near, each whole and by its
  model's `renderorder`, and every other emitter keeps the engine's order among those that stand between the same two. One that adds
  light is added to the scene ahead of the gas it stands behind. Without gas in view nothing changes.
- **A program of its own.** The stock particle stages take no new uniform. They read a record that grew by one `vec4`, which is
  zero for them.
- **Haze is a layer ahead of the particles**, which reads the copy the glass pass makes. Without a group that asks there is no copy.
- **It fails back to the stock look.** With the program refused, or without the HDR scene, an emitter draws as if its material had not
  asked.

## Consequences

An effect cannot be given more particles than its emitter makes, and the light it throws on the room is the light of its model.

A ball of gas costs by the pixels it covers. It writes no velocity, since no card says where it covers; its reactive share keeps the
upscaler's history short there. Two balls that overlap do not mix, one is drawn over the other. Haze bends the world but no other
particle, and costs a copy of the picture, as a layer of glass does.

`tools/live/showcase/effects` shows the looks beside stock emitters.
