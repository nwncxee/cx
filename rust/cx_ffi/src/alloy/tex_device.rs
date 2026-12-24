//! C ABI of the owned textures on the device (`cx_alloy::tex_device`), C# side `managed/Alloy/VkTextures.Device.cs`.
//!
//! **Thread:** every export is the render thread's. Each may call back into C# through [`HostCalls`], and holds no lock
//! when it does; a callback answers, it never throws.

use cx_alloy::tex_device::jobs::{self, Job, Went};
use cx_alloy::tex_device::motion::{self, Moved};
use cx_alloy::tex_device::palette::{self, PaletteCopy, PaletteTable};
use cx_alloy::tex_device::{self as tex, Ask, Gone, Host, Made, TexDevice};
use cx_core::graphics::tex_motion::{Ripple, Sheet};
use cx_vk::Device;
use cx_vk::error::{Outcome, Refusal};
use cx_vk::types::{BindlessHandle, BufferId, Format, ImageDescFfi, ImageId, SamplerDescFfi, SamplerId};

use super::pass::{bytes_in, dev_in};
use crate::graphics::tex_upload::PictureView;
use crate::graphics::vk_device::slice_out;

/// C#'s half (`cx_alloy::tex_device::Host`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HostCalls {
    hold: extern "C" fn(),
    seated: extern "C" fn(),
    refused_for_room: extern "C" fn(i64),
    may_submit: extern "C" fn(*const u8, usize) -> u8,
    landed: extern "C" fn(),
    say: extern "C" fn(*const u8, usize, u8),
}

impl Host for HostCalls {
    fn hold(&self) {
        (self.hold)();
    }
    fn seated(&self) {
        (self.seated)();
    }
    fn refused_for_room(&self, bytes: i64) {
        (self.refused_for_room)(bytes);
    }
    fn may_submit(&self, list: &str) -> bool {
        (self.may_submit)(list.as_ptr(), list.len()) != 0
    }
    fn landed(&self) {
        (self.landed)();
    }
    fn say(&self, line: &str, refused: bool) {
        (self.say)(line.as_ptr(), line.len(), refused.into());
    }
}

/// A self-check's device, call for call as [`TexDevice`] has them; `at` is the check's own number for it.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct LentCalls {
    frame: extern "C" fn(at: isize) -> i64,
    shares_host: extern "C" fn(at: isize) -> u8,
    /// `room` is set to 1 when the id is 0 for want of it.
    image: extern "C" fn(at: isize, desc: *const ImageDescFfi, label: *const u8, len: usize, last_try: u8, room: *mut u8) -> u32,
    evict_wanted: extern "C" fn(at: isize) -> i64,
    sampler: extern "C" fn(at: isize, desc: *const SamplerDescFfi) -> u32,
    upload: extern "C" fn(at: isize, image: u32, mip: i32, bytes: *const u8, len: usize) -> u8,
    generate_mips: extern "C" fn(at: isize, image: u32),
    bind: extern "C" fn(at: isize, image: u32, sampler: u32) -> u64,
    unbind: extern "C" fn(at: isize, handle: u64),
    drop_image: extern "C" fn(at: isize, image: u32),
    drop_now: extern "C" fn(at: isize, image: u32, handle: u64),
    readback: extern "C" fn(at: isize, want: i64, least: i64, got: *mut i64) -> u32,
    drop_buffer: extern "C" fn(at: isize, buffer: u32),
    submit: extern "C" fn(at: isize, bytes: *const u8, len: usize) -> u8,
    wait: extern "C" fn(at: isize) -> u8,
    read: extern "C" fn(at: isize, buffer: u32, offset: i64, to: *mut u8, len: usize) -> u8,
    has_staging: extern "C" fn(at: isize, bytes: i64) -> u8,
    stage: extern "C" fn(at: isize, image: u32, mip: i32, bytes: *const u8, len: usize) -> u8,
    tag: extern "C" fn(at: isize, tag: u32),
    cancel: extern "C" fn(at: isize, image: u32),
    send: extern "C" fn(at: isize, refused: *mut u32, cap: usize) -> usize,
    poll: extern "C" fn(at: isize, done: *mut u32, cap: usize) -> usize,
}

struct Lent {
    at: isize,
    ask: LentCalls,
}

impl TexDevice for Lent {
    fn key(&self) -> usize {
        self.at as usize
    }
    fn frame(&self) -> i64 {
        (self.ask.frame)(self.at)
    }
    fn shares_host(&self) -> bool {
        (self.ask.shares_host)(self.at) != 0
    }
    fn image(&self, desc: &ImageDescFfi, label: &str, last_try: bool) -> Outcome<ImageId> {
        let mut room = 0;
        match (self.ask.image)(self.at, desc, label.as_ptr(), label.len(), last_try.into(), &mut room) {
            0 if room != 0 => Err(Refusal::NoRoom),
            0 => Err(Refusal::Driver),
            id => Ok(ImageId(id)),
        }
    }
    fn evict_wanted(&self) -> i64 {
        (self.ask.evict_wanted)(self.at)
    }
    fn sampler(&self, desc: &SamplerDescFfi) -> SamplerId {
        SamplerId((self.ask.sampler)(self.at, desc))
    }
    fn upload(&self, id: ImageId, mip: i32, bytes: &[u8]) -> bool {
        (self.ask.upload)(self.at, id.0, mip, bytes.as_ptr(), bytes.len()) != 0
    }
    fn generate_mips(&self, id: ImageId) {
        (self.ask.generate_mips)(self.at, id.0);
    }
    fn bind(&self, id: ImageId, sampler: SamplerId) -> BindlessHandle {
        BindlessHandle((self.ask.bind)(self.at, id.0, sampler.0))
    }
    fn unbind(&self, h: BindlessHandle) {
        (self.ask.unbind)(self.at, h.0);
    }
    fn drop_image(&self, id: ImageId) {
        (self.ask.drop_image)(self.at, id.0);
    }
    fn drop_now(&self, id: ImageId, h: BindlessHandle) {
        (self.ask.drop_now)(self.at, id.0, h.0);
    }
    fn readback(&self, want: i64, least: i64, _label: &str) -> Option<(BufferId, i64)> {
        let mut got = 0;
        let id = (self.ask.readback)(self.at, want, least, &mut got);
        (id != 0).then_some((BufferId(id), got))
    }
    fn drop_buffer(&self, id: BufferId) {
        (self.ask.drop_buffer)(self.at, id.0);
    }
    fn submit(&self, bytes: &[u8], _name: &str) -> bool {
        (self.ask.submit)(self.at, bytes.as_ptr(), bytes.len()) != 0
    }
    fn wait(&self) -> bool {
        (self.ask.wait)(self.at) != 0
    }
    fn read(&self, id: BufferId, offset: i64, to: &mut [u8]) -> bool {
        (self.ask.read)(self.at, id.0, offset, to.as_mut_ptr(), to.len()) != 0
    }
    fn has_staging(&self, bytes: i64) -> bool {
        (self.ask.has_staging)(self.at, bytes) != 0
    }
    fn stage(&self, id: ImageId, mip: i32, bytes: &[u8]) -> bool {
        (self.ask.stage)(self.at, id.0, mip, bytes.as_ptr(), bytes.len()) != 0
    }
    fn tag(&self, tag: u32) {
        (self.ask.tag)(self.at, tag);
    }
    fn cancel(&self, id: ImageId) {
        (self.ask.cancel)(self.at, id.0);
    }
    fn send(&self, refused: &mut [u32]) -> usize {
        (self.ask.send)(self.at, refused.as_mut_ptr(), refused.len()).min(refused.len())
    }
    fn poll(&self, done: &mut [u32]) -> usize {
        (self.ask.poll)(self.at, done.as_mut_ptr(), done.len()).min(done.len())
    }
}

/// Which device is asked, and who answers for C#.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OnDevice {
    /// Null for a device that is gone, or for one a check lent.
    dev: *const Device,
    /// Null in a session.
    lent: *const LentCalls,
    at: isize,
    host: *const HostCalls,
}

impl OnDevice {
    /// Runs `f` on the device `on` names, or `None` for a pointer that is no [`OnDevice`].
    ///
    /// # Safety
    /// A non-null `on` is one, `dev` in it as [`dev_in`], its tables null or whole.
    unsafe fn with<R>(on: *const Self, f: impl FnOnce(&dyn TexDevice, &dyn Host) -> R) -> Option<R> {
        // SAFETY: the caller's.
        let o = unsafe { on.as_ref() }?;
        // SAFETY: the caller's.
        let host = unsafe { o.host.as_ref() }?;
        // SAFETY: the caller's.
        Some(match (unsafe { dev_in(o.dev) }, unsafe { o.lent.as_ref() }) {
            (Some(d), _) => f(d, host),
            (None, Some(&ask)) => f(&Lent { at: o.at, ask }, host),
            (None, None) => f(&Gone, host),
        })
    }
}

/// What C# asks to have made, its label apart (`cx_alloy::tex_device::Ask`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AskView {
    sampler: SamplerDescFfi,
    gl: u32,
    w: i32,
    h: i32,
    mips: i32,
    fmt: u8,
    grey: u8,
    _pad: [u8; 2],
}

/// # Safety
/// As [`cxrs_tex_device_create`]'s.
unsafe fn asked<'a>(ask: *const AskView, label: *const u8, len: usize) -> Option<Ask<'a>> {
    // SAFETY: the caller's.
    let (v, label) = unsafe { (ask.as_ref()?, bytes_in(label, len)?) };
    Some(Ask {
        gl: v.gl,
        fmt: Format::from_u8(v.fmt)?,
        w: v.w,
        h: v.h,
        mips: v.mips,
        grey: v.grey != 0,
        sampler: v.sampler,
        label: core::str::from_utf8(label).ok()?,
    })
}

/// `new`'s textures from now on, or none's when it is null; what `old` had is forgotten.
///
/// # Safety
/// Each as [`OnDevice::with`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_device_attach(old: *const OnDevice, new: *const OnDevice) {
    // SAFETY: the caller's.
    unsafe {
        OnDevice::with(old, |o, _| {
            if OnDevice::with(new, |n, _| tex::attach(Some(o), Some(n))).is_none() {
                tex::attach(Some(o), None);
            }
        })
        .or_else(|| OnDevice::with(new, |n, _| tex::attach(None, Some(n))))
        .unwrap_or_else(|| tex::attach(None, None));
    }
}

/// A new image under a name, whatever it held: its id, or 0 when it waits for room or was refused.
///
/// # Safety
/// `on` as [`OnDevice::with`]; `ask` readable; `label` readable for `len` bytes of UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_device_create(on: *const OnDevice, ask: *const AskView, label: *const u8, len: usize) -> u32 {
    // SAFETY: the caller's.
    unsafe {
        let Some(ask) = asked(ask, label, len) else { return 0 };
        OnDevice::with(on, |d, h| tex::create(d, h, &ask).0).unwrap_or(0)
    }
}

/// The same, but not yet drawable: [`cxrs_tex_device_seat`] makes it so once its texels are there.
///
/// # Safety
/// As [`cxrs_tex_device_create`]; `out` has room for one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_device_begin(on: *const OnDevice, ask: *const AskView, label: *const u8, len: usize, out: *mut Made) {
    // SAFETY: the caller's.
    unsafe {
        let made = asked(ask, label, len).and_then(|a| OnDevice::with(on, |d, h| tex::begin(d, h, &a)));
        out.write(made.unwrap_or_default());
    }
}

/// An image [`cxrs_tex_device_begin`] made goes under its name.
///
/// # Safety
/// As [`cxrs_tex_device_create`]; `made` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_device_seat(on: *const OnDevice, ask: *const AskView, label: *const u8, len: usize, made: *const Made) {
    // SAFETY: the caller's.
    unsafe {
        if let (Some(ask), Some(made)) = (asked(ask, label, len), made.as_ref()) {
            OnDevice::with(on, |d, _| {
                tex::forget(d, ask.gl);
                tex::seat(d, &ask, made);
            });
        }
    }
}

/// One level's texels, onto the image or kept for when it has room.
///
/// # Safety
/// `on` as [`OnDevice::with`]; `bytes` readable for `len`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_device_upload(on: *const OnDevice, gl: u32, level: i32, bytes: *const u8, len: usize) -> u8 {
    // SAFETY: the caller's.
    unsafe {
        let Some(bytes) = bytes_in(bytes, len) else { return 0 };
        OnDevice::with(on, |d, _| tex::upload(d, gl, level, bytes)).unwrap_or(false).into()
    }
}

/// The levels below the first, made from it now or once it has room.
///
/// # Safety
/// `on` as [`OnDevice::with`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_device_generate_mips(on: *const OnDevice, gl: u32) {
    // SAFETY: the caller's.
    unsafe { OnDevice::with(on, |d, _| tex::generate_mips(d, gl)) };
}

/// The name died.
///
/// # Safety
/// `on` as [`OnDevice::with`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_device_forget(on: *const OnDevice, gl: u32) {
    // SAFETY: the caller's.
    unsafe { OnDevice::with(on, |d, _| tex::forget(d, gl)) };
}

/// `src`'s image under `gl` too, read through `sampler`: 0 when it has none now.
///
/// # Safety
/// `on` as [`OnDevice::with`]; `sampler` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_device_clone(on: *const OnDevice, src: u32, gl: u32, sampler: *const SamplerDescFfi) -> u8 {
    // SAFETY: the caller's.
    unsafe {
        let Some(s) = sampler.as_ref() else { return 0 };
        OnDevice::with(on, |d, _| tex::clone_as(d, src, gl, s)).unwrap_or(false).into()
    }
}

/// About `bytes` of idle textures out of the device's memory: 1 when any went.
///
/// # Safety
/// `on` as [`OnDevice::with`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_device_evict(on: *const OnDevice, bytes: i64) -> u8 {
    // SAFETY: the caller's.
    unsafe { OnDevice::with(on, |d, h| tex::evict(d, h, bytes)) }.unwrap_or(false).into()
}

/// A frame ended: what waits for room and was asked for tries again.
///
/// # Safety
/// `on` as [`OnDevice::with`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_device_frame_end(on: *const OnDevice) {
    // SAFETY: the caller's.
    unsafe { OnDevice::with(on, |d, h| tex::frame_end(d, h)) };
}

/// Counts a texture whose image could not be made, and says `why` the first few times.
///
/// # Safety
/// `on` as [`OnDevice::with`]; `why` readable for `len` bytes of UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_device_refuse(on: *const OnDevice, why: *const u8, len: usize) {
    // SAFETY: the caller's.
    unsafe {
        let why = bytes_in(why, len).and_then(|b| core::str::from_utf8(b).ok()).unwrap_or("");
        OnDevice::with(on, |_, h| tex::refuse(h, why));
    }
}

/// A decoded picture, its name and its sampler (`cx_alloy::tex_device::jobs::Job`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct JobView {
    picture: PictureView,
    texels: *const u8,
    label: *const u8,
    label_len: usize,
    sampler: SamplerDescFfi,
    gl: u32,
}

/// Runs `f` on `job` and answers what became of it: 0 up, 1 no format, 2 too short, 3 refused, 4 `level` refused, 5 moving,
/// 6 no room in the lane.
///
/// # Safety
/// `on` as [`OnDevice::with`]; `job` readable, with `picture.bytes` texels and a label of UTF-8; `level` has room for one.
unsafe fn job(
    on: *const OnDevice,
    job: *const JobView,
    level: *mut i32,
    f: impl FnOnce(&dyn TexDevice, &dyn Host, &Job<'_>) -> Went,
) -> u8 {
    // SAFETY: the caller's.
    unsafe {
        let Some(v) = job.as_ref() else { return 3 };
        let texels = usize::try_from(v.picture.bytes).ok().and_then(|n| bytes_in(v.texels, n)).unwrap_or_default();
        let label = bytes_in(v.label, v.label_len).and_then(|b| core::str::from_utf8(b).ok()).unwrap_or_default();
        let j = Job { gl: v.gl, picture: v.picture.into(), texels, sampler: v.sampler, label };
        match OnDevice::with(on, |d, h| f(d, h, &j)).unwrap_or(Went::Refused) {
            Went::Up => 0,
            Went::NoFormat => 1,
            Went::Short => 2,
            Went::Refused => 3,
            Went::Level(l) => {
                level.write(l);
                4
            }
            Went::Moving => 5,
            Went::NoStaging => 6,
        }
    }
}

/// A picture onto the device now.
///
/// # Safety
/// As [`job`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_device_put(on: *const OnDevice, view: *const JobView, level: *mut i32) -> u8 {
    // SAFETY: the caller's.
    unsafe { job(on, view, level, |d, h, j| jobs::put(d, h, j)) }
}

/// A picture onto the transfer lane under `tag`.
///
/// # Safety
/// As [`job`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_device_put_later(on: *const OnDevice, view: *const JobView, tag: u32, level: *mut i32) -> u8 {
    // SAFETY: the caller's.
    unsafe { job(on, view, level, |d, h, j| jobs::put_later(d, h, j, tag)) }
}

/// `tag`'s image goes under its name: 0 when the device changed meanwhile.
///
/// # Safety
/// `on` as [`OnDevice::with`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_device_complete(on: *const OnDevice, tag: u32) -> u8 {
    // SAFETY: the caller's.
    unsafe { OnDevice::with(on, |d, _| jobs::complete(d, tag)) }.unwrap_or(false).into()
}

/// Nobody wants `tag`'s image any more.
///
/// # Safety
/// `on` as [`OnDevice::with`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_device_abandon(on: *const OnDevice, tag: u32) {
    // SAFETY: the caller's.
    unsafe { OnDevice::with(on, |d, _| jobs::abandon(d, tag)) };
}

/// The device the lane was on is gone.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tex_device_drop_moving() {
    jobs::drop_moving();
}

/// Images the lane is moving, for a check's count.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tex_device_moving() -> usize {
    jobs::moving()
}

/// 1 when the lane can take `bytes` more now.
///
/// # Safety
/// `on` as [`OnDevice::with`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_device_has_staging(on: *const OnDevice, bytes: i64) -> u8 {
    // SAFETY: the caller's.
    unsafe { OnDevice::with(on, |d, _| d.has_staging(bytes)) }.unwrap_or(false).into()
}

/// Sends what the lane holds: how many tags its queue would not take, which go to `refused`.
///
/// # Safety
/// `on` as [`OnDevice::with`]; `refused` has room for `cap`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_device_send(on: *const OnDevice, refused: *mut u32, cap: usize) -> usize {
    // SAFETY: the caller's.
    unsafe {
        let Some(to) = slice_out(refused, cap) else { return 0 };
        OnDevice::with(on, |d, _| d.send(to)).unwrap_or(0)
    }
}

/// The transfers that are done, at most `cap`: how many.
///
/// # Safety
/// As [`cxrs_tex_device_send`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_device_poll(on: *const OnDevice, done: *mut u32, cap: usize) -> usize {
    // SAFETY: the caller's.
    unsafe {
        let Some(to) = slice_out(done, cap) else { return 0 };
        OnDevice::with(on, |d, _| d.poll(to)).unwrap_or(0)
    }
}

/// Moves the flipbooks on by `cycles` seconds and the ripples by `ripples`.
///
/// # Safety
/// `on` as [`OnDevice::with`]; `out` has room for one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_device_step(on: *const OnDevice, cycles: f32, ripples: f32, out: *mut Moved) {
    // SAFETY: the caller's.
    unsafe { out.write(OnDevice::with(on, |d, _| motion::step(d, cycles, ripples)).unwrap_or_default()) };
}

/// For a check: cell `frame` of `sheet` and `ripple` as it stands, whichever is not null, into `gl`'s image.
///
/// # Safety
/// `on` as [`OnDevice::with`]; `sheet` and `ripple` each null or one nothing else uses; `out` has room for one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_device_show(
    on: *const OnDevice,
    gl: u32,
    sheet: *mut Sheet,
    frame: i32,
    ripple: *mut Ripple,
    out: *mut Moved,
) {
    // SAFETY: the caller's.
    unsafe {
        let mut done = Moved::default();
        OnDevice::with(on, |d, _| {
            if let Some(sheet) = sheet.as_mut() {
                motion::show_cell(d, gl, sheet, frame, &mut done);
            }
            if let Some(ripple) = ripple.as_mut() {
                motion::show_warp(d, gl, ripple, &mut done);
            }
        });
        out.write(done);
    }
}

/// The master palette, at one address for good.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tex_palette_table() -> *const PaletteTable {
    palette::at()
}

/// A palette file's texels into `slot`.
///
/// # Safety
/// `rgba` readable for `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_palette_fill(slot: i32, rgba: *const u8, len: usize, w: i32, h: i32) {
    // SAFETY: the caller's.
    if let Some(rgba) = unsafe { bytes_in(rgba, len) } {
        palette::fill(slot, rgba, w, h);
    }
}

/// The palette is to be sent as it is now: 0 when no slot was ever filled.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tex_palette_make() -> u8 {
    palette::make().into()
}

/// The device is gone, and the palette's name with it.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tex_palette_lost() {
    palette::lost();
}

/// Brings `copy` up to the palette, or to `rgba` as send `sends` when there is one (a check's own).
///
/// # Safety
/// `on` as [`OnDevice::with`]; `copy` one copy; `label` readable for `label_len` bytes of UTF-8, and `rgba` for `len` or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_palette_send(
    on: *const OnDevice,
    copy: *mut PaletteCopy,
    label: *const u8,
    label_len: usize,
    rgba: *const u8,
    len: usize,
    sends: i64,
) {
    // SAFETY: the caller's.
    unsafe {
        let Some(copy) = copy.as_mut() else { return };
        let label = bytes_in(label, label_len).and_then(|b| core::str::from_utf8(b).ok()).unwrap_or_default();
        let own = if rgba.is_null() { None } else { bytes_in(rgba, len) };
        OnDevice::with(on, |d, h| match own {
            Some(rgba) => palette::send_bytes(d, h, copy, label, rgba, sends),
            None => palette::send(d, h, copy, label),
        });
    }
}

/// A check's hold on the size of an eviction's readback.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tex_device_cap_readback(most: i64) {
    tex::cap_readback_for_check(most);
}

/// A check's device that cannot be read back.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tex_device_fail_reads(fail: u8) {
    tex::fail_reads_for_check(fail != 0);
}

/// The byte size of a mirrored struct: 0 [`OnDevice`], 1 [`AskView`], 2 [`Made`], 3 [`HostCalls`], 4 [`LentCalls`],
/// 5 [`JobView`], 6 [`PaletteTable`], 7 [`PaletteCopy`], 8 [`Moved`]; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tex_device_abi_size(which: u32) -> usize {
    match which {
        0 => size_of::<OnDevice>(),
        1 => size_of::<AskView>(),
        2 => size_of::<Made>(),
        3 => size_of::<HostCalls>(),
        4 => size_of::<LentCalls>(),
        5 => size_of::<JobView>(),
        6 => size_of::<PaletteTable>(),
        7 => size_of::<PaletteCopy>(),
        8 => size_of::<Moved>(),
        _ => 0,
    }
}
