//! The table of content rows (`cx_conbuf.glsl`): what a content pair's stages need of their material and nothing else in the
//! world reads, its parameters and its four palette maps. A row is a material's, or an object's own over that material.
//!
//! Rows are found by their number, which a draw record carries, and lie one behind the other as the GPU reads them; their
//! lanes lie in one pool behind them, whose spans [`ContentPool`] gives out. Nothing here ends the game where the machine has
//! no memory: a row, or its lanes, are refused, as they are when the table is full.
//!
//! While a GPU reads the table a row given back is parked: its number and its bytes stay as they are until the submit whose
//! records may still name it has passed ([`ContentTable::ask`], [`ContentTable::passed`]). Handed on at once it would show
//! the next material's values on the last one's surface.

use alloc::vec::Vec;

use crate::alloy::core::content_pool::{CONTENT_LANES, ContentPool, INITIAL_ROWS, MAX_POOL, MAX_ROWS, span_of};
use crate::alloy::db::content_rows::{Override, Uniform, fill};
use crate::alloy::db::scene_db::{content_grow_rows_cap, content_lane_addr, content_short_pressure};
use crate::formats::mtr::Material;

/// Palette maps a row carries.
pub const PALETTES: usize = 4;
/// Rows from which on idle models are let go of, though more fit.
pub const SOFT_ROWS: i32 = 32768;
/// The block's header: `uConHdr`.
pub const HEADER_BYTES: usize = 16;
/// `uvec4`s of a row on the GPU.
pub const ROW_WORDS: usize = 3;
/// `filled` of a row whose lanes are to be filled.
pub const UNFILLED: i32 = -1;

/// One row as `CxConRow` declares it under std430.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Row {
    /// `texture7`..`texture10` as bindless handles, low word first.
    pub pal: [u64; PALETTES],
    /// The row's first pool entry, where its on-mask starts.
    pub at: u32,
    /// Its lanes; 0 = every parameter reads its GLSL default.
    pub lanes: u32,
    /// The pool entry of its lane 0, past the on-mask.
    pub lanes_at: u32,
    pub pad: u32,
}

/// A live row and whose it is.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Live {
    pub row: i32,
    pub owner: i32,
    /// The object whose own values it carries, 0 for the material's own.
    pub obj: u32,
    /// The layout its lanes were filled for.
    pub filled: i32,
}

/// Counters nothing but a report and a check reads.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Counts {
    pub spilled: i64,
    pub pool_spilled: i64,
    pub handle_writes: i64,
    pub fills: i64,
}

/// What a fill came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// The row is somebody else's by now, or nobody's.
    Gone,
    Filled,
    /// There was no room in the pool: the row states no lanes. `first` of the table's life.
    NoRoom { first: bool },
}

/// Rows found by a key: chains through the rows themselves, so linking one needs no memory.
#[derive(Default)]
struct Chains {
    heads: Vec<i32>,
    next: Vec<i32>,
    prev: Vec<i32>,
}

/// Spreads keys that count up.
fn bucket(key: u64, buckets: usize) -> usize {
    (key.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 32) as usize & (buckets - 1)
}

impl Chains {
    fn link(&mut self, b: usize, row: usize) {
        let head = self.heads[b];
        (self.prev[row], self.next[row]) = (-1, head);
        if head >= 0 {
            self.prev[head as usize] = row as i32;
        }
        self.heads[b] = row as i32;
    }

    fn unlink(&mut self, b: usize, row: usize) {
        let (p, n) = (self.prev[row], self.next[row]);
        if p >= 0 {
            self.next[p as usize] = n;
        } else {
            self.heads[b] = n;
        }
        if n >= 0 {
            self.prev[n as usize] = p;
        }
        (self.prev[row], self.next[row]) = (-1, -1);
    }

    /// The rows of bucket `b`, the last linked first.
    fn walk(&self, b: usize) -> impl Iterator<Item = usize> + '_ {
        let from = |r: i32| usize::try_from(r).ok();
        core::iter::successors(from(self.heads[b]), move |&r| from(self.next[r]))
    }
}

/// What the object rows are found by.
#[derive(Clone, Copy)]
enum By {
    Pair = 0,
    Object = 1,
    Recipe = 2,
}

pub struct ContentTable {
    rows: Vec<Row>,
    /// The recipe each row belongs to, -1 for a free one.
    owner: Vec<i32>,
    obj: Vec<u32>,
    filled: Vec<i32>,
    live: Vec<u64>,
    first_free_word: usize,
    by: [Chains; 3],
    pool: Vec<[u32; 4]>,
    spans: ContentPool,
    used: i32,
    /// Rows are parked when they go; else no record names them and they go back at once.
    parking: bool,
    /// Rows waiting for a submit, chained through `next` of [`By::Pair`]: those no submit was asked about, and those of the
    /// last ask.
    parked: i32,
    fresh: i32,
    asked: i32,
    ask: i32,
    cap: i32,
    cap_override: Option<i32>,
    spilled_before: i64,
    counts: Counts,
    /// Moves with every edit of a row.
    version: i64,
    freed: i64,
}

impl Default for ContentTable {
    fn default() -> Self {
        Self::new()
    }
}

impl ContentTable {
    pub fn new() -> Self {
        let mut t = ContentTable {
            rows: Vec::new(),
            owner: Vec::new(),
            obj: Vec::new(),
            filled: Vec::new(),
            live: Vec::new(),
            first_free_word: 0,
            by: Default::default(),
            pool: Vec::new(),
            spans: ContentPool::new(),
            used: 0,
            parking: false,
            parked: 0,
            fresh: -1,
            asked: -1,
            ask: 0,
            cap: MAX_ROWS as i32,
            cap_override: None,
            spilled_before: 0,
            counts: Counts::default(),
            version: 0,
            freed: 0,
        };
        t.grow(INITIAL_ROWS); // what the machine has no memory for now is asked for again with the first row
        t
    }

    pub fn used(&self) -> i32 {
        self.used
    }

    /// Rows given back that a submit under way may still name.
    pub fn parked(&self) -> i32 {
        self.parked
    }

    pub fn cap(&self) -> i32 {
        self.cap
    }

    pub fn version(&self) -> i64 {
        self.version
    }

    /// Rows given back since the start.
    pub fn freed(&self) -> i64 {
        self.freed
    }

    pub fn counts(&self) -> Counts {
        self.counts
    }

    /// Rows there is memory for.
    pub fn room(&self) -> usize {
        self.rows.len()
    }

    pub fn spans(&self) -> &ContentPool {
        &self.spans
    }

    pub fn row(&self, row: i32) -> Option<&Row> {
        self.rows.get(usize::try_from(row).ok()?)
    }

    pub fn first_free_word(&self) -> usize {
        self.first_free_word
    }

    /// Whose row `row` is, live or not.
    pub fn whose(&self, row: i32) -> Option<Live> {
        let r = usize::try_from(row).ok().filter(|&r| r < self.rows.len())?;
        Some(Live { row, owner: self.owner[r], obj: self.obj[r], filled: self.filled[r] })
    }

    /// A smaller table for a check, or the whole one again with the count of refusals it had.
    pub fn set_cap(&mut self, cap: Option<i32>) {
        match (self.cap_override, cap) {
            (None, Some(_)) => self.spilled_before = self.counts.spilled,
            (Some(_), None) => self.counts.spilled = self.spilled_before,
            _ => {}
        }
        self.cap_override = cap;
        self.cap = cap.map_or(MAX_ROWS as i32, |c| c.clamp(1, MAX_ROWS as i32));
        self.first_free_word = 0;
    }

    /// Whether fewer than one in `share` of the rows, or of the pool, are left.
    pub fn short(&self, share: i32) -> bool {
        let limit = self.cap_override.unwrap_or(SOFT_ROWS);
        // parked rows are on their way back with their lanes: nothing more is to go for them
        let top = if self.parked != 0 { 0 } else { self.spans.pool_top() };
        share > 0 && content_short_pressure(self.used, limit, top as i32, MAX_POOL as i32, share)
    }

    fn touch(&mut self) {
        self.version += 1;
    }

    fn bucket(&self, by: By, recipe: i32, obj: u32) -> usize {
        let (recipe, obj) = (recipe as u32 as u64, obj as u64);
        let key = match by {
            By::Pair => recipe << 32 | obj,
            By::Object => obj,
            By::Recipe => recipe,
        };
        bucket(key, self.by[by as usize].heads.len())
    }

    fn link(&mut self, row: usize, on: bool) {
        for by in [By::Pair, By::Object, By::Recipe] {
            let b = self.bucket(by, self.owner[row], self.obj[row]);
            let chains = &mut self.by[by as usize];
            if on { chains.link(b, row) } else { chains.unlink(b, row) }
        }
    }

    /// Memory for `to` rows, all of it or none.
    fn grow(&mut self, to: usize) -> bool {
        let had = self.rows.len();
        let more = to - had;
        fn room<T>(v: &mut Vec<T>, to: usize) -> bool {
            v.try_reserve_exact(to - v.len()).is_ok()
        }
        let mut fits = room(&mut self.rows, to)
            && room(&mut self.owner, to)
            && room(&mut self.obj, to)
            && room(&mut self.filled, to)
            && room(&mut self.live, to.div_ceil(64))
            && self.spans.reserve_rows(to);
        let buckets = to.next_power_of_two();
        for c in &mut self.by {
            fits = fits && room(&mut c.next, to) && room(&mut c.prev, to) && room(&mut c.heads, buckets);
        }
        if !fits {
            return false;
        }
        self.rows.extend(core::iter::repeat_n(Row::default(), more));
        self.owner.resize(to, -1);
        self.obj.resize(to, 0);
        self.filled.resize(to, 0);
        self.live.resize(to.div_ceil(64), 0);
        for c in &mut self.by {
            c.next.resize(to, -1);
            c.prev.resize(to, -1);
            c.heads.clear();
            c.heads.resize(buckets, -1);
        }
        for row in 0..had {
            if self.owner[row] >= 0 && self.obj[row] != 0 {
                self.link(row, true);
            }
        }
        self.first_free_word = self.first_free_word.min(had >> 6);
        true
    }

    /// The lowest free row from word `from` on.
    fn take_free(&mut self, from: usize, recipe: i32, obj: u32) -> Option<i32> {
        let words = self.live.len().min((self.cap as usize).div_ceil(64));
        let w = (from..words).find(|&w| self.live[w] != u64::MAX)?;
        let r = (w << 6) + self.live[w].trailing_ones() as usize;
        if r >= self.cap as usize {
            return None;
        }
        self.live[w] |= 1 << (r & 63);
        self.first_free_word = if self.live[w] == u64::MAX { w + 1 } else { w };
        (self.owner[r], self.obj[r], self.filled[r], self.rows[r]) = (recipe, obj, UNFILLED, Row::default());
        self.used += 1;
        if obj != 0 {
            self.link(r, true);
        }
        self.touch();
        Some(r as i32)
    }

    /// A row for recipe `recipe`, with `obj` for that object's own values over it. `Err` when the table is full, or there is no
    /// memory for a larger one; `true` for the first time in the table's life.
    pub fn alloc(&mut self, recipe: i32, obj: u32) -> Result<i32, bool> {
        if recipe >= 0 && self.used + self.parked < self.cap {
            if let Some(r) = self.take_free(self.first_free_word, recipe, obj) {
                return Ok(r);
            }
            let had = self.rows.len();
            let to = if had == 0 { INITIAL_ROWS } else { (had * 2).min(self.cap as usize) };
            let to = content_grow_rows_cap(had, to, MAX_ROWS);
            if had < self.cap as usize && to > had && self.grow(to) {
                if let Some(r) = self.take_free(had >> 6, recipe, obj) {
                    return Ok(r);
                }
            }
        }
        self.counts.spilled += 1;
        Err(self.counts.spilled == 1)
    }

    /// The row with object `obj`'s own values over recipe `recipe`.
    pub fn find(&self, recipe: i32, obj: u32) -> Option<i32> {
        if obj == 0 || self.rows.is_empty() {
            return None;
        }
        let b = self.bucket(By::Pair, recipe, obj);
        self.by[By::Pair as usize].walk(b).find(|&r| self.owner[r] == recipe && self.obj[r] == obj).map(|r| r as i32)
    }

    /// The row of recipe `recipe` and object `obj`, 0 for the material's own: found, or made as [`Self::alloc`] does.
    pub fn find_or_alloc(&mut self, recipe: i32, obj: u32) -> Result<i32, bool> {
        let had = if obj != 0 {
            self.find(recipe, obj)
        } else {
            self.live_rows().find(|l| l.owner == recipe && l.obj == 0).map(|l| l.row)
        };
        had.map_or_else(|| self.alloc(recipe, obj), Ok)
    }

    fn free_row(&mut self, r: usize) {
        if self.owner[r] < 0 {
            return;
        }
        if self.obj[r] != 0 {
            self.link(r, false);
        }
        (self.owner[r], self.obj[r]) = (-1, 0);
        self.used -= 1;
        if self.parking {
            self.by[By::Pair as usize].next[r] = self.fresh;
            self.fresh = r as i32;
            self.parked += 1;
        } else {
            self.give_back(r);
        }
    }

    fn give_back(&mut self, r: usize) {
        let w = r >> 6;
        self.live[w] &= !(1 << (r & 63));
        self.first_free_word = self.first_free_word.min(w);
        self.spans.release_span(r);
        self.rows[r] = Row::default();
        self.freed += 1;
        self.touch();
    }

    fn give_back_all(&mut self, mut row: i32) {
        while let Ok(r) = usize::try_from(row) {
            row = core::mem::replace(&mut self.by[By::Pair as usize].next[r], -1);
            self.parked -= 1;
            self.give_back(r);
        }
    }

    /// A GPU reads the table from now on, or none does any more and nothing waits.
    pub fn drawn(&mut self, on: bool) {
        self.parking = on;
        if !on {
            for list in [core::mem::replace(&mut self.fresh, -1), core::mem::replace(&mut self.asked, -1)] {
                self.give_back_all(list);
            }
        }
    }

    /// Something to ask the GPU about: the number to answer [`Self::passed`] with once what is recorded by now has run. None
    /// while the last is not answered, or when nothing waits.
    pub fn ask(&mut self) -> Option<i32> {
        if self.asked >= 0 || self.fresh < 0 {
            return None;
        }
        self.asked = core::mem::replace(&mut self.fresh, -1);
        self.ask = if self.ask == i32::MAX { 1 } else { self.ask + 1 };
        Some(self.ask)
    }

    /// The submit of ask `ask` has passed, or never will run.
    pub fn passed(&mut self, ask: i32) {
        if ask == self.ask {
            let list = core::mem::replace(&mut self.asked, -1);
            self.give_back_all(list);
        }
    }

    /// Recipe `recipe` is going: `row`, which it says is its own, goes back, and so does every object's row over it. A row
    /// another recipe holds by now is left alone, because the paths that let a recipe go may ask twice.
    pub fn free(&mut self, row: i32, recipe: i32) {
        if self.used == 0 || recipe < 0 {
            return;
        }
        if let Some(l) = self.whose(row).filter(|l| l.owner == recipe) {
            self.free_row(l.row as usize);
        }
        let b = self.bucket(By::Recipe, recipe, 0);
        loop {
            let Some(r) = self.by[By::Recipe as usize].walk(b).find(|&r| self.owner[r] == recipe) else { break };
            self.free_row(r);
        }
    }

    /// Object `obj` has no values of its own any more, or is gone.
    pub fn free_object(&mut self, obj: u32) {
        if self.used == 0 || obj == 0 {
            return;
        }
        let b = self.bucket(By::Object, 0, obj);
        loop {
            let Some(r) = self.by[By::Object as usize].walk(b).find(|&r| self.obj[r] == obj) else { break };
            self.free_row(r);
        }
    }

    /// Object `obj`'s values changed: its rows are filled again.
    pub fn touch_object(&mut self, obj: u32) {
        if self.used == 0 || obj == 0 {
            return;
        }
        let b = self.bucket(By::Object, 0, obj);
        for r in self.by[By::Object as usize].walk(b) {
            if self.obj[r] == obj {
                self.filled[r] = UNFILLED;
            }
        }
    }

    /// Every live row, the lowest first.
    pub fn live_rows(&self) -> impl Iterator<Item = Live> + '_ {
        self.live.iter().enumerate().flat_map(move |(w, &bits)| {
            let next = |b: &u64| Some(b & (b - 1)).filter(|&b| b != 0);
            core::iter::successors(Some(bits).filter(|&b| b != 0), next).map(move |b| {
                let r = (w << 6) + b.trailing_zeros() as usize;
                Live { row: r as i32, owner: self.owner[r], obj: self.obj[r], filled: self.filled[r] }
            })
        }).filter(|l| l.owner >= 0)
    }

    /// Room for `len` pool entries for row `r`.
    fn take_span(&mut self, r: usize, len: u32) -> Result<(), bool> {
        let at = self.spans.take_span(r, len);
        let top = self.spans.pool_top() as usize;
        let had = self.pool.len();
        let grown = had >= top || {
            let to = top.max(2 * had).max(INITIAL_ROWS);
            let ok = self.pool.try_reserve_exact(to - had).is_ok();
            if ok {
                self.pool.resize(to, [0; 4]);
            }
            ok
        };
        if let (Some(at), true) = (at, grown) {
            self.rows[r].at = at;
            return Ok(());
        }
        self.spans.release_span(r);
        self.counts.pool_spilled += 1;
        Err(self.counts.pool_spilled == 1)
    }

    /// Fills row `row`'s lanes for a stage of these uniforms, laid out as `epoch` says, if it is still `of`'s.
    pub fn fill<'a>(
        &mut self,
        row: i32,
        of: Option<(i32, u32)>,
        epoch: Option<i32>,
        mtr: Option<&Material>,
        uniforms: impl Iterator<Item = Uniform<'a>> + Clone,
        overs: impl Iterator<Item = Override<'a>> + Clone,
    ) -> Fill {
        let Some(l) = self.whose(row) else { return Fill::Gone };
        if of.is_some_and(|of| of != (l.owner, l.obj)) {
            return Fill::Gone;
        }
        let r = row as usize;
        if let Some(epoch) = epoch {
            self.filled[r] = epoch;
            self.counts.fills += 1;
        }
        self.touch();
        let most = uniforms.clone().map(|u| u.lane.saturating_add(1)).max().unwrap_or(0);
        let lanes = most.clamp(0, CONTENT_LANES as i32) as u32;
        let span = span_of(lanes);
        if let Err(first) = self.take_span(r, span) {
            self.rows[r].lanes = 0;
            return Fill::NoRoom { first };
        }
        let to = &mut self.rows[r];
        (to.lanes, to.lanes_at) = (lanes, to.at + (span - lanes));
        let entries = &mut self.pool[to.at as usize..][..span as usize];
        let (on, values) = entries.split_at_mut((span - lanes) as usize);
        fill(on, values, mtr, uniforms, overs);
        Fill::Filled
    }

    /// Puts a palette map's handle into row `row`, slot `k`, if it is another.
    pub fn set_handle(&mut self, row: i32, k: usize, handle: u64) -> bool {
        let had = usize::try_from(row).ok().and_then(|r| self.rows.get_mut(r)?.pal.get_mut(k));
        let Some(had) = had.filter(|had| **had != handle) else { return false };
        *had = handle;
        self.counts.handle_writes += 1;
        true
    }

    /// The four palette handles of row `row`, if it is still `owner`'s; a map that is not there is `none`'s. True if any moved.
    pub fn set_palettes(&mut self, row: i32, owner: i32, handles: &[u64; PALETTES], none: u64) -> bool {
        if owner < 0 || self.whose(row).is_none_or(|l| l.owner != owner) {
            return false;
        }
        let mut moved = false;
        for (k, &h) in handles.iter().enumerate() {
            moved |= self.set_handle(row, k, if h != 0 { h } else { none });
        }
        if moved {
            self.touch();
        }
        moved
    }

    /// Rows up to the last one that is live or parked: what the GPU's copy holds.
    fn extent(&self) -> usize {
        let last = self.live.iter().rposition(|&w| w != 0);
        last.map_or(0, |w| (w << 6) + 64 - self.live[w].leading_zeros() as usize)
    }

    /// The bytes [`Self::snapshot`] writes, and the rows in them.
    pub fn snapshot_size(&self) -> (usize, usize) {
        let rows = self.extent();
        (HEADER_BYTES + rows * size_of::<Row>() + self.spans.pool_top().max(1) as usize * 16, rows)
    }

    /// The GPU's block into `to`, which is [`Self::snapshot_size`] long: `uConHdr` (rows, the first lane's word, 0, 0), the rows
    /// up to the last live one, and the pool, one zero entry when it is empty.
    pub fn snapshot(&self, to: &mut [u8]) {
        let rows = self.extent();
        let pool = &self.pool[..self.spans.pool_top() as usize];
        let (header, to) = to.split_at_mut(HEADER_BYTES);
        let (table, lanes) = to.split_at_mut(rows * size_of::<Row>());
        header.fill(0);
        header[..4].copy_from_slice(&(rows as u32).to_ne_bytes());
        header[4..8].copy_from_slice(&((rows * ROW_WORDS) as u32).to_ne_bytes());
        table.copy_from_slice(bytes_of(&self.rows[..rows]));
        if pool.is_empty() { lanes.fill(0) } else { lanes.copy_from_slice(bytes_of(pool)) }
    }

    /// Lane `lane` of row `row`, and whether its material states it.
    pub fn lane(&self, row: i32, lane: i32) -> Option<(bool, [f32; 4])> {
        let r = self.row(row)?;
        let a = content_lane_addr(lane, r.lanes, r.at, r.lanes_at, self.pool.len());
        if a.valid == 0 {
            return None;
        }
        let on = self.pool[a.mask_entry as usize][a.mask_word as usize] & a.mask_bit != 0;
        Some((on, self.pool[a.lane_entry as usize].map(f32::from_bits)))
    }

    /// For a check: no span past what is given out by now.
    pub fn freeze_pool(&mut self) {
        self.spans.freeze_limit_at_top();
    }

    /// For a check: objects' rows, and the objects and the recipes that have some.
    pub fn object_counts(&self) -> [usize; 3] {
        let of = || self.live_rows().filter(|l| l.obj != 0);
        // the first of its chain with that key stands for it
        let first = |by: By, l: &Live| {
            let same = |r: usize| match by {
                By::Recipe => self.owner[r] == l.owner,
                _ => self.obj[r] == l.obj,
            };
            self.by[by as usize].walk(self.bucket(by, l.owner, l.obj)).find(|&r| same(r)) == Some(l.row as usize)
        };
        [of().count(), of().filter(|l| first(By::Object, l)).count(), of().filter(|l| first(By::Recipe, l)).count()]
    }
}

/// Plain words as bytes.
fn bytes_of<T: Plain>(v: &[T]) -> &[u8] {
    // SAFETY: `Plain` types have no padding and no pointers, so every byte is one that was written.
    unsafe { core::slice::from_raw_parts(v.as_ptr().cast(), size_of_val(v)) }
}

trait Plain: Copy {}
impl Plain for Row {}
impl Plain for [u32; 4] {}

#[cfg(test)]
mod tests;
