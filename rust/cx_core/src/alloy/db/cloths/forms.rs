//! Meshes that one part alone has, for its vertices move by themselves: cloth that swings the way the engine has it, and a mesh whose animation gives
//! it other shapes.
//!
//! Such a part has a copy of its mesh's vertices, and a place of its own in the arena with a recipe to draw it by. Both of these are C#'s to take and
//! to give back, so it is told ([`said`]), does it once the call is over, and says what it got ([`super::Cloths::ranged`]). What was moved meanwhile goes
//! into the arena then. Each form has a number of its own, for the part may have given it up by then or have another.

use alloc::boxed::Box;
use alloc::vec::Vec;

use super::facts::{places, places_mut, vecs};
use super::{Hung, Work};
use crate::alloy::db::anim::dyn_morph_plan;
use crate::alloy::db::posing::Shapes;
use crate::alloy::db::steps::World;
use crate::alloy::db::transforms::V3;
use crate::alloy::sims::Vec3F;

/// What C# is told, in this order.
pub mod said {
    /// Form `form` of a part wants a place in the arena and a recipe.
    pub const TAKE: i32 = 1;
    /// It gives back `range` and the recipe. When `lives` is not 0 the part goes on without it, and is drawn as its mesh is again.
    pub const DROP: i32 = 2;
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Said {
    pub what: i32,
    pub part: i32,
    pub form: u32,
    pub lives: i32,
    pub got: Got,
}

/// The place in the arena a form is drawn from, below 0 for none, and its recipe: the row and how often that was given out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Got {
    pub range: i32,
    pub recipe: i32,
    pub recipe_gen: u32,
}

impl Got {
    pub const NONE: Self = Self { range: -1, recipe: -1, recipe_gen: 0 };
}

pub struct Form {
    /// The vertices as they are now, and where on their picture they lie when that changes too.
    pub now: Vec<Vec3F>,
    pub uv: Vec<[f32; 2]>,
    /// Its number.
    pub n: u32,
    pub got: Got,
    /// C# was not heard of yet, and something was moved since.
    pub(super) waits: bool,
    owed: bool,
    /// Its place in the list of all of them.
    at: u32,
}

impl Form {
    pub(super) fn is_listed(&self, forms: &[u32], p: usize) -> bool {
        forms.get(self.at as usize) == Some(&(p as u32))
    }
}

/// `Dirty.Material`, `Dirty.Anim` and `Dirty.Deform`.
const MATERIAL: u32 = 1 << 1;
const ANIM: u32 = 1 << 3;
pub(super) const DEFORM: u32 = 1 << 9;

impl Work {
    /// Part `p` has vertices of its own, `rest` at first, and is `drawn` or not. False when there is no memory for them, or nothing to move.
    pub(super) fn take_form(&mut self, w: &World, p: usize, h: &mut Hung, rest: &[V3], drawn: bool) -> bool {
        if h.form.as_ref().is_some_and(|f| f.now.len() != rest.len()) {
            self.drop_form(w, p, h, false);
        }
        if h.form.is_some() {
            return true;
        }
        let mut now = Vec::new();
        if rest.is_empty() || now.try_reserve_exact(rest.len()).is_err() {
            return false;
        }
        now.extend_from_slice(vecs(rest));
        self.forms_made = self.forms_made.wrapping_add(1).max(1);
        h.form = Some(Form { now, uv: Vec::new(), n: self.forms_made, got: Got::NONE, waits: true, owed: false, at: self.forms.len() as u32 });
        self.forms.push(p as u32);
        self.say(Said { what: said::TAKE, part: p as i32, form: self.forms_made, lives: 1, got: Got::NONE });
        if drawn {
            w.p.mark_part(p, ANIM);
        }
        true
    }

    /// Part `p` is drawn as its mesh is again, if it `lives`.
    pub(super) fn drop_form(&mut self, w: &World, p: usize, h: &mut Hung, lives: bool) {
        let Some(f) = h.form.take() else { return };
        w.p.put_lit_anim(p, 0);
        let at = f.at as usize;
        self.forms.swap_remove(at);
        if let Some(&moved) = self.forms.get(at)
            && let Some(other) = self.at_part(moved as usize).and_then(|h| h.form.as_mut())
        {
            other.at = at as u32;
        }
        // (one that C# did not hear of yet has nothing to give back)
        if !f.waits && f.got != Got::NONE {
            if lives && self.at.recipe_of(w, p) == f.got.recipe {
                // its seat names a recipe that somebody else has next, until the fold puts it back on the one it shares
                w.p.mark_part(p, MATERIAL);
            }
            self.say(Said { what: said::DROP, part: p as i32, form: f.n, lives: lives.into(), got: f.got });
        }
    }

    /// The vertices of part `p` were moved.
    pub(super) fn send_form(&mut self, w: &World, p: usize, f: &mut Form) {
        self.view.produced += 1;
        if f.waits {
            f.owed = true;
        } else if f.got.range >= 0 {
            (self.at.write)(f.got.range, places(&f.now), (!f.uv.is_empty()).then_some(&f.uv[..]));
        }
        w.p.mark_part(p, DEFORM);
    }

    /// What C# got for form `n` of part `p`. False when nobody has that any more, and it is C#'s to give back.
    pub(super) fn ranged(&mut self, p: usize, n: u32, got: Got) -> bool {
        let write = self.at.write;
        let Some(f) = self.at_part(p).and_then(|h| h.form.as_mut()).filter(|f| f.n == n && f.waits) else { return false };
        (f.waits, f.got) = (false, got);
        if core::mem::take(&mut f.owed) && got.range >= 0 {
            write(got.range, places(&f.now), (!f.uv.is_empty()).then_some(&f.uv[..]));
        }
        true
    }

    /// Part `p` takes the form that `shapes` have at `t`, as much as `much` of it over the one it has. Whether anything of it moved. `rest` is its
    /// mesh's: the places, where they lie on the picture, and whether it is drawn.
    pub(super) fn morph(&mut self, w: &World, p: usize, h: &mut Hung, rest: (&[V3], &[[f32; 2]], bool), shapes: &Shapes, t: f32, much: f32) -> bool {
        let (n, uv_n) = (shapes.places.len(), shapes.uv.len());
        if n == 0 && uv_n == 0 || !self.take_form(w, p, h, rest.0, rest.2) {
            return false;
        }
        let Some(f) = &mut h.form else { return false };
        let plan = dyn_morph_plan(t, shapes.period, n as i32, uv_n as i32);
        let mut moved = false;
        if let Some((a, b)) = pair(&shapes.places, plan.pos_frame, plan.lerp_pos != 0) {
            moved |= blend(places_mut(&mut f.now), a, b, plan.pos_alpha, much);
        }
        if let Some((a, b)) = pair(&shapes.uv, plan.uv_frame, plan.lerp_uv != 0) {
            if f.uv.is_empty() {
                // (a vertex that its mesh has none for begins at nought, as the arena has it)
                f.uv.extend_from_slice(&rest.1[..rest.1.len().min(f.now.len())]);
                f.uv.resize(f.now.len(), [0.0; 2]);
            }
            let uv_moved = blend(&mut f.uv, a, b, plan.uv_alpha, much);
            self.view.uv_morphs += i32::from(uv_moved);
            moved |= uv_moved;
        }
        if moved {
            self.view.morphs += 1;
            self.send_form(w, p, f);
        }
        moved
    }
}

type Two<'a, T> = (&'a [T], Option<&'a [T]>);

/// Shape `k`, and the one after it when the form lies between the two.
fn pair<T>(of: &[Box<[T]>], k: i32, between: bool) -> Option<Two<'_, T>> {
    let k = usize::try_from(k).ok()?;
    let a = of.get(k)?;
    Some((a, if between { Some(of.get(k + 1)?) } else { None }))
}

/// Lays as much as `much` of what lies `far` between `a` and `b` over `to`. Whether anything of it is another than it was.
fn blend<const N: usize>(to: &mut [[f32; N]], a: &[[f32; N]], b: Option<&[[f32; N]]>, far: f32, much: f32) -> bool {
    let (less, n) = (1.0 - much, to.len().min(a.len()).min(b.map_or(usize::MAX, <[_]>::len)));
    let mut moved = false;
    for v in 0..n {
        let from = match b {
            Some(b) => core::array::from_fn(|k| a[v][k] * (1.0 - far) + b[v][k] * far),
            None => a[v],
        };
        let now: [f32; N] = core::array::from_fn(|k| to[v][k] * less + from[k] * much);
        // (one that is no number is another than itself)
        if to[v] != now {
            to[v] = now;
            moved = true;
        }
    }
    moved
}
