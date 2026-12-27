//! Meshes, their charted copies and the parts that draw them come and go through a long session, held against a table of who has what.

use super::*;
use crate::alloy::db::batches::audit::{KINDS, SHARES};
use crate::alloy::db::batches::keep::Turn;
use crate::alloy::db::order::tests::RECIPES;
use crate::graphics::tex_slots::shared::Cell;

/// Seats of the copies begin here, behind those of the meshes.
const COPIES: usize = 32;

/// Which mesh has a seat of the arena, and from where on it lies; 0 for none.
#[derive(Clone, Copy, Default, PartialEq)]
struct Mesh {
    id: u32,
    base: i32,
    /// The mesh that a copy is of, by its number.
    of: u32,
}

struct Session {
    s: Show,
    /// By recipe, its mesh and the copy that takes baked light.
    mesh: [Mesh; RECIPES],
    copy: [Mesh; RECIPES],
    recipe: [usize; N],
    made: u32,
    frame: i32,
}

impl Session {
    fn new() -> Self {
        let mut s = Self { s: Show::new(), mesh: Default::default(), copy: Default::default(), recipe: [0; N], made: 0, frame: 0 };
        s.s.flags = AREA | LEVELS | CHARTS;
        (0..RECIPES).for_each(|r| s.fill(r, true));
        s
    }

    /// A mesh nobody had before sits down at `seat`.
    fn load(&mut self, seat: usize) -> Mesh {
        self.made += 1;
        let m = Mesh { id: seat as u32 | self.made << 20, base: 1000 * self.made as i32, of: self.made };
        let first = [m.base, m.base + 60, m.base + 90];
        self.s.arena.row_made(seat).write(&Seen { id: m.id, count: [60, 30, 12], first, base: m.base, sig: u64::from(self.made), ..Seen::default() });
        m
    }

    /// Recipe `r` draws another mesh, which has the seat of the one before; its copy goes with it, or stays until the charter hears of it.
    fn fill(&mut self, r: usize, heard: bool) {
        if heard {
            self.uncopy(r);
        }
        self.mesh[r] = self.load(r + 1);
        self.s.w.seated.recipes.lent().range[r].set(self.mesh[r].id as i32);
        for p in 1..N {
            if self.recipe[p] == r && self.s.w.seated.db.seat[p] >= 0 {
                self.s.mark(p);
            }
        }
        self.s.w.seated.told();
        self.s.w.seated.still_moved();
    }

    /// What the charter writes for the batches.
    fn tell(&mut self, r: usize) {
        let sig = u64::from(self.copy[r].of);
        let row = Chart { sig, range: self.copy[r].id as i32, known: (self.copy[r].id != 0).into() };
        self.s.b.chart[r + 1] = row;
        self.s.plain.chart[r + 1] = row;
        self.s.keys.charts += 1;
    }

    fn uncopy(&mut self, r: usize) {
        if core::mem::take(&mut self.copy[r]).id != 0 {
            self.s.arena.row_made(COPIES + r).write(&Seen::default());
        }
        self.tell(r);
    }

    /// The copy's seat is another mesh's, and its row says nothing of it.
    fn evict(&mut self, r: usize) {
        if core::mem::take(&mut self.copy[r]).id != 0 {
            self.load(COPIES + r);
            self.s.keys.charts += 1;
        }
    }

    fn sit(&mut self, p: usize, r: usize, cls: u8, x: f32) {
        self.recipe[p] = r;
        let i = self.s.w.seated.sit(p, r as i32, cls);
        self.s.w.stand(p, x);
        self.s.w.built(i);
        self.s.w.seated.at.lit[i] = 1;
        self.set_changed(p);
        self.s.w.seated.told();
        self.s.w.seated.still_moved();
    }

    fn go(&mut self, p: usize) {
        self.s.w.seated.go(p);
        self.set_changed(p);
    }

    fn set_changed(&mut self, p: usize) {
        self.s.mark(p);
        self.s.keys.area.seats += 1;
        self.s.keys.view.seats += 1;
    }

    /// Everybody goes, and the meshes with them.
    fn leave(&mut self) {
        for p in 1..N {
            if self.s.w.seated.db.seat[p] >= 0 {
                self.go(p);
            }
        }
        self.s.area += 1;
        (0..RECIPES).for_each(|r| self.fill(r, true));
    }

    /// A frame; every draw is from the place of its part's own mesh, or of that mesh's copy, and the audit finds nothing.
    fn play(&mut self) -> Shown {
        for p in 1..N {
            if let Ok(i) = usize::try_from(self.s.w.seated.db.seat[p]) {
                let m = self.mesh[self.recipe[p]];
                self.s.rows[i] = Row {
                    range: m.id as i32,
                    base_vertex: m.base,
                    index_count: 60,
                    index_at: 2 * m.base as isize,
                    index_count1: 30,
                    index_at1: 2 * (m.base + 60) as isize,
                    tid: p as i32 % 3,
                    mode: TRIANGLES,
                    bakeable: (p % 3 != 0).into(),
                    item: p as i32,
                    ..Row::default()
                };
            }
        }
        let d = self.s.frame();
        for draw in &d.source {
            let part = self.s.w.seated.seats.tenant(draw.slot as usize).0 as usize;
            let r = self.recipe[part];
            let base = draw.base_vertex as i32;
            let copy = part % 3 != 0 && self.copy[r].id != 0 && self.copy[r].of == self.mesh[r].of;
            assert_eq!(base, if copy { self.copy[r].base } else { self.mesh[r].base }, "part {part} is drawn from another's place");
        }
        assert_eq!(self.audited(1), [0; KINDS]);
        d
    }

    /// Goes on with the audit for `shares` frames of the pass that was drawn last, and says what its last whole walk found.
    fn audited(&mut self, shares: usize) -> [i32; KINDS] {
        // SAFETY: numbers and pointers, of which the audit reads the frame alone.
        let mut route: route::Pass = unsafe { core::mem::zeroed() };
        // SAFETY: as above.
        let mut p: Pass = unsafe { core::mem::zeroed() };
        for _ in 0..shares {
            self.frame += 1;
            route.frame = self.frame;
            (p.route, p.kept) = (&raw const route, self.s.kept);
            // SAFETY: the tables of this session, and nobody writes them now.
            unsafe { self.s.b.audit(&p, &self.s.w.seated.recipes.lent().view()) };
        }
        core::array::from_fn(|k| self.s.b.audited(k).expect("a kind").1)
    }
}

#[test]
fn a_long_session_never_draws_a_mesh_that_was_handed_on() {
    let steps = if cfg!(miri) { 8 } else { 6000 };
    let mut t = Session::new();
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut any = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 20) as usize % n
    };
    for p in 1..12 {
        t.sit(p, p % RECIPES, (p % 3) as u8, 5.0 + p as f32);
    }
    let (mut kept, mut left) = (0, 0);
    for _ in 0..steps {
        let (p, r) = (1 + any(N - 1), any(RECIPES));
        let here = t.s.w.seated.db.seat[p] >= 0;
        match any(24) {
            0 | 1 if here => t.go(p),
            0..3 if !here => t.sit(p, r, any(3) as u8, 5.0 + any(40) as f32),
            3 => t.fill(r, p % 2 == 0),
            12 => t.evict(r),
            4 => t.uncopy(r),
            5 | 6 if t.copy[r].id == 0 => {
                t.copy[r] = Mesh { of: t.mesh[r].of, ..t.load(COPIES + r) };
                t.tell(r);
            }
            7 => t.s.kept ^= 1,
            8 => t.s.w.x = any(3) as f32,
            9 if any(3) == 0 => t.s.flags ^= AREA,
            // the device is lost, and what is kept with it
            10 if any(4) == 0 => {
                t.s.b.forget();
                assert!(t.s.b.kept.iter().all(|k| k.mask.iter().all(|&w| w == 0)), "nobody is said to be kept");
            }
            11 if any(6) == 0 => {
                t.leave();
                left += 1;
            }
            _ => {}
        }
        kept += usize::from(t.play().answer == KEPT);
    }
    assert!(cfg!(miri) || kept > steps / 8 && left > 3, "{kept} kept, {left} areas left");
    assert_eq!(t.audited(if cfg!(miri) { 2 } else { 2 * SHARES }), [0; KINDS]);
    t.leave();
    for k in [0, 1] {
        t.s.kept = k;
        assert_eq!(t.play().built.draws, 0);
        t.s.b.let_go();
    }
    // nothing is held for anybody
    for k in &t.s.b.kept {
        assert_eq!((k.watch.len(), k.owner.len(), k.waiting.len() + k.waiting_blended.len(), k.mask.iter().chain(&k.owners).fold(0, |a, b| a | b)), (0, 0, 0, 0));
    }
    assert!(t.s.b.tasks.is_empty());
}

/// Two passes of a frame are kept, and what is wrong with either is found; a frame looks at one share of one of them.
#[test]
#[cfg_attr(miri, ignore = "walks every share in safe code")]
fn the_audit_takes_the_kept_passes_in_turn() {
    for spoiled in [None, Some(0), Some(1)] {
        let mut t = Session::new();
        (1..9).for_each(|p| t.sit(p, p % RECIPES, (p % 3) as u8, 5.0 + p as f32));
        for k in [0, 1] {
            t.s.kept = k;
            while t.play().answer != KEPT {}
        }
        t.s.b.audit = Default::default();
        if let Some(k) = spoiled {
            t.s.b.kept[k].watch[2].part += 1;
        }
        // SAFETY: numbers and pointers, of which the audit reads the frame and which pass it is.
        let (mut route, mut p): (route::Pass, Pass) = unsafe { (core::mem::zeroed(), core::mem::zeroed()) };
        let recipes = t.s.w.seated.recipes.lent().view();
        // two passes a frame, then one, which has every frame for itself
        for (passes, frames, walks) in [(2, 2 * SHARES, 2), (2, 2 * SHARES, 4), (1, SHARES + 1, 5)] {
            for _ in 0..frames {
                route.frame += 1;
                for k in 0..passes {
                    (p.route, p.kept) = (&raw const route, k);
                    t.s.b.desk.turn = Turn::Again(k as usize);
                    // SAFETY: the tables of this session, and nobody writes them now.
                    unsafe { t.s.b.audit(&p, &recipes) };
                }
            }
            assert_eq!(t.s.b.audit.walks(), walks, "{spoiled:?}, {passes} passes");
            let found: [i32; KINDS] = core::array::from_fn(|k| t.s.b.audited(k).expect("a kind").1);
            assert_eq!(found, core::array::from_fn(|k| i32::from(k == 5 && spoiled.is_some())), "{spoiled:?}, {passes} passes");
        }
        // a third is not kept, and no turn of the others
        route.frame += 1;
        (p.route, p.kept) = (&raw const route, -1);
        // SAFETY: as above.
        assert_eq!(unsafe { t.s.b.audit(&p, &recipes) }, 5);
    }
}

/// Each thing that can be wrong, done to a sound session.
#[test]
#[cfg_attr(miri, ignore = "walks every share in safe code, with a scene for each")]
fn the_audit_counts_each_thing_that_is_wrong_and_no_other() {
    // each answers what the audit has to say of it
    type Break = fn(&mut Session) -> [i32; KINDS];
    let breaks: [Break; 12] = [
        |_| [0; KINDS],
        |t| {
            t.s.w.seated.seats.name(0, -1, 0);
            [1, 0, 0, 0, 0, 1, 0, 0]
        },
        |t| {
            assert!(t.s.w.objects.free(t.s.w.part_obj[3], |_| true));
            [0, 1, 0, 0, 0, 0, 1, 0]
        },
        |t| {
            // recipe 1 is drawn by parts 1 and 7
            t.s.arena.row(2).write(&Seen::default());
            [0, 0, 2, 0, 0, 0, 0, 0]
        },
        |t| {
            t.s.b.source[0].base_vertex ^= 1;
            [0, 0, 0, 1, 0, 0, 0, 0]
        },
        |t| {
            t.s.b.batch[0].vao ^= 1;
            [0, 0, 0, 0, t.s.b.batch[0].len, 0, 0, 0]
        },
        |t| {
            t.s.b.source[0].batch = u32::MAX;
            [0, 0, 0, 0, 1, 0, 0, 0]
        },
        |t| {
            t.s.b.slot[0] = -1;
            [1, 0, 0, 0, 0, 0, 0, 0]
        },
        |t| {
            t.s.b.slot[0] = t.s.b.slots as i32;
            [1, 0, 0, 0, 0, 0, 0, 0]
        },
        |t| {
            t.s.b.kept[0].watch[2].part += 1;
            [0, 0, 0, 0, 0, 1, 0, 0]
        },
        |t| {
            t.s.b.kept[0].owner[0].id ^= 1 << 30;
            [0, 0, 0, 0, 0, 0, 1, 0]
        },
        |t| {
            t.s.b.kept[0].mask[0] ^= 1 << 20;
            [0, 0, 0, 0, 0, 0, 0, 1]
        },
    ];
    for (k, spoil) in breaks.into_iter().enumerate() {
        let mut t = Session::new();
        for p in 1..9 {
            t.sit(p, p % RECIPES, (p % 3) as u8, 5.0 + p as f32);
        }
        while t.play().answer != KEPT {}
        t.audited(SHARES);
        let want = spoil(&mut t);
        assert_eq!(t.audited(2 * SHARES), want, "{k}");
    }
}
