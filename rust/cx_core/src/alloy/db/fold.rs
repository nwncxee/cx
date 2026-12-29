//! The frame's fold: what was marked in the scene database, objects first and then parts, becomes who sits in which draw seat,
//! what the object grid holds, and a list of what C# is to do about it, in order.
//!
//! An object's edge is what marks its parts, so the parts are walked after every object and see those marks. The list is handed over
//! in pieces ([`Fold::step`]); a quiet frame's is empty, and most frames' is one piece. What a line asks of C# reads the seat it names
//! as this walk left it, so the walk stops before it moves a seat that a line not yet done would read:
//! - [`Do::Unmade`] has C# make a recipe and come back with [`Fold::made`], which may take a seat;
//! - [`Do::Recast`] has it read which seats an object's parts are in.
//!
//! Every other line names its slot, and between two seatings of one slot stands the line of its release.

pub mod audit;
pub mod near;

use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

use super::box_grid::BoxGrid;
use super::scene_db::{
    DIRTY_CREATED, DIRTY_DESTROYED, DIRTY_MATERIAL, DIRTY_NONE, DIRTY_TEXTURE, DIRTY_TREE, DIRTY_VISIBLE, DIRTY_XFORM,
    clamp_part_range, feed_object_pass_mask, feed_part_deform_skip,
};
use super::seats::{Homes, OBJ_STATIC, Seated, Seats};

/// Parts waiting for their geometry that one frame asks for. Of more, each frame asks for the next so many, in turn.
pub const MAX_WAITING: usize = 1 << 14;

/// Entries that one frame looks at of the line for a seat, while seats are free, and of those who wait past the most that are asked for.
/// A dead one is looked at once, since it leaves with that, so dead ones hold the live ones behind them up by a frame for every so many.
/// An entry costs a few reads.
const LOOKED: usize = 1 << 14;

/// The two tables the fold walks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    Objects,
    Parts,
}

/// An object's columns the fold reads.
#[derive(Clone, Copy, Debug, Default)]
pub struct Object {
    pub scene: u32,
    pub first: i32,
    pub count: i32,
    pub flags: u16,
    pub sphere: [f32; 4],
}

/// The scene database, as the fold reads it. A row it asks about is one the table has.
pub trait Scene: Homes {
    /// The `k`th dirty row and its marks, None past the last.
    fn dirty(&self, of: Of, k: usize) -> Option<(usize, u32)>;
    fn lives(&self, of: Of, row: usize) -> bool;
    /// One past the highest row ever used.
    fn high(&self, of: Of) -> usize;
    fn mark(&mut self, of: Of, row: usize, bits: u32);
    /// How many marks the table has had, and how many it had with the last one of `row`.
    fn marks(&self, of: Of) -> i64;
    fn marked_at(&self, of: Of, row: usize) -> i64;
    fn take_dirty(&mut self, of: Of);
    fn object(&self, row: usize) -> Object;
    fn recipe_of(&self, part: usize) -> i32;
    /// The texture `part` draws with in place of its recipe's diffuse, 0 for none.
    fn own_diffuse(&self, part: usize) -> u32;
    /// Whether `id` names a live scene that is the world and no panel.
    fn is_world(&self, id: u32) -> bool;
}

/// What a line of the list asks for.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Do {
    #[default]
    Nothing = 0,
    /// Forget what stands in `slot`, which `row` left.
    Vacate = 1,
    /// Write what `slot` draws for `row`, by recipe `with`: a part that just sat down.
    Seat = 2,
    /// The same for a part that sat there and drew recipe `with`.
    Change = 3,
    /// Stage the record of `slot`; [`Line::how`] says what else is asked again first.
    Stage = 4,
    /// Part `row` died, or came to life: its light and emitter do too.
    Died = 5,
    Born = 6,
    /// Part `row` has no recipe. Make one and hand it back with the marks in `with`.
    Unmade = 7,
    /// Object `row` left scene `with`, or joined it.
    Left = 8,
    Joined = 9,
    /// The parts of an object from `row` on, `with` of them, cast otherwise now.
    Recast = 10,
}

/// [`Do::Stage`]: the slot's textures are resolved again; its object's material values are asked again.
pub const TEXTURES: u8 = 1;
pub const VALUES: u8 = 2;
/// [`Do::Stage`] of a part that waited, not of one that was marked.
const WAITED: u8 = 4;

/// One thing for C# to do.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub what: Do,
    pub how: u8,
    /// Of a still object: the shadows of the world are stale.
    pub still: u8,
    /// Written by C#: the part could not be staged yet.
    pub waits: u8,
    pub slot: i32,
    pub row: i32,
    pub with: i32,
}

/// What the last fold did and what the session's folds have met.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// Of the last frame.
    pub seated: i32,
    pub released: i32,
    pub rewritten: i32,
    pub still_last: i32,
    /// Of the session: rows freed and made again within a frame, part ranges past the table, parts that came to wait past
    /// [`MAX_WAITING`].
    pub recycled: i32,
    pub bad_ranges: i32,
    pub overflow: i32,
    /// Parts that wait now.
    pub waiting: i32,
    /// Parts that a frame to come asks for though nobody marks them: those that wait and those with no seat. Without any, and without
    /// a mark, there is nothing to call for.
    pub owed: i32,
    /// Static objects and their parts folded after their first frame, and the marks that did it.
    pub still_objects: i64,
    pub still_parts: i64,
    pub still_object_marks: u32,
    pub still_part_marks: u32,
}

/// Lines from which a piece is handed over. An object's own lines stay together, so a piece may run past it.
const PIECE: usize = 4096;

/// How a [`Fold::step`] goes on from the last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Go {
    /// A frame begins.
    Begin,
    /// One of a check's own scenes does, where no object need be in a world.
    Check,
    /// The next piece.
    On,
    /// The next piece, of a frame that broke off in the last: the scene was written since, over marks that were walked by then.
    Resume,
}

/// Where a frame's walk stands between two pieces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    Object(usize),
    Part(usize),
    /// Every mark is seen and taken; who waits is asked once more.
    Waiting,
}

/// Where an object's parts sat when they were last folded.
#[derive(Clone, Copy, Debug, Default)]
struct Filed {
    first: i32,
    count: i32,
    scene: u32,
    /// Is it in the grid by a sphere that has a size? One without is filed again each time it is marked: a still object that was
    /// filed before it was placed would else be in every query for good.
    placed: bool,
}

/// The session's state of the fold.
pub struct Fold {
    filed: Vec<Filed>,
    at: At,
    /// The marks of the table that is walked, when the last piece was handed over.
    seen: i64,
    /// Its rows that were walked and then marked again before a [`Go::Resume`], for the next frame.
    late: Vec<(usize, u32)>,
    lines: Vec<Line>,
    /// One of [`Self::lines`] reads seats when C# comes to it.
    reads: bool,
    /// The scene database is a check's own, and none of its objects need be in a world.
    check: bool,
    tally: Tally,
    still_now: i32,
    /// Parts that C# could not stage and that this frame asks for, `room` at most, in the order they came here; the first `again` of
    /// them were asked again already.
    waiting: Vec<i32>,
    again: usize,
    /// Those behind them. Nothing is done for one until its turn, and [`Self::take_turns`] says when that is.
    over: VecDeque<i32>,
    /// Is the part in one of the two?
    waits: Vec<bool>,
    room: usize,
    /// Parts that found the table full, in that order, each once. They are marked again as seats come free.
    unseated: Vec<i32>,
    stands: Vec<bool>,
    /// Those of them that this frame called, and whether a part is one whose turn is still to come. For each such a seat is kept from
    /// whoever came later.
    called: Vec<i32>,
    turn: Vec<bool>,
    kept: usize,
    /// Somebody stands in line since an earlier frame, whom no seat was free for: what comes free in this one is theirs in the next.
    behind: bool,
}

/// The three things a fold moves, as one call has them.
pub struct Tables<'a, S> {
    pub seats: &'a mut Seats,
    pub grid: &'a mut BoxGrid,
    pub db: &'a mut S,
}

/// The line that has C# forget what a part left, where it left something.
pub fn vacate(seats: &mut Seats, db: &mut impl Homes, part: usize) -> Option<Line> {
    let gone = seats.release(db, part)?;
    Some(Line { what: Do::Vacate, still: gone.still.into(), slot: gone.slot.number(), row: part as i32, ..Line::default() })
}

/// The slot `part` draws `recipe` in, and the line that has C# write it, where something is to be written. None when the table is full.
pub fn seat(seats: &mut Seats, db: &mut impl Homes, part: usize, recipe: i32) -> Option<(i32, Option<Line>)> {
    let line = |what, slot: super::seats::Slot, still: bool, with| {
        let l = Line { what, still: still.into(), slot: slot.number(), row: part as i32, with, ..Line::default() };
        Some((slot.number(), Some(l)))
    };
    match seats.seat(db, part, recipe) {
        Seated::Refused => None,
        Seated::Kept(slot) => Some((slot.number(), None)),
        Seated::Changed { slot, was, still } => line(Do::Change, slot, still, was),
        Seated::New { slot, still } => line(Do::Seat, slot, still, recipe),
    }
}

impl Fold {
    pub fn new(objects: usize, parts: usize, waiting: usize) -> Self {
        Self {
            filed: vec![Filed::default(); objects],
            at: At::Waiting,
            seen: 0,
            late: Vec::new(),
            lines: Vec::new(),
            reads: false,
            check: false,
            tally: Tally::default(),
            still_now: 0,
            waiting: Vec::with_capacity(waiting),
            again: 0,
            waits: vec![false; parts],
            room: waiting,
            over: VecDeque::new(),
            unseated: Vec::new(),
            stands: vec![false; parts],
            called: Vec::new(),
            turn: vec![false; parts],
            kept: 0,
            behind: false,
        }
    }

    pub fn tally(&self) -> &Tally {
        &self.tally
    }

    /// The tally starts again, but for who waits now.
    pub fn forget(&mut self) {
        self.tally = Tally { waiting: self.tally.waiting, owed: self.tally.owed, ..Tally::default() };
    }

    /// What the last piece asks for. C# writes [`Line::waits`] in place before it takes the next.
    pub fn lines(&mut self) -> &mut [Line] {
        &mut self.lines
    }

    /// Folds what was marked since the last frame, or goes on with it. True when it has to be called again after the lines are done;
    /// without it, it is only when one of them [waits](Line::waits).
    pub fn step(&mut self, t: &mut Tables<impl Scene>, go: Go) -> bool {
        let more = self.walk(t, go);
        self.owe();
        more
    }

    fn owe(&mut self) {
        self.tally.owed = (self.waiting.len() + self.over.len() + self.unseated.len()) as i32;
    }

    fn walk(&mut self, t: &mut Tables<impl Scene>, go: Go) -> bool {
        if go == Go::Resume {
            self.look_back(t);
        }
        if matches!(go, Go::Begin | Go::Check) {
            (self.tally.seated, self.tally.released, self.tally.rewritten) = (0, 0, 0);
            (self.at, self.check, self.again, self.reads) = (At::Object(0), go == Go::Check, 0, false);
            self.late.clear();
            self.lines.clear();
            if !self.over.is_empty() {
                self.take_turns(t);
            }
            self.call_in(t);
        }
        self.hear();
        self.lines.clear();
        self.reads = false;
        while let At::Object(k) = self.at {
            let Some((o, d)) = t.db.dirty(Of::Objects, k) else {
                self.take(t, Of::Objects);
                self.at = At::Part(0);
                break;
            };
            if self.lines.len() >= PIECE || self.reads && d & (DIRTY_DESTROYED | DIRTY_TREE) != 0 {
                self.seen = t.db.marks(Of::Objects);
                return true;
            }
            self.object(t, o, d);
            self.at = At::Object(k + 1);
        }
        while let At::Part(k) = self.at {
            let Some((p, d)) = t.db.dirty(Of::Parts, k) else {
                // who waits is asked by the seat that stands when all of this is done
                if self.reads && !self.waiting.is_empty() {
                    self.seen = t.db.marks(Of::Parts);
                    return true;
                }
                self.take(t, Of::Parts);
                self.tally.still_last = core::mem::take(&mut self.still_now);
                self.at = At::Waiting;
                break;
            };
            if self.lines.len() >= PIECE || self.reads && self.moves_a_seat(t, p, d) {
                self.seen = t.db.marks(Of::Parts);
                return true;
            }
            self.part(t, p, d);
            self.at = At::Part(k + 1);
        }
        self.ask_again(t)
    }

    /// Finds the rows that were marked again after they were walked. The table forgets a mark with all others when the walk is over, so
    /// they are marked once more then.
    fn look_back(&mut self, t: &Tables<impl Scene>) {
        let (of, walked) = match self.at {
            At::Object(k) => (Of::Objects, k),
            At::Part(k) => (Of::Parts, k),
            At::Waiting => return,
        };
        for (row, d) in (0..walked).map_while(|k| t.db.dirty(of, k)) {
            if t.db.marked_at(of, row) > self.seen {
                // one that came to life before the break was filed as new by then
                self.late.push((row, if d & DIRTY_DESTROYED != 0 { d } else { d & !DIRTY_CREATED | DIRTY_TREE }));
            }
        }
    }

    fn take(&mut self, t: &mut Tables<impl Scene>, of: Of) {
        t.db.take_dirty(of);
        for (row, d) in self.late.drain(..) {
            t.db.mark(of, row, d);
        }
    }

    /// Those who were asked for go behind those who were not, and the next so many are asked for in this frame. So a frame asks for no
    /// more of them than when none are too many, and each is asked for once in as many frames as they are times too many. One that has
    /// died leaves without a turn, [`LOOKED`] of them a frame.
    fn take_turns(&mut self, t: &Tables<impl Scene>) {
        self.over.extend(self.waiting.drain(..));
        for _ in 0..self.over.len().min(LOOKED) {
            if self.waiting.len() == self.room {
                break;
            }
            let Some(p) = self.over.pop_front() else { break };
            let part = p as usize;
            if t.db.lives(Of::Parts, part) && t.db.seat_of(part) >= 0 {
                self.waiting.push(p);
            } else {
                self.waits[part] = false;
            }
        }
    }

    /// Marks as many of those that stand in line as there are free seats. One that would take none -- it died, sits, lost its recipe or
    /// went to a panel -- leaves the line and uses none up. The seats are kept for them until their turn in the walk, which comes after
    /// that of the frame's own parts: those would else take them, and who was called would stand at the end of the line again.
    fn call_in(&mut self, t: &mut Tables<impl Scene>) {
        // a frame that was given up left turns that never came
        for p in self.called.drain(..) {
            self.turn[p as usize] = false;
        }
        self.kept = 0;
        let (mut room, mut seen) = (t.seats.room(), 0);
        while room > 0 && seen < LOOKED.min(self.unseated.len()) {
            let p = self.unseated[seen] as usize;
            seen += 1;
            self.stands[p] = false;
            if t.db.lives(Of::Parts, p) && t.db.seat_of(p) < 0 && t.db.recipe_of(p) >= 0 && (self.check || drawn(t.db, p)) {
                // a seat's columns and its textures are written as for a new one; its light was never gone
                t.db.mark(Of::Parts, p, DIRTY_TREE);
                self.called.push(p as i32);
                self.turn[p] = true;
                self.kept += 1;
                room -= 1;
            }
        }
        self.unseated.drain(..seen);
        self.behind = !self.unseated.is_empty();
    }

    /// A part with no recipe has been offered one: the rest of its fold, which is these lines.
    pub fn made(&mut self, t: &mut Tables<impl Scene>, part: usize, d: u32) -> [Line; 2] {
        let mut said = [Line::default(); 2];
        if part < self.waits.len() {
            let mut n = 0;
            self.draw(t, part, d, false, &mut |l| {
                said[n] = l;
                n += 1;
            });
            self.owe();
        }
        said
    }

    /// Takes the answers of the last piece.
    fn hear(&mut self) {
        for k in 0..self.lines.len() {
            let l = self.lines[k];
            let Some(p) = usize::try_from(l.row).ok().filter(|&p| p < self.waits.len()) else { continue };
            match l.what {
                Do::Stage if l.how & WAITED != 0 => self.waits[p] = l.waits != 0,
                Do::Stage | Do::Unmade if l.waits != 0 && !self.waits[p] => {
                    self.waits[p] = true;
                    if self.waiting.len() < self.room {
                        self.waiting.push(l.row);
                    } else {
                        self.tally.overflow = self.tally.overflow.wrapping_add(1);
                        self.over.push_back(l.row);
                    }
                }
                _ => {}
            }
        }
        let (mut k, mut kept) = (0, 0);
        self.waiting.retain(|&p| {
            let asked = k < self.again;
            k += 1;
            let stays = !asked || self.waits[p as usize];
            kept += usize::from(asked && stays);
            stays
        });
        self.again = kept;
        self.tally.waiting = (self.waiting.len() + self.over.len()) as i32;
    }

    /// Asks for everyone who waits and was not asked again this frame, those refused in it too. True when somebody was.
    fn ask_again(&mut self, t: &mut Tables<impl Scene>) -> bool {
        let (from, had) = (self.again, self.lines.len());
        let (lines, waits) = (&mut self.lines, &mut self.waits);
        let mut k = 0;
        self.waiting.retain(|&p| {
            k += 1;
            if k <= from {
                return true;
            }
            let part = p as usize;
            let slot = if t.db.lives(Of::Parts, part) { t.db.seat_of(part) } else { -1 };
            if slot >= 0 {
                lines.push(Line { what: Do::Stage, how: WAITED, slot, row: p, ..Line::default() });
            } else {
                waits[part] = false;
            }
            slot >= 0
        });
        self.again = self.waiting.len();
        self.tally.waiting = (self.waiting.len() + self.over.len()) as i32;
        self.lines.len() > had
    }

    /// How many of a range of parts the table has.
    fn within(&mut self, first: i32, count: i32) -> core::ops::Range<usize> {
        let r = clamp_part_range(first, count, self.waits.len() as i32);
        self.tally.bad_ranges = self.tally.bad_ranges.wrapping_add(i32::from(r.bad != 0));
        if r.count > 0 { first as usize..(first + r.count) as usize } else { 0..0 }
    }

    fn give_up(&mut self, t: &mut Tables<impl Scene>, part: usize) {
        if t.db.seat_of(part) >= 0 {
            self.lines.extend(vacate(t.seats, t.db, part));
            self.tally.released += 1;
        }
    }

    fn say(&mut self, what: Do, row: usize, with: i32) {
        self.reads |= matches!(what, Do::Unmade | Do::Recast);
        self.lines.push(Line { what, row: row as i32, with, ..Line::default() });
    }

    fn object(&mut self, t: &mut Tables<impl Scene>, o: usize, d: u32) {
        // A row freed and given out again within the frame has both marks in one entry. The old tenant goes first, over the parts it
        // was seated with: the columns are the new one's by now.
        if d & DIRTY_DESTROYED != 0 {
            let was = core::mem::take(&mut self.filed[o]);
            self.say(Do::Left, o, was.scene as i32);
            for p in self.within(was.first, was.count) {
                self.give_up(t, p);
                self.say(Do::Died, p, 0);
            }
            t.grid.remove(o as i32);
            // its scene is asked for once more when the row is used again without a mark of its making
            self.filed[o].scene = was.scene;
            if d & DIRTY_CREATED == 0 {
                return;
            }
            self.tally.recycled = self.tally.recycled.wrapping_add(1);
        }
        if !t.db.lives(Of::Objects, o) {
            return;
        }
        let now = t.db.object(o);
        let parts = self.within(now.first, now.count);
        let count = parts.len() as i32;
        let created = d & DIRTY_CREATED != 0;
        let was = self.filed[o];
        let changed = !created && was.scene != now.scene;
        if created {
            self.filed[o] = Filed { first: now.first, count, scene: now.scene, placed: false };
        } else if changed {
            self.say(Do::Left, o, was.scene as i32);
            self.filed[o].scene = now.scene;
        }
        if created || changed {
            self.say(Do::Joined, o, now.scene as i32);
        }
        let still = now.flags & OBJ_STATIC != 0;
        if d & (DIRTY_CREATED | DIRTY_XFORM) != 0 || !self.filed[o].placed {
            let [x, y, z, radius] = now.sphere;
            // a grid refuses only what is past its end, and counts it
            let _ = t.grid.file(o as i32, [x, y, z], radius, still);
            self.filed[o].placed = radius > 0.0;
        }
        if d & DIRTY_TREE != 0 {
            let old = self.filed[o];
            for p in self.within(old.first, old.count).filter(|p| !parts.contains(p)) {
                self.give_up(t, p);
            }
            (self.filed[o].first, self.filed[o].count) = (now.first, count);
        }
        // What is shown and what is posed is not passed on: a view asks for the one, and a pose marks the parts it moved.
        let mut pass = feed_object_pass_mask(d, still);
        // a world's parts have seats and a panel's none, whatever came with the change and whatever the other parts have
        if changed && !self.check {
            let world = t.db.is_world(now.scene);
            if parts.clone().any(|p| (t.db.seat_of(p) >= 0) != world) {
                pass |= DIRTY_TREE;
            }
        }
        if pass == DIRTY_NONE {
            if changed || d & DIRTY_VISIBLE != 0 {
                self.say(Do::Recast, now.first as usize, count);
            }
            return;
        }
        if still && pass & !DIRTY_CREATED != 0 {
            self.tally.still_objects += 1;
            self.tally.still_object_marks |= pass & !DIRTY_CREATED;
        }
        for p in parts {
            if t.db.lives(Of::Parts, p) {
                t.db.mark(Of::Parts, p, pass);
            }
        }
    }

    /// Would the fold of `p` give a slot up or take one?
    fn moves_a_seat(&self, t: &Tables<impl Scene>, p: usize, d: u32) -> bool {
        let slot = t.db.seat_of(p);
        if d & DIRTY_DESTROYED != 0 && slot >= 0 {
            return true;
        }
        let recipe = t.db.recipe_of(p);
        if !t.db.lives(Of::Parts, p) || recipe < 0 {
            return false;
        }
        if !self.check && !drawn(t.db, p) {
            return slot >= 0;
        }
        t.seats.held(t.db, p).is_none_or(|s| t.seats.recipe_at(s) != recipe)
    }

    fn part(&mut self, t: &mut Tables<impl Scene>, p: usize, d: u32) {
        // whatever becomes of it now, its turn is over and its seat no longer kept
        let called = self.kept != 0 && core::mem::take(&mut self.turn[p]);
        self.kept -= usize::from(called);
        if d & DIRTY_DESTROYED != 0 {
            self.give_up(t, p);
            self.say(Do::Died, p, 0);
            if d & DIRTY_CREATED == 0 {
                return;
            }
            self.tally.recycled = self.tally.recycled.wrapping_add(1);
        }
        if !t.db.lives(Of::Parts, p) {
            return;
        }
        let recipe = t.db.recipe_of(p);
        // a palette or a cloth's vertices alone move nothing that the record holds
        if feed_part_deform_skip(d, recipe, t.db.seat_of(p), self.waits[p]) {
            return;
        }
        let home = t.db.object_of(p);
        if d & !DIRTY_CREATED != 0 && home.lives && home.flags & OBJ_STATIC != 0 {
            self.tally.still_parts += 1;
            self.tally.still_part_marks |= d & !DIRTY_CREATED;
            self.still_now += 1;
        }
        if d & DIRTY_CREATED != 0 {
            self.say(Do::Born, p, 0);
        }
        if recipe < 0 {
            self.say(Do::Unmade, p, d as i32);
            return;
        }
        let mut lines = core::mem::take(&mut self.lines);
        self.draw(t, p, d, called, &mut |l| lines.push(l));
        self.lines = lines;
    }

    /// Seats `p` with the recipe it has and says that it is to be staged; without one, or in a panel, it is not drawn from a seat. Who
    /// was not `called` takes none that is kept for another.
    fn draw(&mut self, t: &mut Tables<impl Scene>, p: usize, d: u32, called: bool, say: &mut impl FnMut(Line)) {
        let recipe = t.db.recipe_of(p);
        if recipe < 0 || !self.check && !drawn(t.db, p) {
            if let Some(l) = vacate(t.seats, t.db, p) {
                say(l);
            }
            return;
        }
        let fresh = t.db.seat_of(p) < 0;
        let last = fresh && !called && (self.behind || self.kept != 0 && t.seats.room() <= self.kept);
        if last {
            t.seats.turn_away();
        }
        let Some((slot, line)) = (if last { None } else { seat(t.seats, t.db, p, recipe) }) else {
            if !core::mem::replace(&mut self.stands[p], true) {
                self.unseated.push(p as i32);
            }
            return;
        };
        if let Some(l) = line {
            say(l);
        }
        let mut how = 0;
        if d & (DIRTY_CREATED | DIRTY_TREE | DIRTY_TEXTURE | DIRTY_MATERIAL) != 0 {
            how |= TEXTURES;
        }
        if !fresh && d & DIRTY_MATERIAL != 0 {
            how |= VALUES;
        }
        *(if fresh { &mut self.tally.seated } else { &mut self.tally.rewritten }) += 1;
        say(Line { what: Do::Stage, how, slot, row: p as i32, ..Line::default() });
    }
}

/// Is the part one of a world's? A panel's is drawn by the panel, from the scene database itself.
fn drawn(db: &impl Scene, p: usize) -> bool {
    let home = db.object_of(p);
    home.lives && db.is_world(db.object(home.object).scene)
}

#[cfg(test)]
mod tests;
