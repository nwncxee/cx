//! C ABI over `cx_core::ui::load_picture`: when `GuiPassVk` keeps the game's loading picture for the cover.

use cx_core::ui::load_picture::{LoadPicture, NOTHING};

/// [`LoadPicture::frame`]. A null or misaligned state changes nothing and answers [`NOTHING`].
///
/// # Safety
/// `st` writable for one value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_load_picture_frame(st: *mut LoadPicture, panel: u64, waiting: u8, can_follow: u8, covered: u8) -> u8 {
    if st.is_null() || !st.is_aligned() {
        return NOTHING;
    }
    let s = unsafe { &mut *st };
    s.frame(panel, waiting != 0, can_follow != 0, covered != 0)
}

/// The byte size of the state C# mirrors.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_load_picture_abi_size() -> usize {
    size_of::<LoadPicture>()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::ui::load_picture::{DROP, KEEP};

    #[test]
    fn a_bad_pointer_changes_nothing_and_a_good_one_steps() {
        assert_eq!(unsafe { cxrs_ui_load_picture_frame(core::ptr::null_mut(), 7, 1, 1, 1) }, NOTHING);
        let mut s = LoadPicture::default();
        let off = (&raw mut s).cast::<u8>().wrapping_add(1).cast::<LoadPicture>();
        assert_eq!(unsafe { cxrs_ui_load_picture_frame(off, 7, 1, 1, 1) }, NOTHING);
        assert_eq!(s, LoadPicture::default());
        assert_eq!(unsafe { cxrs_ui_load_picture_frame(&mut s, 7, 1, 1, 1) }, KEEP);
        assert_eq!(unsafe { cxrs_ui_load_picture_frame(&mut s, 0, 0, 1, 0) }, DROP);
        assert_eq!(cxrs_ui_load_picture_abi_size(), 16);
    }
}
