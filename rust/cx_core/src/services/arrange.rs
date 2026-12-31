//! Sorting the backpack: where each item belongs, given the places the player locked and what each page is for, and the
//! next single move that brings the backpack closer to that (`InventoryWindow.Sort.cs`).
//!
//! The server moves one item at a time and refuses a taken cell, so an item whose place is taken by another that has to move
//! too waits until that one is put aside in free cells. Every move is worked out from the grid as it is, not from a list made
//! at the start: a sort can be stopped, or the backpack change under it, after any move.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use super::inventory::{BAG_COLS, BAG_PAGES, BAG_ROWS, InvRect};
use super::transfer::{
    ANSWER_MOVED, ANSWER_NONE, ANSWER_REFUSED, MOVE_WAIT_MS, STEP_DONE, STEP_MERGE, STEP_PAGE, STEP_PLAN, STEP_SEND, STEP_WAIT, rest,
};

/// The backpack's pages: one page's cells fit a `u64`, and the pages a `u8`.
pub const PAGES: usize = BAG_PAGES as usize;
/// The most items a sort takes: every cell of every page.
pub const SORT_MAX: usize = (BAG_PAGES * BAG_COLS * BAG_ROWS) as usize;
/// The most places a player can lock: every cell.
pub const HOME_MAX: usize = SORT_MAX;

/// The kinds of `baseitems.2da` `StorePanel`: armor and clothing, weapons, potions and scrolls, jewelry and wands, the rest.
pub const KIND_COUNT: u8 = 5;
pub const KIND_REST: u8 = KIND_COUNT - 1;
const ROLE_KINDS: u32 = (1 << KIND_COUNT) - 1;
/// What a page is for: 0 anything, else a bit for each kind (`1 << kind`) and each of the player's own groups of items
/// (`1 << (ROLE_GROUP_BIT + group)`) it takes, or this: sorting leaves it alone.
pub const ROLE_LEAVE: u32 = 0x80;
pub const ROLE_GROUP_BIT: u32 = 8;
/// The most groups a player can make.
pub const GROUP_MAX: usize = 16;
pub const ROLE_GROUPS: u32 = ((1 << GROUP_MAX) - 1) << ROLE_GROUP_BIT;

/// `SortItem.flags`: it was on a page being sorted, so it belongs there again wherever it waits now. Set by
/// [`SortRun::plan`]; whoever lists the items anew for another plan carries it over.
pub const SORT_FLAG_OURS: u8 = 1;
/// `SortItem.flags`: the character cannot use it; it is not identified.
pub const SORT_FLAG_UNUSABLE: u8 = 2;
pub const SORT_FLAG_UNKNOWN: u8 = 4;

/// `SortHow.order`: what fits best, big before small; by kind; the most valuable first; the heaviest first; by name.
pub const ORDER_FIT: u8 = 0;
pub const ORDER_KIND: u8 = 1;
pub const ORDER_VALUE: u8 = 2;
pub const ORDER_WEIGHT: u8 = 3;
pub const ORDER_NAME: u8 = 4;

/// `SortHow.pack`, a bit each: from the right edge, from the bottom edge, and down the columns before along the rows.
pub const PACK_RIGHT: u8 = 1;
pub const PACK_BOTTOM: u8 = 2;
pub const PACK_DOWN: u8 = 4;

/// `SortHow.opts`, a bit each: what the character cannot use comes last; the unidentified come together, after the rest; stacks
/// of the same are put together first.
pub const OPT_UNUSABLE_LAST: u8 = 1;
pub const OPT_UNKNOWN_TOGETHER: u8 = 2;
pub const OPT_MERGE: u8 = 4;

/// `SortItem.state`: it stays where it is; it belongs at its `to_x` / `to_y`; the server refused to move it.
pub const SORT_STAYS: u8 = 0;
pub const SORT_MOVES: u8 = 1;
pub const SORT_REFUSED: u8 = 2;
/// While stacks are put together: it goes into another of the same; it only takes from others, being in its locked place.
const SORT_GIVES: u8 = 3;
const SORT_KEEPS: u8 = 4;

/// `SortRun.phase`: over; having its pages sent; moving items; putting stacks together, which is before any is moved.
pub const SORT_OFF: u8 = 0;
pub const SORT_READS: u8 = 1;
pub const SORT_RUNS: u8 = 2;
pub const SORT_MERGES: u8 = 3;

/// `SortRun.tier`: in the order asked for; that order, with small items in the gaps before; by size, since no other fits.
pub const TIER_KEPT: u8 = 0;
pub const TIER_GAPS: u8 = 1;
pub const TIER_SIZE: u8 = 2;

/// `SortRun.end`: everything is where it could go; no room to put anything aside; the backpack kept changing; the server did
/// not answer; it did not send a page; halted.
pub const SORT_END_DONE: u8 = 0;
pub const SORT_END_ROOM: u8 = 1;
pub const SORT_END_CHANGED: u8 = 2;
pub const SORT_END_SILENT: u8 = 3;
pub const SORT_END_PAGE: u8 = 4;
pub const SORT_END_HALTED: u8 = 5;

/// How long a page asked for is waited for.
pub const PAGE_WAIT_MS: i64 = 5_000;
/// How long an item that was moved, but is not shown on the page it went to, is waited for.
const SHOW_WAIT_MS: i64 = 2_000;
/// How often a sort is worked out again because the backpack changed under it.
const REPLANS: u8 = 2;
/// How long two stacks are waited for to become one. The server says nothing when it does not put them together.
const MERGE_WAIT_MS: i64 = 3_000;
/// How many such silences a sort takes before it leaves the stacks as they are.
const MERGE_MISSES: i32 = 3;
const CELLS: i32 = BAG_COLS * BAG_ROWS;
/// A name's first letters, eight to a number.
const NAME_WORDS: usize = 4;

/// One backpack item. Rows are display rows counted through the pages; an item not in view is at -1, -1.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SortItem {
    /// The name as [`name_key`] folds it: its first letters, to order by, and a hash, to know it again.
    pub name: [u64; NAME_WORDS],
    pub oid: u32,
    pub base: u32,
    pub name_hash: u32,
    pub stack: i32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub to_x: i32,
    pub to_y: i32,
    /// What the whole stack is worth, 0 for a plot item, and what it weighs, in tenths of a pound.
    pub value: u32,
    pub weight: i32,
    /// Equal for two whose stacks may be one ([`alike`]), and how many a stack holds.
    pub alike: u32,
    pub max_stack: i32,
    pub kind: u8,
    pub flags: u8,
    pub state: u8,
    /// How many others like it the server did not put it together with: only those with the same count are tried again.
    /// Whoever lists the items anew carries it over.
    pub apart: u8,
    /// The player's groups its name is in, as the bits a page's role has for them.
    pub groups: u32,
}

/// What the engine is asked about an item for a sort; see the fields of [`SortItem`].
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SortFacts {
    pub value: u32,
    pub weight: i32,
    pub alike: u32,
    pub max_stack: i32,
    pub kind: u8,
}

/// How a sort arranges the items: `ORDER_*`, `PACK_*` and `OPT_*`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SortHow {
    pub order: u8,
    pub pack: u8,
    pub opts: u8,
}

/// A place the player locked: kept free for the item that was in it, known by its type and name since object ids do not
/// outlast a session. `oid`: that item in this session, 0 until it is seen; it is known by that when its name changes.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct Home {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub base: u32,
    pub name_hash: u32,
    pub oid: u32,
}

const FNV_SEED: u32 = 0x811c_9dc5;

fn fnv(hash: u32, byte: u8) -> u32 {
    (hash ^ byte as u32).wrapping_mul(0x0100_0193)
}

/// A name's first letters as numbers that order like them, +2 before +10, and its FNV-1a hash; case does not count.
pub fn name_key(name: &[u8]) -> ([u64; NAME_WORDS], u32) {
    let (mut key, mut hash) = ([0u64; NAME_WORDS], FNV_SEED);
    let (mut n, mut number_end) = (0, 0);
    let mut put = |b: u8| {
        if n < 8 * NAME_WORDS {
            key[n / 8] |= (b as u64) << (56 - 8 * (n % 8));
            n += 1;
        }
    };
    for (i, b) in name.iter().map(u8::to_ascii_lowercase).enumerate() {
        hash = fnv(hash, b);
        if b.is_ascii_digit() && i >= number_end {
            // How long a number is goes before it, so that the longer one is the larger.
            let digits = name[i..].iter().take_while(|d| d.is_ascii_digit()).count();
            number_end = i + digits;
            put(b'0' + digits.min(9) as u8);
        }
        put(b);
    }
    (key, hash)
}

/// What two items have in common when their stacks may be one: whatever the client knows of what the server compares, as one
/// number. The server has the last word.
pub fn alike(parts: impl IntoIterator<Item = u32>) -> u32 {
    parts.into_iter().flat_map(u32::to_le_bytes).fold(FNV_SEED, fnv)
}

/// The cells a footprint covers: its page and that page's bits. None when it does not lie inside one page.
fn cells(x: i32, y: i32, w: i32, h: i32) -> Option<(usize, u64)> {
    if x < 0 || y < 0 || w < 1 || h < 1 || w > BAG_COLS || x > BAG_COLS - w || h > BAG_ROWS || y >= BAG_PAGES * BAG_ROWS {
        return None;
    }
    let row = y % BAG_ROWS;
    if row > BAG_ROWS - h {
        return None;
    }
    let line = ((1u64 << w) - 1) << x;
    let mask = (row..row + h).fold(0, |m, r| m | line << (r * BAG_COLS));
    Some(((y / BAG_ROWS) as usize, mask))
}

/// The taken cells of the backpack, a bit each.
#[derive(Copy, Clone, Default)]
struct Board([u64; PAGES]);

impl Board {
    fn add(&mut self, at: Option<(usize, u64)>) {
        if let Some((p, m)) = at {
            self.0[p] |= m;
        }
    }

    fn remove(&mut self, at: Option<(usize, u64)>) {
        if let Some((p, m)) = at {
            self.0[p] &= !m;
        }
    }

    fn hits(&self, at: Option<(usize, u64)>) -> bool {
        at.is_some_and(|(p, m)| self.0[p] & m != 0)
    }

    /// The first free cell for a footprint on page `page`, row by row from its top left.
    fn first_free(&self, page: usize, w: i32, h: i32) -> Option<(i32, i32)> {
        self.free_from(page, w, h, 0, 0).map(|(_, x, y)| (x, y))
    }

    /// The first free cell for a footprint on page `page`, counted the way `pack` has it and none before the `from`th, with its
    /// count.
    fn free_from(&self, page: usize, w: i32, h: i32, pack: u8, from: i32) -> Option<(i32, i32, i32)> {
        let top = page as i32 * BAG_ROWS;
        (from..CELLS).find_map(|n| {
            let (i, j) = if pack & PACK_DOWN != 0 { (n / BAG_ROWS, n % BAG_ROWS) } else { (n % BAG_COLS, n / BAG_COLS) };
            let x = if pack & PACK_RIGHT != 0 { BAG_COLS - w - i } else { i };
            let row = if pack & PACK_BOTTOM != 0 { BAG_ROWS - h - j } else { j };
            let free = (0..BAG_ROWS).contains(&row) && cells(x, top + row, w, h).is_some_and(|(p, m)| self.0[p] & m == 0);
            free.then_some((n, x, top + row))
        })
    }
}

fn overlap(a: Option<(usize, u64)>, b: Option<(usize, u64)>) -> bool {
    matches!((a, b), (Some((p, m)), Some((q, n))) if p == q && m & n != 0)
}

impl Home {
    fn at(&self) -> Option<(usize, u64)> {
        cells(self.x, self.y, self.w, self.h)
    }
}

impl SortItem {
    fn at(&self) -> Option<(usize, u64)> {
        cells(self.x, self.y, self.w, self.h)
    }

    fn to(&self) -> Option<(usize, u64)> {
        cells(self.to_x, self.to_y, self.w, self.h)
    }

    /// In view, and not where it belongs.
    fn away(&self) -> bool {
        self.state == SORT_MOVES && self.x >= 0 && (self.x, self.y) != (self.to_x, self.to_y)
    }

    /// It should be somewhere, but no page shows it: used up, put on, or on a page the client lost track of.
    fn lost(&self) -> bool {
        self.state == SORT_MOVES && self.x < 0
    }

    fn alike(&self, h: &Home) -> bool {
        self.base == h.base && self.w == h.w && self.h == h.h
    }

    /// It is in the place `h` is kept for it.
    fn home_in(&self, h: &Home) -> bool {
        (h.x, h.y) == (self.x, self.y) && self.alike(h) && (h.oid == self.oid || h.name_hash == self.name_hash)
    }

    /// Some of the stack's room is left.
    fn part_full(&self) -> bool {
        matches!(self.state, SORT_GIVES | SORT_KEEPS) && (1..self.max_stack).contains(&self.stack)
    }

    /// The server may put the two stacks together.
    fn pours_into(&self, o: &SortItem) -> bool {
        self.oid != o.oid && (self.base, self.alike, self.name_hash, self.apart) == (o.base, o.alike, o.name_hash, o.apart)
    }
}

impl SortHow {
    /// Size first, as a sort without any wishes has it. The most fits that way.
    fn by_size(self) -> SortHow {
        SortHow { order: ORDER_FIT, opts: 0, ..self }
    }

    /// The items that belong at the end: 1 for one not identified, 2 for one the character cannot use. By value the first of
    /// these always, since the price the game gives for one says nothing of what it is worth.
    fn class(self, it: &SortItem) -> u8 {
        let unknown = self.opts & OPT_UNKNOWN_TOGETHER != 0 || self.order == ORDER_VALUE;
        match it.flags {
            f if f & SORT_FLAG_UNKNOWN != 0 && unknown => 1,
            f if f & (SORT_FLAG_UNUSABLE | SORT_FLAG_UNKNOWN) == SORT_FLAG_UNUSABLE && self.opts & OPT_UNUSABLE_LAST != 0 => 2,
            _ => 0,
        }
    }

    /// What was asked for first; then tall before short, wide before narrow, and alike together.
    fn rank(self, it: &SortItem) -> impl Ord + use<> {
        let first = match self.order {
            ORDER_KIND => it.kind as i64,
            ORDER_VALUE => -(it.value as i64),
            ORDER_WEIGHT => -(it.weight as i64),
            _ => 0,
        };
        let name = if self.order == ORDER_NAME { it.name } else { [0; NAME_WORDS] };
        (self.class(it), first, name, -it.h, -it.w, it.kind, it.base, it.name, it.name_hash, -it.stack)
    }

    /// `b`, which comes after `a`, may not stand before it: kinds are not mixed, nor what belongs at the end with the rest. In
    /// any other order a small item fills a gap that taller ones left, else the pages would be half empty.
    fn parts(self, a: &SortItem, b: &SortItem) -> bool {
        self.class(a) != self.class(b) || (self.order == ORDER_KIND && a.kind != b.kind)
    }

    fn twins(self, a: &SortItem, b: &SortItem) -> bool {
        self.rank(a) == self.rank(b)
    }

    fn put_in_order(self, order: &mut [usize], items: &[SortItem]) {
        order.sort_by_key(|&i| (self.rank(&items[i]), items[i].y, items[i].x));
    }
}

/// Each place's own item, no item twice: the one known to be in it this session; else the first of its type and name, the
/// one in the place before others; else, for a place not matched this session, one of its type that is in it, since
/// identifying an item renames it. That last one may be a stranger, so the place goes on waiting for its own.
fn owners(items: &[SortItem], order: &[usize], homes: &mut [Home], inside: impl Fn(&Home) -> bool) -> Vec<Option<usize>> {
    let mut owner = vec![None; homes.len()];
    for pass in 0..4 {
        for k in 0..homes.len() {
            let h = homes[k];
            if owner[k].is_some() || !inside(&h) {
                continue;
            }
            let found = order.iter().copied().find(|&i| {
                let it = &items[i];
                let (named, here) = (it.name_hash == h.name_hash, (it.x, it.y) == (h.x, h.y));
                let own = match pass {
                    0 => h.oid != 0 && it.oid == h.oid,
                    1 => named && here,
                    2 => named,
                    _ => h.oid == 0 && here,
                };
                own && it.alike(&h) && !owner.contains(&Some(i))
            });
            if let Some(i) = found {
                owner[k] = Some(i);
                if pass < 3 {
                    (homes[k].oid, homes[k].name_hash) = (items[i].oid, items[i].name_hash);
                }
            }
        }
    }
    owner
}

/// A sort: what it is about, and how far it is. First its pages are read, then [`SortRun::plan`] works out where every item
/// belongs, then one move at a time is in flight, the next only once the server has answered it and the pace allows.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SortRun {
    pub phase: u8,
    pub halted: u8,
    pub end: u8,
    /// How often it was worked out again.
    pub replans: u8,
    /// What is sorted: the first `pages` pages, or only page `only` of them when it is not negative, by what each page is for.
    pub only: i8,
    pub pages: u8,
    /// Nothing but the locked places is put right, on every page, and other items move only out of those.
    pub homes_only: u8,
    /// Pages still to be read, and pages items were sent to, a bit each.
    pub unread: u8,
    pub used: u8,
    /// The rest after the server's answer is counted in `next_at_ms`.
    pub rested: u8,
    pub roles: [u32; PAGES],
    /// The item in flight, -1 for none, and the cell it was sent to.
    pub current: i32,
    pub at_x: i32,
    pub at_y: i32,
    pub sends: i32,
    /// Moves the plan may still take.
    pub budget: i32,
    /// Items the plan has to move, those of them not in place yet, those with no room where they belong, and those the
    /// server refused to move.
    pub far: i32,
    pub left: i32,
    pub stuck: i32,
    pub refused: i32,
    pub how: SortHow,
    /// How far `how` could be followed, `TIER_*`.
    pub tier: u8,
    pub sent_at_ms: i64,
    pub next_at_ms: i64,
    /// Since when a page is waited for, -1 for none.
    pub page_at_ms: i64,
}

const WAIT: (u8, i32, i32, i32) = (STEP_WAIT, -1, 0, 0);

impl SortRun {
    /// Sort page `only`, or the first `pages` when it is negative. The pace of a sort before this one still holds.
    pub fn start(&mut self, only: i32, pages: i32, roles: [u32; PAGES], homes_only: bool, how: SortHow) {
        *self = SortRun {
            phase: SORT_READS,
            only: only.clamp(-1, BAG_PAGES - 1) as i8,
            pages: pages.clamp(0, BAG_PAGES) as u8,
            homes_only: homes_only as u8,
            how: if homes_only { how.by_size() } else { how },
            roles,
            current: -1,
            next_at_ms: self.next_at_ms,
            page_at_ms: -1,
            ..SortRun::default()
        };
        self.unread = self.scope();
    }

    /// Send no further item. The run ends once the one in flight is answered.
    pub fn halt(&mut self) {
        self.halted = 1;
    }

    fn takes(&self, page: usize) -> bool {
        page < self.pages as usize
            && (self.homes_only != 0 || if self.only >= 0 { page == self.only as usize } else { self.roles[page] != ROLE_LEAVE })
    }

    fn scope(&self) -> u8 {
        (0..PAGES).filter(|&p| self.takes(p)).fold(0, |m, p| m | 1 << p)
    }

    /// Why the item may be packed onto page `page`, the better reason the lower: 0 the page is for a group the item is in, 1 for
    /// its kind, 2 for anything. One that only makes room for a locked item may stay on its page, whatever that is for.
    fn suits(&self, page: usize, it: &SortItem) -> Option<u8> {
        if self.homes_only != 0 && it.at().is_some_and(|(p, _)| p == page) {
            return Some(0);
        }
        if self.only >= 0 {
            return (page == self.only as usize).then_some(0);
        }
        match self.roles[page] {
            _ if page >= self.pages as usize => None,
            0 => Some(2),
            ROLE_LEAVE => None,
            role if role & it.groups & ROLE_GROUPS != 0 => Some(0),
            role => (role & 1 << it.kind.min(KIND_REST) != 0).then_some(1),
        }
    }

    /// An item on page `home` that is in another's way may wait on page `page`: not on one to be left alone, unless it is the
    /// one being sorted or, with only the locked items to bring back, the one it is on.
    fn parks(&self, page: usize, home: usize) -> bool {
        page < self.pages as usize
            && (page as i32 == self.only as i32 || self.roles[page] != ROLE_LEAVE || (self.homes_only != 0 && page == home))
    }

    /// Work out where every item belongs, into its `to_x` / `to_y` / `state`; returns how many are not there now, 0 ending
    /// the run. A locked place takes its own item, wherever that is among the sorted pages, and no other. The rest are packed
    /// onto the pages meant for a group they are in, then onto those for their kind, then onto those for anything; what fits on none stays where it is and the others
    /// are packed round it. With stacks to put together first it is those that are counted, and the rest is planned after.
    pub fn plan(&mut self, items: &mut [SortItem], homes: &mut [Home]) -> i32 {
        if self.how.opts & OPT_MERGE != 0 && self.homes_only == 0 {
            self.far = self.pool(items, homes);
            if self.far > 0 {
                (self.phase, self.left, self.budget) = (SORT_MERGES, self.far, MERGE_MISSES);
                return self.far;
            }
            self.how.opts &= !OPT_MERGE;
        }
        let mut order: Vec<usize> = Vec::with_capacity(items.len());
        for (i, it) in items.iter_mut().enumerate() {
            (it.to_x, it.to_y, it.state) = (it.x, it.y, SORT_STAYS);
            if it.at().is_some_and(|(p, _)| self.takes(p) || it.flags & SORT_FLAG_OURS != 0) {
                (it.state, it.flags) = (SORT_MOVES, it.flags | SORT_FLAG_OURS);
                order.push(i);
            } else if it.x < 0 && it.flags & SORT_FLAG_OURS != 0 && self.replans < REPLANS {
                // Not on the pages read again: looked for once more before it counts as used up or put on.
                it.state = SORT_MOVES;
            }
        }
        let (how, by_size) = (self.how, self.how.by_size());
        by_size.put_in_order(&mut order, items);
        let owner = owners(items, &order, homes, |h| h.at().is_some_and(|(p, _)| self.takes(p)));
        let mut live: Vec<bool> = homes.iter().map(|h| h.at().is_some_and(|(p, _)| self.takes(p))).collect();

        // By size the most fits. The order asked for is kept as strictly as it can be without leaving out more than that does.
        (self.how, self.tier) = (by_size, TIER_KEPT);
        self.stuck = self.lay(items, &order, homes, &owner, &mut live, false);
        if how != by_size {
            let mut wanted = order.clone();
            how.put_in_order(&mut wanted, items);
            self.how = how;
            let kept = [(TIER_KEPT, true), (TIER_GAPS, false)].into_iter().find_map(|(tier, strict)| {
                let stuck = self.lay(items, &wanted, homes, &owner, &mut live, strict);
                (stuck <= self.stuck).then_some((tier, stuck))
            });
            if let Some((tier, stuck)) = kept {
                (self.tier, self.stuck) = (tier, stuck);
            } else {
                self.how = by_size;
                self.lay(items, &order, homes, &owner, &mut live, false);
                (self.how, self.tier) = (how, TIER_SIZE);
            }
        }
        let laid = if self.tier == TIER_SIZE { by_size } else { how };
        if self.homes_only != 0 {
            let missing = |k: &usize| owner[*k].is_some_and(|i| (items[i].x, items[i].y) != (homes[*k].x, homes[*k].y));
            self.stuck = (0..homes.len()).filter(|&k| !live[k]).filter(missing).count() as i32;
        }

        // Of two that are alike, the one already in the other's place keeps it.
        for a in 0..items.len() {
            if !items[a].away() {
                continue;
            }
            let here = (items[a].x, items[a].y);
            let twin = (0..items.len())
                .find(|&b| b != a && items[b].state == SORT_MOVES && (items[b].to_x, items[b].to_y) == here && laid.twins(&items[a], &items[b]));
            if let Some(b) = twin {
                (items[b].to_x, items[b].to_y) = (items[a].to_x, items[a].to_y);
                (items[a].to_x, items[a].to_y) = here;
            }
        }
        self.far = items.iter().filter(|it| it.away() || it.lost()).count() as i32;
        self.left = self.far;
        self.refused = 0;
        self.budget = 4 * items.len() as i32 + 16;
        (self.phase, self.end) = (if self.far > 0 { SORT_RUNS } else { SORT_OFF }, SORT_END_DONE);
        self.far
    }

    /// Place the items of `order`, whatever an earlier call made of them, and return how many fit nowhere. Each round packs
    /// what is left: what fits nowhere stays, and the next round packs round it.
    fn lay(&self, items: &mut [SortItem], order: &[usize], homes: &[Home], owner: &[Option<usize>], live: &mut [bool], strict: bool) -> i32 {
        for &i in order {
            (items[i].to_x, items[i].to_y, items[i].state) = (items[i].x, items[i].y, SORT_MOVES);
        }
        let mut stuck = 0;
        loop {
            if self.homes_only != 0 {
                keep_to_homes(items, order, homes, owner, live);
            }
            let Some(i) = self.pack(items, order, homes, owner, live, strict) else {
                return stuck;
            };
            stuck += 1;
            (items[i].to_x, items[i].to_y, items[i].state) = (items[i].x, items[i].y, SORT_STAYS);
            if self.homes_only != 0 {
                // What stands there has nowhere to go, so the place cannot be cleared and its item is not brought back.
                for k in 0..homes.len() {
                    live[k] &= owner[k] != Some(i) && !overlap(homes[k].at(), items[i].at());
                }
            }
        }
    }

    /// One round of packing; returns the first item that fits nowhere. `strict`: none stands before one that is to come before
    /// it, so the order is seen in the pages, at the price of the gaps that leaves.
    fn pack(&self, items: &mut [SortItem], order: &[usize], homes: &[Home], owner: &[Option<usize>], live: &[bool], strict: bool) -> Option<usize> {
        let mut board = Board::default();
        for it in items.iter().filter(|it| it.state == SORT_STAYS) {
            board.add(it.at());
        }
        let mut placed = vec![false; items.len()];
        for (k, h) in homes.iter().enumerate() {
            // With only the locked items to bring back, a place whose own is not here keeps nothing out.
            if !live[k] || board.hits(h.at()) || (self.homes_only != 0 && owner[k].is_none()) {
                continue;
            }
            board.add(h.at());
            if let Some(i) = owner[k]
                && items[i].state == SORT_MOVES
            {
                (items[i].to_x, items[i].to_y) = (h.x, h.y);
                placed[i] = true;
            }
        }
        // From which cell on each page takes the item, and from which it will take those that may not stand before it.
        let (mut from, mut after) = ([0; PAGES], [0; PAGES]);
        let mut last: Option<SortItem> = None;
        for &i in order {
            let it = items[i];
            if it.state != SORT_MOVES || placed[i] {
                continue;
            }
            if strict && last.is_some_and(|l| self.how.parts(&l, &it)) {
                from = after;
            }
            last = Some(it);
            let mut pages: [usize; PAGES] = core::array::from_fn(|p| p);
            if self.homes_only != 0 {
                pages.sort_by_key(|&p| Some(p) != it.at().map(|(p, _)| p));
            }
            let spot = (0..3).find_map(|best| {
                let fit = |&p: &usize| Some((p, board.free_from(p, it.w, it.h, self.how.pack, from[p])?));
                pages.iter().filter(|&&p| self.suits(p, &it) == Some(best)).find_map(fit)
            });
            let Some((page, (n, x, y))) = spot else {
                return Some(i);
            };
            (items[i].to_x, items[i].to_y) = (x, y);
            board.add(items[i].to());
            after[page] = after[page].max(n);
            for p in (0..page).filter(|&p| self.roles[p] == self.roles[page]) {
                after[p] = CELLS;
            }
        }
        None
    }

    /// List the stacks with room left, and which of them may only take; returns how many requests put together what can be.
    fn pool(&self, items: &mut [SortItem], homes: &[Home]) -> i32 {
        for it in items.iter_mut() {
            let ours = it.at().is_some_and(|(p, _)| self.takes(p)) && it.flags & SORT_FLAG_UNKNOWN == 0;
            it.state = match ours {
                false => SORT_STAYS,
                true if homes.iter().any(|h| it.home_in(h)) => SORT_KEEPS,
                true => SORT_GIVES,
            };
        }
        let (mut all, mut n) = (items.to_vec(), 0);
        while let Some((i, j)) = next_merge(&all, -1) {
            let moved = all[i].stack.min(all[j].max_stack - all[j].stack);
            (all[i].stack, all[j].stack, n) = (all[i].stack - moved, all[j].stack + moved, n + 1);
        }
        n
    }

    /// Put stacks together, one request at a time, on the page of the one that is emptied: only there does the client see
    /// that it was. `stack`: how many the one in flight holds now.
    fn merge(&mut self, items: &mut [SortItem], now: &[InvRect], streamed: i32, stack: i32, now_ms: i64, pace_ms: i64) -> (u8, i32, i32, i32) {
        if let (Ok(i), Ok(j)) = (usize::try_from(self.current), usize::try_from(self.at_x))
            && i.max(j) < items.len()
        {
            let left = if now.iter().any(|r| r.oid == items[i].oid) { stack.max(0) } else { 0 };
            if streamed >= 0 && left < items[i].stack {
                rest(&mut self.rested, &mut self.next_at_ms, self.sent_at_ms, now_ms, pace_ms);
                items[j].stack = (items[j].stack + items[i].stack - left).min(items[j].max_stack);
                items[i].stack = left;
                self.left = (self.left - 1).max(0);
            } else if now_ms.saturating_sub(self.sent_at_ms) >= MERGE_WAIT_MS {
                items[i].apart = items[i].apart.saturating_add(1);
                self.budget -= 1;
            } else {
                return WAIT;
            }
            self.current = -1;
        }
        if self.halted != 0 {
            return self.finish(SORT_END_HALTED);
        }
        if now_ms < self.next_at_ms {
            return WAIT;
        }
        if streamed < 0 {
            return if self.ask(0, now_ms, pace_ms).0 == STEP_DONE { (STEP_DONE, -1, 0, 0) } else { WAIT };
        }
        for it in items.iter_mut().filter(|it| !now.iter().any(|r| r.oid == it.oid)) {
            it.state = SORT_STAYS;
        }
        let next = if self.budget > 0 { next_merge(items, streamed) } else { None };
        let Some((i, j)) = next else {
            // The sort itself is worked out from the stacks as they are now.
            self.how.opts &= !OPT_MERGE;
            (self.far, self.left, self.page_at_ms) = (0, 0, -1);
            return (STEP_PLAN, -1, 0, 0);
        };
        let page = items[i].y / BAG_ROWS;
        if page != streamed {
            return self.ask(page, now_ms, pace_ms);
        }
        (self.current, self.at_x, self.at_y) = (i as i32, j as i32, items[i].y);
        self.sends += 1;
        self.page_at_ms = -1;
        self.sent_at_ms = now_ms;
        self.next_at_ms = now_ms.saturating_add(pace_ms.max(0));
        self.rested = 0;
        (STEP_MERGE, i as i32, j as i32, items[i].y)
    }

    /// Advance once a frame. `now` is the backpack as shown; `streamed` the page the server streams, -1 while another is on its
    /// way; `seen` the pages whose contents are known, a bit each; `stack` how many `items[current]` holds now. [`STEP_SEND`]
    /// asks for `items[index]` to be moved to the cell returned with it, [`STEP_MERGE`] for its stack to go into that of the item
    /// whose index is returned as the column, [`STEP_PAGE`] for the page in that cell's row, [`STEP_PLAN`] for the items as they
    /// are now and a call of [`SortRun::plan`]. After [`STEP_DONE`], `end` tells why.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        items: &mut [SortItem],
        now: &[InvRect],
        streamed: i32,
        seen: u8,
        answer: u8,
        stack: i32,
        now_ms: i64,
        pace_ms: i64,
    ) -> (u8, i32, i32, i32) {
        if self.phase == SORT_OFF {
            return WAIT;
        }
        if self.phase == SORT_READS {
            return self.read(streamed, now_ms, pace_ms);
        }
        if self.phase == SORT_MERGES {
            return self.merge(items, now, streamed, stack, now_ms, pace_ms);
        }
        for it in items.iter_mut() {
            let r = now.iter().find(|r| r.oid == it.oid).filter(|r| cells(r.x, r.y, it.w, it.h).is_some());
            (it.x, it.y) = r.map_or((-1, -1), |r| (r.x, r.y));
        }
        if self.current >= 0
            && let Some(it) = items.get_mut(self.current as usize)
        {
            let there = (it.x, it.y) == (self.at_x, self.at_y);
            if there || answer != ANSWER_NONE {
                rest(&mut self.rested, &mut self.next_at_ms, self.sent_at_ms, now_ms, pace_ms);
            }
            if !there && answer == ANSWER_REFUSED {
                it.state = SORT_REFUSED;
                self.refused += 1;
            } else if !there && (self.halted == 0 || answer != ANSWER_MOVED) {
                // Waited for until it shows, since the next move is worked out from the grid; it does only while the server
                // streams the page it went to.
                if now_ms.saturating_sub(self.sent_at_ms) >= MOVE_WAIT_MS {
                    return self.finish(SORT_END_SILENT);
                }
                let page = self.at_y / BAG_ROWS;
                if answer != ANSWER_MOVED || streamed < 0 {
                    return WAIT;
                }
                if streamed != page {
                    if now_ms < self.next_at_ms {
                        return WAIT;
                    }
                    self.next_at_ms = now_ms.saturating_add(pace_ms.max(0));
                    return (STEP_PAGE, -1, 0, page);
                }
                // Moved, and gone from there before it showed: used up or put on. It is looked for at the end.
                if self.page_at_ms < 0 {
                    self.page_at_ms = now_ms;
                }
                if it.x >= 0 || now_ms.saturating_sub(self.page_at_ms) < SHOW_WAIT_MS {
                    return WAIT;
                }
            }
            (self.current, self.page_at_ms) = (-1, -1);
        }
        self.left = items.iter().filter(|it| it.away() || it.lost()).count() as i32;
        if self.halted != 0 {
            return self.finish(SORT_END_HALTED);
        }
        if now_ms < self.next_at_ms {
            return WAIT;
        }
        // Between two pages nothing is worked out: the grid is about to change.
        if streamed < 0 {
            return if self.ask(0, now_ms, pace_ms).0 == STEP_DONE { (STEP_DONE, -1, 0, 0) } else { WAIT };
        }
        let Some((i, x, y)) = self.next_move(items, now, streamed, seen).filter(|_| self.budget > 0) else {
            return self.settle(items, now);
        };
        let page = y / BAG_ROWS;
        if page != streamed {
            return self.ask(page, now_ms, pace_ms);
        }
        (self.current, self.at_x, self.at_y) = (i as i32, x, y);
        self.sends += 1;
        self.budget -= 1;
        self.used |= 1 << page;
        self.page_at_ms = -1;
        self.sent_at_ms = now_ms;
        self.next_at_ms = now_ms.saturating_add(pace_ms.max(0));
        self.rested = 0;
        (STEP_SEND, i as i32, x, y)
    }

    /// Have the pages sent once each, so that the plan is made from what is there now.
    fn read(&mut self, streamed: i32, now_ms: i64, pace_ms: i64) -> (u8, i32, i32, i32) {
        if self.halted != 0 {
            return self.finish(SORT_END_HALTED);
        }
        if (0..BAG_PAGES).contains(&streamed) && self.unread & 1 << streamed != 0 {
            self.unread &= !(1 << streamed);
            self.page_at_ms = -1;
        }
        if self.unread == 0 { (STEP_PLAN, -1, 0, 0) } else { self.ask(self.unread.trailing_zeros() as i32, now_ms, pace_ms) }
    }

    /// Have page `page` streamed. The server sends a page whole, so one counts in the pace as a move does.
    fn ask(&mut self, page: i32, now_ms: i64, pace_ms: i64) -> (u8, i32, i32, i32) {
        if self.page_at_ms < 0 {
            if now_ms < self.next_at_ms {
                return WAIT;
            }
            self.page_at_ms = now_ms;
            self.next_at_ms = now_ms.saturating_add(pace_ms.max(0));
        }
        if now_ms.saturating_sub(self.page_at_ms) >= PAGE_WAIT_MS { self.finish(SORT_END_PAGE) } else { (STEP_PAGE, -1, 0, page) }
    }

    /// No further move. When an item is out of sight or something new stands in a place, the pages are read and the sort is
    /// worked out again, so that none is left waiting where it was put aside.
    fn settle(&mut self, items: &[SortItem], now: &[InvRect]) -> (u8, i32, i32, i32) {
        let new = |r: &InvRect, to| overlap(cells(r.x, r.y, r.w, r.h), to) && !items.iter().any(|o| o.oid == r.oid && o.state != SORT_STAYS);
        let changed = items.iter().any(|it| {
            let taken = || now.iter().any(|r| new(r, it.to()));
            it.lost() || (it.away() && (self.budget <= 0 || it.to().is_none() || taken())) || (it.state == SORT_REFUSED && taken())
        });
        if changed && self.replans < REPLANS {
            self.replans += 1;
            (self.phase, self.unread, self.page_at_ms) = (SORT_READS, self.scope() | self.used, -1);
            return WAIT;
        }
        self.finish(if changed {
            SORT_END_CHANGED
        } else if self.left > 0 && self.refused == 0 {
            SORT_END_ROOM
        } else {
            SORT_END_DONE
        })
    }

    fn finish(&mut self, end: u8) -> (u8, i32, i32, i32) {
        (self.phase, self.end, self.current) = (SORT_OFF, end, -1);
        (STEP_DONE, -1, 0, 0)
    }

    /// The next move: item `index` to a free cell, either where it belongs or, when it is in another's way, aside.
    fn next_move(&self, items: &[SortItem], now: &[InvRect], streamed: i32, seen: u8) -> Option<(usize, i32, i32)> {
        let mut board = Board::default();
        for r in now {
            board.add(cells(r.x, r.y, r.w, r.h));
        }
        let far = |p: usize| p as i32 != streamed;

        // One whose place is free, on the page the server streams if there is one: each other page costs a request.
        let mut best: Option<(bool, usize, usize)> = None;
        for (i, it) in items.iter().enumerate().filter(|(_, it)| it.away()) {
            let mut rest = board;
            rest.remove(it.at());
            if let Some((p, _)) = it.to()
                && !rest.hits(it.to())
            {
                let rank = (far(p), p, i);
                if best.is_none_or(|b| rank < b) {
                    best = Some(rank);
                }
            }
        }
        if let Some((_, _, i)) = best {
            return Some((i, items[i].to_x, items[i].to_y));
        }

        // None: every one left is in another's way. Put aside what stands in the place with the fewest in it. Each such move
        // leaves that place with fewer still, so it is free before another is begun, and what is in its place never moves again.
        let in_way = |i: usize| items.iter().enumerate().filter(move |(j, o)| *j != i && overlap(o.at(), items[i].to()));
        let mut waiting = [(0u16, 0u16); SORT_MAX];
        let mut n = 0;
        let mut wanted = Board::default();
        for (i, it) in items.iter().enumerate().take(SORT_MAX).filter(|(_, it)| it.away()) {
            wanted.add(it.to());
            let movable = |r: &InvRect| items.iter().any(|o| o.oid == r.oid && (o.away() || o.oid == it.oid));
            if now.iter().all(|r| !overlap(cells(r.x, r.y, r.w, r.h), it.to()) || movable(r)) {
                waiting[n] = (in_way(i).count() as u16, i as u16);
                n += 1;
            }
        }
        waiting[..n].sort_unstable();
        for i in waiting[..n].iter().map(|w| w.1 as usize) {
            for (j, b) in in_way(i) {
                let home = b.at().map_or(0, |(p, _)| p);
                // A page not seen yet comes last: it is asked for, and what it holds decides.
                let mut pages: [usize; PAGES] = core::array::from_fn(|p| p);
                pages.sort_unstable_by_key(|&p| (p != home, seen & 1 << p == 0, far(p), p));
                for keep_clear in [true, false] {
                    let mut full = board;
                    full.add(items[i].to());
                    if keep_clear {
                        for p in 0..PAGES {
                            full.0[p] |= wanted.0[p];
                        }
                    }
                    let spot = pages.iter().filter(|&&p| self.parks(p, home)).find_map(|&p| full.first_free(p, b.w, b.h));
                    if let Some((x, y)) = spot {
                        return Some((j, x, y));
                    }
                }
            }
        }
        None
    }
}

/// Two stacks to put together, the first into the second. The first is one on the page the server streams if there is one, and
/// the smallest there; the second a locked one before others, and the fullest, so that as few requests as can be are made.
fn next_merge(items: &[SortItem], streamed: i32) -> Option<(usize, usize)> {
    let into = |i: usize| {
        let fits = |j: &usize| items[*j].part_full() && items[i].pours_into(&items[*j]);
        (0..items.len()).filter(fits).max_by_key(|&j| (items[j].state == SORT_KEEPS, items[j].stack, core::cmp::Reverse(j)))
    };
    let gives = |i: &usize| items[*i].state == SORT_GIVES && items[*i].part_full();
    let mut from: Option<((bool, i32, usize), usize)> = None;
    for i in (0..items.len()).filter(gives) {
        let rank = (items[i].y / BAG_ROWS != streamed, items[i].stack, i);
        if from.is_none_or(|(best, _)| rank < best)
            && let Some(j) = into(i)
        {
            from = Some((rank, j));
        }
    }
    from.map(|((_, _, i), j)| (i, j))
}

/// With only the locked items to bring back, those move, and what stands in the place of one that is elsewhere.
fn keep_to_homes(items: &mut [SortItem], order: &[usize], homes: &[Home], owner: &[Option<usize>], live: &[bool]) {
    for &i in order {
        let at = items[i].at();
        let moves = (0..homes.len()).filter(|&k| live[k]).any(|k| owner[k] == Some(i) || (owner[k].is_some() && overlap(at, homes[k].at())));
        (items[i].to_x, items[i].to_y) = (items[i].x, items[i].y);
        items[i].state = if moves { SORT_MOVES } else { SORT_STAYS };
    }
}

/// Know the items that are in their places by their object ids from now on, so that each is still the one once it is renamed.
pub fn meet(homes: &mut [Home], items: &[SortItem]) {
    for h in homes.iter_mut().filter(|h| h.oid == 0) {
        let own = items.iter().find(|it| (it.x, it.y) == (h.x, h.y) && it.name_hash == h.name_hash && it.alike(h));
        h.oid = own.map_or(0, |it| it.oid);
    }
}

/// Lock each of `items` to the place it is in, giving up the one it had and those it covers a part of.
pub fn lock(homes: &mut Vec<Home>, items: &[SortItem]) {
    for it in items.iter().filter(|it| it.at().is_some()) {
        homes.retain(|h| !overlap(h.at(), it.at()) && (h.oid == 0 || h.oid != it.oid));
        if homes.len() < HOME_MAX {
            homes.push(Home { x: it.x, y: it.y, w: it.w, h: it.h, base: it.base, name_hash: it.name_hash, oid: it.oid });
        }
    }
}

/// Lock `item` to the place it is in, or give that place up when it is the item's already.
pub fn toggle(homes: &mut Vec<Home>, item: &SortItem) {
    match homes.iter().position(|h| item.home_in(h)) {
        Some(k) => drop(homes.remove(k)),
        None => lock(homes, core::slice::from_ref(item)),
    }
}

/// Give up the place that covers the cell (`x`, `y`).
pub fn unlock_at(homes: &mut Vec<Home>, x: i32, y: i32) {
    homes.retain(|h| !overlap(h.at(), cells(x, y, 1, 1)));
}

/// Give up the places on page `page`, or all of them when it is negative.
pub fn unlock(homes: &mut Vec<Home>, page: i32) {
    homes.retain(|h| page >= 0 && h.y / BAG_ROWS != page);
}

/// What a page is for once the player ticks or unticks `bit`, that of a kind or of a group: with every kind ticked and no
/// group, or nothing, anything.
pub fn toggle_role(role: u32, bit: u32) -> u32 {
    let ticked = (if role == ROLE_LEAVE { 0 } else { role }) ^ bit & (ROLE_KINDS | ROLE_GROUPS);
    if ticked == ROLE_KINDS { 0 } else { ticked }
}

// ---- what the player set, as cx.cfg holds it ----

/// `x.y.w.h.type.name` for each place, `;` between them.
pub fn encode_homes(homes: &[Home]) -> String {
    let one = |h: &Home| format!("{}.{}.{}.{}.{}.{:x}", h.x, h.y, h.w, h.h, h.base, h.name_hash);
    homes.iter().map(one).collect::<Vec<_>>().join(";")
}

/// The places of a saved text. One that does not parse, lies outside a page or overlaps an earlier one is left out.
pub fn decode_homes(text: &str) -> Vec<Home> {
    let mut out: Vec<Home> = Vec::new();
    let mut board = Board::default();
    for part in text.split(';') {
        let f: Vec<&str> = part.split('.').collect();
        let [x, y, w, h, base, name] = f[..] else {
            continue;
        };
        let (Ok(x), Ok(y), Ok(w), Ok(h), Ok(base), Ok(name_hash)) =
            (x.parse(), y.parse(), w.parse(), h.parse(), base.parse(), u32::from_str_radix(name, 16))
        else {
            continue;
        };
        let at = cells(x, y, w, h);
        if at.is_none() || board.hits(at) || out.len() >= HOME_MAX {
            continue;
        }
        board.add(at);
        out.push(Home { x, y, w, h, base, name_hash, oid: 0 });
    }
    out
}

/// One number for each page, `.` between them.
pub fn encode_roles(roles: &[u32; PAGES]) -> String {
    roles.iter().map(u32::to_string).collect::<Vec<_>>().join(".")
}

pub fn decode_roles(text: &str) -> [u32; PAGES] {
    let mut out = [0; PAGES];
    for (slot, part) in out.iter_mut().zip(text.split('.')) {
        *slot = match part.parse() {
            Ok(ROLE_LEAVE) => ROLE_LEAVE,
            Ok(role) if role & !(ROLE_KINDS | ROLE_GROUPS) == 0 => role,
            _ => 0,
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::inventory::{INVALID_OID, fits_grid};
    use crate::services::transfer::ANSWER_NONE;

    struct Rng(u64);
    impl Rng {
        fn below(&mut self, n: i32) -> i32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 33) as i32 % n.max(1)
        }
    }

    /// The role bit of the player's group `n`.
    const fn group(n: u32) -> u32 {
        1 << (ROLE_GROUP_BIT + n)
    }

    const ANYTHING: [u32; PAGES] = [0; PAGES];
    const EVERY: u8 = 0x3f;

    fn sorting(only: i32, roles: [u32; PAGES], homes_only: bool) -> SortRun {
        let mut run = SortRun::default();
        run.start(only, BAG_PAGES, roles, homes_only, SortHow::default());
        run
    }

    fn all(roles: [u32; PAGES]) -> SortRun {
        sorting(-1, roles, false)
    }

    fn page(only: i32) -> SortRun {
        sorting(only, ANYTHING, false)
    }

    fn back(roles: [u32; PAGES]) -> SortRun {
        sorting(-1, roles, true)
    }

    fn item(oid: u32, x: i32, y: i32, w: i32, h: i32) -> SortItem {
        SortItem { oid, base: oid, name_hash: oid, x, y, w, h, ..SortItem::default() }
    }

    fn home(x: i32, y: i32, w: i32, h: i32, base: u32, name_hash: u32) -> Home {
        Home { x, y, w, h, base, name_hash, oid: 0 }
    }

    fn rects(items: &[SortItem]) -> Vec<InvRect> {
        items.iter().filter(|i| i.x >= 0).map(|i| InvRect { oid: i.oid, x: i.x, y: i.y, w: i.w, h: i.h }).collect()
    }

    fn at(items: &[SortItem]) -> Vec<(i32, i32)> {
        items.iter().map(|i| (i.x, i.y)).collect()
    }

    fn overlapping(r: &[InvRect]) -> bool {
        r.iter().enumerate().any(|(i, a)| !fits_grid(&r[..i], a.x, a.y, a.w, a.h, INVALID_OID, BAG_COLS, BAG_ROWS, BAG_PAGES))
    }

    /// Fill about `percent` of the first `pages` pages with items of the game's usual sizes.
    fn backpack(rng: &mut Rng, pages: i32, percent: i32) -> Vec<SortItem> {
        const SIZES: [(i32, i32); 8] = [(1, 1), (1, 1), (1, 2), (2, 2), (2, 3), (1, 4), (2, 1), (1, 3)];
        let mut out: Vec<SortItem> = Vec::new();
        let mut area = 0;
        for _ in 0..4_000 {
            if area * 100 >= percent * pages * 60 {
                break;
            }
            let (w, h) = SIZES[rng.below(8) as usize];
            let (x, y) = (rng.below(BAG_COLS - w + 1), rng.below(pages) * BAG_ROWS + rng.below(BAG_ROWS - h + 1));
            if fits_grid(&rects(&out), x, y, w, h, INVALID_OID, BAG_COLS, BAG_ROWS, pages) {
                let base = (w * 10 + h) as u32;
                let name_hash = rng.below(3) as u32;
                out.push(SortItem { base, name_hash, name: [name_hash as u64, 0, 0, 0], kind: rng.below(5) as u8, ..item(1 + out.len() as u32, x, y, w, h) });
                area += w * h;
            }
        }
        out
    }

    /// Play a sort against a server that moves an item within the backpack only onto free cells. `items` end up where the
    /// server has them. Stops after `stop_after` moves unless that is 0. Returns the number of pages asked for once it moved.
    fn play(run: &mut SortRun, items: &mut [SortItem], homes: &mut [Home], seen: u8, stop_after: i32) -> i32 {
        let mut pack = rects(items);
        let (mut streamed, mut asked, mut answer) = (0, 0, ANSWER_NONE);
        let mut last = i64::MIN / 2;
        for frame in 0..400_000i64 {
            let now = frame * 50;
            match run.step(items, &pack, streamed, seen, answer, 0, now, 500) {
                (STEP_SEND, i, x, y) => {
                    assert!(now - last >= 500, "no two requests within the pace");
                    last = now;
                    assert_eq!(y / BAG_ROWS, streamed, "only onto the page the server streams");
                    let it = items[i as usize];
                    assert!(fits_grid(&pack, x, y, it.w, it.h, it.oid, BAG_COLS, BAG_ROWS, BAG_PAGES), "onto free cells");
                    let r = pack.iter_mut().find(|r| r.oid == it.oid).unwrap();
                    (r.x, r.y) = (x, y);
                    answer = ANSWER_MOVED;
                    if run.sends == stop_after {
                        break;
                    }
                }
                (STEP_PAGE, _, _, p) => {
                    assert!(now - last >= 500, "a page counts in the pace");
                    last = now;
                    streamed = p;
                    asked += (run.phase == SORT_RUNS) as i32;
                }
                (STEP_PLAN, ..) => {
                    if run.plan(items, homes) == 0 {
                        break;
                    }
                }
                (STEP_WAIT, ..) => {}
                (end, ..) => {
                    assert_eq!(end, STEP_DONE);
                    break;
                }
            }
        }
        assert!(stop_after > 0 || run.phase == SORT_OFF, "the sort never ended");
        for it in items.iter_mut() {
            (it.x, it.y) = pack.iter().find(|r| r.oid == it.oid).map_or((-1, -1), |r| (r.x, r.y));
        }
        assert!(!overlapping(&pack));
        asked
    }

    #[test]
    fn a_page_is_packed_tall_first_and_a_sorted_one_is_left_alone() {
        // A ring, a sword and a shield scattered over a page.
        let mut items = [item(1, 9, 5, 1, 1), item(2, 5, 1, 1, 4), item(3, 0, 3, 2, 2)];
        let mut run = page(0);
        let asked = play(&mut run, &mut items, &mut [], 1, 0);
        assert_eq!(at(&items), [(3, 0), (0, 0), (1, 0)]);
        assert_eq!((run.sends, run.left, run.end, asked), (3, 0, SORT_END_DONE, 0));
        assert_eq!(page(0).plan(&mut items, &mut []), 0, "sorting twice moves nothing");
    }

    #[test]
    fn any_backpack_with_some_room_ends_sorted() {
        let mut rng = Rng(0x2545_f491_4f6c_dd1d);
        let (mut moves, mut parked) = (0, 0);
        for round in 0..300 {
            let percent = 20 + rng.below(50);
            let mut items = backpack(&mut rng, 1 + round % 6, percent);
            let mut wanted = items.clone();
            let far = all(ANYTHING).plan(&mut wanted, &mut []);
            assert!(wanted.iter().all(|i| i.state == SORT_MOVES), "round {round}: all of them fit");
            let mut run = all(ANYTHING);
            play(&mut run, &mut items, &mut [], EVERY, 0);
            assert_eq!((run.left, run.stuck, run.end, run.replans), (0, 0, SORT_END_DONE, 0), "round {round}");
            let planned: Vec<(i32, i32)> = wanted.iter().map(|i| (i.to_x, i.to_y)).collect();
            assert_eq!(at(&items), planned, "round {round}: each is where it was planned");
            assert!(run.sends <= 2 * far + 4, "round {round}: {} sends for {far} items", run.sends);
            assert_eq!(all(ANYTHING).plan(&mut items, &mut []), 0, "round {round}: sorted stays sorted");
            moves += far;
            parked += run.sends - far;
        }
        assert!(moves > 3_000 && parked > 20, "both were exercised: {moves} moves, {parked} put aside");
    }

    #[test]
    fn a_full_page_is_sorted_through_another_and_says_so_when_it_cannot() {
        // Two halves of a full page in each other's place: neither can move first.
        let halves = [SortItem { name: [2, 0, 0, 0], ..item(1, 0, 0, 5, 6) }, SortItem { name: [1, 0, 0, 0], base: 1, ..item(2, 5, 0, 5, 6) }];
        let alone = [0, ROLE_LEAVE, ROLE_LEAVE, ROLE_LEAVE, ROLE_LEAVE, ROLE_LEAVE];
        let (mut items, mut run) = (halves, sorting(0, alone, false));
        play(&mut run, &mut items, &mut [], EVERY, 0);
        assert_eq!((run.sends, run.left, run.end), (0, 2, SORT_END_ROOM), "no room on the page itself, nor leave to use another");
        assert_eq!(at(&items), at(&halves));
        // Page II was never looked at: it is asked for, and turns out to be empty.
        let mut run = page(0);
        let asked = play(&mut run, &mut items, &mut [], 1, 0);
        assert_eq!((run.sends, run.end, asked), (3, SORT_END_DONE, 2), "one aside, the other home, the first home");
        assert_eq!(at(&items), [(5, 0), (0, 0)]);
    }

    #[test]
    fn a_locked_place_waits_for_its_item_and_lets_no_other_in() {
        let mut sword = [home(0, 0, 1, 4, 7, 70)];
        // The sword is worn: a potion has landed in its place.
        let mut items = [item(1, 0, 0, 1, 2), item(2, 4, 4, 1, 1)];
        play(&mut page(0), &mut items, &mut sword, 1, 0);
        assert!(items.iter().all(|r| r.x != 0), "its cells are kept free: {items:?}");
        // Taken off again, it sits on another page: it comes home, though a sort alone would put the shield there.
        let worn = SortItem { base: 7, name_hash: 70, ..item(3, 6, 13, 1, 4) };
        let mut items = [items[0], items[1], worn, item(4, 0, 6, 3, 5)];
        let mut run = all(ANYTHING);
        play(&mut run, &mut items, &mut sword, EVERY, 0);
        assert_eq!((at(&items)[2], run.left), ((0, 0), 0));
        // Two of the same: the one in the place is the one that stays there.
        let twin = SortItem { oid: 9, ..worn };
        let mut items = [twin, SortItem { x: 0, y: 0, ..worn }];
        play(&mut all(ANYTHING), &mut items, &mut [home(0, 0, 1, 4, 7, 70)], EVERY, 0);
        assert_eq!(at(&items), [(1, 0), (0, 0)]);
    }

    #[test]
    fn a_place_knows_its_item_by_name_and_after_it_is_renamed() {
        // Another potion took the place of the one it is kept for: it makes way for that one.
        let potion = |oid, name_hash, x, y| SortItem { base: 49, name_hash, ..item(oid, x, y, 1, 2) };
        let mut items = [potion(1, 2, 0, 0), potion(2, 1, 6, 3)];
        let mut run = back(ANYTHING);
        play(&mut run, &mut items, &mut [home(0, 0, 1, 2, 49, 1)], EVERY, 0);
        assert_eq!((at(&items)[1], run.sends), ((0, 0), 2));
        // With its own gone it may stay, but the place goes on waiting for its own.
        let mut place = [home(0, 0, 1, 2, 49, 1)];
        assert_eq!(page(0).plan(&mut [potion(1, 2, 0, 0)], &mut place), 0);
        assert_eq!(place, [home(0, 0, 1, 2, 49, 1)]);

        // An unidentified ring is locked, then identified in its place, then put on and taken off: it is still the one.
        let ring = |name_hash, x, y| SortItem { base: 52, name_hash, ..item(8, x, y, 1, 1) };
        let mut homes = Vec::new();
        lock(&mut homes, &[ring(1, 5, 2)]);
        let mut items = [ring(2, 9, 5)];
        play(&mut back(ANYTHING), &mut items, &mut homes, EVERY, 0);
        assert_eq!((at(&items)[0], homes[0].name_hash), ((5, 2), 2));
        // Read back in another session its number is another, but the name is the new one.
        let mut homes = decode_homes(&encode_homes(&homes));
        let mut items = [SortItem { oid: 77, ..ring(2, 0, 0) }];
        play(&mut back(ANYTHING), &mut items, &mut homes, EVERY, 0);
        assert_eq!(at(&items), [(5, 2)]);
        // Seen in its place in that session, then renamed and moved: still the one.
        let mut homes = decode_homes(&encode_homes(&homes));
        meet(&mut homes, &[SortItem { oid: 5, ..ring(9, 5, 2) }]);
        assert_eq!(homes[0].oid, 0, "another ring in the place is not met as its own");
        meet(&mut homes, &items);
        let mut items = [SortItem { oid: 77, ..ring(3, 0, 0) }];
        play(&mut back(ANYTHING), &mut items, &mut homes, EVERY, 0);
        assert_eq!((at(&items)[0], homes[0].name_hash), ((5, 2), 3));
    }

    #[test]
    fn putting_locked_items_back_moves_nothing_else() {
        let sword = home(3, 1, 1, 4, 7, 70);
        // The sword is on page III, a potion sits in its place, and two more items lie about.
        let owner = SortItem { base: 7, name_hash: 70, ..item(3, 6, 13, 1, 4) };
        let mess = [item(1, 3, 2, 1, 2), item(2, 8, 4, 1, 1), owner, item(4, 5, 20, 2, 2)];
        // Page I is left alone when all are sorted, but a locked item still comes back to it.
        for roles in [ANYTHING, [ROLE_LEAVE, 0, 0, 0, 0, 0]] {
            let (mut items, mut run) = (mess, back(roles));
            play(&mut run, &mut items, &mut [sword], EVERY, 0);
            assert_eq!((run.sends, run.left, run.stuck), (2, 0, 0));
            assert_eq!(items[0].y / BAG_ROWS, 0, "the potion stays on its page: {:?}", items[0]);
            assert_eq!(at(&items)[1..], [(8, 4), (3, 1), (5, 20)]);
        }
        // Worn or sold, the sword is not there to come back, so what is in its place stays.
        assert_eq!(back(ANYTHING).plan(&mut [mess[0], mess[1]], &mut [sword]), 0);
    }

    #[test]
    fn locked_items_change_places_on_a_page_left_alone() {
        let mut items = [item(1, 0, 0, 1, 1), item(2, 1, 0, 1, 1)];
        let mut run = back([ROLE_LEAVE; PAGES]);
        play(&mut run, &mut items, &mut [home(1, 0, 1, 1, 1, 1), home(0, 0, 1, 1, 2, 2)], EVERY, 0);
        assert_eq!((at(&items), run.sends, run.end), (vec![(1, 0), (0, 0)], 3, SORT_END_DONE));
    }

    #[test]
    fn a_place_that_cannot_be_cleared_leaves_its_item_where_it_is() {
        // Every page is full but for the cells of the ring, so what stands in the ring's place fits nowhere.
        let mut items: Vec<SortItem> = (0..6).map(|p| item(1 + p as u32, 0, p * BAG_ROWS, 10, if p == 5 { 5 } else { 6 })).collect();
        items.push(SortItem { base: 52, name_hash: 9, ..item(9, 4, 35, 1, 1) });
        let before = at(&items);
        let mut run = back(ANYTHING);
        play(&mut run, &mut items, &mut [home(0, 0, 1, 1, 52, 9)], EVERY, 0);
        assert_eq!((at(&items), run.sends, run.stuck), (before, 0, 1));
    }

    #[test]
    fn the_sort_rests_twice_as_long_as_the_server_took() {
        // (the answer comes after, the pace) and when the next move goes out
        for (took, pace, next) in [(100, 500, 500), (400, 500, 1_200), (1_000, 500, 3_000), (9_000, 500, 14_000), (1_000, 2_500, 3_000), (100, 0, 100)] {
            let mut items = [item(1, 5, 5, 1, 1), item(2, 7, 5, 1, 1)];
            let mut pack = rects(&items);
            let mut r = page(0);
            r.plan(&mut items, &mut []);
            assert_eq!(r.step(&mut items, &pack, 0, 1, ANSWER_NONE, 0, 0, pace).0, STEP_SEND);
            let mut sent = 0;
            for t in 1..=20_000 {
                let answer = if t >= took { ANSWER_MOVED } else { ANSWER_NONE };
                if t == took {
                    (pack[0].x, pack[0].y) = (0, 0);
                }
                if r.step(&mut items, &pack, 0, 1, answer, 0, t, pace).0 == STEP_SEND {
                    sent = t;
                    break;
                }
            }
            assert_eq!(sent, next, "answered after {took} ms at a pace of {pace}");
        }
    }

    #[test]
    fn pressing_sort_over_and_over_asks_no_faster() {
        // A backpack in order: each sort reads its six pages and ends. A second starts the moment the first is over.
        let mut items = [item(1, 0, 0, 1, 1)];
        let (pack, mut run) = (rects(&items), all(ANYTHING));
        let (mut streamed, mut asked) = (0, 0);
        for t in 0..60_000 {
            match run.step(&mut items, &pack, streamed, EVERY, ANSWER_NONE, 0, t, 500) {
                (STEP_PAGE, _, _, p) => (streamed, asked) = (p, asked + 1),
                (STEP_PLAN, ..) => {
                    assert_eq!(run.plan(&mut items, &mut []), 0);
                    run.start(-1, BAG_PAGES, ANYTHING, false, SortHow::default());
                }
                _ => {}
            }
        }
        assert!((100..=120).contains(&asked), "two a second at most: {asked} in a minute");
    }

    #[test]
    fn one_item_is_locked_and_unlocked_by_itself() {
        let mut homes = Vec::new();
        let ring = item(1, 3, 2, 1, 1);
        let sword = item(2, 0, 0, 1, 3);
        toggle(&mut homes, &ring);
        toggle(&mut homes, &sword);
        assert_eq!(homes.len(), 2);
        toggle(&mut homes, &ring);
        assert_eq!(homes.iter().map(|h| h.oid).collect::<Vec<_>>(), [2], "a second time gives the place up");
        // Moved by hand and locked where it is now: the place it had is given up.
        toggle(&mut homes, &SortItem { x: 5, ..sword });
        assert_eq!(homes.iter().map(|h| (h.x, h.oid)).collect::<Vec<_>>(), [(5, 2)]);
        // A helmet put over it takes the place.
        toggle(&mut homes, &item(3, 4, 1, 2, 2));
        assert_eq!(homes.iter().map(|h| h.oid).collect::<Vec<_>>(), [3]);
        // The empty place is given up by any of its cells, and only by those.
        unlock_at(&mut homes, 6, 2);
        assert_eq!(homes.len(), 1);
        unlock_at(&mut homes, 5, 2);
        assert!(homes.is_empty());
    }

    #[test]
    fn places_are_locked_over_each_other_and_given_up_by_page() {
        let mut homes = vec![home(0, 0, 2, 2, 1, 1), home(5, 0, 1, 1, 2, 2)];
        lock(&mut homes, &[item(9, 1, 1, 1, 3), item(8, -1, -1, 1, 1)]);
        assert_eq!(homes, [home(5, 0, 1, 1, 2, 2), Home { oid: 9, ..home(1, 1, 1, 3, 9, 9) }]);
        lock(&mut homes, &[item(9, 1, 1, 1, 3), item(7, 0, 6, 1, 1)]);
        assert_eq!(homes.len(), 3, "locking twice locks once");
        unlock(&mut homes, 0);
        assert_eq!(homes.iter().map(|h| h.base).collect::<Vec<_>>(), [7]);
        unlock(&mut homes, -1);
        assert_eq!(homes, []);
    }

    #[test]
    fn ticking_kinds_makes_a_page_for_them_and_all_of_them_is_anything() {
        assert_eq!(toggle_role(0, 0b10), 0b10);
        assert_eq!(toggle_role(0b10, 0b100), 0b110);
        assert_eq!(toggle_role(0b10, 0b10), 0);
        assert_eq!(toggle_role(0b1_1101, 0b10), 0);
        assert_eq!(toggle_role(ROLE_LEAVE, 0b1_0000), 0b1_0000);
        assert_eq!(toggle_role(0b10, group(2)), 0b10 | group(2));
        assert_eq!(toggle_role(0b1_1101 | group(2), 0b10), 0b1_1111 | group(2), "every kind, but the group first");
        assert_eq!(toggle_role(0b1_1111 | group(2), group(2)), 0);
        assert_eq!(toggle_role(ROLE_LEAVE, group(0)), group(0));
        assert_eq!(toggle_role(0b10, 1 << 5 | ROLE_LEAVE | 1 << 24), 0b10, "no such kind or group");
    }

    #[test]
    fn a_move_onto_a_page_no_longer_streamed_has_it_asked_for() {
        // Seen from page III, and from the page it left, which no longer shows it.
        for (view, from) in [(2, 0), (1, 1)] {
            let mut items = [item(1, 5, 5 + from * BAG_ROWS, 1, 1)];
            let (pack, mut r) = (rects(&items), all(ANYTHING));
            r.plan(&mut items, &mut []);
            assert_eq!(r.step(&mut items, &pack, 0, EVERY, ANSWER_NONE, 0, 0, 0).0, STEP_SEND);
            let shown = if from == view { Vec::new() } else { pack.clone() };
            assert_eq!(r.step(&mut items, &shown, view, EVERY, ANSWER_NONE, 0, 10, 0).0, STEP_WAIT);
            assert_eq!(r.step(&mut items, &shown, view, EVERY, ANSWER_MOVED, 0, 20, 0), (STEP_PAGE, -1, 0, 0));
            assert_eq!(r.step(&mut items, &shown, -1, EVERY, ANSWER_MOVED, 0, 30, 0).0, STEP_WAIT);
            let home = [InvRect { oid: 1, x: 0, y: 0, w: 1, h: 1 }];
            assert_eq!(r.step(&mut items, &home, 0, EVERY, ANSWER_MOVED, 0, 40, 0).0, STEP_DONE);
            assert_eq!((r.end, r.left, r.replans), (SORT_END_DONE, 0, 0));
        }
    }

    #[test]
    fn an_item_lost_from_view_is_looked_for_and_brought_back() {
        // The ring waits on page II for its place on page I when the client loses sight of it.
        let ring = item(1, 4, 9, 1, 1);
        let mut items = [SortItem { flags: SORT_FLAG_OURS, ..ring }, item(2, 0, 0, 1, 2)];
        let mut r = page(0);
        assert_eq!(r.plan(&mut items, &mut []), 1);
        let (whole, blind) = (rects(&items), rects(&items[1..]));
        assert_eq!(r.step(&mut items, &blind, 0, EVERY, ANSWER_NONE, 0, 0, 0).0, STEP_WAIT);
        assert_eq!((r.phase, r.unread, r.left), (SORT_READS, 1, 1), "the page is read again");
        assert_eq!(r.step(&mut items, &whole, 0, EVERY, ANSWER_NONE, 0, 10, 0).0, STEP_PLAN);
        (items[0].x, items[0].y) = (ring.x, ring.y);
        assert_eq!(r.plan(&mut items, &mut []), 1);
        assert_eq!(r.step(&mut items, &whole, 0, EVERY, ANSWER_NONE, 0, 20, 0), (STEP_SEND, 0, 1, 0));
    }

    #[test]
    fn an_item_used_up_midway_holds_nothing_up() {
        // Two items to move; the first is drunk just after the server moved it, before it showed.
        let mut items = [item(1, 5, 5, 1, 1), item(2, 7, 5, 2, 1)];
        let (pack, mut r) = (rects(&items), page(0));
        r.plan(&mut items, &mut []);
        assert_eq!(r.step(&mut items, &pack, 0, 1, ANSWER_NONE, 0, 0, 0), (STEP_SEND, 0, 2, 0));
        let mut left = [pack[1]];
        let (mut sent, mut plans) = (0, 0);
        for t in 1..200 {
            match r.step(&mut items, &left, 0, 1, ANSWER_MOVED, 0, t * 50, 0) {
                (STEP_SEND, 1, x, y) => (left[0].x, left[0].y, sent) = (x, y, t * 50),
                (STEP_PLAN, ..) => {
                    plans += 1;
                    if r.plan(&mut items, &mut []) == 0 {
                        break;
                    }
                }
                (STEP_DONE, ..) => break,
                (act, ..) => assert_eq!(act, STEP_WAIT),
            }
        }
        assert!((2_000..2_200).contains(&sent), "the other follows after two seconds, not twenty: {sent}");
        // Looked for twice, then it is gone for good, and nothing is wrong.
        assert_eq!((plans, r.phase, r.end, r.left), (2, SORT_OFF, SORT_END_DONE, 0));
    }

    #[test]
    fn a_move_refused_because_of_a_newcomer_is_planned_anew() {
        let mut items = [item(1, 5, 5, 1, 1)];
        let (mut pack, mut r) = (rects(&items), page(0));
        r.plan(&mut items, &mut []);
        assert_eq!(r.step(&mut items, &pack, 0, 1, ANSWER_NONE, 0, 0, 0), (STEP_SEND, 0, 0, 0));
        // Something was picked up into that cell before the server came to the move.
        pack.push(InvRect { oid: 50, x: 0, y: 0, w: 1, h: 1 });
        assert_eq!(r.step(&mut items, &pack, 0, 1, ANSWER_REFUSED, 0, 10, 0).0, STEP_WAIT);
        assert_eq!(r.step(&mut items, &pack, 0, 1, ANSWER_REFUSED, 0, 20, 0).0, STEP_PLAN);
        let mut items = [items[0], item(50, 0, 0, 1, 1)];
        // By name the newcomer comes second, so it is the one to step aside.
        assert_eq!(r.plan(&mut items, &mut []), 2);
        assert_eq!([(items[0].to_x, items[0].to_y), (items[1].to_x, items[1].to_y)], [(0, 0), (1, 0)]);
    }

    #[test]
    fn a_backpack_that_keeps_changing_is_given_up() {
        let mut items = [item(1, 5, 5, 1, 1)];
        let mut r = page(0);
        r.plan(&mut items, &mut []);
        // Whatever is planned, a new item stands there by the time it is moved.
        let pack = [rects(&items)[0], InvRect { oid: 50, x: 0, y: 0, w: 1, h: 1 }];
        let mut plans = 0;
        loop {
            match r.step(&mut items, &pack, 0, EVERY, ANSWER_NONE, 0, 0, 0).0 {
                STEP_PLAN => {
                    plans += 1;
                    r.plan(&mut items, &mut []);
                }
                STEP_WAIT => {}
                act => break assert_eq!(act, STEP_DONE),
            }
        }
        assert_eq!((plans, r.end, r.left, r.sends), (2, SORT_END_CHANGED, 1, 0));
    }

    #[test]
    fn pages_take_what_they_are_for_and_a_page_left_alone_is() {
        // Page I left alone, page II for weapons, page III for potions and jewelry.
        let roles = [ROLE_LEAVE, 1 << 1, 1 << 2 | 1 << 3, 0, 0, 0];
        let of = |oid, kind, x, y| SortItem { kind, ..item(oid, x, y, 1, 2) };
        let mut items = [of(1, 1, 5, 0), of(2, 1, 5, 24), of(3, 2, 0, 6), of(4, 3, 3, 7), of(5, 0, 0, 12), of(6, 4, 9, 34)];
        let mut run = all(roles);
        play(&mut run, &mut items, &mut [], EVERY, 0);
        assert_eq!(items.map(|i| i.y / BAG_ROWS), [0, 1, 2, 2, 3, 3]);
        assert_eq!((items[0].x, run.left), (5, 0));
        // Asked for by itself, the page left alone is sorted too.
        let mut items = [of(1, 1, 5, 0)];
        play(&mut sorting(0, roles, false), &mut items, &mut [], EVERY, 0);
        assert_eq!(at(&items), [(0, 0)]);
    }

    #[test]
    fn an_item_goes_to_a_page_for_its_group_before_one_for_its_kind() {
        // Page I for anything, page II for the first group, page III for potions, page IV for the first two groups.
        let roles = [0, group(0), 1 << 2, group(0) | group(1), ROLE_LEAVE, ROLE_LEAVE];
        let of = |oid, kind, groups, x| SortItem { kind, groups, ..item(oid, x, 0, 1, 1) };
        let mut items = [
            of(1, 2, group(0), 1),            // a potion in the first group
            of(2, 2, 0, 2),                   // one in no group
            of(3, 1, group(1), 3),            // a weapon in the second group
            of(4, 1, group(0) | group(1), 4), // in both: the first page that takes one of them
            of(5, 2, group(7), 5),            // a potion in a group that has no page
            of(6, 1, group(7), 6),            // a weapon in it: no page is for weapons either
        ];
        play(&mut all(roles), &mut items, &mut [], EVERY, 0);
        assert_eq!(items.map(|i| i.y / BAG_ROWS), [1, 2, 3, 1, 2, 0]);

        // With its pages full it goes to the page for its kind, then to one for anything.
        let full = |oid, page| SortItem { kind: 0, groups: group(0), ..item(oid, 0, page * BAG_ROWS, 10, 6) };
        let mut items = [full(1, 1), full(2, 3), of(3, 2, group(0), 5), of(4, 1, group(0), 7)];
        play(&mut all(roles), &mut items, &mut [], EVERY, 0);
        assert_eq!(items.map(|i| i.y / BAG_ROWS), [1, 3, 2, 0]);

        // A page sorted by itself keeps what is on it, whatever that is.
        let mut items = [of(1, 2, group(0), 5)];
        play(&mut sorting(0, roles, false), &mut items, &mut [], EVERY, 0);
        assert_eq!(at(&items), [(0, 0)]);
    }

    #[test]
    fn what_fits_nowhere_stays_and_the_rest_is_packed_round_it() {
        // Page I is for weapons only and page II full: the armor on page I has nowhere to go.
        let roles = [1 << 1, 0, ROLE_LEAVE, ROLE_LEAVE, ROLE_LEAVE, ROLE_LEAVE];
        let mut items = [item(1, 4, 2, 2, 3), SortItem { kind: 1, ..item(2, 9, 0, 1, 4) }, SortItem { kind: 4, ..item(3, 0, 6, 10, 6) }];
        let mut run = all(roles);
        play(&mut run, &mut items, &mut [], EVERY, 0);
        assert_eq!((at(&items), run.stuck), (vec![(4, 2), (0, 0), (0, 6)], 1));
    }

    #[test]
    fn a_sort_stopped_anywhere_loses_nothing_and_goes_on_from_there() {
        let mut rng = Rng(77);
        for stop in 1..25 {
            let mut items = backpack(&mut rng, 2, 80);
            let held = items.len();
            play(&mut all(ANYTHING), &mut items, &mut [], EVERY, stop);
            assert_eq!(rects(&items).len(), held);
            let mut run = all(ANYTHING);
            play(&mut run, &mut items, &mut [], EVERY, 0);
            assert_eq!((run.left, run.end), (0, SORT_END_DONE));
        }
    }

    #[test]
    fn a_halted_sort_sends_no_more_and_ends_with_the_answer() {
        let mut items = [item(1, 5, 5, 1, 1), item(2, 7, 5, 2, 1)];
        let (pack, mut r) = (rects(&items), page(0));
        r.plan(&mut items, &mut []);
        assert_eq!(r.step(&mut items, &pack, 0, 1, ANSWER_NONE, 0, 0, 500).0, STEP_SEND);
        r.halt();
        assert_eq!(r.step(&mut items, &pack, 0, 1, ANSWER_NONE, 0, 9_000, 500).0, STEP_WAIT, "the move in flight is seen through");
        assert_eq!(r.step(&mut items, &pack, 2, 1, ANSWER_MOVED, 0, 9_100, 500).0, STEP_DONE, "on whatever page it shows");
        assert_eq!((r.end, r.sends, r.phase), (SORT_END_HALTED, 1, SORT_OFF));
        let mut early = page(0);
        early.halt();
        assert_eq!((early.step(&mut items, &pack, 2, 1, ANSWER_NONE, 0, 0, 500).0, early.end), (STEP_DONE, SORT_END_HALTED));
        // The next sort keeps to the pace of this one: the rest after an answer that took nine seconds.
        r.start(0, BAG_PAGES, ANYTHING, false, SortHow::default());
        assert_eq!(r.next_at_ms, 9_100 + 5_000);
    }

    #[test]
    fn a_refused_item_is_left_and_so_is_one_with_a_nonsense_place() {
        let mut items = [item(1, 5, 5, 1, 1), item(2, 7, 5, 2, 1)];
        let (mut pack, mut r) = (rects(&items), page(0));
        r.plan(&mut items, &mut []);
        assert_eq!(r.step(&mut items, &pack, 0, 1, ANSWER_NONE, 0, 0, 0), (STEP_SEND, 0, 2, 0));
        assert_eq!(r.step(&mut items, &pack, 0, 1, ANSWER_REFUSED, 0, 20, 0), (STEP_SEND, 1, 0, 0));
        (pack[1].x, pack[1].y) = (0, 0);
        pack[0].x = 99_999;
        assert_eq!(r.step(&mut items, &pack, 0, 1, ANSWER_MOVED, 0, 40, 0).0, STEP_DONE);
        assert_eq!((items[0].state, r.refused, r.left, r.end), (SORT_REFUSED, 1, 0, SORT_END_DONE));
    }

    #[test]
    fn a_silent_server_ends_the_sort() {
        // It never answers a move: one is sent. It never sends a page: none is.
        for (streamed, sends, end) in [(0, 1, SORT_END_SILENT), (-1, 0, SORT_END_PAGE)] {
            let mut items = [item(1, 5, 5, 1, 1)];
            let (pack, mut r) = (rects(&items), page(0));
            r.plan(&mut items, &mut []);
            let acts: Vec<u8> = (0..1_000).map(|t| r.step(&mut items, &pack, streamed, 1, ANSWER_NONE, 0, t * 100, 0).0).collect();
            assert_eq!(acts.iter().filter(|&&a| a == STEP_SEND).count(), sends);
            assert_eq!((acts.iter().filter(|&&a| a == STEP_DONE).count(), r.end), (1, end));
        }
        let mut r = page(3);
        assert_eq!(r.step(&mut [], &[], 0, 1, ANSWER_NONE, 0, 0, 0), (STEP_PAGE, -1, 0, 3));
        assert_eq!((r.step(&mut [], &[], 0, 1, ANSWER_NONE, 0, PAGE_WAIT_MS, 0).0, r.end), (STEP_DONE, SORT_END_PAGE));
    }

    #[test]
    fn names_order_and_hash_without_case() {
        let key = |name: &str| name_key(name.as_bytes());
        assert_eq!(key("Long Sword +1"), key("LONG SWORD +1"));
        assert_ne!(key("Long Sword +1").1, key("long sword +2").1);
        let sorted = ["", "axe", "Axes", "bow", "Healer's Kit +3", "healer's kit +10", "Potion of Bless", "Potion of Cure Light Wounds"];
        for pair in sorted.windows(2) {
            assert!(key(pair[0]).0 < key(pair[1]).0, "{pair:?}");
        }
        assert_eq!(key(""), ([0; NAME_WORDS], 0x811c_9dc5));
        assert_eq!(key("a").1, 0xe40c_292c, "FNV-1a's published value");
        let long = "x".repeat(8 * NAME_WORDS);
        assert_eq!(key(&long).0, key(&(long.clone() + "y")).0, "further letters are left to the hash");
    }

    /// A tall cheap weapon, a small dear one, a heavy suit of armor, a potion, and bracers of no value.
    fn shop() -> [SortItem; 5] {
        let of = |oid, name: &str, kind, value, weight, x, w, h| {
            let (name, name_hash) = name_key(name.as_bytes());
            SortItem { name, name_hash, kind, value, weight, ..item(oid, x, 0, w, h) }
        };
        [
            of(1, "Spear", 1, 2, 30, 9, 1, 4),
            of(2, "Dagger", 1, 900, 10, 0, 1, 2),
            of(3, "Chainmail", 0, 150, 400, 1, 2, 3),
            of(4, "Potion of Aid", 2, 40, 5, 3, 1, 1),
            of(5, "Bracers", 0, 0, 10, 4, 2, 1),
        ]
    }

    fn arranged(items: &[SortItem], how: SortHow, homes: &mut [Home]) -> (Vec<(i32, i32)>, SortRun) {
        let mut items = items.to_vec();
        let mut run = SortRun::default();
        run.start(-1, BAG_PAGES, ANYTHING, false, how);
        run.plan(&mut items, homes);
        (items.iter().map(|i| (i.to_x, i.to_y)).collect(), run)
    }

    #[test]
    fn each_order_puts_its_own_first() {
        let by = |order| arranged(&shop(), SortHow { order, ..SortHow::default() }, &mut []).0;
        // Spear, dagger, chainmail, potion, bracers, worked out by hand.
        assert_eq!(by(ORDER_FIT), [(0, 0), (3, 0), (1, 0), (6, 0), (4, 0)], "tall, then wide");
        assert_eq!(by(ORDER_KIND), [(4, 0), (5, 0), (0, 0), (6, 0), (2, 0)], "armor, weapons, potions");
        assert_eq!(by(ORDER_VALUE), [(4, 0), (0, 0), (1, 0), (3, 0), (5, 0)], "a plot item, worth nothing to the game, comes last");
        assert_eq!(by(ORDER_WEIGHT), [(2, 0), (3, 0), (0, 0), (6, 0), (4, 0)]);
        assert_eq!(by(ORDER_NAME), [(6, 0), (4, 0), (2, 0), (5, 0), (0, 0)]);
    }

    #[test]
    fn what_cannot_be_used_or_is_not_identified_comes_last() {
        let mut items = shop();
        items[0].flags = SORT_FLAG_UNUSABLE;
        items[2].flags = SORT_FLAG_UNKNOWN | SORT_FLAG_UNUSABLE;
        let by = |order, opts| arranged(&items, SortHow { order, opts, ..SortHow::default() }, &mut []).0;
        assert_eq!(by(ORDER_FIT, 0), [(0, 0), (3, 0), (1, 0), (6, 0), (4, 0)], "neither asked for");
        assert_eq!(by(ORDER_FIT, OPT_UNUSABLE_LAST), [(6, 0), (2, 0), (0, 0), (5, 0), (3, 0)]);
        assert_eq!(by(ORDER_FIT, OPT_UNUSABLE_LAST | OPT_UNKNOWN_TOGETHER), [(6, 0), (0, 0), (4, 0), (3, 0), (1, 0)]);
        // By value the unidentified one is kept apart unasked: its price would say what it is not worth.
        assert_eq!(by(ORDER_VALUE, 0), [(2, 0), (0, 0), (5, 0), (1, 0), (3, 0)]);
    }

    #[test]
    fn a_page_fills_from_any_corner_along_or_down() {
        // A tall one, a wide one and a small one.
        let items = [item(1, 4, 0, 1, 3), item(2, 6, 0, 2, 1), item(3, 2, 4, 1, 1)];
        for (pack, cells) in [
            (0, [(0, 0), (1, 0), (3, 0)]),
            (PACK_RIGHT, [(9, 0), (7, 0), (6, 0)]),
            (PACK_BOTTOM, [(0, 3), (1, 5), (3, 5)]),
            (PACK_RIGHT | PACK_BOTTOM, [(9, 3), (7, 5), (6, 5)]),
            (PACK_DOWN, [(0, 0), (0, 3), (0, 4)]),
            (PACK_DOWN | PACK_RIGHT | PACK_BOTTOM, [(9, 3), (8, 2), (9, 1)]),
        ] {
            assert_eq!(arranged(&items, SortHow { pack, ..SortHow::default() }, &mut []).0, cells, "{pack}");
        }
    }

    #[test]
    fn any_order_from_any_corner_ends_sorted_and_stays_so() {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let mut tiers = [0; 3];
        for round in 0..500 {
            let how = SortHow { order: rng.below(5) as u8, pack: rng.below(8) as u8, opts: rng.below(4) as u8 };
            let (pages, percent) = (1 + round % 6, 20 + rng.below(75));
            // Half of them have no page beside those with items in them.
            let room = if round % 2 == 0 { BAG_PAGES } else { pages };
            let mut items = backpack(&mut rng, pages, percent);
            for it in &mut items {
                (it.value, it.weight, it.flags) = (rng.below(4) as u32 * 50, rng.below(5) * 10, rng.below(8) as u8 & !SORT_FLAG_OURS);
            }
            let mut roles = ANYTHING;
            if round % 3 == 0 {
                roles[rng.below(6) as usize] = 1 << rng.below(5);
            }
            if round % 5 == 0 {
                roles[rng.below(6) as usize] |= group(0);
                roles[rng.below(6) as usize] |= group(1);
                // The name decides, so what is called the same is in the same groups.
                for it in &mut items {
                    it.groups = [0, group(0), group(0) | group(1)][it.name_hash as usize];
                }
            }
            let mut plain = SortRun::default();
            plain.start(-1, room, roles, false, SortHow::default());
            plain.plan(&mut items.clone(), &mut []);
            let mut run = SortRun::default();
            run.start(-1, room, roles, false, how);
            let mut first = run;
            first.plan(&mut items.clone(), &mut []);
            assert!(first.stuck <= plain.stuck, "round {round}: {how:?} leaves out more than sizes would");
            play(&mut run, &mut items, &mut [], EVERY, 0);
            if run.left == 0 && run.stuck == 0 {
                let mut again = SortRun::default();
                again.start(-1, room, roles, false, how);
                assert_eq!(again.plan(&mut items, &mut []), 0, "round {round}: {how:?} sorted stays sorted");
            }
            tiers[run.tier as usize] += 1;
            if run.tier != TIER_KEPT || run.left + run.stuck > 0 {
                continue;
            }
            // Read the way it was filled, no item comes before one it may not precede.
            let place = |it: &SortItem| {
                let (x, y) = (it.x, it.y % BAG_ROWS);
                let i = if how.pack & PACK_RIGHT != 0 { BAG_COLS - it.w - x } else { x };
                let j = if how.pack & PACK_BOTTOM != 0 { BAG_ROWS - it.h - y } else { y };
                (it.y / BAG_ROWS, if how.pack & PACK_DOWN != 0 { (i, j) } else { (j, i) })
            };
            let mut order: Vec<usize> = (0..items.len()).collect();
            how.put_in_order(&mut order, &items);
            for (n, &a) in order.iter().enumerate() {
                for &b in &order[n + 1..] {
                    let (a, b) = (&items[a], &items[b]);
                    if how.twins(a, b) {
                        continue;
                    }
                    let same_role = roles[(a.y / BAG_ROWS) as usize] == roles[(b.y / BAG_ROWS) as usize];
                    let split = how.class(a) != how.class(b) || (how.order == ORDER_KIND && a.kind != b.kind);
                    assert!(!split || !same_role || place(a) < place(b), "round {round}: {how:?}: {a:?} stands behind {b:?}");
                }
            }
        }
        assert!(tiers.iter().all(|&n| n > 0), "every way of keeping the order came up: {tiers:?}");
    }

    #[test]
    fn a_full_backpack_gives_the_order_up_before_an_item() {
        // One page, its last four rows taken by a locked chest: a small one of the first kind, and one of the second as wide as
        // the page, which fits in the next row only.
        let ring = SortItem { kind: 0, ..item(1, 0, 0, 1, 1) };
        let wide = SortItem { kind: 1, ..item(2, 0, 1, 10, 1) };
        let chest = item(3, 0, 2, 10, 4);
        let mut homes = [home(0, 2, 10, 4, 3, 3)];
        let how = SortHow { order: ORDER_KIND, ..SortHow::default() };
        let mut run = SortRun::default();
        run.start(0, BAG_PAGES, ANYTHING, false, how);
        let mut items = [ring, wide, chest];
        run.plan(&mut items, &mut homes);
        assert_eq!((run.tier, run.stuck, at(&items)[0]), (TIER_KEPT, 0, (0, 0)), "it does fit in this order");
        // A small one of a third kind has room only in the gap beside the first.
        let gem = SortItem { kind: 2, ..item(4, 5, 0, 1, 1) };
        let mut items = [ring, wide, chest, gem];
        run.start(0, BAG_PAGES, ANYTHING, false, how);
        run.plan(&mut items, &mut homes);
        assert_eq!((run.tier, run.stuck, (items[3].to_x, items[3].to_y)), (TIER_GAPS, 0, (1, 0)));
        // A dear one in the way of two that only fit side by side: by size.
        let (dear, half) = (SortItem { value: 9, ..item(1, 0, 0, 4, 1) }, SortItem { value: 5, ..item(2, 5, 0, 5, 6) });
        let mut items = [dear, half, SortItem { value: 1, ..item(3, 0, 1, 5, 5) }];
        run.start(0, BAG_PAGES, ANYTHING, false, SortHow { order: ORDER_VALUE, pack: PACK_DOWN, ..how });
        run.plan(&mut items, &mut []);
        assert_eq!((run.tier, run.stuck), (TIER_SIZE, 0));
    }

    /// Stacks of one potion, ten to a stack, on a page each unless `y` says otherwise.
    fn potions(stacks: &[(i32, i32, i32)]) -> Vec<SortItem> {
        let one = |(n, &(stack, x, y)): (usize, &(i32, i32, i32))| SortItem { base: 49, name_hash: 7, stack, max_stack: 10, ..item(n as u32 + 1, x, y, 1, 2) };
        stacks.iter().enumerate().map(one).collect()
    }

    /// Play a sort that puts stacks together against a server that knows which are the same (`kinds`) and says nothing when
    /// two are not. Returns the merges asked for, by index, and the stacks then.
    fn pour(run: &mut SortRun, items: &mut Vec<SortItem>, homes: &mut [Home], kinds: &[u8], pace: i64) -> (Vec<(i32, i32)>, Vec<i32>) {
        let (mut held, mut asked) = (items.clone(), Vec::new());
        let (mut streamed, mut last) = (0, i64::MIN / 2);
        let mut due: Option<(i64, u32, u32)> = None;
        for t in (0..400_000).step_by(20) {
            if let Some((when, from, to)) = due
                && t >= when
            {
                due = None;
                let find = |held: &[SortItem], oid| held.iter().position(|i| i.oid == oid).unwrap();
                let (i, j) = (find(&held, from), find(&held, to));
                if kinds[from as usize - 1] == kinds[to as usize - 1] {
                    let moved = held[i].stack.min(10 - held[j].stack);
                    (held[i].stack, held[j].stack) = (held[i].stack - moved, held[j].stack + moved);
                    held.retain(|h| h.stack > 0);
                }
            }
            let stack = items.get(run.current as usize).and_then(|c| held.iter().find(|h| h.oid == c.oid)).map_or(0, |h| h.stack);
            let pack = rects(&held);
            match run.step(items, &pack, streamed, EVERY, ANSWER_MOVED, stack, t, pace) {
                (STEP_MERGE, i, j, y) => {
                    assert!(t - last >= pace, "no two requests within the pace");
                    assert_eq!(y / BAG_ROWS, streamed, "on the page the server streams");
                    last = t;
                    asked.push((i, j));
                    due = Some((t + 100, items[i as usize].oid, items[j as usize].oid));
                }
                (STEP_SEND, i, x, y) => {
                    last = t;
                    let h = held.iter_mut().find(|h| h.oid == items[i as usize].oid).unwrap();
                    (h.x, h.y) = (x, y);
                }
                (STEP_PAGE, _, _, p) => {
                    assert!(t - last >= pace, "a page counts in the pace");
                    (last, streamed) = (t, p);
                }
                (STEP_PLAN, ..) => {
                    let apart: Vec<(u32, u8)> = items.iter().map(|i| (i.oid, i.apart)).collect();
                    *items = held.clone();
                    for it in items.iter_mut() {
                        it.apart = apart.iter().find(|a| a.0 == it.oid).map_or(0, |a| a.1);
                    }
                    if run.plan(items, homes) == 0 {
                        break;
                    }
                }
                (STEP_DONE, ..) => break,
                _ => {}
            }
        }
        assert_eq!(run.phase, SORT_OFF, "the sort never ended");
        (asked, held.iter().map(|h| h.stack).collect())
    }

    fn merging() -> SortRun {
        let mut run = SortRun::default();
        run.start(-1, BAG_PAGES, ANYTHING, false, SortHow { opts: OPT_MERGE, ..SortHow::default() });
        run
    }

    #[test]
    fn stacks_of_the_same_become_as_few_as_can_be() {
        // Three on page I, one on page II, and a full one.
        let mut items = potions(&[(4, 0, 0), (3, 2, 0), (10, 4, 0), (6, 6, 0), (9, 0, 6)]);
        let mut run = merging();
        let (asked, stacks) = pour(&mut run, &mut items, &mut [], &[0; 5], 500);
        assert_eq!((stacks.iter().sum::<i32>(), stacks.len(), asked.len()), (32, 4, 3), "{asked:?} {stacks:?}");
        assert_eq!(run.end, SORT_END_DONE);
        // Not asked for: they stay as they are.
        let mut items = potions(&[(4, 0, 0), (3, 1, 0)]);
        assert_eq!(pour(&mut all(ANYTHING), &mut items, &mut [], &[0; 2], 0).0, []);
    }

    #[test]
    fn a_locked_stack_only_takes_and_a_page_left_alone_gives_nothing() {
        let mut items = potions(&[(8, 0, 0), (1, 5, 3), (1, 0, 6)]);
        let mut homes = [home(5, 3, 1, 2, 49, 7)];
        let mut run = merging();
        run.roles[1] = ROLE_LEAVE;
        run.unread = run.scope();
        let (asked, stacks) = pour(&mut run, &mut items, &mut homes, &[0; 3], 500);
        assert_eq!((asked, stacks), (vec![(0, 1)], vec![9, 1]), "into the locked one, though it is the smaller");
        // Two that are not identified are not tried: the server never puts those together.
        let mut items = potions(&[(4, 0, 0), (3, 1, 0)]);
        items[1].flags = SORT_FLAG_UNKNOWN;
        assert_eq!(pour(&mut merging(), &mut items, &mut [], &[0; 2], 0).0, []);
    }

    #[test]
    fn stacks_the_server_keeps_apart_are_tried_once_and_then_among_themselves() {
        // The second and third are the same to the server, though they look like the first.
        let mut items = potions(&[(5, 0, 0), (4, 1, 0), (3, 2, 0)]);
        let mut run = merging();
        let (asked, stacks) = pour(&mut run, &mut items, &mut [], &[0, 1, 1], 500);
        assert_eq!((asked, stacks), (vec![(2, 0), (1, 0), (2, 1)], vec![5, 7]));
        assert_eq!((run.end, run.left), (SORT_END_DONE, 0), "the sort goes on after it");
        // Another sort knows: nothing more is asked.
        run.start(-1, BAG_PAGES, ANYTHING, false, SortHow { opts: OPT_MERGE, ..SortHow::default() });
        assert_eq!(pour(&mut run, &mut items, &mut [], &[0, 1, 1], 500).0, []);
        // A server that puts nothing together is asked three times.
        let mut items = potions(&[(1, 0, 0), (2, 1, 0), (3, 2, 0), (4, 3, 0), (5, 4, 0), (6, 5, 0)]);
        assert_eq!(pour(&mut merging(), &mut items, &mut [], &[0, 1, 2, 3, 4, 5], 500).0.len(), 3);
    }

    #[test]
    fn stopping_sees_the_stack_in_flight_through() {
        let mut items = potions(&[(4, 0, 0), (3, 1, 0), (2, 2, 0)]);
        let (mut run, pack) = (merging(), rects(&items));
        run.plan(&mut items, &mut []);
        assert_eq!((run.phase, run.far), (SORT_MERGES, 2));
        assert_eq!(run.step(&mut items, &pack, 0, 1, ANSWER_NONE, 0, 0, 500), (STEP_MERGE, 2, 0, 0));
        run.halt();
        assert_eq!(run.step(&mut items, &pack, 0, 1, ANSWER_NONE, 2, 100, 500).0, STEP_WAIT);
        assert_eq!(run.step(&mut items, &pack[..2], 0, 1, ANSWER_NONE, 0, 200, 500).0, STEP_DONE);
        assert_eq!((run.end, run.sends, items[0].stack), (SORT_END_HALTED, 1, 6));
    }

    #[test]
    fn settings_read_back_and_broken_ones_are_left_out() {
        let homes = [home(0, 6, 2, 3, 16, 0xdead_beef), home(9, 35, 1, 1, 4, 0)];
        assert_eq!(encode_homes(&homes), "0.6.2.3.16.deadbeef;9.35.1.1.4.0");
        assert_eq!(decode_homes(&encode_homes(&homes)), homes);
        for bad in ["", ";;", "1.2.3", "9.0.2.1.1.1", "0.5.1.2.1.1", "0.36.1.1.1.1", "-1.0.1.1.1.1", "a.b.c.d.e.f", "0.0.0.1.1.1", "2147483647.0.1.1.1.1"] {
            assert_eq!(decode_homes(bad), [], "{bad}");
        }
        assert_eq!(decode_homes("0.0.2.2.1.1;1.1.1.1.2.2").len(), 1, "one inside another");
        let many = (0..400).map(|i| format!("{}.{}.1.1.1.1", i % 10, i / 10)).collect::<Vec<_>>().join(";");
        assert_eq!(decode_homes(&many).len(), HOME_MAX);
        let roles = [ROLE_LEAVE, 0, 1 << 1, 31, group(0) | 1, group(15)];
        assert_eq!(encode_roles(&roles), "128.0.2.31.257.8388608");
        assert_eq!(decode_roles("128.0.2.31.257.8388608"), roles);
        assert_eq!(decode_roles("-1.x.64.129.16777216"), [0; PAGES]);
    }
}
