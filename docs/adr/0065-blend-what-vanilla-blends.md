# ADR-0065: Blend what vanilla blends

Category: Architecture.

## Status

Accepted 2026-11-28.

## Context

- F1: On 2026-11-28 the engine's disassembly showed it blending, with a 0.2 alpha test, any part whose diffuse alpha averaged below one, unless the material had an environment map.
- F2 (incident CX-775): By 2026-11-28 soft glowing runes drew solid in Alloy and faint with Alloy off.
- F3: On 2026-11-28 most stock foliage textures with alpha had soft edges, so most content was no longer a hard cut-out.

## Decision

While F1 holds, Alloy blends every part the engine would blend, foliage included, and leaves making stock content look better to content.

## Consequences

Soft-alpha leaves now blend, which costs frame time in forests. Turned down: cut-out leaves with the reported placeables special-cased, which no texture measurement could tell apart. No migration: nothing stored changes.

## Guard

The see-through approved-examples self-check, run by the demo boot, fails when a soft-alpha diffuse classifies as anything but blended.
