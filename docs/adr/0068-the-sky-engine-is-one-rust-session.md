# ADR-0068: The sky engine is one Rust session

Category: Architecture.

## Status

Accepted 2026-12-21.

## Context

- F1: On 2026-12-21 the content translator rewrote every `uniform` declaration it read in a hosted stage, so a block written out in `cx_se_block.glsl` did not reach the compiler as written; a macro the translator does not expand did.
- F2: A server's sky lines arrive as session policy (`sky.*`), the player's knob (`sky.engine`) and `/sky` lines arrive from the player, and the renderer asks once a frame whether to draw. Three writers and one reader of the same state.
- F3: A weather script can send a line a minute, and a player trying a look locally needs it to stay put while the server keeps sending.
- F4: The engine's text is CX's own, while the vanilla bridge (`alloy.vanillabridge`, `alloy.native`) is a player's switch and may be off.

## Decision

All sky state lives in one Rust `SkySession` (`cx_core::alloy::sky`) behind `cx_host`: the server's lines, the player's local lines, the mode and the failure latch. C# forwards lines and asks `On`; it keeps no copy. A local line overrides the server's line for the same key until `/sky clear`, and the server's line is still checked and kept underneath. The block is declared through the `CX_SKY_DECL` macro rather than a new `ContentStage` rule for hosted blocks. The engine's text resolves from the embedded copy whatever the bridge's knobs say, with a content `.shd` of the same name still winning (ADR-0024). A build failure latches until a module change, a device loss or an `alloy.native` edit.

## Consequences

The C# side is a thin bridge, and Rust tests cover the override, release and latch rules without a device. The macro is a convention a second hosted block would have to copy; a `ContentStage` rule would serve both, and was turned down while there is one. A failed build stays failed for the module even if the player flips the knob, which trades a retry for a frame that never stutters on a compile. No migration: nothing stored changes.

## Guard

In `rust/cx_core/src/alloy/sky/tests.rs`, `a_local_line_overrides_the_server_until_it_is_cleared` fails when a local line stops overriding the server's or `/sky clear` stops handing it back, and `the_switch_and_the_latch_decide_whether_the_engine_draws` fails when the mode or the latch stops deciding. `SkyEngine.SelfCheck` fails when the block's size disagrees across C#, Rust and the GLSL. The `sky-schema` gate fails when the generated block layout is stale.
