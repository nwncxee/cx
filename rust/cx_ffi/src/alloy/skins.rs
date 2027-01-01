//! C ABI of the skins (`cx_core::alloy::db::skins`), C# side `managed/Alloy/Db/DbAnim.Skin.cs`.
//!
//! # Safety, for every call here
//! `s` is what [`cxrs_skins_new`] answered and `t` the step that was given it: both live as long as the game. The game thread alone makes these calls.

use alloc::boxed::Box;

use cx_core::alloy::db::poses::Palette;
use cx_core::alloy::db::scene_columns::SceneTable;
use cx_core::alloy::db::skins::{Found, Many, Mesh, Name, Need, NodeIn, Said, Sewn, SkinIn, Skins, Stated, View};

use super::steps::Stepper;
use crate::{laid_out, layout};

/// Every struct of this ABI, as `DbAnim.OpenSkins` measures it.
const LAYOUT: [usize; 81] = layout! {
    Name { spelt same }
    NodeIn { parent name scale turn place }
    Found { same node }
    Many<u32> { at n }
    Mesh { places normals tangents weights bones }
    Stated { there bind }
    SkinIn { node by_node nodes names turns places binds drawn mesh }
    Need { model part obj }
    Said { what part obj name healed pairs gaps lines edges angle }
    Sewn { part held normals tangents weights bones names binds }
    View { trees cells said sewn said_n sewn_n budget_ns palettes no_bind no_slot lost_said sewn_said no_slot_said named lost creatures vertices refused deferred quiet pad }
    Palette { }
};

/// Nobody's skins, and at `view` where C# finds what it reads of them. Null when C# lays one of the structs out in another way: `theirs` are its
/// numbers for [`LAYOUT`].
///
/// # Safety
/// `view` has room for one pointer, and `theirs` has `n` numbers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_skins_new(view: *mut *mut View, theirs: *const i32, n: i32) -> *mut Skins {
    // SAFETY: the caller's.
    unsafe {
        if !laid_out(theirs, n, &LAYOUT) || view.is_null() {
            return core::ptr::null_mut();
        }
        let mut s = Box::new(Skins::new(SceneTable::Objects.rows(), SceneTable::Parts.rows()));
        view.write(s.view());
        Box::into_raw(s)
    }
}

/// See [`Skins::state`].
///
/// # Safety
/// Everything handed over lies there, as many as is said, and the meshes for as long as anything in the scene is of the model.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_skins_state(s: *mut Skins, id: u32, nodes: Many<NodeIn>, found: Many<Found>, skins: Many<SkinIn>) {
    // SAFETY: the caller's.
    unsafe { (*s).state(id, nodes.all(), found.all(), skins.all()) };
}

/// See [`Skins::forget`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_skins_forget(s: *mut Skins, id: u32) {
    // SAFETY: the module's.
    unsafe { &mut *s }.forget(id);
}

/// See [`Skins::heard`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_skins_heard(s: *mut Skins) {
    // SAFETY: the module's.
    unsafe { &mut *s }.heard();
}

/// See [`Skins::tree`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_skins_tree(s: *mut Skins, obj: i32) {
    if let Ok(i) = usize::try_from(obj) {
        // SAFETY: the module's.
        unsafe { &mut *s }.tree(i);
    }
}

/// See [`Skins::unsew`]: 1 when there was a piece.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_skins_unsew(s: *mut Skins, part: i32) -> u8 {
    // SAFETY: the module's.
    usize::try_from(part).is_ok_and(|p| unsafe { &mut *s }.unsew(p)).into()
}

/// See [`Skins::bare`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_skins_bare(t: *mut Stepper, part: i32) {
    if let Ok(p) = usize::try_from(part) {
        // SAFETY: the module's.
        let w = unsafe { &*t }.world;
        unsafe { &mut *w.skins }.bare(&w, p);
    }
}

/// See [`Skins::ask`]: 1 when `part` has a palette, and below 0 when `need` has to be stated first.
///
/// # Safety
/// `to` and `need` have room for one each.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_skins_ask(t: *mut Stepper, part: i32, to: *mut [u32; 1024], need: *mut Need) -> i32 {
    let Ok(p) = usize::try_from(part) else { return 0 };
    // SAFETY: the module's.
    let w = unsafe { &*t }.world;
    let skins = unsafe { &mut *w.skins };
    // (C#'s need not lie as evenly as the table's)
    let mut made = Palette([0; 1024]);
    match skins.ask(&w, p, &mut made) {
        Ok(false) => 0,
        Ok(true) => {
            // SAFETY: the caller's.
            unsafe { to.write_unaligned(made.0) };
            1
        }
        Err(n) => {
            skins.wants(n);
            // SAFETY: the caller's.
            unsafe { need.write(n) };
            -1
        }
    }
}

/// See [`Skins::bone_at`]: the part, -1 for none, -2 when there is no such slot.
///
/// # Safety
/// `bind` has room for a matrix.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_skins_bone_at(s: *const Skins, part: i32, slot: i32, bind: *mut [f32; 16]) -> i32 {
    let (Ok(p), Ok(slot)) = (usize::try_from(part), usize::try_from(slot)) else { return -2 };
    // SAFETY: the module's, and the caller's.
    let Some((bone, m)) = (unsafe { &*s }).bone_at(p, slot) else { return -2 };
    unsafe { bind.write_unaligned(m) };
    bone.max(-1)
}
