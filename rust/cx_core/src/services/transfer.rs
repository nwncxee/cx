//! Moving a group of items between inventory grids with its layout kept: the shift a held group lands at, which of its
//! items land, and the queue that asks the server for one move at a time (`InventoryWindow.Groups.cs`).
//!
//! The server puts an item whose cell is taken into the first free one instead, so the check that a cell is free is made
//! here, against what the grids show at the moment of each send.

use super::inventory::{INVALID_OID, InvRect, MSG_BYTE_STREAM_START, MSG_FRAME_MARKER, fits_grid, rects_overlap};
use super::store::{MSG_TYPE_BITS, MSG_TYPE_BYTE};

/// The most items one page of either grid holds (a 10x6 backpack page of 1x1 items), rounded up.
pub const GROUP_MAX: usize = 64;

/// `GroupItem.state`: it lands (and, once queued, waits for its turn).
pub const ITEM_LANDS: u8 = 0;
/// Something that does not move with the group is in the way.
pub const ITEM_TAKEN: u8 = 1;
/// Its cells lie outside the page.
pub const ITEM_OUTSIDE: u8 = 2;
/// A bag, which the server refuses inside another bag.
pub const ITEM_BAG: u8 = 3;
/// Asked for, not answered yet.
pub const ITEM_SENT: u8 = 4;
pub const ITEM_MOVED: u8 = 5;
/// The server refused it (an item that may not leave the backpack).
pub const ITEM_REFUSED: u8 = 6;
/// The server never answered.
pub const ITEM_SILENT: u8 = 7;
/// It left the grid it was picked up from before its turn.
pub const ITEM_GONE: u8 = 8;
/// The backpack has no room for it to pass through ([`GroupRun::start`]).
pub const ITEM_NO_ROOM: u8 = 9;
/// The run was halted before its turn.
pub const ITEM_HALTED: u8 = 10;

/// `GroupItem.flags`: the item is itself a container.
pub const GROUP_FLAG_BAG: u8 = 1;

/// The server's answer to a move, as [`classify_move_answer`] reads it.
pub const ANSWER_NONE: u8 = 0;
pub const ANSWER_MOVED: u8 = 1;
pub const ANSWER_REFUSED: u8 = 2;

/// What [`GroupRun::step`] asks of its caller: nothing; send the item to its cell; the run is over; it stopped, the server
/// not answering; put the item down anywhere in the backpack; put it back where it was in its bag.
pub const STEP_WAIT: u8 = 0;
pub const STEP_SEND: u8 = 1;
pub const STEP_DONE: u8 = 2;
pub const STEP_STOPPED: u8 = 3;
pub const STEP_LIFT: u8 = 4;
pub const STEP_BACK: u8 = 5;
/// What a sort (`super::arrange`) asks for besides: a page streamed; the items as they are now, and a new plan; the item's stack
/// put into another's.
pub const STEP_PAGE: u8 = 6;
pub const STEP_PLAN: u8 = 7;
pub const STEP_MERGE: u8 = 8;

/// `GroupRun.leg`: the item's last move is in flight; its move out into the backpack is; it is in the backpack and goes on;
/// it is there and goes back; its move back is in flight.
const LEG_LAST: u8 = 0;
const LEG_OUT: u8 = 1;
const LEG_ON: u8 = 2;
const LEG_RETURN: u8 = 3;
const LEG_BACK: u8 = 4;

/// `GroupRun.note`: what the last step learned of the item it was about, for whoever keeps track of a closed bag: it has left
/// the grid it came from; it is back there at its cell; it is in the grid it goes to at its cell; the server never answered,
/// so it may be in either.
pub const NOTE_LEFT: u8 = 1;
pub const NOTE_BACK: u8 = 2;
pub const NOTE_ENTERED: u8 = 4;
pub const NOTE_UNSURE: u8 = 8;

/// How long a move waits on the server before the queue gives up. The server puts a move behind whatever the creature is
/// doing that cannot be interrupted, such as spells queued one after another, and still makes it when their turn is over.
pub const MOVE_WAIT_MS: i64 = 20_000;
/// How long a confirmed move waits to show in the grid it went to before it is taken to have joined a stack there.
pub const MOVE_SHOW_MS: i64 = 1_000;

/// The longest [`rest`].
const REST_MAX_MS: i64 = 5_000;

/// The move sent at `sent_at_ms` is over: leave the server alone for twice as long as it took, once (`rested`), so that the
/// queues of many players slow down together with a server that is behind. Nothing without a pace, which is the player's own
/// machine.
pub fn rest(rested: &mut u8, next_at_ms: &mut i64, sent_at_ms: i64, now_ms: i64, pace_ms: i64) {
    if *rested == 0 && pace_ms > 0 {
        let ms = now_ms.saturating_sub(sent_at_ms).saturating_mul(2).clamp(0, REST_MAX_MS);
        *next_at_ms = (*next_at_ms).max(now_ms.saturating_add(ms));
    }
    *rested = 1;
}

/// `CNWMessage` major of the inventory messages, and the minors that answer a `RepositoryMove`.
const MSG_MAJOR_INVENTORY: u8 = 0x0c;
const MSG_INV_REPOSITORY_MOVE: u8 = 0x09;
const MSG_INV_REPOSITORY_MOVE_CANCEL: u8 = 0x0a;
/// The type tags a single-player `CNWMessage` opens its byte stream with (`CreateWriteMessage`); a multiplayer one has none.
const MSG_SP_TAGS: [u8; 2] = [MSG_TYPE_BYTE, MSG_TYPE_BITS];

/// One item of a held or moving group. Rows are display rows counted through the pages of its grid.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct GroupItem {
    pub oid: u32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub to_x: i32,
    pub to_y: i32,
    pub flags: u8,
    pub state: u8,
    pub _pad: [u8; 2],
}

/// The grid a group comes from or goes to. `seen` is false for a closed bag, whose `rects` are what it held when last
/// open.
#[derive(Copy, Clone, Debug)]
pub struct GridView<'a> {
    pub rects: &'a [InvRect],
    pub cols: i32,
    pub rows: i32,
    pub pages: i32,
    pub seen: bool,
    pub is_bag: bool,
}

/// How a group is held: the page it was picked up from and its size, whether it is that whole page, and the page cell the
/// pointer holds it by.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct GroupHold {
    pub from_page: i32,
    pub from_cols: i32,
    pub from_rows: i32,
    pub grab_x: i32,
    pub grab_y: i32,
    pub whole_page: u8,
    pub _pad: [u8; 3],
}

/// The span of a group along one axis: all of its page when the whole page moves and fits, so that every item keeps its
/// cell between grids of one size; else the items' own span.
fn span(whole: bool, page: i32, count: i32, lo: i32, hi: i32) -> (i32, i32) {
    if whole && page <= count { (0, page) } else { (lo, hi) }
}

/// The shift nearest to `want` that keeps the span `lo..hi` inside `0..count`, or, for a span longer than that, keeps
/// `0..count` covered by it.
pub fn axis_shift(lo: i32, hi: i32, count: i32, want: i32) -> i32 {
    let (a, b) = (-lo, count - hi);
    want.clamp(a.min(b), a.max(b))
}

/// Work out where each item of a held group lands on page `page` of `dest`, into its `to_x` / `to_y` / `state`; returns how
/// many land. `over` is the page cell under the pointer, None where the drop names no cell (a tab, a closed bag): the
/// group then keeps its own cells as far as the page allows. `same`: the group stays in the grid it came from, so its
/// items make room for one another.
pub fn place_group(
    items: &mut [GroupItem],
    hold: &GroupHold,
    over: Option<(i32, i32)>,
    dest: &GridView,
    page: i32,
    same: bool,
) -> i32 {
    if items.is_empty() || hold.from_rows <= 0 || page < 0 || page >= dest.pages {
        return 0;
    }
    let base = hold.from_page * hold.from_rows;
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for it in items.iter() {
        x0 = x0.min(it.x);
        y0 = y0.min(it.y - base);
        x1 = x1.max(it.x + it.w);
        y1 = y1.max(it.y - base + it.h);
    }
    let whole = hold.whole_page != 0;
    let (lx, hx) = span(whole, hold.from_cols, dest.cols, x0, x1);
    let (ly, hy) = span(whole, hold.from_rows, dest.rows, y0, y1);
    let (wx, wy) = over.map_or((0, 0), |(cx, cy)| (cx - hold.grab_x, cy - hold.grab_y));
    let (dx, dy) = (axis_shift(lx, hx, dest.cols, wx), axis_shift(ly, hy, dest.rows, wy));

    for it in items.iter_mut() {
        let (x, y) = (it.x + dx, it.y - base + dy);
        it.to_x = x;
        it.to_y = page * dest.rows + y;
        it.state = if x < 0 || y < 0 || x + it.w > dest.cols || y + it.h > dest.rows {
            ITEM_OUTSIDE
        } else if dest.is_bag && it.flags & GROUP_FLAG_BAG != 0 {
            ITEM_BAG
        } else {
            ITEM_LANDS
        };
    }
    // An item that stays keeps its cells, which may stop another of the group: repeat until nothing changes.
    loop {
        let mut changed = false;
        for i in 0..items.len() {
            let it = items[i];
            if it.state != ITEM_LANDS {
                continue;
            }
            let taken = dest.rects.iter().any(|r| {
                rects_overlap(it.to_x, it.to_y, it.w, it.h, r.x, r.y, r.w, r.h)
                    && !(same && items.iter().any(|m| m.oid == r.oid && m.state == ITEM_LANDS))
            });
            if taken {
                items[i].state = ITEM_TAKEN;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    items.iter().filter(|it| it.state == ITEM_LANDS).count() as i32
}

/// The queue that moves a placed group: one move in flight, the next only once the server has answered it and the pace
/// allows.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct GroupRun {
    pub running: u8,
    /// Each item goes by way of the backpack.
    pub hop: u8,
    /// Which of its moves the current item is at (`LEG_*`).
    pub leg: u8,
    pub halted: u8,
    /// The item in flight, -1 for none.
    pub current: i32,
    pub moved: i32,
    /// `NOTE_*` bits, about the item that was current before the step.
    pub note: u8,
    /// The rest after the server's answer is counted in `next_at_ms`.
    pub rested: u8,
    pub _pad: [u8; 2],
    pub sent_at_ms: i64,
    pub next_at_ms: i64,
}

fn find(rects: &[InvRect], oid: u32) -> Option<&InvRect> {
    rects.iter().find(|r| r.oid == oid)
}

impl GroupRun {
    /// Queue the items that land. `hop`: they come out of a bag of the backpack and go into a placeable, which the server
    /// refuses in one move (`CNWSCreature::AIActionRepositoryMove` takes into a placeable only what the player holds
    /// directly), so each is put down in the backpack on the way.
    pub fn start(&mut self, hop: bool) {
        *self = GroupRun { running: 1, hop: hop as u8, current: -1, ..GroupRun::default() };
    }

    /// Send no further item. One on its way through the backpack goes back to its bag, so the run ends a few steps later.
    pub fn halt(&mut self, items: &mut [GroupItem]) {
        self.halted = 1;
        for it in items.iter_mut().filter(|it| it.state == ITEM_LANDS) {
            it.state = ITEM_HALTED;
        }
    }

    fn sent(&mut self, leg: u8, now_ms: i64, pace_ms: i64) {
        self.leg = leg;
        self.sent_at_ms = now_ms;
        self.next_at_ms = now_ms.saturating_add(pace_ms.max(0));
        self.rested = 0;
    }

    /// The item in flight ended as `state`; false when the server never answered.
    fn finish(&mut self, it: &mut GroupItem, state: u8) -> bool {
        it.state = state;
        self.current = -1;
        self.leg = LEG_LAST;
        if state == ITEM_MOVED {
            self.moved += 1;
            self.note |= NOTE_ENTERED | if self.hop == 0 { NOTE_LEFT } else { 0 };
        }
        state != ITEM_SILENT
    }

    /// How the move in flight ended, None while the server has not finished it.
    fn settled(&self, it: &GroupItem, src: &GridView, dst: &GridView, same: bool, answer: u8, now_ms: i64) -> Option<u8> {
        let shown = if dst.seen { find(dst.rects, it.oid) } else { None };
        if shown.is_some_and(|r| r.x == it.to_x && r.y == it.to_y) {
            return Some(ITEM_MOVED);
        }
        if answer == ANSWER_REFUSED {
            return Some(ITEM_REFUSED);
        }
        let waited = now_ms.saturating_sub(self.sent_at_ms);
        let left = !same && self.hop == 0 && src.seen && find(src.rects, it.oid).is_none();
        let confirmed = answer == ANSWER_MOVED;
        if !dst.seen && (confirmed || left) {
            return Some(ITEM_MOVED);
        }
        if confirmed && !same && (shown.is_some() || waited >= MOVE_SHOW_MS) {
            return Some(ITEM_MOVED);
        }
        if waited < MOVE_WAIT_MS {
            return None;
        }
        Some(if confirmed || left { ITEM_MOVED } else { ITEM_SILENT })
    }

    /// Move the current item on by a leg. None once nothing of it is under way.
    #[allow(clippy::too_many_arguments)]
    fn step_current(
        &mut self,
        items: &mut [GroupItem],
        i: usize,
        src: &GridView,
        dst: &GridView,
        same: bool,
        answer: u8,
        now_ms: i64,
        pace_ms: i64,
    ) -> Option<(u8, i32)> {
        const WAIT: Option<(u8, i32)> = Some((STEP_WAIT, -1));
        let late = now_ms.saturating_sub(self.sent_at_ms) >= MOVE_WAIT_MS;
        let ended = match self.leg {
            LEG_OUT => match answer {
                ANSWER_MOVED => {
                    self.leg = LEG_ON;
                    self.note = NOTE_LEFT;
                    return WAIT;
                }
                ANSWER_REFUSED => ITEM_NO_ROOM,
                _ if late => ITEM_SILENT,
                _ => return WAIT,
            },
            LEG_ON => {
                let it = items[i];
                if self.halted != 0 {
                    items[i].state = ITEM_HALTED;
                    self.leg = LEG_RETURN;
                } else if !fits_grid(dst.rects, it.to_x, it.to_y, it.w, it.h, INVALID_OID, dst.cols, dst.rows, dst.pages) {
                    items[i].state = ITEM_TAKEN;
                    self.leg = LEG_RETURN;
                } else if now_ms >= self.next_at_ms {
                    self.sent(LEG_LAST, now_ms, pace_ms);
                    return Some((STEP_SEND, i as i32));
                }
                return WAIT;
            }
            LEG_RETURN => {
                if now_ms < self.next_at_ms {
                    return WAIT;
                }
                self.sent(LEG_BACK, now_ms, pace_ms);
                return Some((STEP_BACK, i as i32));
            }
            LEG_BACK => {
                if answer == ANSWER_NONE && !late {
                    return WAIT;
                }
                self.note = match answer {
                    ANSWER_MOVED => NOTE_BACK,
                    ANSWER_NONE => NOTE_UNSURE,
                    _ => 0,
                };
                items[i].state
            }
            _ => match self.settled(&items[i], src, dst, same, answer, now_ms) {
                Some(ITEM_REFUSED) if self.hop != 0 => {
                    items[i].state = ITEM_REFUSED;
                    self.leg = LEG_RETURN;
                    return WAIT;
                }
                Some(state) => state,
                None => return WAIT,
            },
        };
        if self.finish(&mut items[i], ended) {
            return None;
        }
        self.note = NOTE_UNSURE;
        self.running = 0;
        Some((STEP_STOPPED, -1))
    }

    /// Advance once a frame. [`STEP_SEND`] asks for `items[index]` to be moved to its `to_x` / `to_y`: never a cell the
    /// destination shows as taken. `answer` is the server's to the move in flight.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        items: &mut [GroupItem],
        src: &GridView,
        dst: &GridView,
        same: bool,
        answer: u8,
        now_ms: i64,
        pace_ms: i64,
    ) -> (u8, i32) {
        self.note = 0;
        if self.running == 0 {
            return (STEP_WAIT, -1);
        }
        if self.current >= 0 && (self.current as usize) < items.len() {
            if answer != ANSWER_NONE {
                rest(&mut self.rested, &mut self.next_at_ms, self.sent_at_ms, now_ms, pace_ms);
            }
            if let Some(asked) = self.step_current(items, self.current as usize, src, dst, same, answer, now_ms, pace_ms) {
                return asked;
            }
            rest(&mut self.rested, &mut self.next_at_ms, self.sent_at_ms, now_ms, pace_ms);
        }
        if now_ms < self.next_at_ms {
            return (STEP_WAIT, -1);
        }
        for i in 0..items.len() {
            let it = items[i];
            if it.state != ITEM_LANDS {
                continue;
            }
            if src.seen && find(src.rects, it.oid).is_none() {
                items[i].state = ITEM_GONE;
                continue;
            }
            if same && find(dst.rects, it.oid).is_some_and(|r| (r.x, r.y) == (it.to_x, it.to_y)) {
                items[i].state = ITEM_MOVED;
                self.moved += 1;
                continue;
            }
            let ignore = if same { it.oid } else { INVALID_OID };
            if !fits_grid(dst.rects, it.to_x, it.to_y, it.w, it.h, ignore, dst.cols, dst.rows, dst.pages) {
                continue;
            }
            items[i].state = ITEM_SENT;
            self.current = i as i32;
            let (leg, asked) = if self.hop != 0 { (LEG_OUT, STEP_LIFT) } else { (LEG_LAST, STEP_SEND) };
            self.sent(leg, now_ms, pace_ms);
            return (asked, i as i32);
        }
        for it in items.iter_mut().filter(|it| it.state == ITEM_LANDS) {
            it.state = ITEM_TAKEN;
        }
        self.running = 0;
        (STEP_DONE, -1)
    }
}

/// The server's answer to a `RepositoryMove` in an inbound frame, and the item it is about. The frame is `CNWMessage`'s:
/// `'P'`, major, minor, a little-endian `u32` end offset of the byte stream, then that stream, whose value is the object id
/// (`SendServerToPlayerInventory_RepositoryMove` / `_RepositoryMoveCancel`), then the bit fragments. In single player the
/// stream has type tags before the id ([`MSG_SP_TAGS`]) and after it.
pub fn classify_move_answer(bytes: &[u8]) -> (u8, u32) {
    const NONE: (u8, u32) = (ANSWER_NONE, INVALID_OID);
    if bytes.len() < MSG_BYTE_STREAM_START + 4 || bytes[0] != MSG_FRAME_MARKER || bytes[1] != MSG_MAJOR_INVENTORY {
        return NONE;
    }
    let answer = match bytes[2] {
        MSG_INV_REPOSITORY_MOVE => ANSWER_MOVED,
        MSG_INV_REPOSITORY_MOVE_CANCEL => ANSWER_REFUSED,
        _ => return NONE,
    };
    let end = u32::from_le_bytes([bytes[3], bytes[4], bytes[5], bytes[6]]) as usize;
    let tagged = bytes[MSG_BYTE_STREAM_START..].starts_with(&MSG_SP_TAGS) && end > MSG_BYTE_STREAM_START + 4;
    let at = MSG_BYTE_STREAM_START + if tagged { MSG_SP_TAGS.len() } else { 0 };
    if end < at + 4 || end > bytes.len() || (!tagged && end != at + 4) {
        return NONE;
    }
    (answer, u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rng(u64);
    impl Rng {
        fn below(&mut self, n: i32) -> i32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 33) as i32 % n.max(1)
        }
    }

    const BAG: (i32, i32) = (7, 5);
    const PACK: (i32, i32) = (10, 6);

    fn rect(oid: u32, x: i32, y: i32, w: i32, h: i32) -> InvRect {
        InvRect { oid, x, y, w, h }
    }

    fn view(rects: &[InvRect], (cols, rows): (i32, i32), pages: i32) -> GridView<'_> {
        GridView { rects, cols, rows, pages, seen: true, is_bag: false }
    }

    fn group(rects: &[InvRect], rows: i32, page: i32) -> Vec<GroupItem> {
        rects
            .iter()
            .filter(|r| r.y / rows == page)
            .map(|r| GroupItem { oid: r.oid, x: r.x, y: r.y, w: r.w, h: r.h, ..GroupItem::default() })
            .collect()
    }

    fn whole((cols, rows): (i32, i32), page: i32) -> GroupHold {
        GroupHold { from_page: page, from_cols: cols, from_rows: rows, whole_page: 1, ..GroupHold::default() }
    }

    fn cells(items: &[GroupItem]) -> Vec<(u32, i32, i32, u8)> {
        items.iter().map(|i| (i.oid, i.to_x, i.to_y, i.state)).collect()
    }

    /// Scatter up to `n` items over `pages` pages without overlap.
    fn scatter(rng: &mut Rng, first_oid: u32, n: i32, (cols, rows): (i32, i32), pages: i32) -> Vec<InvRect> {
        let mut out: Vec<InvRect> = Vec::new();
        for k in 0..n {
            let (w, h) = (1 + rng.below(3), 1 + rng.below(4));
            let (x, y) = (rng.below(cols - w + 1), rng.below(pages) * rows + rng.below(rows - h + 1));
            if fits_grid(&out, x, y, w, h, INVALID_OID, cols, rows, pages) {
                out.push(rect(first_oid + k as u32, x, y, w, h));
            }
        }
        out
    }

    #[test]
    fn a_page_keeps_every_cell_between_grids_of_one_size() {
        // Page 2 of a chest, held over any cell of an empty bag.
        let src = [rect(1, 0, 5, 2, 3), rect(2, 6, 9, 1, 1), rect(3, 3, 6, 1, 4)];
        for over in [None, Some((0, 0)), Some((6, 4)), Some((3, 2))] {
            let mut g = group(&src, 5, 1);
            let n = place_group(&mut g, &whole(BAG, 1), over, &view(&[], BAG, 1), 0, false);
            assert_eq!(n, 3);
            assert_eq!(cells(&g), [(1, 0, 0, ITEM_LANDS), (2, 6, 4, ITEM_LANDS), (3, 3, 1, ITEM_LANDS)]);
        }
    }

    #[test]
    fn a_bag_page_slides_over_the_wider_backpack_page() {
        let src = [rect(1, 0, 0, 1, 1), rect(2, 6, 4, 1, 1)];
        let hold = GroupHold { grab_x: 3, grab_y: 2, ..whole(BAG, 0) };
        let mut g = group(&src, 5, 0);
        // Over the page's far corner: the bag's page ends where the backpack's does.
        place_group(&mut g, &hold, Some((9, 5)), &view(&[], PACK, 6), 2, false);
        assert_eq!(cells(&g), [(1, 3, 13, ITEM_LANDS), (2, 9, 17, ITEM_LANDS)]);
        // Two cells in from its near corner by the grabbed cell: shifted by one, as the pointer is.
        place_group(&mut g, &hold, Some((4, 2)), &view(&[], PACK, 6), 0, false);
        assert_eq!(cells(&g), [(1, 1, 0, ITEM_LANDS), (2, 7, 4, ITEM_LANDS)]);
    }

    #[test]
    fn a_backpack_page_into_a_bag_uses_the_items_own_span() {
        // Items over columns 3..10 and rows 1..6: exactly a bag's page, so all of them go in, shifted.
        let src = [rect(1, 3, 1, 2, 2), rect(2, 9, 5, 1, 1)];
        let mut g = group(&src, 6, 0);
        assert_eq!(place_group(&mut g, &whole(PACK, 0), None, &view(&[], BAG, 1), 0, false), 2);
        assert_eq!(cells(&g), [(1, 0, 0, ITEM_LANDS), (2, 6, 4, ITEM_LANDS)]);
        // Wider than the bag: what hangs over the edge stays, and the pointer chooses which side that is.
        let src = [rect(1, 0, 0, 1, 1), rect(2, 9, 0, 1, 1)];
        let mut g = group(&src, 6, 0);
        let hold = GroupHold { grab_x: 5, ..whole(PACK, 0) };
        assert_eq!(place_group(&mut g, &hold, Some((6, 0)), &view(&[], BAG, 1), 0, false), 1);
        assert_eq!(cells(&g), [(1, 0, 0, ITEM_LANDS), (2, 9, 0, ITEM_OUTSIDE)]);
        assert_eq!(place_group(&mut g, &hold, Some((0, 0)), &view(&[], BAG, 1), 0, false), 1);
        assert_eq!(cells(&g), [(1, -3, 0, ITEM_OUTSIDE), (2, 6, 0, ITEM_LANDS)]);
    }

    #[test]
    fn what_lands_on_a_taken_cell_stays_and_a_bag_stays_out_of_a_bag() {
        let src = [rect(1, 0, 0, 2, 2), rect(2, 2, 0, 1, 1), rect(3, 5, 0, 1, 1)];
        let dst = [rect(9, 1, 1, 1, 1)];
        let mut g = group(&src, 5, 0);
        g[2].flags = GROUP_FLAG_BAG;
        let bag = GridView { is_bag: true, ..view(&dst, BAG, 1) };
        assert_eq!(place_group(&mut g, &whole(BAG, 0), None, &bag, 0, false), 1);
        assert_eq!(cells(&g), [(1, 0, 0, ITEM_TAKEN), (2, 2, 0, ITEM_LANDS), (3, 5, 0, ITEM_BAG)]);
        assert_eq!(place_group(&mut g, &whole(BAG, 0), None, &view(&dst, BAG, 1), 0, false), 2, "a chest takes the bag");
    }

    #[test]
    fn a_group_shifted_within_its_page_makes_room_for_itself_unless_one_stays() {
        // Three in a row, one cell to the right.
        let row = [rect(1, 0, 0, 1, 1), rect(2, 1, 0, 1, 1), rect(3, 2, 0, 1, 1)];
        let hold = GroupHold { from_cols: 10, from_rows: 6, ..GroupHold::default() };
        let mut g = group(&row, 6, 0);
        assert_eq!(place_group(&mut g, &hold, Some((1, 0)), &view(&row, PACK, 6), 0, true), 3);
        // Something past the last one: it stays, so the one behind it does, and so on.
        let blocked = [row[0], row[1], row[2], rect(9, 3, 0, 1, 1)];
        assert_eq!(place_group(&mut g, &hold, Some((1, 0)), &view(&blocked, PACK, 6), 0, true), 0);
        assert!(g.iter().all(|i| i.state == ITEM_TAKEN));
    }

    /// The server's side of a run: a move goes to its cell when that is free, else to the first free one, else fails.
    #[derive(Default)]
    struct Server {
        src: Vec<InvRect>,
        dst: Vec<InvRect>,
        dst_size: (i32, i32),
        same: bool,
        strayed: i32,
        cursed: Vec<u32>,
        deaf: bool,
        hop: bool,
        /// Items in the backpack on their way through, and how many it has room for.
        pack: Vec<u32>,
        pack_room: usize,
        /// Halt the run at this send.
        halt_at: usize,
    }

    impl Server {
        fn act(&mut self, asked: u8, it: &GroupItem) -> u8 {
            if self.deaf {
                return ANSWER_NONE;
            }
            if asked == STEP_LIFT {
                if self.pack.len() >= self.pack_room {
                    return ANSWER_REFUSED;
                }
                self.src.retain(|r| r.oid != it.oid);
                self.pack.push(it.oid);
                return ANSWER_MOVED;
            }
            if self.hop {
                assert_eq!(self.pack, [it.oid], "only what the backpack holds goes on");
            }
            if asked == STEP_BACK {
                self.pack.clear();
                self.src.push(rect(it.oid, it.x, it.y, it.w, it.h));
                return ANSWER_MOVED;
            }
            if self.cursed.contains(&it.oid) {
                return ANSWER_REFUSED;
            }
            let (cols, rows) = self.dst_size;
            let ignore = if self.same { it.oid } else { INVALID_OID };
            if !fits_grid(&self.dst, it.to_x, it.to_y, it.w, it.h, ignore, cols, rows, 6) {
                self.strayed += 1;
                return ANSWER_REFUSED;
            }
            if self.same {
                let r = self.dst.iter_mut().find(|r| r.oid == it.oid).unwrap();
                (r.x, r.y) = (it.to_x, it.to_y);
            } else {
                self.src.retain(|r| r.oid != it.oid);
                self.pack.clear();
                self.dst.push(rect(it.oid, it.to_x, it.to_y, it.w, it.h));
            }
            ANSWER_MOVED
        }

        /// Run the queue at 60 frames a second against a server that takes `lag` frames; returns the run, the last step
        /// and the times of its sends.
        fn run(&mut self, items: &mut [GroupItem], lag: i64, pace: i64, dst_seen: bool) -> (GroupRun, u8, Vec<i64>) {
            let mut run = GroupRun::default();
            run.start(self.hop);
            let (mut due, mut answer, mut sends) = (None, ANSWER_NONE, Vec::new());
            // What the notes alone say each side holds.
            let (mut src_book, mut dst_book) = (oids(&self.src), oids(&self.dst));
            for frame in 0..60_000i64 {
                if let Some((at, asked, i)) = due
                    && frame >= at
                {
                    due = None;
                    answer = self.act(asked, &items[i]);
                }
                let src = if self.same { &self.dst } else { &self.src };
                let from = if self.same { self.dst_size } else { BAG };
                let dst = GridView { seen: dst_seen, ..view(&self.dst, self.dst_size, 6) };
                let now = frame * 16;
                let was = run.current;
                let step = run.step(items, &view(src, from, 6), &dst, self.same, answer, now, pace);
                assert!(was >= 0 || run.note == 0);
                if run.note & NOTE_LEFT != 0 {
                    src_book.retain(|&oid| oid != items[was as usize].oid);
                }
                if run.note & NOTE_BACK != 0 {
                    src_book.push(items[was as usize].oid);
                }
                if run.note & NOTE_ENTERED != 0 {
                    dst_book.push(items[was as usize].oid);
                }
                assert_eq!(run.note & NOTE_UNSURE != 0, step.0 == STEP_STOPPED);
                match step {
                    (asked @ (STEP_SEND | STEP_LIFT | STEP_BACK), i) => {
                        assert!(due.is_none(), "one move in flight");
                        due = Some((frame + lag, asked, i as usize));
                        answer = ANSWER_NONE;
                        sends.push(now);
                        if sends.len() == self.halt_at {
                            run.halt(items);
                        }
                    }
                    (STEP_WAIT, _) => {}
                    (end, _) => {
                        if !self.same && !self.deaf {
                            src_book.sort_unstable();
                            dst_book.sort_unstable();
                            assert_eq!((src_book, dst_book), (oids(&self.src), oids(&self.dst)), "the notes tell where everything is");
                        }
                        return (run, end, sends);
                    }
                }
            }
            panic!("the queue never ended");
        }
    }

    #[test]
    fn a_group_put_down_where_it_stands_asks_for_nothing() {
        let pack = [rect(1, 0, 0, 1, 1), rect(2, 4, 3, 2, 2)];
        let mut g = group(&pack, 6, 0);
        let hold = GroupHold { from_cols: 10, from_rows: 6, ..GroupHold::default() };
        assert_eq!(place_group(&mut g, &hold, Some((0, 0)), &view(&pack, PACK, 6), 0, true), 2);
        let mut server = Server { dst: pack.to_vec(), dst_size: PACK, same: true, ..Server::default() };
        let (run, end, sends) = server.run(&mut g, 3, 500, true);
        assert_eq!((end, run.moved, sends), (STEP_DONE, 2, vec![]));
    }

    #[test]
    fn a_run_does_what_the_preview_showed_for_any_layout() {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let (mut landed, mut stayed) = (0, 0);
        for round in 0..400 {
            let same = round % 3 == 0;
            let (from, to) = if same { (PACK, PACK) } else { (BAG, if round % 2 == 0 { PACK } else { BAG }) };
            let src = scatter(&mut rng, 1, 24, from, 2);
            let page = rng.below(2);
            let mut g = group(&src, from.1, page);
            if rng.below(2) == 0 {
                g.truncate(1 + rng.below(6) as usize);
            }
            let dst = if same { src.clone() } else { scatter(&mut rng, 500, 8, to, 2) };
            let hold = GroupHold { from_page: page, from_cols: from.0, from_rows: from.1, grab_x: rng.below(from.0), grab_y: rng.below(from.1), whole_page: rng.below(2) as u8, ..GroupHold::default() };
            let over = Some((rng.below(to.0), rng.below(to.1)));
            let lands = place_group(&mut g, &hold, over, &view(&dst, to, 2), rng.below(2), same);
            let shown = cells(&g);
            let mut server = Server { src, dst: dst.clone(), dst_size: to, same, ..Server::default() };
            let lag = 1 + rng.below(20) as i64;
            let (run, end, sends) = server.run(&mut g, lag, 500, true);
            assert_eq!((end, run.moved, server.strayed), (STEP_DONE, lands, 0), "round {round}");
            assert!(sends.windows(2).all(|w| w[1] - w[0] >= 500.max(3 * 16 * lag)), "it rests twice as long as the server took");
            for (oid, x, y, state) in shown {
                let now = server.dst.iter().find(|r| r.oid == oid).map(|r| (r.x, r.y));
                match state {
                    ITEM_LANDS => assert_eq!(now, Some((x, y)), "round {round}: lands where shown"),
                    _ if same => assert_eq!(now, dst.iter().find(|r| r.oid == oid).map(|r| (r.x, r.y)), "stays put"),
                    _ => assert!(now.is_none() && server.src.iter().any(|r| r.oid == oid), "stays behind"),
                }
            }
            landed += lands;
            stayed += g.len() as i32 - lands;
        }
        assert!(landed > 400 && stayed > 200, "both outcomes were exercised: {landed} / {stayed}");
    }

    #[test]
    fn a_refused_item_is_passed_over_and_a_deaf_server_ends_the_run() {
        let src: Vec<InvRect> = (0..5).map(|k| rect(1 + k, k as i32, 0, 1, 1)).collect();
        let mut g = group(&src, 5, 0);
        place_group(&mut g, &whole(BAG, 0), None, &view(&[], BAG, 1), 0, false);
        let mut server = Server { src: src.clone(), dst_size: BAG, cursed: vec![2, 4], ..Server::default() };
        let (run, end, sends) = server.run(&mut g, 3, 100, true);
        assert_eq!((end, run.moved, sends.len()), (STEP_DONE, 3, 5));
        assert_eq!((g[1].state, g[3].state), (ITEM_REFUSED, ITEM_REFUSED));
        assert!(sends[4] < 1_000, "a refusal is not waited out");

        let mut g = group(&src, 5, 0);
        place_group(&mut g, &whole(BAG, 0), None, &view(&[], BAG, 1), 0, false);
        let mut server = Server { src, dst_size: BAG, deaf: true, ..Server::default() };
        let (run, end, sends) = server.run(&mut g, 3, 100, true);
        assert_eq!((end, run.moved, sends.len()), (STEP_STOPPED, 0, 1), "one move is out, and no other is sent after it");
    }

    #[test]
    fn a_halt_sees_the_move_in_flight_through() {
        let src: Vec<InvRect> = (0..4).map(|k| rect(1 + k, k as i32, 0, 1, 1)).collect();
        let mut g = group(&src, 5, 0);
        place_group(&mut g, &whole(BAG, 0), None, &view(&[], BAG, 1), 0, false);
        let mut server = Server { src, dst_size: BAG, halt_at: 2, ..Server::default() };
        let (run, end, sends) = server.run(&mut g, 30, 0, false);
        assert_eq!((end, run.moved, sends.len()), (STEP_DONE, 2, 2));
        assert_eq!((g[2].state, server.dst.len()), (ITEM_HALTED, 2));
    }

    #[test]
    fn a_closed_bag_counts_a_move_once_the_server_or_the_source_says_so() {
        let src = [rect(1, 0, 0, 1, 1), rect(2, 1, 0, 1, 1)];
        let mut g = group(&src, 5, 0);
        let known = [rect(9, 1, 0, 1, 1)];
        let closed = GridView { seen: false, is_bag: true, ..view(&known, BAG, 1) };
        assert_eq!(place_group(&mut g, &whole(BAG, 0), None, &closed, 0, false), 1, "what the bag last held is in the way");
        let mut run = GroupRun::default();
        run.start(false);
        assert_eq!(run.step(&mut g, &view(&src, BAG, 1), &closed, false, ANSWER_NONE, 0, 0), (STEP_SEND, 0));
        assert_eq!(run.step(&mut g, &view(&src, BAG, 1), &closed, false, ANSWER_NONE, 16, 0).0, STEP_WAIT);
        assert_eq!(run.step(&mut g, &view(&src[1..], BAG, 1), &closed, false, ANSWER_NONE, 32, 0).0, STEP_DONE);
        assert_eq!((run.moved, g[0].state, g[1].state), (1, ITEM_MOVED, ITEM_TAKEN));
    }

    #[test]
    fn an_item_that_joined_a_stack_counts_as_moved() {
        // Confirmed, gone from the chest, never seen in the backpack: the server merged it.
        let src = [rect(1, 0, 0, 1, 1)];
        let mut g = group(&src, 5, 0);
        place_group(&mut g, &whole(BAG, 0), None, &view(&[], PACK, 6), 0, false);
        let mut run = GroupRun::default();
        run.start(false);
        assert_eq!(run.step(&mut g, &view(&src, BAG, 1), &view(&[], PACK, 6), false, ANSWER_NONE, 0, 500).0, STEP_SEND);
        assert_eq!(run.step(&mut g, &view(&[], BAG, 1), &view(&[], PACK, 6), false, ANSWER_MOVED, 100, 500).0, STEP_WAIT);
        assert_eq!(run.step(&mut g, &view(&[], BAG, 1), &view(&[], PACK, 6), false, ANSWER_MOVED, 1_000, 500).0, STEP_DONE);
        assert_eq!(run.moved, 1);
    }

    /// Three rings out of a closed bag into a chest, by way of a backpack with room for `room`.
    fn through(room: usize) -> (Server, Vec<GroupItem>) {
        let src: Vec<InvRect> = (0..3).map(|k| rect(1 + k, 2 * k as i32, 1, 1, 1)).collect();
        let mut g = group(&src, 5, 0);
        assert_eq!(place_group(&mut g, &whole(BAG, 0), None, &view(&[], BAG, 1), 0, false), 3);
        (Server { src, dst_size: BAG, hop: true, pack_room: room, ..Server::default() }, g)
    }

    fn oids(rects: &[InvRect]) -> Vec<u32> {
        let mut v: Vec<u32> = rects.iter().map(|r| r.oid).collect();
        v.sort_unstable();
        v
    }

    #[test]
    fn out_of_a_bag_into_a_chest_goes_by_way_of_the_backpack() {
        let (mut server, mut g) = through(1);
        let (run, end, sends) = server.run(&mut g, 2, 500, true);
        assert_eq!((end, run.moved, sends.len()), (STEP_DONE, 3, 6), "two moves an item");
        assert!(sends.windows(2).all(|w| w[1] - w[0] >= 500));
        assert_eq!(server.dst, [rect(1, 0, 1, 1, 1), rect(2, 2, 1, 1, 1), rect(3, 4, 1, 1, 1)]);
        assert!(server.src.is_empty() && server.pack.is_empty());

        let (mut server, mut g) = through(0);
        let (run, end, sends) = server.run(&mut g, 2, 0, true);
        assert_eq!((end, run.moved, sends.len()), (STEP_DONE, 0, 3));
        assert!(g.iter().all(|i| i.state == ITEM_NO_ROOM) && server.src.len() == 3, "a full backpack leaves them in the bag");
    }

    #[test]
    fn what_the_chest_refuses_or_a_halt_cuts_short_goes_back_into_its_bag() {
        let (mut server, mut g) = through(1);
        server.cursed = vec![2];
        let (run, end, _) = server.run(&mut g, 2, 0, true);
        assert_eq!((end, run.moved, g[1].state), (STEP_DONE, 2, ITEM_REFUSED));
        assert_eq!((oids(&server.dst), server.src.clone(), server.pack.len()), (vec![1, 3], vec![rect(2, 2, 1, 1, 1)], 0));

        // Halted as the second item is lifted out (the third send).
        let (mut server, mut g) = through(1);
        server.halt_at = 3;
        let (run, end, sends) = server.run(&mut g, 2, 0, true);
        assert_eq!((end, run.moved, sends.len()), (STEP_DONE, 1, 4), "one more move, back into the bag");
        assert_eq!((oids(&server.dst), oids(&server.src), server.pack.len()), (vec![1], vec![2, 3], 0));
    }

    #[test]
    fn the_answer_frames_name_their_item() {
        let frame = |minor: u8, end: u8, stream: &[u8]| {
            let mut v = vec![b'P', 0x0c, minor, end, 0, 0, 0];
            v.extend_from_slice(stream);
            v
        };
        let oid = [0x17, 0x01, 0x00, 0x80];
        assert_eq!(classify_move_answer(&frame(9, 11, &[&oid[..], &[0x60]].concat())), (ANSWER_MOVED, 0x8000_0117));
        assert_eq!(classify_move_answer(&frame(10, 11, &[&oid[..], &[0x60]].concat())), (ANSWER_REFUSED, 0x8000_0117));
        // Single player: the stream's tags before the id, the boolean's after it.
        assert_eq!(classify_move_answer(&frame(9, 15, &[&[3, 1], &oid[..], &[2, 1, 0x60]].concat())), (ANSWER_MOVED, 0x8000_0117));
        // An untagged id may begin with the tags' bytes.
        assert_eq!(classify_move_answer(&frame(9, 11, &[3, 1, 0, 0x80, 0x60])), (ANSWER_MOVED, 0x8000_0103));
        for bad in [frame(8, 11, &oid), frame(9, 11, &oid[..3]), frame(9, 10, &oid), frame(9, 40, &oid), vec![], b"P\x0c\x09".to_vec()] {
            assert_eq!(classify_move_answer(&bad), (ANSWER_NONE, INVALID_OID));
        }
        let mut long = frame(9, 11, &oid);
        long[4] = 1;
        assert_eq!(classify_move_answer(&long), (ANSWER_NONE, INVALID_OID), "an end past the frame");
    }
}
