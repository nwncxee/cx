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
    ANSWER_MOVED, ANSWER_NONE, ANSWER_REFUSED, MOVE_WAIT_MS, STEP_DONE, STEP_PAGE, STEP_PLAN, STEP_SEND, STEP_WAIT, rest,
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
/// What a page is for: 0 anything, else the bits `1 << kind` of the kinds it takes, or this: sorting leaves it alone.
pub const ROLE_LEAVE: u8 = 0x80;

/// `SortItem.flags`: it was on a page being sorted, so it belongs there again wherever it waits now. Set by
/// [`SortRun::plan`]; whoever lists the items anew for another plan carries it over.
pub const SORT_FLAG_OURS: u8 = 1;

/// `SortItem.state`: it stays where it is; it belongs at its `to_x` / `to_y`; the server refused to move it.
pub const SORT_STAYS: u8 = 0;
pub const SORT_MOVES: u8 = 1;
pub const SORT_REFUSED: u8 = 2;

/// `SortRun.phase`: over; having its pages sent; moving items.
pub const SORT_OFF: u8 = 0;
pub const SORT_READS: u8 = 1;
pub const SORT_RUNS: u8 = 2;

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

/// One backpack item. Rows are display rows counted through the pages; an item not in view is at -1, -1.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SortItem {
    /// The name as [`name_key`] folds it: its first letters, to order by, and a hash, to know it again.
    pub name: u64,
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
    pub kind: u8,
    pub flags: u8,
    pub state: u8,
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

/// A name's first eight letters as a number that orders like them, and its FNV-1a hash; case does not count.
pub fn name_key(name: &[u8]) -> (u64, u32) {
    let (mut key, mut hash) = (0u64, 0x811c_9dc5u32);
    for (i, b) in name.iter().map(u8::to_ascii_lowercase).enumerate() {
        if i < 8 {
            key |= (b as u64) << (56 - 8 * i);
        }
        hash = (hash ^ b as u32).wrapping_mul(0x0100_0193);
    }
    (key, hash)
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
        let top = page as i32 * BAG_ROWS;
        (top..top + BAG_ROWS)
            .flat_map(|y| (0..BAG_COLS).map(move |x| (x, y)))
            .find(|&(x, y)| cells(x, y, w, h).is_some_and(|(p, m)| self.0[p] & m == 0))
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

    /// Tall before short, wide before narrow, then alike together.
    fn order(&self) -> impl Ord + use<> {
        (-self.h, -self.w, self.kind, self.base, self.name, self.name_hash, -self.stack, self.y, self.x)
    }

    fn twin(&self, o: &SortItem) -> bool {
        (self.w, self.h, self.base, self.name_hash, self.stack) == (o.w, o.h, o.base, o.name_hash, o.stack)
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
    pub roles: [u8; PAGES],
    pub used: u8,
    /// The rest after the server's answer is counted in `next_at_ms`.
    pub rested: u8,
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
    pub _pad2: i32,
    pub sent_at_ms: i64,
    pub next_at_ms: i64,
    /// Since when a page is waited for, -1 for none.
    pub page_at_ms: i64,
}

const WAIT: (u8, i32, i32, i32) = (STEP_WAIT, -1, 0, 0);

impl SortRun {
    /// Sort page `only`, or the first `pages` when it is negative. The pace of a sort before this one still holds.
    pub fn start(&mut self, only: i32, pages: i32, roles: [u8; PAGES], homes_only: bool) {
        *self = SortRun {
            phase: SORT_READS,
            only: only.clamp(-1, BAG_PAGES - 1) as i8,
            pages: pages.clamp(0, BAG_PAGES) as u8,
            homes_only: homes_only as u8,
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

    /// The item may be packed onto page `page`: `own`, because the page is for its kind, else because it is for anything. One
    /// that only makes room for a locked item may stay on its page, whatever that is for.
    fn suits(&self, page: usize, it: &SortItem, own: bool) -> bool {
        if self.homes_only != 0 && it.at().is_some_and(|(p, _)| p == page) {
            return own;
        }
        if self.only >= 0 {
            return own && page == self.only as usize;
        }
        match self.roles[page] {
            _ if page >= self.pages as usize => false,
            0 => !own,
            role => own && role & 1 << it.kind.min(KIND_REST) != 0,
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
    /// onto the pages meant for their kind, then onto those for anything; what fits on none stays where it is and the others
    /// are packed round it.
    pub fn plan(&mut self, items: &mut [SortItem], homes: &mut [Home]) -> i32 {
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
        order.sort_by_key(|&i| items[i].order());
        let owner = owners(items, &order, homes, |h| h.at().is_some_and(|(p, _)| self.takes(p)));
        let mut live: Vec<bool> = homes.iter().map(|h| h.at().is_some_and(|(p, _)| self.takes(p))).collect();

        // Each round packs what is left. What fits nowhere stays, and the next round packs round it.
        self.stuck = 0;
        loop {
            if self.homes_only != 0 {
                keep_to_homes(items, &order, homes, &owner, &live);
            }
            let Some(i) = self.pack(items, &order, homes, &owner, &live) else {
                break;
            };
            self.stuck += 1;
            (items[i].to_x, items[i].to_y, items[i].state) = (items[i].x, items[i].y, SORT_STAYS);
            if self.homes_only != 0 {
                // What stands there has nowhere to go, so the place cannot be cleared and its item is not brought back.
                for k in 0..homes.len() {
                    live[k] &= owner[k] != Some(i) && !overlap(homes[k].at(), items[i].at());
                }
            }
        }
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
                .find(|&b| b != a && items[b].state == SORT_MOVES && (items[b].to_x, items[b].to_y) == here && items[a].twin(&items[b]));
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

    /// One round of packing; returns the first item that fits nowhere.
    fn pack(&self, items: &mut [SortItem], order: &[usize], homes: &[Home], owner: &[Option<usize>], live: &[bool]) -> Option<usize> {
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
        for &i in order {
            let it = items[i];
            if it.state != SORT_MOVES || placed[i] {
                continue;
            }
            let mut pages: [usize; PAGES] = core::array::from_fn(|p| p);
            if self.homes_only != 0 {
                pages.sort_by_key(|&p| Some(p) != it.at().map(|(p, _)| p));
            }
            let spot = [true, false]
                .into_iter()
                .find_map(|own| pages.iter().filter(|&&p| self.suits(p, &it, own)).find_map(|&p| board.first_free(p, it.w, it.h)));
            let Some((x, y)) = spot else {
                return Some(i);
            };
            (items[i].to_x, items[i].to_y) = (x, y);
            board.add(items[i].to());
        }
        None
    }

    /// Advance once a frame. `now` is the backpack as shown; `streamed` the page the server streams, -1 while another is on its
    /// way; `seen` the pages whose contents are known, a bit each. [`STEP_SEND`] asks for `items[index]` to be moved to the
    /// cell returned with it, [`STEP_PAGE`] for the page in that cell's row, [`STEP_PLAN`] for the items as they are now and a
    /// call of [`SortRun::plan`]. After [`STEP_DONE`], `end` tells why.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        items: &mut [SortItem],
        now: &[InvRect],
        streamed: i32,
        seen: u8,
        answer: u8,
        now_ms: i64,
        pace_ms: i64,
    ) -> (u8, i32, i32, i32) {
        if self.phase == SORT_OFF {
            return WAIT;
        }
        if self.phase == SORT_READS {
            return self.read(streamed, now_ms, pace_ms);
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
    let own = |h: &Home| (h.x, h.y) == (item.x, item.y) && item.alike(h) && (h.oid == item.oid || h.name_hash == item.name_hash);
    match homes.iter().position(own) {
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

/// What a page is for once the player ticks or unticks `kind`: with every kind ticked, or none, anything.
pub fn toggle_role(role: u8, kind: u8) -> u8 {
    let ticked = (if role == ROLE_LEAVE { 0 } else { role }) ^ 1 << kind.min(KIND_REST);
    if ticked == (1 << KIND_COUNT) - 1 { 0 } else { ticked }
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
pub fn encode_roles(roles: &[u8; PAGES]) -> String {
    roles.iter().map(u8::to_string).collect::<Vec<_>>().join(".")
}

pub fn decode_roles(text: &str) -> [u8; PAGES] {
    let mut out = [0; PAGES];
    for (slot, part) in out.iter_mut().zip(text.split('.')) {
        *slot = match part.parse() {
            Ok(ROLE_LEAVE) => ROLE_LEAVE,
            Ok(role) if role < 1 << KIND_COUNT => role,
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

    const ANYTHING: [u8; PAGES] = [0; PAGES];
    const EVERY: u8 = 0x3f;

    fn sorting(only: i32, roles: [u8; PAGES], homes_only: bool) -> SortRun {
        let mut run = SortRun::default();
        run.start(only, BAG_PAGES, roles, homes_only);
        run
    }

    fn all(roles: [u8; PAGES]) -> SortRun {
        sorting(-1, roles, false)
    }

    fn page(only: i32) -> SortRun {
        sorting(only, ANYTHING, false)
    }

    fn back(roles: [u8; PAGES]) -> SortRun {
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
                out.push(SortItem { base, name_hash, name: name_hash as u64, kind: rng.below(5) as u8, ..item(1 + out.len() as u32, x, y, w, h) });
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
            match run.step(items, &pack, streamed, seen, answer, now, 500) {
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
        let halves = [SortItem { name: 2, ..item(1, 0, 0, 5, 6) }, SortItem { name: 1, base: 1, ..item(2, 5, 0, 5, 6) }];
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
            assert_eq!(r.step(&mut items, &pack, 0, 1, ANSWER_NONE, 0, pace).0, STEP_SEND);
            let mut sent = 0;
            for t in 1..=20_000 {
                let answer = if t >= took { ANSWER_MOVED } else { ANSWER_NONE };
                if t == took {
                    (pack[0].x, pack[0].y) = (0, 0);
                }
                if r.step(&mut items, &pack, 0, 1, answer, t, pace).0 == STEP_SEND {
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
            match run.step(&mut items, &pack, streamed, EVERY, ANSWER_NONE, t, 500) {
                (STEP_PAGE, _, _, p) => (streamed, asked) = (p, asked + 1),
                (STEP_PLAN, ..) => {
                    assert_eq!(run.plan(&mut items, &mut []), 0);
                    run.start(-1, BAG_PAGES, ANYTHING, false);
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
        assert_eq!(toggle_role(0, 1), 0b10);
        assert_eq!(toggle_role(0b10, 2), 0b110);
        assert_eq!(toggle_role(0b10, 1), 0);
        assert_eq!(toggle_role(0b1_1101, 1), 0);
        assert_eq!(toggle_role(ROLE_LEAVE, 4), 0b1_0000);
        assert_eq!(toggle_role(0, 200), 0b1_0000, "an unknown kind is the rest");
    }

    #[test]
    fn a_move_onto_a_page_no_longer_streamed_has_it_asked_for() {
        // Seen from page III, and from the page it left, which no longer shows it.
        for (view, from) in [(2, 0), (1, 1)] {
            let mut items = [item(1, 5, 5 + from * BAG_ROWS, 1, 1)];
            let (pack, mut r) = (rects(&items), all(ANYTHING));
            r.plan(&mut items, &mut []);
            assert_eq!(r.step(&mut items, &pack, 0, EVERY, ANSWER_NONE, 0, 0).0, STEP_SEND);
            let shown = if from == view { Vec::new() } else { pack.clone() };
            assert_eq!(r.step(&mut items, &shown, view, EVERY, ANSWER_NONE, 10, 0).0, STEP_WAIT);
            assert_eq!(r.step(&mut items, &shown, view, EVERY, ANSWER_MOVED, 20, 0), (STEP_PAGE, -1, 0, 0));
            assert_eq!(r.step(&mut items, &shown, -1, EVERY, ANSWER_MOVED, 30, 0).0, STEP_WAIT);
            let home = [InvRect { oid: 1, x: 0, y: 0, w: 1, h: 1 }];
            assert_eq!(r.step(&mut items, &home, 0, EVERY, ANSWER_MOVED, 40, 0).0, STEP_DONE);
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
        assert_eq!(r.step(&mut items, &blind, 0, EVERY, ANSWER_NONE, 0, 0).0, STEP_WAIT);
        assert_eq!((r.phase, r.unread, r.left), (SORT_READS, 1, 1), "the page is read again");
        assert_eq!(r.step(&mut items, &whole, 0, EVERY, ANSWER_NONE, 10, 0).0, STEP_PLAN);
        (items[0].x, items[0].y) = (ring.x, ring.y);
        assert_eq!(r.plan(&mut items, &mut []), 1);
        assert_eq!(r.step(&mut items, &whole, 0, EVERY, ANSWER_NONE, 20, 0), (STEP_SEND, 0, 1, 0));
    }

    #[test]
    fn an_item_used_up_midway_holds_nothing_up() {
        // Two items to move; the first is drunk just after the server moved it, before it showed.
        let mut items = [item(1, 5, 5, 1, 1), item(2, 7, 5, 2, 1)];
        let (pack, mut r) = (rects(&items), page(0));
        r.plan(&mut items, &mut []);
        assert_eq!(r.step(&mut items, &pack, 0, 1, ANSWER_NONE, 0, 0), (STEP_SEND, 0, 2, 0));
        let mut left = [pack[1]];
        let (mut sent, mut plans) = (0, 0);
        for t in 1..200 {
            match r.step(&mut items, &left, 0, 1, ANSWER_MOVED, t * 50, 0) {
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
        assert_eq!(r.step(&mut items, &pack, 0, 1, ANSWER_NONE, 0, 0), (STEP_SEND, 0, 0, 0));
        // Something was picked up into that cell before the server came to the move.
        pack.push(InvRect { oid: 50, x: 0, y: 0, w: 1, h: 1 });
        assert_eq!(r.step(&mut items, &pack, 0, 1, ANSWER_REFUSED, 10, 0).0, STEP_WAIT);
        assert_eq!(r.step(&mut items, &pack, 0, 1, ANSWER_REFUSED, 20, 0).0, STEP_PLAN);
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
            match r.step(&mut items, &pack, 0, EVERY, ANSWER_NONE, 0, 0).0 {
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
        assert_eq!(r.step(&mut items, &pack, 0, 1, ANSWER_NONE, 0, 500).0, STEP_SEND);
        r.halt();
        assert_eq!(r.step(&mut items, &pack, 0, 1, ANSWER_NONE, 9_000, 500).0, STEP_WAIT, "the move in flight is seen through");
        assert_eq!(r.step(&mut items, &pack, 2, 1, ANSWER_MOVED, 9_100, 500).0, STEP_DONE, "on whatever page it shows");
        assert_eq!((r.end, r.sends, r.phase), (SORT_END_HALTED, 1, SORT_OFF));
        let mut early = page(0);
        early.halt();
        assert_eq!((early.step(&mut items, &pack, 2, 1, ANSWER_NONE, 0, 500).0, early.end), (STEP_DONE, SORT_END_HALTED));
        // The next sort keeps to the pace of this one: the rest after an answer that took nine seconds.
        r.start(0, BAG_PAGES, ANYTHING, false);
        assert_eq!(r.next_at_ms, 9_100 + 5_000);
    }

    #[test]
    fn a_refused_item_is_left_and_so_is_one_with_a_nonsense_place() {
        let mut items = [item(1, 5, 5, 1, 1), item(2, 7, 5, 2, 1)];
        let (mut pack, mut r) = (rects(&items), page(0));
        r.plan(&mut items, &mut []);
        assert_eq!(r.step(&mut items, &pack, 0, 1, ANSWER_NONE, 0, 0), (STEP_SEND, 0, 2, 0));
        assert_eq!(r.step(&mut items, &pack, 0, 1, ANSWER_REFUSED, 20, 0), (STEP_SEND, 1, 0, 0));
        (pack[1].x, pack[1].y) = (0, 0);
        pack[0].x = 99_999;
        assert_eq!(r.step(&mut items, &pack, 0, 1, ANSWER_MOVED, 40, 0).0, STEP_DONE);
        assert_eq!((items[0].state, r.refused, r.left, r.end), (SORT_REFUSED, 1, 0, SORT_END_DONE));
    }

    #[test]
    fn a_silent_server_ends_the_sort() {
        // It never answers a move: one is sent. It never sends a page: none is.
        for (streamed, sends, end) in [(0, 1, SORT_END_SILENT), (-1, 0, SORT_END_PAGE)] {
            let mut items = [item(1, 5, 5, 1, 1)];
            let (pack, mut r) = (rects(&items), page(0));
            r.plan(&mut items, &mut []);
            let acts: Vec<u8> = (0..1_000).map(|t| r.step(&mut items, &pack, streamed, 1, ANSWER_NONE, t * 100, 0).0).collect();
            assert_eq!(acts.iter().filter(|&&a| a == STEP_SEND).count(), sends);
            assert_eq!((acts.iter().filter(|&&a| a == STEP_DONE).count(), r.end), (1, end));
        }
        let mut r = page(3);
        assert_eq!(r.step(&mut [], &[], 0, 1, ANSWER_NONE, 0, 0), (STEP_PAGE, -1, 0, 3));
        assert_eq!((r.step(&mut [], &[], 0, 1, ANSWER_NONE, PAGE_WAIT_MS, 0).0, r.end), (STEP_DONE, SORT_END_PAGE));
    }

    #[test]
    fn names_order_and_hash_without_case() {
        let (a, ha) = name_key(b"Long Sword +1");
        let (b, hb) = name_key(b"long sword +2");
        assert_eq!((a, name_key(b"LONG SWORD +1")), (b, (a, ha)), "eight letters order, the hash tells them apart");
        assert_ne!(ha, hb);
        assert!(name_key(b"axe").0 < name_key(b"axes").0 && name_key(b"axes").0 < name_key(b"bow").0);
        assert_eq!(name_key(b""), (0, 0x811c_9dc5));
        assert_eq!(name_key(b"a").1, 0xe40c_292c, "FNV-1a's published value");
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
        let roles = [ROLE_LEAVE, 0, 1 << 1, 31, 0, 6];
        assert_eq!(encode_roles(&roles), "128.0.2.31.0.6");
        assert_eq!(decode_roles("128.0.2.31.0.6"), roles);
        assert_eq!(decode_roles("300.x.64.129"), [0; PAGES]);
    }
}
