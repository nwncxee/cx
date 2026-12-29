//! C ABI of the recipe table (`cx_core::alloy::db::recipes`), C# side `managed/Alloy/Db/DrawRecipe.Native.cs`.
//!
//! # Safety, for every call here
//! `t` is what [`cxrs_recipes_new`] answered and not given back. One thread at a time is in a call on it, the game thread or the one
//! that works in its place while it waits; the columns are read by any thread in between. A recipe's number that nobody holds
//! changes nothing. A pointer has room for what its call writes, or is null where the length beside it is 0.

use alloc::boxed::Box;

use cx_core::alloy::db::draw_recipe::{RETIRE_NOT_HELD, RETIRE_NOW};
use cx_core::alloy::db::recipe_class::Routes;
use cx_core::alloy::db::recipes::{Gone, Head, Key, Late, Place, Recipes, SharedView, TEXTURES, Terms};
use cx_core::alloy::db::stand_in::stand_in;
use cx_host::services::alloy::content_table::Table;
use cx_host::services::alloy::scene::scene;
use cx_host::services::alloy::scene_audit::Seats;
use cx_host::services::alloy::textures::{diffuse, loading};

use super::textures::{of, room};
use crate::{laid_out, layout};

/// A name, or none for a length below 0.
unsafe fn name<'a>(at: *const u16, len: i32) -> Option<&'a [u16]> {
    // SAFETY: the caller's.
    (len >= 0).then(|| unsafe { of(at, len) })
}

fn number(r: Option<usize>) -> i32 {
    r.map_or(-1, |r| r as i32)
}

/// The diffuse of recipe `r`, as the registry knows it.
fn diffuse_of(t: &Recipes, r: usize) -> cx_core::alloy::db::recipe_class::Diffuse {
    use cx_core::graphics::tex_slots::shared::Cell;
    diffuse(t.lent().textures[r][0].get())
}

/// Writes as many of `from` as fit; answers how many there are.
unsafe fn list(from: impl Iterator<Item = usize>, out: *mut i32, len: i32) -> i32 {
    // SAFETY: the caller's.
    let out = unsafe { room(out, len) };
    let mut n = 0;
    for r in from {
        if let Some(to) = out.get_mut(n) {
            *to = r as i32;
        }
        n += 1;
    }
    n as i32
}

/// Every struct of this ABI, as `DrawRecipe.Open` measures it.
const LAYOUT: [usize; 70] = layout! {
    SharedView { slot_gen held awaits class src dst said faces flags node feat slots content row range radius feat_f textures params
        ambient diffuse centre bounds }
    Head { high cap spilled retired retired_in_use double_retire reclassified content_serial tex_waits range_waits refused wants nodes
        nodes_with_material moved_named moved_more moved }
    Terms { diffuse feat_f params feat content row slots textures waits flags said faces refused src }
    Late { said faces }
    Place { radius bounds }
    Gone { range textures }
    Seats { recipe feat count }
};

/// A table with no recipes, and where its columns are for as long as it lives. Null when C# lays one of the structs out in
/// another way: `theirs` are its numbers for [`LAYOUT`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_new(view: *mut SharedView, theirs: *const i32, n: i32) -> *mut Recipes {
    // SAFETY: see the module's.
    if !unsafe { laid_out(theirs, n, &LAYOUT) } {
        return core::ptr::null_mut();
    }
    let t = Box::new(Recipes::new());
    // SAFETY: see the module's.
    unsafe { view.write(t.lent().view()) };
    Box::into_raw(t)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_free(t: *mut Recipes) {
    if !t.is_null() {
        // SAFETY: see the module's.
        drop(unsafe { Box::from_raw(t) });
    }
}

/// The table holds `cap` recipes at most, 0 for as many as it can.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_cap(t: *mut Recipes, cap: i32) {
    // SAFETY: see the module's.
    unsafe { &mut *t }.set_cap(cap.max(0) as usize);
}

/// A session's counts start again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_reset_counts(t: *mut Recipes) {
    // SAFETY: see the module's.
    unsafe { &mut *t }.reset_counts();
}

/// The recipe of a node, `len` below 0 without a material of the part's own; -1 for none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_find(t: *const Recipes, model: u32, node_key: i32, text: *const u16, len: i32) -> i32 {
    // SAFETY: see the module's.
    unsafe { number((*t).find(Key { model, node_key }, name(text, len))) }
}

/// The last recipe made of a node with a material of the part's own, whichever; -1 for none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_find_overridden(t: *const Recipes, model: u32, node_key: i32) -> i32 {
    // SAFETY: see the module's.
    number(unsafe { &*t }.find_overridden(Key { model, node_key }))
}

/// A slot for a new recipe, -1 when the table is full.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_take(t: *mut Recipes, model: u32, node_key: i32, text: *const u16, len: i32, dynamic: i32) -> i32 {
    // SAFETY: see the module's.
    unsafe { number((*t).take(Key { model, node_key }, name(text, len), dynamic != 0)) }
}

/// Another material of the part's own for a dynamic recipe; 0 when there is no memory for its name.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_ask_with(t: *mut Recipes, r: i32, text: *const u16, len: i32) -> i32 {
    // SAFETY: see the module's.
    let t = unsafe { &mut *t };
    let Some(r) = t.held(r) else { return 0 };
    // SAFETY: see the module's.
    i32::from(t.ask_with(r, unsafe { name(text, len) }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_fill(t: *mut Recipes, r: i32, terms: *const Terms, under: *const u16, len: i32, routes: i32) {
    // SAFETY: see the module's.
    let (t, terms) = unsafe { (&mut *t, &*terms) };
    if let Some(r) = t.held(r) {
        // SAFETY: see the module's.
        t.fill(r, terms, unsafe { of(under, len) }, diffuse(terms.textures[0]), Routes::of(routes));
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_fill_like(t: *mut Recipes, r: i32, like: i32, terms: *const Terms) {
    // SAFETY: see the module's.
    let t = unsafe { &mut *t };
    if let (Some(r), Some(like)) = (t.held(r), t.held(like)) {
        // SAFETY: see the module's.
        t.fill_like(r, like, unsafe { &*terms });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_place(t: *mut Recipes, r: i32, at: *const Place, range: i32) {
    // SAFETY: see the module's.
    let t = unsafe { &mut *t };
    if let Some(r) = t.held(r) {
        // SAFETY: see the module's.
        t.place(r, unsafe { &*at }, range);
    }
}

/// The range recipe `r` draws; without one it waits, or waits on, for room when it is to `wait`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_range(t: *mut Recipes, r: i32, range: i32, wait: i32) {
    // SAFETY: see the module's.
    let t = unsafe { &mut *t };
    if let Some(r) = t.held(r) {
        t.set_range(r, range, wait != 0);
    }
}

/// The content row of recipe `r`, which a full table had refused it before.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_row(t: *mut Recipes, r: i32, row: i32) {
    // SAFETY: see the module's.
    let t = unsafe { &mut *t };
    if let Some(r) = t.held(r) {
        t.set_row(r, row);
    }
}

/// Takes the recipes that wait for a range: `len` is at least the head's `range_waits`, or the others wait no more.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_range_waits(t: *mut Recipes, out: *mut u32, len: i32) -> i32 {
    // SAFETY: see the module's.
    unsafe { (*t).take_range_waits(room(out, len)) as i32 }
}

/// Recipe `r` was given the texture it missed in slot `s`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_give(t: *mut Recipes, r: i32, s: i32, id: u32, waits: i32) {
    // SAFETY: see the module's.
    let t = unsafe { &mut *t };
    if let (Some(r), Some(s)) = (t.held(r), usize::try_from(s).ok().filter(|&s| s < TEXTURES)) {
        t.give(r, s, id, waits != 0);
    }
}

/// The recipe to ask the registry again for, -1 for none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_refused_next(t: *mut Recipes) -> i32 {
    // SAFETY: see the module's.
    number(unsafe { &mut *t }.refused_next())
}

/// Recipe `r` has every texture it names.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_forget_refusal(t: *mut Recipes, r: i32) {
    // SAFETY: see the module's.
    let t = unsafe { &mut *t };
    if let Some(r) = t.held(r) {
        t.forget_refusal(r);
    }
}

/// Asks recipe `r`'s look again, with what a material that landed says of it when `late` is given; 1 when it moved, which is
/// `noted` for the parts that draw it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_look(t: *mut Recipes, r: i32, late: *const Late, routes: i32, noted: i32) -> i32 {
    // SAFETY: see the module's.
    let (t, late) = unsafe { (&mut *t, late.as_ref()) };
    let Some(r) = t.held(r) else { return 0 };
    let d = diffuse_of(t, r);
    let moved = t.look_again(r, late, d, Routes::of(routes)).moved;
    if moved && noted != 0 {
        t.note_moved(r);
    }
    i32::from(moved)
}

/// See [`stand_in`]: `class` is what the part is drawn as, `flags` are its recipe's.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_recipes_stand_in(comes: i32, class: u8, flags: u16, env: i32) -> i32 {
    stand_in(comes != 0, class, flags, env != 0) as i32
}

/// Asks the look of every recipe under one of these diffuses again; answers how many moved.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_landed(t: *mut Recipes, slots: *const i32, len: i32, routes: i32) -> i32 {
    // SAFETY: see the module's.
    let (t, slots) = unsafe { (&mut *t, of(slots, len)) };
    let mut moved = 0;
    for &slot in slots {
        let Some(slot) = usize::try_from(slot).ok() else { continue };
        // every recipe of the list holds the texture that is there now
        let Some(r) = t.under_diffuse(slot).next() else { continue };
        let d = diffuse_of(t, r);
        moved += t.diffuse_landed(slot, d, Routes::of(routes));
    }
    moved
}

/// Nothing is noted as moved.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_moved_none(t: *mut Recipes) {
    // SAFETY: see the module's.
    unsafe { &mut *t }.moved_none();
}

/// The recipes under a material, the last filed first: as many as fit, and how many there are.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_under(t: *const Recipes, text: *const u16, len: i32, out: *mut i32, room: i32) -> i32 {
    // SAFETY: see the module's.
    unsafe { list((*t).under_material(of(text, len)), out, room) }
}

/// The next content pair a look wanted: bit 0 blended, bit 1 under alpha to coverage; 0 for no more.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_want(t: *mut Recipes, feat: *mut i32) -> i32 {
    // SAFETY: see the module's.
    let Some((f, bits)) = unsafe { &mut *t }.take_want() else { return 0 };
    // SAFETY: see the module's.
    unsafe { feat.write(f) };
    i32::from(bits)
}

/// Drops the waits for textures that have come or failed; answers how many.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_textures_landed(t: *mut Recipes) -> i32 {
    // SAFETY: see the module's.
    unsafe { &mut *t }.textures_landed(loading)
}

/// Takes recipe `r`'s material off it, and says in `gone` what is to be given back.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_strip(t: *mut Recipes, r: i32, gone: *mut Gone) -> i32 {
    // SAFETY: see the module's.
    let t = unsafe { &mut *t };
    let Some(r) = t.held(r) else { return 0 };
    // SAFETY: see the module's.
    unsafe { gone.write(t.strip(r)) };
    1
}

unsafe fn went(t: &mut Recipes, r: usize, how: u8, gone: *mut Gone) -> i32 {
    if how == RETIRE_NOW {
        // SAFETY: the caller's.
        unsafe { gone.write(t.release(r)) };
    }
    i32::from(how)
}

/// Recipe `r` is to go. `RETIRE_NOW` is the one answer that writes `gone`, which is then to be given back.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_retire(t: *mut Recipes, r: i32, gone: *mut Gone) -> i32 {
    // SAFETY: see the module's.
    let t = unsafe { &mut *t };
    let Ok(r) = usize::try_from(r) else { return i32::from(RETIRE_NOT_HELD) };
    let how = t.retire(r);
    // SAFETY: see the module's.
    unsafe { went(t, r, how, gone) }
}

/// One part's own recipe is to go, unless its slot went to another since. As [`cxrs_recipes_retire`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_retire_dynamic(t: *mut Recipes, r: i32, generation: u32, gone: *mut Gone) -> i32 {
    // SAFETY: see the module's.
    let t = unsafe { &mut *t };
    let Ok(r) = usize::try_from(r) else { return 0 };
    let how = t.retire_dynamic(r, generation);
    // SAFETY: see the module's.
    unsafe { went(t, r, how, gone) }
}

/// A part leaves recipe `was` for `to`. The recipe that goes with it, -1 for none: [`cxrs_recipes_let_go`] is the next call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_assign(t: *mut Recipes, was: i32, to: i32) -> i32 {
    // SAFETY: see the module's.
    number(unsafe { &mut *t }.assign(was, to))
}

/// What recipe `r` held, which [`cxrs_recipes_assign`] has just answered; 0, and nothing written, for one that is still held.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_let_go(t: *mut Recipes, r: i32, gone: *mut Gone) -> i32 {
    // SAFETY: see the module's.
    let t = unsafe { &mut *t };
    let Some(r) = usize::try_from(r).ok().filter(|&r| r < t.slots().high() && t.held(r as i32).is_none()) else { return 0 };
    // SAFETY: see the module's.
    unsafe { gone.write(t.release(r)) };
    1
}

/// The first recipe of `model` from `from` on, -1 for no more.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_of_model(t: *const Recipes, model: u32, from: i32) -> i32 {
    // SAFETY: see the module's.
    number(unsafe { &*t }.of_model(model, from.max(0) as usize))
}

/// Looks through one share of the recipes, the content rows of `rows`, the parts and the draw seats for what names something
/// that is gone; returns the passes finished so far. On the game thread, in no other call on the scene.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_audit(t: *const Recipes, rows: *const Table, seats: *const Seats) -> i64 {
    // SAFETY: see the module's; `rows` is a live table, and `seats` is what C# keeps.
    unsafe { scene().audit_recipes(&*t, &*rows, *seats) }
}

/// What the last finished pass found of the `k`th kind, -1 past the last; `name` gets what it is called and `len` how long that is.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_audited(k: i32, name: *mut *const u8, len: *mut i32) -> i32 {
    // SAFETY: on the game thread; a negative kind is past the last.
    let Some((called, found)) = (unsafe { scene().audited_recipes(k as usize) }) else { return -1 };
    // SAFETY: see the module's.
    unsafe {
        name.write(called.as_ptr());
        len.write(called.len() as i32);
    }
    found
}

/// A frame has passed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_pump(t: *mut Recipes) {
    // SAFETY: see the module's.
    unsafe { &mut *t }.pump();
}

/// The parts that draw recipe `r`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_users(t: *const Recipes, r: i32) -> i32 {
    // SAFETY: see the module's.
    usize::try_from(r).map_or(0, |r| unsafe { &*t }.slots().users_of(r) as i32)
}

/// For a check, a list in its order: 0 the texture slots that wait, 1 the recipes refused a texture, 2 the recipes under diffuse
/// `at`, 3 those that are to go.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_list(t: *const Recipes, which: i32, at: i32, out: *mut i32, len: i32) -> i32 {
    // SAFETY: see the module's.
    let t = unsafe { &*t };
    // SAFETY: see the module's.
    unsafe {
        match which {
            0 => list(t.tex_waits().iter().map(|&o| o as usize), out, len),
            1 => list(t.refused().iter().map(|&r| r as usize), out, len),
            2 => list(t.under_diffuse(at.max(0) as usize), out, len),
            _ => list((0..t.slots().high()).filter(|&r| t.slots().is_orphan(r)), out, len),
        }
    }
}

/// For a check, the text of a material's name: the `at`th there is, or, `of_recipe`, the one recipe `at` is drawn under. Answers
/// its length, 0 for one no recipe is drawn under, -1 past the last.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_name(t: *const Recipes, at: i32, of_recipe: i32, out: *mut u16, len: i32) -> i32 {
    // SAFETY: see the module's.
    let t = unsafe { &*t };
    let Ok(at) = usize::try_from(at) else { return -1 };
    let text = if of_recipe != 0 {
        t.name_of(at)
    } else {
        match t.name_at(at) {
            Some((text, true)) => text,
            Some(_) => return 0,
            None => return -1,
        }
    };
    // SAFETY: see the module's.
    let out = unsafe { room(out, len) };
    out.iter_mut().zip(text).for_each(|(to, &c)| *to = c);
    text.len() as i32
}

/// For a check: every recipe and count aside, and an empty table in the same place; `had` puts back what this answered. No
/// recipe is held at either time.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_set_aside(t: *mut Recipes, had: *mut Recipes) -> *mut Recipes {
    // SAFETY: see the module's.
    let t = unsafe { &mut *t };
    if had.is_null() {
        return Box::into_raw(Box::new(t.set_aside()));
    }
    // SAFETY: what an earlier call answered, given back once.
    t.put_back(*unsafe { Box::from_raw(had) });
    core::ptr::null_mut()
}

/// For a check: recipe `r`'s flags, and with `feat` not 0 what a content pair's record reads of it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_put_for_check(t: *mut Recipes, r: i32, flags: u16, feat: i32, row: i32) {
    use cx_core::graphics::tex_slots::shared::Cell;
    // SAFETY: see the module's.
    let t = unsafe { &*t };
    let (Some(r), c) = (t.held(r), t.lent()) else { return };
    c.flags[r].set(flags);
    if feat != 0 {
        Cell::set(&c.feat_f[r][0], (feat as f32).to_bits());
        Cell::set(&c.feat_f[r][2], (row as f32).to_bits());
    }
}

/// For a check: recipe `r` was refused a texture when its slot had generation `generation`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_recipes_refuse_for_check(t: *mut Recipes, r: i32, generation: u32) {
    // SAFETY: see the module's.
    let t = unsafe { &mut *t };
    if let Some(r) = t.held(r) {
        t.refuse_under(r, generation);
    }
}

#[cfg(test)]
mod tests;
