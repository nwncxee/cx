//! The owned textures on the device: made, filled, put out when the heap is full and brought back when it has room.
//! Which names there are, which waits and what texels it waits with is `cx_host::services::alloy::owned_textures`'s; this
//! asks the device, in the order the tables say.
//!
//! **Thread:** the render thread's.
//!
//! **Locks:** [`MIRROR`] and the tables' own lock are each held for a few words of one call. Neither is held while the
//! device or C# ([`Host`]) is asked, and never one inside the other. An eviction asked for inside an eviction is refused:
//! what one makes on its way may find no room either.

use alloc::boxed::Box;
use alloc::format;
use alloc::vec::Vec;

use cx_core::alloy::tex_owned::{
    VK_FIRST_NAME, VK_FMT_BC1, VK_FMT_BC1A, VK_FMT_BC2, VK_FMT_BC3, VK_FMT_BC4, VK_FMT_BC4S, VK_FMT_BC5, VK_FMT_BC5S,
    VK_FMT_BC6S, VK_FMT_BC6U, VK_FMT_BC7, VK_FMT_R8, VK_FMT_RG8, VK_FMT_RGBA8, VK_FMT_UNKNOWN, VkEvictCandidatePod,
    VkSamplerDescPod, VkTexEntryMetaPod, vk_align_level,
};
use cx_core::graphics::vk::backend::{MOVE_BACK_PERIOD, vk_image_bytes, vk_level_bytes, vk_readback_rows};
use cx_host::platform::sync::SpinMutex;
use cx_host::services::alloy::owned_textures as table;
use cx_vk::Device;
use cx_vk::api;
use cx_vk::error::{Outcome, Refusal};
use cx_vk::execute::encode::Encoder;
use cx_vk::types::{
    BindlessHandle, BufferId, CopyToBufferCmd, Format, ImageDescFfi, ImageId, ImageKind, ImageRegion, ImageUse,
    SamplerDescFfi, SamplerId, SubmitFlags, Wrap,
};

pub mod jobs;
pub mod motion;
pub mod palette;
#[cfg(test)]
mod tests;

/// The least an eviction's readback shrinks to when no larger one has room: small enough for a gap a full heap leaves,
/// and a row of the widest texture if that is more.
const LEAST_READBACK: i64 = 64 << 10;

/// Bytes of the readback a device whose readbacks share the textures' heap keeps for evictions: a row of any texture.
const SPARE_READBACK: i64 = 1 << 20;

/// Evictions one create asks for before its last try: a table that keeps freeing too little cannot spin the frame forever.
const MOST_EVICTIONS: u32 = 64;

/// Refusals that get a line of their own before they are only counted.
const REFUSAL_LINES: i64 = 8;

/// The marker of the line that names a texture refused for room, with its size, the first time it is.
const WAITS_FOR_ROOM: &str = "[vram] texture waits for room";

/// What the textures ask of a device. [`Device`] answers with direct `api` calls; a check answers with a memory of its own.
/// A call the device refuses has said why in its log.
pub trait TexDevice {
    /// Tells one open device from another.
    fn key(&self) -> usize;
    /// Frames ended on this device: the clock textures are marked drawn by.
    fn frame(&self) -> i64;
    /// Do readbacks take their room from the heap the textures fill?
    fn shares_host(&self) -> bool;
    /// [`Refusal::NoRoom`] when the heap is full; the last try may go to system memory instead.
    fn image(&self, desc: &ImageDescFfi, label: &str, last_try: bool) -> Outcome<ImageId>;
    /// Bytes to free for the image just refused for room: 0 when it cannot say, below 0 when freeing any would not help.
    fn evict_wanted(&self) -> i64;
    /// Null when refused.
    fn sampler(&self, desc: &SamplerDescFfi) -> SamplerId;
    fn upload(&self, id: ImageId, mip: i32, bytes: &[u8]) -> bool;
    fn generate_mips(&self, id: ImageId);
    /// Null when refused.
    fn bind(&self, id: ImageId, sampler: SamplerId) -> BindlessHandle;
    fn unbind(&self, h: BindlessHandle);
    /// Gone once the frames in flight are done with it.
    fn drop_image(&self, id: ImageId);
    /// Gone at once, its room free for the next create.
    fn drop_now(&self, id: ImageId, h: BindlessHandle);
    /// A readback of `want` bytes, or the largest of its halves down to `least` that has room, and the bytes it holds.
    fn readback(&self, want: i64, least: i64, label: &str) -> Option<(BufferId, i64)>;
    fn drop_buffer(&self, id: BufferId);
    fn submit(&self, bytes: &[u8], name: &str) -> bool;
    /// Everything submitted is done.
    fn wait(&self) -> bool;
    fn read(&self, id: BufferId, offset: i64, to: &mut [u8]) -> bool;
    /// Can the transfer lane take `bytes` more now?
    fn has_staging(&self, bytes: i64) -> bool;
    /// One level into the lane's current batch; false when it has no room or the call is refused.
    fn stage(&self, id: ImageId, mip: i32, bytes: &[u8]) -> bool;
    /// The levels staged since the last tag are `tag`'s.
    fn tag(&self, tag: u32);
    /// What was staged for `id` and not sent is dropped.
    fn cancel(&self, id: ImageId);
    /// Sends the batch; the tags the queue would not take go to `refused`, and how many there are is answered.
    fn send(&self, refused: &mut [u32]) -> usize;
    /// The tags whose transfers are done, as many as `done` holds.
    fn poll(&self, done: &mut [u32]) -> usize;
}

/// No device, or one that has closed: it refuses everything.
pub struct Gone;

impl TexDevice for Gone {
    fn key(&self) -> usize {
        0
    }
    fn frame(&self) -> i64 {
        0
    }
    fn shares_host(&self) -> bool {
        false
    }
    fn image(&self, _: &ImageDescFfi, _: &str, _: bool) -> Outcome<ImageId> {
        Err(Refusal::Closing)
    }
    fn evict_wanted(&self) -> i64 {
        0
    }
    fn sampler(&self, _: &SamplerDescFfi) -> SamplerId {
        SamplerId(0)
    }
    fn upload(&self, _: ImageId, _: i32, _: &[u8]) -> bool {
        false
    }
    fn generate_mips(&self, _: ImageId) {}
    fn bind(&self, _: ImageId, _: SamplerId) -> BindlessHandle {
        BindlessHandle(0)
    }
    fn unbind(&self, _: BindlessHandle) {}
    fn drop_image(&self, _: ImageId) {}
    fn drop_now(&self, _: ImageId, _: BindlessHandle) {}
    fn readback(&self, _: i64, _: i64, _: &str) -> Option<(BufferId, i64)> {
        None
    }
    fn drop_buffer(&self, _: BufferId) {}
    fn submit(&self, _: &[u8], _: &str) -> bool {
        false
    }
    fn wait(&self) -> bool {
        false
    }
    fn read(&self, _: BufferId, _: i64, _: &mut [u8]) -> bool {
        false
    }
    fn has_staging(&self, _: i64) -> bool {
        false
    }
    fn stage(&self, _: ImageId, _: i32, _: &[u8]) -> bool {
        false
    }
    fn tag(&self, _: u32) {}
    fn cancel(&self, _: ImageId) {}
    fn send(&self, _: &mut [u32]) -> usize {
        0
    }
    fn poll(&self, _: &mut [u32]) -> usize {
        0
    }
}

impl TexDevice for Device {
    fn key(&self) -> usize {
        self as *const Device as usize
    }
    fn frame(&self) -> i64 {
        api::res_move_back_checks(self).unwrap_or(0)
    }
    fn shares_host(&self) -> bool {
        api::dev_features(self).host_shares_device != 0
    }
    fn image(&self, desc: &ImageDescFfi, label: &str, last_try: bool) -> Outcome<ImageId> {
        api::img_create(self, desc, label, "", last_try)
    }
    fn evict_wanted(&self) -> i64 {
        api::res_evict_wanted(self).unwrap_or(0)
    }
    fn sampler(&self, desc: &SamplerDescFfi) -> SamplerId {
        api::smp_create(self, desc).unwrap_or_default()
    }
    fn upload(&self, id: ImageId, mip: i32, bytes: &[u8]) -> bool {
        api::img_upload(self, id, mip, 0, bytes).is_ok()
    }
    fn generate_mips(&self, id: ImageId) {
        let _ = api::img_generate_mips(self, id);
    }
    fn bind(&self, id: ImageId, sampler: SamplerId) -> BindlessHandle {
        api::img_bindless(self, id, sampler).unwrap_or_default()
    }
    fn unbind(&self, h: BindlessHandle) {
        let _ = api::img_unbind(self, h);
    }
    fn drop_image(&self, id: ImageId) {
        let _ = api::img_destroy(self, id);
    }
    fn drop_now(&self, id: ImageId, h: BindlessHandle) {
        let _ = api::img_destroy_now(self, id, h);
    }
    fn readback(&self, want: i64, least: i64, label: &str) -> Option<(BufferId, i64)> {
        api::buf_create_readback(self, want, least, label).ok().filter(|b| !b.0.is_null())
    }
    fn drop_buffer(&self, id: BufferId) {
        let _ = api::buf_destroy(self, id);
    }
    fn submit(&self, bytes: &[u8], name: &str) -> bool {
        api::exec_submit(self, Some(bytes), name, &[], SubmitFlags::empty().bits()).0.is_ok()
    }
    fn wait(&self) -> bool {
        api::exec_wait_submitted(self).is_ok()
    }
    fn read(&self, id: BufferId, offset: i64, to: &mut [u8]) -> bool {
        api::buf_read_mapped(self, id, offset, to).is_ok()
    }
    fn has_staging(&self, bytes: i64) -> bool {
        api::xfer_has_room(self, bytes).unwrap_or(false)
    }
    fn stage(&self, id: ImageId, mip: i32, bytes: &[u8]) -> bool {
        api::xfer_upload(self, id, mip, 0, bytes).is_ok()
    }
    fn tag(&self, tag: u32) {
        let _ = api::xfer_tag(self, tag);
    }
    fn cancel(&self, id: ImageId) {
        let _ = api::xfer_cancel_image(self, id);
    }
    fn send(&self, refused: &mut [u32]) -> usize {
        api::xfer_submit(self, refused).unwrap_or(0).min(refused.len())
    }
    fn poll(&self, done: &mut [u32]) -> usize {
        api::xfer_poll(self, done).unwrap_or(0).min(done.len())
    }
}

/// What the textures ask of C#, which holds the other half: always with no lock held.
pub trait Host {
    /// Mark every texture a live record, emitter or content row holds as drawn now: an eviction takes the idle ones only.
    fn hold(&self);
    /// Textures came back under other handles: every record is staged again.
    fn seated(&self);
    /// `bytes` found no room: the world's idle textures go until they would.
    fn refused_for_room(&self, bytes: i64);
    /// May a list be submitted here? Not from work a submit runs once it is done; the refusal is said and counted there.
    fn may_submit(&self, list: &str) -> bool;
    /// A submit or a wait returned: the work that waited for it runs.
    fn landed(&self);
    /// A line for the device's log, or, for a texture that is `refused`, the renderer's.
    fn say(&self, line: &str, refused: bool);
}

/// An owned texture to make.
#[derive(Clone, Copy)]
pub struct Ask<'a> {
    pub gl: u32,
    /// The seam's format.
    pub fmt: Format,
    pub w: i32,
    pub h: i32,
    pub mips: i32,
    pub grey: bool,
    pub sampler: SamplerDescFfi,
    pub label: &'a str,
}

/// What became of an [`Ask`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Made {
    /// Null when the device has none for it.
    pub image: ImageId,
    pub sampler: SamplerId,
    /// What it holds over every level.
    pub bytes: i64,
    /// It waits for room, and takes its texels meanwhile.
    pub parked: u8,
    pub _pad: [u8; 7],
}

/// Whole rows of one victim's level: where they go in memory, and where they are in the readback.
struct Piece {
    to: *mut u8,
    from: i64,
    bytes: usize,
}

/// An eviction's room to work in, reused.
struct Work {
    victims: Vec<VkEvictCandidatePod>,
    freed: Vec<u32>,
    pieces: Vec<Piece>,
    list: Encoder,
}

// SAFETY: `pieces` is empty between evictions, and an eviction runs on one thread.
unsafe impl Send for Work {}

impl Work {
    const fn new() -> Self {
        Self { victims: Vec::new(), freed: Vec::new(), pieces: Vec::new(), list: Encoder::new() }
    }
}

/// One device's own, replaced whole with it.
pub struct MirrorState {
    key: usize,
    samplers: Vec<(SamplerDescFfi, SamplerId)>,
    /// Labels a line named as refused for room: another refusal adds none.
    named: Vec<Box<str>>,
    work: Work,
    due: Vec<VkTexEntryMetaPod>,
    evicting: bool,
    /// Held since the heap had room, for one so full that no readback fits; null on a device whose readbacks sit in
    /// system memory.
    spare: BufferId,
    /// The most one readback asks for: no limit but in a check.
    readback_most: i64,
    /// Every piece read back is refused: a check's stand-in for a device that went away.
    reads_fail: bool,
}

impl MirrorState {
    const fn fresh(key: usize) -> Self {
        Self {
            key,
            samplers: Vec::new(),
            named: Vec::new(),
            work: Work::new(),
            due: Vec::new(),
            evicting: false,
            spare: BufferId(0),
            readback_most: i64::MAX,
            reads_fail: false,
        }
    }
}

/// Lifetime owner: the attached device ([`attach`]).
static MIRROR: SpinMutex<MirrorState> = SpinMutex::new(MirrorState::fresh(0));

fn vk_fmt(f: Format) -> u8 {
    match f {
        Format::R8 => VK_FMT_R8,
        Format::Rg8 => VK_FMT_RG8,
        Format::Rgba8 => VK_FMT_RGBA8,
        Format::Bc1 => VK_FMT_BC1,
        Format::Bc1A => VK_FMT_BC1A,
        Format::Bc2 => VK_FMT_BC2,
        Format::Bc3 => VK_FMT_BC3,
        Format::Bc4 => VK_FMT_BC4,
        Format::Bc4S => VK_FMT_BC4S,
        Format::Bc5 => VK_FMT_BC5,
        Format::Bc5S => VK_FMT_BC5S,
        Format::Bc6U => VK_FMT_BC6U,
        Format::Bc6S => VK_FMT_BC6S,
        Format::Bc7 => VK_FMT_BC7,
        _ => VK_FMT_UNKNOWN,
    }
}

fn from_vk_fmt(f: u8) -> Format {
    match f {
        VK_FMT_R8 => Format::R8,
        VK_FMT_RG8 => Format::Rg8,
        VK_FMT_RGBA8 => Format::Rgba8,
        VK_FMT_BC1 => Format::Bc1,
        VK_FMT_BC1A => Format::Bc1A,
        VK_FMT_BC2 => Format::Bc2,
        VK_FMT_BC3 => Format::Bc3,
        VK_FMT_BC4 => Format::Bc4,
        VK_FMT_BC4S => Format::Bc4S,
        VK_FMT_BC5 => Format::Bc5,
        VK_FMT_BC5S => Format::Bc5S,
        VK_FMT_BC6U => Format::Bc6U,
        VK_FMT_BC6S => Format::Bc6S,
        VK_FMT_BC7 => Format::Bc7,
        _ => Format::Unknown,
    }
}

fn desc_of(fmt: Format, w: i32, h: i32, mips: i32, grey: bool) -> ImageDescFfi {
    let mut usage = ImageUse::SAMPLED | ImageUse::COPY_DST | ImageUse::COPY_SRC;
    if grey {
        usage |= ImageUse::GREY;
    }
    ImageDescFfi { kind: ImageKind::Tex2D as u8, fmt: fmt as u8, usage: usage.bits(), w, h, d: 1, mips, layers: 1, samples: 1 }
}

/// Sides past these are refused by any device; the sums below are only right up to them.
fn bytes_of(d: &ImageDescFfi) -> i64 {
    vk_image_bytes(d.kind, d.fmt, d.w.clamp(0, 65_536), d.h.clamp(0, 65_536), 1, d.mips.clamp(0, 32), 1, 1)
}

fn level_bytes(d: &ImageDescFfi, mip: i32) -> i64 {
    vk_level_bytes(d.kind, d.fmt, d.w.clamp(0, 65_536), d.h.clamp(0, 65_536), 1, mip)
}

/// The rows of texels a level holds, or of blocks for a compressed format, and the texels one is tall.
fn rows_of(d: &ImageDescFfi, compressed: bool, mip: i32) -> (i32, i32) {
    let h = (d.h >> mip).max(1);
    if compressed { ((h + 3) / 4, 4) } else { (h, 1) }
}

/// The table's words for a sampler: one that wraps T as S does is written as one that repeats it.
fn sampler_pod(s: &SamplerDescFfi) -> VkSamplerDescPod {
    let on = |b: bool| u8::from(b);
    VkSamplerDescPod {
        aniso: s.aniso,
        min: on(s.min == cx_vk::types::Filter::Linear as u8),
        mag: on(s.mag == cx_vk::types::Filter::Linear as u8),
        mip: match s.mip {
            m if m == cx_vk::types::MipMode::Linear as u8 => 2,
            m if m == cx_vk::types::MipMode::Nearest as u8 => 1,
            _ => 0,
        },
        wrap_s: on(s.wrap == Wrap::Clamp as u8),
        wrap_t: on(s.wrap_t == Wrap::Clamp as u8),
        ..VkSamplerDescPod::default()
    }
}

impl Ask<'_> {
    fn meta(&self, made: &Made, handle: BindlessHandle, retry_at: i64) -> VkTexEntryMetaPod {
        let s = sampler_pod(&self.sampler);
        VkTexEntryMetaPod {
            bytes: made.bytes,
            drawn: i64::MIN,
            retry_at,
            gl: self.gl,
            image_id: made.image.0,
            handle: handle.0 as u32,
            sampler_id: made.sampler.0,
            w: self.w,
            h: self.h,
            mips: self.mips,
            aniso: s.aniso,
            fmt: vk_fmt(self.fmt),
            grey: self.grey.into(),
            min: s.min,
            mag: s.mag,
            mip: s.mip,
            wrap_s: s.wrap_s,
            wrap_t: s.wrap_t,
            ..VkTexEntryMetaPod::default()
        }
    }
}

/// Another device, or none: every name, every waiting texel and the old device's spare readback go. An eviction it interrupts
/// stops there, but still waits on the old device: end that one only once no call into this module is under way.
pub fn attach(old: Option<&dyn TexDevice>, new: Option<&dyn TexDevice>) {
    let spare = MIRROR.lock().spare;
    if let Some(d) = old.filter(|_| !spare.is_null()) {
        d.drop_buffer(spare);
    }
    table::vk_attach_device();
    *MIRROR.lock() = MirrorState::fresh(new.map_or(0, |d| d.key()));
    if let Some(d) = new.filter(|d| d.shares_host())
        && let Some((b, _)) = d.readback(SPARE_READBACK, SPARE_READBACK, "spare eviction readback")
    {
        MIRROR.lock().spare = b;
    }
}

/// A texture whose image could not be made draws the stand-in: said a few times, then only counted.
pub fn refuse(host: &dyn Host, why: &str) {
    let n = table::vk_note_refusal();
    if n <= REFUSAL_LINES {
        let last = if n == REFUSAL_LINES { "; further refusals are only counted" } else { "" };
        host.say(&format!("VkTextures: REFUSED {why} -- the texture draws as the stand-in on Vulkan{last}"), true);
    }
}

fn sampler_on(dev: &dyn TexDevice, s: &SamplerDescFfi) -> SamplerId {
    if let Some(&(_, id)) = MIRROR.lock().samplers.iter().find(|(d, _)| d == s) {
        return id;
    }
    let id = dev.sampler(s);
    MIRROR.lock().samplers.push((*s, id));
    id
}

/// An image, with idle textures put out for it while that frees any: null when there was no room for it (`Ok`) or
/// the device refused it for another reason.
fn image_with_room(dev: &dyn TexDevice, host: &dyn Host, d: &ImageDescFfi, label: &str) -> Outcome<ImageId> {
    let mut evictions = 0;
    let mut last_try = false;
    loop {
        match dev.image(d, label, last_try) {
            Err(Refusal::NoRoom) if !last_try => {
                let wanted = dev.evict_wanted();
                let mut freed = false;
                if wanted >= 0 && evictions < MOST_EVICTIONS {
                    evictions += 1;
                    freed = evict(dev, host, if wanted > 0 { wanted } else { bytes_of(d) });
                }
                last_try = !freed;
            }
            r => return r,
        }
    }
}

/// An image for `ask` under a name that holds nothing yet, or its place among those that wait for room.
pub fn begin(dev: &dyn TexDevice, host: &dyn Host, ask: &Ask<'_>) -> Made {
    let &Ask { gl, fmt, w, h, mips, grey, label, .. } = ask;
    if w <= 0 || h <= 0 || mips <= 0 {
        refuse(host, &format!("{label}: invalid dimensions {w}x{h} mips={mips}"));
        return Made::default();
    }
    forget(dev, gl);
    let d = desc_of(fmt, w, h, mips, grey);
    let mut made = Made { bytes: bytes_of(&d), sampler: sampler_on(dev, &ask.sampler), ..Made::default() };
    match image_with_room(dev, host, &d, label) {
        Ok(id) => made.image = id,
        Err(Refusal::NoRoom) => {
            host.refused_for_room(made.bytes);
            made.parked = 1;
            let e = ask.meta(&made, BindlessHandle(0), dev.frame().saturating_add(MOVE_BACK_PERIOD));
            table::vk_park(e, true, label.as_bytes());
            if first_named(label) {
                host.say(&waits_line(label, made.bytes), false);
            }
        }
        Err(_) => refuse(host, &format!("{label}: the device refused a {fmt:?} {w}x{h} image")),
    }
    made
}

fn first_named(label: &str) -> bool {
    let mut m = MIRROR.lock();
    let new = !m.named.iter().any(|n| &**n == label);
    if new {
        m.named.push(label.into());
    }
    new
}

fn waits_line(label: &str, bytes: i64) -> alloc::string::String {
    let tenths = (bytes.max(0) as u64 * 10 + (1 << 19)) >> 20;
    let (mib, tenth) = (tenths / 10, tenths % 10);
    let point = if tenth == 0 { alloc::string::String::new() } else { format!(".{tenth}") };
    format!(
        "VkTextures: {WAITS_FOR_ROOM}: {label} needs {mib}{point} MiB of device memory and none is free \
         -- it draws as the stand-in until there is room"
    )
}

/// `made`'s image under `ask`'s name with an index records can hold.
pub fn seat(dev: &dyn TexDevice, ask: &Ask<'_>, made: &Made) {
    let h = dev.bind(made.image, made.sampler);
    table::vk_seat(ask.meta(made, h, 0), ask.gl < VK_FIRST_NAME, true);
}

/// A new image for `ask`'s name, whatever the name held; null when it waits or was refused.
pub fn create(dev: &dyn TexDevice, host: &dyn Host, ask: &Ask<'_>) -> ImageId {
    let made = begin(dev, host, ask);
    if !made.image.is_null() {
        seat(dev, ask, &made);
    }
    made.image
}

/// One level's texels onto `gl`'s image, or kept for when it has room.
pub fn upload(dev: &dyn TexDevice, gl: u32, level: i32, bytes: &[u8]) -> bool {
    match table::vk_get_meta(gl) {
        Some(m) if level < 0 || level >= m.mips => false,
        Some(m) if m.image_id != 0 => dev.upload(ImageId(m.image_id), level, bytes),
        Some(_) => table::vk_keep_level(gl, level as usize, bytes),
        None => false,
    }
}

/// The levels below the first made from it, now or once there is room.
pub fn generate_mips(dev: &dyn TexDevice, gl: u32) {
    let (_, image) = table::vk_set_gen_mips_parked(gl);
    if image != 0 {
        dev.generate_mips(ImageId(image));
    }
}

/// The name died: its image goes after the frames in flight, once no other name shares it.
pub fn forget(dev: &dyn TexDevice, gl: u32) {
    let (_, handle, image) = table::vk_forget(gl);
    let_go(dev, handle, image);
}

fn let_go(dev: &dyn TexDevice, handle: u32, image: u32) {
    if handle != 0 {
        dev.unbind(BindlessHandle(handle.into()));
    }
    if image != 0 {
        dev.drop_image(ImageId(image));
    }
}

/// `src`'s image under `gl` too, read through another sampler. False, and `src` wanted back, while it waits for room.
pub fn clone_as(dev: &dyn TexDevice, src: u32, gl: u32, sampler: &SamplerDescFfi) -> bool {
    let Some(from) = table::vk_get_meta(src) else { return false };
    if from.image_id == 0 {
        table::vk_mark_drawn(src, false, 0);
        return false;
    }
    let sid = sampler_on(dev, sampler);
    let handle = dev.bind(ImageId(from.image_id), sid);
    let (done, old_handle, old_image) = table::vk_clone_entry(src, gl, handle.0 as u32, sid.0, sampler_pod(sampler));
    if done {
        let_go(dev, old_handle, old_image);
    } else {
        dev.unbind(handle);
    }
    done
}

/// Frees about `bytes` of textures nothing drew this frame or the last, those drawn longest ago first; their texels wait
/// in memory. True when any went.
pub fn evict(dev: &dyn TexDevice, host: &dyn Host, bytes: i64) -> bool {
    let mut work = {
        let mut m = MIRROR.lock();
        if m.key != dev.key() || m.evicting {
            return false;
        }
        m.evicting = true;
        core::mem::replace(&mut m.work, Work::new())
    };
    host.hold();
    let n = table::vk_select_evict(bytes, dev.frame().saturating_sub(1));
    work.victims.clear();
    work.victims.resize(n, VkEvictCandidatePod::default());
    let n = table::vk_copy_evict_candidates(&mut work.victims);
    work.victims.truncate(n);
    let freed = n > 0 && read_out(dev, host, &mut work);
    let mut m = MIRROR.lock();
    m.evicting = false;
    m.work = work;
    freed
}

/// The victims read into memory and freed: in one submit when a readback for all of them has room, else a piece at a time
/// through the largest that has or the spare, each texture freed as its last piece lands.
fn read_out(dev: &dyn TexDevice, host: &dyn Host, w: &mut Work) -> bool {
    let (mut all, mut row) = (0i64, 0i64);
    for c in &w.victims {
        let d = desc_of(from_vk_fmt(c.fmt), c.w, c.h, c.mips, c.grey != 0);
        for l in 0..c.mips {
            let n = level_bytes(&d, l);
            all += vk_align_level(n);
            row = row.max(n / i64::from(rows_of(&d, from_vk_fmt(c.fmt).is_compressed(), l).0));
        }
    }
    if all <= 0 {
        return false;
    }
    let (most, spare) = {
        let m = MIRROR.lock();
        (m.readback_most, m.spare)
    };
    let own = dev.readback(all.min(most), LEAST_READBACK.max(row), "evicted textures");
    let (rb, room) = match own {
        Some(b) => b,
        None if row <= SPARE_READBACK && !spare.is_null() => (spare, SPARE_READBACK),
        None => return false,
    };
    w.freed.clear();
    w.pieces.clear();
    w.list.clear();
    copy_out(dev, host, w, rb, room);
    if own.is_some() {
        dev.drop_buffer(rb);
    }
    w.pieces.clear();
    table::vk_evicted(&w.freed);
    !w.freed.is_empty()
}

/// Every victim's rows through `rb`, landed each time it is full and at the end. Stops at the first refusal.
fn copy_out(dev: &dyn TexDevice, host: &dyn Host, w: &mut Work, rb: BufferId, room: i64) {
    let mut used = 0i64;
    for i in 0..w.victims.len() {
        let c = w.victims[i];
        let fmt = from_vk_fmt(c.fmt);
        let d = desc_of(fmt, c.w, c.h, c.mips, c.grey != 0);
        for l in 0..c.mips {
            let level = level_bytes(&d, l);
            let (rows, tall) = rows_of(&d, fmt.is_compressed(), l);
            let (wide, high) = ((c.w >> l).max(1), (c.h >> l).max(1));
            let pitch = level / i64::from(rows);
            let texels = table::vk_evict_level(c.gl, c.mips as usize, l as usize, level as usize);
            if texels.is_null() {
                return;
            }
            let mut y = 0;
            while y < rows {
                let take = vk_readback_rows(pitch, rows - y, room - used);
                if take <= 0 {
                    if used == 0 || !land(dev, host, w, rb, i) {
                        return;
                    }
                    used = 0;
                    continue;
                }
                w.list.copy_image_to_buffer(CopyToBufferCmd {
                    src: ImageId(c.image_id),
                    from: ImageRegion { mip: l, x: 0, y: y * tall, z: 0 },
                    w: wide,
                    h: (take * tall).min(high - y * tall),
                    dst: rb,
                    offset: used,
                });
                let (at, bytes) = (i64::from(y) * pitch, i64::from(take) * pitch);
                // SAFETY: the rows from `y` on lie inside the level's own bytes.
                w.pieces.push(Piece { to: unsafe { texels.add(at as usize) }, from: used, bytes: bytes as usize });
                used += vk_align_level(bytes);
                y += take;
            }
        }
    }
    land(dev, host, w, rb, w.victims.len());
}

/// Submits the pieces so far, waits, copies them out and frees the victims before `whole`, whose every piece has landed.
/// False when the device refused, or a victim is no longer what was chosen: nothing more is freed.
///
/// The host runs finished work whenever it is called, and that may forget a texture, copy it or take its name again. So
/// after a call the victims are looked at before anything of theirs is used, and one that is freed is freed in the table
/// too before the next call: whoever forgets it then finds no image to release again.
fn land(dev: &dyn TexDevice, host: &dyn Host, w: &mut Work, rb: BufferId, whole: usize) -> bool {
    const LIST: &str = "evict textures";
    let begun = w.freed.len();
    if !host.may_submit(LIST) || !table::vk_evict_intact(&w.victims[begun..]) {
        return false;
    }
    let sent = w.list.bytes().is_some_and(|b| dev.submit(b, LIST));
    host.landed();
    if !sent {
        return false;
    }
    let done = dev.wait();
    host.landed();
    if !done || MIRROR.lock().reads_fail || !table::vk_evict_intact(&w.victims[begun..]) {
        return false;
    }
    for p in &w.pieces {
        // SAFETY: a piece is inside one level's bytes, which the table keeps where they are until the eviction is
        // over or a victim changes hands, which none has; this is the thread that does either, and nothing else
        // looks at a leaving level.
        let to = unsafe { core::slice::from_raw_parts_mut(p.to, p.bytes) };
        if !dev.read(rb, p.from, to) {
            return false;
        }
    }
    w.pieces.clear();
    w.list.clear();
    for i in begun..whole {
        let c = w.victims[i];
        w.freed.push(c.gl);
        dev.drop_now(ImageId(c.image_id), BindlessHandle(c.handle.into()));
    }
    table::vk_free_victims(&w.freed[begun..], dev.frame());
    true
}

/// The frame's end: each waiting name a draw asked for, whose time has come, goes back on the device.
pub fn frame_end(dev: &dyn TexDevice, host: &dyn Host) {
    let waiting = table::vk_parked_len();
    if waiting == 0 || MIRROR.lock().key != dev.key() {
        return;
    }
    let mut due = core::mem::take(&mut MIRROR.lock().due);
    due.resize(waiting, VkTexEntryMetaPod::default());
    let frame = dev.frame();
    let n = table::vk_copy_due_restores(frame, &mut due);
    let mut seated = false;
    for m in &due[..n] {
        if bring_back(dev, host, m, frame) {
            seated = true;
        } else {
            table::vk_defer_restore(m.gl, frame.saturating_add(MOVE_BACK_PERIOD));
        }
    }
    MIRROR.lock().due = due;
    if seated {
        host.seated();
    }
}

fn bring_back(dev: &dyn TexDevice, host: &dyn Host, m: &VkTexEntryMetaPod, frame: i64) -> bool {
    let Some(label) = table::vk_kept_label(m.gl) else { return false };
    let d = desc_of(from_vk_fmt(m.fmt), m.w, m.h, m.mips, m.grey != 0);
    let Ok(image) = image_with_room(dev, host, &d, &label) else { return false };
    if table::vk_get_meta(m.gl).is_none_or(|now| now.image_id != 0) {
        // Work that ran while room was made for it forgot the name or put it back.
        dev.drop_image(image);
        return false;
    }
    for l in 0..m.mips {
        let (texels, n) = table::vk_kept_level(m.gl, l as usize);
        if texels.is_null() || n == 0 {
            continue;
        }
        // SAFETY: a waiting name's level stays where it is until the name goes back or dies, both on this thread, and
        // the device asks nothing of the table.
        if !dev.upload(image, l, unsafe { core::slice::from_raw_parts(texels, n) }) {
            dev.drop_image(image);
            return false;
        }
    }
    let h = dev.bind(image, SamplerId(m.sampler_id));
    table::vk_commit_restore(m.gl, image.0, h.0 as u32, frame);
    if m.gen_mips != 0 {
        dev.generate_mips(image);
    }
    true
}

/// A check's hold on the size of an eviction's readback, so that pieces run where system memory always has room.
pub fn cap_readback_for_check(most: i64) {
    MIRROR.lock().readback_most = most;
}

/// A check's stand-in for a device that went away: no piece can be read back.
pub fn fail_reads_for_check(fail: bool) {
    MIRROR.lock().reads_fail = fail;
}
