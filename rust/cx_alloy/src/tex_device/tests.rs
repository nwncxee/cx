use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use core::cell::{Cell, RefCell};

use cx_vk::execute::stream::{Cmd, Reader};
use cx_vk::types::Filter;

use super::*;

struct Image {
    desc: ImageDescFfi,
    levels: Vec<Vec<u8>>,
    bytes: i64,
}

/// A device with `size` bytes of memory that keeps what it is given and refuses on cue.
#[derive(Default)]
struct Card {
    images: BTreeMap<u32, Image>,
    buffers: BTreeMap<u32, Vec<u8>>,
    seats: BTreeMap<u64, u32>,
    next: u32,
    size: i64,
    used: i64,
    wanted: i64,
    host_left: i64,
    shares: bool,
    frame: i64,
    refuse_upload: u32,
    refuse_submit: u32,
}

struct Fake {
    key: usize,
    c: RefCell<Card>,
    /// An eviction asked for while one runs, as a create on its way would.
    nested: Cell<Option<bool>>,
}

impl Fake {
    fn new(key: usize, size: i64) -> Self {
        let c = Card { size, host_left: i64::MAX, frame: 10, ..Card::default() };
        Self { key, c: RefCell::new(c), nested: Cell::new(None) }
    }
    fn holds(&self, gl: u32) -> Option<Vec<Vec<u8>>> {
        let id = table::vk_resident_image(gl);
        self.c.borrow().images.get(&id).map(|i| i.levels.clone())
    }
}

fn spend(n: &mut u32) -> bool {
    let refuse = *n > 0;
    *n -= u32::from(refuse);
    refuse
}

/// Nothing is locked: whoever is asked may ask back.
fn unlocked() {
    assert!(MIRROR.try_lock().is_some(), "asked with the mirror's lock held");
    let _ = table::vk_parked_len();
}

impl TexDevice for Fake {
    fn key(&self) -> usize {
        self.key
    }
    fn frame(&self) -> i64 {
        self.c.borrow().frame
    }
    fn shares_host(&self) -> bool {
        self.c.borrow().shares
    }
    fn image(&self, desc: &ImageDescFfi, _: &str, _: bool) -> Outcome<ImageId> {
        unlocked();
        let mut c = self.c.borrow_mut();
        let bytes = bytes_of(desc);
        if c.used + bytes > c.size {
            c.wanted = c.used + bytes - c.size;
            return Err(Refusal::NoRoom);
        }
        c.used += bytes;
        c.next += 1;
        let id = c.next;
        c.images.insert(id, Image { desc: *desc, levels: vec![Vec::new(); desc.mips as usize], bytes });
        Ok(ImageId(id))
    }
    fn evict_wanted(&self) -> i64 {
        self.c.borrow().wanted
    }
    fn sampler(&self, _: &SamplerDescFfi) -> SamplerId {
        unlocked();
        SamplerId(7)
    }
    fn upload(&self, id: ImageId, mip: i32, bytes: &[u8]) -> bool {
        unlocked();
        let mut c = self.c.borrow_mut();
        if spend(&mut c.refuse_upload) {
            return false;
        }
        let i = c.images.get_mut(&id.0).expect("a live image");
        assert_eq!(bytes.len() as i64, level_bytes(&i.desc, mip));
        i.levels[mip as usize] = bytes.into();
        true
    }
    fn generate_mips(&self, _: ImageId) {}
    fn bind(&self, id: ImageId, _: SamplerId) -> BindlessHandle {
        let mut c = self.c.borrow_mut();
        c.next += 1;
        let h = u64::from(c.next);
        c.seats.insert(h, id.0);
        BindlessHandle(h)
    }
    fn unbind(&self, h: BindlessHandle) {
        assert!(self.c.borrow_mut().seats.remove(&h.0).is_some(), "a seat given back twice");
    }
    fn drop_image(&self, id: ImageId) {
        let mut c = self.c.borrow_mut();
        let gone = c.images.remove(&id.0).expect("an image destroyed twice");
        c.used -= gone.bytes;
    }
    fn drop_now(&self, id: ImageId, h: BindlessHandle) {
        self.unbind(h);
        self.drop_image(id);
    }
    fn readback(&self, want: i64, least: i64, _: &str) -> Option<(BufferId, i64)> {
        unlocked();
        let mut c = self.c.borrow_mut();
        let got = want.min(c.host_left);
        if got < least.min(want) {
            return None;
        }
        c.next += 1;
        let id = c.next;
        c.buffers.insert(id, vec![0; got as usize]);
        Some((BufferId(id), got))
    }
    fn drop_buffer(&self, id: BufferId) {
        assert!(self.c.borrow_mut().buffers.remove(&id.0).is_some(), "a buffer destroyed twice");
    }
    fn submit(&self, bytes: &[u8], _: &str) -> bool {
        unlocked();
        self.nested.set(Some(evict(self, &Shim, 1)));
        let c = &mut *self.c.borrow_mut();
        if spend(&mut c.refuse_submit) {
            return false;
        }
        let mut list = Reader::new(bytes).expect("a whole list");
        while let Some(cmd) = list.next().expect("a whole command") {
            let Cmd::CopyImageToBuffer(k) = cmd else { panic!("only copies") };
            let i = &c.images[&k.src.0];
            let blocks = Format::from_u8(i.desc.fmt).unwrap().is_compressed();
            let tall = if blocks { 4 } else { 1 };
            let level = &i.levels[k.from.mip as usize];
            let rows = rows_of(&i.desc, blocks, k.from.mip).0 as usize;
            let pitch = level_bytes(&i.desc, k.from.mip) as usize / rows;
            let (from, n) = (k.from.y as usize / tall, (k.h as usize).div_ceil(tall));
            let to = &mut c.buffers.get_mut(&k.dst.0).unwrap()[k.offset as usize..][..n * pitch];
            if !level.is_empty() {
                to.copy_from_slice(&level[from * pitch..][..n * pitch]);
            }
        }
        true
    }
    fn wait(&self) -> bool {
        true
    }
    fn read(&self, id: BufferId, offset: i64, to: &mut [u8]) -> bool {
        to.copy_from_slice(&self.c.borrow().buffers[&id.0][offset as usize..][..to.len()]);
        true
    }
}

struct Shim;

impl Host for Shim {
    fn hold(&self) {
        unlocked();
    }
    fn seated(&self) {
        unlocked();
    }
    fn refused_for_room(&self, _: i64) {
        unlocked();
    }
    fn may_submit(&self, _: &str) -> bool {
        unlocked();
        true
    }
    fn landed(&self) {
        unlocked();
    }
    fn say(&self, _: &str, _: bool) {
        unlocked();
    }
}

const SMOOTH: SamplerDescFfi =
    SamplerDescFfi { min: Filter::Linear as u8, mag: Filter::Linear as u8, mip: 2, wrap: 0, compare: 0xFF, wrap_t: 0xFF, _pad: [0; 2], aniso: 1.0, lod_bias: 0.0 };

fn ask(gl: u32, fmt: Format, side: i32, mips: i32) -> Ask<'static> {
    Ask { gl, fmt, w: side, h: side, mips, grey: false, sampler: SMOOTH, label: "tex a" }
}

fn texels(seed: u32, a: &Ask<'_>) -> Vec<Vec<u8>> {
    let d = desc_of(a.fmt, a.w, a.h, a.mips, false);
    (0..a.mips).map(|l| (0..level_bytes(&d, l)).map(|i| (i as u32 * 31 + seed * 7 + l as u32) as u8).collect()).collect()
}

fn make(dev: &Fake, a: &Ask<'_>) -> Vec<Vec<u8>> {
    create(dev, &Shim, a);
    let t = texels(a.gl, a);
    for (l, b) in t.iter().enumerate() {
        assert!(upload(dev, a.gl, l as i32, b));
    }
    dev.c.borrow_mut().frame += 3;
    table::vk_mark_held(a.gl, dev.frame());
    t
}

/// The device's textures, while no other test has them.
fn on(dev: &Fake, play: impl FnOnce()) {
    let _serial = crate::TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    attach(None, Some(dev));
    play();
    attach(Some(dev), None);
    assert_eq!(table::vk_kept_sums(), (0, 0));
    assert!(dev.c.borrow().buffers.is_empty(), "the spare goes with the device");
}

#[test]
fn a_full_device_puts_out_the_one_drawn_longest_ago_and_takes_it_back_whole() {
    let dev = Fake::new(1, 3 * 340);
    on(&dev, || {
        let made: Vec<_> = [(1, Format::Rgba8), (2, Format::Rgba8), (3, Format::Rgba8)].map(|(gl, f)| make(&dev, &ask(gl, f, 8, 4))).into();
        dev.c.borrow_mut().frame += 3;
        table::vk_mark_held(1, dev.frame() - 1);
        make(&dev, &ask(4, Format::Bc3, 8, 1));
        assert_eq!((table::vk_resident(1), table::vk_resident(2), table::vk_resident(3)), (true, false, true));
        assert_eq!(dev.nested.get(), Some(false), "an eviction ran inside another");
        assert_eq!(table::vk_kept_sums(), (340, 1));
        frame_end(&dev, &Shim);
        assert!(!table::vk_resident(2), "nobody asked for it");
        forget(&dev, 4);
        table::vk_mark_drawn(2, true, dev.frame());
        frame_end(&dev, &Shim);
        for (gl, t) in (1..).zip(&made) {
            assert_eq!(dev.holds(gl).as_ref(), Some(t), "{gl}");
        }
        assert_eq!(table::vk_kept_sums(), (0, 0));
        (1..4).for_each(|gl| forget(&dev, gl));
        let c = dev.c.borrow();
        assert_eq!((c.used, c.images.len(), c.seats.len()), (0, 0, 0));
    });
}

#[test]
fn a_readback_of_any_size_brings_every_row_back() {
    for (host, shares) in [(i64::MAX, false), (LEAST_READBACK, false), (SPARE_READBACK, true)] {
        let dev = Fake::new(2, 1 << 22);
        dev.c.borrow_mut().shares = shares;
        dev.c.borrow_mut().host_left = host;
        on(&dev, || {
            let kinds = [(1, Format::Rgba8, 64, 7), (2, Format::Bc1, 128, 8), (3, Format::R8, 65, 1), (4, Format::Bc7, 6, 3)];
            let made: Vec<_> = kinds.map(|(gl, f, side, mips)| make(&dev, &ask(gl, f, side, mips))).into();
            dev.c.borrow_mut().frame += 3;
            if shares {
                dev.c.borrow_mut().host_left = 0;
            }
            assert!(evict(&dev, &Shim, i64::MAX));
            assert_eq!((dev.c.borrow().used, table::vk_parked_len()), (0, 4));
            (1..5).for_each(|gl| _ = table::vk_mark_drawn(gl, true, dev.frame()));
            frame_end(&dev, &Shim);
            for (gl, t) in (1..).zip(&made) {
                assert_eq!(dev.holds(gl).as_ref(), Some(t), "{gl} through {host}");
            }
            (1..5).for_each(|gl| forget(&dev, gl));
        });
    }
}

#[test]
fn a_refusal_half_way_loses_nothing() {
    let dev = Fake::new(3, 1 << 20);
    on(&dev, || {
        let a = ask(1, Format::Rgba8, 16, 5);
        let t = make(&dev, &a);
        dev.c.borrow_mut().frame += 3;
        dev.c.borrow_mut().refuse_submit = 1;
        assert!(!evict(&dev, &Shim, 1) && table::vk_resident(1));
        fail_reads_for_check(true);
        assert!(!evict(&dev, &Shim, 1) && table::vk_resident(1) && table::vk_kept_sums() == (0, 0));
        fail_reads_for_check(false);
        assert!(evict(&dev, &Shim, 1) && !table::vk_resident(1));
        table::vk_mark_drawn(1, true, dev.frame());
        dev.c.borrow_mut().refuse_upload = 1;
        frame_end(&dev, &Shim);
        assert!(!table::vk_resident(1) && dev.c.borrow().used == 0, "half of it is not shown");
        dev.c.borrow_mut().frame += MOVE_BACK_PERIOD;
        frame_end(&dev, &Shim);
        assert_eq!(dev.holds(1), Some(t));
        forget(&dev, 1);
    });
}

#[test]
fn a_device_that_is_gone_is_asked_nothing() {
    let dev = Fake::new(4, 100);
    on(&dev, || {
        make(&dev, &ask(1, Format::R8, 4, 1));
        let other = Fake::new(5, 100);
        assert!(!evict(&other, &Shim, 1), "another device's textures are not its to put out");
        assert!(create(&Gone, &Shim, &ask(2, Format::R8, 4, 1)).is_null() && !table::vk_has(2));
        forget(&dev, 1);
    });
}

/// What was asked of C#, in order.
#[derive(Default)]
struct Heard(RefCell<Vec<String>>);

impl Heard {
    fn note(&self, what: &str) {
        unlocked();
        self.0.borrow_mut().push(what.into());
    }
    fn take(&self) -> Vec<String> {
        core::mem::take(&mut self.0.borrow_mut())
    }
}

impl Host for Heard {
    fn hold(&self) {
        self.note("hold");
        table::vk_mark_held(1, i64::MAX);
    }
    fn seated(&self) {
        self.note("seated");
    }
    fn refused_for_room(&self, bytes: i64) {
        self.note(&format!("no room for {bytes}"));
    }
    fn may_submit(&self, list: &str) -> bool {
        self.note(list);
        true
    }
    fn landed(&self) {
        self.note("landed");
    }
    fn say(&self, line: &str, refused: bool) {
        self.note(&format!("{refused}: {}", line.split_once(':').unwrap().1));
    }
}

#[test]
fn what_only_c_sharp_knows_is_asked_there() {
    let dev = Fake::new(6, 512);
    let heard = Heard::default();
    on(&dev, || {
        make(&dev, &ask(1, Format::R8, 16, 1));
        make(&dev, &ask(2, Format::R8, 16, 1));
        assert_eq!(heard.take(), [""; 0]);
        dev.c.borrow_mut().frame += 9;
        create(&dev, &heard, &ask(3, Format::R8, 16, 1));
        assert_eq!(heard.take(), ["hold", "evict textures", "landed", "landed"]);
        assert!(table::vk_resident(1) && !table::vk_resident(2), "one a record holds stays, though drawn longer ago");
        table::vk_mark_held(3, i64::MAX);
        let line = "false:  [vram] texture waits for room: tex a needs 0 MiB of device memory and none is free \
                    -- it draws as the stand-in until there is room";
        create(&dev, &heard, &ask(4, Format::R8, 16, 1));
        assert_eq!(heard.take(), ["hold", "no room for 256", line]);
        create(&dev, &heard, &ask(5, Format::R8, 16, 1));
        assert_eq!(heard.take(), ["hold", "no room for 256"], "one line a label");
        frame_end(&dev, &heard);
        forget(&dev, 3);
        table::vk_mark_drawn(2, true, dev.frame());
        frame_end(&dev, &heard);
        frame_end(&dev, &heard);
        assert_eq!(heard.take(), ["seated"]);
        create(&dev, &heard, &ask(6, Format::R8, 0, 1));
        assert_eq!(heard.take(), ["true:  REFUSED tex a: invalid dimensions 0x0 mips=1 -- the texture draws as the stand-in on Vulkan"]);
        [1, 2, 4, 5].into_iter().for_each(|gl| forget(&dev, gl));
    });
}

#[test]
fn a_sampler_is_kept_in_the_tables_words() {
    let clamp = SamplerDescFfi { wrap: 1, mag: 0, mip: 1, aniso: 4.0, ..SMOOTH };
    let p = sampler_pod(&clamp);
    assert_eq!((p.min, p.mag, p.mip, p.wrap_s, p.wrap_t, p.aniso), (1, 0, 1, 1, 0, 4.0));
    assert_eq!(sampler_pod(&SamplerDescFfi { wrap_t: 1, ..clamp }).wrap_t, 1);
}

#[test]
fn a_size_is_said_to_one_place() {
    let said = |b: i64| String::from(waits_line("x", b).split_once("needs ").unwrap().1.split_once(" MiB").unwrap().0);
    assert_eq!([64 << 20, 3 << 19, 1 << 18, 1, 0].map(said), ["64", "1.5", "0.3", "0", "0"]);
}
