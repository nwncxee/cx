//! **What an animation event sets off**: the event `Detonate` of an object is a wish to burst for each emitter of it that bursts, which the
//! next step reads and clears.

use super::mode;
use super::world::{World, index};
use crate::alloy::db::piece_links::{LinkRows, Links};

/// How deep a composition goes; whatever is deeper is a circle.
const DEPTH: usize = 8;

/// Asks the emitters of `obj` that burst to do so, and those of the pieces that were appended to it, whose parts the engine has on the same
/// object. What a reference holds is an object by itself, and has events of its own.
pub fn request_bursts<R: LinkRows>(w: &World, links: &mut Links<'_, R>, obj: u32) {
    down(w, links, obj, 0);
}

fn down<R: LinkRows>(w: &World, links: &mut Links<'_, R>, obj: u32, depth: usize) {
    if depth >= DEPTH || !w.lives(obj) {
        return;
    }
    let (first, count) = (w.obj_part_first(index(obj)), w.obj_part_count(index(obj)));
    for p in first.max(0)..first.saturating_add(count).min(w.part_count as i32) {
        let p = p as usize;
        if w.models().emitter(w.part_model(p), w.part_node(p)).is_some_and(|n| n.mode == mode::EXPLOSION) && !expanded(w, p, first) {
            w.ask_again(p, true);
        }
    }
    let mut pieces = links.pieces(obj);
    while let Some(c) = pieces.step(links) {
        let at = w.obj_attach_part(index(c));
        if usize::try_from(at).map_or(0, |at| w.part_ref_obj(at)) != c {
            down(w, links, c, depth + 1);
        }
    }
}

/// Whether part `p` came with the model of a reference, the one place where a part has another model than the one above it. The engine makes
/// such parts with no object to have events from. A part is always after the one above it.
fn expanded(w: &World, p: usize, first: i32) -> bool {
    let mut c = p;
    loop {
        let above = w.part_parent(c);
        if above < first || above >= c as i32 || above < 0 {
            return false;
        }
        if w.part_model(above as usize) != w.part_model(c) {
            return true;
        }
        c = above as usize;
    }
}
