//! C ABI of cloth and of meshes that change their form (`cx_core::alloy::db::cloths`), C# side `managed/Alloy/Db/DbAnim.Cloth.cs`.
//!
//! # Safety, for every call here
//! `c` is what [`cxrs_cloths_new`] answered and `t` the step that was given it: both live as long as the game. The game thread alone makes these calls.

use alloc::boxed::Box;

use cx_alloy::arena::arena;
use cx_core::alloy::core::world_impulses::WorldImpulsesCore;
use cx_core::alloy::db::box_grid::BoxGrid;
use cx_core::alloy::db::cloths::{Cell, Cloths, Face, Far, Got, HangIn, NodeIn, RigIn, Said, Seen, Shape, Store, View, Wind};
use cx_core::alloy::db::scene_columns::SceneTable;
use cx_core::alloy::db::skins::{Many, Need};
use cx_core::alloy::scene::types::WindSourceRec;
use cx_host::services::alloy::steps::hangs;

use super::steps::Stepper;
use crate::{laid_out, layout};

/// What C# has of the air and of the scene, which live as long as the game.
#[repr(C)]
pub struct Around {
    pub grid: *const BoxGrid,
    pub wind: *mut Wind,
    pub impulses: *mut WorldImpulsesCore,
}

/// Every struct of this ABI, as `DbAnim.OpenCloths` measures it.
const LAYOUT: [usize; 204] = layout! {
    Around { grid wind impulses }
    Wind { fields gusts first gusts_n t max_yaw max_pitch base added dropped }
    WindSourceRec { pos radius life strength duration }
    WorldImpulsesCore { any_waves any_wakes center }
    Shape { faces places lo hi drawn stamp }
    Face { v rest }
    NodeIn { turn place swings drawn places uv }
    HangIn { node displacement tightness period constraints rigged rig }
    RigIn { class shear strand skinned columns segments omega zeta air cone arm rest_down hang rest parent cap drag_diag drag_off bone_joint weights bones sheet }
    Got { range recipe recipe_gen }
    Said { what part form lives got }
    Cell { at n }
    Seen { cell reach held rest_for joints joints_seeded joints_moved joints_pos joints_turn joints_scale joints_x joints_v joints_drawn stock stock_seeded stock_acc stock_pos stock_turn stock_now
        stock_was stock_v fade_left fade_past wall wall_ready wall_due plane edges first count pair_face pair_clear body body_dropped body_a body_b body_r form got form_now form_uv }
    Store { pages free forms }
    View { dt enabled auto sway jiggle swing collide skinning interior wind_owned blasts wakes armed wind_gain tilt cage strand still breeze cloth_gain frame pinned air_frame held_at held_each
        seats was_at was_first was_count moved_by moved_at boxes seats_n boxes_n was was_n was_frame said said_n stirred parts verts swaying jiggling swinging stocked resting settled posed
        no_skin_range no_bone_range wall_parts gathers gathered wall_dropped wall_truncated strands capsules capsules_dropped bodies_kept morphs uv_morphs produced cells cells_high forms ticks
        gather_ticks window_at window_spent reaches }
};

/// Whether the card moves the vertices of a range by matrices.
fn skinned(range: i32) -> bool {
    u32::try_from(range).is_ok_and(|id| id != 0 && arena().lent().row(id as usize).format(id).skinned())
}

fn write(range: i32, at: &[[f32; 3]], uv: Option<&[[f32; 2]]>) -> bool {
    arena().with(|a| a.write_moving(range, at, uv))
}

/// The cloth of the scene there is, and at `view` where C# finds what it says and hears. Null when C# lays one of the structs out in another way:
/// `theirs` are its numbers for [`LAYOUT`].
///
/// # Safety
/// `around` is one, `view` has room for one pointer, and `theirs` has `n` numbers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cloths_new(around: *const Around, view: *mut *mut View, theirs: *const i32, n: i32) -> *mut Cloths {
    // SAFETY: the caller's.
    unsafe {
        if !laid_out(theirs, n, &LAYOUT) || around.is_null() || view.is_null() {
            return core::ptr::null_mut();
        }
        let Around { grid, wind, impulses } = around.read();
        let mut c = Box::new(Cloths::new(SceneTable::Parts.rows(), hangs(grid, wind, impulses, skinned, write)));
        view.write(c.view());
        Box::into_raw(c)
    }
}

/// See [`Cloths::state`].
///
/// # Safety
/// Everything handed over lies there, as many as is said, and what is the model's own for as long as anything in the scene is of it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cloths_state(c: *mut Cloths, id: u32, nodes: Many<NodeIn>, hangs: Many<HangIn>) {
    // SAFETY: the caller's.
    unsafe { (*c).state(id, nodes.all(), hangs.all()) };
}

/// See [`Cloths::forget`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cloths_forget(c: *mut Cloths, id: u32) {
    // SAFETY: the module's.
    unsafe { &mut *c }.forget(id);
}

/// See [`Cloths::heard`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cloths_heard(c: *mut Cloths) {
    // SAFETY: the module's.
    unsafe { &mut *c }.heard();
}

/// See [`Cloths::ranged`]: 0 when C# has to give it back.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cloths_ranged(c: *mut Cloths, part: i32, form: u32, range: i32, recipe: i32, recipe_gen: u32) -> u8 {
    // SAFETY: the module's.
    usize::try_from(part).is_ok_and(|p| unsafe { &mut *c }.ranged(p, form, Got { range, recipe, recipe_gen })).into()
}

/// See [`Cloths::gone`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cloths_gone(t: *mut Stepper, first: i32, n: i32) {
    if let (Ok(first), Ok(n)) = (usize::try_from(first), usize::try_from(n)) {
        // SAFETY: the module's.
        let w = unsafe { &*t }.world;
        unsafe { &mut *w.cloths }.gone(&w, first, n);
    }
}

/// See [`Cloths::recycled`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cloths_recycled(t: *mut Stepper, part: i32) {
    if let Ok(p) = usize::try_from(part) {
        // SAFETY: the module's.
        let w = unsafe { &*t }.world;
        unsafe { &mut *w.cloths }.recycled(&w, p);
    }
}

/// See [`Cloths::lose`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cloths_lose(t: *mut Stepper) {
    // SAFETY: the module's.
    let w = unsafe { &*t }.world;
    unsafe { &mut *w.cloths }.lose(&w);
}

/// How many vertices of its own a part has, and at `at` where they lie until the next call that changes anything; 0 for none.
///
/// # Safety
/// `at` has room for one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cloths_form(c: *const Cloths, part: i32, at: *mut *const [f32; 3]) -> i32 {
    // SAFETY: the module's, and the caller's.
    unsafe {
        let of = usize::try_from(part).map_or(&[][..], |p| (*c).form_of(p));
        at.write(of.as_ptr());
        of.len() as i32
    }
}

/// What is known of a part: see [`Cloths::seen`].
///
/// # Safety
/// `to` has room for one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cloths_seen(c: *const Cloths, part: i32, to: *mut Seen) {
    // SAFETY: the module's, and the caller's.
    unsafe { to.write((*c).seen(usize::try_from(part).unwrap_or(usize::MAX))) };
}

/// See [`Cloths::store`].
///
/// # Safety
/// `to` has room for one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cloths_store(c: *const Cloths, to: *mut Store) {
    // SAFETY: the module's, and the caller's.
    unsafe { to.write((*c).store()) };
}

/// The cloth of one object goes on by itself, for a check: see [`Cloths::walk`]. Below 0 when `need` has to be stated first.
///
/// # Safety
/// `need` has room for one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cloths_walk(t: *mut Stepper, obj: i32, pass: i32, need: *mut Need) -> i32 {
    // SAFETY: the module's.
    let w = unsafe { &*t }.world;
    let Some(i) = usize::try_from(obj).ok().filter(|&i| i < w.x.object_count) else { return 0 };
    let c = unsafe { &mut *w.cloths };
    match c.walk(&w, i, pass, Far::default()) {
        Ok(_) => 0,
        Err(n) => {
            c.wants(n);
            // SAFETY: the caller's.
            unsafe { need.write(n) };
            -1
        }
    }
}

/// What the renderer is to know of a part's vertices before they are moved, for a check of the renderer: see [`Cloths::note_was`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cloths_note_was(t: *mut Stepper, part: i32, was: Many<[f32; 3]>) {
    if let Ok(p) = usize::try_from(part) {
        // SAFETY: the module's.
        let w = unsafe { &*t }.world;
        unsafe { (*w.cloths).note_was(&w, p, was.all()) };
    }
}

/// The same once they were: see [`Cloths::note_moved`]. 1 when its shadow is drawn anew for it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cloths_note_moved(t: *mut Stepper, part: i32, far: f32) -> u8 {
    let Ok(p) = usize::try_from(part) else { return 0 };
    // SAFETY: the module's.
    let w = unsafe { &*t }.world;
    unsafe { &mut *w.cloths }.note_moved(&w, p, far).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr::null_mut;

    #[test]
    fn structs_laid_out_in_another_way_are_refused() {
        let (ours, n) = (LAYOUT.map(|n| n as i32), LAYOUT.len() as i32);
        let mut other = ours;
        other[LAYOUT.len() - 1] += 8;
        let around = Around { grid: core::ptr::null(), wind: null_mut(), impulses: null_mut() };
        let mut view = null_mut();
        // SAFETY: every pointer is to one, or null where that is refused.
        unsafe {
            assert!(cxrs_cloths_new(&raw const around, &raw mut view, other.as_ptr(), n).is_null());
            assert!(cxrs_cloths_new(&raw const around, &raw mut view, ours.as_ptr(), n - 1).is_null());
            assert!(cxrs_cloths_new(core::ptr::null(), &raw mut view, ours.as_ptr(), n).is_null());
            assert!(cxrs_cloths_new(&raw const around, null_mut(), ours.as_ptr(), n).is_null());
        }
        assert!(view.is_null());
    }

    #[test]
    fn a_range_nobody_has_is_moved_by_no_matrices() {
        assert!(![i32::MIN, -1, 0, 1, i32::MAX].into_iter().any(skinned));
    }
}
