//! Which water surfaces lie at a world XY (`managed/Alloy/Pass/FluidWater.WaterGrid.cs`).
//!
//! An area holds thousands of objects and a few dozen water boxes, and the wetness and buoyancy steps ask every
//! frame which box each object stands in. This files the boxes under a square grid over their union once per area,
//! as the usual pair of arrays: `starts[c]..starts[c + 1]` are cell `c`'s entries in `items`. The caller reads the
//! arrays itself, through the same [`WaterGridHead::cell`] arithmetic, so a lookup costs no call.

use super::fluid_water::WaterSliceBand;

/// Cells per side.
pub const WATER_GRID_RES: usize = 64;
/// Entries `starts` holds: one per cell and the end of the last.
pub const WATER_GRID_STARTS: usize = WATER_GRID_RES * WATER_GRID_RES + 1;

/// World XY to grid cell: `(x - origin_x) * inv_x`, truncated, and off the grid outside `[0, WATER_GRID_RES)`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct WaterGridHead {
    pub origin_x: f32,
    pub origin_y: f32,
    pub inv_x: f32,
    pub inv_y: f32,
}

impl WaterGridHead {
    /// The cell a point falls in, or `None` off the grid and for a coordinate that is not a number.
    #[must_use]
    pub fn cell(&self, x: f32, y: f32) -> Option<usize> {
        let (fx, fy) = ((x - self.origin_x) * self.inv_x, (y - self.origin_y) * self.inv_y);
        let res = WATER_GRID_RES as f32;
        if fx >= 0.0 && fx < res && fy >= 0.0 && fy < res {
            Some(fy as usize * WATER_GRID_RES + fx as usize)
        } else {
            None
        }
    }
}

/// A box grown by `pad`, as (min x, max x, min y, max y); `None` when it is not finite or holds no point.
fn grown(b: &WaterSliceBand, pad: f32) -> Option<[f32; 4]> {
    let r = [b.min_x - pad, b.max_x + pad, b.min_y - pad, b.max_y + pad];
    (r.iter().all(|v| v.is_finite()) && r[0] <= r[1] && r[2] <= r[3]).then_some(r)
}

/// First and last cell of a grown box, per axis. Its corners are inside the grid the union sized, and the cell
/// arithmetic never decreases with the coordinate, so every point of the box falls between the two.
fn span(head: &WaterGridHead, r: &[f32; 4]) -> [usize; 4] {
    let last = WATER_GRID_RES - 1;
    [
        (((r[0] - head.origin_x) * head.inv_x) as usize).min(last),
        (((r[1] - head.origin_x) * head.inv_x) as usize).min(last),
        (((r[2] - head.origin_y) * head.inv_y) as usize).min(last),
        (((r[3] - head.origin_y) * head.inv_y) as usize).min(last),
    ]
}

/// File `boxes`, each grown by `pad` on all four sides, and return the entries that takes. When `items` is too
/// short for them nothing useful is written, and the caller asks again with that much room. A cell lists its boxes in
/// ascending index, the order a plain walk over `boxes` meets them. `None` for a `starts` of the wrong length.
pub fn water_grid_build(
    boxes: &[WaterSliceBand],
    pad: f32,
    starts: &mut [u32],
    items: &mut [u32],
) -> Option<(WaterGridHead, usize)> {
    if starts.len() != WATER_GRID_STARTS {
        return None;
    }
    starts.fill(0);
    let mut u = [f32::MAX, f32::MIN, f32::MAX, f32::MIN];
    for r in boxes.iter().filter_map(|b| grown(b, pad)) {
        u = [u[0].min(r[0]), u[1].max(r[1]), u[2].min(r[2]), u[3].max(r[3])];
    }
    if u[0] > u[1] {
        return Some((WaterGridHead::default(), 0));
    }
    // the extra metre keeps the far edge inside the last cell and a flat union off a division by zero
    let head = WaterGridHead {
        origin_x: u[0],
        origin_y: u[2],
        inv_x: WATER_GRID_RES as f32 / (u[1] - u[0] + 1.0),
        inv_y: WATER_GRID_RES as f32 / (u[3] - u[2] + 1.0),
    };

    let mut need = 0usize;
    for r in boxes.iter().filter_map(|b| grown(b, pad)) {
        let [x0, x1, y0, y1] = span(&head, &r);
        for y in y0..=y1 {
            for c in &mut starts[y * WATER_GRID_RES + x0..=y * WATER_GRID_RES + x1] {
                *c += 1;
            }
        }
        need += (x1 - x0 + 1) * (y1 - y0 + 1);
    }
    if need > items.len() || u32::try_from(need).is_err() {
        starts.fill(0);
        return Some((head, need));
    }

    // counts to cell ends, then filled from the back so each cell's start is what remains
    let mut end = 0u32;
    for c in starts.iter_mut() {
        end += *c;
        *c = end;
    }
    for (i, r) in boxes.iter().enumerate().rev().filter_map(|(i, b)| grown(b, pad).map(|r| (i, r))) {
        let [x0, x1, y0, y1] = span(&head, &r);
        for y in y0..=y1 {
            for c in &mut starts[y * WATER_GRID_RES + x0..=y * WATER_GRID_RES + x1] {
                *c -= 1;
                items[*c as usize] = i as u32;
            }
        }
    }
    Some((head, need))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use alloc::vec::Vec;

    const PAD: f32 = 0.15;

    fn band(min_x: f32, max_x: f32, min_y: f32, max_y: f32) -> WaterSliceBand {
        WaterSliceBand { min_x, max_x, min_y, max_y, water_z: 0.0 }
    }

    fn build(boxes: &[WaterSliceBand]) -> (WaterGridHead, Vec<u32>, Vec<u32>) {
        let mut starts = vec![0u32; WATER_GRID_STARTS];
        let (_, need) = water_grid_build(boxes, PAD, &mut starts, &mut []).unwrap();
        let mut items = vec![0u32; need];
        let (head, again) = water_grid_build(boxes, PAD, &mut starts, &mut items).unwrap();
        assert_eq!(need, again);
        assert_eq!(starts[WATER_GRID_STARTS - 1] as usize, need);
        (head, starts, items)
    }

    fn holds(b: &WaterSliceBand, x: f32, y: f32) -> bool {
        !(x < b.min_x - PAD || x > b.max_x + PAD || y < b.min_y - PAD || y > b.max_y + PAD)
    }

    #[test]
    fn every_box_a_point_is_in_is_listed_in_order() {
        // overlapping, stacked, tiny, far apart and off the origin; the walk over all boxes is the oracle
        let boxes = [
            band(-40.0, -20.0, 5.0, 15.0),
            band(0.0, 320.0, 0.0, 10.0),
            band(0.0, 320.0, 0.0, 10.0),
            band(100.0, 100.3, 200.0, 200.2),
            band(95.0, 130.0, 8.0, 210.0),
        ];
        let (head, starts, items) = build(&boxes);
        let mut met = 0;
        let mut ask = |x: f32, y: f32| {
            let cell: &[u32] = match head.cell(x, y) {
                Some(c) => &items[starts[c] as usize..starts[c + 1] as usize],
                None => &[],
            };
            assert!(cell.windows(2).all(|w| w[0] < w[1]));
            let want: Vec<u32> = (0..boxes.len() as u32).filter(|&i| holds(&boxes[i as usize], x, y)).collect();
            let got: Vec<u32> = cell.iter().copied().filter(|&i| holds(&boxes[i as usize], x, y)).collect();
            assert_eq!(got, want, "at ({x}, {y})");
            met += want.len();
        };
        for i in 0..400 {
            for j in 0..250 {
                ask(i as f32 * 1.03 - 50.0, j as f32 * 0.97 - 10.0);
            }
        }
        for b in &boxes {
            for x in [b.min_x - PAD, b.max_x + PAD] {
                for y in [b.min_y - PAD, b.max_y + PAD] {
                    ask(x, y);
                }
            }
        }
        assert!(met > 1000);
    }

    #[test]
    fn dry_ground_lists_nothing() {
        let (head, starts, items) = build(&[band(0.0, 10.0, 0.0, 10.0), band(300.0, 310.0, 300.0, 310.0)]);
        let c = head.cell(150.0, 150.0).unwrap();
        assert_eq!(starts[c], starts[c + 1]);
        assert_eq!(head.cell(-5.0, 5.0), None);
        assert_eq!(head.cell(f32::NAN, 5.0), None);
        assert!(items.len() < 40);
    }

    #[test]
    fn broken_boxes_and_buffers_are_refused() {
        let mut starts = vec![7u32; WATER_GRID_STARTS];
        assert_eq!(water_grid_build(&[], PAD, &mut starts, &mut []), Some((WaterGridHead::default(), 0)));
        assert!(starts.iter().all(|&s| s == 0));
        assert_eq!(WaterGridHead::default().cell(3.0, 3.0), Some(0), "an empty grid's one cell lists nothing");
        assert_eq!(water_grid_build(&[], PAD, &mut starts[1..], &mut []), None);

        let broken = [band(f32::NAN, 1.0, 0.0, 1.0), band(5.0, 1.0, 0.0, 1.0), band(0.0, 2.0, 0.0, 2.0)];
        let (_, _, items) = build(&broken);
        assert!(items.iter().all(|&i| i == 2));

        let mut short = [0u32; 3];
        let (_, need) = water_grid_build(&broken, PAD, &mut starts, &mut short).unwrap();
        assert!(need > 3 && starts.iter().all(|&s| s == 0) && short == [0; 3]);
    }
}
