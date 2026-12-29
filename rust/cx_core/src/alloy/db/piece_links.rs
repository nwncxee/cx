//! Which object records own which: one list of pieces a record, held in three columns of the object table (the head on
//! the owner, the next link and the owner on the piece). The columns are keyed by record INDEX, so every shape that
//! would hang a walk or a release is some index written twice, and [`Links::link`] refuses each of them.
//!
//! Counted, never said: C# words the refusals (`managed/Alloy/Db/SceneDb.Pieces.cs`) and walks the lists for its loops.

/// How many pieces one walk visits before it gives up: a composition is a handful, so a longer list is corrupt.
pub const WALK_CAP: usize = 256;

/// What the lists refused or survived, lent to C# in this order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct PieceCounts {
    pub capped: i64,
    pub rings: i64,
    pub dead: i64,
    pub itself: i64,
    pub owned: i64,
    pub cycle: i64,
    pub index: i64,
    pub unlink: i64,
}

/// Why a link was refused, in the order the reasons are looked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum LinkRefusal {
    /// One of the two names no live record.
    Dead = 1,
    Itself = 2,
    /// The piece has another owner: its one next link would splice that list onto this one.
    Owned = 3,
    /// The piece owns the parent, somewhere above it: a release of either would come back round.
    Cycle = 4,
    /// The index is on the list already, under an id that died there: linking it again would ring the list.
    Index = 5,
}

/// The three columns and the record table behind them. Each call is one read or write of one element.
pub trait LinkRows {
    /// Rows the columns have; every index passed below is smaller.
    fn rows(&self) -> usize;
    fn valid(&self, id: u32) -> bool;
    fn head(&self, i: usize) -> u32;
    fn next(&self, i: usize) -> u32;
    fn owner(&self, i: usize) -> u32;
    fn set_head(&mut self, i: usize, id: u32);
    fn set_next(&mut self, i: usize, id: u32);
    fn set_owner(&mut self, i: usize, id: u32);
}

/// The lists of `rows`, counting into `counts`.
pub struct Links<'a, R: LinkRows> {
    pub rows: R,
    pub counts: &'a mut PieceCounts,
}

/// One walk: the next link is read before a piece is handed out, a dead link ends it (its index has a new tenant, whose
/// next link that is), and so does the first lap of a ring or [`WALK_CAP`] pieces.
pub struct Walk {
    next: u32,
    slow: u32,
    steps: usize,
}

const fn index(id: u32) -> usize {
    (id & super::db_table::INDEX_MASK) as usize
}

impl Walk {
    /// The next piece, if there is another.
    pub fn step<R: LinkRows>(&mut self, on: &mut Links<'_, R>) -> Option<u32> {
        let at = self.next;
        if !on.rows.valid(at) {
            return None;
        }
        self.next = on.rows.next(index(at));
        self.steps += 1;
        if self.steps >= WALK_CAP {
            on.counts.capped += 1;
            self.next = 0;
            return Some(at);
        }
        if self.steps.is_multiple_of(2) && on.rows.valid(self.slow) {
            self.slow = on.rows.next(index(self.slow));
        }
        if self.next != 0 && self.next == self.slow {
            on.counts.rings += 1;
            self.next = 0;
        }
        Some(at)
    }
}

impl<R: LinkRows> Links<'_, R> {
    fn walk(&self, parent: usize) -> Walk {
        let head = self.rows.head(parent);
        Walk { next: head, slow: head, steps: 0 }
    }

    /// The pieces that `parent` owns, the last one linked first.
    pub fn pieces(&self, parent: u32) -> Walk {
        if index(parent) < self.rows.rows() { self.walk(index(parent)) } else { Walk { next: 0, slow: 0, steps: 0 } }
    }

    /// Who owns `piece`, or 0. The owner column is a back link: it counts only while that owner lives and its own list
    /// still names the index, so a recycled index never inherits the last tenant's owner.
    pub fn owner_of(&mut self, piece: u32) -> u32 {
        if index(piece) >= self.rows.rows() {
            return 0;
        }
        let owner = self.rows.owner(index(piece));
        if !self.rows.valid(owner) {
            return 0;
        }
        let mut walk = self.walk(index(owner));
        while let Some(at) = walk.step(self) {
            if index(at) == index(piece) {
                return owner;
            }
        }
        0
    }

    /// Puts `piece` at the head of what `parent` owns. A refusal is counted and writes nothing.
    pub fn link(&mut self, parent: u32, piece: u32) -> Result<(), LinkRefusal> {
        let done = self.may_link(parent, piece);
        match done {
            Ok(()) => {
                let head = self.rows.head(index(parent));
                self.rows.set_next(index(piece), head);
                self.rows.set_head(index(parent), piece);
                self.rows.set_owner(index(piece), parent);
            }
            Err(why) => {
                *match why {
                    LinkRefusal::Dead => &mut self.counts.dead,
                    LinkRefusal::Itself => &mut self.counts.itself,
                    LinkRefusal::Owned => &mut self.counts.owned,
                    LinkRefusal::Cycle => &mut self.counts.cycle,
                    LinkRefusal::Index => &mut self.counts.index,
                } += 1;
            }
        }
        done
    }

    fn may_link(&mut self, parent: u32, piece: u32) -> Result<(), LinkRefusal> {
        if !self.rows.valid(parent) || !self.rows.valid(piece) {
            return Err(LinkRefusal::Dead);
        }
        if parent == piece {
            return Err(LinkRefusal::Itself);
        }
        let owner = self.owner_of(piece);
        if owner != 0 && owner != parent {
            return Err(LinkRefusal::Owned);
        }
        // owners go up, one a piece, so this chain is the whole cycle test
        let mut up = self.owner_of(parent);
        let mut n = 0;
        while up != 0 {
            if index(up) == index(piece) || n == WALK_CAP {
                return Err(LinkRefusal::Cycle);
            }
            up = self.owner_of(up);
            n += 1;
        }
        // every link of the list, live or not: a dead one whose index was recycled is the one that would ring it
        let mut at = self.rows.head(index(parent));
        for _ in 0..WALK_CAP {
            if at == 0 || index(at) >= self.rows.rows() {
                break;
            }
            if index(at) == index(piece) {
                return Err(LinkRefusal::Index);
            }
            at = self.rows.next(index(at));
        }
        Ok(())
    }

    /// Takes `piece` off what `parent` owns; false, and counted, when it is not on that list. Its own next link stays:
    /// the caller destroys it next.
    pub fn unlink(&mut self, parent: u32, piece: u32) -> bool {
        if index(parent) < self.rows.rows() && piece != 0 {
            let mut walk = self.walk(index(parent));
            let mut before = 0;
            while let Some(at) = walk.step(self) {
                if at == piece {
                    let next = self.rows.next(index(piece));
                    if before == 0 {
                        self.rows.set_head(index(parent), next);
                    } else {
                        self.rows.set_next(index(before), next);
                    }
                    self.rows.set_owner(index(piece), 0);
                    return true;
                }
                before = at;
            }
        }
        self.counts.unlink += 1;
        false
    }

    /// Empties what `parent` owns; the pieces are the caller's to destroy.
    pub fn drop_all(&mut self, parent: u32) {
        if index(parent) >= self.rows.rows() {
            return;
        }
        let mut walk = self.walk(index(parent));
        while let Some(at) = walk.step(self) {
            self.rows.set_owner(index(at), 0);
        }
        self.rows.set_head(index(parent), 0);
    }

    /// Clears a recycled row's links, or its next tenant would drag the last one's pieces along.
    pub fn forget(&mut self, i: usize) {
        if i < self.rows.rows() {
            self.rows.set_head(i, 0);
            self.rows.set_next(i, 0);
            self.rows.set_owner(i, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::collections::BTreeMap;
    use alloc::vec;
    use alloc::vec::Vec;

    struct Rows {
        live: Vec<u32>,
        links: Vec<[u32; 3]>,
    }

    impl LinkRows for &mut Rows {
        fn rows(&self) -> usize {
            self.live.len()
        }
        fn valid(&self, id: u32) -> bool {
            id != 0 && self.live.get(index(id)) == Some(&id)
        }
        fn head(&self, i: usize) -> u32 {
            self.links[i][0]
        }
        fn next(&self, i: usize) -> u32 {
            self.links[i][1]
        }
        fn owner(&self, i: usize) -> u32 {
            self.links[i][2]
        }
        fn set_head(&mut self, i: usize, id: u32) {
            self.links[i][0] = id;
        }
        fn set_next(&mut self, i: usize, id: u32) {
            self.links[i][1] = id;
        }
        fn set_owner(&mut self, i: usize, id: u32) {
            self.links[i][2] = id;
        }
    }

    const fn id(i: u32, generation: u32) -> u32 {
        generation << 20 | i
    }

    /// `n` records, live under generation 1; row 0 is nobody.
    fn rows(n: u32) -> Rows {
        let live = (0..n).map(|i| if i == 0 { 0 } else { id(i, 1) }).collect();
        Rows { live, links: vec![[0; 3]; n as usize] }
    }

    fn walked(on: &mut Links<'_, &mut Rows>, parent: u32) -> Vec<u32> {
        let mut walk = on.walk(index(parent));
        core::iter::from_fn(|| walk.step(on)).collect()
    }

    #[test]
    fn a_link_that_breaks_a_walk_or_a_release_is_refused() {
        let (mut r, mut counts) = (rows(8), PieceCounts::default());
        let [a, b, c, other] = [1, 2, 3, 4].map(|i| id(i, 1));
        let mut on = Links { rows: &mut r, counts: &mut counts };
        assert_eq!(on.link(a, id(5, 2)), Err(LinkRefusal::Dead));
        assert_eq!(on.link(a, 0), Err(LinkRefusal::Dead));
        assert_eq!(on.link(a, a), Err(LinkRefusal::Itself));
        assert_eq!((on.link(a, b), on.link(b, c)), (Ok(()), Ok(())));
        assert_eq!(on.link(b, a), Err(LinkRefusal::Cycle));
        assert_eq!(on.link(c, a), Err(LinkRefusal::Cycle), "two levels up");
        assert_eq!(on.link(other, b), Err(LinkRefusal::Owned));
        assert_eq!(on.link(a, b), Err(LinkRefusal::Index), "a second time onto its own owner");
        assert!(!on.unlink(a, other) && !on.unlink(a, 0) && !on.unlink(id(9, 1), b));
        // the index moves on with nobody having taken it off the list
        on.rows.live[2] = id(2, 2);
        assert_eq!(on.link(a, id(2, 2)), Err(LinkRefusal::Index));
        assert_eq!(on.owner_of(id(2, 2)), 0, "a new tenant inherits no owner");
        assert_eq!(counts, PieceCounts { dead: 2, itself: 1, owned: 1, cycle: 2, index: 2, unlink: 3, ..PieceCounts::default() });
    }

    #[test]
    fn an_owner_that_died_with_its_list_owns_nothing() {
        let (mut r, mut counts) = (rows(6), PieceCounts::default());
        let mut on = Links { rows: &mut r, counts: &mut counts };
        let [owner, piece, other] = [1, 2, 3].map(|i| id(i, 1));
        assert_eq!(on.link(owner, piece), Ok(()));
        on.rows.live[1] = id(1, 2);
        assert_eq!(on.owner_of(piece), 0, "its row's new tenant still has the list, but is not the owner");
        assert_eq!(on.link(other, piece), Ok(()));
        assert!(on.unlink(other, piece));
        assert_eq!((on.rows.owner(2), on.rows.next(2)), (0, 0));
    }

    #[test]
    fn a_ring_ends_at_its_first_lap_and_a_long_list_at_the_cap() {
        let (mut r, mut counts) = (rows(400), PieceCounts::default());
        let mut on = Links { rows: &mut r, counts: &mut counts };
        on.rows.set_head(1, id(2, 1));
        on.rows.set_next(2, id(2, 1));
        assert_eq!((walked(&mut on, 1).len(), on.counts.rings), (1, 1));
        on.rows.set_next(2, id(3, 1));
        on.rows.set_next(3, id(2, 1));
        assert!(walked(&mut on, 1).len() <= 4 && on.counts.rings == 2);
        on.forget(1);
        on.forget(2);
        on.forget(3);
        for i in 2..302 {
            assert_eq!(on.link(id(1, 1), id(i, 1)), Ok(()));
        }
        let capped = on.counts.capped;
        assert_eq!((walked(&mut on, 1).len(), on.counts.capped), (WALK_CAP, capped + 1));
        on.drop_all(id(1, 1));
        assert!(walked(&mut on, 1).is_empty() && on.owner_of(id(301, 1)) == 0);
    }

    /// Random links, unlinks, deaths with and without the list being told, against lists of ids.
    #[test]
    fn churn_agrees_with_lists_of_ids() {
        let n = 24u32;
        let (mut r, mut counts) = (rows(n), PieceCounts::default());
        let mut lists: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut roll = |n: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 20) as u32 % n
        };
        let (mut made, mut refused) = (0, 0);
        let (steps, enough) = if cfg!(miri) { (100, 10) } else { (80_000, 10_000) };
        for _ in 0..steps {
            let mut on = Links { rows: &mut r, counts: &mut counts };
            let mut some = || 1 + roll(n - 1);
            let (p, c) = (some(), some());
            let (parent, piece) = (on.rows.live[p as usize], on.rows.live[c as usize]);
            let owner = |lists: &BTreeMap<u32, Vec<u32>>, x: u32| lists.iter().find(|(_, l)| l.contains(&x)).map(|(o, _)| *o);
            match roll(8) {
                0..=3 => {
                    let mut above = core::iter::successors(Some(parent), |&x| owner(&lists, x));
                    let good = !above.any(|x| x == piece) && owner(&lists, piece).is_none();
                    assert_eq!(on.link(parent, piece).is_ok(), good);
                    if good {
                        lists.entry(parent).or_default().insert(0, piece);
                        made += 1;
                    } else {
                        refused += 1;
                    }
                }
                4 | 5 => {
                    let there = lists.get(&parent).is_some_and(|l| l.contains(&piece));
                    assert_eq!(on.unlink(parent, piece), there);
                    if there {
                        lists.get_mut(&parent).unwrap().retain(|&x| x != piece);
                    }
                }
                6 => {
                    on.drop_all(parent);
                    lists.remove(&parent);
                }
                _ => {
                    // a record dies as the release does it: off its owner's list, its own list dropped, its row cleared
                    if let Some(o) = owner(&lists, piece) {
                        assert!(on.unlink(o, piece));
                        lists.get_mut(&o).unwrap().retain(|&x| x != piece);
                    }
                    on.drop_all(piece);
                    lists.remove(&piece);
                    on.forget(c as usize);
                    on.rows.live[c as usize] = id(c, 1 + (piece >> 20) % 5);
                }
            }
            for i in 1..n {
                let x = on.rows.live[i as usize];
                assert_eq!(walked(&mut on, x), lists.get(&x).cloned().unwrap_or_default());
                assert_eq!(on.owner_of(x), owner(&lists, x).unwrap_or(0));
            }
        }
        assert!(made > enough && refused > enough, "{made} made, {refused} refused");
        assert_eq!((counts.capped, counts.rings), (0, 0));
    }
}
