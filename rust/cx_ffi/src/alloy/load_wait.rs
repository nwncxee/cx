//! C ABI of `cx_host`'s `load_wait`, C# side `managed/Alloy/Core/LoadProgress.cs`.

use cx_core::alloy::db::recipes::Recipes;
use cx_core::services::load_wait::Waits;
use cx_host::services::alloy::load_wait;
use cx_host::services::alloy::seats::SeatDesk;

/// An area is loaded, and is about to be shown.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_load_wait_arm() {
    load_wait::arm();
}

/// It is over, or does not come to be.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_load_wait_end() {
    load_wait::end();
}

/// 1 from the one call to the other, or until a step says that it is over.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_load_wait_owed() -> u8 {
    load_wait::owed().into()
}

/// One frame of it into `out`; see [`load_wait::step`]. `desk` and `recipes` are both null where nothing is drawn from them.
///
/// # Safety
/// `desk` is what `cxrs_seats_new` answered and `recipes` what `cxrs_recipes_new` did, neither given back. `from` holds three
/// numbers, `out` has room for its answer, and the game thread makes the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_load_wait_step(
    desk: *const SeatDesk, recipes: *const Recipes, placed: u8, picture: u8, from: *const [f32; 3], most: i32, out: *mut Waits,
) {
    // SAFETY: as said.
    unsafe {
        let scene = desk.as_ref().zip(recipes.as_ref());
        out.write(load_wait::step(scene, placed != 0, picture != 0, *from, most));
    }
}

/// Bytes of [`Waits`], for C#'s mirror of it.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_load_wait_size() -> usize {
    size_of::<Waits>()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(placed: u8, most: i32) -> Waits {
        let mut out = Waits::default();
        // SAFETY: nothing is drawn from the tables, and the rest is there.
        unsafe { cxrs_load_wait_step(core::ptr::null(), core::ptr::null(), placed, 1, &[0.0; 3], most, &mut out) };
        out
    }

    /// The one test of the live wait: tests share the process, and so the draws that wait for a build. What those do to it is
    /// `LoadWaitSelfCheck`'s to show, in C#.
    #[test]
    fn a_wait_is_owed_from_the_call_that_arms_it_to_the_one_that_ends_it() {
        assert_eq!((step(1, 20), cxrs_load_wait_owed()), (Waits::default(), 0), "nobody armed it");
        cxrs_load_wait_arm();
        assert_eq!((step(0, 20), cxrs_load_wait_owed()), (Waits::default(), 1), "the area is not shown yet");
        cxrs_load_wait_end();
        assert_eq!((step(1, 20), cxrs_load_wait_owed()), (Waits::default(), 0));
        for most in [0, -1] {
            cxrs_load_wait_arm();
            assert_eq!((step(1, most).stays, cxrs_load_wait_owed()), (0, 0), "at most {most} s");
        }
        assert_eq!(cxrs_load_wait_size(), 20);
    }
}
