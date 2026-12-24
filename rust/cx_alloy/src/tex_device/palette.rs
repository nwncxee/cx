//! The master palette: every colour a `.plt` can wear in one image, 256 rows to each of the engine's seven slots, and the
//! copies of it the passes draw with.
//!
//! **Thread:** the render thread's, which is the game's. [`PALETTE`] is held for no call out.

use alloc::alloc::{Layout, alloc_zeroed, handle_alloc_error};
use core::ptr::{addr_of_mut, null_mut};

use cx_core::alloy::assets::tables::{
    PLT_HEIGHT, PLT_MASTER_BYTES, PLT_ROW_BYTES, PLT_ROWS_PER_SLOT, PLT_SLOTS, PLT_WIDTH, plt_compose_slot, plt_row_is_graded,
};
use cx_core::graphics::vk::backend::MOVE_BACK_PERIOD;
use cx_host::platform::sync::SpinMutex;
use cx_host::services::alloy::owned_textures as table;
use cx_vk::types::{Format, ImageDescFfi, ImageId, ImageKind, ImageUse};

use super::{Host, TexDevice, image_with_room};

/// The palette as C# reads it, at one address from the first ask to the process's end.
#[repr(C)]
pub struct PaletteTable {
    /// Rows a slot's file does not fill are black.
    pub master: [u8; PLT_MASTER_BYTES],
    /// 1 for a row with an alpha between the 0.2 cut and solid.
    pub graded: [u8; PLT_HEIGHT],
    pub set: [u8; PLT_SLOTS],
    /// The bytes changed since the last [`make`].
    dirty: u8,
    /// Slots filled at least once.
    pub loaded: i32,
    /// The name draws ask for the palette by, 0 before one is made.
    pub name: u32,
    pub loads: i64,
    /// How often [`make`] had something new: a copy that holds another number is behind.
    pub sends: i64,
}

/// Lifetime owner: the process; a lost device takes only the name ([`lost`]).
struct PaletteState(*mut PaletteTable);

// SAFETY: the table is reached through the lock, and by its one thread.
unsafe impl Send for PaletteState {}

static PALETTE: SpinMutex<PaletteState> = SpinMutex::new(PaletteState(null_mut()));

/// Where the palette is.
pub fn at() -> *mut PaletteTable {
    let mut p = PALETTE.lock();
    if p.0.is_null() {
        let layout = Layout::new::<PaletteTable>();
        // SAFETY: the layout has a size, and zeroes are a table with nothing in it.
        p.0 = unsafe { alloc_zeroed(layout) }.cast();
        if p.0.is_null() {
            handle_alloc_error(layout);
        }
    }
    p.0
}

/// Runs `f` on the table, whose thread this is.
fn with<R>(f: impl FnOnce(&mut PaletteTable) -> R) -> R {
    // SAFETY: the table lives on, and C# reads it on this thread, between calls.
    f(unsafe { &mut *at() })
}

/// A palette file's texels into `slot`, turned over: the slot's first row is the image's top one.
pub fn fill(slot: i32, rgba: &[u8], w: i32, h: i32) {
    let Some(s) = usize::try_from(slot).ok().filter(|&s| s < PLT_SLOTS) else { return };
    with(|t| {
        plt_compose_slot(&mut t.master, slot, rgba, w, h);
        for r in s * PLT_ROWS_PER_SLOT..(s + 1) * PLT_ROWS_PER_SLOT {
            t.graded[r] = plt_row_is_graded(&t.master[r * PLT_ROW_BYTES..][..PLT_ROW_BYTES]).into();
        }
        t.loaded += i32::from(t.set[s] == 0);
        (t.set[s], t.dirty) = (1, 1);
        t.loads += 1;
    });
}

/// The bytes there are now are the ones to send. False when no slot was ever filled: every `.plt` would be black.
pub fn make() -> bool {
    with(|t| {
        if t.dirty == 0 && t.name != 0 {
            return true;
        }
        if t.loaded == 0 {
            return false;
        }
        if t.name == 0 {
            t.name = table::vk_alloc_name();
        }
        t.dirty = 0;
        t.sends += 1;
        true
    })
}

/// The device is gone, and the name with it.
pub fn lost() {
    with(|t| (t.name, t.dirty) = (0, 1));
}

/// One pass's image of the palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct PaletteCopy {
    pub image: ImageId,
    /// The send it holds, and the one refused last; -1 for none.
    pub sends: i64,
    pub refused: i64,
    /// The device's frame the refused one is tried again at.
    pub retry_at: i64,
}

/// Brings `copy` up to the palette.
pub fn send(dev: &dyn TexDevice, host: &dyn Host, copy: &mut PaletteCopy, label: &str) {
    let t = at();
    // SAFETY: the table lives on and only this thread writes it; nothing a device or C# is asked here does.
    let (name, sends, master) = unsafe { ((*t).name, (*t).sends, &*addr_of_mut!((*t).master)) };
    if name != 0 && sends != copy.sends {
        send_bytes(dev, host, copy, label, master, sends);
    }
}

/// `rgba`, send number `sends`, into `copy`. Refused, the copy keeps the colours it had and the send is tried again a
/// while later; a newer one waits for nothing.
pub fn send_bytes(dev: &dyn TexDevice, host: &dyn Host, copy: &mut PaletteCopy, label: &str, rgba: &[u8], sends: i64) {
    if sends == copy.refused && dev.frame() < copy.retry_at {
        return;
    }
    if copy.image.is_null() {
        let d = ImageDescFfi {
            kind: ImageKind::Tex2D as u8,
            fmt: Format::Rgba8 as u8,
            usage: (ImageUse::SAMPLED | ImageUse::COPY_DST).bits(),
            w: PLT_WIDTH as i32,
            h: PLT_HEIGHT as i32,
            d: 1,
            mips: 1,
            layers: 1,
            samples: 1,
        };
        copy.image = image_with_room(dev, host, &d, label).unwrap_or_default();
    }
    if !copy.image.is_null() && dev.upload(copy.image, 0, rgba) {
        copy.sends = sends;
    } else {
        (copy.refused, copy.retry_at) = (sends, dev.frame().saturating_add(MOVE_BACK_PERIOD));
    }
}
