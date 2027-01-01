//! Live owner of the snow in the area the player is in (`cx_core::alloy::pass::env::snow_area::SnowArea`): one per client,
//! fed by the content's `cx_snow.2da` and the server's `snow.*` policy lines, and asked once a frame. Nothing here logs: a
//! refusal goes back to the caller.

use alloc::string::String;

use cx_core::alloy::pass::env::snow_area::{SnowArea, SnowAreaIn, SnowAreaNow};

use crate::platform::sync::{LazyGlobal, SpinMutex};

static STATE: LazyGlobal<SpinMutex<SnowAreaState>> = LazyGlobal::new();

/// The service's one lifetime owner.
#[derive(Default)]
struct SnowAreaState {
    snow: SnowArea,
}

fn with<R>(f: impl FnOnce(&mut SnowArea) -> R) -> R {
    f(&mut STATE.get_or_init(|| SpinMutex::new(SnowAreaState::default())).lock().snow)
}

/// The content's `cx_snow.2da`, whole; no bytes where there is none. How many rows it gave.
pub fn snow_load_table(bytes: &[u8]) -> usize {
    with(|s| s.load_table(bytes))
}

/// One of the server's `snow.*` lines; an empty value releases the key. See [`SnowArea::set_line`].
pub fn snow_set_line(key: &str, value: &str) -> Result<(), String> {
    with(|s| s.set_line(key, value))
}

/// Release every `snow.*` line under `prefix`; an empty one releases all.
pub fn snow_release(prefix: &str) {
    with(|s| s.release(prefix));
}

/// How many live lines are held.
pub fn snow_held() -> usize {
    with(|s| s.held())
}

/// The snow this frame. Allocates nothing.
pub fn snow_tick(i: &SnowAreaIn) -> SnowAreaNow {
    with(|s| s.tick(i))
}
