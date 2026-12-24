//! C ABI for photo mode's animation (`cx_core::alloy::sky::photo::animate`): what the strip shows, the keys on its
//! tracks, one entry for every command it gives, the easing curves, and what the camera's and picture's tracks draw.

use cx_core::alloy::sky::photo::animate::AnimView;
use cx_core::alloy::sky::timeline::{curve_at, curve_of};
use cx_core::camera::film::PIC_SLOTS;
use cx_host::services::alloy::sky_engine::{
    photo_anim_do, photo_anim_keys, photo_anim_set_curve, photo_anim_view, photo_base_index, photo_picture,
};
use cx_host::services::camera::free_cam;

use crate::ranges_disjoint;

/// The animation's state into `out`; 0 for a null or misaligned one.
///
/// # Safety
/// `out` must be valid for writes of one `AnimView` for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_photo_anim_view(out: *mut AnimView) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    unsafe { out.write(photo_anim_view()) };
    1
}

/// Track `lane`'s (0 sky, 1 camera, 2 picture) keys' times (seconds) and easings (0 smooth, 1 linear, 2 hold, 3 a curve
/// of their own) in time order, up to `cap`; how many were written.
///
/// # Safety
/// `times` must be valid for writes of `cap` doubles and `eases` of `cap` bytes, for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_photo_anim_keys(lane: u32, times: *mut f64, eases: *mut u8, cap: usize) -> u32 {
    if times.is_null() || eases.is_null() || !times.is_aligned() || !ranges_disjoint(times, cap, eases, cap) {
        return 0;
    }
    let times = unsafe { core::slice::from_raw_parts_mut(times, cap) };
    let eases = unsafe { core::slice::from_raw_parts_mut(eases, cap) };
    photo_anim_keys(lane, times, eases) as u32
}

/// The selected key's way to the next one becomes the curve with these handles; 0 with no key selected.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_anim_set_curve(x1: f32, y1: f32, x2: f32, y2: f32) -> u8 {
    u8::from(photo_anim_set_curve([x1, y1, x2, y2]))
}

/// A curve's line: how far along the change is at `n` even steps of the time, first and last step included; 0 for a
/// null or misaligned `out` or fewer than two steps.
///
/// # Safety
/// `out` must be valid for writes of `n` floats for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_photo_curve_line(x1: f32, y1: f32, x2: f32, y2: f32, out: *mut f32, n: usize) -> u8 {
    if out.is_null() || !out.is_aligned() || n < 2 {
        return 0;
    }
    let curve = curve_of([x1, y1, x2, y2]);
    let out = unsafe { core::slice::from_raw_parts_mut(out, n) };
    for (i, o) in out.iter_mut().enumerate() {
        *o = curve_at(&curve, i as f64 / (n - 1) as f64) as f32;
    }
    1
}

/// The picture's six values (`film::PIC_*`) as this frame draws them: 0 outside photo mode, 1 inside it, 2 when the
/// focus and blur are also in use.
///
/// # Safety
/// `out` must be valid for writes of six floats for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_photo_picture(out: *mut f32) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    let Some((pic, blurs)) = photo_picture() else { return 0 };
    unsafe { core::slice::from_raw_parts_mut(out, PIC_SLOTS) }.copy_from_slice(&pic.0);
    1 + u8::from(blurs)
}

/// The camera's path on the screen as `cap` x, y pairs in window pixels, evenly spaced in time, NaN where it is behind
/// the camera; 0 when there is no path to draw.
///
/// # Safety
/// `out` must be valid for writes of `cap` float pairs for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_photo_path_screen(out: *mut [f32; 2], cap: usize) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    u8::from(free_cam::path_on_screen(unsafe { core::slice::from_raw_parts_mut(out, cap) }))
}

/// The camera keys' places on the screen, as [`cxrs_photo_path_screen`]; how many were written.
///
/// # Safety
/// `out` must be valid for writes of `cap` float pairs for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_photo_path_keys(out: *mut [f32; 2], cap: usize) -> u32 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    free_cam::keys_on_screen(unsafe { core::slice::from_raw_parts_mut(out, cap) }) as u32
}

/// One command (`animate::DO_*`, with `arg` and `v` as it says): 1 done, 0 refused, 2 when run time has nothing to
/// move because the sun, moon and stars are placed by hand.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_anim_do(cmd: u32, arg: i32, v: f64) -> u8 {
    photo_anim_do(cmd, arg, v)
}

/// The index of the look the tab draws over (`cxrs_photo_look_text`'s `i`), -1 for the server's sky: what plays goes from
/// look to look by itself. Allocates nothing.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_base_index() -> i32 {
    photo_base_index()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alloy::photo_mode::{cxrs_photo_enter, cxrs_photo_flush, cxrs_photo_leave, cxrs_photo_set_scene, cxrs_photo_set_sky};
    use cx_core::alloy::sky::photo::animate::*;

    fn view() -> AnimView {
        let mut v = AnimView::default();
        assert_eq!(unsafe { cxrs_photo_anim_view(&mut v) }, 1);
        v
    }

    #[test]
    fn a_day_is_made_played_edited_and_dropped_through_the_c_abi() {
        let _lock = crate::alloy::sky_engine::SKY_TEST_LOCK.lock();
        assert_eq!(size_of::<AnimView>(), 152, "the size C# reads it at");
        assert_eq!(unsafe { cxrs_photo_anim_view(core::ptr::null_mut()) }, 0);
        cxrs_photo_enter();
        cxrs_photo_set_sky(1);
        assert_eq!(cxrs_photo_anim_do(DO_PLAY, 0, 0.0), 0, "nothing plays while Animate is off");
        assert_eq!(cxrs_photo_anim_do(DO_ON, 1, 0.0), 1);
        assert_eq!(cxrs_photo_anim_do(DO_DAY_PASSES, 0, 0.0), 1);
        assert_eq!(cxrs_photo_base_index(), -1);
        let (mut times, mut eases) = ([0f64; 8], [9u8; 8]);
        assert_eq!(unsafe { cxrs_photo_anim_keys(LANE_SKY, times.as_mut_ptr(), eases.as_mut_ptr(), 8) }, 4);
        assert_eq!((times[1], times[3], eases[3], eases[4]), (15.0, 45.0, 0, 9));
        cxrs_photo_flush(10.0);
        cxrs_photo_flush(10.2);
        let v = view();
        assert!(v.state == PLAYING && v.head > 0.19 && v.head < 0.21 && v.sel == -1, "{v:?}");
        // an edit while it plays pauses it and makes a key where the player saw it
        assert_eq!(cxrs_photo_set_scene(7, 0.5), 1);
        let v = view();
        assert!(v.state == PAUSED && v.keys == 5 && v.sel == 1, "{v:?}");
        assert_eq!(cxrs_photo_anim_do(999, 0, 0.0), 0);
        assert_eq!(cxrs_photo_anim_do(DO_CLEAR, 0, 0.0), 1);
        assert_eq!(cxrs_photo_anim_do(DO_MOTION, 0, 1.0), 1);
        assert_eq!(cxrs_photo_anim_do(DO_ON, 0, 0.0), 1);
        cxrs_photo_flush(10.3);
        cxrs_photo_leave(10.4);
        cxrs_photo_set_sky(0);
        assert_eq!(unsafe { cxrs_photo_anim_keys(LANE_SKY, core::ptr::null_mut(), core::ptr::null_mut(), 0) }, 0);
    }

    #[test]
    fn a_curve_is_drawn_and_set_through_the_c_abi() {
        let _lock = crate::alloy::sky_engine::SKY_TEST_LOCK.lock();
        let mut line = [9.0f32; 5];
        assert_eq!(unsafe { cxrs_photo_curve_line(0.25, 0.25, 0.75, 0.75, line.as_mut_ptr(), 5) }, 1);
        for (i, y) in line.iter().enumerate() {
            assert!((y - i as f32 / 4.0).abs() < 1e-3, "handles on the diagonal draw it: {line:?}");
        }
        assert_eq!(unsafe { cxrs_photo_curve_line(0.0, 0.0, 1.0, 1.0, line.as_mut_ptr(), 1) }, 0);
        cxrs_photo_enter();
        assert_eq!(cxrs_photo_anim_do(DO_ON, 1, 0.0), 1);
        assert_eq!(cxrs_photo_anim_set_curve(0.1, 1.5, 0.9, 1.0), 0, "no key is selected");
        assert_eq!(cxrs_photo_anim_do(DO_CAM_NEXT, 0, 0.0), 1);
        assert_eq!(cxrs_photo_anim_do(DO_CAM_NEXT, 0, 4.0), 1);
        assert_eq!(cxrs_photo_anim_set_curve(0.1, 1.5, 0.9, 1.0), 1);
        let v = view();
        assert_eq!((v.lane, v.cam_keys, v.sel_curve), (LANE_CAM, 2, [0.1, 1.5, 0.9, 1.0]), "{v:?}");
        assert_eq!(cxrs_photo_anim_do(DO_CLEAR, 0, 0.0), 1);
        assert_eq!(cxrs_photo_anim_do(DO_ON, 0, 0.0), 1);
        cxrs_photo_leave(20.0);
        let mut pic = [0.0f32; 6];
        assert_eq!(unsafe { cxrs_photo_picture(pic.as_mut_ptr()) }, 0, "outside photo mode the picture is the game's");
        assert_eq!(unsafe { cxrs_photo_picture(core::ptr::null_mut()) }, 0);
    }
}
