# Barefoot Footsteps (2DA)

!!! info "Good to know first"
    You should recognize Neverwinter Nights `.2da` tables — specifically `footstepsounds.2da`, `surfacemat.2da`, and the `parts_*.2da` armor/body part tables.

Stock NWN:EE does not ship with barefoot footstep audio, and the engine does not check footwear when playing footsteps. CX extends `footstepsounds.2da` and `parts_*.2da` with an optional `Barefoot` column so servers and haks can supply per-surface barefoot audio (wood, stone, dirt, grass, mud, snow, puddles, and any custom `surfacemat.2da` surface) for bare-footed characters.

**One table works everywhere:** Vanilla clients silently ignore extra 2DA columns, and servers that do not add a `Barefoot` column get zero behaviour change.

## How it works

1. **Audio redirect (`footstepsounds.2da`):** Add a `Barefoot` column pointing each applicable footstep row (such as `0` `normal` or `1` `large`) to a full replacement row in `footstepsounds.2da`.
2. **Barefoot detection (`parts_*.2da`):** Mark which visual body/armor parts represent bare feet vs. footwear — or skip editing `parts_*.2da` altogether to use stock NWN's bare-foot fallback (`parts_foot` row `1`).

Because the redirect targets a full `footstepsounds.2da` row, every ground material in `surfacemat.2da` gets its own 3 variations (`Dirt0..2`, `Wood0..2`, `Stone0..2`, `Water0..2`, `Carpet0..2`, `Metal0..2`, `Puddles0..2`, `Leaves0..2`, `Sand0..2`, `Snow0..2`, plus any custom `Name` columns you add such as `Mud0..2` or `Parquet0..2`).

## 1. Extending `footstepsounds.2da`

Add a `Barefoot` column holding the target row index in `footstepsounds.2da`, or `****` for rows with no barefoot variant (such as `dragon`, `hoof`, `horse`, or `feather_wing`):

```text
2DA V2.0

           Label            Barefoot   Dirt0..2          Wood0..2          Stone0..2          ...
0          normal           18         fs_dirt_hard1..3  fs_wood_hard1..3  fs_stone_hard1..3  ...
1          large            19         fs_stomp1..3      fs_stomp1..3      fs_stomp1..3       ...
2          dragon           ****       fs_dragon1..3     fs_dragon1..3     fs_dragon1..3      ...
3          soft             ****       fs_dirt_soft1..3  fs_wood_soft1..3  fs_stone_soft1..3  ...
...
18         normal_barefoot  ****       fs_dirt_bare1..3  fs_wood_bare1..3  fs_stone_bare1..3  ...
19         large_barefoot   ****       fs_dirt_lbare1..3 fs_wood_lbare1..3 fs_stone_lbare1..3 ...
```

Good to know:

- **Weather footsteps follow automatically:** Under Alloy's weather system, rain-wet (`Puddles0..2`) and lying-snow (`Snow0..2`) footsteps resolve through the same `Barefoot` redirect.
- **Stealth:** The engine forces sneaking steps to row `3` (`soft`) before barefoot redirection runs. Leave row `3`'s `Barefoot` cell as `****` to keep sneaking on `soft`, or point it at a dedicated quiet-barefoot row.
- **Custom ground materials:** The engine constructs the column name dynamically from `surfacemat.2da`'s `Name` column plus `0`, `1`, or `2`. Stock `surfacemat.2da` leaves `Mud` (row `13`) with `Name = ****`; giving it a `Name` (e.g. `Mud`) and adding `Mud0` / `Mud1` / `Mud2` columns to `footstepsounds.2da` lets both shod and barefoot rows play distinct mud sounds.
- **Non-part creatures and polymorphs:** Barefoot detection runs only when `appearance.2da` has `MODELTYPE == P`, so monsters and polymorphed PCs never pick up stale humanoid body parts.

## 2. Defining barefoot parts in `parts_*.2da`

### Explicit mode (custom haks & skinmesh servers)

Add a `Barefoot` column to **any** of the 12 `parts_*.2da` tables (`parts_foot.2da`, `parts_robe.2da`, `parts_pelvis.2da`, `parts_chest.2da`, `parts_shin.2da`, `parts_legs.2da`, `parts_belt.2da`, `parts_neck.2da`, `parts_forearm.2da`, `parts_bicep.2da`, `parts_shoulder.2da`, `parts_hand.2da`):

| Value | Meaning |
| --- | --- |
| `****` | Neutral — ignored (default if column is absent) |
| `1` | Bare feet present |
| `0` | Footwear present (**overrides `1`**) |

CX evaluates the creature's active visible parts using the engine's own rules (armor parts `< 3` or `255` fall back to body parts; parts hidden by an active `parts_robe.2da` row's `HIDE*` columns are skipped). If any active part votes `0`, the creature is shod; otherwise if any active part votes `1`, the creature is barefoot.

This fits both part-based and skinmesh character setups:

- **Classic part-based servers (stock / CEP):** Tag bare-foot rows `1` and boots/shoes `0` in `parts_foot.2da`.
- **Single-slot skinmesh servers** (where one slot such as `FOOTR` carries paired footwear skinmeshes while `FOOTL` is unused or hidden by `parts_robe.2da`): tag bare-foot rows `1`, shoe/boot rows `0`, and unrelated rows `****` in `parts_foot.2da`.
- **Layered skinmesh servers** (bare body always loaded in `pelvis` or `chest`, with optional shoes overlaid in `footr` or full-body outfits in `robe`): tag the bare body mesh `1` and shoe or booted-robe overlays `0`. Shoes (`0`) override the bare body (`1`), and a full-body barefoot robe (`1`) that hides `FOOTR`/`FOOTL` via `HIDEFOOTR`/`HIDEFOOTL` drops any hidden boot's `0` vote.

!!! warning "Column order in `parts_robe.2da`"
    Always append `Barefoot` **after** all `HIDE*` columns (`HIDEFOOTR`..`HIDEHEAD`) in `parts_robe.2da`. The engine reads `parts_robe.2da`'s hide flags by positional column index (`2..19`), so inserting a column before them breaks part hiding.

### Stock fallback (zero `parts_*.2da` edits)

If `footstepsounds.2da` has a `Barefoot` column and **none** of the 12 `parts_*.2da` tables declares a `Barefoot` column, CX falls back to stock NWN's bare-foot convention: a part-based creature is barefoot when at least one foot part (`RFOOT`/`LFOOT`) is visible and every visible foot part is row `1`.

For the technical contract, see [`docs/spec/barefoot-footsteps.md`](https://github.com/nwncxee/cx/blob/main/docs/spec/barefoot-footsteps.md).
