//! The textures that move, once a frame: each flipbook's cell and each ripple's warp that is due, onto the image its slot
//! draws, so no handle a record holds changes.
//!
//! **Thread:** the render thread's, which also ends a slot's motion: nothing else lets go of a sheet or a ripple meanwhile.
//! The slots' lock is held for one look at a time and never over a call to the device.

use core::sync::atomic::Ordering::Relaxed;

use cx_core::graphics::tex_motion::{Ripple, Sheet};
use cx_host::services::alloy::owned_textures as table;
use cx_host::services::alloy::textures::{lent, slots};
use cx_vk::types::ImageId;

use super::TexDevice;

/// What a step came to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Moved {
    /// Cells and warps shown.
    pub cells: i32,
    pub warps: i32,
    /// The device would not take one, and has said why.
    pub refused: i32,
}

/// `name`'s image. One that waits for room has none, and is neither marked drawn nor wanted back: it goes on waiting.
fn target(dev: &dyn TexDevice, name: u32) -> Option<ImageId> {
    let image = ImageId(table::vk_resident_image(name));
    (!image.is_null() && dev.key() != 0).then_some(image)
}

/// A level onto `image`, and its mips after.
fn show(dev: &dyn TexDevice, image: ImageId, level: &[u8], mip: bool, done: &mut Moved) {
    if !dev.upload(image, 0, level) {
        done.refused = 1;
    } else if mip {
        dev.generate_mips(image);
    }
}

/// Cell `frame` of `sheet` into `name`'s image.
pub fn show_cell(dev: &dyn TexDevice, name: u32, sheet: &mut Sheet, frame: i32, done: &mut Moved) {
    let Some(image) = target(dev, name) else { return };
    let mip = sheet.mip;
    show(dev, image, sheet.cell(frame), mip, done);
    done.cells += 1;
}

/// `ripple` as it stands into `name`'s image.
pub fn show_warp(dev: &dyn TexDevice, name: u32, ripple: &mut Ripple, done: &mut Moved) {
    let Some(image) = target(dev, name) else { return };
    let mip = ripple.mip;
    show(dev, image, ripple.warp(), mip, done);
    done.warps += 1;
}

/// Moves every flipbook on by `cycles` seconds and every ripple by `ripples`.
pub fn step(dev: &dyn TexDevice, cycles: f32, ripples: f32) -> Moved {
    let mut done = Moved::default();
    let mut at = lent().head.cycling.load(Relaxed);
    while let Some(due) = { slots().next_flipbook(&mut at, cycles) } {
        // SAFETY: the slot owns it, and only this thread ends a slot's motion.
        show_cell(dev, due.name, unsafe { &mut *due.sheet }, due.frame, &mut done);
    }
    let mut at = lent().head.rippling.load(Relaxed);
    while let Some(due) = { slots().next_ripple(&mut at, ripples) } {
        // SAFETY: as above.
        let ripple = unsafe { &mut *due.ripple };
        if due.wave != 0 {
            ripple.wave();
        }
        if due.warp != 0 {
            show_warp(dev, due.name, ripple, &mut done);
        }
    }
    done
}
