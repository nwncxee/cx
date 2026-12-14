//! Area-load acceleration and per-tile walkmesh spatial acceleration hooks.
//!
//! Hooks:
//! - `CNWTileSurfaceMesh::ComputeHeight` & `FindTriangle`: O(1) 16x16 CSR grid lookup via
//!   `cx_core::perf::walkmesh_grid::TileWalkGrid`, lazily built per mesh instance and invalidated
//!   by `LoadWalkMesh`, `LoadDefaultWalkMesh`, `~CNWTileSurfaceMesh`, and buffer-pointer
//!   fingerprinting.
//! - `CNWTileSurfaceMesh::CheckAABBNodeOneWay`: stack-bounded iterative AABB traversal
//!   (`MAX_AABB_STACK = 128`) with validated triangle/vertex bounds and stack-local `polyhit_tri`;
//!   a walk it cannot complete is handed to the original.
//! - `CPanelAreaMap::LoadIcons` + `CNWCArea::LoadArea`: defers eager minimap tile icon creation
//!   during area load while preserving normal lazy population in `CPanelAreaMap::RefreshDisplay`
//!   if the vanilla minimap is opened or CX map is disabled.
//! - `CNWCArea::LoadBorder` & `ReloadBorder`: O(1) tileset-keyed `BorderTableIndex` cache helper
//!   and lifecycle tracking chained cleanly alongside any other CX hooks.

use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU64, Ordering};

use cx_core::alloy::pass::area_border::{
    BorderTableIndex, MAX_AREA_DIM, MAX_MODEL_BYTES, ascii_lower_byte, strip_orientation,
    validate_area_dims,
};
use cx_core::perf::walkmesh_grid::{
    MAX_AABB_NODES, MAX_AABB_STACK, MAX_TRIS, MAX_VERTS, TileWalkGrid, TriGrid2D,
    box_intersect_segment, polyhit_tri, validate_tri_indices,
};

use crate::engine::abi::{ResRef, Vec3, VectorArg};
use crate::engine::builds::BuildRegistry;
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::{HostContext, RustService};
use crate::services::{read_slot, read_trampoline};
use crate::platform::sync::SpinMutex;

const CHAIN_PRIORITY: i32 = 35;
#[cfg(not(miri))]
const MAX_CACHED_MESHES: usize = 512;
#[cfg(miri)]
const MAX_CACHED_MESHES: usize = 8;
/// Heap budget for all cached walk grids. A stock tile mesh (a few hundred triangles) costs
/// tens of KiB, so 512 of them stay far below this; one worst-case grid (two layers at
/// `MAX_TRIS` and `MAX_CELL_REFS`) is about 20 MiB, so three still fit.
const MAX_CACHED_WALK_BYTES: usize = 64 * 1024 * 1024;
/// Meshes whose grid build failed, remembered until evicted (one per tile of a 32x32 area).
#[cfg(not(miri))]
const MAX_FAILED_MESHES: usize = 1024;
#[cfg(miri)]
const MAX_FAILED_MESHES: usize = 8;
#[cfg(not(miri))]
const MAX_CACHED_BORDER_TABLES: usize = 32;
#[cfg(miri)]
const MAX_CACHED_BORDER_TABLES: usize = 6;

// Exact Linux mangled symbol names (resolved via `SymbolResolver::resolve_by_name`, which
// routes through `SymId` on both Linux and Windows once wired in `SymbolMap.cs`).
pub const SYM_WALKMESH_COMPUTE_HEIGHT: &str = "_ZN18CNWTileSurfaceMesh13ComputeHeightE6Vector";
pub const SYM_WALKMESH_FIND_TRIANGLE: &str = "_ZN18CNWTileSurfaceMesh12FindTriangleEiiffi";
pub const SYM_WALKMESH_CHECK_AABB_ONE_WAY: &str =
    "_ZN18CNWTileSurfaceMesh19CheckAABBNodeOneWayEiP26CNWTileSurfaceMeshAABBNodeRK6VectorRS2_";
pub const SYM_WALKMESH_LOAD: &str = "_ZN18CNWTileSurfaceMesh12LoadWalkMeshEv";
pub const SYM_WALKMESH_LOAD_DEFAULT: &str = "_ZN18CNWTileSurfaceMesh19LoadDefaultWalkMeshEv";
pub const SYM_WALKMESH_DTOR_D1: &str = "_ZN18CNWTileSurfaceMeshD1Ev";
pub const SYM_WALKMESH_GET_LOS_MATERIALS: &str = "_ZN18CNWTileSurfaceMesh15GetLOSMaterialsEv";
pub const SYM_PANEL_AREA_MAP_LOAD_ICONS: &str = "_ZN13CPanelAreaMap9LoadIconsEiiRK7CResRef";
pub const SYM_PANEL_AREA_MAP_REFRESH_DISPLAY: &str = "_ZN13CPanelAreaMap14RefreshDisplayEi";
pub const SYM_AREA_LOAD_AREA: &str = "_ZN8CNWCArea8LoadAreaEP10CAurCameraP18CGuiAreaLoadscreen";
pub const SYM_AREA_LOAD_BORDER: &str = "_ZN8CNWCArea10LoadBorderEP18CGuiAreaLoadscreenf";
pub const SYM_AREA_RELOAD_BORDER: &str = "_ZN8CNWCArea12ReloadBorderEv";

// Knobs (declared as `Knob<bool>` in managed `PerfKnobs` group; defaults enabled).
static K_WALKMESH_GRID: KnobRef = KnobRef::new(b"perf.walkmesh_grid");
static K_AABB_ITERATIVE: KnobRef = KnobRef::new(b"perf.aabb_iterative");
static K_DEFER_MAP_ICONS: KnobRef = KnobRef::new(b"perf.defer_map_icons");
static K_BORDER_INDEX: KnobRef = KnobRef::new(b"perf.border_index");

// Chained hook next-slot pointers (atomic, lock-free reads in hot hooks).
static COMPUTE_HEIGHT_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static FIND_TRIANGLE_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CHECK_AABB_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static LOAD_WALKMESH_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static LOAD_DEFAULT_WALKMESH_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static WALKMESH_DTOR_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static LOAD_ICONS_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static REFRESH_DISPLAY_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static AREA_LOAD_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static AREA_LOAD_BORDER_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static AREA_RELOAD_BORDER_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static GET_LOS_MATERIALS_FN: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

// Re-entrant nesting counters for `CNWCArea::LoadArea` and `CPanelAreaMap::RefreshDisplay`.
static IN_AREA_LOAD: AtomicI32 = AtomicI32::new(0);
static IN_REFRESH_DISPLAY: AtomicI32 = AtomicI32::new(0);
static OFFSETS_READY: AtomicBool = AtomicBool::new(false);
static ARMED: AtomicBool = AtomicBool::new(false);

/// Whether at least one `PerfAreaWalk` hook is currently armed.
#[inline]
pub fn is_armed() -> bool {
    ARMED.load(Ordering::Acquire)
}

// Lock-free telemetry counters.
static STAT_HEIGHT_HITS: AtomicU64 = AtomicU64::new(0);
static STAT_HEIGHT_FALLBACKS: AtomicU64 = AtomicU64::new(0);
static STAT_FIND_TRI_HITS: AtomicU64 = AtomicU64::new(0);
static STAT_FIND_TRI_FALLBACKS: AtomicU64 = AtomicU64::new(0);
static STAT_GRID_BUILDS: AtomicU64 = AtomicU64::new(0);
static STAT_GRID_EVICTIONS: AtomicU64 = AtomicU64::new(0);
static STAT_AABB_ITER_CALLS: AtomicU64 = AtomicU64::new(0);
static STAT_MAP_ICONS_DEFERRED: AtomicU64 = AtomicU64::new(0);
static STAT_MAP_ICONS_LOADED: AtomicU64 = AtomicU64::new(0);
static STAT_BORDER_LOADS: AtomicU64 = AtomicU64::new(0);
static STAT_BORDER_CACHE_HITS: AtomicU64 = AtomicU64::new(0);

/// Telemetry snapshot exported for diagnostics and FFI inspection.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PerfAreaWalkStats {
    pub height_hits: u64,
    pub height_fallbacks: u64,
    pub find_tri_hits: u64,
    pub find_tri_fallbacks: u64,
    pub grid_builds: u64,
    pub grid_evictions: u64,
    pub aabb_iter_calls: u64,
    pub map_icons_deferred: u64,
    pub map_icons_loaded: u64,
    pub border_loads: u64,
    pub border_cache_hits: u64,
}

/// Read current lock-free telemetry counters.
pub fn stats() -> PerfAreaWalkStats {
    PerfAreaWalkStats {
        height_hits: STAT_HEIGHT_HITS.load(Ordering::Relaxed),
        height_fallbacks: STAT_HEIGHT_FALLBACKS.load(Ordering::Relaxed),
        find_tri_hits: STAT_FIND_TRI_HITS.load(Ordering::Relaxed),
        find_tri_fallbacks: STAT_FIND_TRI_FALLBACKS.load(Ordering::Relaxed),
        grid_builds: STAT_GRID_BUILDS.load(Ordering::Relaxed),
        grid_evictions: STAT_GRID_EVICTIONS.load(Ordering::Relaxed),
        aabb_iter_calls: STAT_AABB_ITER_CALLS.load(Ordering::Relaxed),
        map_icons_deferred: STAT_MAP_ICONS_DEFERRED.load(Ordering::Relaxed),
        map_icons_loaded: STAT_MAP_ICONS_LOADED.load(Ordering::Relaxed),
        border_loads: STAT_BORDER_LOADS.load(Ordering::Relaxed),
        border_cache_hits: STAT_BORDER_CACHE_HITS.load(Ordering::Relaxed),
    }
}

/// Active-OS field offsets for `CNWTileSurfaceMesh` and `CNWTileSurfaceMeshAABBNode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WalkMeshOffsets {
    pub num_verts: usize,
    pub num_tris: usize,
    pub tris: usize,
    pub tri_materials: usize,
    pub tri_distances: usize,
    pub tri_normals: usize,
    pub verts: usize,
    pub num_denied_verts: usize,
    pub denied_verts: usize,
    pub num_denied_tris: usize,
    pub denied_tris: usize,
    pub denied_tri_materials: usize,
    pub denied_tri_distances: usize,
    pub denied_tri_normals: usize,
    pub aabb_tree: usize,
    // `CNWTileSurfaceMeshAABBNode` POD offsets (identical on Linux & Windows x64).
    pub aabb_bmin: usize,
    pub aabb_bmax: usize,
    pub aabb_leaf_face: usize,
    pub aabb_leaf_list: usize,
    pub aabb_split_bits: usize,
    pub aabb_left: usize,
    pub aabb_right: usize,
}

impl WalkMeshOffsets {
    /// Linux x86_64 8193.37-17 layout, for tests that build mock engine memory.
    #[cfg(test)]
    pub const fn linux_8193_37() -> Self {
        Self {
            num_verts: 0x4c,
            num_tris: 0x5c,
            tris: 0x70,
            tri_materials: 0x90,
            tri_distances: 0x98,
            tri_normals: 0xa0,
            verts: 0xc8,
            num_denied_verts: 0xe8,
            denied_verts: 0xf0,
            num_denied_tris: 0xf8,
            denied_tris: 0x100,
            denied_tri_materials: 0x108,
            denied_tri_distances: 0x110,
            denied_tri_normals: 0x118,
            aabb_tree: 0x120,
            aabb_bmin: 0x00,
            aabb_bmax: 0x0c,
            aabb_leaf_face: 0x18,
            aabb_leaf_list: 0x1c,
            aabb_split_bits: 0x20,
            aabb_left: 0x28,
            aabb_right: 0x30,
        }
    }

    /// Resolve offsets for the active OS from the loaded build TSV.
    ///
    /// Every row must be present for the active OS, on Linux and Windows alike: an unknown
    /// client build returns `None` so the walkmesh hooks stand down instead of reading
    /// unrelated fields through a stale layout.
    pub fn resolve(reg: &BuildRegistry) -> Option<Self> {
        let pick = |cls: &[u8], field: &[u8]| -> Option<usize> {
            let (lin, win) = reg.offset_by_name(cls, field);
            let chosen = if cfg!(target_os = "windows") { win } else { lin };
            match chosen {
                Some(off) if off >= 0 => Some(off as usize),
                _ => None,
            }
        };

        let cls = b"CNWTileSurfaceMesh";
        let aabb_cls = b"CNWTileSurfaceMeshAABBNode";

        Some(Self {
            num_verts: pick(cls, b"NumVertices")?,
            num_tris: pick(cls, b"NumTriangles")?,
            tris: pick(cls, b"Triangles")?,
            tri_materials: pick(cls, b"TriangleMaterials")?,
            tri_distances: pick(cls, b"TriangleDistances")?,
            tri_normals: pick(cls, b"TriangleNormals")?,
            verts: pick(cls, b"Vertices")?,
            num_denied_verts: pick(cls, b"NumDeniedVertices")?,
            denied_verts: pick(cls, b"DeniedVertices")?,
            num_denied_tris: pick(cls, b"NumDeniedTriangles")?,
            denied_tris: pick(cls, b"DeniedTriangles")?,
            denied_tri_materials: pick(cls, b"DeniedTriangleMaterials")?,
            denied_tri_distances: pick(cls, b"DeniedTriangleDistances")?,
            denied_tri_normals: pick(cls, b"DeniedTriangleNormals")?,
            aabb_tree: pick(cls, b"AabbTree")?,
            aabb_bmin: pick(aabb_cls, b"BMin")?,
            aabb_bmax: pick(aabb_cls, b"BMax")?,
            aabb_leaf_face: pick(aabb_cls, b"LeafFace")?,
            aabb_leaf_list: pick(aabb_cls, b"LeafList")?,
            aabb_split_bits: pick(aabb_cls, b"SplitPlaneBits")?,
            aabb_left: pick(aabb_cls, b"Left")?,
            aabb_right: pick(aabb_cls, b"Right")?,
        })
    }
}

/// `None` until `WalkMeshOffsets::resolve` succeeds for the running build.
static ACTIVE_OFFSETS: SpinMutex<Option<WalkMeshOffsets>> = SpinMutex::new(None);

#[inline]
fn current_offsets() -> Option<WalkMeshOffsets> {
    if !OFFSETS_READY.load(Ordering::Acquire) {
        return None;
    }
    *ACTIVE_OFFSETS.lock()
}

// ---------------------------------------------------------------------------
// Walkmesh raw memory snapshot & per-mesh TileWalkGrid cache
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MeshFingerprint {
    num_verts: i32,
    verts_ptr: usize,
    num_tris: i32,
    tris_ptr: usize,
    normals_ptr: usize,
    dists_ptr: usize,
    num_denied_verts: i32,
    denied_verts_ptr: usize,
    num_denied_tris: i32,
    denied_tris_ptr: usize,
    denied_normals_ptr: usize,
    denied_dists_ptr: usize,
}

impl MeshFingerprint {
    #[inline]
    fn is_unloaded(&self) -> bool {
        self.tris_ptr == 0 && self.denied_tris_ptr == 0
    }
}

#[inline]
unsafe fn read_field<T: Copy>(base: usize, offset: usize) -> T {
    let ptr = core::ptr::with_exposed_provenance::<u8>(base.wrapping_add(offset));
    unsafe { core::ptr::read_unaligned(ptr.cast::<T>()) }
}

#[inline]
fn is_ptr_aligned<T>(addr: usize) -> bool {
    addr != 0 && (addr % core::mem::align_of::<T>()) == 0
}

/// Read raw array headers from a live `CNWTileSurfaceMesh*`.
///
/// # Safety
/// `mesh` must point to a valid `CNWTileSurfaceMesh` instance matching `off`.
unsafe fn read_mesh_fingerprint(mesh: isize, off: &WalkMeshOffsets) -> Option<MeshFingerprint> {
    if mesh == 0 {
        return None;
    }
    let base = mesh as usize;
    Some(MeshFingerprint {
        num_verts: unsafe { read_field::<i32>(base, off.num_verts) },
        verts_ptr: unsafe { read_field::<usize>(base, off.verts) },
        num_tris: unsafe { read_field::<i32>(base, off.num_tris) },
        tris_ptr: unsafe { read_field::<usize>(base, off.tris) },
        normals_ptr: unsafe { read_field::<usize>(base, off.tri_normals) },
        dists_ptr: unsafe { read_field::<usize>(base, off.tri_distances) },
        num_denied_verts: unsafe { read_field::<i32>(base, off.num_denied_verts) },
        denied_verts_ptr: unsafe { read_field::<usize>(base, off.denied_verts) },
        num_denied_tris: unsafe { read_field::<i32>(base, off.num_denied_tris) },
        denied_tris_ptr: unsafe { read_field::<usize>(base, off.denied_tris) },
        denied_normals_ptr: unsafe { read_field::<usize>(base, off.denied_tri_normals) },
        denied_dists_ptr: unsafe { read_field::<usize>(base, off.denied_tri_distances) },
    })
}

/// Build one validated `TriGrid2D` layer from raw engine array pointers.
///
/// # Safety
/// Non-zero pointers in `fp` must reference live arrays of at least the indicated counts.
unsafe fn build_layer_from_raw(
    num_verts: i32,
    verts_ptr: usize,
    num_tris: i32,
    tris_ptr: usize,
    normals_ptr: usize,
    dists_ptr: usize,
) -> Option<TriGrid2D> {
    if num_tris < 0 || num_verts < 0 {
        return None;
    }
    if num_tris == 0 {
        return Some(TriGrid2D::empty());
    }
    if num_verts == 0 {
        return None;
    }
    let nv = num_verts as usize;
    let nt = num_tris as usize;
    if nv > MAX_VERTS || nt > MAX_TRIS {
        return None;
    }
    if !is_ptr_aligned::<f32>(verts_ptr)
        || !is_ptr_aligned::<i32>(tris_ptr)
        || !is_ptr_aligned::<f32>(normals_ptr)
        || !is_ptr_aligned::<f32>(dists_ptr)
    {
        return None;
    }
    let verts = unsafe {
        core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<f32>(verts_ptr), nv * 3)
    };
    let tris = unsafe {
        core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<i32>(tris_ptr), nt * 3)
    };
    let normals = unsafe {
        core::slice::from_raw_parts(
            core::ptr::with_exposed_provenance::<f32>(normals_ptr),
            nt * 3,
        )
    };
    let dists = unsafe {
        core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<f32>(dists_ptr), nt)
    };
    // Reject corrupt out-of-range triangle indices or non-finite vertex coordinates so callers
    // fall back to the engine implementation instead of silently dropping triangles.
    for t in 0..nt {
        let b = t * 3;
        let (i0, i1, i2) = (tris[b], tris[b + 1], tris[b + 2]);
        if !validate_tri_indices(i0, i1, i2, nv) {
            return None;
        }
        for vi in [i0 as usize, i1 as usize, i2 as usize] {
            let p = vi * 3;
            if !verts[p].is_finite() || !verts[p + 1].is_finite() {
                return None;
            }
        }
    }
    TriGrid2D::build_from_arrays(verts, tris, normals, dists)
}

/// Build a full `TileWalkGrid` from raw engine buffers (called completely outside any mutex).
///
/// # Safety
/// Array pointers recorded in `fp` must remain valid for the duration of this call.
unsafe fn build_grid_from_fingerprint(fp: &MeshFingerprint) -> Option<TileWalkGrid> {
    let walkable = unsafe {
        build_layer_from_raw(
            fp.num_verts,
            fp.verts_ptr,
            fp.num_tris,
            fp.tris_ptr,
            fp.normals_ptr,
            fp.dists_ptr,
        )?
    };
    let denied = unsafe {
        build_layer_from_raw(
            fp.num_denied_verts,
            fp.denied_verts_ptr,
            fp.num_denied_tris,
            fp.denied_tris_ptr,
            fp.denied_normals_ptr,
            fp.denied_dists_ptr,
        )?
    };
    Some(TileWalkGrid::new(walkable, denied))
}

struct WalkMeshCacheEntry {
    mesh: isize,
    fp: MeshFingerprint,
    grid: TileWalkGrid,
    bytes: usize,
    last_use: u64,
}

/// Outcome of a cache lookup for one `(mesh, fingerprint)`.
#[derive(Clone, Copy, Debug, PartialEq)]
enum GridQuery<T> {
    Hit(T),
    /// The grid build already failed for this exact fingerprint: go straight to the original.
    KnownBad,
    Miss,
}

struct WalkMeshCache {
    entries: Vec<WalkMeshCacheEntry>,
    clock: u64,
    /// Sum of `entries[..].bytes`.
    bytes: usize,
    max_bytes: usize,
    /// `(mesh, fingerprint)` pairs whose build failed; at most one per mesh, ring-replaced.
    failed: Vec<(isize, MeshFingerprint)>,
    failed_next: usize,
}

impl WalkMeshCache {
    const fn new() -> Self {
        Self::with_budget(MAX_CACHED_WALK_BYTES)
    }

    const fn with_budget(max_bytes: usize) -> Self {
        Self {
            entries: Vec::new(),
            clock: 0,
            bytes: 0,
            max_bytes,
            failed: Vec::new(),
            failed_next: 0,
        }
    }

    fn lookup(&mut self, mesh: isize, fp: &MeshFingerprint) -> GridQuery<&TileWalkGrid> {
        self.clock = self.clock.wrapping_add(1);
        let stamp = self.clock;
        if let Some(pos) = self.entries.iter().position(|e| e.mesh == mesh) {
            let entry = &mut self.entries[pos];
            if entry.fp == *fp {
                entry.last_use = stamp;
                return GridQuery::Hit(&entry.grid);
            }
            return GridQuery::Miss;
        }
        if self.failed.iter().any(|f| f.0 == mesh && f.1 == *fp) {
            return GridQuery::KnownBad;
        }
        GridQuery::Miss
    }

    fn query_height(&mut self, mesh: isize, fp: &MeshFingerprint, x: f32, y: f32) -> GridQuery<f32> {
        match self.lookup(mesh, fp) {
            GridQuery::Hit(grid) => GridQuery::Hit(grid.compute_height(x, y)),
            GridQuery::KnownBad => GridQuery::KnownBad,
            GridQuery::Miss => GridQuery::Miss,
        }
    }

    fn query_find_tri(&mut self, mesh: isize, fp: &MeshFingerprint, x: f32, y: f32) -> GridQuery<i32> {
        match self.lookup(mesh, fp) {
            GridQuery::Hit(grid) => GridQuery::Hit(grid.find_walkable_triangle(x, y)),
            GridQuery::KnownBad => GridQuery::KnownBad,
            GridQuery::Miss => GridQuery::Miss,
        }
    }

    fn remove_at(&mut self, pos: usize) {
        let gone = self.entries.swap_remove(pos);
        self.bytes = self.bytes.saturating_sub(gone.bytes);
        STAT_GRID_EVICTIONS.fetch_add(1, Ordering::Relaxed);
    }

    fn insert(&mut self, mesh: isize, fp: MeshFingerprint, grid: TileWalkGrid) {
        self.clock = self.clock.wrapping_add(1);
        let stamp = self.clock;
        self.failed.retain(|f| f.0 != mesh);
        if let Some(pos) = self.entries.iter().position(|e| e.mesh == mesh) {
            self.remove_at(pos);
        }
        let bytes = grid.heap_bytes();
        if bytes > self.max_bytes {
            // Larger than the whole budget: serve this query uncached.
            return;
        }
        // Evict least-recently-used entries until both the count and the byte budget hold.
        while !self.entries.is_empty()
            && (self.entries.len() >= MAX_CACHED_MESHES || self.bytes + bytes > self.max_bytes)
        {
            let mut victim_idx = 0usize;
            let mut oldest = u64::MAX;
            for (idx, e) in self.entries.iter().enumerate() {
                if e.last_use < oldest {
                    oldest = e.last_use;
                    victim_idx = idx;
                }
            }
            self.remove_at(victim_idx);
        }
        self.bytes += bytes;
        self.entries.push(WalkMeshCacheEntry {
            mesh,
            fp,
            grid,
            bytes,
            last_use: stamp,
        });
    }

    /// Remember that the grid build failed for `(mesh, fp)` so later queries skip the rebuild.
    fn note_failed(&mut self, mesh: isize, fp: MeshFingerprint) {
        if let Some(slot) = self.failed.iter_mut().find(|f| f.0 == mesh) {
            slot.1 = fp;
            return;
        }
        if self.failed.len() < MAX_FAILED_MESHES {
            self.failed.push((mesh, fp));
            return;
        }
        let idx = self.failed_next % MAX_FAILED_MESHES;
        self.failed[idx] = (mesh, fp);
        self.failed_next = (idx + 1) % MAX_FAILED_MESHES;
    }

    /// Drop the grid and any remembered build failure for `mesh`; true when a grid was removed.
    fn evict(&mut self, mesh: isize) -> bool {
        self.failed.retain(|f| f.0 != mesh);
        if let Some(pos) = self.entries.iter().position(|e| e.mesh == mesh) {
            self.remove_at(pos);
            true
        } else {
            false
        }
    }

    fn clear(&mut self) {
        let count = self.entries.len() as u64;
        self.entries.clear();
        self.bytes = 0;
        self.failed.clear();
        self.failed_next = 0;
        if count > 0 {
            STAT_GRID_EVICTIONS.fetch_add(count, Ordering::Relaxed);
        }
    }
}

static WALK_CACHE: SpinMutex<WalkMeshCache> = SpinMutex::new(WalkMeshCache::new());

/// Evict a single `CNWTileSurfaceMesh*` from the walkmesh spatial cache.
pub fn evict_walkmesh(mesh: isize) {
    if mesh == 0 {
        return;
    }
    WALK_CACHE.lock().evict(mesh);
}

/// Clear all cached walkmesh spatial grids, remembered build failures and border tables.
/// Called at the start of each outermost `CNWCArea::LoadArea`.
pub fn clear_all_caches() {
    WALK_CACHE.lock().clear();
    BORDER_CACHE.lock().clear();
}

// ---------------------------------------------------------------------------
// Tileset-keyed BorderTableIndex cache for `CNWCArea::LoadBorder`
// ---------------------------------------------------------------------------

/// Stack-owned border lookup result safe to return after releasing cache lock.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BorderLookupResult {
    pub row: u32,
    pub height: i32,
    pub orientation: u8,
    pub swapped: u8,
    pub model_len: u8,
    pub model: [u8; MAX_MODEL_BYTES],
}

impl BorderLookupResult {
    #[inline]
    pub fn model_bytes(&self) -> &[u8] {
        let len = (self.model_len as usize).min(MAX_MODEL_BYTES);
        &self.model[..len]
    }
}

struct BorderCacheEntry {
    tileset: [u8; ResRef::CHARS],
    tileset_len: u8,
    table: BorderTableIndex,
    last_use: u64,
}

struct BorderTableCache {
    entries: Vec<BorderCacheEntry>,
    clock: u64,
}

impl BorderTableCache {
    const fn new() -> Self {
        Self {
            entries: Vec::new(),
            clock: 0,
        }
    }

    fn normalize_resref(raw: &[u8]) -> ([u8; ResRef::CHARS], u8) {
        let mut key = [0u8; ResRef::CHARS];
        let mut n = 0usize;
        while n < ResRef::CHARS && n < raw.len() && raw[n] != 0 {
            key[n] = ascii_lower_byte(raw[n]);
            n += 1;
        }
        (key, n as u8)
    }

    fn put(&mut self, tileset: &[u8], table: BorderTableIndex) {
        let (key, len) = Self::normalize_resref(tileset);
        if len == 0 {
            return;
        }
        self.clock = self.clock.wrapping_add(1);
        let stamp = self.clock;
        for entry in &mut self.entries {
            if entry.tileset_len == len && entry.tileset[..len as usize] == key[..len as usize] {
                entry.table = table;
                entry.last_use = stamp;
                return;
            }
        }
        if self.entries.len() >= MAX_CACHED_BORDER_TABLES {
            let mut victim_idx = 0usize;
            let mut oldest = u64::MAX;
            for (idx, e) in self.entries.iter().enumerate() {
                if e.last_use < oldest {
                    oldest = e.last_use;
                    victim_idx = idx;
                }
            }
            self.entries[victim_idx] = BorderCacheEntry {
                tileset: key,
                tileset_len: len,
                table,
                last_use: stamp,
            };
            return;
        }
        self.entries.push(BorderCacheEntry {
            tileset: key,
            tileset_len: len,
            table,
            last_use: stamp,
        });
    }

    fn lookup(
        &mut self,
        tileset: &[u8],
        c1: &[u8],
        c2: &[u8],
        edge: &[u8],
        strip: u8,
    ) -> Option<BorderLookupResult> {
        if strip >= 4 {
            return None;
        }
        let (key, len) = Self::normalize_resref(tileset);
        if len == 0 {
            return None;
        }
        self.clock = self.clock.wrapping_add(1);
        let stamp = self.clock;
        for entry in &mut self.entries {
            if entry.tileset_len == len && entry.tileset[..len as usize] == key[..len as usize] {
                entry.last_use = stamp;
                let m = entry.table.lookup(c1, c2, edge)?;
                let mbytes = entry.table.model_bytes(m);
                let copy_len = mbytes.len().min(MAX_MODEL_BYTES);
                let mut model = [0u8; MAX_MODEL_BYTES];
                model[..copy_len].copy_from_slice(&mbytes[..copy_len]);
                STAT_BORDER_CACHE_HITS.fetch_add(1, Ordering::Relaxed);
                return Some(BorderLookupResult {
                    row: m.row,
                    height: m.height,
                    orientation: strip_orientation(strip, m.swapped),
                    swapped: if m.swapped { 1 } else { 0 },
                    model_len: copy_len as u8,
                    model,
                });
            }
        }
        None
    }

    fn evict(&mut self, tileset: &[u8]) -> bool {
        let (key, len) = Self::normalize_resref(tileset);
        if len == 0 {
            return false;
        }
        if let Some(pos) = self
            .entries
            .iter()
            .position(|e| e.tileset_len == len && e.tileset[..len as usize] == key[..len as usize])
        {
            self.entries.swap_remove(pos);
            true
        } else {
            false
        }
    }

    fn clear(&mut self) {
        self.entries.clear();
    }
}

static BORDER_CACHE: SpinMutex<BorderTableCache> = SpinMutex::new(BorderTableCache::new());

/// Insert or replace the indexed `<tileset>_Edge.2da` border table for `tileset_resref`.
pub fn border_cache_put(tileset_resref: &[u8], table: BorderTableIndex) {
    BORDER_CACHE.lock().put(tileset_resref, table);
}

/// Look up a border tile in O(1) for `(tileset_resref, corner1, corner2, edge, strip)`.
pub fn border_cache_lookup(
    tileset_resref: &[u8],
    c1: &[u8],
    c2: &[u8],
    edge: &[u8],
    strip: u8,
) -> Option<BorderLookupResult> {
    if !K_BORDER_INDEX.bool_or(true) {
        return None;
    }
    BORDER_CACHE.lock().lookup(tileset_resref, c1, c2, edge, strip)
}

/// Evict a cached tileset border table (e.g. on rules/tileset reload).
pub fn border_cache_evict(tileset_resref: &[u8]) -> bool {
    BORDER_CACHE.lock().evict(tileset_resref)
}

// ---------------------------------------------------------------------------
// Iterative AABB traversal over live engine `CNWTileSurfaceMeshAABBNode*`
// ---------------------------------------------------------------------------

/// Stack-bounded iterative replacement for recursive `CNWTileSurfaceMesh::CheckAABBNodeOneWay`.
///
/// Uses a fixed 128-entry LIFO stack and visit budget (`MAX_AABB_NODES * 2`), dispatches each
/// leaf between walkable (`leaf_list == 0`) and denied (`leaf_list != 0`) mesh arrays, validates
/// all node/vertex/triangle bounds, and runs stack-local `polyhit_tri` with zero global state.
///
/// Returns `None` without writing `end` when the walk could not be completed: the stack was
/// full with a child still to push, the visit budget ran out with nodes pending, or a layer's
/// counts or pointers are outside what this walk accepts. The caller must then run the
/// original, because a partial walk can miss geometry that stock reports as blocking.
///
/// # Safety
/// `mesh`, `root_node`, `start`, and `end` must be valid for read/write when non-null.
pub unsafe fn check_aabb_node_one_way_raw(
    mesh: isize,
    dir_mask: i32,
    root_node: isize,
    start: *const Vec3,
    end: *mut Vec3,
    los_mask: u32,
    off: &WalkMeshOffsets,
) -> Option<i32> {
    if mesh == 0 || root_node == 0 || start.is_null() || end.is_null() {
        return Some(0);
    }

    type Layer<'a> = (&'a [f32], &'a [i32], &'a [i32], usize, usize);

    #[inline]
    unsafe fn load_layer_slices<'a>(
        num_verts: i32,
        verts_ptr: usize,
        num_tris: i32,
        tris_ptr: usize,
        mats_ptr: usize,
    ) -> Result<Option<Layer<'a>>, ()> {
        if num_verts <= 0 || num_tris <= 0 {
            return Ok(None);
        }
        let nv = num_verts as usize;
        let nt = num_tris as usize;
        if nv > MAX_VERTS
            || nt > MAX_TRIS
            || !is_ptr_aligned::<f32>(verts_ptr)
            || !is_ptr_aligned::<i32>(tris_ptr)
            || !is_ptr_aligned::<i32>(mats_ptr)
        {
            return Err(());
        }
        let verts = unsafe {
            core::slice::from_raw_parts(
                core::ptr::with_exposed_provenance::<f32>(verts_ptr),
                nv * 3,
            )
        };
        let tris = unsafe {
            core::slice::from_raw_parts(
                core::ptr::with_exposed_provenance::<i32>(tris_ptr),
                nt * 3,
            )
        };
        let mats = unsafe {
            core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<i32>(mats_ptr), nt)
        };
        Ok(Some((verts, tris, mats, nv, nt)))
    }

    let mesh_base = mesh as usize;
    let walk_layer = unsafe {
        load_layer_slices(
            read_field::<i32>(mesh_base, off.num_verts),
            read_field::<usize>(mesh_base, off.verts),
            read_field::<i32>(mesh_base, off.num_tris),
            read_field::<usize>(mesh_base, off.tris),
            read_field::<usize>(mesh_base, off.tri_materials),
        )
    };
    let denied_layer = unsafe {
        load_layer_slices(
            read_field::<i32>(mesh_base, off.num_denied_verts),
            read_field::<usize>(mesh_base, off.denied_verts),
            read_field::<i32>(mesh_base, off.num_denied_tris),
            read_field::<usize>(mesh_base, off.denied_tris),
            read_field::<usize>(mesh_base, off.denied_tri_materials),
        )
    };
    // A populated layer this walk cannot read would silently lose its triangles.
    let (Ok(walk_layer), Ok(denied_layer)) = (walk_layer, denied_layer) else {
        return None;
    };
    if walk_layer.is_none() && denied_layer.is_none() {
        return Some(0);
    }

    let start_v = unsafe { core::ptr::read_unaligned(start) };
    let end_v = unsafe { core::ptr::read_unaligned(end) };
    let start_arr = [start_v.x, start_v.y, start_v.z];
    let mut end_arr = [end_v.x, end_v.y, end_v.z];

    let mut stack = [0usize; MAX_AABB_STACK];
    stack[0] = root_node as usize;
    let mut sp: usize = 1;
    let mut visits: usize = 0;
    #[cfg(not(miri))]
    let max_visits: usize = MAX_AABB_NODES * 2;
    #[cfg(miri)]
    let max_visits: usize = MAX_AABB_NODES.min(1024) * 2;
    let mut hits: i32 = 0;
    let dir_bits = dir_mask as u32;

    while sp > 0 && visits < max_visits {
        visits += 1;
        sp -= 1;
        let node_addr = stack[sp];
        if node_addr == 0 || (node_addr % core::mem::align_of::<usize>()) != 0 {
            continue;
        }
        let bmin_v = unsafe { read_field::<Vec3>(node_addr, off.aabb_bmin) };
        let bmax_v = unsafe { read_field::<Vec3>(node_addr, off.aabb_bmax) };
        if !box_intersect_segment(
            start_arr,
            end_arr,
            [bmin_v.x, bmin_v.y, bmin_v.z],
            [bmax_v.x, bmax_v.y, bmax_v.z],
        ) {
            continue;
        }

        let leaf_face = unsafe { read_field::<i32>(node_addr, off.aabb_leaf_face) };
        if leaf_face >= 0 {
            let leaf_list = unsafe { read_field::<i32>(node_addr, off.aabb_leaf_list) };
            let layer = if leaf_list == 0 {
                walk_layer
            } else {
                denied_layer
            };
            let Some((verts, tris, mats, nv, nt)) = layer else {
                continue;
            };
            let face = leaf_face as usize;
            if face >= nt {
                continue;
            }
            let mat = mats[face] as u32;
            let bit = 1u32 << (mat & 31);
            if (bit & los_mask) == 0 {
                continue;
            }
            let base = face * 3;
            let i0 = tris[base];
            let i1 = tris[base + 1];
            let i2 = tris[base + 2];
            if !validate_tri_indices(i0, i1, i2, nv) {
                continue;
            }
            let p0 = (i0 as usize) * 3;
            let p1 = (i1 as usize) * 3;
            let p2 = (i2 as usize) * 3;
            let v0 = [verts[p0], verts[p0 + 1], verts[p0 + 2]];
            let v1 = [verts[p1], verts[p1 + 1], verts[p1 + 2]];
            let v2 = [verts[p2], verts[p2 + 1], verts[p2 + 2]];
            if polyhit_tri(v0, v1, v2, start_arr, &mut end_arr) {
                hits = hits.saturating_add(1);
            }
        } else {
            let split_bits = unsafe { read_field::<u32>(node_addr, off.aabb_split_bits) };
            let left_addr = unsafe { read_field::<usize>(node_addr, off.aabb_left) };
            let right_addr = unsafe { read_field::<usize>(node_addr, off.aabb_right) };
            let left_first = (split_bits & dir_bits) != 0;
            let (first, second) = if left_first {
                (left_addr, right_addr)
            } else {
                (right_addr, left_addr)
            };
            // A child that does not fit on the stack would be dropped: give up instead.
            if first != 0 && second != 0 {
                if sp + 1 >= MAX_AABB_STACK {
                    return None;
                }
                stack[sp] = second;
                stack[sp + 1] = first;
                sp += 2;
            } else {
                let child = if first != 0 { first } else { second };
                if child != 0 {
                    if sp >= MAX_AABB_STACK {
                        return None;
                    }
                    stack[sp] = child;
                    sp += 1;
                }
            }
        }
    }
    // Visit budget spent with nodes still pending (huge or cyclic tree).
    if sp > 0 {
        return None;
    }

    // Only a complete walk writes the caller's `end`.
    if hits > 0 {
        unsafe {
            core::ptr::write_unaligned(
                end,
                Vec3 {
                    x: end_arr[0],
                    y: end_arr[1],
                    z: end_arr[2],
                },
            );
        }
    }
    Some(hits)
}

// ---------------------------------------------------------------------------
// Engine hook handlers (NEVER hold SpinMutex across trampoline calls!)
// ---------------------------------------------------------------------------

type ComputeHeightFn = unsafe extern "C" fn(this: isize, pos: VectorArg) -> f32;
type FindTriangleFn =
    unsafe extern "C" fn(this: isize, level: i32, depth: i32, x: f32, y: f32, hint: i32) -> i32;
type CheckAabbOneWayFn = unsafe extern "C" fn(
    this: isize,
    dir_mask: i32,
    node: isize,
    start: *const Vec3,
    end: *mut Vec3,
) -> i32;
type GetLosMaterialsFn = unsafe extern "C" fn() -> u64;
type LoadWalkMeshFn = unsafe extern "C" fn(this: isize) -> i32;
type WalkMeshDtorFn = unsafe extern "C" fn(this: isize);
type PanelAreaMapLoadIconsFn =
    unsafe extern "C" fn(this: isize, x: i32, y: i32, resref: *const ResRef);
type PanelAreaMapRefreshDisplayFn = unsafe extern "C" fn(this: isize, force: i32);
type AreaLoadAreaFn =
    unsafe extern "C" fn(this: isize, camera: isize, loadscreen: isize) -> i32;
type AreaLoadBorderFn =
    unsafe extern "C" fn(this: isize, loadscreen: isize, progress: f32) -> i32;
type AreaReloadBorderFn = unsafe extern "C" fn(this: isize) -> i32;

#[inline]
unsafe fn read_vector_arg_safe(pos_arg: &VectorArg) -> Option<Vec3> {
    #[cfg(target_os = "windows")]
    {
        if pos_arg.p.is_null() {
            return None;
        }
        Some(unsafe { core::ptr::read_unaligned(pos_arg.p) })
    }
    #[cfg(not(target_os = "windows"))]
    {
        Some(unsafe { pos_arg.value() })
    }
}

/// Core `ComputeHeight` dispatch testable independently of live funchook slots.
unsafe fn compute_height_dispatch(
    mesh: isize,
    pos_arg: VectorArg,
    orig: Option<ComputeHeightFn>,
) -> f32 {
    if !K_WALKMESH_GRID.bool_or(true) || mesh == 0 {
        STAT_HEIGHT_FALLBACKS.fetch_add(1, Ordering::Relaxed);
        return match orig {
            Some(f) => unsafe { f(mesh, pos_arg) },
            None => 0.0,
        };
    }

    let Some(pos) = (unsafe { read_vector_arg_safe(&pos_arg) }) else {
        return 0.0;
    };
    if !pos.x.is_finite() || !pos.y.is_finite() {
        STAT_HEIGHT_FALLBACKS.fetch_add(1, Ordering::Relaxed);
        return match orig {
            Some(f) => unsafe { f(mesh, pos_arg) },
            None => 0.0,
        };
    }
    let Some(off) = current_offsets() else {
        STAT_HEIGHT_FALLBACKS.fetch_add(1, Ordering::Relaxed);
        return match orig {
            Some(f) => unsafe { f(mesh, pos_arg) },
            None => 0.0,
        };
    };

    let Some(fp) = (unsafe { read_mesh_fingerprint(mesh, &off) }) else {
        return 0.0;
    };
    if fp.is_unloaded() {
        // Walkmesh not loaded yet: let original trigger `LoadWalkMesh` outside any lock.
        STAT_HEIGHT_FALLBACKS.fetch_add(1, Ordering::Relaxed);
        return match orig {
            Some(f) => unsafe { f(mesh, pos_arg) },
            None => 0.0,
        };
    }

    // Fast path: check cached spatial grid without blocking on unexpected re-entry.
    if let Some(mut cache) = WALK_CACHE.try_lock() {
        let found = cache.query_height(mesh, &fp, pos.x, pos.y);
        drop(cache);
        match found {
            GridQuery::Hit(h) => {
                STAT_HEIGHT_HITS.fetch_add(1, Ordering::Relaxed);
                return h;
            }
            GridQuery::KnownBad => {
                STAT_HEIGHT_FALLBACKS.fetch_add(1, Ordering::Relaxed);
                return match orig {
                    Some(f) => unsafe { f(mesh, pos_arg) },
                    None => 0.0,
                };
            }
            GridQuery::Miss => {}
        }
    }

    // Cold path: build grid completely outside the cache lock.
    let Some(grid) = (unsafe { build_grid_from_fingerprint(&fp) }) else {
        if let Some(mut cache) = WALK_CACHE.try_lock() {
            cache.note_failed(mesh, fp);
        }
        STAT_HEIGHT_FALLBACKS.fetch_add(1, Ordering::Relaxed);
        return match orig {
            Some(f) => unsafe { f(mesh, pos_arg) },
            None => 0.0,
        };
    };
    let height = grid.compute_height(pos.x, pos.y);
    STAT_GRID_BUILDS.fetch_add(1, Ordering::Relaxed);
    if let Some(mut cache) = WALK_CACHE.try_lock() {
        cache.insert(mesh, fp, grid);
    }
    STAT_HEIGHT_HITS.fetch_add(1, Ordering::Relaxed);
    height
}

/// Core `FindTriangle` dispatch testable independently of live funchook slots.
unsafe fn find_triangle_dispatch(
    mesh: isize,
    level: i32,
    depth: i32,
    x: f32,
    y: f32,
    hint: i32,
    orig: Option<FindTriangleFn>,
) -> i32 {
    if !K_WALKMESH_GRID.bool_or(true)
        || mesh == 0
        || level != 0
        || depth != 0
        || hint != -1
        || !x.is_finite()
        || !y.is_finite()
    {
        STAT_FIND_TRI_FALLBACKS.fetch_add(1, Ordering::Relaxed);
        return match orig {
            Some(f) => unsafe { f(mesh, level, depth, x, y, hint) },
            None => -1,
        };
    }

    let Some(off) = current_offsets() else {
        STAT_FIND_TRI_FALLBACKS.fetch_add(1, Ordering::Relaxed);
        return match orig {
            Some(f) => unsafe { f(mesh, level, depth, x, y, hint) },
            None => -1,
        };
    };

    let Some(fp) = (unsafe { read_mesh_fingerprint(mesh, &off) }) else {
        return -1;
    };
    if fp.is_unloaded() {
        STAT_FIND_TRI_FALLBACKS.fetch_add(1, Ordering::Relaxed);
        return match orig {
            Some(f) => unsafe { f(mesh, level, depth, x, y, hint) },
            None => -1,
        };
    }

    if let Some(mut cache) = WALK_CACHE.try_lock() {
        let found = cache.query_find_tri(mesh, &fp, x, y);
        drop(cache);
        match found {
            GridQuery::Hit(tri) => {
                STAT_FIND_TRI_HITS.fetch_add(1, Ordering::Relaxed);
                return tri;
            }
            GridQuery::KnownBad => {
                STAT_FIND_TRI_FALLBACKS.fetch_add(1, Ordering::Relaxed);
                return match orig {
                    Some(f) => unsafe { f(mesh, level, depth, x, y, hint) },
                    None => -1,
                };
            }
            GridQuery::Miss => {}
        }
    }

    let Some(grid) = (unsafe { build_grid_from_fingerprint(&fp) }) else {
        if let Some(mut cache) = WALK_CACHE.try_lock() {
            cache.note_failed(mesh, fp);
        }
        STAT_FIND_TRI_FALLBACKS.fetch_add(1, Ordering::Relaxed);
        return match orig {
            Some(f) => unsafe { f(mesh, level, depth, x, y, hint) },
            None => -1,
        };
    };
    let tri = grid.find_walkable_triangle(x, y);
    STAT_GRID_BUILDS.fetch_add(1, Ordering::Relaxed);
    if let Some(mut cache) = WALK_CACHE.try_lock() {
        cache.insert(mesh, fp, grid);
    }
    STAT_FIND_TRI_HITS.fetch_add(1, Ordering::Relaxed);
    tri
}

unsafe extern "C" fn hook_compute_height(mesh: isize, pos_arg: VectorArg) -> f32 {
    let orig = unsafe { read_slot::<ComputeHeightFn>(&COMPUTE_HEIGHT_SLOT) };
    unsafe { compute_height_dispatch(mesh, pos_arg, orig) }
}

unsafe extern "C" fn hook_find_triangle(
    mesh: isize,
    level: i32,
    depth: i32,
    x: f32,
    y: f32,
    hint: i32,
) -> i32 {
    let orig = unsafe { read_slot::<FindTriangleFn>(&FIND_TRIANGLE_SLOT) };
    unsafe { find_triangle_dispatch(mesh, level, depth, x, y, hint, orig) }
}

unsafe extern "C" fn hook_check_aabb_one_way(
    mesh: isize,
    dir_mask: i32,
    root_node: isize,
    start: *const Vec3,
    end: *mut Vec3,
) -> i32 {
    if K_AABB_ITERATIVE.bool_or(true) {
        if let Some(get_los) = unsafe { read_trampoline::<GetLosMaterialsFn>(&GET_LOS_MATERIALS_FN) }
        {
            if let Some(off) = current_offsets() {
                // Stock tests `1 << (material & 0x1f)` against the low 32 bits of
                // `GetLOSMaterials()`, so truncating to u32 matches it.
                let los_mask = unsafe { get_los() } as u32;
                STAT_AABB_ITER_CALLS.fetch_add(1, Ordering::Relaxed);
                // `None` = walk incomplete and `end` untouched: stock decides. Its recursion is
                // unbounded, so a cyclic tree overflows the stack there exactly as it does
                // without CX; `LoadWalkMesh` links every node under one parent, so it builds none.
                if let Some(hits) = unsafe {
                    check_aabb_node_one_way_raw(mesh, dir_mask, root_node, start, end, los_mask, &off)
                } {
                    return hits;
                }
            }
        }
    }
    if let Some(orig) = unsafe { read_slot::<CheckAabbOneWayFn>(&CHECK_AABB_SLOT) } {
        unsafe { orig(mesh, dir_mask, root_node, start, end) }
    } else {
        0
    }
}

unsafe extern "C" fn hook_load_walk_mesh(mesh: isize) -> i32 {
    evict_walkmesh(mesh);
    let rc = if let Some(orig) = unsafe { read_slot::<LoadWalkMeshFn>(&LOAD_WALKMESH_SLOT) } {
        unsafe { orig(mesh) }
    } else {
        0
    };
    evict_walkmesh(mesh);
    rc
}

unsafe extern "C" fn hook_load_default_walk_mesh(mesh: isize) -> i32 {
    evict_walkmesh(mesh);
    let rc = if let Some(orig) =
        unsafe { read_slot::<LoadWalkMeshFn>(&LOAD_DEFAULT_WALKMESH_SLOT) }
    {
        unsafe { orig(mesh) }
    } else {
        0
    };
    evict_walkmesh(mesh);
    rc
}

unsafe extern "C" fn hook_walk_mesh_dtor(mesh: isize) {
    evict_walkmesh(mesh);
    if let Some(orig) = unsafe { read_slot::<WalkMeshDtorFn>(&WALKMESH_DTOR_SLOT) } {
        unsafe { orig(mesh) };
    }
}

struct AreaLoadGuard;

impl AreaLoadGuard {
    #[inline]
    fn enter() -> Self {
        IN_AREA_LOAD.fetch_add(1, Ordering::AcqRel);
        Self
    }
}

impl Drop for AreaLoadGuard {
    #[inline]
    fn drop(&mut self) {
        IN_AREA_LOAD.fetch_sub(1, Ordering::AcqRel);
    }
}

struct RefreshDisplayGuard;

impl RefreshDisplayGuard {
    #[inline]
    fn enter() -> Self {
        IN_REFRESH_DISPLAY.fetch_add(1, Ordering::AcqRel);
        Self
    }
}

impl Drop for RefreshDisplayGuard {
    #[inline]
    fn drop(&mut self) {
        IN_REFRESH_DISPLAY.fetch_sub(1, Ordering::AcqRel);
    }
}

unsafe extern "C" fn hook_area_load_area(
    area: isize,
    camera: isize,
    loadscreen: isize,
) -> i32 {
    // A new area replaces the previous one's tiles: drop their grids and build failures.
    if IN_AREA_LOAD.load(Ordering::Acquire) == 0 {
        clear_all_caches();
    }
    let _guard = AreaLoadGuard::enter();
    if let Some(orig) = unsafe { read_slot::<AreaLoadAreaFn>(&AREA_LOAD_SLOT) } {
        unsafe { orig(area, camera, loadscreen) }
    } else {
        0
    }
}

unsafe extern "C" fn hook_panel_area_map_refresh_display(panel: isize, force: i32) {
    let _guard = RefreshDisplayGuard::enter();
    if let Some(orig) =
        unsafe { read_slot::<PanelAreaMapRefreshDisplayFn>(&REFRESH_DISPLAY_SLOT) }
    {
        unsafe { orig(panel, force) };
    }
}

/// Core `CPanelAreaMap::LoadIcons` dispatch: defers eager icon allocation ONLY during
/// `CNWCArea::LoadArea` outside `CPanelAreaMap::RefreshDisplay`, ensuring lazy population
/// succeeds even when the minimap panel is already open during an area transition.
unsafe fn load_icons_dispatch(
    panel: isize,
    x: i32,
    y: i32,
    resref: *const ResRef,
    orig: Option<PanelAreaMapLoadIconsFn>,
) {
    // Check the deferral knob BEFORE any coordinate/pointer filtering so disabling it forwards
    // 100% transparently to the original engine implementation.
    if !K_DEFER_MAP_ICONS.bool_or(true) {
        STAT_MAP_ICONS_LOADED.fetch_add(1, Ordering::Relaxed);
        if let Some(f) = orig {
            unsafe { f(panel, x, y, resref) };
        }
        return;
    }

    // Reject null panel/resref or out-of-range area tile coordinates before touching engine buffers.
    if panel == 0
        || resref.is_null()
        || x < 0
        || y < 0
        || x >= MAX_AREA_DIM as i32
        || y >= MAX_AREA_DIM as i32
    {
        return;
    }

    if IN_AREA_LOAD.load(Ordering::Acquire) > 0 && IN_REFRESH_DISPLAY.load(Ordering::Acquire) == 0 {
        STAT_MAP_ICONS_DEFERRED.fetch_add(1, Ordering::Relaxed);
        return;
    }

    STAT_MAP_ICONS_LOADED.fetch_add(1, Ordering::Relaxed);
    if let Some(f) = orig {
        unsafe { f(panel, x, y, resref) };
    }
}

unsafe extern "C" fn hook_panel_area_map_load_icons(
    panel: isize,
    x: i32,
    y: i32,
    resref: *const ResRef,
) {
    let orig = unsafe { read_slot::<PanelAreaMapLoadIconsFn>(&LOAD_ICONS_SLOT) };
    unsafe { load_icons_dispatch(panel, x, y, resref, orig) };
}

unsafe extern "C" fn hook_area_load_border(
    area: isize,
    loadscreen: isize,
    progress: f32,
) -> i32 {
    STAT_BORDER_LOADS.fetch_add(1, Ordering::Relaxed);
    if area == 0 {
        return 0;
    }
    if let Some(orig) = unsafe { read_slot::<AreaLoadBorderFn>(&AREA_LOAD_BORDER_SLOT) } {
        unsafe { orig(area, loadscreen, progress) }
    } else {
        0
    }
}

unsafe extern "C" fn hook_area_reload_border(area: isize) -> i32 {
    STAT_BORDER_LOADS.fetch_add(1, Ordering::Relaxed);
    if area == 0 {
        return 0;
    }
    if let Some(orig) = unsafe { read_slot::<AreaReloadBorderFn>(&AREA_RELOAD_BORDER_SLOT) } {
        unsafe { orig(area) }
    } else {
        0
    }
}

// ---------------------------------------------------------------------------
// Service registration & installation
// ---------------------------------------------------------------------------

fn chain_named(
    ctx: &mut HostContext<'_>,
    linux_name: &str,
    handler: isize,
    slot_cell: &AtomicPtr<c_void>,
) -> bool {
    let target = ctx.symbols.resolve_by_name(ctx.builds, linux_name);
    if target <= 0 {
        return false;
    }
    let mut layer = 0;
    let slot = ctx.hooks.chain_at(target, handler, CHAIN_PRIORITY, &mut layer);
    if slot.is_null() {
        return false;
    }
    slot_cell.store(slot.cast(), Ordering::Release);
    true
}

/// Validate area dimensions safely using the verified `cx_core::area_border` check.
#[inline]
pub fn area_dims_valid(w: i32, h: i32) -> bool {
    validate_area_dims(w, h).is_some()
}

/// Pure-Rust `RustService` installing walkmesh spatial grid, iterative AABB,
/// deferred area-map icon loading, and border load hooks.
#[derive(Default)]
pub struct PerfAreaWalkService;

impl PerfAreaWalkService {
    pub const fn new() -> Self {
        Self
    }
}

impl RustService for PerfAreaWalkService {
    fn name(&self) -> &'static str {
        "PerfAreaWalk"
    }

    fn init_order(&self) -> i32 {
        CHAIN_PRIORITY
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let mut hooked_walk = false;
        let mut hooked_aabb = false;
        let mut hooked_map = false;

        if let Some(off) = WalkMeshOffsets::resolve(ctx.builds) {
            *ACTIVE_OFFSETS.lock() = Some(off);
            OFFSETS_READY.store(true, Ordering::Release);

            let ok_load = chain_named(
                ctx,
                SYM_WALKMESH_LOAD,
                hook_load_walk_mesh as *const () as usize as isize,
                &LOAD_WALKMESH_SLOT,
            );
            let _ok_def = chain_named(
                ctx,
                SYM_WALKMESH_LOAD_DEFAULT,
                hook_load_default_walk_mesh as *const () as usize as isize,
                &LOAD_DEFAULT_WALKMESH_SLOT,
            );
            let ok_dtor = chain_named(
                ctx,
                SYM_WALKMESH_DTOR_D1,
                hook_walk_mesh_dtor as *const () as usize as isize,
                &WALKMESH_DTOR_SLOT,
            );

            // Install walkmesh query hooks only when both lifecycle invalidators resolved.
            if ok_load && ok_dtor {
                let ok_h = chain_named(
                    ctx,
                    SYM_WALKMESH_COMPUTE_HEIGHT,
                    hook_compute_height as *const () as usize as isize,
                    &COMPUTE_HEIGHT_SLOT,
                );
                let ok_f = chain_named(
                    ctx,
                    SYM_WALKMESH_FIND_TRIANGLE,
                    hook_find_triangle as *const () as usize as isize,
                    &FIND_TRIANGLE_SLOT,
                );
                hooked_walk = ok_h || ok_f;
            }

            let los_addr = ctx
                .symbols
                .resolve_by_name(ctx.builds, SYM_WALKMESH_GET_LOS_MATERIALS);
            if los_addr > 0 {
                GET_LOS_MATERIALS_FN.store(
                    core::ptr::with_exposed_provenance_mut(los_addr as usize),
                    Ordering::Release,
                );
                hooked_aabb = chain_named(
                    ctx,
                    SYM_WALKMESH_CHECK_AABB_ONE_WAY,
                    hook_check_aabb_one_way as *const () as usize as isize,
                    &CHECK_AABB_SLOT,
                );
            }
        } else {
            *ACTIVE_OFFSETS.lock() = None;
            OFFSETS_READY.store(false, Ordering::Release);
            ctx.log
                .info("PerfAreaWalk: CNWTileSurfaceMesh offsets unavailable for this build -- walkmesh hooks skipped");
        }

        // Map icon deferral requires ALL THREE hooks (`CNWCArea::LoadArea`,
        // `CPanelAreaMap::RefreshDisplay`, `CPanelAreaMap::LoadIcons`) so `LoadIcons` is ONLY
        // suppressed during eager area-load calls and NEVER during `RefreshDisplay` (even if
        // the minimap is already open while `UpdateScreen` pumps during an area transition).
        let area_load_addr = ctx.symbols.resolve_by_name(ctx.builds, SYM_AREA_LOAD_AREA);
        let refresh_addr = ctx
            .symbols
            .resolve_by_name(ctx.builds, SYM_PANEL_AREA_MAP_REFRESH_DISPLAY);
        let load_icons_addr = ctx
            .symbols
            .resolve_by_name(ctx.builds, SYM_PANEL_AREA_MAP_LOAD_ICONS);
        if area_load_addr > 0 && refresh_addr > 0 && load_icons_addr > 0 {
            let ok_refresh = chain_named(
                ctx,
                SYM_PANEL_AREA_MAP_REFRESH_DISPLAY,
                hook_panel_area_map_refresh_display as *const () as usize as isize,
                &REFRESH_DISPLAY_SLOT,
            );
            let ok_area = chain_named(
                ctx,
                SYM_AREA_LOAD_AREA,
                hook_area_load_area as *const () as usize as isize,
                &AREA_LOAD_SLOT,
            );
            if ok_refresh && ok_area {
                hooked_map = chain_named(
                    ctx,
                    SYM_PANEL_AREA_MAP_LOAD_ICONS,
                    hook_panel_area_map_load_icons as *const () as usize as isize,
                    &LOAD_ICONS_SLOT,
                );
            }
        }

        let ok_b1 = chain_named(
            ctx,
            SYM_AREA_LOAD_BORDER,
            hook_area_load_border as *const () as usize as isize,
            &AREA_LOAD_BORDER_SLOT,
        );
        let ok_b2 = chain_named(
            ctx,
            SYM_AREA_RELOAD_BORDER,
            hook_area_reload_border as *const () as usize as isize,
            &AREA_RELOAD_BORDER_SLOT,
        );
        let hooked_border = ok_b1 || ok_b2;

        let armed = hooked_walk || hooked_aabb || hooked_map || hooked_border;
        ARMED.store(armed, Ordering::Release);
        if armed {
            ctx.log.info("PerfAreaWalk: active");
        } else {
            ctx.log.info("PerfAreaWalk: no target symbols resolved");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::alloy::pass::area_border::{STRIP_NORTH, STRIP_WEST};
    use core::sync::atomic::AtomicUsize;

    /// Aligned synthetic `CNWTileSurfaceMesh` memory fixture matching `WalkMeshOffsets::linux_8193_37()`.
    #[repr(C, align(8))]
    struct MockMeshMem {
        bytes: [u8; 0x140],
    }

    impl MockMeshMem {
        fn new() -> Self {
            Self { bytes: [0u8; 0x140] }
        }

        fn write<T: Copy>(&mut self, off: usize, val: T) {
            unsafe {
                core::ptr::write_unaligned(self.bytes.as_mut_ptr().add(off).cast::<T>(), val);
            }
        }

        fn as_isize(&self) -> isize {
            self.bytes.as_ptr().expose_provenance() as isize
        }
    }

    #[repr(C, align(8))]
    struct MockAabbNode {
        bmin: Vec3,
        bmax: Vec3,
        leaf_face: i32,
        leaf_list: i32,
        split_bits: u32,
        _pad: u32,
        left: usize,
        right: usize,
    }

    static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());
    static TRAMP_LOCK_FREE_OK: AtomicBool = AtomicBool::new(false);
    static TRAMP_CALLS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn mock_compute_height_tramp(_mesh: isize, _pos: VectorArg) -> f32 {
        TRAMP_CALLS.fetch_add(1, Ordering::Relaxed);
        // Verify WALK_CACHE is NOT held while entering the engine trampoline!
        if let Some(guard) = WALK_CACHE.try_lock() {
            TRAMP_LOCK_FREE_OK.store(true, Ordering::Release);
            drop(guard);
        }
        42.0
    }

    static ICON_ORIG_CALLS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn mock_load_icons_orig(
        _panel: isize,
        _x: i32,
        _y: i32,
        _resref: *const ResRef,
    ) {
        ICON_ORIG_CALLS.fetch_add(1, Ordering::Relaxed);
    }

    #[test]
    fn walkmesh_cache_hits_evicts_and_never_holds_lock_across_trampoline() {
        let _tguard = TEST_LOCK.lock();
        clear_all_caches();
        *ACTIVE_OFFSETS.lock() = Some(WalkMeshOffsets::linux_8193_37());
        OFFSETS_READY.store(true, Ordering::Release);
        let off = WalkMeshOffsets::linux_8193_37();

        // 1. Unloaded mesh (null triangle pointers) -> falls back to trampoline with lock released.
        let mut unloaded = MockMeshMem::new();
        TRAMP_LOCK_FREE_OK.store(false, Ordering::Release);
        TRAMP_CALLS.store(0, Ordering::Relaxed);
        let p = Vec3 { x: 1.0, y: 1.0, z: 0.0 };
        let h_unloaded = unsafe {
            compute_height_dispatch(
                unloaded.as_isize(),
                VectorArg::of(&p),
                Some(mock_compute_height_tramp),
            )
        };
        assert_eq!(h_unloaded, 42.0);
        assert_eq!(TRAMP_CALLS.load(Ordering::Relaxed), 1);
        assert!(TRAMP_LOCK_FREE_OK.load(Ordering::Acquire));

        // 2. Loaded mesh with one walkable triangle at z = 3.25 and one denied triangle at z = 8.0.
        let verts: [f32; 9] = [0.0, 0.0, 3.25, 4.0, 0.0, 3.25, 0.0, 4.0, 3.25];
        let tris: [i32; 3] = [0, 1, 2];
        let normals: [f32; 3] = [0.0, 0.0, 1.0];
        let dists: [f32; 1] = [-3.25];

        let d_verts: [f32; 9] = [5.0, 5.0, 8.0, 9.0, 5.0, 8.0, 5.0, 9.0, 8.0];
        let d_tris: [i32; 3] = [0, 1, 2];
        let d_normals: [f32; 3] = [0.0, 0.0, 1.0];
        let d_dists: [f32; 1] = [-8.0];

        unloaded.write(off.num_verts, 3i32);
        unloaded.write(off.verts, verts.as_ptr().expose_provenance());
        unloaded.write(off.num_tris, 1i32);
        unloaded.write(off.tris, tris.as_ptr().expose_provenance());
        unloaded.write(off.tri_normals, normals.as_ptr().expose_provenance());
        unloaded.write(off.tri_distances, dists.as_ptr().expose_provenance());
        unloaded.write(off.num_denied_verts, 3i32);
        unloaded.write(off.denied_verts, d_verts.as_ptr().expose_provenance());
        unloaded.write(off.num_denied_tris, 1i32);
        unloaded.write(off.denied_tris, d_tris.as_ptr().expose_provenance());
        unloaded.write(off.denied_tri_normals, d_normals.as_ptr().expose_provenance());
        unloaded.write(off.denied_tri_distances, d_dists.as_ptr().expose_provenance());

        let mesh_ptr = unloaded.as_isize();
        let p_walk = Vec3 { x: 1.0, y: 1.0, z: -9.0 };
        let h_walk = unsafe {
            compute_height_dispatch(mesh_ptr, VectorArg::of(&p_walk), Some(mock_compute_height_tramp))
        };
        assert!((h_walk - 3.25).abs() < 1e-5);
        assert_eq!(TRAMP_CALLS.load(Ordering::Relaxed), 1); // Served by Rust grid!

        let p_denied = Vec3 { x: 6.0, y: 6.0, z: -9.0 };
        let h_denied = unsafe {
            compute_height_dispatch(mesh_ptr, VectorArg::of(&p_denied), Some(mock_compute_height_tramp))
        };
        assert!((h_denied - 8.0).abs() < 1e-5);

        let tri_idx = unsafe { find_triangle_dispatch(mesh_ptr, 0, 0, 1.0, 1.0, -1, None) };
        assert_eq!(tri_idx, 0);
        let tri_miss = unsafe { find_triangle_dispatch(mesh_ptr, 0, 0, 6.0, 6.0, -1, None) };
        assert_eq!(tri_miss, -1);

        // 3. Fingerprint change (e.g. swapped plane distances) invalidates stale grid automatically.
        let dists_v2: [f32; 1] = [-6.5];
        unloaded.write(off.tri_distances, dists_v2.as_ptr().expose_provenance());
        let mesh_ptr_v2 = unloaded.as_isize();
        let h_updated = unsafe {
            compute_height_dispatch(mesh_ptr_v2, VectorArg::of(&p_walk), Some(mock_compute_height_tramp))
        };
        assert!((h_updated - 6.5).abs() < 1e-5);

        // 4. Explicit eviction removes cache entry cleanly.
        evict_walkmesh(mesh_ptr_v2);
        assert!(!WALK_CACHE.lock().evict(mesh_ptr_v2));
    }

    #[test]
    fn iterative_aabb_raw_traverses_and_survives_cyclic_nodes() {
        let off = WalkMeshOffsets::linux_8193_37();
        let verts: [f32; 9] = [0.0, 0.0, 4.0, 10.0, 0.0, 4.0, 0.0, 10.0, 4.0];
        let tris: [i32; 3] = [0, 1, 2];
        let mats: [i32; 1] = [2]; // material bit 2

        let mut mesh = MockMeshMem::new();
        mesh.write(off.num_verts, 3i32);
        mesh.write(off.verts, verts.as_ptr().expose_provenance());
        mesh.write(off.num_tris, 1i32);
        mesh.write(off.tris, tris.as_ptr().expose_provenance());
        mesh.write(off.tri_materials, mats.as_ptr().expose_provenance());

        let leaf = MockAabbNode {
            bmin: Vec3 { x: 0.0, y: 0.0, z: 4.0 },
            bmax: Vec3 { x: 10.0, y: 10.0, z: 4.0 },
            leaf_face: 0,
            leaf_list: 0,
            split_bits: 0,
            _pad: 0,
            left: 0,
            right: 0,
        };
        let root = MockAabbNode {
            bmin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            bmax: Vec3 { x: 10.0, y: 10.0, z: 10.0 },
            leaf_face: -1,
            leaf_list: 0,
            split_bits: 1,
            _pad: 0,
            left: (&raw const leaf).expose_provenance(),
            right: 0,
        };

        let start = Vec3 { x: 1.0, y: 1.0, z: 9.0 };
        let mut end = Vec3 { x: 1.0, y: 1.0, z: 0.0 };
        let hits = unsafe {
            check_aabb_node_one_way_raw(
                mesh.as_isize(),
                1,
                (&raw const root).expose_provenance() as isize,
                &start,
                &mut end,
                1u32 << 2,
                &off,
            )
        };
        assert_eq!(hits, Some(1));
        assert!((end.z - 4.0).abs() < 1e-5);

        // Self-cyclic node terminates cleanly without stack overflow.
        let mut cyclic = MockAabbNode {
            bmin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            bmax: Vec3 { x: 10.0, y: 10.0, z: 10.0 },
            leaf_face: -1,
            leaf_list: 0,
            split_bits: 1,
            _pad: 0,
            left: 0,
            right: 0,
        };
        let cyc_ptr = &raw mut cyclic;
        let cyc_addr = cyc_ptr.expose_provenance();
        unsafe { (*cyc_ptr).left = cyc_addr };
        let mut end2 = Vec3 { x: 1.0, y: 1.0, z: 0.0 };
        let cyc_hits = unsafe {
            check_aabb_node_one_way_raw(
                mesh.as_isize(),
                1,
                cyc_addr as isize,
                &start,
                &mut end2,
                1u32 << 2,
                &off,
            )
        };
        // The visit budget ends the walk; the incomplete result is not reported as "no hit".
        assert_eq!(cyc_hits, None);
        assert_eq!(end2.z, 0.0);
    }

    #[test]
    fn load_icons_deferred_only_during_area_load_and_validates_coords() {
        let _tguard = TEST_LOCK.lock();
        IN_AREA_LOAD.store(0, Ordering::Release);
        IN_REFRESH_DISPLAY.store(0, Ordering::Release);
        ICON_ORIG_CALLS.store(0, Ordering::Relaxed);
        let rr = ResRef::of_bytes(b"ttr01_a01_01", true);

        // During area load outside RefreshDisplay -> deferred cleanly.
        {
            let _g = AreaLoadGuard::enter();
            unsafe { load_icons_dispatch(0x1000, 2, 3, &rr, Some(mock_load_icons_orig)) };
            assert_eq!(ICON_ORIG_CALLS.load(Ordering::Relaxed), 0);

            // If RefreshDisplay fires mid-LoadArea (minimap open during area transition),
            // LoadIcons MUST NOT be deferred so RefreshDisplay never sees a null icon slot.
            {
                let _rg = RefreshDisplayGuard::enter();
                unsafe { load_icons_dispatch(0x1000, 2, 3, &rr, Some(mock_load_icons_orig)) };
                assert_eq!(ICON_ORIG_CALLS.load(Ordering::Relaxed), 1);
            }

            // Back inside eager LoadArea tile loop -> deferred again.
            unsafe { load_icons_dispatch(0x1000, 2, 4, &rr, Some(mock_load_icons_orig)) };
            assert_eq!(ICON_ORIG_CALLS.load(Ordering::Relaxed), 1);
        }

        // Outside area load (RefreshDisplay lazy populate) -> forwarded!
        unsafe { load_icons_dispatch(0x1000, 2, 3, &rr, Some(mock_load_icons_orig)) };
        assert_eq!(ICON_ORIG_CALLS.load(Ordering::Relaxed), 2);

        // Invalid/OOB coordinates or null pointers rejected safely.
        unsafe { load_icons_dispatch(0, 2, 3, &rr, Some(mock_load_icons_orig)) };
        unsafe { load_icons_dispatch(0x1000, -1, 3, &rr, Some(mock_load_icons_orig)) };
        unsafe { load_icons_dispatch(0x1000, 32, 3, &rr, Some(mock_load_icons_orig)) };
        unsafe { load_icons_dispatch(0x1000, 2, 3, core::ptr::null(), Some(mock_load_icons_orig)) };
        assert_eq!(ICON_ORIG_CALLS.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn iterative_aabb_raw_dispatches_denied_leaves_and_denied_only_meshes() {
        let off = WalkMeshOffsets::linux_8193_37();
        let d_verts: [f32; 9] = [0.0, 0.0, 6.0, 10.0, 0.0, 6.0, 0.0, 10.0, 6.0];
        let d_tris: [i32; 3] = [0, 1, 2];
        let d_mats: [i32; 1] = [5];

        // Mesh with ZERO walkable triangles and 1 denied wall triangle.
        let mut mesh = MockMeshMem::new();
        mesh.write(off.num_denied_verts, 3i32);
        mesh.write(off.denied_verts, d_verts.as_ptr().expose_provenance());
        mesh.write(off.num_denied_tris, 1i32);
        mesh.write(off.denied_tris, d_tris.as_ptr().expose_provenance());
        mesh.write(off.denied_tri_materials, d_mats.as_ptr().expose_provenance());

        let denied_leaf = MockAabbNode {
            bmin: Vec3 { x: 0.0, y: 0.0, z: 6.0 },
            bmax: Vec3 { x: 10.0, y: 10.0, z: 6.0 },
            leaf_face: 0,
            leaf_list: 1,
            split_bits: 0,
            _pad: 0,
            left: 0,
            right: 0,
        };
        let start = Vec3 { x: 1.0, y: 1.0, z: 10.0 };
        let mut end = Vec3 { x: 1.0, y: 1.0, z: 0.0 };
        let hits = unsafe {
            check_aabb_node_one_way_raw(
                mesh.as_isize(),
                0,
                (&raw const denied_leaf).expose_provenance() as isize,
                &start,
                &mut end,
                1u32 << 5,
                &off,
            )
        };
        assert_eq!(hits, Some(1));
        assert!((end.z - 6.0).abs() < 1e-5);

        // Material bit not in los_mask -> 0 hits and end unchanged.
        let mut end_unmasked = Vec3 { x: 1.0, y: 1.0, z: 0.0 };
        let hits_unmasked = unsafe {
            check_aabb_node_one_way_raw(
                mesh.as_isize(),
                0,
                (&raw const denied_leaf).expose_provenance() as isize,
                &start,
                &mut end_unmasked,
                1u32 << 4,
                &off,
            )
        };
        assert_eq!(hits_unmasked, Some(0));
        assert_eq!(end_unmasked.z, 0.0);
    }

    static FIND_TRAMP_CALLS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn mock_find_tri_tramp(
        _mesh: isize,
        _level: i32,
        _depth: i32,
        _x: f32,
        _y: f32,
        _hint: i32,
    ) -> i32 {
        FIND_TRAMP_CALLS.fetch_add(1, Ordering::Relaxed);
        assert!(WALK_CACHE.try_lock().is_some());
        77
    }

    #[test]
    fn grid_build_failure_and_non_canonical_find_triangle_fall_back_to_orig() {
        let _tguard = TEST_LOCK.lock();
        clear_all_caches();
        *ACTIVE_OFFSETS.lock() = Some(WalkMeshOffsets::linux_8193_37());
        OFFSETS_READY.store(true, Ordering::Release);
        let off = WalkMeshOffsets::linux_8193_37();

        // Mesh with non-null tris_ptr but invalid count (> MAX_TRIS) -> build_grid returns None -> falls back to orig.
        let dummy_tris: [i32; 3] = [0, 1, 2];
        let mut bad_mesh = MockMeshMem::new();
        bad_mesh.write(off.num_verts, 3i32);
        bad_mesh.write(off.num_tris, (MAX_TRIS + 1) as i32);
        bad_mesh.write(off.tris, dummy_tris.as_ptr().expose_provenance());

        TRAMP_CALLS.store(0, Ordering::Relaxed);
        TRAMP_LOCK_FREE_OK.store(false, Ordering::Release);
        let p = Vec3 { x: 1.0, y: 1.0, z: 0.0 };
        let h = unsafe {
            compute_height_dispatch(
                bad_mesh.as_isize(),
                VectorArg::of(&p),
                Some(mock_compute_height_tramp),
            )
        };
        assert_eq!(h, 42.0);
        assert_eq!(TRAMP_CALLS.load(Ordering::Relaxed), 1);
        assert!(TRAMP_LOCK_FREE_OK.load(Ordering::Acquire));

        FIND_TRAMP_CALLS.store(0, Ordering::Relaxed);
        let f1 = unsafe {
            find_triangle_dispatch(bad_mesh.as_isize(), 0, 0, 1.0, 1.0, -1, Some(mock_find_tri_tramp))
        };
        assert_eq!(f1, 77);
        // Non-canonical level/depth/hint also fall back with lock released.
        let f2 = unsafe {
            find_triangle_dispatch(bad_mesh.as_isize(), 1, 0, 1.0, 1.0, -1, Some(mock_find_tri_tramp))
        };
        assert_eq!(f2, 77);
        let f3 = unsafe {
            find_triangle_dispatch(bad_mesh.as_isize(), 0, 0, 1.0, 1.0, 3, Some(mock_find_tri_tramp))
        };
        assert_eq!(f3, 77);
        assert_eq!(FIND_TRAMP_CALLS.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn border_cache_stores_resolves_orientations_and_evicts() {
        let _tguard = TEST_LOCK.lock();
        clear_all_caches();
        let mut tbl = BorderTableIndex::with_row_capacity(4);
        tbl.insert_row(0, b"Grass", b"Cliff", b"Plain", b"ttr01_e01_01", 2);
        border_cache_put(b"TTR01", tbl);

        // Direct on West -> orientation 0.
        let r1 = border_cache_lookup(b"ttr01", b"GRASS", b"cliff", b"PLAIN", STRIP_WEST).unwrap();
        assert_eq!(r1.orientation, 0);
        assert_eq!(r1.swapped, 0);
        assert_eq!(r1.height, 2);
        assert_eq!(r1.model_bytes(), b"ttr01_e01_01");

        // Swapped on North -> orientation 3.
        let r2 = border_cache_lookup(b"ttr01", b"cliff", b"grass", b"plain", STRIP_NORTH).unwrap();
        assert_eq!(r2.orientation, 3);
        assert_eq!(r2.swapped, 1);

        assert!(border_cache_evict(b"TTR01"));
        assert!(border_cache_lookup(b"ttr01", b"grass", b"cliff", b"plain", STRIP_WEST).is_none());
    }

    struct AreaWalkTestGuard {
        bool_knobs: Vec<u16>,
    }

    impl AreaWalkTestGuard {
        fn new() -> Self {
            clear_all_caches();
            IN_AREA_LOAD.store(0, Ordering::Release);
            IN_REFRESH_DISPLAY.store(0, Ordering::Release);
            GET_LOS_MATERIALS_FN.store(core::ptr::null_mut(), Ordering::Release);
            CHECK_AABB_SLOT.store(core::ptr::null_mut(), Ordering::Release);
            *ACTIVE_OFFSETS.lock() = Some(WalkMeshOffsets::linux_8193_37());
            OFFSETS_READY.store(true, Ordering::Release);
            Self {
                bool_knobs: Vec::new(),
            }
        }

        fn bind_bool_knob(&mut self, key: &[u8], val: bool) -> u16 {
            let slot = crate::runtime::knobs::bind_bool(key, val, true).expect("bind bool knob");
            self.bool_knobs.push(slot);
            slot
        }
    }

    impl Drop for AreaWalkTestGuard {
        fn drop(&mut self) {
            for &slot in &self.bool_knobs {
                let _ = crate::runtime::knobs::set_live(slot, cx_core::framework::knob_store::encode_bool(true));
            }
            K_WALKMESH_GRID.clear_cache();
            K_AABB_ITERATIVE.clear_cache();
            K_DEFER_MAP_ICONS.clear_cache();
            K_BORDER_INDEX.clear_cache();
            IN_AREA_LOAD.store(0, Ordering::Release);
            IN_REFRESH_DISPLAY.store(0, Ordering::Release);
            GET_LOS_MATERIALS_FN.store(core::ptr::null_mut(), Ordering::Release);
            CHECK_AABB_SLOT.store(core::ptr::null_mut(), Ordering::Release);
            clear_all_caches();
        }
    }

    #[test]
    fn corrupt_negative_counts_and_nan_verts_fall_back_to_orig() {
        let _tguard = TEST_LOCK.lock();
        let _guard = AreaWalkTestGuard::new();
        let off = WalkMeshOffsets::linux_8193_37();

        let valid_verts: [f32; 9] = [0.0, 0.0, 2.0, 5.0, 0.0, 2.0, 0.0, 5.0, 2.0];
        let valid_tris: [i32; 3] = [0, 1, 2];
        let valid_normals: [f32; 3] = [0.0, 0.0, 1.0];
        let valid_dists: [f32; 1] = [-2.0];

        let p = Vec3 { x: 1.0, y: 1.0, z: 0.0 };
        TRAMP_CALLS.store(0, Ordering::Relaxed);
        FIND_TRAMP_CALLS.store(0, Ordering::Relaxed);

        // 1. Corrupt negative triangle count (`num_tris = -1`) -> falls back to `orig` (NOT empty grid!).
        let mut neg_tris = MockMeshMem::new();
        neg_tris.write(off.num_verts, 3i32);
        neg_tris.write(off.verts, valid_verts.as_ptr().expose_provenance());
        neg_tris.write(off.num_tris, -1i32);
        neg_tris.write(off.tris, valid_tris.as_ptr().expose_provenance());
        neg_tris.write(off.tri_normals, valid_normals.as_ptr().expose_provenance());
        neg_tris.write(off.tri_distances, valid_dists.as_ptr().expose_provenance());
        assert_eq!(
            unsafe {
                compute_height_dispatch(
                    neg_tris.as_isize(),
                    VectorArg::of(&p),
                    Some(mock_compute_height_tramp),
                )
            },
            42.0
        );
        assert_eq!(TRAMP_CALLS.load(Ordering::Relaxed), 1);

        // 2. Corrupt negative vertex count (`num_verts = -5`) -> falls back to `orig`.
        let mut neg_verts = MockMeshMem::new();
        neg_verts.write(off.num_verts, -5i32);
        neg_verts.write(off.verts, valid_verts.as_ptr().expose_provenance());
        neg_verts.write(off.num_tris, 0i32);
        neg_verts.write(off.tris, valid_tris.as_ptr().expose_provenance());
        assert_eq!(
            unsafe {
                compute_height_dispatch(
                    neg_verts.as_isize(),
                    VectorArg::of(&p),
                    Some(mock_compute_height_tramp),
                )
            },
            42.0
        );
        assert_eq!(TRAMP_CALLS.load(Ordering::Relaxed), 2);

        // 3. Out-of-range triangle vertex index (`[0, 1, 9]` with `num_verts = 3`) -> falls back to `orig`.
        let oob_tris: [i32; 3] = [0, 1, 9];
        let mut oob_mesh = MockMeshMem::new();
        oob_mesh.write(off.num_verts, 3i32);
        oob_mesh.write(off.verts, valid_verts.as_ptr().expose_provenance());
        oob_mesh.write(off.num_tris, 1i32);
        oob_mesh.write(off.tris, oob_tris.as_ptr().expose_provenance());
        oob_mesh.write(off.tri_normals, valid_normals.as_ptr().expose_provenance());
        oob_mesh.write(off.tri_distances, valid_dists.as_ptr().expose_provenance());
        assert_eq!(
            unsafe {
                compute_height_dispatch(
                    oob_mesh.as_isize(),
                    VectorArg::of(&p),
                    Some(mock_compute_height_tramp),
                )
            },
            42.0
        );
        assert_eq!(TRAMP_CALLS.load(Ordering::Relaxed), 3);

        // 4. `NaN` vertex coordinate -> falls back to `orig`.
        let nan_verts: [f32; 9] = [f32::NAN, 0.0, 2.0, 5.0, 0.0, 2.0, 0.0, 5.0, 2.0];
        let mut nan_mesh = MockMeshMem::new();
        nan_mesh.write(off.num_verts, 3i32);
        nan_mesh.write(off.verts, nan_verts.as_ptr().expose_provenance());
        nan_mesh.write(off.num_tris, 1i32);
        nan_mesh.write(off.tris, valid_tris.as_ptr().expose_provenance());
        nan_mesh.write(off.tri_normals, valid_normals.as_ptr().expose_provenance());
        nan_mesh.write(off.tri_distances, valid_dists.as_ptr().expose_provenance());
        assert_eq!(
            unsafe {
                compute_height_dispatch(
                    nan_mesh.as_isize(),
                    VectorArg::of(&p),
                    Some(mock_compute_height_tramp),
                )
            },
            42.0
        );
        assert_eq!(TRAMP_CALLS.load(Ordering::Relaxed), 4);

        // 5. Valid mesh + `NaN` query coordinates -> clean fallback to `orig`.
        let mut ok_mesh = MockMeshMem::new();
        ok_mesh.write(off.num_verts, 3i32);
        ok_mesh.write(off.verts, valid_verts.as_ptr().expose_provenance());
        ok_mesh.write(off.num_tris, 1i32);
        ok_mesh.write(off.tris, valid_tris.as_ptr().expose_provenance());
        ok_mesh.write(off.tri_normals, valid_normals.as_ptr().expose_provenance());
        ok_mesh.write(off.tri_distances, valid_dists.as_ptr().expose_provenance());

        let p_nan = Vec3 { x: f32::NAN, y: 1.0, z: 0.0 };
        assert_eq!(
            unsafe {
                compute_height_dispatch(
                    ok_mesh.as_isize(),
                    VectorArg::of(&p_nan),
                    Some(mock_compute_height_tramp),
                )
            },
            42.0
        );
        assert_eq!(TRAMP_CALLS.load(Ordering::Relaxed), 5);
        assert_eq!(
            unsafe {
                find_triangle_dispatch(
                    ok_mesh.as_isize(),
                    0,
                    0,
                    f32::NAN,
                    1.0,
                    -1,
                    Some(mock_find_tri_tramp),
                )
            },
            77
        );
        assert_eq!(FIND_TRAMP_CALLS.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn aabb_deep_tree_misaligned_child_and_oob_leaf_face() {
        let off = WalkMeshOffsets::linux_8193_37();
        let verts: [f32; 9] = [0.0, 0.0, 3.0, 10.0, 0.0, 3.0, 0.0, 10.0, 3.0];
        let tris: [i32; 3] = [0, 1, 2];
        let mats: [i32; 1] = [1];

        let mut mesh = MockMeshMem::new();
        mesh.write(off.num_verts, 3i32);
        mesh.write(off.verts, verts.as_ptr().expose_provenance());
        mesh.write(off.num_tris, 1i32);
        mesh.write(off.tris, tris.as_ptr().expose_provenance());
        mesh.write(off.tri_materials, mats.as_ptr().expose_provenance());

        // 1. 140-node deep chain (`> MAX_AABB_STACK = 128`) with a second child pushing onto the
        //    stack at every level: saturates the stack without overflow or panic.
        const DEPTH: usize = 140;
        let sibling_leaf = MockAabbNode {
            bmin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            bmax: Vec3 { x: 10.0, y: 10.0, z: 10.0 },
            leaf_face: 99, // OOB leaf_face (>= nt == 1): safely skipped
            leaf_list: 0,
            split_bits: 0,
            _pad: 0,
            left: 0,
            right: 0,
        };
        let sibling_addr = (&raw const sibling_leaf).expose_provenance();

        let mut chain: Vec<MockAabbNode> = Vec::with_capacity(DEPTH);
        for _ in 0..DEPTH {
            chain.push(MockAabbNode {
                bmin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                bmax: Vec3 { x: 10.0, y: 10.0, z: 10.0 },
                leaf_face: -1,
                leaf_list: 0,
                split_bits: 1,
                _pad: 0,
                left: 0,
                right: 0,
            });
        }
        let stride = core::mem::size_of::<MockAabbNode>();
        let chain_ptr = chain.as_mut_ptr();
        let chain_base = chain_ptr.expose_provenance();
        for i in 0..(DEPTH - 1) {
            unsafe {
                let node = chain_ptr.add(i);
                (*node).left = chain_base + (i + 1) * stride;
                (*node).right = sibling_addr;
            }
        }
        unsafe {
            let tail = chain_ptr.add(DEPTH - 1);
            (*tail).leaf_face = 0;
            (*tail).left = 0;
            (*tail).right = 0;
        }

        let start = Vec3 { x: 1.0, y: 1.0, z: 9.0 };
        let mut end = Vec3 { x: 1.0, y: 1.0, z: 0.0 };
        let deep_hits = unsafe {
            check_aabb_node_one_way_raw(
                mesh.as_isize(),
                1,
                chain_base as isize,
                &start,
                &mut end,
                1u32 << 1,
                &off,
            )
        };
        // The stack fills before the leaf: the walk reports incomplete and leaves `end` alone.
        assert_eq!(deep_hits, None);
        assert_eq!(end.z, 0.0);

        // 2. Misaligned child pointer + OOB leaf_face are skipped without dereferencing bad memory.
        #[repr(align(8))]
        struct AlignedPad([u8; 64]);
        let pad = AlignedPad([0u8; 64]);
        let misaligned_child = pad.0.as_ptr().expose_provenance() + 1;
        let bad_root = MockAabbNode {
            bmin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            bmax: Vec3 { x: 10.0, y: 10.0, z: 10.0 },
            leaf_face: -1,
            leaf_list: 0,
            split_bits: 1,
            _pad: 0,
            left: misaligned_child,
            right: sibling_addr,
        };
        let mut end_bad = Vec3 { x: 1.0, y: 1.0, z: 0.0 };
        assert_eq!(
            unsafe {
                check_aabb_node_one_way_raw(
                    mesh.as_isize(),
                    1,
                    (&raw const bad_root).expose_provenance() as isize,
                    &start,
                    &mut end_bad,
                    1u32 << 1,
                    &off,
                )
            },
            Some(0)
        );
        assert_eq!(end_bad.z, 0.0);

        // 3. `NaN` ray start or end returns 0 without mutating `end`.
        let nan_start = Vec3 { x: f32::NAN, y: 1.0, z: 9.0 };
        let mut end_nan = Vec3 { x: 1.0, y: 1.0, z: 0.0 };
        assert_eq!(
            unsafe {
                check_aabb_node_one_way_raw(
                    mesh.as_isize(),
                    1,
                    chain_base as isize,
                    &nan_start,
                    &mut end_nan,
                    1u32 << 1,
                    &off,
                )
            },
            Some(0)
        );
        assert_eq!(end_nan.z, 0.0);
    }

    #[test]
    fn walkmesh_and_border_lru_eviction_and_aba_reuse() {
        let _tguard = TEST_LOCK.lock();
        let _guard = AreaWalkTestGuard::new();
        let off = WalkMeshOffsets::linux_8193_37();

        let verts: [f32; 9] = [0.0, 0.0, 2.5, 4.0, 0.0, 2.5, 0.0, 4.0, 2.5];
        let tris: [i32; 3] = [0, 1, 2];
        let normals: [f32; 3] = [0.0, 0.0, 1.0];
        let dists: [f32; 1] = [-2.5];

        // 1. Walkmesh cache LRU eviction across `MAX_CACHED_MESHES + EXTRA_MESHES` distinct meshes.
        const EXTRA_MESHES: usize = if MAX_CACHED_MESHES > 8 { 8 } else { MAX_CACHED_MESHES / 2 };
        const TOTAL_MESHES: usize = MAX_CACHED_MESHES + EXTRA_MESHES;
        let mut meshes: Vec<MockMeshMem> = Vec::with_capacity(TOTAL_MESHES);
        for _ in 0..TOTAL_MESHES {
            let mut m = MockMeshMem::new();
            m.write(off.num_verts, 3i32);
            m.write(off.verts, verts.as_ptr().expose_provenance());
            m.write(off.num_tris, 1i32);
            m.write(off.tris, tris.as_ptr().expose_provenance());
            m.write(off.tri_normals, normals.as_ptr().expose_provenance());
            m.write(off.tri_distances, dists.as_ptr().expose_provenance());
            meshes.push(m);
        }

        let p = Vec3 { x: 1.0, y: 1.0, z: 0.0 };
        let evict_before = stats().grid_evictions;
        for m in meshes.iter().take(MAX_CACHED_MESHES) {
            let h = unsafe { compute_height_dispatch(m.as_isize(), VectorArg::of(&p), None) };
            assert!((h - 2.5).abs() < 1e-5);
        }
        // Refresh mesh 0 so mesh 1 becomes the oldest LRU victim.
        let _ = unsafe { compute_height_dispatch(meshes[0].as_isize(), VectorArg::of(&p), None) };
        for m in meshes.iter().skip(MAX_CACHED_MESHES) {
            let h = unsafe { compute_height_dispatch(m.as_isize(), VectorArg::of(&p), None) };
            assert!((h - 2.5).abs() < 1e-5);
        }
        assert_eq!(WALK_CACHE.lock().entries.len(), MAX_CACHED_MESHES);
        assert!(stats().grid_evictions >= evict_before + EXTRA_MESHES as u64);

        // Mesh 0 must still hit (no rebuild); mesh 1 was evicted (triggers rebuild).
        let builds_before = stats().grid_builds;
        let _ = unsafe { compute_height_dispatch(meshes[0].as_isize(), VectorArg::of(&p), None) };
        assert_eq!(stats().grid_builds, builds_before);
        let _ = unsafe { compute_height_dispatch(meshes[1].as_isize(), VectorArg::of(&p), None) };
        assert_eq!(stats().grid_builds, builds_before + 1);

        // 2. ABA reuse: swap mesh 0's plane distance buffer at the exact same mesh pointer.
        let dists_v2: [f32; 1] = [-7.25];
        meshes[0].write(off.tri_distances, dists_v2.as_ptr().expose_provenance());
        let builds_before_aba = stats().grid_builds;
        let h_aba = unsafe { compute_height_dispatch(meshes[0].as_isize(), VectorArg::of(&p), None) };
        assert!((h_aba - 7.25).abs() < 1e-5);
        assert_eq!(stats().grid_builds, builds_before_aba + 1);

        // 3. Border table cache LRU eviction across `MAX_CACHED_BORDER_TABLES + 4` (36) tilesets.
        let make_ts = |i: usize| -> [u8; 4] {
            [b't', b's', b'0' + ((i / 10) % 10) as u8, b'0' + (i % 10) as u8]
        };
        for i in 0..MAX_CACHED_BORDER_TABLES {
            let mut tbl = BorderTableIndex::with_row_capacity(2);
            tbl.insert_row(i as u32, b"Grass", b"Rock", b"Plain", b"mdl_ok", i as i32);
            border_cache_put(&make_ts(i), tbl);
        }
        // Touch `ts00` so `ts01` is oldest.
        assert_eq!(
            border_cache_lookup(&make_ts(0), b"Grass", b"Rock", b"Plain", STRIP_WEST)
                .expect("ts00 hit")
                .height,
            0
        );
        for i in MAX_CACHED_BORDER_TABLES..(MAX_CACHED_BORDER_TABLES + 4) {
            let mut tbl = BorderTableIndex::with_row_capacity(2);
            tbl.insert_row(i as u32, b"Grass", b"Rock", b"Plain", b"mdl_ok", i as i32);
            border_cache_put(&make_ts(i), tbl);
        }
        assert!(border_cache_lookup(&make_ts(0), b"Grass", b"Rock", b"Plain", STRIP_WEST).is_some());
        assert!(border_cache_lookup(&make_ts(1), b"Grass", b"Rock", b"Plain", STRIP_WEST).is_none());
        assert_eq!(
            border_cache_lookup(
                &make_ts(MAX_CACHED_BORDER_TABLES + 3),
                b"Grass",
                b"Rock",
                b"Plain",
                STRIP_WEST,
            )
            .expect("newest hit")
            .height,
            (MAX_CACHED_BORDER_TABLES + 3) as i32
        );
    }

    static AABB_ORIG_CALLS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn mock_get_los_materials() -> u64 {
        1u64 << 2
    }

    unsafe extern "C" fn mock_aabb_orig(
        _mesh: isize,
        _dir_mask: i32,
        _node: isize,
        _start: *const Vec3,
        _end: *mut Vec3,
    ) -> i32 {
        AABB_ORIG_CALLS.fetch_add(1, Ordering::Relaxed);
        19
    }

    #[test]
    fn perf_area_walk_live_knob_toggles() {
        let _tguard = TEST_LOCK.lock();
        let mut guard = AreaWalkTestGuard::new();
        let k_walk = guard.bind_bool_knob(b"perf.walkmesh_grid", true);
        let k_aabb = guard.bind_bool_knob(b"perf.aabb_iterative", true);
        let k_icons = guard.bind_bool_knob(b"perf.defer_map_icons", true);
        K_WALKMESH_GRID.clear_cache();
        K_AABB_ITERATIVE.clear_cache();
        K_DEFER_MAP_ICONS.clear_cache();

        let off = WalkMeshOffsets::linux_8193_37();
        let verts: [f32; 9] = [0.0, 0.0, 4.0, 10.0, 0.0, 4.0, 0.0, 10.0, 4.0];
        let tris: [i32; 3] = [0, 1, 2];
        let normals: [f32; 3] = [0.0, 0.0, 1.0];
        let dists: [f32; 1] = [-4.0];
        let mats: [i32; 1] = [2];

        let mut mesh = MockMeshMem::new();
        mesh.write(off.num_verts, 3i32);
        mesh.write(off.verts, verts.as_ptr().expose_provenance());
        mesh.write(off.num_tris, 1i32);
        mesh.write(off.tris, tris.as_ptr().expose_provenance());
        mesh.write(off.tri_normals, normals.as_ptr().expose_provenance());
        mesh.write(off.tri_distances, dists.as_ptr().expose_provenance());
        mesh.write(off.tri_materials, mats.as_ptr().expose_provenance());

        // 1. `perf.walkmesh_grid`: true -> false -> true.
        TRAMP_CALLS.store(0, Ordering::Relaxed);
        let p = Vec3 { x: 1.0, y: 1.0, z: 0.0 };
        let h_on = unsafe {
            compute_height_dispatch(mesh.as_isize(), VectorArg::of(&p), Some(mock_compute_height_tramp))
        };
        assert!((h_on - 4.0).abs() < 1e-5);
        assert_eq!(TRAMP_CALLS.load(Ordering::Relaxed), 0);

        assert!(crate::runtime::knobs::set_live(k_walk, cx_core::framework::knob_store::encode_bool(false)));
        let h_off = unsafe {
            compute_height_dispatch(mesh.as_isize(), VectorArg::of(&p), Some(mock_compute_height_tramp))
        };
        assert_eq!(h_off, 42.0);
        assert_eq!(TRAMP_CALLS.load(Ordering::Relaxed), 1);

        assert!(crate::runtime::knobs::set_live(k_walk, cx_core::framework::knob_store::encode_bool(true)));
        let h_on2 = unsafe {
            compute_height_dispatch(mesh.as_isize(), VectorArg::of(&p), Some(mock_compute_height_tramp))
        };
        assert!((h_on2 - 4.0).abs() < 1e-5);
        assert_eq!(TRAMP_CALLS.load(Ordering::Relaxed), 1);

        // 2. `perf.aabb_iterative`: true -> false -> true.
        AABB_ORIG_CALLS.store(0, Ordering::Relaxed);
        GET_LOS_MATERIALS_FN.store(
            (mock_get_los_materials as *const c_void).cast_mut(),
            Ordering::Release,
        );
        let mut aabb_slot: isize = (mock_aabb_orig as *const ()).expose_provenance() as isize;
        CHECK_AABB_SLOT.store((&raw mut aabb_slot).cast::<c_void>(), Ordering::Release);

        let leaf = MockAabbNode {
            bmin: Vec3 { x: 0.0, y: 0.0, z: 4.0 },
            bmax: Vec3 { x: 10.0, y: 10.0, z: 4.0 },
            leaf_face: 0,
            leaf_list: 0,
            split_bits: 0,
            _pad: 0,
            left: 0,
            right: 0,
        };
        let start = Vec3 { x: 1.0, y: 1.0, z: 9.0 };
        let mut end = Vec3 { x: 1.0, y: 1.0, z: 0.0 };
        let leaf_addr = (&raw const leaf).expose_provenance() as isize;
        assert_eq!(
            unsafe { hook_check_aabb_one_way(mesh.as_isize(), 1, leaf_addr, &start, &mut end) },
            1
        );
        assert_eq!(AABB_ORIG_CALLS.load(Ordering::Relaxed), 0);

        assert!(crate::runtime::knobs::set_live(k_aabb, cx_core::framework::knob_store::encode_bool(false)));
        let mut end_off = Vec3 { x: 1.0, y: 1.0, z: 0.0 };
        assert_eq!(
            unsafe { hook_check_aabb_one_way(mesh.as_isize(), 1, leaf_addr, &start, &mut end_off) },
            19
        );
        assert_eq!(AABB_ORIG_CALLS.load(Ordering::Relaxed), 1);

        assert!(crate::runtime::knobs::set_live(k_aabb, cx_core::framework::knob_store::encode_bool(true)));
        let mut end_on2 = Vec3 { x: 1.0, y: 1.0, z: 0.0 };
        assert_eq!(
            unsafe { hook_check_aabb_one_way(mesh.as_isize(), 1, leaf_addr, &start, &mut end_on2) },
            1
        );
        assert_eq!(AABB_ORIG_CALLS.load(Ordering::Relaxed), 1);

        // 3. `perf.defer_map_icons = false` MUST forward OOB coords and in-LoadArea calls
        //    100% transparently to `orig`!
        ICON_ORIG_CALLS.store(0, Ordering::Relaxed);
        let rr = ResRef::of_bytes(b"ttr01_a01_01", true);
        assert!(crate::runtime::knobs::set_live(k_icons, cx_core::framework::knob_store::encode_bool(false)));
        {
            let _lg = AreaLoadGuard::enter();
            unsafe { load_icons_dispatch(0x1000, -1, 3, &rr, Some(mock_load_icons_orig)) };
            unsafe { load_icons_dispatch(0x1000, 40, 3, &rr, Some(mock_load_icons_orig)) };
            unsafe { load_icons_dispatch(0x1000, 2, 3, &rr, Some(mock_load_icons_orig)) };
        }
        assert_eq!(ICON_ORIG_CALLS.load(Ordering::Relaxed), 3);

        // Re-enabling `perf.defer_map_icons = true` restores deferral + OOB filtering.
        assert!(crate::runtime::knobs::set_live(k_icons, cx_core::framework::knob_store::encode_bool(true)));
        {
            let _lg = AreaLoadGuard::enter();
            unsafe { load_icons_dispatch(0x1000, 2, 3, &rr, Some(mock_load_icons_orig)) };
            unsafe { load_icons_dispatch(0x1000, -1, 3, &rr, Some(mock_load_icons_orig)) };
        }
        assert_eq!(ICON_ORIG_CALLS.load(Ordering::Relaxed), 3);
    }

    fn test_fp(tris_ptr: usize) -> MeshFingerprint {
        MeshFingerprint {
            num_verts: 3,
            verts_ptr: 0,
            num_tris: 1,
            tris_ptr,
            normals_ptr: 0,
            dists_ptr: 0,
            num_denied_verts: 0,
            denied_verts_ptr: 0,
            num_denied_tris: 0,
            denied_tris_ptr: 0,
            denied_normals_ptr: 0,
            denied_dists_ptr: 0,
        }
    }

    fn one_tri_grid() -> TileWalkGrid {
        let verts: [f32; 9] = [0.0, 0.0, 1.0, 4.0, 0.0, 1.0, 0.0, 4.0, 1.0];
        let layer = TriGrid2D::build_from_arrays(&verts, &[0, 1, 2], &[0.0, 0.0, 1.0], &[-1.0])
            .expect("one triangle grid");
        TileWalkGrid::new(layer, TriGrid2D::empty())
    }

    #[test]
    fn failed_grid_build_is_remembered_until_the_mesh_is_evicted() {
        let _tguard = TEST_LOCK.lock();
        let _guard = AreaWalkTestGuard::new();
        let off = WalkMeshOffsets::linux_8193_37();

        // NaN vertex: the grid build fails.
        let mut verts: [f32; 9] = [f32::NAN, 0.0, 2.0, 5.0, 0.0, 2.0, 0.0, 5.0, 2.0];
        let verts_ptr = verts.as_mut_ptr();
        let tris: [i32; 3] = [0, 1, 2];
        let normals: [f32; 3] = [0.0, 0.0, 1.0];
        let dists: [f32; 1] = [-2.0];
        let mut mem = MockMeshMem::new();
        mem.write(off.num_verts, 3i32);
        mem.write(off.verts, verts_ptr.expose_provenance());
        mem.write(off.num_tris, 1i32);
        mem.write(off.tris, tris.as_ptr().expose_provenance());
        mem.write(off.tri_normals, normals.as_ptr().expose_provenance());
        mem.write(off.tri_distances, dists.as_ptr().expose_provenance());
        let mesh = mem.as_isize();

        TRAMP_CALLS.store(0, Ordering::Relaxed);
        FIND_TRAMP_CALLS.store(0, Ordering::Relaxed);
        let p = Vec3 { x: 1.0, y: 1.0, z: 0.0 };
        let h = unsafe {
            compute_height_dispatch(mesh, VectorArg::of(&p), Some(mock_compute_height_tramp))
        };
        assert_eq!(h, 42.0);
        assert_eq!(TRAMP_CALLS.load(Ordering::Relaxed), 1);
        let fp = unsafe { read_mesh_fingerprint(mesh, &off) }.expect("fingerprint");
        assert!(matches!(WALK_CACHE.lock().lookup(mesh, &fp), GridQuery::KnownBad));

        // Repair the vertex in place (same pointers, same fingerprint). A rebuild would now
        // succeed, so answers from the original prove the build is not attempted again.
        unsafe { verts_ptr.write(0.0) };
        let builds_before = stats().grid_builds;
        let h2 = unsafe {
            compute_height_dispatch(mesh, VectorArg::of(&p), Some(mock_compute_height_tramp))
        };
        assert_eq!(h2, 42.0);
        assert_eq!(TRAMP_CALLS.load(Ordering::Relaxed), 2);
        let t2 = unsafe {
            find_triangle_dispatch(mesh, 0, 0, 1.0, 1.0, -1, Some(mock_find_tri_tramp))
        };
        assert_eq!(t2, 77);
        assert_eq!(FIND_TRAMP_CALLS.load(Ordering::Relaxed), 1);
        assert_eq!(stats().grid_builds, builds_before);

        // The LoadWalkMesh hook forgets the failure; the next query builds the grid.
        unsafe { hook_load_walk_mesh(mesh) };
        assert!(matches!(WALK_CACHE.lock().lookup(mesh, &fp), GridQuery::Miss));
        let h3 = unsafe {
            compute_height_dispatch(mesh, VectorArg::of(&p), Some(mock_compute_height_tramp))
        };
        assert!((h3 - 2.0).abs() < 1e-5);
        assert_eq!(TRAMP_CALLS.load(Ordering::Relaxed), 2);
        assert_eq!(stats().grid_builds, builds_before + 1);

        // Same for a failure recorded by FindTriangle and cleared by the destructor hook.
        unsafe { hook_walk_mesh_dtor(mesh) };
        unsafe { verts_ptr.write(f32::NAN) };
        let t3 = unsafe {
            find_triangle_dispatch(mesh, 0, 0, 1.0, 1.0, -1, Some(mock_find_tri_tramp))
        };
        assert_eq!(t3, 77);
        assert!(matches!(WALK_CACHE.lock().lookup(mesh, &fp), GridQuery::KnownBad));
        unsafe { hook_walk_mesh_dtor(mesh) };
        assert!(matches!(WALK_CACHE.lock().lookup(mesh, &fp), GridQuery::Miss));
    }

    /// More than 4096 triangles that each cover the whole tile overflow `MAX_CELL_REFS`.
    #[cfg(not(miri))]
    #[test]
    fn csr_overflow_mesh_is_scanned_once_then_served_by_the_original() {
        let _tguard = TEST_LOCK.lock();
        let _guard = AreaWalkTestGuard::new();
        let off = WalkMeshOffsets::linux_8193_37();

        const N: usize = 4097;
        let verts: [f32; 9] = [0.0, 0.0, 0.0, 20.0, 0.0, 0.0, 0.0, 20.0, 0.0];
        let tris: Vec<i32> = (0..N).flat_map(|_| [0, 1, 2]).collect();
        let normals: Vec<f32> = (0..N).flat_map(|_| [0.0, 0.0, 1.0]).collect();
        let dists: Vec<f32> = alloc::vec![0.0; N];
        let mut mem = MockMeshMem::new();
        mem.write(off.num_verts, 3i32);
        mem.write(off.verts, verts.as_ptr().expose_provenance());
        mem.write(off.num_tris, N as i32);
        mem.write(off.tris, tris.as_ptr().expose_provenance());
        mem.write(off.tri_normals, normals.as_ptr().expose_provenance());
        mem.write(off.tri_distances, dists.as_ptr().expose_provenance());
        let mesh = mem.as_isize();
        let fp = unsafe { read_mesh_fingerprint(mesh, &off) }.expect("fingerprint");
        assert!(unsafe { build_grid_from_fingerprint(&fp) }.is_none());

        TRAMP_CALLS.store(0, Ordering::Relaxed);
        let p = Vec3 { x: 1.0, y: 1.0, z: 0.0 };
        for _ in 0..3 {
            let h = unsafe {
                compute_height_dispatch(mesh, VectorArg::of(&p), Some(mock_compute_height_tramp))
            };
            assert_eq!(h, 42.0);
        }
        assert_eq!(TRAMP_CALLS.load(Ordering::Relaxed), 3);
        assert!(matches!(WALK_CACHE.lock().lookup(mesh, &fp), GridQuery::KnownBad));
    }

    #[test]
    fn failed_build_list_is_bounded_and_keyed_by_fingerprint() {
        let mut cache = WalkMeshCache::with_budget(MAX_CACHED_WALK_BYTES);
        let total = MAX_FAILED_MESHES + 3;
        for i in 0..total {
            cache.note_failed(0x1000 + (i as isize) * 8, test_fp(0x10));
        }
        assert_eq!(cache.failed.len(), MAX_FAILED_MESHES);
        // Newest is remembered; the oldest slots were reused.
        let newest = 0x1000 + ((total - 1) as isize) * 8;
        assert!(matches!(cache.lookup(newest, &test_fp(0x10)), GridQuery::KnownBad));
        assert!(matches!(cache.lookup(0x1000, &test_fp(0x10)), GridQuery::Miss));
        // A different fingerprint for a remembered mesh is tried again.
        assert!(matches!(cache.lookup(newest, &test_fp(0x20)), GridQuery::Miss));
        // Recording the same mesh again updates in place.
        cache.note_failed(newest, test_fp(0x20));
        assert_eq!(cache.failed.len(), MAX_FAILED_MESHES);
        assert!(matches!(cache.lookup(newest, &test_fp(0x20)), GridQuery::KnownBad));
        // A successful build replaces the failure.
        cache.insert(newest, test_fp(0x30), one_tri_grid());
        assert!(matches!(cache.lookup(newest, &test_fp(0x30)), GridQuery::Hit(_)));
        assert!(!cache.failed.iter().any(|f| f.0 == newest));
        cache.clear();
        assert!(cache.failed.is_empty());
    }

    #[test]
    fn walk_cache_is_bounded_by_total_bytes_in_lru_order() {
        let _tguard = TEST_LOCK.lock();
        let per = one_tri_grid().heap_bytes();
        assert!(per > 0);
        // Room for two grids, not three.
        let mut cache = WalkMeshCache::with_budget(per * 2 + per / 2);
        cache.insert(0x100, test_fp(1), one_tri_grid());
        cache.insert(0x200, test_fp(2), one_tri_grid());
        assert_eq!(cache.bytes, per * 2);
        // Touch the first so the second is least recently used.
        assert!(matches!(cache.lookup(0x100, &test_fp(1)), GridQuery::Hit(_)));
        cache.insert(0x300, test_fp(3), one_tri_grid());
        assert_eq!(cache.entries.len(), 2);
        assert_eq!(cache.bytes, per * 2);
        assert!(matches!(cache.lookup(0x100, &test_fp(1)), GridQuery::Hit(_)));
        assert!(matches!(cache.lookup(0x200, &test_fp(2)), GridQuery::Miss));
        assert!(matches!(cache.lookup(0x300, &test_fp(3)), GridQuery::Hit(_)));

        // Replacing a mesh's grid does not double-count it.
        cache.insert(0x300, test_fp(4), one_tri_grid());
        assert_eq!(cache.entries.len(), 2);
        assert_eq!(cache.bytes, per * 2);
        assert!(cache.evict(0x300));
        assert_eq!(cache.bytes, per);
        cache.clear();
        assert_eq!(cache.bytes, 0);

        // A grid larger than the whole budget is not cached and evicts nothing it cannot replace.
        let mut tiny = WalkMeshCache::with_budget(per - 1);
        tiny.insert(0x100, test_fp(1), one_tri_grid());
        assert!(tiny.entries.is_empty());
        assert_eq!(tiny.bytes, 0);
    }

    #[test]
    fn area_load_hook_clears_walk_grids_and_build_failures() {
        let _tguard = TEST_LOCK.lock();
        let _guard = AreaWalkTestGuard::new();
        WALK_CACHE.lock().insert(0x100, test_fp(1), one_tri_grid());
        WALK_CACHE.lock().note_failed(0x200, test_fp(2));

        // A nested LoadArea leaves the cache alone.
        {
            let _outer = AreaLoadGuard::enter();
            assert_eq!(unsafe { hook_area_load_area(0x1000, 0, 0) }, 0);
            assert_eq!(WALK_CACHE.lock().entries.len(), 1);
        }
        assert_eq!(unsafe { hook_area_load_area(0x1000, 0, 0) }, 0);
        let cache = WALK_CACHE.lock();
        assert!(cache.entries.is_empty());
        assert!(cache.failed.is_empty());
        assert_eq!(cache.bytes, 0);
        drop(cache);
        assert_eq!(IN_AREA_LOAD.load(Ordering::Acquire), 0);
    }

    /// `depth` interior nodes, each with the next one as left child and `sibling` as right.
    fn build_aabb_chain(depth: usize, sibling: usize) -> Vec<MockAabbNode> {
        let mut chain: Vec<MockAabbNode> = Vec::with_capacity(depth);
        for _ in 0..depth {
            chain.push(MockAabbNode {
                bmin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                bmax: Vec3 { x: 10.0, y: 10.0, z: 10.0 },
                leaf_face: -1,
                leaf_list: 0,
                split_bits: 1,
                _pad: 0,
                left: 0,
                right: 0,
            });
        }
        let stride = core::mem::size_of::<MockAabbNode>();
        let ptr = chain.as_mut_ptr();
        let base = ptr.expose_provenance();
        for i in 0..depth {
            unsafe {
                let node = ptr.add(i);
                (*node).left = if i + 1 < depth { base + (i + 1) * stride } else { 0 };
                (*node).right = sibling;
            }
        }
        chain
    }

    #[test]
    fn aabb_walk_it_cannot_finish_goes_to_the_original_with_end_untouched() {
        let _tguard = TEST_LOCK.lock();
        let _guard = AreaWalkTestGuard::new();
        let off = WalkMeshOffsets::linux_8193_37();
        let verts: [f32; 9] = [0.0, 0.0, 4.0, 10.0, 0.0, 4.0, 0.0, 10.0, 4.0];
        let tris: [i32; 3] = [0, 1, 2];
        let mats: [i32; 1] = [2];
        let mut mesh = MockMeshMem::new();
        mesh.write(off.num_verts, 3i32);
        mesh.write(off.verts, verts.as_ptr().expose_provenance());
        mesh.write(off.num_tris, 1i32);
        mesh.write(off.tris, tris.as_ptr().expose_provenance());
        mesh.write(off.tri_materials, mats.as_ptr().expose_provenance());

        AABB_ORIG_CALLS.store(0, Ordering::Relaxed);
        GET_LOS_MATERIALS_FN.store(
            (mock_get_los_materials as *const c_void).cast_mut(),
            Ordering::Release,
        );
        let mut aabb_slot: isize = (mock_aabb_orig as *const ()).expose_provenance() as isize;
        CHECK_AABB_SLOT.store((&raw mut aabb_slot).cast::<c_void>(), Ordering::Release);

        let hit_leaf = MockAabbNode {
            bmin: Vec3 { x: 0.0, y: 0.0, z: 4.0 },
            bmax: Vec3 { x: 10.0, y: 10.0, z: 4.0 },
            leaf_face: 0,
            leaf_list: 0,
            split_bits: 0,
            _pad: 0,
            left: 0,
            right: 0,
        };
        let hit_addr = (&raw const hit_leaf).expose_provenance();
        let miss_leaf = MockAabbNode {
            bmin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            bmax: Vec3 { x: 10.0, y: 10.0, z: 10.0 },
            leaf_face: 99,
            leaf_list: 0,
            split_bits: 0,
            _pad: 0,
            left: 0,
            right: 0,
        };
        let miss_addr = (&raw const miss_leaf).expose_provenance();
        let start = Vec3 { x: 1.0, y: 1.0, z: 9.0 };

        // 1. A chain that fits the stack is answered here, without the original.
        let mut shallow = build_aabb_chain(100, miss_addr);
        let shallow_ptr = shallow.as_mut_ptr();
        unsafe { (*shallow_ptr.add(99)).left = hit_addr };
        let mut end = Vec3 { x: 1.0, y: 1.0, z: 0.0 };
        assert_eq!(
            unsafe {
                hook_check_aabb_one_way(
                    mesh.as_isize(),
                    1,
                    shallow_ptr.expose_provenance() as isize,
                    &start,
                    &mut end,
                )
            },
            1
        );
        assert!((end.z - 4.0).abs() < 1e-5);
        assert_eq!(AABB_ORIG_CALLS.load(Ordering::Relaxed), 0);

        // 2. Blocking triangle hangs off a sibling below the point where the stack is full.
        //    Dropping that sibling would report a clear line; the original must decide.
        let mut deep = build_aabb_chain(140, miss_addr);
        let deep_ptr = deep.as_mut_ptr();
        unsafe { (*deep_ptr.add(135)).right = hit_addr };
        let deep_root = deep_ptr.expose_provenance() as isize;
        let mut end_deep = Vec3 { x: 1.0, y: 1.0, z: 0.0 };
        assert_eq!(
            unsafe {
                check_aabb_node_one_way_raw(
                    mesh.as_isize(),
                    1,
                    deep_root,
                    &start,
                    &mut end_deep,
                    1u32 << 2,
                    &off,
                )
            },
            None
        );
        assert_eq!(
            unsafe { hook_check_aabb_one_way(mesh.as_isize(), 1, deep_root, &start, &mut end_deep) },
            19
        );
        assert_eq!(AABB_ORIG_CALLS.load(Ordering::Relaxed), 1);
        assert_eq!(end_deep.z, 0.0);

        // 3. Hit found first, then a cycle spends the visit budget: the partial hit is discarded.
        let mut cyclic = MockAabbNode {
            bmin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            bmax: Vec3 { x: 10.0, y: 10.0, z: 10.0 },
            leaf_face: -1,
            leaf_list: 0,
            split_bits: 1,
            _pad: 0,
            left: 0,
            right: 0,
        };
        let cyc_ptr = &raw mut cyclic;
        let cyc_addr = cyc_ptr.expose_provenance();
        unsafe { (*cyc_ptr).left = cyc_addr };
        let cyc_root = MockAabbNode {
            bmin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            bmax: Vec3 { x: 10.0, y: 10.0, z: 10.0 },
            leaf_face: -1,
            leaf_list: 0,
            split_bits: 1,
            _pad: 0,
            left: hit_addr,
            right: cyc_addr,
        };
        let mut end_cyc = Vec3 { x: 1.0, y: 1.0, z: 0.0 };
        assert_eq!(
            unsafe {
                hook_check_aabb_one_way(
                    mesh.as_isize(),
                    1,
                    (&raw const cyc_root).expose_provenance() as isize,
                    &start,
                    &mut end_cyc,
                )
            },
            19
        );
        assert_eq!(AABB_ORIG_CALLS.load(Ordering::Relaxed), 2);
        assert_eq!(end_cyc.z, 0.0);

        // 4. A populated layer beyond the accepted bounds is not treated as empty.
        let mut big = MockMeshMem::new();
        big.write(off.num_verts, 3i32);
        big.write(off.verts, verts.as_ptr().expose_provenance());
        big.write(off.num_tris, (MAX_TRIS + 1) as i32);
        big.write(off.tris, tris.as_ptr().expose_provenance());
        big.write(off.tri_materials, mats.as_ptr().expose_provenance());
        let mut end_big = Vec3 { x: 1.0, y: 1.0, z: 0.0 };
        assert_eq!(
            unsafe {
                check_aabb_node_one_way_raw(
                    big.as_isize(),
                    1,
                    hit_addr as isize,
                    &start,
                    &mut end_big,
                    1u32 << 2,
                    &off,
                )
            },
            None
        );
        assert_eq!(end_big.z, 0.0);
    }

    const WALK_OFFSET_ROWS: [(&str, &str); 22] = [
        ("CNWTileSurfaceMesh", "NumVertices"),
        ("CNWTileSurfaceMesh", "NumTriangles"),
        ("CNWTileSurfaceMesh", "Triangles"),
        ("CNWTileSurfaceMesh", "TriangleMaterials"),
        ("CNWTileSurfaceMesh", "TriangleDistances"),
        ("CNWTileSurfaceMesh", "TriangleNormals"),
        ("CNWTileSurfaceMesh", "Vertices"),
        ("CNWTileSurfaceMesh", "NumDeniedVertices"),
        ("CNWTileSurfaceMesh", "DeniedVertices"),
        ("CNWTileSurfaceMesh", "NumDeniedTriangles"),
        ("CNWTileSurfaceMesh", "DeniedTriangles"),
        ("CNWTileSurfaceMesh", "DeniedTriangleMaterials"),
        ("CNWTileSurfaceMesh", "DeniedTriangleDistances"),
        ("CNWTileSurfaceMesh", "DeniedTriangleNormals"),
        ("CNWTileSurfaceMesh", "AabbTree"),
        ("CNWTileSurfaceMeshAABBNode", "BMin"),
        ("CNWTileSurfaceMeshAABBNode", "BMax"),
        ("CNWTileSurfaceMeshAABBNode", "LeafFace"),
        ("CNWTileSurfaceMeshAABBNode", "LeafList"),
        ("CNWTileSurfaceMeshAABBNode", "SplitPlaneBits"),
        ("CNWTileSurfaceMeshAABBNode", "Left"),
        ("CNWTileSurfaceMeshAABBNode", "Right"),
    ];

    /// Build table holding the 8193.37 walkmesh rows in both OS columns, with row `skip`
    /// left out or row `dash` marked absent.
    fn walk_offsets_registry(key: &str, skip: Option<usize>, dash: Option<usize>) -> BuildRegistry {
        use alloc::string::String;
        use core::fmt::Write;
        let d = WalkMeshOffsets::linux_8193_37();
        let values: [usize; 22] = [
            d.num_verts,
            d.num_tris,
            d.tris,
            d.tri_materials,
            d.tri_distances,
            d.tri_normals,
            d.verts,
            d.num_denied_verts,
            d.denied_verts,
            d.num_denied_tris,
            d.denied_tris,
            d.denied_tri_materials,
            d.denied_tri_distances,
            d.denied_tri_normals,
            d.aabb_tree,
            d.aabb_bmin,
            d.aabb_bmax,
            d.aabb_leaf_face,
            d.aabb_leaf_list,
            d.aabb_split_bits,
            d.aabb_left,
            d.aabb_right,
        ];
        let mut tsv = String::from("name\ttest-build\nlinux\tlkey\nwindows\tWKEY\nstamp\t0x1234\n");
        for (i, (cls, field)) in WALK_OFFSET_ROWS.iter().enumerate() {
            if skip == Some(i) {
                continue;
            }
            if dash == Some(i) {
                let _ = writeln!(tsv, "offset\t{cls}\t{field}\t-\t-");
            } else {
                let v = values[i];
                let _ = writeln!(tsv, "offset\t{cls}\t{field}\t{v:#x}\t{v:#x}");
            }
        }
        let id = crate::platform::image::ImageIdentity {
            key: String::from(key),
            image_lo: 0x0040_0000,
            image_hi: 0x0400_0000,
            pe_stamp: 0x1234,
            base: 0x0040_0000,
        };
        BuildRegistry::from_sources_with_id(&[("builds/t.tsv", tsv.as_str())], id)
    }

    #[test]
    fn offsets_resolve_only_from_a_complete_build_table() {
        let key = if cfg!(target_os = "windows") { "WKEY" } else { "lkey" };

        let mut full = walk_offsets_registry(key, None, None);
        assert!(full.is_key_ok());
        assert_eq!(
            WalkMeshOffsets::resolve(&full),
            Some(WalkMeshOffsets::linux_8193_37())
        );

        // Verify TSV parsing of both an omitted row and a `-` (absent) row end-to-end.
        let missing0 = walk_offsets_registry(key, Some(0), None);
        assert!(missing0.is_key_ok());
        assert_eq!(WalkMeshOffsets::resolve(&missing0), None, "row 0 missing (tsv)");
        let dashed0 = walk_offsets_registry(key, None, Some(0));
        assert!(dashed0.is_key_ok());
        assert_eq!(WalkMeshOffsets::resolve(&dashed0), None, "row 0 dashed (tsv)");

        // Any one row missing or marked absent stands the walkmesh hooks down, AABB node
        // rows included: there is no built-in layout to fall back to. Mutate the parsed
        // table in place rather than rebuilding the full 1115-row BuildRegistry 44 times.
        let cur = full.current_index.expect("matched build");
        assert_eq!(full.builds[cur].offsets.len(), WALK_OFFSET_ROWS.len());
        for i in 0..WALK_OFFSET_ROWS.len() {
            let saved = full.builds[cur].offsets.remove(i);
            assert_eq!(WalkMeshOffsets::resolve(&full), None, "row {i} missing");
            full.builds[cur].offsets.insert(i, saved);

            let (lin, win) = (
                full.builds[cur].offsets[i].linux,
                full.builds[cur].offsets[i].windows,
            );
            full.builds[cur].offsets[i].linux = None;
            full.builds[cur].offsets[i].windows = None;
            assert_eq!(WalkMeshOffsets::resolve(&full), None, "row {i} dashed");
            full.builds[cur].offsets[i].linux = lin;
            full.builds[cur].offsets[i].windows = win;
        }
        assert_eq!(
            WalkMeshOffsets::resolve(&full),
            Some(WalkMeshOffsets::linux_8193_37())
        );

        // Unknown client build: no table row at all.
        let unknown = walk_offsets_registry("some-other-build", None, None);
        assert!(!unknown.is_key_ok());
        assert_eq!(WalkMeshOffsets::resolve(&unknown), None);
    }
}
