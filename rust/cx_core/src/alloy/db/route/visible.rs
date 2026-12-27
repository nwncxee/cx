//! The visible set: per class, as they stand in the order, the slots a pass has to ask at all. It is built from the area index and
//! stands for as long as no plane of the camera moved far, so its caller still asks each slot whether it is in view.

use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::Ordering::Relaxed;

use super::{Pass, binds, flags, sphere_in_view};
use crate::alloy::db::box_grid::{Bounds, BoxGrid, Plane, reaches};
use crate::alloy::db::kept::Kept;
use crate::alloy::db::order::{CLASSES, Order, has_box};
use crate::alloy::db::seats::SeatView;
use crate::alloy::renderer_scene::{
    NEVER_CULL, ROUTE_SLACK_UNITS, SCENE_ALLOY_CLASS_COUNT, SceneBox, SceneCullPlane, VIS_DRIFT_UNITS, VIS_WHY_FULL, VIS_WHY_REUSED,
    audit_slice, box_in_frustum, has_valid_box, sort_cut_and_mark_visible, vis_drifted, vis_verdict,
};

const _: () = assert!(CLASSES == SCENE_ALLOY_CLASS_COUNT);
/// Routed parts, by the running mean, from which a pass with a quarter of them is one that lost its set.
const COLLAPSE_FROM: i32 = 400;

/// What C# reads of the visible set. The totals are for it to take and to clear.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Books {
    /// The last pass walked the whole order.
    pub whole: i32,
    /// How the set in hand was got the last time it was asked for: `VIS_WHY_*`.
    pub why: i32,
    /// The frame it was built in.
    pub built: i32,
    pub count: i32,
    pub from: [i32; CLASSES],
    pub to: [i32; CLASSES],
    /// The running mean of the solid parts routed.
    pub mean: i32,
    /// Where the audit goes on, in the order.
    pub audit_at: i32,
    pub builds: i64,
    /// Slots the builds from the index had, what they trimmed of their cells, and what they took whole.
    pub indexed: i64,
    pub trimmed: i64,
    pub enclosed: i64,
    pub slices: i64,
    pub box_only: i64,
    pub collapses: i64,
    pub misses: i64,
}

/// What the audit of a pass found.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Audit {
    /// Slots in view that the set does not have, and the first of them.
    pub missed: i32,
    pub first: i32,
    /// What of the order was looked through, and how many parts were routed.
    pub from: i32,
    pub to: i32,
    pub routed: i32,
    pub collapsed: u8,
}

/// What a set was built under.
#[derive(Clone, Copy, PartialEq)]
struct Under {
    whole: i32,
    enroll: i32,
    epoch: i32,
}

pub struct Visible {
    books: Kept<Books>,
    slots: Kept<[i32]>,
    other: Vec<i32>,
    /// By slot, the set it was last in.
    mark: Vec<i32>,
    /// The number of the set in hand, 0 before the first.
    set: i32,
    planes: Kept<[Plane; 6]>,
    under: Option<Under>,
    movers: i32,
    classes: i32,
}

fn planes_of(p: &[Plane; 6]) -> [SceneCullPlane; 6] {
    p.map(|p| SceneCullPlane { nx: p.normal[0], ny: p.normal[1], nz: p.normal[2], offset: p.offset })
}

fn box_of(b: &Bounds) -> SceneBox {
    SceneBox { min_x: b.min[0], min_y: b.min[1], min_z: b.min[2], max_x: b.max[0], max_y: b.max[1], max_z: b.max[2] }
}

impl Visible {
    pub(super) fn new(n: usize) -> Self {
        Self {
            books: Kept::new(Books { whole: 1, ..Books::default() }),
            slots: Kept::all(0, n),
            other: vec![0; n],
            mark: vec![0; n],
            set: 0,
            planes: Kept::new([Plane::default(); 6]),
            under: None,
            movers: 0,
            classes: 0,
        }
    }

    pub fn books(&self) -> *mut Books {
        self.books.lent()
    }

    pub fn slots(&self) -> *const i32 {
        self.slots.lent()
    }

    /// The planes the set was built for.
    pub fn planes(&self) -> *const [Plane; 6] {
        self.planes.lent()
    }

    pub(super) fn forget(&mut self) {
        self.under = None;
    }

    pub(super) fn is_whole(&self) -> bool {
        self.books.whole != 0
    }

    /// The slots of a class.
    pub(super) fn class(&self, cls: usize) -> &[i32] {
        self.slots.get(self.books.from[cls] as usize..self.books.to[cls] as usize).unwrap_or(&[])
    }

    /// Brings the set up to date for a pass, or says that it walks every slot. True when it was built anew.
    ///
    /// # Safety
    /// As `Route::pass`.
    pub(super) unsafe fn prepare(&mut self, p: &Pass, order: &Order, grid: &mut BoxGrid, seats: &SeatView) -> bool {
        // the audit of the tables asks every slot, and any set narrows what it can reach
        let whole = !p.has(flags::LISTED | flags::PERSPECTIVE) || p.has(flags::POLL);
        self.books.whole = whole.into();
        if whole {
            return false;
        }
        let b = *order.books();
        let under = Under { whole: b.whole, enroll: p.enroll, epoch: p.epoch };
        // somebody has no record yet, or a texture went from under one: whoever that is, he is looked at wherever he stands
        let anew = self.under != Some(under) || p.has(flags::STALE);
        let why = vis_verdict(anew, vis_drifted(p.eye, &planes_of(&p.planes), &planes_of(&self.planes)) || self.movers != b.movers);
        self.books.why = why;
        if why == VIS_WHY_REUSED {
            if core::mem::replace(&mut self.classes, b.classes) != b.classes && self.books.count > 0 {
                self.cut(self.books.count as usize, order);
            }
            return false;
        }
        (self.under, self.movers, self.classes) = (Some(under), b.movers, b.classes);
        (self.books.built, self.books.builds) = (p.frame, self.books.builds + 1);
        *self.planes = p.planes;
        if why == VIS_WHY_FULL {
            // SAFETY: as said.
            unsafe { self.build_whole(p, order, seats) };
            return true;
        }
        let movers = order.moving();
        self.slots[..movers.len()].copy_from_slice(movers);
        let slack = ROUTE_SLACK_UNITS + VIS_DRIFT_UNITS;
        let (enclosed, n) = grid.query_packed(&p.planes, slack, &mut self.slots, movers.len());
        self.books.enclosed += (enclosed - movers.len()) as i64;
        // SAFETY: as said.
        let kept = unsafe { self.trim(p, enclosed, n, slack) };
        self.books.trimmed += (n - kept) as i64;
        self.books.indexed += kept as i64;
        self.cut(kept, order);
        true
    }

    /// Keeps of the slots from `from` to `n` those whose own box is in view: a cell has a box around all of its own.
    unsafe fn trim(&mut self, p: &Pass, from: usize, n: usize, slack: f32) -> usize {
        let planes = planes_of(&p.planes);
        let mut to = from;
        for k in from..n {
            let i = self.slots[k] as usize;
            // SAFETY: the grid was made for as many slots as the tables have, and refuses any past them.
            let (b, radius) = unsafe { (box_of(&*(*p.columns).world_box.add(i).cast()), (*p.sphere.add(i))[3]) };
            let binds = has_valid_box(&b) && radius.is_finite() && radius < NEVER_CULL;
            if !binds || box_in_frustum(&planes, &b, slack) {
                self.slots[to] = i as i32;
                to += 1;
            }
        }
        to
    }

    /// Puts the first `n` slots in the order they are drawn in, and cuts them by class.
    fn cut(&mut self, n: usize, order: &Order) {
        self.set = next(self.set);
        let b = &mut *self.books;
        let n = sort_cut_and_mark_visible(
            &mut self.slots, &mut self.other, n, order.rank(), &order.books().to, &mut b.from, &mut b.to, &mut self.mark, self.set,
        );
        b.count = n as i32;
    }

    /// Every slot a pass could want while the set stands, asked one by one.
    unsafe fn build_whole(&mut self, p: &Pass, order: &Order, seats: &SeatView) {
        self.set = next(self.set);
        let b = order.books();
        let mut n = 0;
        for cls in 0..CLASSES {
            self.books.from[cls] = n as i32;
            for &slot in order.order().get(b.from[cls] as usize..b.to[cls] as usize).unwrap_or(&[]) {
                let i = slot as usize;
                // SAFETY: a slot of the order is one the tables have.
                unsafe {
                    if p.held.add(i).read() == 0 {
                        continue;
                    }
                    let g = &*seats.gate.add(i);
                    if order.mover((*seats.part.add(i)).load(Relaxed))
                        || g.rec_gen.load(Relaxed) != p.epoch
                        || g.rec_enroll.load(Relaxed) != g.enroll.load(Relaxed)
                        || g.tex_stale.load(Relaxed) != 0
                        || sphere_in_view(&p.planes, &*p.sphere.add(i), VIS_DRIFT_UNITS)
                    {
                        self.slots[n] = slot;
                        self.mark[i] = self.set;
                        n += 1;
                    }
                }
            }
            self.books.to[cls] = n as i32;
        }
        self.books.count = n as i32;
    }

    /// Did the pass, which routed so many solid parts, lose its set, and is there a slot in view that the set does not have? That is
    /// a part that flickers. A 64th of the order is looked through each time, and all of it when the pass has far fewer than usual.
    pub(super) unsafe fn audit(&mut self, p: &Pass, order: &Order, seats: &SeatView, routed: i32) -> Audit {
        if self.is_whole() {
            return Audit::default();
        }
        let b = &mut *self.books;
        let collapsed = b.mean > COLLAPSE_FROM && routed.saturating_mul(4) < b.mean;
        b.mean = if b.mean == 0 { routed } else { (b.mean * 7 + routed) / 8 };
        b.collapses += i64::from(collapsed);
        let count = order.books().count;
        let mut found = Audit { first: -1, routed, collapsed: collapsed.into(), ..Audit::default() };
        if self.set == 0 || count <= 0 {
            return found;
        }
        if collapsed {
            found.to = count;
        } else {
            let part = audit_slice(count, b.audit_at);
            (found.from, found.to, b.audit_at) = (part.from, part.to, part.next_at);
            b.slices += 1;
        }
        for &slot in &order.order()[found.from as usize..found.to as usize] {
            let i = slot as usize;
            // SAFETY: a slot of the order is one the tables have.
            unsafe {
                if p.held.add(i).read() == 0 || (*seats.gate.add(i)).rec_gen.load(Relaxed) != p.epoch || self.mark[i] == self.set {
                    continue;
                }
                let sphere = &*p.sphere.add(i);
                if !sphere_in_view(&p.planes, sphere, 0.0) {
                    continue;
                }
                // out of view by its own box, which the build trims by: counted, for it shows when more is trimmed than ought to be
                let own = &*(*p.columns).world_box.add(i).cast::<Bounds>();
                let away = has_box(own) && !reaches(&p.planes, own, ROUTE_SLACK_UNITS);
                let still = !order.mover((*seats.part.add(i)).load(Relaxed));
                if away && (binds(own, sphere) || still) {
                    b.box_only += 1;
                    continue;
                }
            }
            if found.missed == 0 {
                found.first = slot;
            }
            found.missed += 1;
        }
        b.misses += i64::from(found.missed);
        found
    }
}

/// The number after `set`, which is never none's.
fn next(set: i32) -> i32 {
    match set.wrapping_add(1) {
        0 => 1,
        n => n,
    }
}
