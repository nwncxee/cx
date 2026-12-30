//! What the player would see missing: the textures still on their way that something near the player draws with. The picture of an area
//! load stays for them ([`load_wait`](crate::services::load_wait)), and they are the next to load.
//!
//! The diffuse alone counts. Without it a surface is a blank; without a normal or a glow map it is its own picture, a little flatter
//! until the map lands.

use alloc::vec::Vec;

use super::{Of, Scene};
use crate::alloy::db::arena::layout::sqrt;
use crate::alloy::db::recipes::Recipes;
use crate::alloy::db::scene_db::clamp_part_range;
use crate::alloy::db::seats::Seats;
use crate::graphics::tex_slots::shared::Cell;

/// How far from the player a thing still counts, in metres: three tiles, about the ground that a camera above the player shows ahead
/// of them. What stands further off is small on the screen, and loads behind it.
pub const REACH: f32 = 30.0;

/// A texture on its way, and the metres from the player to the nearest thing that draws with it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Missing {
    pub id: u32,
    pub away: f32,
}

/// Fills `out` with every texture that `loading` says is on its way and that a seated part within [`REACH`] of `from` draws with,
/// the nearest first.
pub fn missing(db: &impl Scene, seats: &Seats, recipes: &Recipes, loading: impl Fn(u32) -> bool, from: [f32; 3], out: &mut Vec<Missing>) {
    out.clear();
    let textures = &recipes.lent().textures;
    for o in (0..db.high(Of::Objects)).filter(|&o| db.lives(Of::Objects, o)) {
        let it = db.object(o);
        let away = to_ball(it.sphere, from);
        if away > REACH || !db.is_world(it.scene) {
            continue;
        }
        let parts = clamp_part_range(it.first, it.count, seats.parts() as i32);
        for part in parts.first..parts.first + parts.count {
            let Some(slot) = seats.held(db, part as usize) else { continue };
            let id = match db.own_diffuse(part as usize) {
                0 => recipes.held(seats.recipe_at(slot)).map_or(0, |r| textures[r][0].get()),
                own => own,
            };
            if id != 0 && loading(id) {
                out.push(Missing { id, away });
            }
        }
    }
    out.sort_unstable_by(|a, b| a.id.cmp(&b.id).then(a.away.total_cmp(&b.away)));
    out.dedup_by_key(|m| m.id);
    out.sort_unstable_by(|a, b| a.away.total_cmp(&b.away));
}

/// Metres from `from` to a ball, 0 inside it.
fn to_ball([x, y, z, radius]: [f32; 4], from: [f32; 3]) -> f32 {
    let [dx, dy, dz] = [x - from[0], y - from[1], z - from[2]];
    (sqrt(dx * dx + dy * dy + dz * dz) - radius).max(0.0)
}
