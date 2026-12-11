# Barefoot footsteps (`footstepsounds.2da` / `parts_*.2da`)

Servers and haks can opt into per-surface barefoot footstep sounds by adding an optional `Barefoot` column to `footstepsounds.2da`, and optionally a tri-state `Barefoot` column to any `parts_*.2da` table. Clients without CX — and servers that do not add the column — are completely unaffected.

## 1. Redirecting rows in `footstepsounds.2da`

Add a `Barefoot` column whose value is the target row index in `footstepsounds.2da` (or `****` for rows that have no barefoot variant, such as `dragon`, `hoof`, `horse`, or `feather_wing`):

```text
           Label            Barefoot   Dirt0..2          Wood0..2          Stone0..2          ...
0          normal           18         fs_dirt_hard1..3  fs_wood_hard1..3  fs_stone_hard1..3  ...
1          large            19         fs_stomp1..3      fs_stomp1..3      fs_stomp1..3       ...
2          dragon           ****       fs_dragon1..3     ...
3          soft             ****       fs_dirt_soft1..3  fs_wood_soft1..3  fs_stone_soft1..3  ...
...
18         normal_barefoot  ****       fs_dirt_bare1..3  fs_wood_bare1..3  fs_stone_bare1..3  ...
19         large_barefoot   ****       fs_dirt_lbare1..3 fs_wood_lbare1..3 fs_stone_lbare1..3 ...
```

- Because the target is a full `footstepsounds.2da` row, every surface material in `surfacemat.2da` (`Dirt`, `Wood`, `Stone`, `Water`, `Carpet`, `Metal`, `Puddles`, `Leaves`, `Sand`, `Snow`, and any custom `surfacemat.2da` `Name` columns such as `Mud` or `Parquet`) gets its own 3 variations.
- Weather wet-puddle (`Puddles0..2`) and snow (`Snow0..2`) footsteps use the same redirected row.
- **Stealth**: the engine forces stealth steps to row `3` (`soft`) before barefoot redirection runs. Leave row `3`'s `Barefoot` cell as `****` to keep sneaking on `soft`, or point it to a dedicated quiet-barefoot row.

## 2. Marking barefoot parts in `parts_*.2da`

Barefoot detection runs only on part-based creatures (`appearance.2da` `MODELTYPE == P`), so polymorphed or non-part creatures never misfire on stale body parts.

### Explicit mode (recommended for custom haks and skinmesh servers)

Add a `Barefoot` column to any of the 12 `parts_*.2da` tables (`parts_foot.2da`, `parts_robe.2da`, `parts_pelvis.2da`, `parts_chest.2da`, `parts_shin.2da`, `parts_legs.2da`, `parts_belt.2da`, `parts_neck.2da`, `parts_forearm.2da`, `parts_bicep.2da`, `parts_shoulder.2da`, `parts_hand.2da`) with tri-state values:

| Cell | Meaning |
| --- | --- |
| `****` | Neutral (ignored) |
| `1` | Bare feet present |
| `0` | Footwear present (**overrides `1`**) |

Active parts follow the engine's own `CreateBodyParts` rules (armor parts `< 3` or `255` fall back to body parts; parts hidden by `parts_robe.2da` `HIDE*` columns are skipped). If any active part votes `0`, the creature is shod; otherwise if any active part votes `1`, the creature is barefoot.

This supports every common server layout:

- **Classic part-based servers**: tag bare foot rows `1` and boot/shoe rows `0` in `parts_foot.2da`.
- **Single-slot skinmesh servers** (e.g. paired footwear in `FOOTR` with `FOOTL` unused or hidden by `parts_robe.2da`): tag bare-foot rows `1`, shoe/boot rows `0`, and unrelated rows `****` in `parts_foot.2da`.
- **Layered skinmesh servers** (bare body in `pelvis`/`chest` + optional footwear overlay in `footr` or full-body outfits in `robe`): tag the bare body row `1` and shoe/booted-robe rows `0` (`0` overrides `1`, and a full-body barefoot robe that hides `FOOTR`/`FOOTL` via `HIDEFOOTR`/`HIDEFOOTL` drops any hidden boot's `0` vote).

> [!IMPORTANT]
> When adding `Barefoot` to `parts_robe.2da`, append it **after** all `HIDE*` columns (`HIDEFOOTR`..`HIDEHEAD`). The engine reads `parts_robe.2da`'s `HIDE*` flags by positional column index (`2..19`).

### Stock fallback (zero `parts_*.2da` edits)

If `footstepsounds.2da` has a `Barefoot` column and **none** of the 12 `parts_*.2da` tables declares a `Barefoot` column, CX falls back to stock NWN's bare-foot convention: the creature is barefoot when at least one foot part (`RFOOT`/`LFOOT`) is visible and every visible foot part is row `1`.
