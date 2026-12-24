use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use core::cell::{Cell, RefCell};

use cx_vk::execute::stream::{Cmd, Reader};
use cx_vk::types::Filter;

use super::jobs::{self, Job, Went};
use super::*;
use cx_core::graphics::tex_upload::{Picture, Texels};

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
    /// The transfer lane: bytes it still takes, what is staged for no tag yet, sent never, and on its way.
    lane_left: i64,
    staged: Vec<Copy>,
    batch: Vec<(u32, Vec<Copy>)>,
    flying: Vec<(u32, Vec<Copy>)>,
    refuse_send: u32,
    mipped: Vec<u32>,
}

/// One level on its way to an image.
type Copy = (u32, i32, Vec<u8>);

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
    fn generate_mips(&self, id: ImageId) {
        self.c.borrow_mut().mipped.push(id.0);
    }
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
    fn has_staging(&self, bytes: i64) -> bool {
        self.c.borrow().lane_left >= bytes
    }
    fn stage(&self, id: ImageId, mip: i32, bytes: &[u8]) -> bool {
        unlocked();
        let mut c = self.c.borrow_mut();
        assert_eq!(bytes.len() as i64, level_bytes(&c.images[&id.0].desc, mip));
        let fits = c.lane_left >= bytes.len() as i64;
        if fits {
            c.lane_left -= bytes.len() as i64;
            c.staged.push((id.0, mip, bytes.into()));
        }
        fits
    }
    fn tag(&self, tag: u32) {
        unlocked();
        let mut c = self.c.borrow_mut();
        let of = core::mem::take(&mut c.staged);
        c.batch.push((tag, of));
    }
    fn cancel(&self, id: ImageId) {
        unlocked();
        self.c.borrow_mut().staged.retain(|s| s.0 != id.0);
    }
    fn send(&self, refused: &mut [u32]) -> usize {
        let c = &mut *self.c.borrow_mut();
        let sent = core::mem::take(&mut c.batch);
        if !spend(&mut c.refuse_send) {
            c.flying.extend(sent);
            return 0;
        }
        for (to, (tag, _)) in refused.iter_mut().zip(&sent) {
            *to = *tag;
        }
        sent.len()
    }
    fn poll(&self, done: &mut [u32]) -> usize {
        let c = &mut *self.c.borrow_mut();
        let n = done.len().min(c.flying.len());
        for (to, (tag, copies)) in done.iter_mut().zip(c.flying.drain(..n)) {
            *to = tag;
            for (id, mip, bytes) in copies {
                c.lane_left += bytes.len() as i64;
                if let Some(i) = c.images.get_mut(&id) {
                    i.levels[mip as usize] = bytes;
                }
            }
        }
        n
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
            // A quarter as wide where every byte is watched.
            let less = if cfg!(miri) { 2 } else { 0 };
            let kinds = [(1, Format::Rgba8, 64 >> less, 7 - less), (2, Format::Bc1, 128 >> less, 8 - less), (3, Format::R8, 65, 1), (4, Format::Bc7, 6, 3)];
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

/// A chain of `side`'s square and the levels below it, four bytes to the texel.
fn chain(side: i32, levels: i32, seed: u8) -> (Picture, Vec<u8>) {
    let texels: i32 = (0..levels).map(|l| (side >> l).max(1).pow(2)).sum();
    let p = Picture { w: side, h: side, levels, channels: 4, texels: Texels::Chain, ..Picture::default() };
    (p, (0..texels * 4).map(|i| (i as u8).wrapping_mul(31) ^ seed).collect())
}

fn job<'a>(gl: u32, picture: Picture, texels: &'a [u8]) -> Job<'a> {
    Job { gl, picture, texels, sampler: SMOOTH, label: "tex j" }
}

#[test]
fn a_picture_goes_up_at_once_or_later_and_reads_the_same() {
    let dev = Fake::new(8, 4 * 336);
    on(&dev, || {
        let (p, t) = chain(8, 3, 1);
        let whole = [&t[..256], &t[256..320], &t[320..]].map(Vec::from);
        assert_eq!(jobs::put(&dev, &Shim, &job(1, p, &t)), Went::Up);
        assert_eq!(dev.holds(1).unwrap(), whole);

        assert_eq!(jobs::put_later(&dev, &Shim, &job(2, p, &t), 20), Went::NoStaging, "the lane is full");
        assert_eq!((dev.c.borrow().images.len(), dev.c.borrow().staged.len(), jobs::moving()), (1, 0, 0));
        dev.c.borrow_mut().lane_left = 320;
        assert_eq!(jobs::put_later(&dev, &Shim, &job(2, p, &t), 20), Went::NoStaging, "no room for its last level");
        assert_eq!((dev.c.borrow().images.len(), dev.c.borrow().staged.len(), jobs::moving()), (1, 0, 0));

        dev.c.borrow_mut().lane_left = 4096;
        for (gl, tag) in [(2, 20), (3, 30), (4, 40)] {
            assert_eq!(jobs::put_later(&dev, &Shim, &job(gl, p, &t), tag), Went::Moving);
        }
        assert!(!table::vk_has(2), "nothing draws it yet");
        let mut tags = [0; 8];
        assert_eq!((dev.send(&mut tags), dev.poll(&mut tags), &tags[..3]), (0, 3, &[20, 30, 40][..]));
        assert!(jobs::complete(&dev, 20) && dev.holds(2).unwrap() == whole);
        assert!(!jobs::complete(&dev, 20), "it is seated once");
        jobs::abandon(&dev, 30);
        jobs::abandon(&dev, 30);
        assert_eq!((jobs::moving(), dev.c.borrow().images.len(), table::vk_has(3)), (1, 3, false));
        jobs::drop_moving();
        assert!(!jobs::complete(&dev, 40));
        [1, 2].into_iter().for_each(|gl| forget(&dev, gl));
        assert_eq!(dev.c.borrow().images.len(), 1, "a lost device's image is not destroyed");
        let (left, _) = dev.c.borrow_mut().images.pop_first().unwrap();
        dev.c.borrow_mut().seats.retain(|_, i| *i != left);
    });
}

#[test]
fn an_image_that_arrives_on_another_device_is_not_seated() {
    let dev = Fake::new(9, 4096);
    on(&dev, || {
        let (p, t) = chain(4, 1, 2);
        dev.c.borrow_mut().lane_left = 4096;
        assert_eq!(jobs::put_later(&dev, &Shim, &job(1, p, &t), 10), Went::Moving);
        attach(Some(&dev), None);
        assert!(!jobs::complete(&dev, 10) && !table::vk_has(1));
        assert_eq!((dev.c.borrow().images.len(), jobs::moving()), (0, 0));
    });
}

#[test]
fn a_picture_the_device_cannot_take_leaves_nothing() {
    let dev = Fake::new(10, 4096);
    let heard = Heard::default();
    on(&dev, || {
        let (p, t) = chain(8, 3, 3);
        let first = |heard: &Heard| heard.take().first().map(|s| String::from(s.split(" -- ").next().unwrap()));
        assert_eq!(jobs::put(&dev, &heard, &job(1, p, &t[1..])), Went::Short);
        assert_eq!(first(&heard).unwrap(), "true:  REFUSED tex j: 335 bytes");
        assert_eq!(jobs::put_later(&dev, &heard, &job(1, Picture { texels: Texels::Blocks, gl_fmt: 0x9274, ..p }, &t), 1), Went::NoFormat);
        assert_eq!(first(&heard).unwrap(), "true:  REFUSED tex j: GL format 0x9274");
        dev.c.borrow_mut().refuse_upload = 1;
        assert_eq!(jobs::put(&dev, &Shim, &job(1, p, &t)), Went::Level(0));
        assert_eq!(jobs::put(&Gone, &Shim, &job(1, p, &t)), Went::Refused);
        assert_eq!(jobs::put_later(&Gone, &Shim, &job(1, p, &t), 1), Went::Refused);
        assert!(!table::vk_has(1) && dev.c.borrow().images.is_empty() && dev.c.borrow().seats.is_empty());
    });
}

#[test]
fn a_picture_with_no_room_waits_in_memory_whole() {
    let dev = Fake::new(11, 336);
    on(&dev, || {
        let (p, t) = chain(8, 3, 4);
        assert_eq!(jobs::put(&dev, &Shim, &job(1, p, &t)), Went::Up);
        table::vk_mark_held(1, i64::MAX);
        assert_eq!((jobs::put(&dev, &Shim, &job(2, p, &t)), jobs::put_later(&dev, &Shim, &job(3, p, &t), 9)), (Went::Up, Went::Up));
        assert_eq!((table::vk_kept_sums(), jobs::moving()), ((672, 2), 0));
        for gl in [3, 2] {
            forget(&dev, if gl == 3 { 1 } else { 3 });
            table::vk_mark_drawn(gl, true, dev.frame());
            dev.c.borrow_mut().frame += MOVE_BACK_PERIOD;
            frame_end(&dev, &Shim);
            assert_eq!(dev.holds(gl).unwrap().concat(), t);
        }
        forget(&dev, 2);
    });
}

/// The first 2x2 cell of a sheet four wide, and three bytes to the texel.
#[test]
fn a_cell_and_a_narrow_texel_are_packed_first() {
    let dev = Fake::new(12, 4096);
    on(&dev, || {
        let sheet: Vec<u8> = (0..32).collect();
        let cell = Picture { w: 2, h: 2, levels: 1, channels: 4, row: 4, ..Picture::default() };
        assert_eq!(jobs::put(&dev, &Shim, &job(1, cell, &sheet)), Went::Up);
        assert_eq!(dev.holds(1).unwrap(), [(0..8).chain(16..24).collect::<Vec<u8>>()]);
        let narrow = Picture { row: 0, channels: 3, ..cell };
        assert!(!jobs::whole(&narrow) && !jobs::whole(&cell) && jobs::whole(&chain(8, 3, 0).0));
        assert_eq!(jobs::put(&dev, &Shim, &job(2, narrow, &sheet[..12])), Went::Up);
        assert_eq!(dev.holds(2).unwrap(), [[0, 1, 2, 255, 3, 4, 5, 255, 6, 7, 8, 255, 9, 10, 11, 255]]);
        [1, 2].into_iter().for_each(|gl| forget(&dev, gl));
    });
}

#[test]
fn the_palette_reaches_each_copy_and_a_refused_one_later() {
    use super::palette::{self, PaletteCopy};
    use cx_core::alloy::assets::tables::{PLT_MASTER_BYTES, PLT_ROW_BYTES, PLT_ROWS_PER_SLOT};
    let dev = Fake::new(13, i64::MAX);
    // SAFETY: only this test uses the table, on one thread.
    let t = || unsafe { &*palette::at() };
    let sent = |c: &PaletteCopy| dev.c.borrow().images[&c.image.0].levels[0].clone();
    on(&dev, || {
        let fresh = PaletteCopy { image: ImageId(0), sends: -1, refused: -1, retry_at: 0 };
        let mut copy = fresh;
        assert!(!palette::make(), "nothing is loaded");
        palette::send(&dev, &Shim, &mut copy, "p");
        assert_eq!((copy, t().name, t().sends), (fresh, 0, 0));

        let file: Vec<u8> = [[9u8, 9, 9, 255], [7, 7, 7, 128]].iter().flat_map(|p| p.repeat(256)).collect();
        palette::fill(2, &file, 256, 2);
        if cfg!(miri) {
            // A slot takes seconds where every byte is watched: one is filled, refused, and sent a while later.
            assert!(palette::make());
            dev.c.borrow_mut().refuse_upload = 1;
            palette::send(&dev, &Shim, &mut copy, "p");
            assert_eq!((copy.sends, copy.refused), (-1, 1));
            dev.c.borrow_mut().frame += MOVE_BACK_PERIOD;
            palette::send(&dev, &Shim, &mut copy, "p");
            return assert_eq!((copy.sends, sent(&copy) == t().master), (1, true));
        }
        palette::fill(2, &file, 256, 2);
        palette::fill(7, &file, 256, 2);
        assert_eq!((t().loaded, t().loads, t().set), (1, 2, [0, 0, 1, 0, 0, 0, 0]));
        let row = 2 * PLT_ROWS_PER_SLOT;
        assert_eq!((t().graded[row], t().graded[row + 1], &t().master[row * PLT_ROW_BYTES..][..4]), (1, 0, &[7, 7, 7, 128][..]));

        assert!(palette::make() && palette::make());
        assert_eq!((t().sends, t().name != 0), (1, true));
        dev.c.borrow_mut().refuse_upload = 1;
        palette::send(&dev, &Shim, &mut copy, "p");
        let retry_at = dev.frame() + MOVE_BACK_PERIOD;
        assert_eq!((copy.sends, copy.refused, copy.retry_at), (-1, 1, retry_at));
        palette::send(&dev, &Shim, &mut copy, "p");
        assert_eq!(copy.sends, -1, "not again at once");
        palette::fill(3, &file, 256, 2);
        assert!(palette::make());
        palette::send(&dev, &Shim, &mut copy, "p");
        assert_eq!((copy.sends, sent(&copy) == t().master), (2, true), "a newer one waits for nothing");
        assert_eq!((sent(&copy).len(), dev.c.borrow().images.len()), (PLT_MASTER_BYTES, 1));
        palette::fill(3, &file, 256, 1);
        assert!(palette::make());
        dev.c.borrow_mut().refuse_upload = 1;
        palette::send(&dev, &Shim, &mut copy, "p");
        assert_eq!((copy.sends, copy.refused), (2, 3));
        dev.c.borrow_mut().frame += MOVE_BACK_PERIOD;
        palette::send(&dev, &Shim, &mut copy, "p");
        assert_eq!((copy.sends, sent(&copy) == t().master), (3, true), "a refused one is asked again");

        let was = t().name;
        palette::lost();
        assert_eq!(t().name, 0);
        assert!(palette::make() && t().name != was && t().sends == 4);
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

/// The one test of the process that has the registry's slots.
#[test]
fn what_moves_is_shown_only_where_it_is_drawn() {
    use core::sync::atomic::Ordering::Relaxed;
    use cx_core::graphics::tex_motion::{Held, Ripple, RippleWords, Sheet, Texels as Px, Trig};
    use cx_core::graphics::tex_slots::{FlipbookGrid, Image as Landed};
    use cx_host::services::alloy::textures::{lent, slots};

    let dev = Fake::new(77, 1 << 20);
    on(&dev, || {
        let took = |name: &str, gl: u32| {
            create(&dev, &Shim, &ask(gl, Format::Rgba8, 2, 1));
            assert!(upload(&dev, gl, 0, &[0; 16]));
            let name: Vec<u16> = name.encode_utf16().collect();
            let id = slots().acquire(&name, 0, 0, false, 0).id;
            slots().land(id, &Landed { name: gl, ..Landed::default() }, &mut |_| false);
            id
        };
        let (cell, wave) = (VK_FIRST_NAME + 901, VK_FIRST_NAME + 902);
        let (a, b) = (took("sheet", cell), took("pond", wave));
        let px: Vec<u8> = (0..32).collect();
        let sheet = Sheet::new(Px { px: &px, w: 2, h: 2, channels: 4 }, 4, 2, true).ok().unwrap();
        let grid = FlipbookGrid { num_x: 2, num_y: 1, fps: 10.0 };
        assert!(slots().file_flipbook(a, 0, grid, Held::new(sheet).ok().unwrap()));
        let words = RippleWords { grid_w: 2, grid_h: 2, angle: 1, amplitude: 5.0, speed: 20.0 };
        let by = Trig { sin: |x| x - x * x * x / 6.0, cos: |x| 1.0 - x * x / 2.0 };
        let pond = || Ripple::new(Px { px: &px[..16], w: 2, h: 2, channels: 4 }, &words, 1, false, by).ok().unwrap().unwrap();
        assert!(slots().file_ripple(b, 0, Held::new(pond()).ok().unwrap()));

        let went = |cells, warps, refused| motion::Moved { cells, warps, refused };
        assert_eq!(motion::step(&dev, 0.2, 0.05), went(1, 1, 0));
        let second: Vec<u8> = (8..16).chain(24..32).collect();
        assert_eq!(dev.holds(cell).unwrap()[0], second);
        assert_eq!(dev.c.borrow().mipped, [table::vk_resident_image(cell)], "the sheet's chain and not the pond's");
        // The pond by hand, on a clock of its own: the same waves and the same warps.
        let mut twin = pond();
        let mut shown = twin.warp().to_vec();
        twin.tick(0.05);
        for frame in 0..12 {
            assert_eq!(dev.holds(wave).unwrap()[0], shown, "after {frame}");
            motion::step(&dev, 0.0, 0.05);
            let due = twin.tick(0.05);
            if due.wave {
                twin.wave();
            }
            if due.warp {
                shown = twin.warp().to_vec();
            }
        }
        // Under a tenth of a second no cell is due.
        assert_eq!(motion::step(&dev, 0.05, 0.0), went(0, 0, 0));
        dev.c.borrow_mut().refuse_upload = 1;
        assert_eq!(motion::step(&dev, 0.2, 0.0), went(1, 0, 1));
        // No image, no device, nobody who holds it: the clocks of what is held run on, and nothing is asked.
        assert_eq!(motion::step(&Gone, 0.2, 0.05), went(0, 0, 0));
        forget(&dev, cell);
        assert_eq!(motion::step(&dev, 0.2, 0.0).cells, 0);
        slots().release(a);
        slots().release(b);
        let was = slots().flipbook_at((a & 0xf_ffff) as usize);
        assert_eq!(motion::step(&dev, 0.2, 0.05), went(0, 0, 0));
        assert_eq!(slots().flipbook_at((a & 0xf_ffff) as usize), was);
        assert_eq!((lent().head.cycling.load(Relaxed), lent().head.rippling.load(Relaxed)), (1, 1));
        forget(&dev, wave);
        slots().trim_idle();
        assert_eq!(motion::step(&dev, 0.2, 0.05), went(0, 0, 0));
        assert_eq!((lent().head.cycling.load(Relaxed), lent().head.rippling.load(Relaxed)), (0, 0));
    });
}

/// A host whose finished work asks for room itself, whenever it is run.
struct Asks<'a> {
    dev: &'a Fake,
    /// What each ask was told, and the submits the device was asked for by then.
    told: RefCell<Vec<(bool, u32)>>,
    submits: Cell<u32>,
    /// Finished work runs now, which must not submit.
    in_done: Cell<bool>,
    refused: Cell<u32>,
}

impl<'a> Asks<'a> {
    fn new(dev: &'a Fake) -> Self {
        Self { dev, told: RefCell::default(), submits: Cell::new(0), in_done: Cell::new(false), refused: Cell::new(0) }
    }
    fn ask(&self) {
        let was = self.in_done.replace(true);
        let freed = evict(self.dev, self, 1);
        self.in_done.set(was);
        self.told.borrow_mut().push((freed, self.submits.get()));
    }
}

impl Host for Asks<'_> {
    fn hold(&self) {
        if !self.in_done.get() {
            self.ask();
        }
    }
    fn seated(&self) {}
    fn refused_for_room(&self, _: i64) {}
    fn may_submit(&self, _: &str) -> bool {
        if self.in_done.get() {
            self.refused.set(self.refused.get() + 1);
            return false;
        }
        self.submits.set(self.submits.get() + 1);
        true
    }
    fn landed(&self) {
        self.ask();
    }
    fn say(&self, _: &str, _: bool) {}
}

/// Work that finishes asks for room at every point an eviction calls out: each is turned away before it chooses a texture.
#[test]
fn an_eviction_never_runs_inside_another() {
    let dev = Fake::new(8, 1 << 20);
    on(&dev, || {
        let made = [1, 2].map(|gl| make(&dev, &ask(gl, Format::Rgba8, 16, 2)));
        dev.c.borrow_mut().frame += 3;
        let host = Asks::new(&dev);
        assert!(evict(&dev, &host, i64::MAX));
        assert_eq!(*host.told.borrow(), [(false, 0), (false, 1), (false, 1)], "at the hold, after the submit and after the wait");
        assert_eq!((host.refused.get(), dev.nested.get()), (0, Some(false)), "one came as far as to ask for a submit");
        assert!(!table::vk_resident(1) && !table::vk_resident(2) && dev.c.borrow().used == 0);
        (1..3).for_each(|gl| _ = table::vk_mark_drawn(gl, true, dev.frame()));
        frame_end(&dev, &Shim);
        for (gl, t) in (1..).zip(&made) {
            assert_eq!(dev.holds(gl).as_ref(), Some(t), "{gl}");
            forget(&dev, gl);
        }
    });
}

/// The same work run when no eviction is under way begins one of its own, which may not submit: it frees nothing, and the next
/// one runs.
#[test]
fn finished_work_that_asks_for_room_by_itself_frees_nothing() {
    let dev = Fake::new(9, 1 << 20);
    on(&dev, || {
        let made = make(&dev, &ask(1, Format::Rgba8, 16, 2));
        dev.c.borrow_mut().frame += 3;
        let host = Asks::new(&dev);
        host.ask();
        assert_eq!((host.told.borrow().as_slice(), host.refused.get()), (&[(false, 0)][..], 1));
        assert_eq!((table::vk_resident(1), dev.holds(1), table::vk_kept_sums()), (true, Some(made), (0, 0)));
        assert!(evict(&dev, &Shim, 1), "the refused one left the next no way in");
        forget(&dev, 1);
    });
}

/// A host whose finished work does something to the textures, once, at the `at`th point an eviction calls out.
struct Meddles<'a> {
    left: Cell<u32>,
    what: &'a dyn Fn(),
}

impl Meddles<'_> {
    fn point(&self) {
        unlocked();
        let left = self.left.get();
        self.left.set(left.saturating_sub(1));
        if left == 1 {
            (self.what)();
        }
    }
}

impl Host for Meddles<'_> {
    fn hold(&self) {
        self.point();
    }
    fn seated(&self) {
        self.point();
    }
    fn refused_for_room(&self, _: i64) {
        self.point();
    }
    fn may_submit(&self, _: &str) -> bool {
        self.point();
        true
    }
    fn landed(&self) {
        self.point();
    }
    fn say(&self, _: &str, _: bool) {}
}

/// Every image has a name and every name its own seat, nothing is destroyed twice (the device sees to that) or left behind.
fn all_accounted_for(dev: &Fake, names: core::ops::Range<u32>, when: &str) {
    let c = dev.c.borrow();
    let on: Vec<_> = names.filter_map(table::vk_get_meta).filter(|m| m.image_id != 0).collect();
    for m in &on {
        assert_eq!(c.seats.get(&u64::from(m.handle)), Some(&m.image_id), "{when}: {}'s seat", m.gl);
        assert!(c.images.contains_key(&m.image_id), "{when}: {} names an image that is gone", m.gl);
    }
    assert_eq!(c.seats.len(), on.len(), "{when}: seats");
    let mut images: Vec<_> = on.iter().map(|m| m.image_id).collect();
    images.sort_unstable();
    images.dedup();
    assert_eq!(c.images.len(), images.len(), "{when}: images");
}

/// Work that forgets a texture, takes its name again, copies it or puts another device in place, at every point an eviction
/// in one piece and in many calls out: what that work touched is left to it, the rest keep their texels.
#[test]
fn an_eviction_leaves_what_changed_under_it() {
    const NAMES: core::ops::Range<u32> = 1..12;
    type Deed = fn(&Fake, u32);
    let deeds: [(&str, Deed); 6] = [
        ("forget", |dev, gl| forget(dev, gl)),
        ("take again", |dev, gl| _ = make(dev, &ask(gl, Format::Rgba8, 8, 4))),
        ("copy", |dev, gl| _ = clone_as(dev, gl, gl + 6, &SMOOTH)),
        ("copy and forget", |dev, gl| {
            clone_as(dev, gl, gl + 6, &SMOOTH);
            forget(dev, gl);
        }),
        ("copy and take again", |dev, gl| {
            clone_as(dev, gl, gl + 6, &SMOOTH);
            make(dev, &ask(gl, Format::Rgba8, 8, 4));
        }),
        ("another device", |dev, _| attach(Some(dev), Some(dev))),
    ];
    // Where every byte is watched, the one deed that gives up what the pieces are read into, on a small texture.
    let small = cfg!(miri);
    let (sizes, victims, side, mips) = if small { (&[64][..], 2..3, 4, 1) } else { (&[i64::MAX, 300][..], 1..4, 8, 4) };
    for (deed, act) in deeds.into_iter().filter(|&(deed, _)| !small || deed == "another device") {
        for &most in sizes {
            for gl in victims.clone() {
                let done = Cell::new(false);
                for at in 1.. {
                    if done.get() {
                        break;
                    }
                    let dev = Fake::new(41, 1 << 20);
                    on(&dev, || {
                        let made = [1, 2, 3].map(|gl| make(&dev, &ask(gl, Format::Rgba8, side, mips)));
                        dev.c.borrow_mut().frame += 3;
                        cap_readback_for_check(most);
                        let host = Meddles { left: Cell::new(at), what: &|| act(&dev, gl) };
                        evict(&dev, &host, i64::MAX);
                        done.set(host.left.get() != 0); // no point is left
                        let when = format!("{deed} {gl} at {at}, pieces of {most}");
                        if deed == "another device" && host.left.get() == 0 {
                            // The names went with the device, which outlives them here: what it still holds is its own to end.
                            assert!(NAMES.into_iter().all(|gl| !table::vk_has(gl)), "{when}");
                            assert_eq!(table::vk_kept_sums(), (0, 0), "{when}");
                            return;
                        }
                        all_accounted_for(&dev, NAMES, &when);
                        assert!(!MIRROR.lock().evicting, "{when}");
                        NAMES.for_each(|gl| _ = table::vk_mark_drawn(gl, true, dev.frame()));
                        dev.c.borrow_mut().frame += MOVE_BACK_PERIOD;
                        frame_end(&dev, &Shim);
                        all_accounted_for(&dev, NAMES, &when);
                        for (name, t) in (1..).zip(&made).filter(|&(n, _)| table::vk_has(n)) {
                            assert_eq!(dev.holds(name).as_ref(), Some(t), "{when}: {name}'s texels");
                        }
                        NAMES.for_each(|gl| forget(&dev, gl));
                        all_accounted_for(&dev, NAMES, &when);
                    });
                }
            }
        }
    }
}

/// Whoever watches the tables looks once for an eviction, in however many pieces it came.
#[test]
fn an_eviction_in_pieces_is_one_change() {
    for most in [i64::MAX, 300] {
        let dev = Fake::new(43, 1 << 20);
        on(&dev, || {
            (1..4).for_each(|gl| _ = make(&dev, &ask(gl, Format::Rgba8, 8, 4)));
            dev.c.borrow_mut().frame += 3;
            cap_readback_for_check(most);
            let was = table::vk_stats_snap();
            assert!(evict(&dev, &Shim, i64::MAX));
            let now = table::vk_stats_snap();
            assert_eq!((now.evictions - was.evictions, now.generation.wrapping_sub(was.generation)), (3, 1), "pieces of {most}");
            (1..4).for_each(|gl| forget(&dev, gl));
        });
    }
}

/// The same work while a texture that waited comes back and room is made for it.
#[test]
fn a_texture_that_died_on_its_way_back_leaves_no_image() {
    for at in 1..6 {
        let dev = Fake::new(42, 2 * 340);
        on(&dev, || {
            (1..3).for_each(|gl| _ = make(&dev, &ask(gl, Format::Rgba8, 8, 4)));
            dev.c.borrow_mut().frame += 3;
            assert!(evict(&dev, &Shim, 1));
            let gone = if table::vk_resident(1) { 2 } else { 1 };
            make(&dev, &ask(3, Format::Rgba8, 8, 4));
            dev.c.borrow_mut().frame += MOVE_BACK_PERIOD;
            table::vk_mark_drawn(gone, true, dev.frame());
            frame_end(&dev, &Meddles { left: Cell::new(at), what: &|| forget(&dev, gone) });
            all_accounted_for(&dev, 1..4, &format!("at {at}"));
            (1..4).for_each(|gl| forget(&dev, gl));
        });
    }
}
