//! C ABI for photo mode's sky animation (`cx_core::alloy::sky::photo::animate`): what the strip shows, the keys on
//! it, and one entry for every command it gives.

use cx_core::alloy::sky::photo::animate::AnimView;
use cx_host::services::alloy::sky_engine::{photo_anim_do, photo_anim_keys, photo_anim_view, photo_base_index};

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

/// The keys' times (seconds) and easings (0 smooth, 1 linear, 2 hold) in time order, up to `cap`; how many there are.
///
/// # Safety
/// `times` must be valid for writes of `cap` doubles and `eases` of `cap` bytes, for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_photo_anim_keys(times: *mut f64, eases: *mut u8, cap: usize) -> u32 {
    if times.is_null() || eases.is_null() || !times.is_aligned() || !ranges_disjoint(times, cap, eases, cap) {
        return 0;
    }
    let times = unsafe { core::slice::from_raw_parts_mut(times, cap) };
    let eases = unsafe { core::slice::from_raw_parts_mut(eases, cap) };
    photo_anim_keys(times, eases) as u32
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
        assert_eq!(size_of::<AnimView>(), 80, "the size C# reads it at");
        assert_eq!(unsafe { cxrs_photo_anim_view(core::ptr::null_mut()) }, 0);
        cxrs_photo_enter();
        cxrs_photo_set_sky(1);
        assert_eq!(cxrs_photo_anim_do(DO_PLAY, 0, 0.0), 0, "nothing plays while Animate is off");
        assert_eq!(cxrs_photo_anim_do(DO_ON, 1, 0.0), 1);
        assert_eq!(cxrs_photo_anim_do(DO_DAY_PASSES, 0, 0.0), 1);
        assert_eq!(cxrs_photo_base_index(), -1);
        let (mut times, mut eases) = ([0f64; 8], [9u8; 8]);
        assert_eq!(unsafe { cxrs_photo_anim_keys(times.as_mut_ptr(), eases.as_mut_ptr(), 8) }, 4);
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
        assert_eq!(unsafe { cxrs_photo_anim_keys(core::ptr::null_mut(), core::ptr::null_mut(), 0) }, 0);
    }
}
