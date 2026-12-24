//! Photo mode's Color tab: the look being built (`cx_core::alloy::pass::grade`), and the looks saved as files in
//! `override/`, where the game finds a LUT by name. The engine lists that folder once, at startup, so a file saved since is
//! read from here by its path ([`read_file`]).
//!
//! The panel follows the LUT the game draws until the player changes something ([`owned`]): from then on the look is
//! theirs and photo mode shows it. Photo mode's timeline takes every change ([`take_edit`]) for its keys and its undo, and
//! hands back the look its color track has now ([`show`]); `sky_engine` runs both, once a frame. This lock is taken inside
//! that one's and never the other way round. Every call is the game thread's; nothing here logs.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;

use cx_core::alloy::pass::grade::file::{self, Read, is_cube, is_look, name_of, name_refusal, sum};
use cx_core::alloy::pass::grade::mix::Look;
use cx_core::alloy::pass::grade::{self, BaseCube, CURVES, Curve, P_BASE, Recipe, SIDE, SIDE_MOVING, Start};
use cx_core::alloy::pass::lighting::LUT_MAX_FILE_BYTES;
use cx_core::alloy::pass::lut::{KIND_CUBE, LutDecodeOut, lut_decode};
use cx_core::alloy::sky::photo::animate::LookDue;
use cx_core::alloy::sky::timeline::Same;

use crate::platform::fs_os;
use crate::platform::sync::{LazyGlobal, SpinMutex};

const EXT: &str = ".txt";
/// As much of a file as says what it is: a look's comments and the first lines of its cube.
const HEAD: usize = 8 << 10;
/// The most text files looked into.
const MAX_LOOKED_AT: usize = 4000;

/// What [`save`], [`delete`] and [`load`] answer: refused, done, asked for a second press (something would be lost), no
/// file of that name here, or a starting LUT wanted ([`wanted`]) that is not among the files.
pub const REFUSED: u8 = 0;
pub const DONE: u8 = 1;
pub const ASKS: u8 = 2;
pub const NOT_HERE: u8 = 3;
pub const WANTS_START: u8 = 4;

/// One LUT in the folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// The name the game knows it by.
    pub name: String,
    /// The file's own name, in the case it was written in.
    file: String,
    /// This tab made it: it opens with its sliders, and may be replaced or deleted from here.
    pub ours: bool,
}

/// A LUT asset's bytes and what they are (`lut::KIND_*`).
pub type Asset<'a> = (&'a [u8], u8);

/// The change a drag is in the middle of making: more of the same is undone with it.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Number(usize),
    Point(usize, usize),
}

#[derive(Default)]
struct ColorLookState {
    look: Look,
    owned: bool,
    step: Option<Step>,
    /// Counts the player's changes, a drag as one: what the timeline undoes together.
    gesture: u32,
    /// The look changed since [`take_edit`].
    edited: bool,
    /// The timeline's keys have the look, and it is on its way from one to the next.
    keyed: bool,
    moving: bool,
    /// The recipe as it was last saved or opened: nothing is lost while the look is this.
    filed: Option<Recipe>,
    /// The saved look [`ColorLookState::filed`] is; empty when it is no file's.
    open: String,
    /// The look changed since the last bake.
    stale: bool,
    baked: bool,
    texels: Vec<u8>,
    table: Vec<[f32; 3]>,
    dir: String,
    files: Vec<Found>,
    said: String,
    wanted: String,
}

static STATE: LazyGlobal<SpinMutex<ColorLookState>> = LazyGlobal::new();

fn with<R>(f: impl FnOnce(&mut ColorLookState) -> R) -> R {
    f(&mut STATE.get_or_init(|| SpinMutex::new(ColorLookState::default())).lock())
}

impl ColorLookState {
    /// Notes a change of the player's, a new one unless it goes on with the last.
    fn mark(&mut self, step: Option<Step>) {
        if step.is_none() || step != self.step {
            self.gesture = (self.gesture + 1) & 0xff_ffff;
        }
        self.step = step;
        (self.owned, self.stale, self.edited) = (true, true, true);
    }

    /// Changes the recipe's numbers and curves with `f`, which says whether it did; a change that was none is not noted. The starting LUT is kept from `f`, so a drag copies no string.
    fn change<R>(&mut self, step: Option<Step>, f: impl FnOnce(&mut Recipe) -> Option<R>) -> Option<R> {
        let start = self.look.recipe.start.take();
        let mut next = self.look.recipe.clone();
        let r = f(&mut next);
        let changed = r.is_some() && next != self.look.recipe;
        self.look.recipe.start = start;
        if changed {
            self.mark(step);
            (self.look.recipe.v, self.look.recipe.curves) = (next.v, next.curves);
        }
        r
    }

    fn unfiled(&self) -> bool {
        self.owned && self.filed.as_ref() != Some(&self.look.recipe) && self.look.recipe != Recipe::default()
    }
}

/// The player's own look is what photo mode shows, not the LUT the game draws.
pub fn owned() -> bool {
    with(|s| s.owned)
}

/// Every number of the look into `vals`, as many as fit.
pub fn view(vals: &mut [f32]) {
    with(|s| vals.iter_mut().zip(s.look.recipe.v).for_each(|(o, v)| *o = v));
}

/// Number `i` to `v`, held to its range; false when it cannot be.
pub fn set(i: usize, v: f32) -> bool {
    with(|s| s.change(Some(Step::Number(i)), |r| r.set(i, v).then_some(()))).is_some()
}

/// Number `i` back to its neutral value.
pub fn reset(i: usize) {
    if let Some(p) = grade::PARAMS.get(i) {
        with(|s| s.change(None, |r| r.set(i, p.def).then_some(())));
    }
}

/// The button went up: the next change is one of its own to undo.
pub fn settle() {
    with(|s| s.step = None);
}

/// Curve `c` (`grade::CURVE_NAMES`): its points into `points` (x then y) and its line at even steps into `line`; how many
/// points it has.
pub fn curve_view(c: usize, points: &mut [f32], line: &mut [f32]) -> usize {
    with(|s| {
        let Some(c) = s.look.recipe.curves.get(c) else { return 0 };
        c.sample(line);
        points.iter_mut().zip(c.points().iter().flatten()).for_each(|(o, v)| *o = *v);
        c.points().len()
    })
}

fn change_curve<R>(c: usize, step: Option<Step>, f: impl FnOnce(&mut Curve) -> Option<R>) -> Option<R> {
    with(|s| s.change(step, |r| r.curves.get_mut(c).and_then(f)))
}

/// A new point on curve `c`: its index, or `None` when it cannot be there.
pub fn curve_add(c: usize, x: f32, y: f32) -> Option<usize> {
    let at = change_curve(c, None, |c| c.add(x, y))?;
    // the drag that placed it goes on moving it
    with(|s| s.step = Some(Step::Point(c, at)));
    Some(at)
}

pub fn curve_move(c: usize, i: usize, x: f32, y: f32) -> bool {
    change_curve(c, Some(Step::Point(c, i)), |c| c.move_to(i, x, y).then_some(())).is_some()
}

pub fn curve_remove(c: usize, i: usize) -> bool {
    change_curve(c, None, |c| c.remove(i).then_some(())).is_some()
}

/// Curve `c` straight again.
pub fn curve_reset(c: usize) {
    change_curve(c, None, |c| {
        *c = Curve::STRAIGHT;
        Some(())
    });
}

/// Whether curve `c` was moved off the straight line.
pub fn curve_moved(c: usize) -> bool {
    c < CURVES && with(|s| !s.look.recipe.curves[c].is_straight())
}

/// Preset `i` in place of every slider and curve, over the same starting LUT.
pub fn preset(i: usize) -> bool {
    with(|s| s.change(None, |r| r.preset(i).then_some(()))).is_some()
}

/// A neutral look that starts from nothing.
pub fn start_over() {
    with(|s| {
        s.mark(None);
        // which file it was stays known: an undo brings it back
        s.look = Look::default();
    });
}

/// The game draws no LUT: a neutral look, not the player's until they change it.
pub fn follow_none() {
    with(|s| {
        (s.look, s.owned, s.step) = (Look::default(), false, None);
        (s.filed, s.open) = (None, String::new());
        (s.stale, s.edited) = (true, true);
    });
}

/// Without the LUT it starts from, the sliders as they are.
pub fn drop_start() {
    with(|s| {
        if s.look.recipe.start.is_some() {
            s.mark(None);
            s.look.base = None;
            s.look.others.clear();
            s.look.recipe.start = None;
            s.look.recipe.v[P_BASE] = 100.0;
        }
    });
}

/// The look when it changed since this was last asked: whether it is the player's, and the change's number.
pub fn take_edit() -> Option<(Look, bool, u32)> {
    with(|s| core::mem::take(&mut s.edited).then(|| (s.look.clone(), s.owned, s.gesture)))
}

/// The look the timeline has: what the tab shows from now on. Not a change of the player's.
pub fn show(due: &LookDue) {
    with(|s| {
        s.owned = due.made;
        s.keyed = due.keyed;
        // the smaller cube was for the way: at rest the look is baked whole
        s.stale |= !s.look.same(due.look) || s.moving && !due.moving;
        s.moving = due.moving;
        s.look.copy(due.look);
    });
}

/// The timeline's keys have the look.
pub fn keyed() -> bool {
    with(|s| s.keyed)
}

/// The look differs from what a file last had, and is not a neutral one.
pub fn unfiled() -> bool {
    with(|s| s.unfiled())
}

/// The saved look this is, unchanged; empty when it is none.
pub fn open_name() -> String {
    with(|s| if s.filed.as_ref() == Some(&s.look.recipe) { s.open.clone() } else { String::new() })
}

/// The LUT the look starts from; empty for none.
pub fn start_name() -> String {
    with(|s| {
        let mut out = s.look.recipe.start.as_ref().map(|x| String::from(&*x.name)).unwrap_or_default();
        for o in &s.look.others {
            out.push_str(" and ");
            out.push_str(&o.start.name);
        }
        out
    })
}

/// Hands `f` the look as a volume when it changed since it was last handed out. `f` may take the texels and leave any
/// buffer in their place.
pub fn bake(f: impl FnOnce(&LutDecodeOut, &mut Vec<u8>)) -> bool {
    with(|s| {
        if s.baked && !s.stale {
            return false;
        }
        (s.baked, s.stale) = (true, false);
        let side = if s.moving { SIDE_MOVING } else { SIDE };
        let d = grade::bake(&s.look, side, &mut s.texels, &mut s.table);
        f(&d, &mut s.texels);
        true
    })
}

// ---- the files ----

fn at(dir: &str, file: &str) -> String {
    format!("{dir}{}{file}", if cfg!(windows) { '\\' } else { '/' })
}

/// The LUTs among `dir`'s text files, by name.
fn list(dir: &str) -> Vec<Found> {
    let entries = fs_os::read_dir(dir).unwrap_or_default();
    let texts = entries.into_iter().filter(|e| !e.is_dir).filter_map(|e| {
        let name = e.name.to_ascii_lowercase().strip_suffix(EXT)?.to_string();
        name_refusal(&name).is_none().then_some((name, e.name))
    });
    let mut out: Vec<Found> = texts
        .take(MAX_LOOKED_AT)
        .filter_map(|(name, file)| {
            let head = fs_os::read_file_range(&at(dir, &file), 0, HEAD)?;
            is_cube(&head).then(|| Found { name, file, ours: is_look(&head) })
        })
        .collect();
    out.sort_by(|a, b| (&a.name, &a.file).cmp(&(&b.name, &b.file)));
    out.dedup_by(|a, b| a.name == b.name);
    out
}

fn read_path(path: &str) -> Option<Vec<u8>> {
    let (_, size) = fs_os::file_stat(path)?;
    if size > LUT_MAX_FILE_BYTES as u64 { None } else { fs_os::read_file_bytes(path, LUT_MAX_FILE_BYTES) }
}

/// Where `dir` holds `name`'s file, however its letters are cased: the engine's folders do not mind the case.
fn find(dir: &str, name: &str) -> Option<String> {
    let file = format!("{name}{EXT}");
    let path = at(dir, &file);
    if fs_os::path_exists(&path) {
        return Some(path);
    }
    let entries = fs_os::read_dir(dir).unwrap_or_default();
    entries.iter().find(|e| !e.is_dir && e.name.eq_ignore_ascii_case(&file)).map(|e| at(dir, &e.name))
}

/// This tab made the file at `path`, as it is on disk now.
fn made_here(path: &str) -> bool {
    fs_os::read_file_range(path, 0, HEAD).is_some_and(|h| is_look(&h))
}

/// The bytes of `dir`'s `name.txt` when it is a 3D `.cube`, as it is on disk now.
pub fn read_file(dir: &str, name: &str) -> Option<Vec<u8>> {
    if name_refusal(name).is_some() || dir.is_empty() {
        return None;
    }
    let raw = read_path(&find(dir, name)?)?;
    is_cube(&raw[..raw.len().min(HEAD)]).then_some(raw)
}

/// Reads the LUTs in `dir` again: how many.
pub fn open_files(dir: &str) -> usize {
    let files = list(dir);
    with(|s| {
        (s.dir, s.files) = (String::from(dir), files);
        s.files.len()
    })
}

/// File `i` of the list.
pub fn found(i: usize) -> Option<Found> {
    with(|s| s.files.get(i).cloned())
}

/// What the last [`save`], [`delete`] or [`load`] has to say.
pub fn said() -> String {
    with(|s| s.said.clone())
}

/// The name [`WANTS_START`] is about.
pub fn wanted() -> String {
    with(|s| s.wanted.clone())
}

fn say((answer, said): (u8, String)) -> u8 {
    with(|s| s.said = said);
    answer
}

/// Saves the look as `typed`.
pub fn save(typed: &str, sure: bool) -> u8 {
    let name = name_of(typed);
    let dir = with(|s| s.dir.clone());
    say(save_as(&dir, &name, sure))
}

fn save_as(dir: &str, name: &str, sure: bool) -> (u8, String) {
    if let Some(why) = name_refusal(name) {
        return (REFUSED, String::from(why));
    }
    if dir.is_empty() {
        return (REFUSED, String::from("There is no folder to save in."));
    }
    let look = with(|s| s.look.clone());
    if look.recipe.start.as_ref().is_some_and(|s| &*s.name == name) {
        return (REFUSED, format!("This look starts from {name}: save it under another name."));
    }
    if !look.others.is_empty() {
        return (REFUSED, String::from("This look is part way from one starting LUT to another: stand on a key to save it."));
    }
    let there = find(dir, name);
    if let Some(path) = &there {
        if !made_here(path) {
            return (REFUSED, format!("{name}.txt is there already and was not made here: pick another name."));
        }
        if !sure {
            return (ASKS, format!("That replaces {name}: press it again."));
        }
    }
    let path = there.unwrap_or_else(|| at(dir, &format!("{name}{EXT}")));
    let text = file::write(name, &look.recipe, look.base.as_deref());
    if !fs_os::create_dir_all(dir) || !fs_os::write_file_atomic(&path, text.as_bytes()) {
        return (REFUSED, format!("Could not write in {dir}"));
    }
    let files = list(dir);
    with(|s| {
        s.files = files;
        (s.filed, s.open, s.owned) = (Some(look.recipe), String::from(name), true);
    });
    (DONE, format!("Saved {name}."))
}

/// Deletes the look called `name`.
pub fn delete(name: &str, sure: bool) -> u8 {
    let (dir, hit) = with(|s| (s.dir.clone(), s.files.iter().find(|f| f.name == name).cloned()));
    say(match hit {
        None => (REFUSED, format!("There is no saved look called {name}.")),
        Some(f) if !made_here(&at(&dir, &f.file)) => (REFUSED, format!("{name} was not made here, so it is not deleted from here.")),
        Some(_) if !sure => (ASKS, format!("That deletes {name} for good: press it again.")),
        Some(f) if fs_os::remove_file(&at(&dir, &f.file)).is_ok() => {
            let files = list(&dir);
            with(|s| {
                s.files = files;
                if s.open == name {
                    (s.filed, s.open) = (None, String::new());
                }
            });
            (DONE, format!("Deleted {name}."))
        }
        Some(_) => (REFUSED, format!("Could not delete {name}.")),
    })
}

/// How [`load`] is asked for.
pub struct Load<'a> {
    pub name: &'a str,
    /// The LUT, or `None` for the file of that name in the folder.
    pub raw: Option<Asset<'a>>,
    /// Whether the shim looked for the starting LUT a first answer wanted, and what it found.
    pub looked: bool,
    pub start: Option<Asset<'a>>,
    /// How strongly the game draws it, for a LUT that opens as a starting point.
    pub strength: f32,
    pub sure: bool,
    /// Only following the LUT the game draws: the look is not the player's yet.
    pub follow: bool,
}

/// Opens a LUT: a look made here with its sliders, any other as the starting point of a new one.
pub fn load(q: &Load) -> u8 {
    // a key that is replaced comes back with an undo, and its look was never a file of its own
    if !q.follow && !q.sure && with(|s| s.unfiled() && !s.keyed) {
        return say((ASKS, String::from("That drops changes you have not saved: press it again.")));
    }
    let dir = with(|s| s.dir.clone());
    let held;
    let (raw, kind) = match q.raw {
        Some(a) => a,
        None => match read_file(&dir, q.name) {
            Some(bytes) => {
                held = bytes;
                (&held[..], KIND_CUBE)
            }
            None => return say((NOT_HERE, format!("There is no LUT called {}.", q.name))),
        },
    };
    match open(q, &dir, raw, kind) {
        Ok((look, ours, said)) => {
            with(|s| {
                s.mark(None);
                (s.filed, s.open) = (Some(look.recipe.clone()), String::from(if ours { q.name } else { "" }));
                s.look = look;
                s.owned = !q.follow;
                (s.step, s.stale) = (None, true);
            });
            say((DONE, said))
        }
        Err(e) => say(e),
    }
}

fn decoded((raw, kind): Asset) -> Option<Arc<BaseCube>> {
    let mut texels = Vec::new();
    let d = lut_decode(raw, kind, &mut texels);
    BaseCube::new(&d, &texels).map(Arc::new)
}

/// The look, whether it opened with its sliders, and what to say of it.
type Opened = (Look, bool, String);

fn open(q: &Load, dir: &str, raw: &[u8], kind: u8) -> Result<Opened, (u8, String)> {
    let name = q.name;
    // a look whose cube does not load is no use to the game, whatever its comments say
    let Some(whole) = decoded((raw, kind)) else {
        return Err((REFUSED, format!("{name} is not a LUT the game can read.")));
    };
    // the game draws it weaker than a look opens: only as a starting LUT has it an amount
    let weaker = q.follow && q.strength < 0.999;
    let note = match if kind == KIND_CUBE && !weaker { file::read(raw) } else { Read::Foreign } {
        Read::Look(recipe, skipped) => match start_of(q, dir, &recipe)? {
            Some(base) => {
                let more = if skipped == 0 { "" } else { " Some of it is from a newer CX, and was left out." };
                return Ok((Look { recipe, base, others: Vec::new() }, true, format!("Loaded {name}.{more}")));
            }
            None => {
                let from = recipe.start.map(|s| String::from(&*s.name)).unwrap_or_default();
                format!("{name} was made from {from}, which is gone or changed: it opened as it looks, with its sliders at zero.")
            }
        },
        Read::Changed => format!("{name} was changed outside the game: it opened as it looks, with its sliders at zero."),
        Read::Foreign => format!("Starting from {name}."),
    };
    let mut recipe = Recipe { start: Some(Start { name: name.into(), sum: sum(raw) }), ..Recipe::default() };
    recipe.set(P_BASE, q.strength * 100.0);
    Ok((Look { recipe, base: Some(whole), others: Vec::new() }, false, note))
}

/// The LUT `r` starts from: `Some(None)` when it starts from none, `None` when the one it was made from is not to be had.
fn start_of(q: &Load, dir: &str, r: &Recipe) -> Result<Option<Option<Arc<BaseCube>>>, (u8, String)> {
    let Some(s) = &r.start else { return Ok(Some(None)) };
    if let Some(raw) = read_file(dir, &s.name).filter(|raw| sum(raw) == s.sum) {
        return Ok(decoded((&raw, KIND_CUBE)).map(Some));
    }
    if !q.looked {
        with(|st| st.wanted = String::from(&*s.name));
        return Err((WANTS_START, String::new()));
    }
    Ok(q.start.filter(|(raw, _)| sum(raw) == s.sum).and_then(decoded).map(Some))
}

/// The LUT `start` names out of `raw`; `None` when it is another by that name, or none the game can read.
pub fn start_cube(start: &Start, raw: Asset) -> Option<Arc<BaseCube>> {
    (sum(raw.0) == start.sum).then(|| decoded(raw)).flatten()
}

/// Everything back to how a session starts; a test's.
pub fn reset_for_test() {
    with(|s| *s = ColorLookState::default());
}

#[cfg(all(test, not(miri)))]
mod tests;
