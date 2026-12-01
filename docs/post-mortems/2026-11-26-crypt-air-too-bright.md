# Post-mortem: the crypt's misty floor lit twice too bright, and the first fix broke another example

## Impact

No player saw it: the fault lived only on PR #430, which had not merged. On 2026-11-26 the misty floor of a live crypt read about 2.2 times as bright with the air on as with it off, where the approved example J2 on CX-709 allows 1.5. Lighting the dust and the mist was blocked for most of that day, over six fix rounds on CX-709.

## Timeline

- 2026-11-26: a live run of the airdust showcase crypt logs the misty floor at 2.18 to 2.24 times its brightness without the air. J2 is pinned red from those logged lamps, ambient and fog amount (4da5fd92).
- 2026-11-26: earlier rounds change the lamp term without a test that reads what the live client read. Each looks right in its own measure and leaves the live number where it was.
- 2026-11-26 09:19 UTC: round 5 gets the twin to read 2.21, matching the live client. Its fix, a quarter-strength Henyey–Greenstein phase on the dust's lamps, turns J2 green but turns the approved example F4 red (0.0028 against 0.0062), so the fix is dropped.
- 2026-11-26 09:19 UTC: round 6 is sent after the remaining gap of about 100 times. A missing quarter could explain a factor of 4 at most.
- 2026-11-26 14:46 UTC: round 6 finds two causes and pins each red. The dust lit by a falloff of its own instead of the engine's attenuation, and with shadows off the light feed latched a fallback pair (eb754063).
- 2026-11-26: the fixes land (49b11908, c2d2aee7). J2 reads 1.43 on average, F4 0.64 and G2 1.85 hundredths, all green.

## Detection

A live run measured the floor with the air on and off, and the comparison went in a log. The first live reading caught the fault. Finding its cause took most of a day, because for several rounds no test read the number the live client read.

## Causes

- The dust and the mist lit by a lamp curve of their own, `(1 - d/r)²`, and not the engine's: one minus the squared share of the cutoff reach, over the attenuation pair the engine latches. At the shipped settings the engine's curve lays about a tenth of what the air's laid.
- With shadows off, the light feed never latched the engine's lighting settings. It fell back to reach 1 and the attenuation pair (1, 1), where shadows on latched (0.410, 136.3). The shadows switch gated the whole read, not just the frame edge.
- The rounds before round 5 fixed against measures of their own. A fix that moved those measures without moving the live number looked like progress.

## Earlier incidents

- None found: searched the cx wiki for "lamp", "attenuation", "brighter" and "twin". This is the first post-mortem on the wiki.

## Lessons

- Went well: J2 was pinned from the live client's own log, not from an estimate. That made it possible to see that a fix moved the wrong number.
- Went well: F4 refused the quarter-phase fix, and the approved example was kept rather than lowered.
- Went badly: the fixes started before the test read the live number. Once the twin matched the live client, the cause took one round.
- Went badly: the same lamp curve was copied into sibling stages, so the fault may live on in the motes and the volumetric fog.

## Follow-ups

- Check the motes and the volumetric fog for the same fault: CX-765
- A rule that a fix waits on a test reproducing the live number, and that a stage no golden runs is untested: CX-766
