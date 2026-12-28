# ADR-0071 — The mesh arena grows in place

Category: Architecture.

## Status

Proposed 2026-12-28.

## Context

Every mesh is in one vertex buffer per format, and all their indices in one more, so that one bind serves a whole pass and a
draw is a base vertex. A Vulkan buffer has a fixed size. An arena that ran out of it made a longer buffer beside the old one, sent
every mesh again and let the old one go.

That needs one free run as large as the whole arena, on a card that is full just then: an area is loading. Evicting textures does
not make one. They leave holes in the allocator's blocks, and a block goes back to the driver only once nothing is in it. In #935
the 480 MiB of static vertices were to become 576. Evictions let go of more than 2 GiB of textures, the driver got none of it back,
and three areas were drawn without the meshes past the old end.

## Decision

- **A store's buffer is reserved once, for every record it may ever hold**, as a sparse residency buffer. A reservation is address
  space and takes no memory. The buffer's id and handle stay for as long as the device does.
- **Memory is bound to it from the front, a piece at a time**, as meshes are placed: pieces of 8 MiB, and where there is no room for
  one, halves of it down to 256 KiB. A piece comes from the allocator's ordinary blocks, so the holes of evicted textures
  serve.
- **What was found is kept.** A grow that comes up short keeps its pieces, asks for an eviction of what is still missing, and
  after a last refusal waits a period, as before.
- **Every submit after a bind waits for it**, on a timeline semaphore of the binds' own.
- **A device without sparse residency for buffers keeps the old way**, and with it the old limit.

Splitting each store into several buffers was the other way. It needs no optional feature, but each pass that draws from the arena
would sort its batches by buffer and bind more often, for a case that is rare.

## Consequences

Growing copies nothing, sends no mesh twice and never holds the arena twice.

The arena never gives memory back while the device lives, as before. Each store takes at least one piece, so a session with few
meshes holds up to 8 MiB for each format it uses.

A draw that names a vertex past the backed end reads undefined values and no other resource's memory.
