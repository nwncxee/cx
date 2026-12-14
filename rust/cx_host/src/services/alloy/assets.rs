//! Live pure-Rust `RustService` foundations and runtime state stores for Phase 17 Slice 1
//! (`alloy_assets`):
//! - `MaterialExtraSlotsRustService` & `ExtraSlotsStore` (`managed/Alloy/MaterialExtraSlots.cs`)
//! - `RasterReaderRustService` & `RasterReaderState` (`managed/Alloy/RasterReader.cs`)
//! - `ModelObjectLoadRustService` & `ObjBlockState` store (`managed/Alloy/ModelLoad.Objects.cs`)
//! - `ModelTileLoadRustService` & `TileBlockState` store (`managed/Alloy/ModelLoad.Tiles.cs`)

use alloc::collections::BTreeMap;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, Ordering};

use cx_core::alloy::assets::{
    MTR_EXTRA_COUNT, MTR_EXTRA_FIRST, MTR_NAME_BUF, MTR_NAME_MAX, ObjBlockState, TileBlockState,
    mtr_parse_extra_texture_line, mtr_slot_mask_add, obj_block_reset, obj_stand_down,
    obj_track_step, tile_block_reset, tile_stand_down, tile_track_step,
};

use crate::engine::engine_gen::SymId;
use crate::runtime::service::{HostContext, RustService};
use crate::services::{require_classes, require_syms};
use crate::platform::sync::{LazyGlobal, SpinMutex};

// ===========================================================================
// 1. MaterialExtraSlots Runtime Store & RustService
// ===========================================================================

/// Per-`SharedMaterial*` extra texture slot names (`texture11..texture14`) and loaded handles.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ExtraSlotEntry {
    pub names: [[u8; MTR_NAME_BUF]; MTR_EXTRA_COUNT as usize],
    pub tex: [usize; MTR_EXTRA_COUNT as usize],
    pub slot_mask: u64,
}

impl Default for ExtraSlotEntry {
    fn default() -> Self {
        Self {
            names: [[0u8; MTR_NAME_BUF]; MTR_EXTRA_COUNT as usize],
            tex: [0usize; MTR_EXTRA_COUNT as usize],
            slot_mask: 0,
        }
    }
}

/// Pure-Rust lock-protected side table keyed by `SharedMaterial*` address.
#[derive(Default)]
pub struct ExtraSlotsStore {
    entries: BTreeMap<usize, ExtraSlotEntry>,
}

impl ExtraSlotsStore {
    pub const fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
        }
    }

    /// Parse one `.mtr` line and record its extra texture resref for `shared`.
    /// Rejects `shared == 0` (fixes C# `MaterialExtraSlots.Note` null-key leak).
    pub fn note_line(&mut self, shared: usize, line: &[u8]) -> bool {
        if shared == 0 {
            return false;
        }
        let parsed = mtr_parse_extra_texture_line(line);
        if parsed.matched == 0 {
            return false;
        }
        let s = parsed.slot_idx as usize;
        if s >= MTR_EXTRA_COUNT as usize {
            return false;
        }
        let entry = self.entries.entry(shared).or_default();
        let copy_len = parsed.name_len.min(MTR_NAME_MAX);
        entry.names[s] = [0u8; MTR_NAME_BUF];
        entry.names[s][..copy_len].copy_from_slice(&line[parsed.name_start..parsed.name_start + copy_len]);
        entry.names[s][copy_len] = 0;
        if let Some(next_mask) = mtr_slot_mask_add(entry.slot_mask, parsed.slot_num) {
            entry.slot_mask = next_mask;
        }
        true
    }

    /// Borrowed texture pointer for extra slot `slot_num` (`11..=14`), or `0`.
    pub fn texture(&self, shared: usize, slot_num: i32) -> usize {
        if shared == 0 || slot_num < MTR_EXTRA_FIRST as i32 {
            return 0;
        }
        let s = (slot_num as u32) - MTR_EXTRA_FIRST;
        if s >= MTR_EXTRA_COUNT {
            return 0;
        }
        self.entries
            .get(&shared)
            .map_or(0, |e| e.tex[s as usize])
    }

    /// Copy parsed resref name (without trailing NUL) of extra slot `slot_num` into `out_buf`.
    /// Returns full byte length (0 if absent/out-of-range).
    pub fn name(&self, shared: usize, slot_num: i32, out_buf: &mut [u8]) -> usize {
        if shared == 0 || slot_num < MTR_EXTRA_FIRST as i32 {
            return 0;
        }
        let s = (slot_num as u32) - MTR_EXTRA_FIRST;
        if s >= MTR_EXTRA_COUNT {
            return 0;
        }
        let Some(entry) = self.entries.get(&shared) else {
            return 0;
        };
        let raw = &entry.names[s as usize];
        let mut len = 0usize;
        while len < MTR_NAME_MAX && raw[len] != 0 {
            len += 1;
        }
        let n = len.min(out_buf.len());
        out_buf[..n].copy_from_slice(&raw[..n]);
        len
    }

    /// Snapshot all 4 NUL-terminated slot names so texture loading runs with the lock released.
    pub fn take_names_for_load(
        &self,
        shared: usize,
        out_names: &mut [[u8; MTR_NAME_BUF]; MTR_EXTRA_COUNT as usize],
    ) -> bool {
        if shared == 0 {
            return false;
        }
        let Some(entry) = self.entries.get(&shared) else {
            return false;
        };
        *out_names = entry.names;
        true
    }

    /// Commit a loaded texture pointer into `slot_idx` (`0..4`).
    /// Returns `Some(previous_tex)` if the material is still live, or `None` if evicted mid-load
    /// (caller must release `tex` in that case).
    pub fn store_loaded_texture(
        &mut self,
        shared: usize,
        slot_idx: usize,
        tex: usize,
    ) -> Option<usize> {
        if shared == 0 || slot_idx >= MTR_EXTRA_COUNT as usize {
            return None;
        }
        let entry = self.entries.get_mut(&shared)?;
        let old = entry.tex[slot_idx];
        entry.tex[slot_idx] = tex;
        Some(old)
    }

    /// Evict `shared` and return its 4 texture pointers for lock-free release.
    pub fn forget(&mut self, shared: usize) -> Option<[usize; MTR_EXTRA_COUNT as usize]> {
        if shared == 0 {
            return None;
        }
        self.entries.remove(&shared).map(|e| e.tex)
    }

    /// Number of tracked materials currently holding extra slots.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True iff no materials are currently tracked.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Clear all tracked entries (tests only).
    #[cfg(test)]
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

static MTR_STORE: LazyGlobal<SpinMutex<ExtraSlotsStore>> = LazyGlobal::new();
static MTR_ARMED: AtomicBool = AtomicBool::new(false);

#[inline]
fn mtr_lock() -> &'static SpinMutex<ExtraSlotsStore> {
    MTR_STORE.get_or_init(|| SpinMutex::new(ExtraSlotsStore::new()))
}

pub fn mtr_note_line(shared: usize, line: &[u8]) -> bool {
    mtr_lock().lock().note_line(shared, line)
}

pub fn mtr_texture(shared: usize, slot_num: i32) -> usize {
    mtr_lock().lock().texture(shared, slot_num)
}

pub fn mtr_name(shared: usize, slot_num: i32, out_buf: &mut [u8]) -> usize {
    mtr_lock().lock().name(shared, slot_num, out_buf)
}

pub fn mtr_take_names_for_load(
    shared: usize,
    out_names: &mut [[u8; MTR_NAME_BUF]; MTR_EXTRA_COUNT as usize],
) -> bool {
    mtr_lock().lock().take_names_for_load(shared, out_names)
}

pub fn mtr_store_loaded_texture(shared: usize, slot_idx: usize, tex: usize) -> Option<usize> {
    mtr_lock()
        .lock()
        .store_loaded_texture(shared, slot_idx, tex)
}

pub fn mtr_forget(shared: usize) -> Option<[usize; MTR_EXTRA_COUNT as usize]> {
    mtr_lock().lock().forget(shared)
}

pub fn mtr_entry_count() -> usize {
    mtr_lock().lock().len()
}

pub fn mtr_armed() -> bool {
    MTR_ARMED.load(Ordering::Acquire)
}

/// Live `RustService` foundation for `MaterialExtraSlots`.
/// Verifies required engine symbols (`LoadTexture`, `AurTextureRelease`, `SharedMaterialDtor`,
/// `SharedMaterialParseField`, `SharedMaterialInit`) with Linux & Windows parity.
pub struct MaterialExtraSlotsRustService;

impl RustService for MaterialExtraSlotsRustService {
    fn name(&self) -> &'static str {
        "MaterialExtraSlots"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        const SYMS: [SymId; 5] = [
            SymId::LoadTexture,
            SymId::AurTextureRelease,
            SymId::SharedMaterialDtor,
            SymId::SharedMaterialParseField,
            SymId::SharedMaterialInit,
        ];
        if !require_syms(ctx, &SYMS, "MaterialExtraSlots") {
            MTR_ARMED.store(false, Ordering::Release);
            return Err("MaterialExtraSlots: required engine symbols unresolved");
        }
        MTR_ARMED.store(true, Ordering::Release);
        ctx.log.info("MaterialExtraSlots: Rust table armed for texture11..texture14");
        Ok(())
    }
}

// ===========================================================================
// 2. RasterReader Runtime State & RustService
// ===========================================================================

/// Atomic counter snapshot for `RasterReader.Note()`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct RasterStatus {
    pub armed: u8,
    pub owning: u8,
    pub mode: u8,
    pub _pad: u8,
    pub _pad2: u32,
    pub tga_agreed: i64,
    pub tga_mismatched: i64,
    pub tga_unchecked: i64,
    pub tga_ours: i64,
    pub tga_engine: i64,
    pub plt_agreed: i64,
    pub plt_mismatched: i64,
    pub plt_unchecked: i64,
    pub plt_ours: i64,
    pub plt_engine: i64,
}

static RASTER_MODE: AtomicI32 = AtomicI32::new(0);
static RASTER_ARMED: AtomicBool = AtomicBool::new(false);
static RASTER_OWN: AtomicBool = AtomicBool::new(false);
static TGA_AGREED: AtomicI64 = AtomicI64::new(0);
static TGA_MISMATCHED: AtomicI64 = AtomicI64::new(0);
static TGA_UNCHECKED: AtomicI64 = AtomicI64::new(0);
static TGA_OURS: AtomicI64 = AtomicI64::new(0);
static TGA_ENGINE: AtomicI64 = AtomicI64::new(0);
static PLT_AGREED: AtomicI64 = AtomicI64::new(0);
static PLT_MISMATCHED: AtomicI64 = AtomicI64::new(0);
static PLT_UNCHECKED: AtomicI64 = AtomicI64::new(0);
static PLT_OURS: AtomicI64 = AtomicI64::new(0);
static PLT_ENGINE: AtomicI64 = AtomicI64::new(0);

pub fn raster_status() -> RasterStatus {
    RasterStatus {
        armed: u8::from(RASTER_ARMED.load(Ordering::Acquire)),
        owning: u8::from(RASTER_OWN.load(Ordering::Acquire)),
        mode: RASTER_MODE.load(Ordering::Acquire).clamp(0, 2) as u8,
        _pad: 0,
        _pad2: 0,
        tga_agreed: TGA_AGREED.load(Ordering::Relaxed),
        tga_mismatched: TGA_MISMATCHED.load(Ordering::Relaxed),
        tga_unchecked: TGA_UNCHECKED.load(Ordering::Relaxed),
        tga_ours: TGA_OURS.load(Ordering::Relaxed),
        tga_engine: TGA_ENGINE.load(Ordering::Relaxed),
        plt_agreed: PLT_AGREED.load(Ordering::Relaxed),
        plt_mismatched: PLT_MISMATCHED.load(Ordering::Relaxed),
        plt_unchecked: PLT_UNCHECKED.load(Ordering::Relaxed),
        plt_ours: PLT_OURS.load(Ordering::Relaxed),
        plt_engine: PLT_ENGINE.load(Ordering::Relaxed),
    }
}

/// Live `RustService` foundation for `RasterReader`.
pub struct RasterReaderRustService {
    pub mode: i32,
}

impl RustService for RasterReaderRustService {
    fn name(&self) -> &'static str {
        "RasterReader"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let mode = self.mode.clamp(0, 2);
        RASTER_MODE.store(mode, Ordering::Release);
        if mode == 0 {
            RASTER_ARMED.store(false, Ordering::Release);
            RASTER_OWN.store(false, Ordering::Release);
            ctx.log.info("RasterReader: off (mode=0)");
            return Ok(());
        }
        if mode == 2 && ctx.symbols.resolve(ctx.builds, SymId::OperatorNewArray) <= 0 {
            RASTER_ARMED.store(false, Ordering::Release);
            RASTER_OWN.store(false, Ordering::Release);
            return Err("RasterReader: OperatorNewArray unresolved for owning mode");
        }
        const SYMS: [SymId; 2] = [SymId::TgaServiced, SymId::ImageDecode];
        if !require_syms(ctx, &SYMS, "RasterReader") {
            RASTER_ARMED.store(false, Ordering::Release);
            RASTER_OWN.store(false, Ordering::Release);
            return Err("RasterReader: TgaServiced or ImageDecode unresolved");
        }
        RASTER_ARMED.store(true, Ordering::Release);
        RASTER_OWN.store(mode == 2, Ordering::Release);
        Ok(())
    }
}

// ===========================================================================
// 3. ModelObjectLoad & ModelTileLoad Runtime State & RustServices
// ===========================================================================

static OBJ_STATE: LazyGlobal<SpinMutex<ObjBlockState>> = LazyGlobal::new();
static OBJ_ARMED: AtomicBool = AtomicBool::new(false);
static TILE_STATE: LazyGlobal<SpinMutex<TileBlockState>> = LazyGlobal::new();
static TILE_ARMED: AtomicBool = AtomicBool::new(false);

#[inline]
fn obj_lock() -> &'static SpinMutex<ObjBlockState> {
    OBJ_STATE.get_or_init(|| SpinMutex::new(ObjBlockState::default()))
}

#[inline]
fn tile_lock() -> &'static SpinMutex<TileBlockState> {
    TILE_STATE.get_or_init(|| SpinMutex::new(TileBlockState::default()))
}

pub fn obj_state_reset(lift_stand_down: bool) {
    let mut st = obj_lock().lock();
    obj_block_reset(&mut st);
    if lift_stand_down {
        st.block_off = 0;
    }
}

pub fn obj_state_snapshot() -> ObjBlockState {
    *obj_lock().lock()
}

pub fn obj_state_track(buf: &[u8], appearance: u16) -> u8 {
    let mut st = obj_lock().lock();
    obj_track_step(&mut st, buf, appearance)
}

pub fn obj_state_stand_down() -> bool {
    let mut st = obj_lock().lock();
    obj_stand_down(&mut st)
}

pub fn tile_state_reset(lift_stand_down: bool) {
    let mut st = tile_lock().lock();
    tile_block_reset(&mut st);
    if lift_stand_down {
        st.block_off = 0;
    }
}

pub fn tile_state_snapshot() -> TileBlockState {
    *tile_lock().lock()
}

pub fn tile_state_track(ids: &[i32], id: i32) -> u8 {
    let mut st = tile_lock().lock();
    tile_track_step(&mut st, ids, id)
}

pub fn tile_state_stand_down() -> bool {
    let mut st = tile_lock().lock();
    tile_stand_down(&mut st)
}

/// Live `RustService` foundation for `ModelLoad.Objects`.
pub struct ModelObjectLoadRustService;

impl RustService for ModelObjectLoadRustService {
    fn name(&self) -> &'static str {
        "ModelObjectLoad"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        const SYMS: [SymId; 5] = [
            SymId::AreaAddPlaceableStatic,
            SymId::C2DAGetCExoStringEntry,
            SymId::Rules,
            SymId::ExoStringInit,
            SymId::ExoStringDtor,
        ];
        const CLASSES: [&str; 3] = ["CNWMessage", "CNWRules", "CTwoDimArrays"];
        if !require_syms(ctx, &SYMS, "ModelLoad.Objects")
            || !require_classes(ctx, &CLASSES, "ModelLoad.Objects")
        {
            OBJ_ARMED.store(false, Ordering::Release);
            return Err("ModelLoad.Objects: required symbols or layouts missing");
        }
        OBJ_ARMED.store(true, Ordering::Release);
        Ok(())
    }
}

/// Live `RustService` foundation for `ModelLoad.Tiles`.
pub struct ModelTileLoadRustService;

impl RustService for ModelTileLoadRustService {
    fn name(&self) -> &'static str {
        "ModelTileLoad"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        const SYMS: [SymId; 1] = [SymId::TileSetGetTileData];
        const CLASSES: [&str; 3] = ["CNWMessage", "CNWCArea", "CNWTileSet"];
        if !require_syms(ctx, &SYMS, "ModelLoad.Tiles")
            || !require_classes(ctx, &CLASSES, "ModelLoad.Tiles")
        {
            TILE_ARMED.store(false, Ordering::Release);
            return Err("ModelLoad.Tiles: required symbols or layouts missing");
        }
        TILE_ARMED.store(true, Ordering::Release);
        Ok(())
    }
}

#[cfg(test)]
pub fn reset_for_test() {
    mtr_lock().lock().clear();
    MTR_ARMED.store(false, Ordering::Release);
    RASTER_MODE.store(0, Ordering::Release);
    RASTER_ARMED.store(false, Ordering::Release);
    RASTER_OWN.store(false, Ordering::Release);
    TGA_AGREED.store(0, Ordering::Relaxed);
    TGA_MISMATCHED.store(0, Ordering::Relaxed);
    TGA_UNCHECKED.store(0, Ordering::Relaxed);
    TGA_OURS.store(0, Ordering::Relaxed);
    TGA_ENGINE.store(0, Ordering::Relaxed);
    PLT_AGREED.store(0, Ordering::Relaxed);
    PLT_MISMATCHED.store(0, Ordering::Relaxed);
    PLT_UNCHECKED.store(0, Ordering::Relaxed);
    PLT_OURS.store(0, Ordering::Relaxed);
    PLT_ENGINE.store(0, Ordering::Relaxed);
    *obj_lock().lock() = ObjBlockState::default();
    OBJ_ARMED.store(false, Ordering::Release);
    *tile_lock().lock() = TileBlockState::default();
    TILE_ARMED.store(false, Ordering::Release);
}

// ===========================================================================
// Unit Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::hooks::FunchookApi;
    use crate::runtime::log::NullLogSink;
    use crate::platform::image::ImageIdentity;
    use crate::runtime::service::HostRuntime;
    use cx_core::alloy::assets::TRACK_MISMATCH;

    fn test_runtime() -> HostRuntime {
        let id = ImageIdentity {
            key: alloc::string::String::from(if cfg!(target_os = "windows") {
                "29431F05E0F2461A8BECCFC9E80D8F271"
            } else {
                "3e2500a82e0c32008d24c3e74bbff3021da5e1b7"
            }),
            image_lo: 0x0040_0000,
            image_hi: 0x0400_0000,
            pe_stamp: 0x68E4_08BC,
            base: 0x0040_0000,
        };
        HostRuntime::with_sources(
            &[(
                "builds/test.tsv",
                "name\t8193.37-17\nlinux\t3e2500a82e0c32008d24c3e74bbff3021da5e1b7\nwindows\t29431F05E0F2461A8BECCFC9E80D8F271\n",
            )],
            id,
            FunchookApi::default(),
        )
    }

    #[test]
    fn extra_slots_store_matches_selfcheck_and_guards_null_key() {
        let mut store = ExtraSlotsStore::new();
        let a = 0x1000usize;
        let b = 0x2000usize;

        // Null key rejected (fixes C# leak).
        assert!(!store.note_line(0, b"texture11 plc_ao"));
        assert!(store.is_empty());

        assert!(store.note_line(a, b"texture11 plc_ao"));
        assert!(store.note_line(a, b"  Texture12\tbar_ao  trailing"));
        assert!(!store.note_line(a, b"texture9 engine_owned"));
        assert!(!store.note_line(a, b"texture100 too_far"));
        assert!(!store.note_line(a, b"texture11x junk"));
        assert!(store.note_line(a, b"texture14 0123456789abcdefXYZ"));
        assert!(!store.note_line(b, b"bitmap diffuse"));

        let mut buf = [0u8; 32];
        let n11 = store.name(a, 11, &mut buf);
        assert_eq!(&buf[..n11], b"plc_ao");
        let n12 = store.name(a, 12, &mut buf);
        assert_eq!(&buf[..n12], b"bar_ao");
        assert_eq!(store.name(a, 13, &mut buf), 0);
        let n14 = store.name(a, 14, &mut buf);
        assert_eq!(&buf[..n14], b"0123456789abcdef");
        assert_eq!(store.name(a, 9, &mut buf), 0);
        assert_eq!(store.name(a, 15, &mut buf), 0);
        assert_eq!(store.texture(a, 11), 0);

        // Load + overwrite + evict
        let mut names = [[0u8; MTR_NAME_BUF]; 4];
        assert!(store.take_names_for_load(a, &mut names));
        assert_eq!(&names[0][..7], b"plc_ao\0");
        assert_eq!(store.store_loaded_texture(a, 0, 0xABCD), Some(0));
        assert_eq!(store.texture(a, 11), 0xABCD);
        assert_eq!(store.store_loaded_texture(a, 0, 0xBEEF), Some(0xABCD));

        assert!(store.forget(b).is_none());
        let evicted = store.forget(a).unwrap();
        assert_eq!(evicted[0], 0xBEEF);
        assert!(store.forget(a).is_none());
        assert_eq!(store.name(a, 11, &mut buf), 0);
        // Late commit after eviction returns None so caller releases texture.
        assert_eq!(store.store_loaded_texture(a, 0, 0x9999), None);
    }

    #[test]
    fn services_stand_down_cleanly_without_live_engine_symbols() {
        reset_for_test();
        let mut rt = test_runtime();

        // RasterReader in mode=0 succeeds cleanly without hooks.
        let mut rr0 = RasterReaderRustService { mode: 0 };
        assert_eq!(rt.init_services(&mut [&mut rr0], &NullLogSink), 1);
        let st0 = raster_status();
        assert_eq!(st0.armed, 0);
        assert_eq!(st0.mode, 0);

        // Services requiring engine symbols stand down gracefully under unit test host.
        let mut mtr = MaterialExtraSlotsRustService;
        let mut rr2 = RasterReaderRustService { mode: 2 };
        let mut obj = ModelObjectLoadRustService;
        let mut tile = ModelTileLoadRustService;
        assert_eq!(
            rt.init_services(&mut [&mut mtr, &mut rr2, &mut obj, &mut tile], &NullLogSink),
            0
        );
        assert!(!mtr_armed());

        // Object/tile runtime state helpers
        assert_eq!(obj_state_track(&[], 1), TRACK_MISMATCH);
        assert!(obj_state_stand_down());
        assert_eq!(obj_state_snapshot().block_off, 1);
        obj_state_reset(true);
        assert_eq!(obj_state_snapshot().block_off, 0);

        assert_eq!(tile_state_track(&[], 1), TRACK_MISMATCH);
        assert!(tile_state_stand_down());
        assert_eq!(tile_state_snapshot().block_off, 1);
        tile_state_reset(true);
        assert_eq!(tile_state_snapshot().block_off, 0);
    }
}
