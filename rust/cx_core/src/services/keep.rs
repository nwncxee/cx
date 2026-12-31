//! What a locked place of the backpack remembers of its item while that is gone, which items a player gained, and the single
//! moves that bring a gained item back to its place (`InventoryWindow.Keep.cs`). The places are [`super::arrange::Home`].
//!
//! The server never says which item was gained, only what the one page it streams holds now. So an item counts as gained when
//! it turns up, or stands somewhere else than before, and the player did not name that cell: after it had left the backpack,
//! or new on a page whose items were known.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::arrange::{HOME_MAX, Home, PAGES};
use super::inventory::{BAG_COLS, BAG_ROWS, InvRect};
use super::transfer::{ANSWER_MOVED, ANSWER_NONE, MOVE_WAIT_MS, STEP_DONE, STEP_PAGE, STEP_SEND, STEP_WAIT, rest};

/// An item icon's textures at most, the colours of one that is tinted, and the length of a texture's name.
pub const LAYERS: usize = 6;
pub const DYES: usize = 10;
pub const RES: usize = 16;
/// The bytes of an item's name that are kept.
pub const NAME: usize = 80;

/// The most items followed at once: every cell of the backpack and as many again that have left it.
pub const TRACK_MAX: usize = 2 * HOME_MAX;

/// [`Track`] flags: it is in the backpack; it was gained and may go to its place; it was there when its page was first read,
/// so whether it was gained is not known.
pub const TRACK_HERE: u8 = 1;
pub const TRACK_GAINED: u8 = 2;
pub const TRACK_FIRST: u8 = 4;

/// How often one place gets its item back, and has pages read to look for it, within [`SPAN_MS`]. A script that gives and takes
/// an item over and over would otherwise have the client send a request each time.
pub const RETURNS: u8 = 3;
pub const LOOKS: u8 = 3;
pub const SPAN_MS: i64 = 5 * 60_000;
/// How long nothing is sent after the server left a move unanswered.
pub const SILENT_MS: i64 = 5 * 60_000;
/// How long the cell a player's own request named is remembered: as long as the server may take over it, and a little more.
pub const NAMED_MS: i64 = MOVE_WAIT_MS + 5_000;
/// How long a page asked for is waited for, and how long after its first item the last one may come.
const PAGE_WAIT_MS: i64 = 5_000;
const PAGE_SHOW_MS: i64 = 400;
/// How long an item announced has to show up on the page in view before others are read.
const SETTLE_MS: i64 = 1_000;

/// [`step`]'s own requests beside those of [`super::transfer`]: the [`Track::print`] of an item is wanted; a place has had its
/// item back as often as it may, and pauses.
pub const KEEP_PRINT: u8 = 16;
pub const KEEP_PAUSED: u8 = 17;

/// [`Ghost::pages`]: which pages to read is still to be worked out.
const LOOK_ASK: u8 = 0x80;

/// What a locked place remembers of its item, to show it and to know it again under another object id.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Ghost {
    /// Everything a player can tell the item by ([`print`]); 0 until it was seen in the place.
    pub print: u64,
    /// Since when `tries` and `looks` count.
    pub since_ms: i64,
    /// The place, and the type and name it is kept for; 0 for a remembered one not matched to its place yet.
    pub x: i32,
    pub y: i32,
    pub base: u32,
    pub name_hash: u32,
    pub tries: u8,
    pub looks: u8,
    /// Pages to read for the item, a bit each, and whether the server announced a gain by its name.
    pub pages: u8,
    pub due: u8,
    /// The icon: what kind it is, how many layers (0 for no icon), and how many colours each has.
    pub kind: u8,
    pub layers: u8,
    pub dyes: u8,
    pub name_len: u8,
    pub res: [[u8; RES]; LAYERS],
    /// Each colour as its row in the master palette, 256 rows to a palette.
    pub dye: [[u16; DYES]; LAYERS],
    pub name: [u8; NAME],
}

impl Default for Ghost {
    fn default() -> Self {
        Ghost {
            print: 0,
            since_ms: 0,
            x: 0,
            y: 0,
            base: 0,
            name_hash: 0,
            tries: 0,
            looks: 0,
            pages: 0,
            due: 0,
            kind: 0,
            layers: 0,
            dyes: 0,
            name_len: 0,
            res: [[0; RES]; LAYERS],
            dye: [[0; DYES]; LAYERS],
            name: [0; NAME],
        }
    }
}

impl Ghost {
    fn for_home(h: &Home) -> Self {
        Ghost { x: h.x, y: h.y, base: h.base, name_hash: h.name_hash, ..Ghost::default() }
    }

    fn fits(&self, h: &Home) -> bool {
        (self.x, self.y) == (h.x, h.y) && ((self.base, self.name_hash) == (h.base, h.name_hash) || (self.base, self.name_hash) == (0, 0))
    }

    /// Start counting anew once the span is over.
    fn count_from(&mut self, now_ms: i64) {
        if self.since_ms == 0 || now_ms - self.since_ms >= SPAN_MS {
            (self.since_ms, self.tries, self.looks) = (now_ms.max(1), 0, 0);
        }
    }

    pub fn name(&self) -> &[u8] {
        &self.name[..(self.name_len as usize).min(NAME)]
    }
}

/// An item of the backpack followed through the session. Rows are display rows counted through the pages.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct Track {
    /// As [`Ghost::print`]; 0 until it is asked for.
    pub print: u64,
    /// Until when the player's own request, which named a cell, may still put it there.
    pub named_ms: i64,
    pub oid: u32,
    pub x: i32,
    pub y: i32,
    pub flags: u8,
}

/// The move that brings an item back, one at a time.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct KeepRun {
    pub sent_at_ms: i64,
    pub next_at_ms: i64,
    /// Nothing is sent before this: the server left the last move unanswered.
    pub silent_ms: i64,
    /// Items that are new before this are not gained: the player split a stack, or bought into a cell.
    pub quiet_ms: i64,
    pub page_at_ms: i64,
    /// The item in flight, 0 for none.
    pub oid: u32,
    /// The page asked for, -1 for none.
    pub page: i32,
    pub rested: u8,
    pub looking: u8,
    pub shown: u8,
    /// Pages, a bit each, to read because the place of a gained item is on one that nothing is known of.
    pub need: u8,
    /// No page is read before this: an item just announced may still show up on the page in view.
    pub look_at_ms: i64,
}

impl Default for KeepRun {
    fn default() -> Self {
        KeepRun {
            sent_at_ms: 0,
            next_at_ms: 0,
            silent_ms: 0,
            quiet_ms: 0,
            page_at_ms: 0,
            oid: 0,
            page: -1,
            rested: 0,
            looking: 0,
            shown: 0,
            need: 0,
            look_at_ms: 0,
        }
    }
}

/// The backpack as it is when [`step`] looks at it. `known`, `fresh`: the pages, a bit each, whose items are known, and are what
/// the server sent last. `streamed`: the page it streams, negative while another is on its way. `busy`: a sort, a group, a drag,
/// a trade or a sale is under way.
#[derive(Copy, Clone, Debug)]
pub struct Pack<'a> {
    pub items: &'a [InvRect],
    pub worn: &'a [u32],
    pub pages: i32,
    pub known: u8,
    pub fresh: u8,
    pub streamed: i32,
    pub busy: bool,
}

/// FNV-1a over what tells one item from another: its type, its name, its icon with the colours, and `props`, a number for its
/// properties and price ([`props`]). Not its stack. Never 0.
pub fn print(g: &Ghost, base: u32, props: u64) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut eat = |bytes: &[u8]| bytes.iter().for_each(|b| h = (h ^ *b as u64).wrapping_mul(0x0000_0100_0000_01b3));
    eat(&base.to_le_bytes());
    eat(&props.to_le_bytes());
    eat(&[g.kind, g.layers, g.dyes, g.name_len]);
    g.res.iter().for_each(|r| eat(r));
    g.dye.iter().flatten().for_each(|d| eat(&d.to_le_bytes()));
    eat(g.name());
    h.max(1)
}

/// One number for an item's properties, whatever their order, and the price of one of it. Each property is its type, its
/// subtype, its cost table's row and its parameter's.
pub fn props(all: impl Iterator<Item = [u16; 4]>, price: u32) -> u64 {
    let price = [u16::MAX, price as u16, (price >> 16) as u16, 0];
    all.chain(core::iter::once(price)).map(|p| p.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, v| (h ^ *v as u64).wrapping_mul(0x0000_0100_0000_01b3)))
        .fold(0, u64::wrapping_add)
}

/// Whether the item is one the player locked: a place knows it by its id, or waits for its own and this one is of that type and
/// name. `here`: for each place, whether the item it knows by id is with the player.
pub fn kept(homes: &[Home], here: &[u8], oid: u32, base: u32, name_hash: u32) -> bool {
    homes.iter().any(|h| h.oid != 0 && h.oid == oid)
        || homes.iter().enumerate().any(|(k, h)| {
            (h.base, h.name_hash) == (base, name_hash) && (h.oid == 0 || here.get(k).is_none_or(|v| *v == 0))
        })
}

/// One ghost for each place, in the places' order: a place of its own keeps what it remembers, a new one starts empty. False
/// when they were like that already.
pub fn align(ghosts: &mut Vec<Ghost>, homes: &[Home]) -> bool {
    if ghosts.len() == homes.len() && ghosts.iter().zip(homes).all(|(g, h)| (g.base, g.name_hash) == (h.base, h.name_hash) && g.fits(h)) {
        return false;
    }
    let was = core::mem::take(ghosts);
    ghosts.extend(homes.iter().map(|h| match was.iter().find(|g| g.fits(h)) {
        Some(g) => Ghost { base: h.base, name_hash: h.name_hash, ..*g },
        None => Ghost::for_home(h),
    }));
    true
}

fn find(tracks: &[Track], oid: u32) -> Option<usize> {
    tracks.binary_search_by_key(&oid, |t| t.oid).ok()
}

fn put(tracks: &mut Vec<Track>, t: Track) -> Option<usize> {
    if tracks.len() >= TRACK_MAX {
        tracks.retain(|t| t.flags & TRACK_HERE != 0);
    }
    if tracks.len() >= TRACK_MAX {
        return None;
    }
    let at = tracks.partition_point(|o| o.oid < t.oid);
    tracks.insert(at, t);
    Some(at)
}

/// The player's own request put item `oid` into a cell of their choice: where it turns up next is where it stays.
pub fn name_cell(tracks: &mut Vec<Track>, oid: u32, now_ms: i64) {
    let at = find(tracks, oid).or_else(|| put(tracks, Track { oid, x: -1, y: -1, ..Track::default() }));
    if let Some(at) = at {
        let t = &mut tracks[at];
        (t.flags, t.named_ms) = (t.flags & !(TRACK_GAINED | TRACK_FIRST), now_ms + NAMED_MS);
    }
}

/// Take note of the backpack as it is: `tracks`, ordered by id, learn which items came, moved and left. An item at a negative row
/// is there, but on its way. `met`: the pages, a bit each, whose items were known before; `quiet`: what is new was not gained.
pub fn note(tracks: &mut Vec<Track>, items: &[InvRect], met: u8, quiet: bool, now_ms: i64) {
    const SEEN: u8 = 0x80;
    for it in items {
        let met = it.y >= 0 && met & 1 << (it.y / BAG_ROWS).min(7) != 0;
        let Some(at) = find(tracks, it.oid) else {
            let flags = if quiet { 0 } else if met { TRACK_GAINED } else { TRACK_FIRST };
            put(tracks, Track { oid: it.oid, x: it.x, y: it.y, flags: flags | TRACK_HERE | SEEN, ..Track::default() });
            continue;
        };
        let t = &mut tracks[at];
        if it.y >= 0 && (t.flags & TRACK_HERE == 0 || (t.x, t.y) != (it.x, it.y)) {
            if now_ms < t.named_ms {
                (t.flags, t.named_ms) = (t.flags & !TRACK_GAINED, 0);
            } else {
                (t.flags, t.print) = (t.flags & !TRACK_FIRST | TRACK_GAINED, 0);
            }
            (t.x, t.y) = (it.x, it.y);
        }
        t.flags |= TRACK_HERE | SEEN;
    }
    for t in tracks.iter_mut() {
        t.flags = if t.flags & SEEN != 0 { t.flags & !SEEN } else { t.flags & !(TRACK_HERE | TRACK_GAINED | TRACK_FIRST) };
    }
}

/// The item a place knows by its id is with the player, in the backpack or worn.
fn present(h: &Home, tracks: &[Track], worn: &[u32]) -> bool {
    h.oid != 0 && (worn.contains(&h.oid) || find(tracks, h.oid).is_some_and(|i| tracks[i].flags & TRACK_HERE != 0))
}

/// Whether the item a place knows is not with the player any more; None while it was last seen on a page that has changed since.
fn gone(h: &Home, tracks: &[Track], p: &Pack) -> Option<bool> {
    if !present(h, tracks, p.worn) {
        return Some(true);
    }
    let y = find(tracks, h.oid).map_or(-1, |i| tracks[i].y);
    (p.worn.contains(&h.oid) || y >= 0 && p.fresh & 1 << (y / BAG_ROWS).min(7) != 0).then_some(false)
}

fn covers(r: &InvRect, x: i32, y: i32, w: i32, h: i32) -> bool {
    r.y >= 0 && r.x < x + w && x < r.x + r.w && r.y < y + h && y < r.y + r.h
}

fn has_room(items: &[InvRect], page: i32, w: i32, h: i32) -> bool {
    let top = page * BAG_ROWS;
    (top..=top + BAG_ROWS - h).any(|y| (0..=BAG_COLS - w).any(|x| !items.iter().any(|r| covers(r, x, y, w, h))))
}

/// The pages the server may have put an item of this size on that are not in view. It takes the first page with room.
fn pages_to_read(p: &Pack, w: i32, h: i32) -> u8 {
    let mut out = 0;
    for page in 0..p.pages.clamp(0, PAGES as i32) {
        let (bit, room) = (1u8 << page, has_room(p.items, page, w, h));
        if page != p.streamed && (room || p.known & bit == 0) {
            out |= bit;
        }
        if room && (page == p.streamed || p.fresh & bit != 0) {
            break;
        }
    }
    out
}

/// The server told the player of an item gained by this name. The places kept for one have it looked for ([`look`]): where the
/// server put it is told only for the page it streams.
pub fn announce(run: &mut KeepRun, ghosts: &mut [Ghost], name_hash: u32, now_ms: i64) {
    run.look_at_ms = now_ms + SETTLE_MS;
    for g in ghosts.iter_mut().filter(|g| g.name_hash == name_hash && g.print != 0) {
        (g.pages, g.due) = (LOOK_ASK, 1);
    }
}

const WAIT: (u8, u32, i32, i32) = (STEP_WAIT, 0, 0, 0);

/// Once a frame: what to do next about gained items and the places that wait for them, as the act, an item and a cell.
/// [`STEP_SEND`]: move the item there. [`KEEP_PRINT`]: set the item's print. [`STEP_PAGE`]: have the page in the last number read.
/// [`KEEP_PAUSED`]: that item's place pauses. [`STEP_DONE`]: a move or a search is over, and pages may have changed.
/// One request is in flight at a time, and the next waits for the answer, the rest after it and `pace_ms`.
pub fn step(
    run: &mut KeepRun,
    homes: &mut [Home],
    ghosts: &mut [Ghost],
    tracks: &mut [Track],
    pack: &Pack,
    answer: u8,
    now_ms: i64,
    pace_ms: i64,
) -> (u8, u32, i32, i32) {
    // An item seen where it belongs ends the search for it, also while another is on its way back.
    for (h, g) in homes.iter().zip(ghosts.iter_mut()).filter(|(_, g)| g.pages != 0) {
        if gone(h, tracks, pack) == Some(false) {
            g.pages = 0;
        }
    }
    if run.oid != 0 {
        let silent = answer == ANSWER_NONE;
        if silent && now_ms - run.sent_at_ms < MOVE_WAIT_MS {
            return WAIT;
        }
        rest(&mut run.rested, &mut run.next_at_ms, run.sent_at_ms, now_ms, pace_ms);
        if silent {
            run.silent_ms = now_ms + SILENT_MS;
        }
        let oid = core::mem::take(&mut run.oid);
        if answer != ANSWER_MOVED
            && let Some(i) = find(tracks, oid)
        {
            tracks[i].named_ms = 0;
        }
        return (STEP_DONE, oid, 0, 0);
    }
    if pack.busy || now_ms < run.next_at_ms || now_ms < run.silent_ms || homes.len() != ghosts.len() {
        return WAIT;
    }
    for i in 0..tracks.len() {
        let t = tracks[i];
        if t.flags & TRACK_HERE == 0 || t.flags & (TRACK_GAINED | TRACK_FIRST) == 0 || t.y < 0 {
            continue;
        }
        let gained = t.flags & TRACK_GAINED != 0;
        let open = |k: usize| ghosts[k].print != 0 && (gained || ghosts[k].due != 0) && gone(&homes[k], tracks, pack) != Some(false);
        let place = homes.iter().position(|h| h.oid == t.oid);
        if place.is_none() && t.print == 0 && (0..homes.len()).any(open) {
            return (KEEP_PRINT, t.oid, 0, 0);
        }
        let mut like = (0..homes.len()).filter(|&k| ghosts[k].print == t.print && open(k));
        let place = place.or_else(|| like.clone().find(|&k| gone(&homes[k], tracks, pack) == Some(true)));
        let Some(k) = place else {
            // One whose own item may be gone decides once that item's page was read again.
            if like.next().is_none() {
                tracks[i].flags &= !(TRACK_GAINED | TRACK_FIRST);
            }
            continue;
        };
        let (h, g) = (&mut homes[k], &mut ghosts[k]);
        if (t.x, t.y) == (h.x, h.y) {
            h.oid = t.oid;
            (g.pages, g.due) = (0, 0);
            tracks[i].flags &= !(TRACK_GAINED | TRACK_FIRST);
            continue;
        }
        if !gained && g.due == 0 {
            tracks[i].flags &= !TRACK_FIRST;
            continue;
        }
        let page = h.y / BAG_ROWS;
        if page >= pack.pages {
            continue;
        }
        let bit = 1u8 << page;
        if pack.known & bit == 0 {
            if run.need & bit == 0 && run.page != page {
                g.count_from(now_ms);
                if g.looks < LOOKS {
                    g.looks += 1;
                    run.need |= bit;
                }
            }
            continue;
        }
        if pack.items.iter().any(|r| r.oid != t.oid && covers(r, h.x, h.y, h.w, h.h)) {
            continue;
        }
        tracks[i].flags &= !(TRACK_GAINED | TRACK_FIRST);
        (g.pages, g.due) = (0, 0);
        g.count_from(now_ms);
        if g.tries >= RETURNS {
            if g.tries == RETURNS {
                g.tries += 1;
                return (KEEP_PAUSED, t.oid, h.x, h.y);
            }
            continue;
        }
        g.tries += 1;
        h.oid = t.oid;
        tracks[i].named_ms = now_ms + NAMED_MS;
        (run.oid, run.sent_at_ms, run.next_at_ms, run.rested) = (t.oid, now_ms, now_ms + pace_ms, 0);
        return (STEP_SEND, t.oid, h.x, h.y);
    }
    look(run, homes, ghosts, tracks, pack, now_ms, pace_ms)
}

/// The search for items that were announced and are not in view: one page after another, each read once. A place whose own item is
/// there needs none; one whose own was last seen on a page that may have changed since has that page read as well.
fn look(
    run: &mut KeepRun,
    homes: &[Home],
    ghosts: &mut [Ghost],
    tracks: &[Track],
    pack: &Pack,
    now_ms: i64,
    pace_ms: i64,
) -> (u8, u32, i32, i32) {
    if run.page >= 0 {
        if pack.streamed == run.page && run.shown == 0 {
            (run.shown, run.page_at_ms) = (1, now_ms);
        }
        if now_ms - run.page_at_ms < if run.shown != 0 { PAGE_SHOW_MS } else { PAGE_WAIT_MS } {
            return WAIT;
        }
        run.page = -1;
    }
    if pack.streamed < 0 || now_ms < run.look_at_ms {
        return WAIT;
    }
    run.need &= !pack.known;
    let mut want = run.need;
    for (h, g) in homes.iter().zip(ghosts.iter_mut()) {
        let lost = gone(h, tracks, pack);
        if lost == Some(false) {
            g.pages = 0;
        } else if g.pages == LOOK_ASK {
            g.count_from(now_ms);
            let own = if lost.is_none() { find(tracks, h.oid).filter(|i| tracks[*i].y >= 0) } else { None };
            let own = own.map_or(0, |i| 1 << (tracks[i].y / BAG_ROWS).min(PAGES as i32 - 1));
            g.pages = if g.looks < LOOKS { pages_to_read(pack, h.w, h.h) | own } else { 0 };
            g.looks += u8::from(g.pages != 0);
        }
        if g.pages == 0 {
            g.due = 0;
        }
        want |= g.pages;
    }
    if want == 0 {
        let looked = core::mem::take(&mut run.looking) != 0;
        return if looked { (STEP_DONE, 0, 0, 0) } else { WAIT };
    }
    let page = want.trailing_zeros() as i32;
    ghosts.iter_mut().for_each(|g| g.pages &= !(1 << page));
    run.need &= !(1 << page);
    (run.page, run.page_at_ms, run.shown, run.looking) = (page, now_ms, 0, 1);
    run.next_at_ms = now_ms + pace_ms;
    (STEP_PAGE, 0, 0, page)
}

/// What is kept from frame to frame beside the places.
#[derive(Default)]
pub struct Keep {
    pub run: KeepRun,
    pub ghosts: Vec<Ghost>,
    pub tracks: Vec<Track>,
}

impl Keep {
    /// A new login, or nothing to keep: every item goes by another id, and none is known.
    pub fn forget(&mut self) {
        (self.run, self.tracks) = (KeepRun::default(), Vec::new());
    }

    /// Item `look` is in the place `k`. True when it looks different from what the place remembers, which then changes.
    pub fn see(&mut self, k: usize, look: &Ghost, base: u32, props: u64) -> bool {
        let print = print(look, base, props);
        let Some(g) = self.ghosts.get_mut(k).filter(|g| g.print != print) else {
            return false;
        };
        let (kind, layers, dyes, name_len, res, dye, name) =
            (look.kind, look.layers, look.dyes, look.name_len, look.res, look.dye, look.name);
        *g = Ghost { print, kind, layers, dyes, name_len, res, dye, name, ..*g };
        true
    }

    pub fn set_print(&mut self, oid: u32, look: &Ghost, base: u32, props: u64) {
        if let Some(i) = find(&self.tracks, oid) {
            self.tracks[i].print = print(look, base, props);
        }
    }
}

// ---- as cx.cfg holds it ----

/// Letters, digits, `_` and `-` as they are, a space as `+`, every other byte as `%` and two hexadecimal digits.
fn write_text(out: &mut String, bytes: &[u8]) {
    for b in bytes {
        match b {
            b' ' => out.push('+'),
            b if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-') => out.push(*b as char),
            b => out.push_str(&format!("%{b:02x}")),
        }
    }
}

/// [`write_text`] back, into `out`; its length, or None for text it did not write or that is longer.
fn read_text(text: &str, out: &mut [u8]) -> Option<usize> {
    let mut from = text.bytes();
    let mut n = 0;
    while let Some(b) = from.next() {
        let digit = |d: Option<u8>| d.and_then(|d| (d as char).to_digit(16)).map(|d| d as u8);
        *out.get_mut(n)? = match b {
            b'+' => b' ',
            b'%' => digit(from.next())? << 4 | digit(from.next())?,
            b => b,
        };
        n += 1;
    }
    Some(n)
}

/// `x.y.print.name.kind.layers` for each place whose item was seen in it, `;` between them; each layer is `texture:colours`, the
/// colours two hexadecimal digits each, `,` between layers.
pub fn encode_ghosts(ghosts: &[Ghost]) -> String {
    let mut out = String::new();
    for g in ghosts.iter().filter(|g| g.print != 0) {
        if !out.is_empty() {
            out.push(';');
        }
        out.push_str(&format!("{}.{}.{:x}.", g.x, g.y, g.print));
        write_text(&mut out, g.name());
        out.push_str(&format!(".{}.", g.kind));
        for l in 0..(g.layers as usize).min(LAYERS) {
            if l > 0 {
                out.push(',');
            }
            let len = g.res[l].iter().position(|b| *b == 0).unwrap_or(RES);
            write_text(&mut out, &g.res[l][..len]);
            out.push(':');
            g.dye[l][..(g.dyes as usize).min(DYES)].iter().for_each(|d| out.push_str(&format!("{:03x}", d.min(&0xfff))));
        }
    }
    out
}

fn decode_ghost(part: &str) -> Option<Ghost> {
    let f: Vec<&str> = part.split('.').collect();
    let [x, y, print, name, kind, layers] = f[..] else {
        return None;
    };
    let mut g = Ghost {
        x: x.parse().ok()?,
        y: y.parse().ok()?,
        print: u64::from_str_radix(print, 16).ok()?,
        kind: kind.parse().ok()?,
        ..Ghost::default()
    };
    g.name_len = read_text(name, &mut g.name)? as u8;
    for (l, layer) in layers.split(',').filter(|l| !l.is_empty()).enumerate() {
        let (res, dyes) = layer.split_once(':')?;
        if l >= LAYERS || !dyes.is_ascii() || dyes.len() % 3 != 0 || dyes.len() > 3 * DYES {
            return None;
        }
        read_text(res, &mut g.res[l])?;
        for (d, out) in g.dye[l][..dyes.len() / 3].iter_mut().enumerate() {
            *out = u16::from_str_radix(&dyes[3 * d..3 * d + 3], 16).ok()?;
        }
        (g.layers, g.dyes) = (l as u8 + 1, g.dyes.max(dyes.len() as u8 / 3));
    }
    Some(g)
}

/// The ghosts of a saved text; one that does not parse is left out.
pub fn decode_ghosts(text: &str) -> Vec<Ghost> {
    text.split(';').filter_map(decode_ghost).filter(|g| g.print != 0).take(HOME_MAX).collect()
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::super::transfer::ANSWER_REFUSED;
    use super::*;

    const SWORD: u32 = 0x8000_0010;
    const TWIN: u32 = 0x8000_0020;
    const JUNK: u32 = 0x8000_0030;

    fn rect(oid: u32, x: i32, y: i32) -> InvRect {
        InvRect { oid, x, y, w: 1, h: 3 }
    }

    /// A player with the backpack in view and one place at the top left of page I, and the server that answers them.
    struct Player {
        run: KeepRun,
        homes: Vec<Home>,
        ghosts: Vec<Ghost>,
        tracks: Vec<Track>,
        items: Vec<InvRect>,
        worn: Vec<u32>,
        prints: Vec<(u32, u64)>,
        met: u8,
        streamed: i32,
        busy: bool,
        now: i64,
        pace: i64,
        /// Each move sent: when, the item, the cell.
        sent: Vec<(i64, u32, i32, i32)>,
        read: Vec<i32>,
        paused: usize,
    }

    impl Player {
        fn new() -> Self {
            let homes = vec![Home { x: 0, y: 0, w: 1, h: 3, base: 1, name_hash: 7, oid: SWORD }];
            let mut p = Player {
                run: KeepRun::default(),
                homes,
                ghosts: vec![],
                tracks: vec![],
                items: vec![rect(SWORD, 0, 0)],
                worn: vec![],
                prints: vec![(SWORD, 5), (TWIN, 5), (JUNK, 6)],
                met: 0,
                streamed: 0,
                busy: false,
                now: 1_000_000,
                pace: 500,
                sent: vec![],
                read: vec![],
                paused: 0,
            };
            assert!(align(&mut p.ghosts, &p.homes));
            p.ghosts[0].print = 5;
            p.frame(ANSWER_NONE);
            p.met = 0b11_1111;
            p
        }

        fn at(&mut self, oid: u32, to: Option<(i32, i32)>) {
            self.items.retain(|r| r.oid != oid);
            self.items.extend(to.map(|(x, y)| rect(oid, x, y)));
        }

        fn frame(&mut self, answer: u8) -> u8 {
            self.now += 50;
            note(&mut self.tracks, &self.items, self.met, self.now < self.run.quiet_ms, self.now);
            loop {
                let pack = Pack {
                    items: &self.items,
                    worn: &self.worn,
                    pages: 6,
                    known: self.met,
                    fresh: 1 << self.streamed.max(0),
                    streamed: self.streamed,
                    busy: self.busy,
                };
                let (act, oid, x, y) =
                    step(&mut self.run, &mut self.homes, &mut self.ghosts, &mut self.tracks, &pack, answer, self.now, self.pace);
                match act {
                    KEEP_PRINT => {
                        let i = find(&self.tracks, oid).unwrap();
                        self.tracks[i].print = self.prints.iter().find(|p| p.0 == oid).map_or(9, |p| p.1);
                        continue;
                    }
                    STEP_SEND => self.sent.push((self.now, oid, x, y)),
                    STEP_PAGE => {
                        self.read.push(y);
                        self.streamed = y;
                    }
                    KEEP_PAUSED => self.paused += 1,
                    _ => {}
                }
                return act;
            }
        }

        /// Frames for `ms`, with a server that makes each move after 100 ms.
        fn run(&mut self, ms: i64) {
            let end = self.now + ms;
            while self.now < end {
                let due = self.run.oid != 0 && self.now - self.run.sent_at_ms >= 100;
                if due {
                    let &(_, oid, x, y) = self.sent.last().unwrap();
                    self.at(oid, Some((x, y)));
                }
                self.frame(if due { ANSWER_MOVED } else { ANSWER_NONE });
            }
        }

        fn moves(&self) -> Vec<(u32, i32, i32)> {
            self.sent.iter().map(|s| (s.1, s.2, s.3)).collect()
        }
    }

    #[test]
    fn an_item_that_left_goes_back_when_it_is_gained() {
        // Given a locked sword that was dropped
        // When it is picked up and the server puts it elsewhere
        // Then one move brings it back
        let mut p = Player::new();
        p.at(SWORD, None);
        p.run(500);
        p.at(SWORD, Some((4, 6)));
        p.run(5_000);
        assert_eq!(p.moves(), [(SWORD, 0, 0)]);
        // The same when it was worn, and when it left and came between two looks at the page.
        p.at(SWORD, None);
        p.worn = vec![SWORD];
        p.run(500);
        p.worn.clear();
        p.at(SWORD, Some((2, 0)));
        p.run(5_000);
        assert_eq!(p.sent.len(), 2);
        p.at(SWORD, Some((9, 0)));
        p.run(5_000);
        assert_eq!(p.sent.len(), 3);
    }

    #[test]
    fn an_item_moved_by_hand_stays_until_it_is_gained_again() {
        let mut p = Player::new();
        name_cell(&mut p.tracks, SWORD, p.now);
        p.run(200);
        // The server deletes it from one page and adds it on the other.
        p.at(SWORD, None);
        p.run(200);
        p.at(SWORD, Some((4, 6)));
        p.run(60_000);
        assert_eq!(p.moves(), []);
        p.at(SWORD, None);
        p.run(200);
        p.at(SWORD, Some((5, 6)));
        p.run(5_000);
        assert_eq!(p.moves(), [(SWORD, 0, 0)]);
        // A request the server did not carry out is forgotten.
        name_cell(&mut p.tracks, SWORD, p.now);
        p.run(NAMED_MS);
        p.at(SWORD, None);
        p.run(200);
        p.at(SWORD, Some((5, 6)));
        p.run(5_000);
        assert_eq!(p.sent.len(), 2);
    }

    #[test]
    fn a_twin_takes_the_place_only_when_it_was_gained() {
        // Given a loose twin that was in the backpack all along, first seen with its page
        // When the locked sword is gone
        // Then the twin stays; one gained now takes the place, and is the place's own from then on
        let mut p = Player::new();
        p.met = 0b1;
        p.at(TWIN, Some((3, 6)));
        p.frame(ANSWER_NONE);
        p.met = 0b11_1111;
        p.at(SWORD, None);
        p.run(2_000);
        assert_eq!(p.moves(), []);
        p.at(JUNK, Some((5, 0)));
        p.run(2_000);
        assert_eq!(p.moves(), [], "another item is not it");
        p.at(TWIN, None);
        p.run(200);
        p.at(TWIN, Some((3, 6)));
        p.run(2_000);
        assert_eq!((p.moves(), p.homes[0].oid), (vec![(TWIN, 0, 0)], TWIN));
        p.at(SWORD, Some((7, 0)));
        p.run(2_000);
        assert_eq!(p.sent.len(), 1, "the first one lost its place");
        // The half of a split stack was not gained.
        let mut p = Player::new();
        p.at(SWORD, None);
        p.run(200);
        p.run.quiet_ms = p.now + 1_000;
        p.at(TWIN, Some((3, 0)));
        p.run(5_000);
        assert_eq!(p.moves(), []);
    }

    #[test]
    fn nothing_is_sent_to_a_taken_place_or_while_the_player_is_busy() {
        let mut p = Player::new();
        p.at(SWORD, None);
        p.at(JUNK, Some((0, 2)));
        p.run(200);
        p.at(SWORD, Some((4, 0)));
        p.run(5_000);
        assert_eq!(p.moves(), []);
        p.busy = true;
        p.at(JUNK, None);
        p.run(5_000);
        assert_eq!(p.moves(), []);
        p.busy = false;
        p.run(5_000);
        assert_eq!(p.moves(), [(SWORD, 0, 0)]);
    }

    #[test]
    fn a_script_that_gives_and_takes_in_a_loop_gets_three_moves_in_five_minutes() {
        let mut p = Player::new();
        let began = p.now;
        while p.now - began < 20 * 60_000 {
            p.at(SWORD, None);
            p.run(100);
            p.at(SWORD, Some((4, 0)));
            p.run(1_000);
        }
        assert_eq!(p.sent.len(), 4 * RETURNS as usize);
        assert_eq!(p.paused, 4);
        for w in p.sent.windows(RETURNS as usize + 1) {
            assert!(w[RETURNS as usize].0 - w[0].0 >= SPAN_MS);
        }
        // With many places and items the pace holds, and the rest after a slow answer.
        let mut p = Player::new();
        p.homes = (0..10).map(|i| Home { x: i, y: 0, w: 1, h: 3, base: 1, name_hash: 7, oid: 100 + i as u32 }).collect();
        align(&mut p.ghosts, &p.homes);
        p.items = (0..10).map(|i| rect(100 + i as u32, i, 6)).collect();
        p.run(20_000);
        assert_eq!(p.sent.len(), 10);
        assert!(p.sent.windows(2).all(|w| w[1].0 - w[0].0 >= 500));
    }

    #[test]
    fn a_copy_waits_until_the_page_of_the_first_one_was_read_again() {
        // Given the locked sword's place on page II, page I in view
        // When a script swaps the sword for a copy, which turns up on page I
        // Then nothing moves until page II was read again without the sword; an unread page is asked for first
        let mut p = Player::new();
        p.homes[0].y = 6;
        align(&mut p.ghosts, &p.homes);
        p.ghosts[0].print = 5;
        p.at(SWORD, Some((0, 6)));
        p.frame(ANSWER_NONE);
        p.at(TWIN, Some((3, 0)));
        p.run(3_000);
        assert_eq!(p.moves(), []);
        p.at(SWORD, None);
        p.run(1_000);
        assert_eq!(p.moves(), [(TWIN, 0, 6)]);
        p.at(TWIN, None);
        p.met = 0b1;
        p.run(500);
        p.at(TWIN, Some((3, 0)));
        p.run(300);
        assert_eq!((p.sent.len(), p.read.as_slice()), (1, &[1][..]));
        p.met = 0b11;
        p.run(6_000);
        assert_eq!(p.sent.len(), 2);
    }

    #[test]
    fn a_refused_move_is_not_tried_again_and_a_silent_server_is_left_alone() {
        let mut p = Player::new();
        p.at(SWORD, None);
        p.frame(ANSWER_NONE);
        p.at(SWORD, Some((4, 0)));
        assert_eq!(p.frame(ANSWER_NONE), STEP_SEND);
        assert_eq!(p.frame(ANSWER_REFUSED), STEP_DONE);
        for _ in 0..200 {
            p.frame(ANSWER_NONE);
        }
        assert_eq!(p.sent.len(), 1);
        p.at(SWORD, None);
        p.frame(ANSWER_NONE);
        p.at(SWORD, Some((4, 0)));
        assert_eq!(p.frame(ANSWER_NONE), STEP_SEND);
        while p.run.oid != 0 {
            p.frame(ANSWER_NONE);
        }
        let gave_up = p.now;
        assert!(gave_up - p.sent[1].0 >= MOVE_WAIT_MS);
        while p.now < gave_up + SILENT_MS - 100 {
            p.at(SWORD, None);
            p.frame(ANSWER_NONE);
            p.at(SWORD, Some((4, 0)));
            assert_eq!(p.frame(ANSWER_NONE), STEP_WAIT);
        }
    }

    #[test]
    fn an_announced_item_is_looked_for_where_the_server_puts_it() {
        // Given page I full but for the place, which the server fills first, and page II unread
        let mut p = Player::new();
        p.met = 0b1;
        p.items = (0..10).flat_map(|x| [rect(200 + x as u32, x, 0), rect(300 + x as u32, x, 3)]).collect();
        p.run(500);
        // When the server announces the sword
        announce(&mut p.run, &mut p.ghosts, 8, p.now);
        p.run(2_000);
        assert_eq!(p.read, [], "another name");
        announce(&mut p.run, &mut p.ghosts, 7, p.now);
        p.run(SETTLE_MS);
        assert_eq!(p.read, [1], "the first page that may have room");
        p.at(SWORD, Some((0, 6)));
        p.met = 0b11;
        p.run(200);
        p.at(200, None);
        p.run(5_000);
        // Then its page is read, and once its place is free it goes there
        assert_eq!((p.moves(), p.read.clone()), (vec![(SWORD, 0, 0)], vec![1]));
        assert_eq!((p.ghosts[0].due, p.ghosts[0].pages, p.run.looking), (0, 0, 0));
        // Given the sword where it belongs, on a page no longer streamed
        // When one of that name is announced, and the page read then holds a twin instead
        // Then the twin goes to the place
        p.streamed = 1;
        p.read.clear();
        p.sent.clear();
        p.run(500);
        announce(&mut p.run, &mut p.ghosts, 7, p.now);
        p.run(SETTLE_MS);
        assert_eq!(p.read, [0]);
        p.at(SWORD, None);
        p.at(TWIN, Some((4, 3)));
        p.at(304, None);
        p.prints = vec![(TWIN, 5)];
        p.run(5_000);
        assert_eq!((p.moves(), p.homes[0].oid), (vec![(TWIN, 0, 0)], TWIN));
        p.at(TWIN, None);
        // And a script that announces it over and over has no more than three searches made.
        p.at(SWORD, None);
        p.run(200);
        p.met = 0b11_1111;
        p.read.clear();
        for _ in 0..50 {
            announce(&mut p.run, &mut p.ghosts, 7, p.now);
            p.run(3_000);
        }
        assert!(p.read.len() <= LOOKS as usize * PAGES, "{:?}", p.read);
    }

    #[test]
    fn a_locked_item_is_known_by_id_and_else_by_type_and_name() {
        let homes = [Home { base: 1, name_hash: 7, oid: SWORD, ..Home::default() }, Home { base: 2, name_hash: 9, ..Home::default() }];
        let here = [1, 0];
        assert!(kept(&homes, &here, SWORD, 99, 99), "by its id, whatever it is called now");
        assert!(!kept(&homes, &here, TWIN, 1, 7), "a twin of one that is with the player");
        assert!(kept(&homes, &[0, 0], TWIN, 1, 7), "while the place waits, any of its type and name");
        assert!(kept(&homes, &here, TWIN, 2, 9), "since the login the place has not met its own");
        assert!(!kept(&homes, &here, TWIN, 2, 7));
        assert!(!kept(&[], &[], SWORD, 1, 7));
    }

    #[test]
    fn ghosts_follow_their_places_and_read_back_what_was_saved() {
        let mut ghosts = vec![];
        let a = Home { x: 1, y: 2, w: 1, h: 3, base: 1, name_hash: 7, oid: 0 };
        let b = Home { x: 5, y: 9, w: 2, h: 2, base: 16, name_hash: 8, oid: 0 };
        assert!(align(&mut ghosts, &[a, b]) && !align(&mut ghosts, &[a, b]));
        let name = "D\u{fc}rin's +1; <axe>.".as_bytes();
        let g = &mut ghosts[1];
        g.name[..name.len()].copy_from_slice(name);
        (g.name_len, g.kind, g.layers, g.dyes) = (name.len() as u8, 4, 2, 10);
        g.res[0][..5].copy_from_slice(b"ipm_a");
        g.res[1] = *b"ipm_sixteen_char";
        g.dye[1] = [0, 1, 2, 3, 4, 5, 6, 7, 175, 1791];
        g.print = print(g, 16, 77);
        let text = encode_ghosts(&ghosts);
        assert!(!text.contains(['"', '\'', '<', ' ', '\n']) && text.matches(';').count() == 0, "{text}");
        let mut back = decode_ghosts(&text);
        assert_eq!(back.len(), 1, "a place whose item was never seen is not saved");
        assert!(align(&mut back, &[b]));
        assert_eq!(back[0], ghosts[1]);
        // The place given to another item forgets the one before.
        assert!(align(&mut back, &[Home { name_hash: 3, ..b }]) && back[0].print == 0);
        for bad in ["", ";;", "1.2.x.n.1.", "1.2.5.n.1.a", "1.2.5.%4.1.", "1.2.5.n.1.a:0", "1.2.5.n.1.\u{e9}\u{e9}:\u{e9}", "1.2.0.n.1."] {
            assert_eq!(decode_ghosts(bad), [], "{bad}");
        }
        assert_eq!(decode_ghosts("bad;1.2.5.n.1.a:")[0].res[0][0], b'a');
    }

    #[test]
    fn a_print_tells_items_apart_but_not_the_order_of_their_properties() {
        let g = Ghost { name_len: 1, ..Ghost::default() };
        let (p, q) = ([1, 2, 3, 4], [5, 6, 7, 8]);
        assert_eq!(props([p, q].into_iter(), 90), props([q, p].into_iter(), 90));
        assert_ne!(props([p].into_iter(), 90), props([p, p].into_iter(), 90));
        assert_ne!(props([p].into_iter(), 90), props([p].into_iter(), 90 << 16), "a bonus the client is not told of shows in the price");
        let all = [print(&g, 1, 0), print(&g, 2, 0), print(&g, 1, 1), print(&Ghost { kind: 1, ..g }, 1, 0)];
        for i in 0..all.len() {
            assert!(!all[i + 1..].contains(&all[i]));
        }
    }

    #[test]
    fn the_list_of_items_followed_is_bounded() {
        let mut t = vec![];
        for round in 0..20 {
            let items: Vec<InvRect> = (0..300).map(|i| rect(1 + round * 300 + i, 0, 0)).collect();
            note(&mut t, &items, 1, false, 0);
            assert!(t.len() <= TRACK_MAX && t.is_sorted_by_key(|t| t.oid));
            assert_eq!(t.iter().filter(|t| t.flags & TRACK_HERE != 0).count(), 300);
        }
    }
}
