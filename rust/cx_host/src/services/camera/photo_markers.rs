//! Photo mode keeps the game's own markers out of the picture (`photo.hidemarkers`): the ring where the character
//! walks to, and the rings round the creature or object an action is queued on.
//!
//! The game puts a marker in the scene when an action is queued and takes it out when the action is done, so two hooks
//! refuse new ones while hidden, and one refresh per change removes or restores those of the actions already queued.

use core::ffi::c_void;
use core::sync::atomic::AtomicPtr;

use crate::engine::engine_gen::views::{CClientExoApp, CGuiInGame};
use crate::engine::engine_gen::{SymId, fns};
use crate::platform::sync::SpinMutex;
use crate::runtime::service::HostContext;
use crate::services::camera::free_cam;
use crate::services::{read_trampoline, require_syms, store_trampoline};

static SHOW_MARKER_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SHOW_RING_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

struct MarkerState {
    /// Both hooks are in.
    armed: bool,
    /// What the scene was last brought to.
    hidden: bool,
}

impl MarkerState {
    /// The state to bring the scene to, or `None` when it is there already.
    fn follow(&mut self, want: bool) -> Option<bool> {
        if !self.armed || self.hidden == want {
            return None;
        }
        self.hidden = want;
        Some(want)
    }
}

static STATE: SpinMutex<MarkerState> = SpinMutex::new(MarkerState { armed: false, hidden: false });

unsafe extern "C" fn on_show_marker(button: isize) {
    if free_cam::markers_off() {
        return;
    }
    if let Some(orig) = unsafe { read_trampoline::<fns::ActionQueueShowMarkerFn>(&SHOW_MARKER_ORIG) } {
        unsafe { orig(button) };
    }
}

unsafe extern "C" fn on_show_ring(internal: isize, x: f32, y: f32, z: f32, show: i32) {
    let show = if free_cam::markers_off() { 0 } else { show };
    if let Some(orig) = unsafe { read_trampoline::<fns::ShowWalkRingFn>(&SHOW_RING_ORIG) } {
        unsafe { orig(internal, x, y, z, show) };
    }
}

/// Follows photo mode and the setting, between two frames: the refresh destroys and makes scene objects.
pub fn frame_end() {
    // the lock is let go here: the refresh runs the hooks above
    let Some(hide) = STATE.lock().follow(free_cam::markers_off()) else {
        return;
    };
    let app = crate::services::camera::service::app();
    if app == 0 || crate::services::camera::service::module() == 0 {
        return;
    }
    unsafe {
        let internal = CClientExoApp::new(app).internal();
        if internal.is_null() {
            return;
        }
        let gui: CGuiInGame = internal.in_game_gui();
        if !gui.is_null() {
            let queue = gui.action_queue_panel();
            if !queue.is_null() {
                queue.action_queue_refresh_markers();
            }
        }
        // a ring just clicked has no queued action yet, so the refresh above does not know it
        let ring = internal.walk_ring();
        if hide && !ring.is_null() {
            ring.attach_to_scene(0);
        }
    }
}

/// Both hooks or neither: photo mode works without them, with the markers in the picture.
pub fn init(ctx: &mut HostContext<'_>) {
    if !require_syms(
        ctx,
        &[SymId::ActionQueueShowMarker, SymId::ActionQueueRefreshMarkers, SymId::ShowWalkRing],
        "PhotoMode.markers",
    ) || !ctx.builds.require_classes(&["CPanelActionQueue"])
    {
        return;
    }
    let marker = ctx.hooks.install_sym(SymId::ActionQueueShowMarker, on_show_marker as *const () as usize as isize);
    let ring = ctx.hooks.install_sym(SymId::ShowWalkRing, on_show_ring as *const () as usize as isize);
    let marker_ok = store_trampoline(&SHOW_MARKER_ORIG, marker);
    let ring_ok = store_trampoline(&SHOW_RING_ORIG, ring);
    STATE.lock().armed = marker_ok && ring_ok;
    if !(marker_ok && ring_ok) {
        ctx.log.info("PhotoMode.markers: a hook was refused -- walk and target rings may stay in the picture");
    }
}

#[cfg(test)]
mod tests {
    use super::MarkerState;

    #[test]
    fn the_scene_is_touched_once_per_change_and_never_without_the_hooks() {
        let mut s = MarkerState { armed: false, hidden: false };
        assert_eq!(s.follow(true), None, "no hooks, nothing to refresh");
        s.armed = true;
        assert_eq!(s.follow(false), None);
        assert_eq!(s.follow(true), Some(true));
        assert_eq!(s.follow(true), None);
        assert_eq!(s.follow(false), Some(false));
        assert_eq!(s.follow(false), None);
    }
}
