//! The desk between the frame and the thread that moves the free fluids (`cx_core::alloy::sims::spill`): the frame leaves
//! orders and the time that passed, the thread leaves the floors it wants captured, the pages that changed and the parcels
//! in the air.
//!
//! **Threads:** every call is the frame's; `cx-spill` alone holds the [`Spill`]. It starts with the first pour, is detached,
//! and lives as long as the process. Where the OS gives none, the frame does its work. **Lock:** the desk's is held to hand
//! things over, never over a step.

use alloc::boxed::Box;
use alloc::vec::Vec;

use cx_core::alloy::sims::spill::blades::Blades;
use cx_core::alloy::sims::spill::drops::{Drop, radius};
use cx_core::alloy::sims::spill::field::{CELL, CELLS, PAGES_MAX, SHEET, SHEET_DEPTH, SheetAsk, Shown, Tri, steep};
use cx_core::alloy::sims::spill::prints::Step;
use cx_core::alloy::sims::spill::sources::{Does, Sources, Stand};
use cx_core::alloy::sims::spill::table::{self, FluidRow};
use cx_core::alloy::sims::spill::walls::Frame;
use cx_core::alloy::sims::spill::wounds::{self, Drew, Struck, Swing, Wounds};
use cx_core::alloy::sims::spill::{Ask, Spill};

use super::tex_workers;
use crate::platform::thread::{self, OsMutex, Wake};
use crate::runtime::log;

/// Parcels the renderer draws.
pub const DROPS_MAX: usize = 6144;
/// How often a fluid at rest is looked at, s: it only dries.
const REST: f32 = 0.25;
/// Steps of what nobody saw come that are taken before the desk is looked at again: about a frame's time of them.
const AHEAD: u32 = 12;

/// The thread's word on the parcels is this old at most when they are drawn where they are by now, s.
const LATE: f64 = 0.5;

/// A page's place in the world.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PageHead {
    pub slot: u32,
    /// 0 for a page that is gone.
    pub lies: u32,
    /// Least corner, m.
    pub x: f32,
    pub y: f32,
    /// The lowest and the highest surface in it.
    pub low: f32,
    pub high: f32,
    /// What x, y and the heights count from.
    pub frame: Frame,
}

/// A parcel in the air as it is drawn.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DropShown {
    pub at: [f32; 3],
    pub radius: f32,
    pub speed: [f32; 3],
    pub row: u32,
    /// How long a string it is drawn out to behind itself, m.
    pub long: f32,
    pub age: f32,
}

/// How a parcel is drawn: where its string has its head, the way it flies along that, m/s, and how long it is. One of a strand
/// reaches to the one ahead of it, up to as far as its amount holds, many times as long as it is thick; one on its own is
/// drawn out behind itself by the way it falls. A thick or a sticky fluid holds longer in both.
fn string(d: &Drop, rows: &[FluidRow]) -> ([f32; 3], [f32; 3], f32) {
    let Some(r) = rows.get(d.row as usize) else { return (d.at, d.speed, 0.0) };
    let sticks = r.viscosity + r.stickiness;
    let len = |v: [f32; 3]| cx_core::math::scalar::sqrt_f32(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]);
    if d.gap > 0.0 {
        let ahead = d.ahead();
        let far = len(ahead).max(1e-6);
        // some of its links give way in time, and what is left between them draws in
        let odd = (d.volume.to_bits().wrapping_mul(0x9E37_79B9) >> 16) as f32 / 65_536.0;
        let gives = (0.02 + 0.3 * odd) * (0.35 + 2.2 * sticks);
        let left = (1.0 - (d.age - gives) * 12.0).clamp(0.0, 1.0);
        if left > 0.0 {
            let long = far.min(6.0 * radius(d.volume) * (1.0 + 6.0 * sticks)) * left;
            // as fast as it would come by that way
            return ([0, 1, 2].map(|k| d.at[k] + ahead[k] * long / far), ahead.map(|v| v / d.gap), long);
        }
    }
    // it is drawn out slowly, and no farther than its amount holds
    (d.at, d.speed, (len(d.speed) * (0.006 + 0.05 * sticks).min(0.12 * d.age)).min(radius(d.volume) * (2.0 + 16.0 * sticks)))
}

type Cells = Box<[Shown; CELLS]>;

enum Order {
    Rows(Vec<FluidRow>),
    Pour(Ask, bool),
    Toss(Vec<Drop>),
    Step(Step),
    Forget(u32),
    Clear,
    /// Every page is told again, to a renderer that lost them.
    Again,
    Floor(u32, Vec<f32>, Vec<Tri>, Vec<u8>),
}

struct Fresh {
    head: PageHead,
    cells: Option<Cells>,
}

/// What lies on the desk.
pub struct DeskState {
    /// The module's rows, then the bloods of a hit.
    rows: Vec<FluidRow>,
    named: usize,
    sources: Sources,
    wounds: Wounds,
    blades: Blades,
    /// The swing the game is showing the hit of just now, and what the last one asked for drew.
    swing: Option<Swing>,
    drew: Option<Drew>,
    tossed: Vec<Drop>,
    orders: Vec<Order>,
    owed: f32,
    /// Seconds passed, and which of them `drops` are of.
    clock: f64,
    drops_at: f64,
    /// Counts the orders that take everything away: what the thread made before one is not shown after it.
    age: u32,
    busy: bool,
    lies: bool,
    asks: Vec<SheetAsk>,
    /// Steep triangles where the floor being captured is.
    walls: Vec<Tri>,
    fresh: [Option<Fresh>; PAGES_MAX],
    /// The slot the next page is looked for from, so that a busy one keeps no other waiting.
    turn: usize,
    spare: Vec<Cells>,
    drops: Vec<Drop>,
    started: bool,
    /// The fluids, when the frame has to move them itself.
    own: Option<Spill>,
}

static DESK: OsMutex<DeskState> = OsMutex::new(DeskState::new());
static WAKE: Wake = Wake::new();

/// What the thread takes off the desk at once.
struct Work {
    orders: Vec<Order>,
    dt: f32,
    clock: f64,
    age: u32,
}

impl DeskState {
    const fn new() -> Self {
        Self {
            rows: Vec::new(),
            named: 0,
            sources: Sources::new(),
            wounds: Wounds::new(),
            blades: Blades::new(),
            swing: None,
            drew: None,
            tossed: Vec::new(),
            orders: Vec::new(),
            owed: 0.0,
            clock: 0.0,
            drops_at: 0.0,
            age: 0,
            busy: false,
            lies: false,
            asks: Vec::new(),
            walls: Vec::new(),
            fresh: [const { None }; PAGES_MAX],
            turn: 0,
            spare: Vec::new(),
            drops: Vec::new(),
            started: false,
            own: None,
        }
    }

    /// Everything goes: orders not begun but for the table's rows, floors asked for and pages not taken yet.
    fn empty(&mut self) {
        self.age = self.age.wrapping_add(1);
        self.orders.retain(|o| matches!(o, Order::Rows(_)));
        self.asks.clear();
        self.walls.clear();
        self.drops.clear();
        self.wounds.clear();
        self.blades.clear();
        self.tossed.clear();
        for f in &mut self.fresh {
            self.spare.extend(f.take().and_then(|f| f.cells));
        }
        (self.owed, self.busy, self.lies) = (0.0, false, false);
    }

    fn next_page(&mut self) -> Option<Fresh> {
        let i = (0..PAGES_MAX).map(|i| (self.turn + i) % PAGES_MAX).find(|&i| self.fresh[i].is_some())?;
        self.turn = (i + 1) % PAGES_MAX;
        self.fresh[i].take()
    }

    /// Is there something to do now?
    fn due(&self) -> bool {
        !self.orders.is_empty() || self.owed > 0.0 && (self.busy || self.lies && self.owed >= REST)
    }

    fn take(&mut self) -> Option<Work> {
        self.due().then(|| Work { orders: core::mem::take(&mut self.orders), dt: core::mem::take(&mut self.owed), clock: self.clock, age: self.age })
    }

    /// Lays out what a turn made. Late for an order that took everything away, it is dropped.
    fn lay(&mut self, s: &mut Spill, age: u32, clock: f64, pages: &mut Vec<Fresh>) {
        if age != self.age {
            self.spare.extend(pages.drain(..).filter_map(|p| p.cells));
            return;
        }
        while let Some(a) = s.take_ask() {
            self.asks.push(a);
        }
        for p in pages.drain(..) {
            let slot = p.head.slot as usize;
            if let Some(old) = self.fresh.get_mut(slot).and_then(|f| f.replace(p)) {
                self.spare.extend(old.cells);
            }
        }
        self.drops.clear();
        self.drops.extend(s.flying().iter().take(DROPS_MAX));
        self.drops_at = clock - s.behind() as f64;
        (self.busy, self.lies) = (s.busy(), s.lies());
    }
}

/// Pages shown a turn at most, those that changed most first: as many as the renderer takes in a frame, so that making them
/// ready keeps the film from its next step no longer than that.
const SHOWN: usize = 12;

/// Which slots the renderer was told of, so that it is told when one goes, and those to show it next.
struct Told {
    slots: [bool; PAGES_MAX],
    due: Vec<usize>,
}

impl Told {
    const fn new() -> Self {
        Self { slots: [false; PAGES_MAX], due: Vec::new() }
    }
}

/// One turn over what lies on `desk`. False when there was nothing to do.
fn turn(desk: &OsMutex<DeskState>, s: &mut Spill, told: &mut Told, pages: &mut Vec<Fresh>) -> bool {
    let (work, mut spare) = {
        let mut d = desk.lock();
        let Some(w) = d.take() else { return false };
        (w, core::mem::take(&mut d.spare))
    };
    for o in work.orders {
        match o {
            Order::Rows(rows) => s.set_rows(rows),
            Order::Clear => s.clear(),
            Order::Again => s.again(),
            Order::Forget(id) => s.forget(id),
            Order::Toss(drops) => drops.into_iter().for_each(|d| s.toss(d)),
            Order::Step(step) => s.step(&step),
            Order::Floor(id, depth, walls, kinds) => _ = s.land_sheet(id, (!depth.is_empty()).then_some(&depth[..]), &walls, &kinds),
            Order::Pour(ask, false) => s.pour(&ask),
            Order::Pour(ask, true) => s.pour_unseen(&ask),
        }
    }
    s.advance(work.dt);
    for (slot, told) in told.slots.iter_mut().enumerate() {
        if *told && s.page_corner(slot).is_none() {
            *told = false;
            pages.push(Fresh { head: PageHead { slot: slot as u32, ..PageHead::default() }, cells: None });
        }
    }
    s.due(&mut told.due, SHOWN);
    for &slot in &told.due {
        let Some(([x, y], frame)) = s.page_corner(slot) else { continue };
        let mut cells = spare.pop().unwrap_or_else(blank);
        match s.show(slot, &mut cells) {
            Some([low, high]) => {
                told.slots[slot] = true;
                pages.push(Fresh { head: PageHead { slot: slot as u32, lies: 1, x, y, low, high, frame }, cells: Some(cells) });
            }
            None => spare.push(cells),
        }
    }
    let mut d = desk.lock();
    d.spare.append(&mut spare);
    d.lay(s, work.age, work.clock, pages);
    true
}

fn blank() -> Cells {
    // built on the heap: a page is larger than a thread's stack likes to carry around
    let v = alloc::vec![Shown::default(); CELLS].into_boxed_slice();
    v.try_into().unwrap_or_else(|_| unreachable!("a page has CELLS cells"))
}

fn main() {
    if tex_workers::cpus().is_some_and(|c| !c.take()) {
        log::global_always("Spills: the kernel refused to unpin the fluid thread -- it shares the pinned main thread's core");
    }
    thread::name_this(b"cx-spill\0");
    thread::prio_lower();
    let (mut s, mut told, mut pages) = (Spill::default(), Told::new(), Vec::new());
    loop {
        while turn(&DESK, &mut s, &mut told, &mut pages) || s.run_ahead(AHEAD) {}
        WAKE.wait(60_000);
    }
}

/// Starts the thread, once.
fn start() {
    {
        let mut d = DESK.lock();
        if core::mem::replace(&mut d.started, true) {
            return;
        }
    }
    WAKE.init();
    if !thread::spawn_detached(b"cx-spill\0", main) {
        log::global_always("Spills: the OS gave no thread for the fluids -- the frame moves them itself");
        DESK.lock().own = Some(Spill::default());
    }
}

/// Reads `cx_fluids.2da`: how many models it names. What lies there of an older table goes.
pub fn set_table(bytes: &[u8]) -> usize {
    let rows = table::parse(bytes);
    let named = rows.len();
    let rows = wounds::with_blood(rows);
    let mut d = DESK.lock();
    d.named = named;
    if rows == d.rows {
        return named;
    }
    d.empty();
    d.orders.push(Order::Rows(rows.clone()));
    d.sources.rename(&rows);
    d.rows = rows;
    named
}

pub fn row(i: usize) -> Option<FluidRow> {
    DESK.lock().rows.get(i).copied()
}

/// An object came up with `model`. False for a model that is no fluid.
pub fn mint(object: u32, model: &[u8]) -> bool {
    let d = &mut *DESK.lock();
    d.sources.mint(&d.rows, object, model)
}

/// An effect came up with `model`: true for the blood of a hit, which bleeds when `bleeds`.
pub fn hit(object: u32, model: &[u8], bleeds: bool) -> bool {
    let d = &mut *DESK.lock();
    if bleeds { d.wounds.mint(&d.rows, d.named, object, model, d.swing) } else { wounds::hit_of(model).is_some() }
}

/// The game shows a hit of `swing` from now on, until none.
pub fn swing(swing: Option<Swing>) {
    DESK.lock().swing = swing;
}

/// The next swing that drew blood, once: what it struck with is to be [`smear`]ed.
pub fn drew() -> Option<Swing> {
    let d = &mut *DESK.lock();
    d.drew = d.wounds.drew();
    d.drew.map(|w| w.by)
}

/// `weapon` struck the blow [`drew`] told of last.
pub fn smear(weapon: u32) {
    let d = &mut *DESK.lock();
    if let Some(w) = d.drew
        && let Some(row) = d.rows.get(w.row as usize)
    {
        d.blades.smear(weapon, row, w.liters);
    }
}

/// The `i`th weapon that carries blood, and its word for the renderer.
pub fn blade(i: usize) -> Option<(u32, u32)> {
    DESK.lock().blades.word(i)
}

/// The `i`th weapon was under water for `dt` seconds, or for ever.
pub fn wash(i: usize, dt: f32) {
    DESK.lock().blades.wash(i, dt);
}

/// The `i`th effect of a hit that has thrown nothing yet.
pub fn fresh(i: usize) -> Option<u32> {
    DESK.lock().wounds.fresh(i)
}

/// That effect stands in the world.
pub fn strike(object: u32, s: &Struck) {
    let d = &mut *DESK.lock();
    d.wounds.strike(object, s, &mut d.tossed);
}

/// The `i`th wound: whose, and on which part.
pub fn wound(i: usize) -> Option<(u32, i32)> {
    DESK.lock().wounds.open(i)
}

/// The `i`th wound's part is at `from`, or not to be seen.
pub fn bleed(i: usize, from: Option<[f32; 3]>, dt: f32) {
    let d = &mut *DESK.lock();
    d.wounds.bleed(i, from, dt, &mut d.tossed);
}

/// The creature is gone, or 0 for all of them: its wounds close.
pub fn staunch(body: u32) {
    let mut d = DESK.lock();
    if body == 0 { d.wounds.clear() } else { d.wounds.gone(body) }
}

/// A foot comes down, which matters where something lies.
pub fn step(s: Step) {
    let mut d = DESK.lock();
    if d.lies || d.busy {
        d.orders.push(Order::Step(s));
    }
}

/// A script set `name` on the object. False for a name that is no fluid's.
pub fn set(object: u32, name: &[u8], value: &[u8]) -> bool {
    DESK.lock().sources.set(object, name, value)
}

/// The object is gone; what it poured stays.
pub fn died(object: u32) {
    let mut d = DESK.lock();
    d.blades.gone(object);
    if let Some(name) = d.sources.died(object) {
        d.orders.push(Order::Forget(name));
    }
}

/// The `i`th object that is a fluid.
pub fn source(i: usize) -> Option<u32> {
    DESK.lock().sources.object(i)
}

/// The object stands in the world this frame, and pours when its time has come. False for one that is drawn as it is.
pub fn stand(object: u32, at: &Stand, dt: f32) -> bool {
    let (does, named) = {
        let mut d = DESK.lock();
        (d.sources.stand(object, at, dt), d.named)
    };
    if let Does::Pours(ask, settled) = does
        && (ask.row as usize) < named
    {
        start();
        DESK.lock().orders.push(Order::Pour(ask, settled));
    }
    does != Does::Draws
}

/// Everything lying and flying goes; `area` when the player came to another one.
pub fn clear(area: bool) {
    let mut d = DESK.lock();
    d.empty();
    d.sources.restart(area);
    d.orders.push(Order::Clear);
}

/// The renderer lost its pages.
pub fn again() {
    DESK.lock().orders.push(Order::Again);
}

/// The steep triangles of a mesh that stands where a floor is captured, for the next [`floor`]: `stride` floats a vertex,
/// its place first, moved by `world` (row vectors, as the scene keeps them).
pub fn wall(ask: &SheetAsk, verts: &[f32], stride: usize, index: &[u16], world: &[f32; 16]) {
    let vert = |i: u16| {
        let v = verts.get(i as usize * stride..)?.get(..3)?;
        Some(core::array::from_fn::<f32, 3, _>(|k| v[0] * world[k] + v[1] * world[4 + k] + v[2] * world[8 + k] + world[12 + k]))
    };
    let side = SHEET as f32 * CELL;
    let near = |t: &Tri| {
        let span = |k: usize| (t[0][k].min(t[1][k]).min(t[2][k]), t[0][k].max(t[1][k]).max(t[2][k]));
        let over = |k: usize, from: f32, to: f32| span(k).0 <= to && span(k).1 >= from;
        over(0, ask.x, ask.x + side) && over(1, ask.y, ask.y + side) && over(2, ask.top - SHEET_DEPTH, ask.top)
    };
    let mut d = DESK.lock();
    for i in index.chunks_exact(3) {
        let (Some(a), Some(b), Some(c)) = (vert(i[0]), vert(i[1]), vert(i[2])) else { continue };
        let t = [a, b, c];
        if steep(&t) && near(&t) {
            d.walls.push(t);
        }
    }
}

/// The capture asked for came back; empty for one that failed. Floors are captured one at a time. `kinds` as
/// `Field::land_sheet` takes them.
pub fn floor(id: u32, depth: &[f32], kinds: &[u8]) {
    let mut d = DESK.lock();
    let walls = core::mem::take(&mut d.walls);
    d.orders.push(Order::Floor(id, depth.to_vec(), walls, kinds.to_vec()));
}

/// `dt` seconds passed. True while anything moves or waits.
pub fn frame(dt: f32) -> bool {
    let tossed = {
        let mut d = DESK.lock();
        d.wounds.pass(dt);
        d.blades.pass(dt);
        d.clock += dt.max(0.0) as f64;
        core::mem::take(&mut d.tossed)
    };
    if !tossed.is_empty() {
        start();
        DESK.lock().orders.push(Order::Toss(tossed));
    }
    let (due, own, busy) = {
        let mut d = DESK.lock();
        d.sources.tick(dt);
        if d.started && (d.busy || d.lies || !d.orders.is_empty()) && dt > 0.0 {
            d.owed += dt.min(REST);
        }
        (d.started && d.due(), d.own.take(), d.busy)
    };
    match own {
        Some(mut s) => {
            // every slot counts as told: the renderer takes word of one it never had
            turn(&DESK, &mut s, &mut Told { slots: [true; PAGES_MAX], due: Vec::new() }, &mut Vec::new());
            s.run_ahead(AHEAD);
            DESK.lock().own = Some(s);
        }
        None if due => WAKE.post(),
        None => {}
    }
    busy
}

pub fn take_ask() -> Option<SheetAsk> {
    let mut d = DESK.lock();
    if d.asks.is_empty() { None } else { Some(d.asks.remove(0)) }
}

/// Hands the next changed page to `with`, its cells empty when it is gone. False when there is none.
pub fn take_page(with: impl FnOnce(&PageHead, &[Shown])) -> bool {
    let Some(p) = DESK.lock().next_page() else { return false };
    with(&p.head, p.cells.as_deref().map_or(&[], |c| &c[..]));
    DESK.lock().spare.extend(p.cells);
    true
}

/// Copies the parcels in the air, each where it is by now: how many. The thread is done with a frame's time only while the
/// next ones are drawn, sooner or later as the film gives it work, which a parcel must not show: it flies on by the same
/// steps, and what lies in its way hides it until the thread has it land.
pub fn drops(into: &mut [DropShown]) -> usize {
    shown(&DESK.lock(), into)
}

fn shown(desk: &DeskState, into: &mut [DropShown]) -> usize {
    let n = desk.drops.len().min(into.len());
    let since = (desk.clock - desk.drops_at).clamp(0.0, LATE) as f32;
    for (to, d) in into[..n].iter_mut().zip(&desk.drops) {
        let d = d.later(since);
        let (at, speed, long) = string(&d, &desk.rows);
        *to = DropShown { at, radius: radius(d.volume), speed, row: d.row as u32, long, age: d.age };
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(object: u32) -> Ask {
        Ask { object, row: 0, at: [1.0, 1.0, 0.0], faces: [1.0, 0.0], liters: None, impact: None, pour: None }
    }

    /// A desk with one row, its thread's part played by hand.
    struct Play {
        desk: OsMutex<DeskState>,
        s: Spill,
        told: Told,
    }

    impl Play {
        fn new() -> Self {
            let desk = OsMutex::new(DeskState::new());
            desk.lock().orders.push(Order::Rows(alloc::vec![FluidRow { dry: 2.0, ..FluidRow::default() }]));
            Self { desk, s: Spill::default(), told: Told::new() }
        }

        fn run(&mut self, frames: usize) {
            for _ in 0..frames {
                self.desk.lock().owed += 1.0 / 60.0;
                turn(&self.desk, &mut self.s, &mut self.told, &mut Vec::new());
                self.s.run_ahead(100);
                let mut d = self.desk.lock();
                for a in core::mem::take(&mut d.asks) {
                    d.orders.push(Order::Floor(a.id, alloc::vec![0.9; SHEET * SHEET], Vec::new(), Vec::new()));
                }
            }
        }

        fn fresh(&mut self) -> Vec<PageHead> {
            self.desk.lock().fresh.iter_mut().filter_map(Option::take).map(|f| f.head).collect()
        }
    }

    #[test]
    fn a_pour_becomes_pages_and_they_are_taken_back_when_it_is_dry() {
        let mut p = Play::new();
        p.desk.lock().orders.push(Order::Pour(ask(1), false));
        p.run(90);
        let heads = p.fresh();
        assert!(!heads.is_empty() && heads.iter().all(|h| h.lies == 1 && h.low <= h.high));
        p.run(1600);
        assert!(p.fresh().iter().any(|h| h.lies == 0), "a page that dried stays on the screen");
        assert!(!p.desk.lock().busy && !p.desk.lock().lies);
    }

    #[test]
    fn a_faster_and_a_thicker_drop_draws_a_longer_string() {
        let row = |viscosity, stickiness| FluidRow { viscosity, stickiness, ..FluidRow::default() };
        let rows = [row(0.0, 0.1), row(0.9, 0.9)];
        let of = |speed: f32, row: u8, age: f32| string(&Drop { speed: [0.0, 0.0, -speed], volume: 1e-6, row, age, ..Drop::NONE }, &rows).2;
        assert!(of(1.6, 0, 1.0) > 1.9 * of(0.8, 0, 1.0) && of(4.0, 1, 1.0) > 5.0 * of(4.0, 0, 1.0));
        assert!(of(20.0, 1, 5.0) < 0.3 && of(4.0, 1, 0.01) < 0.05 && of(4.0, 9, 1.0) == 0.0);
        // one of a strand reaches to the one ahead of it, whichever way that went off to
        let one = Drop { speed: [0.0, 0.0, -2.0], volume: 1e-6, age: 0.01, gap: 0.01, pull: [1.0, 0.0, 0.0], ..Drop::NONE };
        let (at, way, long) = string(&one, &rows);
        assert!((long - 0.0224).abs() < 1e-3 && (way[0] / way[2] + 0.5).abs() < 1e-3 && (at[0] - 0.01).abs() < 1e-4, "{at:?} {way:?} {long}");
    }

    #[test]
    fn a_drop_moves_evenly_however_seldom_the_thread_gets_to_it() {
        let mut p = Play::new();
        p.desk.lock().orders.push(Order::Toss(alloc::vec![Drop { at: [1.0, 1.0, 9.0], speed: [3.0, 0.0, 3.4], volume: 4e-9, ..Drop::NONE }]));
        p.run(4);
        let (mut was, mut last) = (None::<[f32; 3]>, 0.0);
        for frame in 0..60 {
            p.desk.lock().clock += 0.01;
            p.desk.lock().owed += 0.01;
            // the film keeps it busy for a quarter of a second at a time
            if frame % 25 == 0 {
                turn(&p.desk, &mut p.s, &mut p.told, &mut Vec::new());
            }
            let mut out = [DropShown::default(); 2];
            assert_eq!(shown(&p.desk.lock(), &mut out), 1);
            let at = out[0].at;
            if let Some(was) = was.replace(at) {
                let moved = cx_core::math::scalar::sqrt_f32((at[0] - was[0]) * (at[0] - was[0]) + (at[2] - was[2]) * (at[2] - was[2]));
                assert!(last == 0.0 || (moved - last).abs() < 0.12 * last.max(0.02), "frame {frame} moved {moved} after {last}");
                last = moved;
            }
        }
        assert!(last > 0.02);
    }

    #[test]
    fn what_was_there_first_shows_only_once_it_rests() {
        let mut p = Play::new();
        p.desk.lock().orders.push(Order::Pour(ask(1), true));
        let mut frames = 0;
        while p.fresh().is_empty() {
            p.run(1);
            frames += 1;
            assert!(p.desk.lock().drops.is_empty() && frames < 200);
        }
        assert!(p.s.flying().is_empty());
    }

    #[test]
    fn an_area_entered_before_the_first_pour_keeps_the_table() {
        let mut p = Play::new();
        p.desk.lock().empty();
        p.desk.lock().orders.push(Order::Clear);
        p.desk.lock().orders.push(Order::Pour(ask(1), false));
        p.run(90);
        assert!(p.fresh().iter().any(|h| h.lies == 1));
    }

    #[test]
    fn a_busy_page_keeps_no_other_waiting() {
        let mut d = DeskState::new();
        let page = |slot| Some(Fresh { head: PageHead { slot, ..PageHead::default() }, cells: None });
        (d.fresh[0], d.fresh[5]) = (page(0), page(5));
        assert_eq!(d.next_page().map(|p| p.head.slot), Some(0));
        d.fresh[0] = page(0);
        assert_eq!(d.next_page().map(|p| p.head.slot), Some(5));
        assert_eq!(d.next_page().map(|p| p.head.slot), Some(0));
    }

    #[test]
    fn a_turn_begun_before_everything_went_lays_nothing_out() {
        let mut p = Play::new();
        p.desk.lock().orders.push(Order::Pour(ask(1), false));
        p.run(60);
        let age = p.desk.lock().age;
        p.desk.lock().empty();
        let mut late = alloc::vec![Fresh { head: PageHead { lies: 1, ..PageHead::default() }, cells: Some(blank()) }];
        p.desk.lock().lay(&mut p.s, age, 0.0, &mut late);
        assert!(p.fresh().is_empty() && !p.desk.lock().busy);
    }
}