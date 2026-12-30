//! One record table of the scene database: which rows live and under which generation ([`DbTable`]), what was marked
//! dirty, and the clocks a reader compares to learn that nothing changed. The only owner of all of it: C# reads the
//! arrays and the [`TableHead`] in place (`managed/Alloy/Db/DbTable.cs`) and keeps no copy.

use alloc::vec;
use alloc::vec::Vec;

use super::db_table::{DbTable, INDEX_MASK};

/// Marks of static records the ring keeps; a reader further behind walks everything it watches.
pub const STATIC_RING: usize = 256;

/// `Dirty.Xform | Dirty.Anim | Dirty.Tree`: the marks that move the pose clock.
pub const POSE_BITS: u32 = 1 | 8 | 16;

/// What a table says of itself, rewritten at the end of every call that changes it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct TableHead {
    /// One tick a mark, an allocation or a release of a live row.
    pub mark: i64,
    /// One tick a mark or release of a static record; the ring is indexed by it.
    pub static_mark: i64,
    /// One tick a row marked twice within one dirty epoch, or a single row freed: a reader of the list's tail starts over.
    pub re_mark: i64,
    /// One tick a mark with a pose bit.
    pub pose_seq: i64,
    /// [`Self::mark`] when the dirty list was last taken.
    pub take_mark: i64,
    /// Releases that named a dead, foreign or never issued id, or no run's first row. Each changed nothing.
    pub refused_frees: i64,
    /// Marks past the table's end. Each changed nothing.
    pub refused_marks: i64,
    pub cap: i32,
    /// One past the highest row ever handed out: a dense walk's bound.
    pub high: i32,
    pub live: i32,
    /// Rows held by live runs, their rounding included.
    pub held: i32,
    pub dirty_n: i32,
    /// Times the dirty list was taken: a cursor into it is good while this stands.
    pub takes: i32,
    /// Rows never handed out again, because one of them has had its last generation.
    pub retired: i32,
}

/// Where C# reads a table in place. The arrays never move or grow while the table lives; `pose` and `ring` are null
/// for a table that keeps none.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct TableView {
    pub head: *const TableHead,
    /// Generation in the low 12 bits, bit 31 set while the row lives, bit 30 once it is spent.
    pub slot_gen: *const u32,
    pub mark_at: *const i64,
    pub dirty: *const u32,
    pub dirty_list: *const usize,
    pub pose: *const i64,
    pub ring: *const i32,
}

#[derive(Clone, Debug)]
pub struct RecordTable {
    slots: DbTable,
    pose: Vec<i64>,
    ring: Vec<i32>,
    /// Lent like the arrays, so its address is the owner's to take.
    pub head: TableHead,
}

impl RecordTable {
    /// An empty table of `cap` rows, row 0 reserved so that a zero id is none. `pose` keeps a clock a row, `statics`
    /// the ring of static marks.
    pub fn new(cap: usize, pose: bool, statics: bool) -> Self {
        let slots = DbTable::new(cap);
        let cap = slots.cap;
        let mut t = Self {
            slots,
            pose: vec![0; if pose { cap } else { 0 }],
            ring: vec![0; if statics { STATIC_RING } else { 0 }],
            head: TableHead::default(),
        };
        t.publish();
        t
    }

    pub fn head(&self) -> &TableHead {
        &self.head
    }

    pub fn view(&self) -> TableView {
        let or_null = |empty: bool, at| if empty { core::ptr::null() } else { at };
        TableView {
            head: &self.head,
            slot_gen: self.slots.slot_gen.as_ptr(),
            mark_at: self.slots.mark_at.as_ptr(),
            dirty: self.slots.dirty.as_ptr(),
            dirty_list: self.slots.dirty_list.as_ptr(),
            pose: or_null(self.pose.is_empty(), self.pose.as_ptr()),
            ring: if self.ring.is_empty() { core::ptr::null() } else { self.ring.as_ptr() },
        }
    }

    /// Whether `id` names a row that lives under that generation.
    pub fn valid(&self, id: u32) -> bool {
        self.slots.valid(id)
    }

    pub fn live_at(&self, i: usize) -> bool {
        i < self.slots.cap && self.slots.live_at(i)
    }

    /// The `k`th row marked since the marks were last taken, and all its marks.
    pub fn dirty(&self, k: usize) -> Option<(usize, u32)> {
        let marked = self.slots.dirty_list.get(..self.head.dirty_n as usize)?;
        let row = *marked.get(k)?;
        Some((row, *self.slots.dirty.get(row)?))
    }

    /// All marks of row `i` since they were last taken.
    pub fn dirty_at(&self, i: usize) -> u32 {
        self.slots.dirty.get(i).copied().unwrap_or(0)
    }

    /// Row `i`'s generation word, 0 past the end.
    pub fn gen_word(&self, i: usize) -> u32 {
        self.slots.slot_gen.get(i).copied().unwrap_or(0)
    }

    /// The row that static mark `seq` was of, which has to be one of the last [`STATIC_RING`]; none in a table without a ring.
    pub fn static_at(&self, seq: i64) -> Option<usize> {
        self.ring.get(seq as usize % STATIC_RING).and_then(|&i| usize::try_from(i).ok())
    }

    /// One row, or 0 when the table is full.
    pub fn alloc(&mut self) -> u32 {
        let id = self.slots.alloc();
        if id != 0 {
            self.clear_pose((id & INDEX_MASK) as usize, 1);
            self.publish();
        }
        id
    }

    /// Frees the row `id` names; its generation moves on now, so every other copy of `id` is dead too. False, and
    /// counted, when `id` names no live row. `is_static` is asked of the row being freed.
    pub fn free(&mut self, id: u32, is_static: impl FnOnce(usize) -> bool) -> bool {
        if !self.slots.valid(id) {
            self.head.refused_frees += i64::from(id != 0);
            return false;
        }
        let i = (id & INDEX_MASK) as usize;
        self.slots.free(id);
        self.head.re_mark = self.head.re_mark.wrapping_add(1);
        self.touch_static(i, is_static);
        self.clear_pose(i, 1);
        self.publish();
        true
    }

    /// `count` rows in a row, or `None` when the table is full or the run is past the biggest size class.
    pub fn alloc_run(&mut self, count: usize) -> Option<usize> {
        let first = self.slots.alloc_range(count)?;
        self.clear_pose(first, count);
        self.publish();
        Some(first)
    }

    /// Frees the run that starts at `first`. False, and counted, when no run does.
    pub fn free_run(&mut self, first: usize, mut is_static: impl FnMut(usize) -> bool) -> bool {
        if first == 0 || first >= self.slots.high || !self.slots.range_in_use[first] {
            self.head.refused_frees += i64::from(first != 0);
            return false;
        }
        let run = self.slots.range_cap[first] as usize;
        for i in first..first + run {
            if self.slots.live_at(i) {
                self.touch_static(i, &mut is_static);
            }
        }
        self.slots.free_range(first);
        self.clear_pose(first, run);
        self.publish();
        true
    }

    /// How many marks there had been with the last one of row `i`.
    pub fn marked_at(&self, i: usize) -> i64 {
        self.slots.mark_at[i]
    }

    /// The clock of poses when row `i` was last marked with one of [`POSE_BITS`]; 0 in a table that keeps none.
    #[inline]
    pub fn posed_at(&self, i: usize) -> i64 {
        self.pose.get(i).copied().unwrap_or(0)
    }

    /// The id row `i` has, or would have if it lived.
    #[inline]
    pub fn id_at(&self, i: usize) -> u32 {
        (self.gen_word(i) & 0xfff) << 20 | i as u32
    }

    /// ORs `d` into row `i`'s dirty bits, live or not; the first bit since the list was taken appends the row to it.
    /// No bits at all moves the clocks alone.
    pub fn mark(&mut self, i: usize, d: u32, is_static: impl FnOnce(usize) -> bool) {
        if i >= self.slots.cap {
            self.head.refused_marks += 1;
            return;
        }
        if self.slots.mark_at[i] > self.head.take_mark {
            self.head.re_mark = self.head.re_mark.wrapping_add(1);
        }
        if d != 0 {
            self.slots.mark(i, d);
        } else {
            self.slots.mark_clock = self.slots.mark_clock.wrapping_add(1);
            self.slots.mark_at[i] = self.slots.mark_clock;
        }
        self.touch_static(i, is_static);
        if d & POSE_BITS != 0
            && let Some(at) = self.pose.get_mut(i)
        {
            self.head.pose_seq = self.head.pose_seq.wrapping_add(1);
            *at = self.head.pose_seq;
        }
        self.head.mark = self.slots.mark_clock;
        self.head.dirty_n = self.slots.dirty_n as i32;
    }

    /// Closes the dirty epoch: whoever walks the list has done so.
    pub fn take_dirty(&mut self) {
        self.head.take_mark = self.slots.mark_clock;
        self.slots.take_dirty();
        self.publish();
    }

    /// Gives every free run that touches the top back to the cursor. It moves nothing.
    pub fn trim(&mut self) {
        self.slots.trim_ranges();
        self.publish();
    }

    /// Forgets row `i`'s pose stamp: what a new tenant starts with.
    pub fn reset_pose(&mut self, i: usize) {
        if let Some(at) = self.pose.get_mut(i) {
            *at = 0;
        }
    }

    fn clear_pose(&mut self, first: usize, n: usize) {
        if let Some(rows) = self.pose.get_mut(first..first + n) {
            rows.fill(0);
        }
    }

    fn touch_static(&mut self, i: usize, is_static: impl FnOnce(usize) -> bool) {
        if !self.ring.is_empty() && is_static(i) {
            self.head.static_mark = self.head.static_mark.wrapping_add(1);
            self.ring[self.head.static_mark as usize % STATIC_RING] = i as i32;
        }
    }

    fn publish(&mut self) {
        let (s, h) = (&self.slots, &mut self.head);
        h.mark = s.mark_clock;
        h.cap = s.cap as i32;
        h.high = s.high as i32;
        h.live = s.live as i32;
        h.held = s.range_held as i32;
        h.dirty_n = s.dirty_n as i32;
        h.takes = s.takes;
        h.retired = s.retired as i32;
    }

    /// Empties the table for a self-check and returns what it held, for [`Self::put_back`]. The arrays stay where they
    /// are and the clocks run on: readers elsewhere compare against both.
    pub fn set_aside(&mut self) -> Self {
        let had = self.clone();
        let clock = self.slots.mark_clock;
        self.fill_from(&DbTable::new(self.slots.cap));
        self.pose.fill(0);
        self.slots.mark_clock = clock;
        self.head.take_mark = clock;
        self.publish();
        had
    }

    /// Undoes [`Self::set_aside`], but for the clocks and the ring. What was refused in between is forgotten: it stood
    /// for a caller of the check's.
    pub fn put_back(&mut self, had: &Self) {
        let clock = self.slots.mark_clock;
        self.fill_from(&had.slots);
        self.pose.copy_from_slice(&had.pose);
        self.slots.mark_clock = clock;
        self.head.take_mark = had.head.take_mark;
        (self.head.refused_frees, self.head.refused_marks) = (had.head.refused_frees, had.head.refused_marks);
        self.publish();
    }

    /// `from`'s rows and books in this table's own arrays, which C# holds pointers to.
    fn fill_from(&mut self, from: &DbTable) {
        let to = &mut self.slots;
        to.slot_gen.copy_from_slice(&from.slot_gen);
        to.mark_at.copy_from_slice(&from.mark_at);
        to.dirty.copy_from_slice(&from.dirty);
        to.dirty_list.copy_from_slice(&from.dirty_list);
        let kept = [&mut to.slot_gen, &mut to.dirty].map(core::mem::take);
        let (mark_at, dirty_list) = (core::mem::take(&mut to.mark_at), core::mem::take(&mut to.dirty_list));
        let [slot_gen, dirty] = kept;
        *to = DbTable { slot_gen, dirty, mark_at, dirty_list, ..from.clone() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::collections::{BTreeMap, BTreeSet};

    /// A few generations a slot, so that every one of them runs out in each round of the churn.
    const GENS: u32 = 3;

    #[derive(Clone, Copy, Default)]
    struct Row {
        live: bool,
        generation: u32,
        spent: bool,
        run: usize,
        dirty: u32,
        at: i64,
        pose: i64,
    }

    /// What the table must do, said the slow way: no free list, no bins, a map of runs and a list of ids.
    struct Model {
        rows: Vec<Row>,
        runs: BTreeMap<usize, usize>,
        dirty: Vec<usize>,
        head: TableHead,
        ring: Vec<i32>,
        /// Every id handed out, but for old ones dropped to keep the check quick.
        issued: Vec<u32>,
        ever: BTreeSet<u32>,
        retired: BTreeSet<usize>,
    }

    fn is_static(i: usize) -> bool {
        i % 3 == 0
    }

    impl Model {
        fn valid(&self, id: u32) -> bool {
            let i = (id & INDEX_MASK) as usize;
            i != 0 && i < self.rows.len() && self.rows[i].live && self.rows[i].generation == id >> 20
        }

        fn stamp(&mut self, i: usize, bits: u32) {
            if self.rows[i].dirty == 0 && bits != 0 {
                self.dirty.push(i);
            }
            self.head.mark += 1;
            let r = &mut self.rows[i];
            r.dirty |= bits;
            r.at = self.head.mark;
        }

        fn statics(&mut self, i: usize) {
            if is_static(i) {
                self.head.static_mark += 1;
                self.ring.push(i as i32);
            }
        }

        fn born(&mut self, i: usize, run: usize) -> u32 {
            assert!(i != 0 && !self.rows[i].live, "row {i} was handed out twice");
            assert!(!self.rows[i].spent && !self.retired.contains(&i), "row {i} was handed out after its last generation");
            assert!(self.runs.iter().all(|(&f, &n)| f == run || i < f || i >= f + n), "row {i} is inside another run");
            let r = &mut self.rows[i];
            (r.live, r.run, r.pose) = (true, run, 0);
            if run != 0 && r.generation == 0 {
                r.generation = 1;
            }
            let id = r.generation << 20 | i as u32;
            self.stamp(i, 128);
            assert!(self.ever.insert(id), "id {id:#x} names a second record");
            self.issued.push(id);
            id
        }

        fn dies(&mut self, i: usize) {
            let r = &mut self.rows[i];
            r.live = false;
            r.spent = r.generation >= GENS;
            r.generation += u32::from(!r.spent);
            if r.run == 0 && r.spent {
                self.retired.insert(i);
            }
            self.stamp(i, 256);
            self.statics(i);
        }

        fn check(&self, t: &RecordTable) {
            let live = self.rows.iter().filter(|r| r.live).count();
            let h = t.head();
            assert_eq!(h.live as usize, live);
            assert_eq!(h.retired as usize, self.retired.len());
            assert_eq!(h.held as usize, self.runs.values().sum::<usize>());
            assert_eq!(h.dirty_n as usize, self.dirty.len());
            assert_eq!(&t.slots.dirty_list[..self.dirty.len()], &self.dirty[..]);
            for (i, r) in self.rows.iter().enumerate() {
                assert_eq!(t.live_at(i), r.live, "row {i}");
                assert!(!r.live || i < h.high as usize, "a live row past the bound");
                let word = r.generation | if r.live { 1 << 31 } else { 0 } | if r.spent { 1 << 30 } else { 0 };
                assert_eq!((t.gen_word(i), t.slots.dirty[i], t.slots.mark_at[i], t.pose[i]), (word, r.dirty, r.at, r.pose), "row {i}");
            }
            for &id in &self.issued {
                assert_eq!(t.valid(id), self.valid(id), "id {id:#x}");
            }
            let first = self.ring.len().saturating_sub(STATIC_RING);
            for (k, i) in self.ring.iter().enumerate().skip(first) {
                assert_eq!(t.ring[(k + 1) % STATIC_RING], *i);
                assert_eq!(t.static_at(k as i64 + 1), Some(*i as usize));
            }
            let clocks = |h: &TableHead| (h.mark, h.static_mark, h.re_mark, h.pose_seq, h.take_mark, h.refused_frees, h.refused_marks);
            assert_eq!(clocks(h), clocks(&self.head));
        }
    }

    /// Random allocations, releases, runs, marks and wrong ids against the model, with generations that run out: each
    /// round uses a table up, to the point where nothing can be had from it.
    #[test]
    fn churn_agrees_with_a_simple_model() {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut roll = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 16) as usize % n
        };
        let (cap, rounds, steps) = if cfg!(miri) { (24, 2, 700) } else { (200, 30, 4_000) };
        for round in 0..rounds {
            let mut t = RecordTable::new(cap, true, true);
            t.slots.gen_last = GENS;
            let mut m = Model {
                rows: vec![Row::default(); cap],
                runs: BTreeMap::new(),
                dirty: Vec::new(),
                head: TableHead::default(),
                ring: Vec::new(),
                issued: Vec::new(),
                ever: BTreeSet::new(),
                retired: BTreeSet::new(),
            };
            churn(&mut t, &mut m, steps, &mut roll);
            for id in m.issued.clone() {
                if m.valid(id) && m.rows[(id & INDEX_MASK) as usize].run == 0 {
                    assert!(t.free(id, |_| false));
                }
            }
            for &first in m.runs.keys() {
                assert!(t.free_run(first, |_| false));
            }
            assert_eq!((t.head().live, t.head().held), (0, 0));
            assert!(cfg!(miri) || t.head().retired as usize > cap / 2, "round {round}: {:?}", t.head());
        }
    }

    fn churn(t: &mut RecordTable, m: &mut Model, steps: usize, roll: &mut impl FnMut(usize) -> usize) {
        let cap = m.rows.len();
        for step in 0..steps {
            match roll(16) {
                0..=3 => {
                    let id = t.alloc();
                    if id == 0 {
                        assert_eq!(t.head().high as usize, cap, "refused with room above the cursor");
                    } else {
                        assert_eq!(m.born((id & INDEX_MASK) as usize, 0), id);
                    }
                }
                4..=6 => {
                    let n = 1 + roll(9);
                    if let Some(first) = t.alloc_run(n) {
                        m.runs.insert(first, n.next_power_of_two());
                        for i in first..first + n {
                            m.born(i, first);
                        }
                    }
                }
                7..=9 => {
                    // any id ever issued: most name a tenant long gone
                    let Some(&id) = m.issued.get(roll(m.issued.len().max(1))) else { continue };
                    let was = m.valid(id);
                    assert_eq!(t.free(id, is_static), was);
                    if was {
                        m.head.re_mark += 1;
                        let i = (id & INDEX_MASK) as usize;
                        m.dies(i);
                        m.rows[i].pose = 0;
                    } else {
                        m.head.refused_frees += 1;
                    }
                }
                10 | 11 => {
                    let first = if roll(4) == 0 { 1 + roll(cap + 8) } else { m.runs.keys().nth(roll(m.runs.len().max(1))).copied().unwrap_or(1) };
                    let run = m.runs.remove(&first);
                    assert_eq!(t.free_run(first, is_static), run.is_some());
                    match run {
                        Some(n) => {
                            for i in first..first + n {
                                if m.rows[i].live {
                                    m.dies(i);
                                }
                                m.rows[i].pose = 0;
                            }
                            if m.rows[first..first + n].iter().any(|r| r.spent) {
                                m.retired.extend(first..first + n);
                            }
                        }
                        None => m.head.refused_frees += 1,
                    }
                }
                12..=14 => {
                    let (i, d) = (roll(cap + 2), [0, 1, 2, 8, 512][roll(5)]);
                    t.mark(i, d, is_static);
                    if i >= cap {
                        m.head.refused_marks += 1;
                    } else {
                        m.head.re_mark += i64::from(m.rows[i].at > m.head.take_mark);
                        m.stamp(i, d);
                        m.statics(i);
                        if d & POSE_BITS != 0 {
                            m.head.pose_seq += 1;
                            m.rows[i].pose = m.head.pose_seq;
                        }
                    }
                }
                _ if roll(3) == 0 => {
                    t.take_dirty();
                    m.head.take_mark = m.head.mark;
                    for i in m.dirty.drain(..) {
                        m.rows[i].dirty = 0;
                    }
                }
                _ => t.trim(),
            }
            if step % 97 == 0 || step + 1 == steps {
                m.check(t);
                // forgotten in bulk so the test stays quick; what is left still outlives many generations
                if m.issued.len() > 4 * cap {
                    m.issued.drain(..cap);
                }
            }
        }
    }

    #[test]
    fn a_run_is_retired_for_any_of_its_rows() {
        let mut t = RecordTable::new(16, false, false);
        t.slots.gen_last = GENS;
        assert_eq!(t.alloc_run(1), Some(1));
        for _ in 1..GENS {
            assert_eq!(t.alloc_run(1), Some(2));
            t.free_run(2, |_| false);
        }
        t.free_run(1, |_| false);
        // the cursor is back at row 1, and only the second row of the run made there now is in its last generation
        assert_eq!((t.alloc_run(2), t.gen_word(1) & 0xFFF, t.gen_word(2) & 0xFFF), (Some(1), 2, GENS));
        let last = GENS << 20 | 2;
        assert!(t.valid(last) && t.free_run(1, |_| false) && !t.valid(last));
        assert_eq!((t.head().retired, t.head().held, t.head().high), (2, 0, 3));
        assert!(!t.free_run(1, |_| false), "a retired run is nobody's to free");
        t.trim();
        assert_eq!(t.alloc_run(2), Some(3));
        assert!(!t.valid(last));
    }

    #[test]
    fn a_table_set_aside_comes_back_in_the_same_arrays() {
        let mut t = RecordTable::new(64, true, true);
        let a = t.alloc();
        t.mark(1, POSE_BITS, |_| true);
        let run = t.alloc_run(5).unwrap();
        let (was, view) = (t.clone(), t.view());
        let had = t.set_aside();
        assert!(!t.valid(a) && t.head().live == 0 && t.head().high == 1 && t.head().mark == was.head.mark);
        assert_eq!(t.alloc(), 1);
        t.mark(1, 1, |_| false);
        t.mark(64, 1, |_| false);
        assert!(!t.free(run as u32, |_| false) && (t.head().refused_frees, t.head().refused_marks) == (1, 1));
        t.put_back(&had);
        assert_eq!((t.head().refused_frees, t.head().refused_marks), (0, 0), "refused of a check's own rows");
        assert!(t.valid(a) && t.live_at(run + 4) && !t.live_at(run + 5));
        assert_eq!((t.head().live, t.head().dirty_n, t.head().take_mark), (6, 6, 0));
        assert_eq!((&t.slots.mark_at, &t.pose), (&was.slots.mark_at, &was.pose));
        assert!(t.head().mark > was.head.mark, "the clocks run on");
        let now = t.view();
        assert_eq!((now.slot_gen, now.mark_at, now.dirty, now.dirty_list, now.pose, now.ring),
                   (view.slot_gen, view.mark_at, view.dirty, view.dirty_list, view.pose, view.ring));
        assert_eq!(t.free_run(run + 1, |_| false), false, "from its middle");
        assert!(t.free_run(run, |_| false) && !t.free_run(run, |_| false));
        assert_eq!(t.head().refused_frees, 2);
    }
}
