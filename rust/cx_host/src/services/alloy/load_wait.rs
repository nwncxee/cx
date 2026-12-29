//! The wait of an area load for what is missing near the player ([`cx_core::services::load_wait`]): the one there is, and what it
//! counts. The textures it counts are the next to load.
//!
//! **Threads:** the game thread makes every call.

use alloc::vec::Vec;

use cx_core::alloy::db::fold::near::{Missing, REACH};
use cx_core::alloy::db::recipes::Recipes;
use cx_core::services::load_wait::{LoadWait, Seen, Waits};

use super::seats::SeatDesk;
use super::{load_builds, tex_workers, textures};
use crate::platform::clock::monotonic_ms;
use crate::platform::sync::SpinMutex;

/// Milliseconds from one walk over what is near to the next. In between only what the last one found is asked after.
const WALK_MS: u64 = 200;
/// The textures of what is this near, in metres, load before those of what is further off: the tiles round the player's own, and
/// the ring round those.
const RINGS: [f32; 3] = [REACH, 20.0, 10.0];

struct LoadWaitState {
    wait: LoadWait,
    /// What the last walk found and has not landed since, the nearest first.
    missing: Vec<Missing>,
    walked: u64,
    ids: Vec<u32>,
}

static WAIT: SpinMutex<LoadWaitState> =
    SpinMutex::new(LoadWaitState { wait: LoadWait::new(), missing: Vec::new(), walked: 0, ids: Vec::new() });

impl LoadWaitState {
    /// Brings `missing` up to date, and puts what is in it ahead of the other textures.
    fn look(&mut self, scene: Option<(&SeatDesk, &Recipes)>, from: [f32; 3], now: u64) {
        let had = !self.missing.is_empty();
        self.missing.retain(|m| textures::loading(m.id));
        let all_in = had && self.missing.is_empty();
        if !all_in && now.saturating_sub(self.walked) < WALK_MS {
            return;
        }
        self.walked = now;
        self.missing.clear();
        let Some((desk, recipes)) = scene else { return };
        desk.missing(recipes, from, &mut self.missing);
        let work = &mut tex_workers::gate().work;
        for ring in RINGS {
            self.ids.clear();
            self.ids.extend(self.missing.iter().take_while(|m| m.away <= ring).map(|m| m.id));
            work.prefer(&self.ids);
        }
    }
}

/// See [`LoadWait::arm`].
pub fn arm() {
    let mut s = WAIT.lock();
    s.wait.arm();
    s.missing.clear();
    s.walked = 0;
}

/// See [`LoadWait::end`].
pub fn end() {
    WAIT.lock().wait.end();
}

/// See [`LoadWait::owed`].
pub fn owed() -> bool {
    WAIT.lock().wait.owed()
}

/// One frame: `placed` and `picture` as in [`Seen`], the player at `from`, and the wait's most in seconds. `scene` is none where
/// nothing is drawn from its tables, and no texture is missing there.
pub fn step(scene: Option<(&SeatDesk, &Recipes)>, placed: bool, picture: bool, from: [f32; 3], most: i32) -> Waits {
    let mut s = WAIT.lock();
    if !s.wait.going() && !(placed && s.wait.owed()) {
        return Waits::default();
    }
    let now = monotonic_ms();
    s.look(scene, from, now);
    let seen = Seen {
        now,
        placed,
        picture,
        textures: s.missing.len() as i32,
        builds: load_builds::so_far(),
        filed: tex_workers::gate().work.filed(),
        most: u64::try_from(most).unwrap_or(0) * 1000,
    };
    s.wait.step(&seen)
}
