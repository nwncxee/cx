//! The two kinds of texture whose first level is written again while it is drawn: a flipbook's sheet, of which one cell
//! shows, and the procedural ripple of `proceduretype arturo`. Both are made on a decode worker with every buffer they will
//! ever need, so a step allocates nothing.
//!
//! The ripple is `ArturoTextureController`: `Control` @0x5d83d0 warps the image by a wave field every third tick of a 0.03 s
//! clock and uploads the first level again. Here the warp is the CPU's too; the stock images are 256 square at most.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ptr::NonNull;
use core::sync::atomic::{AtomicI32, Ordering};

use crate::alloy::assets::tables::tex_registry::{arturo_clamp_grid, arturo_is_pow2, arturo_step_clock};
use crate::alloy::tex_owned::residency::{vk_pack_cell, vk_pack_stride};
use crate::alloy::tex_owned::types::VK_FMT_UNKNOWN;
use crate::math::scalar::sqrt_f32;

/// The system had no memory for a buffer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NoMemory;

fn filled<T: Copy>(n: usize, with: T) -> Result<Vec<T>, NoMemory> {
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| NoMemory)?;
    v.resize(n, with);
    Ok(v)
}

/// Sheets and ripples there are, held or on their way.
static ALIVE: AtomicI32 = AtomicI32::new(0);

/// How many [`Held`] there are.
pub fn alive() -> i32 {
    ALIVE.load(Ordering::Relaxed)
}

/// The owner of a sheet or a ripple. A raw pointer and not a box: whoever steps one works on it outside the registry's lock,
/// through the address alone, which a box's unique claim would deny.
pub struct Held<T>(NonNull<T>);

// SAFETY: it owns what it points at, as a box would.
unsafe impl<T: Send> Send for Held<T> {}

impl<T> Held<T> {
    /// `None` when there is no memory for it.
    pub fn new(v: T) -> Result<Self, NoMemory> {
        // One element in a vector of its own, for a reservation that may fail; a box could only abort.
        let mut one = Vec::new();
        one.try_reserve_exact(1).map_err(|_| NoMemory)?;
        one.push(v);
        let at: *mut T = Box::into_raw(one.into_boxed_slice()).cast();
        ALIVE.fetch_add(1, Ordering::Relaxed);
        NonNull::new(at).map(Self).ok_or(NoMemory)
    }

    /// The address, good for as long as the owner is.
    pub fn at(&self) -> *mut T {
        self.0.as_ptr()
    }

    /// Lets the caller own it by its address.
    pub fn into_raw(self) -> *mut T {
        let at = self.at();
        core::mem::forget(self);
        at
    }

    /// # Safety
    /// `at` came from [`Held::into_raw`], and nobody else owns it.
    pub unsafe fn from_raw(at: *mut T) -> Option<Self> {
        NonNull::new(at).map(Self)
    }
}

impl<T> Drop for Held<T> {
    fn drop(&mut self) {
        ALIVE.fetch_sub(1, Ordering::Relaxed);
        // SAFETY: made in `new` as a boxed slice of one, and this is its owner.
        drop(unsafe { Box::from_raw(core::ptr::slice_from_raw_parts_mut(self.0.as_ptr(), 1)) });
    }
}

/// A picture as the decode left it: rows of `w` texels of `channels` bytes.
#[derive(Clone, Copy)]
pub struct Texels<'a> {
    pub px: &'a [u8],
    pub w: i32,
    pub h: i32,
    pub channels: i32,
}

/// The whole picture of a grid whose cells run, and the buffer its cells are packed into.
pub struct Sheet {
    num_x: i32,
    cell_w: i32,
    cell_h: i32,
    full_w: i32,
    channels: i32,
    pub mip: bool,
    pixels: Vec<u8>,
    cell: Vec<u8>,
}

impl Sheet {
    /// `cell` says how big one cell is and what a texel is, its `px` is the whole sheet, `full_w` texels wide.
    pub fn new(cell: Texels, full_w: i32, num_x: i32, mip: bool) -> Result<Self, NoMemory> {
        let mut pixels = filled(0, 0)?;
        pixels.try_reserve_exact(cell.px.len()).map_err(|_| NoMemory)?;
        pixels.extend_from_slice(cell.px);
        let out_px = usize::from(vk_pack_stride(cell.channels, false).0);
        let texels = side(cell.w).checked_mul(side(cell.h)).and_then(|n| n.checked_mul(out_px)).ok_or(NoMemory)?;
        Ok(Self {
            num_x: num_x.max(1),
            cell_w: cell.w,
            cell_h: cell.h,
            full_w,
            channels: cell.channels,
            mip,
            pixels,
            cell: filled(texels, 0)?,
        })
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Bytes the sheet and the cell it is cut into keep, which is what a queue is charged for it.
    pub fn bytes(&self) -> usize {
        self.pixels.len() + self.cell.len()
    }

    /// Cell `frame`, counted along the rows, as the device takes it.
    pub fn cell(&mut self, frame: i32) -> &[u8] {
        let (x, y) = (frame % self.num_x, frame / self.num_x);
        let (x, y) = (x.wrapping_mul(self.cell_w), y.wrapping_mul(self.cell_h));
        // A cell outside the sheet leaves the last one in place.
        let _ = vk_pack_cell(&self.pixels, self.full_w, x, y, self.cell_w, self.cell_h, self.channels, false, &mut self.cell);
        &self.cell
    }
}

fn side(n: i32) -> usize {
    usize::try_from(n).unwrap_or(0)
}

/// A height byte read as a full turn, which is how the angled warp turns it into a direction.
const BYTE_TO_RADIANS: f32 = 0.024543693;
/// The straight warp's height scale: a byte's distance from the midpoint over 128.
const HEIGHT_SCALE: f32 = 0.0078125;
/// Height values there are: a byte.
const BYTES: usize = 256;
/// Knuth's multiplicative step, spreading slot numbers into unrelated generator seeds.
const SEED_STEP: u32 = 2654435761;

/// The `.txi` words of a ripple that distorts.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RippleWords {
    pub grid_w: i32,
    pub grid_h: i32,
    /// `distortangle`: not 0 reads a height as a direction.
    pub angle: i32,
    pub amplitude: f32,
    pub speed: f32,
}

/// The sine and cosine a ripple is laid with. The caller's, because a wave amplifies the last bit of its start: the C
/// library's own is what the picture has always been made from on each system.
#[derive(Clone, Copy)]
pub struct Trig {
    pub sin: fn(f32) -> f32,
    pub cos: fn(f32) -> f32,
}

/// One texture's running ripple: the controller's wave grids, the picture the warp fetches through and the level it writes.
pub struct Ripple {
    w: usize,
    h: usize,
    grid_w: usize,
    grid_h: usize,
    px: usize,
    speed: f32,
    pub mip: bool,
    phase: f32,
    acc: f32,
    sub: i32,
    rng: u32,
    cur: Vec<f32>,
    prev: Vec<f32>,
    next: Vec<f32>,
    /// The source texel's offset per height byte.
    dx: [i32; BYTES],
    dy: [i32; BYTES],
    src: Vec<u8>,
    out: Vec<u8>,
}

/// What a tick of the ripple's clock owes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct RippleStep {
    pub wave: bool,
    pub warp: bool,
}

impl Ripple {
    /// The ripple of slot `slot`'s picture, its wave laid and two steps in, as `ArturoTextureController::Init` @0x5d6a70
    /// leaves it. `None` for a picture that is not a power of two each way: the warp wraps with a mask.
    pub fn new(of: Texels, words: &RippleWords, slot: i32, mip: bool, by: Trig) -> Result<Option<Self>, NoMemory> {
        if of.channels < 1 || !arturo_is_pow2(of.w) || !arturo_is_pow2(of.h) {
            return Ok(None);
        }
        let (grid_w, grid_h, _) = arturo_clamp_grid(words.grid_w, words.grid_h);
        let (w, h, grid_w, grid_h) = (side(of.w), side(of.h), side(grid_w), side(grid_h));
        let px = usize::from(vk_pack_stride(of.channels, false).0);
        let bytes = w.checked_mul(h).and_then(|n| n.checked_mul(px)).ok_or(NoMemory)?;
        let mut src = filled(bytes, 0u8)?;
        if vk_pack_cell(of.px, of.w, 0, 0, of.w, of.h, of.channels, false, &mut src) == VK_FMT_UNKNOWN {
            return Ok(None);
        }
        let cells = grid_w * grid_h;
        let mut r = Self {
            w,
            h,
            grid_w,
            grid_h,
            px,
            speed: words.speed,
            mip,
            phase: 0.0,
            acc: 0.0,
            // Three sub-steps apart by slot, so a whole tileset's water does not warp on one frame.
            sub: slot % 3,
            rng: (slot as u32).wrapping_mul(SEED_STEP) | 1,
            cur: filled(cells, 0.0)?,
            prev: filled(cells, 0.0)?,
            next: filled(cells, 0.0)?,
            dx: [0; BYTES],
            dy: [0; BYTES],
            src,
            out: filled(bytes, 0u8)?,
        };
        r.offsets(words.angle != 0, words.amplitude, by);
        r.lay(by);
        r.wave();
        r.wave();
        Ok(Some(r))
    }

    /// Bytes the picture, the level written and the three grids of heights keep, which is what a queue is charged for it.
    pub fn bytes(&self) -> usize {
        self.src.len() + self.out.len() + (self.cur.len() + self.prev.len() + self.next.len()) * size_of::<f32>()
    }

    /// The controller's own generator, standing in for the engine's `rand()`: xorshift32, seeded off the slot so two
    /// textures do not ripple in lockstep.
    fn roll(&mut self, n: usize) -> i32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        ((self.rng >> 1) as usize % n.max(1)) as i32
    }

    /// `TextureController::Distort` @0x5d61d0's offset for every height byte: `distortangle` reads the byte as a direction
    /// and steps the amplitude along it, otherwise the byte's distance from the midpoint offsets both axes alike. Both
    /// truncate, as the controller's cast does.
    fn offsets(&mut self, angled: bool, amp: f32, by: Trig) {
        for (b, (dx, dy)) in self.dx.iter_mut().zip(&mut self.dy).enumerate() {
            if angled {
                let turn = b as f32 * BYTE_TO_RADIANS;
                (*dx, *dy) = ((amp * (by.sin)(turn) - 0.5) as i32, (amp * (by.cos)(turn) - 0.5) as i32);
            } else {
                let flat = (b as i32 - 127) as f32 * HEIGHT_SCALE * amp - 0.5;
                (*dx, *dy) = (flat as i32, flat as i32);
            }
        }
    }

    /// The starting wave: a radial sine bump over the grid, with the previous frame flat.
    fn lay(&mut self, by: Trig) {
        self.prev.fill(0.0);
        for (y, row) in self.cur.chunks_exact_mut(self.grid_w).enumerate() {
            let ny = y as f32 / self.grid_h as f32 * 2.0 - 1.0;
            for (x, cell) in row.iter_mut().enumerate() {
                let nx = x as f32 / self.grid_w as f32 * 2.0 - 1.0;
                *cell = (by.sin)((1.0 - sqrt_f32(nx * nx + ny * ny)) * core::f32::consts::PI) * 127.0;
            }
        }
    }

    /// One step of the wave: each cell becomes half the sum of its four wrapped neighbours less its own previous value, one
    /// random cell takes a drop, and the result is clamped and rotated in: `ArturoTextureController::BuildArturoImage`
    /// @0x5d67d0.
    pub fn wave(&mut self) {
        let (gw, gh) = (self.grid_w, self.grid_h);
        let (rx, ry) = (self.roll(gw) as usize, self.roll(gh) as usize);
        for y in 0..gh {
            let (row, up, down) = (y * gw, (y + gh - 1) % gh * gw, (y + 1) % gh * gw);
            for x in 0..gw {
                let cur = &self.cur;
                let mut v = (cur[row + (x + gw - 1) % gw] + cur[row + (x + 1) % gw] + cur[up + x] + cur[down + x]) * 0.5
                    - self.prev[row + x];
                if x == rx && y == ry {
                    v += (self.roll(BYTES) - 128) as f32;
                }
                v += 127.0;
                self.next[row + x] = if v >= 255.0 {
                    128.0
                } else if v > 0.0 {
                    v - 127.0
                } else {
                    -127.0
                };
            }
        }
        // The oldest grid is the next step's to write.
        core::mem::swap(&mut self.prev, &mut self.cur);
        core::mem::swap(&mut self.cur, &mut self.next);
    }

    /// Writes the level: the height byte at each texel, from the two grids sampled with a wrap and mixed by the phase, then
    /// each texel fetched from the picture through it.
    pub fn warp(&mut self) -> &[u8] {
        match self.px {
            1 => self.warp_of::<1>(),
            2 => self.warp_of::<2>(),
            _ => self.warp_of::<4>(),
        }
        &self.out
    }

    fn warp_of<const PX: usize>(&mut self) {
        let (w, h, gw, gh) = (self.w, self.h, self.grid_w, self.grid_h);
        let (sx, sy) = (gw as f32 / w as f32, gh as f32 / h as f32);
        let (mx, my, phase) = (w as i32 - 1, h as i32 - 1, self.phase);
        let (src, _) = self.src.as_chunks::<PX>();
        let (out, _) = self.out.as_chunks_mut::<PX>();
        for (y, row) in out.chunks_exact_mut(w).enumerate() {
            let fy = y as f32 * sy;
            let iy = (fy - 0.5) as usize;
            let (row0, row1, ty) = (iy * gw, (iy + 1) % gh * gw, fy - iy as f32);
            let (cur0, cur1) = (&self.cur[row0..row0 + gw], &self.cur[row1..row1 + gw]);
            let (prev0, prev1) = (&self.prev[row0..row0 + gw], &self.prev[row1..row1 + gw]);
            for (x, to) in row.iter_mut().enumerate() {
                let fx = x as f32 * sx;
                let ix = (fx - 0.5) as usize;
                let (ix1, tx) = (if ix + 1 == gw { 0 } else { ix + 1 }, fx - ix as f32);
                let mix = |above: &[f32], below: &[f32]| {
                    (below[ix1] * tx + below[ix] * (1.0 - tx)) * ty + (above[ix1] * tx + above[ix] * (1.0 - tx)) * (1.0 - ty)
                };
                let (cur, prev) = (mix(cur0, cur1), mix(prev0, prev1));
                let b = ((phase * cur + prev * (1.0 - phase) + 127.0) as i32 & 0xFF) as usize;
                let from_y = (y as i32).wrapping_add(self.dy[b]) & my;
                let from_x = (x as i32).wrapping_add(self.dx[b]) & mx;
                *to = src[from_y as usize * w + from_x as usize];
            }
        }
    }

    /// The controller's clock, `dt` seconds on: one sub-step per 0.03 s, the phase advanced and the wave stepped on the first
    /// of three and the warp owed on the third.
    pub fn tick(&mut self, dt: f32) -> RippleStep {
        let s = arturo_step_clock(self.acc, dt, self.sub, self.phase, self.speed);
        (self.acc, self.phase, self.sub) = (s.next_acc, s.next_phase, s.next_sub);
        RippleStep { wave: s.do_wave != 0, warp: s.do_warp != 0 }
    }

    /// Sets the clock, for a check that wants to see one point of it.
    pub fn pose(&mut self, sub: i32, phase: f32) {
        (self.sub, self.phase) = (sub, phase);
    }
}

/// A ripple's parts by address, for a check that holds its bytes against a record.
#[repr(C)]
pub struct RippleView {
    pub w: i32,
    pub h: i32,
    pub grid_w: i32,
    pub grid_h: i32,
    pub px: i32,
    pub sub: i32,
    pub rng: u32,
    pub mip: i32,
    pub speed: f32,
    pub phase: f32,
    pub acc: f32,
    pub bytes: i32,
    pub cur: *const f32,
    pub prev: *const f32,
    pub dx: *const i32,
    pub dy: *const i32,
    pub src: *const u8,
    pub out: *const u8,
}

impl Ripple {
    pub fn view(&self) -> RippleView {
        RippleView {
            w: self.w as i32,
            h: self.h as i32,
            grid_w: self.grid_w as i32,
            grid_h: self.grid_h as i32,
            px: self.px as i32,
            sub: self.sub,
            rng: self.rng,
            mip: i32::from(self.mip),
            speed: self.speed,
            phase: self.phase,
            acc: self.acc,
            bytes: self.src.len() as i32,
            cur: self.cur.as_ptr(),
            prev: self.prev.as_ptr(),
            dx: self.dx.as_ptr(),
            dy: self.dy.as_ptr(),
            src: self.src.as_ptr(),
            out: self.out.as_ptr(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::scalar::{cos_f32, sin_f32};

    const OWN: Trig = Trig { sin: sin_f32, cos: cos_f32 };
    const WORDS: RippleWords = RippleWords { grid_w: 4, grid_h: 4, angle: 0, amplitude: 5.0, speed: 1.0 };

    fn grey(px: &[u8]) -> Texels<'_> {
        Texels { px, w: 4, h: 4, channels: 1 }
    }

    fn near(a: f32, b: f32, by: f32) -> bool {
        (a - b).abs() < by
    }

    #[test]
    fn the_starting_wave_is_a_bump() {
        let mut r = Ripple::new(grey(&[0; 16]), &WORDS, 0, false, OWN).unwrap().unwrap();
        r.lay(OWN);
        // (1,2) of a 4x4 grid sits at radius 0.5, where sin(pi/2)*127 is the peak; (2,2) at the centre is sin(pi), and
        // (0,0) at radius sqrt(2) is sin(-0.41421*pi)*127.
        assert!(near(r.cur[9], 127.0, 0.01) && near(r.cur[10], 0.0, 0.001) && near(r.cur[0], -122.40, 0.05));
        for _ in 0..if cfg!(miri) { 3 } else { 50 } {
            r.wave();
            assert!(r.cur.iter().all(|v| (-127.0..=128.0).contains(v)));
        }
    }

    /// Three ticks of 0.04 s are a turn, which owes a warp on its second and moves the phase on its third by speed * dt * 1.5,
    /// 0.48 at speed 8; the turn that takes it past one owes a wave and keeps the rest. By hand.
    #[test]
    fn the_clock_blends_one_wave_into_the_next() {
        let words = RippleWords { speed: 8.0, ..WORDS };
        let mut r = Ripple::new(grey(&[0; 16]), &words, 0, false, OWN).unwrap().unwrap();
        for (phase, wave) in [(0.48, false), (0.96, false), (0.44, true), (0.92, false), (0.40, true)] {
            let turn = [r.tick(0.04), r.tick(0.04), r.tick(0.04)].map(|s| (s.wave, s.warp));
            assert_eq!(turn, [(false, false), (false, true), (wave, false)]);
            assert!(near(r.phase, phase, 1e-4), "{} for {phase}", r.phase);
        }
    }

    #[test]
    fn a_flat_wave_moves_the_picture_by_one_offset() {
        let mut rows = [0u8; 16];
        rows.iter_mut().enumerate().for_each(|(i, r)| *r = (i / 4 * 10) as u8);
        let mut r = Ripple::new(grey(&rows), &WORDS, 0, false, OWN).unwrap().unwrap();
        r.cur.fill(0.0);
        r.prev.fill(0.0);
        // A flat wave is height byte 127 everywhere: straight, no distance from the midpoint, and -0.5 truncates to 0.
        // Angled at amplitude 5, 127 is 3.117 rad: 5*sin-0.5 = -0.38 -> 0, 5*cos-0.5 = -5.50 -> -5.
        assert_eq!(r.warp(), rows);
        r.offsets(true, 5.0, OWN);
        let out = r.warp();
        assert_eq!((out[0], out[4], out[8], out[12]), (30, 0, 10, 20));
    }

    /// Any words and any small picture: made or stood out, never a panic, and the level is texels of the picture alone.
    #[test]
    fn no_words_reach_outside_the_picture() {
        let mut seed = 7u32;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        const ODD: [f32; 8] = [0.0, -1.0, 5.0, 1e9, -1e30, f32::NAN, f32::INFINITY, 0.5];
        for _ in 0..if cfg!(miri) { 12 } else { 3000 } {
            let channels = 1 + next() as i32 % 4;
            let (channels, w, h) = (channels.max(1), 1 << (next() % 5), 1 << (next() % 5));
            let short = next() % 8 == 0;
            let n = (w * h * channels) as usize - usize::from(short);
            let px: Vec<u8> = (0..n).map(|_| next() as u8 | 1).collect();
            let words = RippleWords {
                grid_w: next() as i32 % 40,
                grid_h: next() as i32 % 40,
                angle: (next() % 2) as i32,
                amplitude: ODD[next() as usize % 8],
                speed: ODD[next() as usize % 8],
            };
            let made = Ripple::new(Texels { px: &px, w, h, channels }, &words, next() as i32 >> 1, true, OWN).unwrap();
            assert_eq!(made.is_none(), short);
            let Some(mut r) = made else { continue };
            for _ in 0..4 {
                let s = r.tick(ODD[next() as usize % 8]);
                if s.wave {
                    r.wave();
                }
                assert!(r.warp().iter().all(|b| b & 1 == 1));
            }
        }
        let odd = Texels { px: &[1; 12], w: 3, h: 4, channels: 1 };
        assert!(Ripple::new(odd, &WORDS, 0, false, OWN).unwrap().is_none());
    }

    #[test]
    fn a_sheet_cuts_its_cells_and_keeps_the_last_for_one_it_has_not() {
        // Three channels: a cell goes out with a full alpha.
        let px: Vec<u8> = (0..4 * 4 * 3).collect();
        let mut s = Sheet::new(Texels { px: &px, w: 2, h: 2, channels: 3 }, 4, 2, false).unwrap();
        assert_eq!(s.cell(3), [30, 31, 32, 255, 33, 34, 35, 255, 42, 43, 44, 255, 45, 46, 47, 255]);
        assert_eq!(s.cell(9)[0], 30, "row four is not in the sheet");
        assert_eq!(s.cell(-1)[0], 30);
        assert_eq!(s.cell(0)[..4], [0, 1, 2, 255]);
    }

    #[test]
    fn an_owner_frees_what_it_holds_once() {
        let at = Held::new(Sheet::new(grey(&[1; 16]), 4, 1, false).unwrap()).unwrap().into_raw();
        // SAFETY: just given up above.
        let back = unsafe { Held::from_raw(at) }.unwrap();
        assert!(back.at() == at && alive() >= 1);
        // SAFETY: a null address is nobody's.
        assert!(unsafe { Held::<Sheet>::from_raw(core::ptr::null_mut()) }.is_none());
    }

    /// Oracle: 8x8 texels of three bytes and a 4x2 cell of four; 8x8 of four twice, and three grids of 5x3 floats.
    #[test]
    fn a_queue_is_charged_for_all_a_moving_texture_keeps() {
        let px = [7u8; 256];
        let sheet = Sheet::new(Texels { px: &px[..192], w: 4, h: 2, channels: 3 }, 8, 2, false).unwrap();
        assert_eq!(sheet.bytes(), 192 + 32);
        let words = RippleWords { grid_w: 5, grid_h: 3, angle: 0, amplitude: 1.0, speed: 1.0 };
        let ripple = Ripple::new(Texels { px: &px, w: 8, h: 8, channels: 4 }, &words, 0, false, OWN).unwrap().unwrap();
        assert_eq!(ripple.bytes(), 2 * 256 + 3 * 60);
    }
}
