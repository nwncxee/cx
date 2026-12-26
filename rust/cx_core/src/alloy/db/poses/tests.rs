use alloc::vec;
use alloc::vec::Vec;

use super::*;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 33) as usize % n
    }
}

type Words = [u32; BONES * 16];

/// The game thread's side: solves poses through the lent view as C# does, and keeps by the dullest means what each half of the pair and
/// each of the GPU's two blocks should hold.
struct Game {
    poses: Poses,
    /// By slot, while it is somebody's.
    held: Vec<Option<Held>>,
    gpu: [Vec<Words>; 2],
    parity: usize,
}

struct Held {
    solved: Words,
    now: Words,
    before: Words,
    /// Lanes that have no past at the next pass.
    pastless: u64,
}

impl Game {
    fn new() -> Self {
        Self { poses: Poses::default(), held: Vec::new(), gpu: [Vec::new(), Vec::new()], parity: 0 }
    }

    fn view(&self) -> &PoseView {
        // SAFETY: as C# reads it, between calls.
        unsafe { &*self.poses.view() }
    }

    fn take(&mut self) -> usize {
        let slot = self.poses.take(-2).unwrap();
        let top = self.held.len().max(slot + 1);
        self.held.resize_with(top, || None);
        self.gpu.iter_mut().for_each(|b| b.resize(top, [0; BONES * 16]));
        assert!(self.held[slot].is_none(), "slot {slot} is somebody's");
        assert!(self.held[..slot].iter().all(Option::is_some), "the lowest free one is taken");
        // what the last owner left is what C# finds there, and writes over
        // SAFETY: as C# reads it.
        let solved = unsafe { (*self.view().solved.add(slot)).0 };
        self.held[slot] = Some(Held { solved, now: solved, before: solved, pastless: u64::MAX });
        slot
    }

    fn give(&mut self, slot: usize) {
        self.poses.give(slot);
        self.held[slot] = None;
    }

    fn solve(&mut self, slot: usize, lane: usize, v: u32) {
        let view = self.view();
        assert!((slot as i32) < view.solvable);
        // SAFETY: a slot with room, as C# writes it.
        unsafe {
            (&raw mut (*view.solved.add(slot)).0[lane * 16 + v as usize % 16]).write(v);
            *view.changed.add(slot / 64) |= 1 << (slot % 64);
        }
        self.held[slot].as_mut().unwrap().solved[lane * 16 + v as usize % 16] = v;
    }

    fn seed(&mut self, slot: usize, lanes: Range<usize>) {
        self.poses.seed(slot, lanes.clone());
        let held = self.held[slot].as_mut().unwrap();
        lanes.for_each(|l| held.pastless |= 1 << l);
    }

    /// A pass and what is sent after it.
    fn pass(&mut self, turn: Turn) {
        self.pose(turn);
        self.send(turn);
    }

    fn pose(&mut self, turn: Turn) {
        self.poses.pose(turn);
        for held in self.held.iter_mut().flatten() {
            if turn == Turn::Over {
                held.before = held.now;
            }
            held.now = held.solved;
            for lane in each(0, core::mem::take(&mut held.pastless)) {
                let at = lane * 16..lane * 16 + 16;
                held.before[at.clone()].copy_from_slice(&held.solved[at]);
            }
        }
    }

    fn send(&mut self, turn: Turn) {
        // the upload: what moved, now and the frame before, into the block that is this frame's, and what has a new past into the other
        self.parity ^= 1;
        let v = self.view();
        let marks = |m: &MarksView, slot: usize| {
            // SAFETY: tables with room for every slot below the top.
            let (bits, lanes) = unsafe { (*m.slots.add(slot / 64), *m.lanes.add(slot)) };
            assert_eq!(bits >> (slot % 64) & 1 != 0, lanes != 0, "slot {slot}");
            lanes
        };
        let mut sent = vec![];
        for slot in 0..v.top as usize {
            sent.push((marks(&v.moved, slot) | marks(&v.moved_before, slot), marks(&v.anew, slot)));
        }
        let (now, before) = (v.now, v.before);
        for (slot, (moved, anew)) in sent.into_iter().enumerate() {
            // SAFETY: as above.
            let (now, before) = unsafe { ((*now.add(slot)).0, (*before.add(slot)).0) };
            for (block, lanes, from) in [(self.parity, moved, &now), (self.parity ^ 1, anew, &before)] {
                for lane in each(0, lanes) {
                    self.gpu[block][slot][lane * 16..][..16].copy_from_slice(&from[lane * 16..][..16]);
                }
            }
            let Some(held) = self.held[slot].as_ref() else { continue };
            assert!(now == held.now, "slot {slot}: this frame's pose, {turn:?}");
            assert!(before == held.before, "slot {slot}: the last frame's pose, {turn:?}");
            assert!(self.gpu[self.parity][slot] == now, "slot {slot}: the GPU's pose, {turn:?}");
            assert!(turn == Turn::Again || self.gpu[self.parity ^ 1][slot] == before, "slot {slot}: the GPU's last pose");
        }
        self.poses.sent();
    }
}

#[test]
fn a_pose_that_moves_holds_and_ends() {
    let mut g = Game::new();
    let a = g.take();
    for lane in 0..BONES {
        g.solve(a, lane, 7);
    }
    g.pass(Turn::Over);
    assert_eq!((g.view().slots, g.view().solvable, g.view().top), (512, 16, 1));
    g.solve(a, 3, 9);
    g.pass(Turn::Over);
    g.pass(Turn::Over);
    let b = g.take();
    g.solve(b, 0, 1);
    g.pass(Turn::Over);
    g.give(a);
    assert_eq!((g.take(), g.view().top), (a, 2), "the free one goes first");
    g.give(b);
    g.give(a);
    assert_eq!((g.view().top, g.poses.live), (0, 0), "nothing is left");
    g.poses.give(b);
    assert_eq!(g.poses.live, 0, "what is nobody's is not given back twice");
    g.pass(Turn::Over);
}

/// Every table grows past what it began with and keeps what it held.
#[test]
fn more_poses_than_there_was_room_for() {
    let mut g = Game::new();
    let n = if cfg!(miri) { 18 } else { 530 };
    for k in 0..n {
        let s = g.take();
        g.solve(s, k % BONES, k as u32 + 1);
        if k % 100 == 15 {
            g.pass(Turn::Over);
        }
    }
    g.pass(Turn::Over);
    assert_eq!(g.view().solvable, if cfg!(miri) { 32 } else { 1024 });
    assert!(g.poses.solvable(40) && g.view().solvable >= 64);
    assert!(!g.poses.solvable(usize::MAX >> 33), "past every bound");
}

/// Who takes, poses, shares and gives in any order, with a second pass in some frames: both halves and both blocks hold what they should.
#[test]
fn a_long_session() {
    let mut rng = Rng(24);
    let mut g = Game::new();
    let (frames, most) = if cfg!(miri) { (12, 3) } else { (4000, 70) };
    for frame in 0..frames {
        for _ in 0..rng.below(8) {
            let live: Vec<usize> = (0..g.held.len()).filter(|&s| g.held[s].is_some()).collect();
            match rng.below(if frame % 500 > 400 { 4 } else { 10 }) {
                0 | 1 if !live.is_empty() => g.give(live[rng.below(live.len())]),
                2 if live.len() < most => drop(g.take()),
                3 if !live.is_empty() => {
                    let from = rng.below(BONES);
                    g.seed(live[rng.below(live.len())], from..from + 1 + rng.below(BONES - from));
                }
                _ if !live.is_empty() => {
                    let slot = live[rng.below(live.len())];
                    (0..1 + rng.below(6)).for_each(|_| g.solve(slot, rng.below(BONES), rng.below(3) as u32));
                }
                _ => {}
            }
        }
        // the shadows pose first in some frames, and what they posed is sent with the picture's
        g.pose(Turn::Over);
        let together = rng.below(2) == 0;
        if !together {
            g.send(Turn::Over);
        }
        if together || rng.below(5) == 0 {
            if let Some(slot) = (0..g.held.len()).find(|&s| g.held[s].is_some()) {
                g.solve(slot, 1, rng.below(9) as u32);
            }
            g.pose(Turn::Again);
            g.send(if together { Turn::Over } else { Turn::Again });
        }
    }
    for slot in 0..g.held.len() {
        if g.held[slot].is_some() {
            g.give(slot);
        }
    }
    assert_eq!((g.poses.live, g.poses.top), (0, 0));
    let marks = [&g.poses.moved, &g.poses.moved_before, &g.poses.anew, &g.poses.owed, &g.poses.seeded];
    assert!(marks.iter().all(|m| m.slots.iter().chain(&m.lanes).all(|&w| w == 0)), "nobody's lanes are marked");
    assert!(g.poses.free.iter().chain(&g.poses.new).all(|&w| w == 0));
    assert!(g.poses.owner.iter().all(|&o| o == NOBODY) && g.poses.take(NOBODY).is_none());
}
