//! A decoded picture onto the device under a name of its own: at once, or over the transfer lane, which finishes later.
//!
//! **Thread:** the render thread's, and [`MOVING`] is held for no call out, as [`super::MIRROR`] is.

use alloc::boxed::Box;
use alloc::format;
use alloc::vec;
use alloc::vec::Vec;

use cx_core::alloy::tex_owned::{VK_FMT_UNKNOWN, vk_pack_cell, vk_pack_stride};
use cx_core::graphics::tex_upload::{Picture, Plan, plan};
use cx_host::platform::sync::SpinMutex;
use cx_host::services::alloy::owned_textures as table;
use cx_vk::types::{Format, SamplerDescFfi};

use super::{Ask, Host, MIRROR, Made, TexDevice, begin, create, forget, from_vk_fmt, generate_mips, refuse, seat, upload};

/// A picture to put under `gl`, which holds nothing yet.
#[derive(Clone, Copy)]
pub struct Job<'a> {
    pub gl: u32,
    pub picture: Picture,
    /// The picture's bytes, all of them.
    pub texels: &'a [u8],
    pub sampler: SamplerDescFfi,
    pub label: &'a str,
}

/// What became of a [`Job`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Went {
    /// Every texel is on the device, or waits in memory for room there.
    Up,
    /// Vulkan has no format for it.
    NoFormat,
    /// Its bytes do not hold the picture they are said to.
    Short,
    /// The device made no image for it.
    Refused,
    /// The device would not take this level; nothing is left of the image.
    Level(i32),
    /// The lane has it: [`complete`] seats it once its transfer is done.
    Moving,
    /// The lane has no room now; nothing is left of the image.
    NoStaging,
}

/// An image whose texels are on their way.
struct Moving {
    tag: u32,
    gl: u32,
    fmt: Format,
    size: [i32; 3],
    grey: bool,
    sampler: SamplerDescFfi,
    label: Box<str>,
    made: Made,
}

/// The images on their way on one device.
struct MovingState(Vec<Moving>);

/// Lifetime owner: the device the lane is on ([`drop_moving`]).
static MOVING: SpinMutex<MovingState> = SpinMutex::new(MovingState(Vec::new()));

impl<'a> Job<'a> {
    fn ask(&self, p: &Plan) -> Ask<'a> {
        Ask {
            gl: self.gl,
            fmt: from_vk_fmt(p.fmt),
            w: self.picture.w,
            h: self.picture.h,
            mips: p.mips,
            grey: p.grey,
            sampler: self.sampler,
            label: self.label,
        }
    }

    /// The plan, once it is one the device can be asked for.
    fn planned(&self, host: &dyn Host) -> Result<Plan, Went> {
        let bytes = self.texels.len();
        let p = plan(&Picture { bytes: bytes as i64, ..self.picture });
        if p.fmt == VK_FMT_UNKNOWN {
            refuse(host, &format!("{}: GL format 0x{:x}", self.label, self.picture.gl_fmt));
            return Err(Went::NoFormat);
        }
        if !p.fits {
            refuse(host, &format!("{}: {bytes} bytes", self.label));
            return Err(Went::Short);
        }
        Ok(p)
    }

    fn level(&self, p: &Plan, l: i32) -> &'a [u8] {
        &self.texels[p.at[l as usize] as usize..p.at[l as usize + 1] as usize]
    }

    /// The one level of a sheet's first cell, or of three bytes to the texel, as the device takes it.
    fn packed(&self) -> Vec<u8> {
        let Picture { w, h, channels, row, .. } = self.picture;
        let mut out = vec![0; w as usize * h as usize * usize::from(vk_pack_stride(channels, false).0)];
        vk_pack_cell(self.texels, if row > 0 { row } else { w }, 0, 0, w, h, channels, false, &mut out);
        out
    }
}

/// The picture's levels under its name, and the rest mipped from them. One image for the whole chain, then one level at a
/// time and never respecified: a mip read after that returned undefined pixels on one driver.
pub fn put(dev: &dyn TexDevice, host: &dyn Host, j: &Job<'_>) -> Went {
    let p = match j.planned(host) {
        Ok(p) => p,
        Err(why) => return why,
    };
    let packed = p.pack.then(|| j.packed());
    if create(dev, host, &j.ask(&p)).is_null() && !table::vk_has(j.gl) {
        return Went::Refused;
    }
    for l in 0..p.given {
        if !upload(dev, j.gl, l, packed.as_deref().unwrap_or_else(|| j.level(&p, l))) {
            forget(dev, j.gl);
            return Went::Level(l);
        }
    }
    if p.mips > p.given {
        generate_mips(dev, j.gl);
    }
    Went::Up
}

/// Can the lane take it: does every level come with the picture and go up as it is?
pub fn whole(p: &Picture) -> bool {
    plan(p).whole()
}

/// The picture staged for the lane under `tag`, [`Went::Up`] when it waits for room in memory instead. Asked of a [`whole`]
/// picture only.
pub fn put_later(dev: &dyn TexDevice, host: &dyn Host, j: &Job<'_>, tag: u32) -> Went {
    let p = match j.planned(host) {
        Ok(p) => p,
        Err(why) => return why,
    };
    let ask = j.ask(&p);
    let made = begin(dev, host, &ask);
    if made.parked != 0 {
        for l in 0..p.mips {
            if !upload(dev, j.gl, l, j.level(&p, l)) {
                forget(dev, j.gl);
                return Went::Level(l);
            }
        }
        return Went::Up;
    }
    if made.image.is_null() {
        return Went::Refused;
    }
    if !(0..p.mips).all(|l| dev.stage(made.image, l, j.level(&p, l))) {
        dev.cancel(made.image);
        dev.drop_image(made.image);
        return Went::NoStaging;
    }
    let Ask { gl, fmt, w, h, mips, grey, sampler, label } = ask;
    MOVING.lock().0.push(Moving { tag, gl, fmt, size: [w, h, mips], grey, sampler, label: label.into(), made });
    dev.tag(tag);
    Went::Moving
}

fn arrived(tag: u32) -> Option<Moving> {
    let m = &mut MOVING.lock().0;
    let at = m.iter().position(|m| m.tag == tag)?;
    Some(m.swap_remove(at))
}

/// `tag`'s texels are there: its image goes under its name. False when the device changed meanwhile.
pub fn complete(dev: &dyn TexDevice, tag: u32) -> bool {
    let Some(m) = arrived(tag) else { return false };
    if MIRROR.lock().key != dev.key() {
        dev.drop_image(m.made.image);
        return false;
    }
    let [w, h, mips] = m.size;
    let ask = Ask { gl: m.gl, fmt: m.fmt, w, h, mips, grey: m.grey, sampler: m.sampler, label: &m.label };
    forget(dev, m.gl);
    seat(dev, &ask, &m.made);
    true
}

/// Nobody wants `tag`'s image any more.
pub fn abandon(dev: &dyn TexDevice, tag: u32) {
    if let Some(m) = arrived(tag) {
        dev.drop_image(m.made.image);
    }
}

/// The device the lane was on is gone, and every image on its way with it.
pub fn drop_moving() {
    MOVING.lock().0.clear();
}

/// Images on their way, for a check's count.
pub fn moving() -> usize {
    MOVING.lock().0.len()
}
