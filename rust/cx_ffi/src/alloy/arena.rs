//! C ABI of the mesh arena (`cx_alloy::arena`, `cx_core::alloy::db::arena`), C# side `managed/Alloy/Db/MeshArena.Native.cs`.
//!
//! Every call takes the arena's lock for as long as it lasts, so it is made from any thread, and by a managed one with
//! the garbage collector free to run. A range is a number above 0; where a call answers one, a refusal is its number below 0.
//!
//! # Safety, for every call here
//! A pointer has as many elements as its call says, and room for what the call writes. A function that is passed in does
//! not unwind and calls nothing here.

use cx_alloy::arena::{CutLevels, arena, worker};
use cx_core::alloy::db::arena::layout::{Bound, FORMATS, Fmt, Mesh, STRIDE, Skin, content_key};
use cx_core::alloy::db::arena::shared::{Head, Row};
use cx_core::alloy::db::arena::shortcuts::Key;
use cx_core::alloy::db::arena::{Caps, Filed, Grown, Parts, Refusal, RunIn, Shape, Sums, Words};

use super::textures::{give, of, room};

/// A mesh's lists and how long each is.
#[repr(C)]
pub struct MeshIn {
    positions: *const [f32; 3],
    normals: *const [f32; 3],
    tangents: *const [f32; 4],
    uv: [*const [f32; 2]; 4],
    colors: *const u32,
    room: *const f32,
    indices: *const u32,
    bones: *const u32,
    weights: *const [f32; 4],
    verts: i32,
    normal_count: i32,
    tangent_count: i32,
    uv_count: [i32; 4],
    color_count: i32,
    room_count: i32,
    index_count: i32,
    /// Bones and weights are as many as the vertices, or 0 for none.
    skinned: i32,
}

impl MeshIn {
    unsafe fn mesh(&self) -> Mesh<'_> {
        // SAFETY: the module's.
        unsafe {
            Mesh {
                positions: of(self.positions, self.verts),
                normals: of(self.normals, self.normal_count),
                tangents: of(self.tangents, self.tangent_count),
                uv: core::array::from_fn(|k| of(self.uv[k], self.uv_count[k])),
                colors: of(self.colors, self.color_count),
                room: of(self.room, self.room_count),
                indices: of(self.indices, self.index_count),
                skin: (self.skinned != 0).then(|| Skin { bones: of(self.bones, self.verts), weights: of(self.weights, self.verts) }),
            }
        }
    }
}

/// The index runs of a mesh, full detail first; a level that does not exist is empty.
#[repr(C)]
pub struct RunsIn {
    indices: [*const u16; 3],
    count: [i32; 3],
    gain: [u8; 4],
}

impl RunsIn {
    unsafe fn runs(&self) -> [RunIn<'_>; 3] {
        // SAFETY: the module's.
        core::array::from_fn(|k| RunIn { indices: unsafe { of(self.indices[k], self.count[k]) }, gain: self.gain[k] })
    }
}

/// Sends bytes to a buffer at an offset; 0 when refused.
type Upload = unsafe extern "C" fn(buffer: u32, offset: i64, bytes: *const u8, len: i64) -> i32;

fn answer(filed: Filed) -> i32 {
    filed.unwrap_or_else(|why| -(why as i32))
}

macro_rules! exports {
    ($($(#[$doc:meta])* fn $name:ident($t:ident $(, $arg:ident: $ty:ty)*) $(-> $ret:ty)? $body:block)*) => {$(
        $(#[$doc])*
        ///
        /// # Safety
        /// The module's.
        #[unsafe(no_mangle)]
        #[allow(unused_unsafe, reason = "one shape for the calls that take a pointer and those that take none")]
        pub unsafe extern "C" fn $name($($arg: $ty),*) $(-> $ret)? {
            // SAFETY: the module's.
            unsafe { arena().with(|$t| $body) }
        }
    )*};
}

/// The head and the way to the rows, or null when C# lays one of them out otherwise: `sizes` are what it takes for a row,
/// the sums, a range's words, a mesh and its runs, then the floats of each format.
///
/// # Safety
/// The module's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_view(sizes: *const i32, len: i32) -> *const Head {
    let want = [size_of::<Row>(), size_of::<Sums>(), size_of::<Words>(), size_of::<MeshIn>(), size_of::<RunsIn>()];
    // SAFETY: the module's.
    let same = unsafe { of(sizes, len) }.iter().map(|n| *n as usize).eq(want.into_iter().chain(STRIDE));
    if same { arena().lent() } else { core::ptr::null() }
}

/// The range that holds this mesh, held once more, and its content's two hashes. 0 when it is not here yet.
///
/// # Safety
/// The module's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_find(m: *const MeshIn, refused_at: i32, key: *mut u64, content: *mut u64) -> i32 {
    // SAFETY: the module's.
    unsafe {
        let mesh = (*m).mesh();
        let (verts, indices) = (mesh.positions.len(), mesh.indices.len());
        if let Err(why) = arena().with(|a| a.check(verts, indices, refused_at)) {
            return answer(Err(why));
        }
        // the hash walks all of the mesh, so nobody waits for it
        let c = content_key(&mesh);
        content.cast::<[u64; 2]>().write([c.0, c.1]);
        arena().with(|a| a.same(c, verts, indices, &mut *key.cast::<Key>())).unwrap_or(0)
    }
}

/// The two hashes alone.
///
/// # Safety
/// The module's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_content(m: *const MeshIn, content: *mut u64) {
    // SAFETY: the module's.
    unsafe {
        let c = content_key(&(*m).mesh());
        content.cast::<[u64; 2]>().write([c.0, c.1]);
    }
}

/// Files the mesh [`cxrs_arena_find`] did not find; with `later`, its levels are cut on the arena's threads.
/// `refused_at` takes what the next find is to be given.
///
/// # Safety
/// The module's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_arena_file(m: *const MeshIn, content: *const u64, runs: *const RunsIn, later: i32, key: *mut u64, refused_at: *mut i32) -> i32 {
    // SAFETY: the module's.
    let (filed, wait) = unsafe {
        let ([c1, c2], mesh, runs) = (content.cast::<[u64; 2]>().read(), (*m).mesh(), (*runs).runs());
        arena().with(|a| {
            let filed = a.file(&mesh, (c1, c2), runs, later != 0, &mut *key.cast::<Key>());
            if filed.is_err() {
                refused_at.write(a.reclaim_epoch());
            }
            (filed, a.cuts_waiting() > 0)
        })
    };
    if later != 0 && wait {
        arena().jobs_wait(worker);
    }
    answer(filed)
}

/// Cuts levels with `cut` on `workers` threads, or on none while it is 0.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_arena_cut_with(cut: CutLevels, workers: i32) {
    arena().cut_with(cut, workers.max(0) as u32);
}
/// Cuts the job `at` places from the front on the calling thread. 0 when there is none.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_arena_cut_one(at: i32) -> i32 {
    i32::from(arena().cut_one(at.max(0) as usize))
}

exports! {
    /// The range the key of a mesh leads to, held once more. 0 when it leads nowhere.
    fn cxrs_arena_again(a, key: *mut u64, skinned: i32) -> i32 { a.again(&mut *key.cast::<Key>(), skinned != 0).unwrap_or(0) }
    fn cxrs_arena_moving(a, m: *const MeshIn, unique: u64, key: *mut u64) -> i32 {
        answer(a.moving(&(*m).mesh(), unique, &mut *key.cast::<Key>()))
    }
    fn cxrs_arena_same_raw(a, content: u64, verts: i32, indices: i32) -> i32 { a.same_raw(content, verts as usize, indices as usize).unwrap_or(0) }
    /// Vertices that are laid out as `fmt` has them, `floats` of them, and their box: least corner, then greatest.
    fn cxrs_arena_file_raw(a, content: u64, fmt: u8, vertices: *const f32, floats: i32, runs: *const RunsIn, box_: *const f32) -> i32 {
        let [min, max] = box_.cast::<[[f32; 3]; 2]>().read();
        answer(a.file_raw(content, Fmt::of(fmt), of(vertices, floats), (*runs).runs(), (min, max)))
    }

    fn cxrs_arena_add_ref(a, range: i32) { a.add_ref(range); }
    /// 0 when it was let go more often than it was taken.
    fn cxrs_arena_release(a, range: i32) -> i32 { i32::from(a.release(range)) }
    /// The mesh of the key leaves memory. The holders its range still has, if it should have none.
    fn cxrs_arena_forget(a, key: u64) -> i32 { a.forget(Key(key)).unwrap_or(0) as i32 }
    fn cxrs_arena_forget_mesh(a, key: u64) { a.forget_mesh(Key(key)); }
    fn cxrs_arena_leads(a, key: u64) -> i32 { i32::from(a.leads(Key(key))) }

    /// Frees what nobody holds. Above 0 it is an ask for `stamp`, and there may be more to free.
    fn cxrs_arena_drain(a, stamp: i64) -> i32 { a.drain(stamp).unwrap_or(0) }
    fn cxrs_arena_passed(a, ask: i32, ran: i32) { a.passed(ask, ran != 0); }
    /// The bytes of host memory let go at an area's edge, or below 0: wait for the device first, and say with `done` what
    /// has passed ([`cx_core::alloy::db::arena::Arena::edge`]). Below 0, `done` says that nobody waited yet.
    fn cxrs_arena_edge(a, done: i64) -> i64 { a.edge(Some(done).filter(|d| *d >= 0)).unwrap_or(-1) }
    fn cxrs_arena_lost(a) { a.lost(); }
    /// How many holders forbid it; 0 when it is done.
    fn cxrs_arena_reset(a) -> i64 { a.reset().map_or_else(|held| held as i64, |()| 0) }

    fn cxrs_arena_pump(a, device: u32) -> u32 { a.pump(device) }
    fn cxrs_arena_grow(a, store: i32, device: u32, frame: i64) -> i64 { a.grow(store as usize, device, frame) }
    fn cxrs_arena_growing(a, store: i32) -> u32 { a.growing(store as usize) }
    fn cxrs_arena_reserve(a, store: i32) -> i64 { a.reserve(store as usize) }
    fn cxrs_arena_reach(a, store: i32) -> i64 { a.reach(store as usize) }
    fn cxrs_arena_backed(a, store: i32, device: u32, id: u32, bytes: i64, retry_at: i64) -> i32 {
        i32::from(a.backed(store as usize, device, id, bytes, retry_at))
    }
    fn cxrs_arena_grew(a, store: i32, device: u32, id: u32, bytes: i64, retry_at: i64, out: *mut Grown) {
        out.write(a.grew(store as usize, device, id, bytes, retry_at));
    }
    fn cxrs_arena_send(a, store: i32, device: u32, up: Upload) {
        a.send(store as usize, device, &mut |id, at, b| up(id, at, b.as_ptr(), b.len() as i64) != 0);
    }
    fn cxrs_arena_send_moved(a, device: u32, up: Upload) {
        a.send_moved(device, &mut |id, at, b| up(id, at, b.as_ptr(), b.len() as i64) != 0);
    }
    fn cxrs_arena_settle(a) { a.settle(); }
    fn cxrs_arena_write_moving(a, range: i32, positions: *const [f32; 3], uv: *const [f32; 2], n: i32) -> i32 {
        i32::from(a.write_moving(range, of(positions, n), (!uv.is_null()).then(|| of(uv, n))))
    }

    fn cxrs_arena_want_bake(a, range: i32) { a.want_bake(range); }
    fn cxrs_arena_mark_offered(a, range: i32) { a.mark_offered(range); }
    fn cxrs_arena_return_offer(a, range: i32, sig: u64) { a.return_offer(range, sig); }
    fn cxrs_arena_clear_offers(a) { a.clear_offers(); }
    fn cxrs_arena_next_offer(a, cursor: *mut i32) -> i32 { a.next_offer(&mut *cursor).unwrap_or(-1) }
    fn cxrs_arena_mark_static(a, range: i32) { a.mark_static(range); }

    fn cxrs_arena_short(a, share: i32) -> i32 { i32::from(a.short(i64::from(share))) }
    fn cxrs_arena_above_share(a, share: i32) -> i32 { i32::from(a.above_share(i64::from(share))) }
    fn cxrs_arena_sums(a, out: *mut Sums) { out.write(a.sums()); }
    fn cxrs_arena_clear_moving_counts(a) { a.clear_moving_counts(); }
    fn cxrs_arena_words(a, range: i32, out: *mut Words) -> i32 { give(out, a.words(range)) }
    /// The range in a seat; -1 for none.
    fn cxrs_arena_at_seat(a, seat: i32) -> i32 { a.at_seat(seat).unwrap_or(-1) }

    /// The vertices and indices of a range, if both have the room its `out` says it takes. 0 for no such range.
    fn cxrs_arena_read(a, range: i32, coarsest: i32, bare: i32, vertices: *mut f32, floats: i32, indices: *mut u16, len: i32, out: *mut Shape) -> i32 {
        give(out, a.read(range, coarsest != 0, bare != 0, room(vertices, floats), room(indices, len)))
    }
    /// One vertex, up to 23 floats; its format, or -1.
    fn cxrs_arena_vertex(a, range: i32, v: i32, out: *mut f32) -> i32 { a.vertex(range, v as usize, room(out, 23)).unwrap_or(-1) }
    fn cxrs_arena_chartable(a, range: i32, out: *mut Shape) -> i32 { give(out, a.chartable(range)) }
    fn cxrs_arena_take_apart(a, range: i32, to: *const PartsOut) -> i32 { i32::from(a.take_apart(range, (*to).parts())) }

    /// Smaller limits from the next reset on; below 0 for none.
    fn cxrs_arena_caps(a, verts: i32, indices: i32, ranges: i32) {
        let cap = |n: i32| u32::try_from(n).ok();
        a.caps = Caps { verts: cap(verts), indices: cap(indices), ranges: cap(ranges) };
    }
    fn cxrs_arena_forget_device(a) { a.forget_device(); }
    fn cxrs_arena_fake_resident(a, fmt: u8) { a.fake_resident(fmt as usize % FORMATS); }
    fn cxrs_arena_flight(a, now: i64, done: i64) { a.flight_by_hand(now, done); }
    /// The spans the next pump sends of a store, and the first of them in bytes.
    fn cxrs_arena_unsent(a, store: i32, from_to: *mut i64) -> i32 {
        let (n, from, to) = a.unsent(store as usize);
        from_to.cast::<[i64; 2]>().write([from, to]);
        n
    }
    fn cxrs_arena_all_sent(a) { a.all_sent(); }
    fn cxrs_arena_clear_cuts(a) { a.clear_cuts(); }
}

/// Where the parts of a mesh go, each for `verts` vertices; `sets` and `room` null for none.
#[repr(C)]
pub struct PartsOut {
    positions: *mut [f32; 3],
    normals: *mut [f32; 3],
    uv: *mut [f32; 2],
    tangents: *mut u32,
    paint: *mut u32,
    sets: *mut [f32; 6],
    room: *mut f32,
    indices: *mut u16,
    verts: i32,
    set_verts: i32,
    room_verts: i32,
    index_count: i32,
}

impl PartsOut {
    unsafe fn parts(&self) -> Parts<'_> {
        let n = self.verts;
        // SAFETY: the module's.
        unsafe {
            Parts {
                positions: room(self.positions, n),
                normals: room(self.normals, n),
                uv: room(self.uv, n),
                tangents: room(self.tangents, n),
                paint: room(self.paint, n),
                sets: room(self.sets, self.set_verts),
                room: room(self.room, self.room_verts),
                indices: room(self.indices, self.index_count),
            }
        }
    }
}

const _: () = assert!(size_of::<Bound>() == 40 && size_of::<Refusal>() == 1);
