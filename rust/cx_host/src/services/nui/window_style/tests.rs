//! Oracle: commands laid out byte by byte from nuklear's structs at literal offsets (type @0, next @8; a filled
//! rect's box @0x12 and colour @0x1a; a stroked rect's colour @0x1c; text colours @0x18, @0x1c; an image's box @0x10,
//! handle @0x18 and colour @0x30; a scissor's box @0x10), windows at the shipped build's `nk_window` offsets, and
//! alpha values worked out by hand. Ported from the managed pass's self-check.

use super::*;
use std::sync::Mutex;

static SERIAL: Mutex<()> = Mutex::new(());

/// Bytes one hand-built command takes, past the largest command's fields.
const S: usize = 80;

fn offs() -> NkOffs {
    let mut colour = [-1isize; 18];
    colour[4] = 0x1c;
    colour[5] = 0x1a;
    colour[16] = 0x18;
    colour[17] = 0x30;
    NkOffs {
        cmd_type: 0,
        cmd_next: 8,
        colour,
        fill_box: [0x12, 0x14, 0x16, 0x18],
        scissor_box: [0x10, 0x12, 0x14, 0x16],
        image_box: [0x10, 0x12, 0x14, 0x16],
        image_handle: 0x18,
        win_seq: 0,
        win_name: 0x8,
        win_flags: 0x48,
        win_bounds: 0x4c,
        win_begin: 0x90,
        win_end: 0x98,
        win_last: 0xa0,
        win_next: 0x1c0,
        ctx_mem: 0,
        ctx_allocated: 8,
        ctx_seq: 16,
        ctx_window_begin: 24,
    }
}

/// A queue of eight command slots, eight-byte aligned.
struct Queue(Vec<u64>);

impl Queue {
    fn new() -> Self {
        Self(vec![0u64; 8 * S / 8])
    }
    fn base(&mut self) -> isize {
        self.0.as_mut_ptr() as isize
    }
    fn bytes(&mut self) -> &mut [u8] {
        let n = self.0.len() * 8;
        unsafe { core::slice::from_raw_parts_mut(self.0.as_mut_ptr() as *mut u8, n) }
    }
    fn head(&mut self, i: usize, ty: i32) {
        let b = self.bytes();
        b[i * S..i * S + 4].copy_from_slice(&ty.to_le_bytes());
        b[i * S + 8..i * S + 16].copy_from_slice(&(((i + 1) * S) as u64).to_le_bytes());
    }
    fn boxed(&mut self, i: usize, at: usize, x: i16, y: i16, w: u16, h: u16) {
        let b = &mut self.bytes()[i * S + at..];
        b[0..2].copy_from_slice(&x.to_le_bytes());
        b[2..4].copy_from_slice(&y.to_le_bytes());
        b[4..6].copy_from_slice(&w.to_le_bytes());
        b[6..8].copy_from_slice(&h.to_le_bytes());
    }
    fn alpha(&mut self, i: usize, colour_at: usize) -> u8 {
        self.bytes()[i * S + colour_at + 3]
    }
    fn set_alpha(&mut self, i: usize, colour_at: usize, a: u8) {
        self.bytes()[i * S + colour_at + 3] = a;
    }
    fn clear(&mut self) {
        self.0.fill(0);
    }
}

/// An `nk_window` of 0x200 bytes.
struct Win(Vec<u64>);

impl Win {
    fn new(name: &[u8], begin: u64, end: u64) -> Self {
        let mut w = Self(vec![0u64; 0x200 / 8]);
        let p = w.ptr();
        let o = offs();
        unsafe {
            core::ptr::copy_nonoverlapping(name.as_ptr(), (p + o.win_name) as *mut u8, name.len());
            wr(p + o.win_begin, begin);
            wr(p + o.win_end, end);
            for (i, v) in [100f32, 200.0, 300.0, 150.0].iter().enumerate() {
                wr(p + o.win_bounds + 4 * i as isize, *v);
            }
        }
        w
    }
    fn ptr(&mut self) -> isize {
        self.0.as_mut_ptr() as isize
    }
    fn set_end(&mut self, end: u64) {
        let p = self.ptr();
        unsafe { wr(p + offs().win_end, end) };
    }
}

#[test]
fn opacity_scales_every_colour() {
    let o = offs();
    let mut q = Queue::new();
    q.head(0, 5);
    q.boxed(0, 0x12, 100, 200, 300, 150);
    q.set_alpha(0, 0x1a, 200);
    q.head(1, 4);
    q.boxed(1, 0x14, 100, 200, 300, 150);
    q.set_alpha(1, 0x1c, 100);
    q.head(2, 16);
    q.set_alpha(2, 0x18, 80);
    q.set_alpha(2, 0x1c, 255);
    let mut w = Win::new(b"x", 0, 3 * S as u64);
    let mem = q.base();
    assert!(!unsafe { scale_window(&o, mem, 4 * S as u64, w.ptr(), 0.5, 1.0) }, "no background asked, none found");
    assert_eq!(
        [q.alpha(0, 0x1a), q.alpha(1, 0x1c), q.alpha(2, 0x18), q.alpha(2, 0x1c)],
        [100, 50, 40, 128],
        "opacity 0.5 halves every colour's alpha"
    );

    q.set_alpha(0, 0x1a, 200);
    q.set_alpha(1, 0x1c, 100);
    q.set_alpha(2, 0x18, 80);
    q.set_alpha(2, 0x1c, 255);
    assert!(!unsafe { scale_window(&o, mem, 4 * S as u64, w.ptr(), 1.0, 0.0) }, "no chrome before the first clip");
    assert_eq!([q.alpha(0, 0x1a), q.alpha(1, 0x1c), q.alpha(2, 0x18)], [200, 100, 80], "background 0 leaves the server's commands");

    unsafe { scale_window(&o, mem, 4 * S as u64, w.ptr(), 0.5, 0.5) };
    assert_eq!([q.alpha(0, 0x1a), q.alpha(1, 0x1c), q.alpha(2, 0x1c)], [100, 50, 128], "opacity alone fades what the server drew");

    w.set_end(S as u64);
    q.set_alpha(0, 0x1a, 200);
    q.set_alpha(1, 0x1c, 100);
    unsafe { scale_window(&o, mem, 4 * S as u64, w.ptr(), 0.5, 1.0) };
    assert_eq!([q.alpha(0, 0x1a), q.alpha(1, 0x1c)], [100, 100], "the walk stops at the window's end");
}

#[test]
fn skinned_chrome_ends_at_the_content_fill() {
    let o = offs();
    let mut q = Queue::new();
    for (i, k) in [17, 16, 5, 17, 1, 5, 1, 16].into_iter().enumerate() {
        q.head(i, k);
    }
    q.set_alpha(0, 0x30, 255);
    q.set_alpha(1, 0x1c, 255);
    q.boxed(2, 0x12, 100, 200, 300, 150);
    q.set_alpha(2, 0x1a, 255);
    q.set_alpha(3, 0x30, 255);
    q.boxed(4, 0x10, 104, 204, 292, 142);
    q.boxed(5, 0x12, 104, 204, 292, 142);
    q.set_alpha(5, 0x1a, 255);
    q.set_alpha(7, 0x1c, 255);
    let mut w = Win::new(b"x", 0, 8 * S as u64);
    let mem = q.base();
    assert!(unsafe { scale_window(&o, mem, 8 * S as u64, w.ptr(), 1.0, 0.0) }, "the skinned chrome is found");
    assert_eq!(
        [q.alpha(0, 0x30), q.alpha(1, 0x1c), q.alpha(2, 0x1a), q.alpha(3, 0x30), q.alpha(5, 0x1a)],
        [0; 5],
        "background 0 clears the title bar, frame, body and content fill"
    );
    assert_eq!(q.alpha(7, 0x1c), 255, "...and leaves the widget text");
}

#[test]
fn a_window_starting_at_a_clip_has_no_chrome() {
    let o = offs();
    let mut q = Queue::new();
    q.head(0, 1);
    q.boxed(0, 0x10, 100, 200, 300, 150);
    q.head(1, 5);
    q.boxed(1, 0x12, 100, 200, 300, 150);
    q.set_alpha(1, 0x1a, 255);
    q.head(2, 1);
    let mut w = Win::new(b"x", 0, 3 * S as u64);
    let mem = q.base();
    assert!(!unsafe { has_chrome(&o, mem, 8 * S as u64, w.ptr()) }.0);
    assert!(!unsafe { scale_window(&o, mem, 8 * S as u64, w.ptr(), 1.0, 0.0) });
    assert_eq!(q.alpha(1, 0x1a), 255, "its first fill is the server's, even at the window's size");
}

#[test]
fn chrome_bottom_is_the_lowest_box_before_the_clip() {
    let o = offs();
    let mut q = Queue::new();
    q.head(0, 17);
    q.boxed(0, 0x10, 100, 200, 300, 6);
    q.head(1, 17);
    q.boxed(1, 0x10, 100, 206, 300, 14);
    q.head(2, 17);
    q.boxed(2, 0x10, 100, 220, 300, 6);
    q.head(3, 16);
    q.head(4, 1);
    let mut w = Win::new(b"x", 0, 5 * S as u64);
    let mem = q.base();
    assert_eq!(unsafe { has_chrome(&o, mem, 8 * S as u64, w.ptr()) }, (true, 226.0), "the 9-slice header's bottom");

    q.clear();
    q.head(0, 16);
    q.head(1, 1);
    w.set_end(2 * S as u64);
    let (found, bottom) = unsafe { has_chrome(&o, mem, 8 * S as u64, w.ptr()) };
    assert!(found && bottom.is_nan(), "no filled rect or image before the clip leaves NaN");

    w.set_end(0);
    let (found, bottom) = unsafe { has_chrome(&o, mem, 8 * S as u64, w.ptr()) };
    assert!(!found && bottom.is_nan(), "an empty window has none");
}

fn reset() {
    *state().lock() = WindowStyleState::new();
    crate::services::nui::scrollbars::set_motion_mode(2);
}

#[test]
fn the_probe_reads_under_the_policy() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    reset();
    set_probe(b" nui.inv.opacity=0.5; NUI.inv.background = 2 ;nui.inv.fadein=150;=7;junk");
    let s = state().lock();
    let mut st = Style::new(b"inv".to_vec());
    read(&mut st, &s.probe, &|_: &[u8]| None);
    assert_eq!((st.opacity, st.background, st.fade_in_ms, st.fade_out_ms), (0.5, 1.0, 150.0, 0.0));
    read(&mut st, &s.probe, &|k: &[u8]| (k == b"nui.inv.opacity").then(|| b"banana".to_vec()));
    assert_eq!(st.opacity, 1.0, "a bad number falls back to opaque");
    read(&mut st, &s.probe, &|k: &[u8]| (k == b"nui.inv.opacity").then(|| b"0.25".to_vec()));
    assert_eq!(st.opacity, 0.25, "the server's key wins over the probe");
    assert!(Style::new(Vec::new()).plain());
}

#[test]
fn player_opacity_alone_wakes_the_walk() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    reset();
    let slot = crate::runtime::knobs::bind_f32(b"nui.opacity", 1.0, 1.0).expect("bind opacity");
    assert!(!any_keys(&mut state().lock()), "opacity 1 and no keys skip the walk");
    crate::runtime::knobs::set_live(slot, 0.5f32.to_bits() as u64);
    assert!(any_keys(&mut state().lock()), "a lower nui.opacity applies");
    crate::runtime::knobs::set_live(slot, 1.0f32.to_bits() as u64);
}

/// A context of 32 bytes at the test's own offsets.
struct Ctx(Vec<u64>);

impl Ctx {
    fn new(mem: isize, allocated: u64, seq: u32, first: isize) -> Self {
        let mut c = Self(vec![0u64; 4]);
        let p = c.ptr();
        let o = offs();
        unsafe {
            wr(p + o.ctx_mem, mem);
            wr(p + o.ctx_allocated, allocated);
            wr(p + o.ctx_seq, seq);
            wr(p + o.ctx_window_begin, first);
        }
        c
    }
    fn ptr(&mut self) -> isize {
        self.0.as_mut_ptr() as isize
    }
    fn first(&mut self) -> isize {
        let p = self.ptr();
        unsafe { rd(p + offs().ctx_window_begin) }
    }
    fn allocated(&mut self) -> u64 {
        let p = self.ptr();
        unsafe { rd(p + offs().ctx_allocated) }
    }
}

#[test]
fn a_closed_window_fades_out_as_a_linked_ghost() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    reset();
    set_probe(b"nui.ghosty.opacity=0.5;nui.ghosty.fadeout=100000");
    let o = offs();
    let mut q = Queue::new();
    q.head(0, 5);
    q.boxed(0, 0x12, 100, 200, 300, 150);
    q.set_alpha(0, 0x1a, 200);
    q.head(1, 17);
    q.set_alpha(1, 0x30, 255);
    q.head(2, 16);
    q.set_alpha(2, 0x1c, 255);
    let mem = q.base();
    let mut w = Win::new(b"JsonWindow::ghosty\0", 0, 3 * S as u64);
    let wp = w.ptr();
    let mut c = Ctx::new(mem, 8 * S as u64, 7, wp);
    unsafe { wr(wp + o.win_seq, 7u32) };

    unsafe { apply(&o, c.ptr(), 42) };
    assert_eq!(q.alpha(0, 0x1a), 100, "opacity 0.5 on the open window");
    unsafe { finish(&o, c.ptr()) };
    assert_eq!(c.first(), wp, "nothing linked while the window is open");

    // The window closes: nuklear no longer lists it.
    unsafe { wr::<isize>(c.ptr() + o.ctx_window_begin, 0) };
    unsafe { apply(&o, c.ptr(), 42) };
    let fake = c.first();
    assert!(fake != 0 && fake != wp, "the ghost is linked as the only window");
    assert_eq!(c.allocated(), u64::MAX, "the queue end is lifted for the conversion");
    let (begin, end): (u64, u64) = unsafe { (rd(fake + o.win_begin), rd(fake + o.win_end)) };
    assert_eq!(end - begin, 3 * S as u64);
    let ghost = mem.wrapping_add(begin as isize);
    let a0: u8 = unsafe { rd(ghost + 0x1a + 3) };
    assert_eq!(a0, 100, "the ghost scales the snapshot's own colours (200 at opacity 0.5)");
    let img: u8 = unsafe { rd(ghost + S as isize + 0x30 + 3) };
    assert_eq!(img, 0, "an image that is not the font atlas is blanked");
    let next: u64 = unsafe { rd(ghost + 8) };
    assert_eq!(next, begin + S as u64, "the copy's chain is rebased onto the queue");
    unsafe { finish(&o, c.ptr()) };
    assert_eq!(c.first(), 0, "finish empties the list again");
    assert_eq!(c.allocated(), 8 * S as u64, "...and restores the queue end");
}

#[test]
fn shadows_follow_the_window_properties() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    reset();
    let o = offs();
    let mut w = Win::new(b"JsonWindow::shady\0", 0, S as u64);
    assert_eq!(unsafe { shadow_alpha(&o, w.ptr(), false) }, 1.0, "off a captured frame the chrome is opaque");
    set_probe(b"nui.shady.background=0");
    assert_eq!(unsafe { shadow_alpha(&o, w.ptr(), true) }, 0.0, "background 0 hides the shadow");
    set_probe(b"nui.shady.background=0.5;nui.shady.opacity=0.5");
    assert_eq!(unsafe { shadow_alpha(&o, w.ptr(), true) }, 0.25);
}
