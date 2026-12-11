# ADR-0066: Extensions meet CX at named hook points

Category: Architecture.

## Status

Proposed 2026-12-11.

## Context

- F1: On 2026-12-09 the review of nwncxee/cx#610 asked for its plugin work to arrive in parts: the hook points and seams first, the native loader and its signing only after a security review or a sandboxed host, and the plugins in a repository of their own.
- F2: That review found a plugin whose start failed kept the callbacks it had registered, and found the plugin work changed what CX does with no plugin loaded.
- F3: Whatever host comes later, native or sandboxed, a feature outside CX needs one place where CX says "here, before this work, instead of it, after it".

## Decision

While F3 holds, CX exposes named hook points (`HookPoints`): each point runs its BEFORE callbacks, then at most one REPLACE in place of the work, then its AFTERs. Registration is open only while extensions start and closes for good. Every callback carries its owner, and an owner whose start fails is revoked whole. A point no one hooked costs its seam one inlined check. The frame points join the frame walk only when registration closes with something on them. No loader ships with this.

## Consequences

The points add nothing to a session that loads no extension: no frame registration, no allocation, no behaviour change. A later host (native after a security review, or sandboxed) only has to call `On`, `Revoke` and `Close`. Turned down: an open registry that accepts callbacks for the whole session, which would need a lock on every hot seam. No migration: nothing stored changes.

## Guard

`HookPoints.SelfCheck` fails when the before/replace/after order, a before's skip, the single replace, an owner's revoke or the closed registry stops behaving as this ADR says, or when closing with no frame point hooked wires anything to the frame walk.
