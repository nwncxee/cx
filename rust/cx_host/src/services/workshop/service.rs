//! Pure-Rust multi-source Mod & Asset Manager service (`managed/Services/Workshop/WorkshopService.cs`).
//!
//! Discovers packages across Steam Workshop, `<userdir>/override/`, `<userdir>/mods/` (folders & `.hak`/`.erf`),
//! `<userdir>/userpatch.ini` (`[Patch]` `PatchFile000..`), `<userdir>/development/` (folders & `.hak`/`.erf`),
//! and linked external folders (`cx-mods.cfg` `[links]`);
//! mounts Override (`11M`/`12M+`) and Development (`70M`/`71M+`) priority tiers cleanly via `CExoResMan`;
//! parses optional `cx-mod.toml`/`manifest.json` + `.git/HEAD`; detects `.2da` and file overlaps; and
//! drives live Development-tier hot-reloading (`UpdateResourceDirectory` / `UpdateEncapsulatedResourceFile` / `CRes::Dump`).

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};

use cx_core::formats::erf_index::{
    ERF_HEADER_SIZE, ext_to_restype, parse_erf_header, parse_erf_key_list_with_stride,
    restype_to_ext,
};
use cx_core::services::mod_manifest::{
    ModManifest, generate_starter_toml, is_ignored_dir_name, is_ignored_file_name,
    is_ignored_rel_path, parse_cx_mod_toml, parse_git_head, parse_gitdir_pointer,
    parse_manifest_json,
};
use cx_core::services::workshop::{
    AliasBucket, AppWorkshopManifest, ModManagerConfig, ModSourceKind, ModTier, ParsedModAlias,
    PriorityMode, ScannedFile, ScannedPackage, SteamEnv, SteamItemMeta, SteamLibrary,
    USERPATCH_PROBE_EXTS, WorkshopPlan, activate_mod_uid_at, add_linked_folder,
    add_separator as core_add_separator, auto_sort_tier as core_auto_sort_tier, base_name,
    clean_steam_description, clear_all_file_pins, clear_file_pin, create_profile, dedup_key,
    delete_profile, derive_workshop_candidates_for_session, export_profile_code, format_mods_cfg,
    import_profile_code, is_bucket_nwn_resource_ext, is_misplaced_root_nwn_file,
    is_separator_uid, is_unsafe_userpatch_value, join_path, migrate_legacy_workshop_cfg,
    mod_uid_hash, move_mod_uid, move_mod_uid_to, normalize_path, parent_dir,
    parse_appworkshop_acf, parse_library_folders, parse_mod_alias, parse_mods_cfg,
    parse_nwn_ini_alias, parse_steam_details_json, parse_userpatch_ini, parse_workshop_cfg,
    remove_linked_folder, remove_separator as core_remove_separator, reset_tier_order,
    resolve_nwn_ini_alias_dir, select_profile, set_dev_master_off as core_set_dev_master_off,
    set_file_pin, set_separator_collapsed as core_set_separator_collapsed,
    set_separator_color as core_set_separator_color, set_steam_meta_cfg, set_tier_all_enabled,
    set_title_uid, slugify_folder_name, split_stem_ext_lower, toggle_mod_uid,
};

use crate::engine::abi::ResRef;
use crate::platform::clock::monotonic_ms;
use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns::{
    ExoBaseGetDirAndWorkshopListFn, ResManAddKeyTableFn, ResManSetupDefaultSearchPathFn,
    SteamResolveWorkshopFilenameFn, SteamUgcLoadFn,
};
use crate::engine::engine_gen::views::{
    CExoAliasList, CExoBase, CExoKeyTable, CKeyTableEntry, CSteamInstalledMod,
};
use crate::platform::fs_os;
use crate::runtime::log::{global_always, global_info};
use crate::platform::native::{self, OwnedExoString};
use crate::runtime::service::{HostContext, RustService};
use crate::services::{live_module, require_classes, require_syms, store_trampoline};
use crate::platform::sync::{LazyGlobal, SpinMutex};

const SNAPSHOT_MAGIC: u32 = 0x5357_5843; // "CXWS"
const SNAPSHOT_VERSION: u16 = 4;
const MAX_SNAPSHOT_CONFLICTS: usize = 512;
const MAX_MOD_SCAN_DEPTH: u8 = 16;
const MAX_VDF_BYTES: usize = 8 * 1024 * 1024;
const MAX_MANIFEST_BYTES: usize = 256 * 1024;
const MAX_ERF_KEY_BYTES: usize = 16 * 1024 * 1024;
const MAX_LOCAL_DESC_FILE_BYTES: usize = 8192;
const MAX_LOCAL_DESC_CLEAN_BYTES: usize = 1200;
const MAX_LOCAL_TAGS_FILE_BYTES: usize = 512;
const MAX_HOT_EVENTS_HISTORY: usize = 20;
const DEV_WATCH_COALESCE_MS: u64 = 40;
const DEV_WATCH_MAX_COALESCE_ITERS: usize = 4;
const LOCAL_OVERRIDE_PRIORITY: u32 = 11_500_000;
const LOCAL_DEV_PRIORITY: u32 = 70_500_000;
const PHASE_START: usize = 0;

pub type ReloadCallbackFn = unsafe extern "C" fn();

#[cfg(not(target_os = "windows"))]
type ResolveFileNameItaniumFn =
    unsafe extern "C" fn(sret: *mut c_void, this: isize, name: isize, res_type: u16) -> *mut c_void;
#[cfg(target_os = "windows")]
type ResolveFileNameWin64Fn =
    unsafe extern "C" fn(this: isize, sret: *mut c_void, name: isize, res_type: u16) -> *mut c_void;

#[cfg(not(target_os = "windows"))]
type GetWorkshopPathsItaniumFn =
    unsafe extern "C" fn(sret: *mut c_void, this: isize, alias: isize) -> *mut c_void;
#[cfg(target_os = "windows")]
type GetWorkshopPathsWin64Fn =
    unsafe extern "C" fn(this: isize, sret: *mut c_void, alias: isize) -> *mut c_void;

#[cfg(not(target_os = "windows"))]
type GetSubscribedItemsItaniumFn = unsafe extern "C" fn(sret: *mut c_void, this: isize) -> *mut c_void;
#[cfg(target_os = "windows")]
type GetSubscribedItemsWin64Fn = unsafe extern "C" fn(this: isize, sret: *mut c_void) -> *mut c_void;

static HOOKS_ACTIVE: AtomicBool = AtomicBool::new(false);
static ENABLED_BOOT: AtomicBool = AtomicBool::new(true);
static HOT_RELOAD_ENABLED: AtomicBool = AtomicBool::new(false);
static RELOAD_REQUESTED: AtomicBool = AtomicBool::new(false);
static DEV_LIVE_REMOUNT_PENDING: AtomicBool = AtomicBool::new(false);
static HOT_RELOAD_PENDING: AtomicBool = AtomicBool::new(false);
static WATCH_RESYNC_NEEDED: AtomicBool = AtomicBool::new(true);
static DEV_WATCH_RESET: AtomicBool = AtomicBool::new(false);
static FORCE_DEV_REFRESH: AtomicBool = AtomicBool::new(false);
static HAS_KEYTABLE_EXCLUSIONS: AtomicBool = AtomicBool::new(false);
static HAS_RETIRED_HOT: AtomicBool = AtomicBool::new(false);
static STEAM_UGC_SEEN: AtomicBool = AtomicBool::new(false);
static STEAM_SKIP_LOGGED: AtomicBool = AtomicBool::new(false);
static USERPATCH_INTERCEPTED: AtomicBool = AtomicBool::new(false);
static CFG_WRITE_GEN: AtomicU64 = AtomicU64::new(0);
static CFG_WRITE_BUSY: AtomicBool = AtomicBool::new(false);
static ON_RELOAD_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static APP_MGR_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static EXO_BASE_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static EXO_RESMAN_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static EXO_STEAM_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static ORIG_SETUP_SEARCH_PATH: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_ADD_KEY_TABLE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_RESOLVE_FILENAME: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_GET_DIR_WORKSHOP_LIST: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_STEAM_RESOLVE_FILENAME: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_STEAM_GET_PATHS: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_STEAM_GET_SUBSCRIBED: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_STEAM_UGC_LOAD: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

#[derive(Clone, Debug, PartialEq, Eq)]
struct MountedEntry {
    alias_no_colon: String,
    alias_with_colon: String,
    is_archive: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct WatchDiskEntry {
    mtime_ns: i64,
    size: u64,
    resref_lower: String,
    ext_lower: String,
    pkg_uid: String,
    pkg_title: String,
    alias_with_colon: String,
    is_archive: bool,
    is_dev_root: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PendingDevChange {
    full_path: String,
    resref_lower: String,
    ext_lower: String,
    pkg_uid: String,
    pkg_title: String,
    alias_with_colon: String,
    is_archive: bool,
    is_dev_root: bool,
    size_bytes: u64,
    mtime_ns: i64,
    action: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotReloadEvent {
    pub timestamp_ms: u64,
    pub package_name: String,
    pub file_label: String,
    pub action: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotReloadDispatchItem {
    pub resref_lower: String,
    pub ext_lower: String,
    pub package_name: String,
    pub action: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct WinningResource {
    priority: u32,
    source_id: String,
    package_title: String,
    disk_path: String,
    size_bytes: u64,
    mtime_ns: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct WatchTarget {
    pkg_uid: String,
    pkg_title: String,
    alias_with_colon: String,
    dir: String,
    canon_dir: String,
    is_archive: bool,
    is_dev_root: bool,
    extra_ignore: Vec<String>,
}

#[derive(Default)]
struct DevWatchRuntime {
    watcher: Option<fs_os::DirWatcher>,
    watcher_init_tried: bool,
    baseline_ready: bool,
    recursive: bool,
    user_dir: String,
    targets: Vec<WatchTarget>,
    roots: Vec<(String, u8)>,
    top_subdirs: BTreeSet<String>,
    snap: BTreeMap<String, WatchDiskEntry>,
}

#[derive(Default)]
struct WorkshopRuntime {
    cfg_dir: String,
    cfg_path: String,
    legacy_cfg_path: String,
    cfg_loaded: bool,
    plan_epoch: u64,
    scan_epoch: u64,
    user_dir: String,
    enabled_boot: bool,
    priority_mode: PriorityMode,
    dev_priority_mode: PriorityMode,
    recursive: bool,
    hot_reload_enabled: bool,
    custom_path: String,
    user_cfg: ModManagerConfig,
    scanned_cache: Vec<ScannedPackage>,
    plan: WorkshopPlan,
    discovered_roots: Vec<String>,
    acf_found_count: u32,
    scan_ms: u32,
    mounted_override: Vec<MountedEntry>,
    mounted_dev: Vec<MountedEntry>,
    mounted_override_winning: BTreeMap<(String, String), WinningResource>,
    mounted_dev_winning: BTreeMap<(String, String), WinningResource>,
    has_mounted_override: bool,
    committed_override_index: cx_core::services::workshop::WorkshopIndex,
    committed_priority_mode: PriorityMode,
    committed_dev_index: cx_core::services::workshop::WorkshopIndex,
    committed_dev_priority_mode: PriorityMode,
    pending_apply: bool,
    boot_scanned: bool,
    steam_harvested: bool,
    local_override_files: BTreeSet<String>,
    local_dev_files: BTreeSet<String>,
    local_bucket_files: BTreeMap<AliasBucket, BTreeSet<String>>,
    local_override_stats: BTreeMap<String, (u64, i64)>,
    local_dev_stats: BTreeMap<String, (u64, i64)>,
    pkg_file_mtimes: BTreeMap<String, i64>,
    archive_mtimes: BTreeMap<String, i64>,
    scan_warnings: Vec<String>,
    warnings: Vec<String>,
    last_error: String,
    dev_pending_changes: BTreeMap<String, PendingDevChange>,
    watch_file_count: u32,
    hot_reload_events: Vec<HotReloadEvent>,
    hot_reload_outbox: Vec<HotReloadDispatchItem>,
}

#[repr(C, align(16))]
struct AlignedExoArray(crate::engine::abi::ExoArrayRec);

impl AlignedExoArray {
    const fn zeroed() -> Self {
        Self(crate::engine::abi::ExoArrayRec {
            items: 0,
            count: 0,
            alloc: 0,
        })
    }
}

struct HotLookup {
    index: cx_core::services::workshop::WorkshopIndex,
    priority_mode: PriorityMode,
    dev_priority_mode: PriorityMode,
    local_bucket_files: BTreeMap<AliasBucket, BTreeSet<String>>,
    override_by_mod_bytes: BTreeMap<u64, BTreeMap<String, Vec<u8>>>,
    archive_by_hash_bytes: BTreeMap<u64, (u16, Vec<u8>)>,
    bucket_entries_bytes: BTreeMap<AliasBucket, BTreeMap<String, (ModTier, Vec<u8>)>>,
}

impl HotLookup {
    fn lookup_archive_path_bytes(&self, mod_hash: u64, res_type: u16) -> Option<&[u8]> {
        let (expected_rt, bytes) = self.archive_by_hash_bytes.get(&mod_hash)?;
        if *expected_rt == res_type {
            Some(bytes.as_slice())
        } else {
            None
        }
    }

    fn lookup_parsed_alias_bytes(&self, alias: ParsedModAlias, lower_name: &str) -> Option<&[u8]> {
        let mod_hash = match alias {
            ParsedModAlias::Workshop(steam_id) => {
                self.index.steam_id_to_hash.get(&steam_id).copied().unwrap_or(steam_id)
            }
            ParsedModAlias::OverrideHash(h) | ParsedModAlias::DevHash(h) => h,
            ParsedModAlias::ArchiveHash(_) => return None,
        };
        self.override_by_mod_bytes
            .get(&mod_hash)?
            .get(lower_name)
            .map(|b| b.as_slice())
    }

    fn lookup_bucket_bytes(&self, bucket: AliasBucket, lower_name: &str) -> Option<(ModTier, &[u8])> {
        let (tier, bytes) = self.bucket_entries_bytes.get(&bucket)?.get(lower_name)?;
        Some((*tier, bytes.as_slice()))
    }
}

static STATE: LazyGlobal<SpinMutex<WorkshopRuntime>> = LazyGlobal::new();
static DEV_WATCH: LazyGlobal<SpinMutex<Option<DevWatchRuntime>>> = LazyGlobal::new();
static HOT_INDEX: LazyGlobal<SpinMutex<Arc<HotLookup>>> = LazyGlobal::new();
static RETIRED_HOT: LazyGlobal<SpinMutex<Vec<Arc<HotLookup>>>> = LazyGlobal::new();
static PENDING_CFG_WRITE: LazyGlobal<SpinMutex<Option<(u64, String, Vec<u8>)>>> = LazyGlobal::new();

#[inline]
fn hot_index() -> &'static SpinMutex<Arc<HotLookup>> {
    HOT_INDEX.get_or_init(|| {
        SpinMutex::new(Arc::new(HotLookup {
            index: cx_core::services::workshop::WorkshopIndex::default(),
            priority_mode: PriorityMode::BelowOverride,
            dev_priority_mode: PriorityMode::BelowOverride,
            local_bucket_files: BTreeMap::new(),
            override_by_mod_bytes: BTreeMap::new(),
            archive_by_hash_bytes: BTreeMap::new(),
            bucket_entries_bytes: BTreeMap::new(),
        }))
    })
}

#[inline]
fn retired_hot() -> &'static SpinMutex<Vec<Arc<HotLookup>>> {
    RETIRED_HOT.get_or_init(|| SpinMutex::new(Vec::new()))
}

fn retire_hot_lookup(old: Arc<HotLookup>) {
    if Arc::strong_count(&old) <= 1 {
        drop(old);
        return;
    }
    retired_hot().lock().push(old);
    HAS_RETIRED_HOT.store(true, Ordering::Release);
}

fn drain_retired_hot_lookups(try_only: bool) {
    let mut to_drop = Vec::new();
    {
        let mut guard = if try_only {
            let Some(g) = retired_hot().try_lock() else {
                return;
            };
            g
        } else {
            retired_hot().lock()
        };
        let mut i = guard.len();
        while i > 0 {
            i -= 1;
            if Arc::strong_count(&guard[i]) <= 1 {
                to_drop.push(guard.swap_remove(i));
            }
        }
        if guard.is_empty() {
            HAS_RETIRED_HOT.store(false, Ordering::Release);
        }
    }
    drop(to_drop);
}

fn build_hot_lookup(
    index: cx_core::services::workshop::WorkshopIndex,
    priority_mode: PriorityMode,
    dev_priority_mode: PriorityMode,
    local_bucket_files: BTreeMap<AliasBucket, BTreeSet<String>>,
) -> Arc<HotLookup> {
    let mut override_by_mod_bytes = BTreeMap::new();
    for (&mod_hash, map) in &index.override_by_mod {
        let mut encoded = BTreeMap::new();
        for (k, p) in map {
            encoded.insert(k.clone(), fs_os::engine_fs_path_bytes(p));
        }
        override_by_mod_bytes.insert(mod_hash, encoded);
    }

    let mut archive_by_hash_bytes = BTreeMap::new();
    for (&mod_hash, (rt, p)) in &index.archive_by_hash {
        archive_by_hash_bytes.insert(mod_hash, (*rt, fs_os::engine_fs_path_bytes(p)));
    }

    let mut bucket_entries_bytes = BTreeMap::new();
    for (&bucket, map) in &index.bucket_entries {
        let mut encoded = BTreeMap::new();
        for (lower_name, (_, p)) in map {
            let tier = index
                .bucket_tier(bucket, lower_name)
                .unwrap_or(ModTier::Override);
            encoded.insert(lower_name.clone(), (tier, fs_os::engine_fs_path_bytes(p)));
        }
        bucket_entries_bytes.insert(bucket, encoded);
    }

    Arc::new(HotLookup {
        index,
        priority_mode,
        dev_priority_mode,
        local_bucket_files,
        override_by_mod_bytes,
        archive_by_hash_bytes,
        bucket_entries_bytes,
    })
}

fn swap_hot_lookup(fresh: Arc<HotLookup>) -> Arc<HotLookup> {
    let mut slot = hot_index().lock();
    core::mem::replace(&mut *slot, fresh)
}

#[inline]
fn pending_cfg_write_slot() -> &'static SpinMutex<Option<(u64, String, Vec<u8>)>> {
    PENDING_CFG_WRITE.get_or_init(|| SpinMutex::new(None))
}

#[inline]
fn watch_state() -> &'static SpinMutex<Option<DevWatchRuntime>> {
    DEV_WATCH.get_or_init(|| SpinMutex::new(Some(DevWatchRuntime::default())))
}

#[inline]
fn state() -> &'static SpinMutex<WorkshopRuntime> {
    STATE.get_or_init(|| {
        let mut rt = WorkshopRuntime::default();
        rt.enabled_boot = true;
        rt.recursive = true;
        rt.hot_reload_enabled = false;
        SpinMutex::new(rt)
    })
}

#[inline]
fn load_ptr_sym(sym: &AtomicPtr<c_void>) -> isize {
    let base = sym.load(Ordering::Acquire);
    if base.is_null() {
        0
    } else {
        unsafe { core::ptr::read_unaligned(base.cast::<isize>()) }
    }
}

fn new_exo_path_string(utf8: &[u8]) -> OwnedExoString {
    if !utf8.is_empty() && let Ok(s) = core::str::from_utf8(utf8) {
        let enc = fs_os::engine_fs_path_bytes(s);
        return OwnedExoString::new_raw(&enc);
    }
    OwnedExoString::new_raw(utf8)
}

unsafe fn init_exo_at(dst: *mut c_void, utf8: &[u8]) {
    if !dst.is_null() {
        unsafe { native::init_exo_raw_bytes(dst, utf8) };
    }
}

unsafe fn init_exo_utf8_at(dst: *mut c_void, utf8: &[u8]) {
    if !dst.is_null() {
        let bytes = native::engine_bytes(utf8);
        unsafe { native::init_exo_raw_bytes(dst, &bytes) };
    }
}

#[inline]
unsafe fn init_preencoded_exo_path_at(dst: *mut c_void, preencoded_bytes: &[u8]) {
    if !dst.is_null() {
        unsafe { native::init_exo_raw_bytes(dst, preencoded_bytes) };
    }
}

#[inline]
fn with_alias_call_exo<R>(s: OwnedExoString, f: impl FnOnce(isize) -> R) -> R {
    let res = f(s.as_isize());
    #[cfg(target_os = "windows")]
    s.drop_shell_only();
    #[cfg(not(target_os = "windows"))]
    drop(s);
    res
}

fn with_alias_call_str<R>(utf8: &[u8], f: impl FnOnce(isize) -> R) -> R {
    with_alias_call_exo(OwnedExoString::new(utf8), f)
}

fn with_alias_call_path<R>(utf8: &[u8], f: impl FnOnce(isize) -> R) -> R {
    with_alias_call_exo(new_exo_path_string(utf8), f)
}

fn ensure_cfg_loaded_unlocked() {
    let (cfg_path, legacy_path) = {
        let g = state().lock();
        if g.cfg_loaded || g.cfg_path.is_empty() {
            return;
        }
        (g.cfg_path.clone(), g.legacy_cfg_path.clone())
    };

    let (loaded_cfg, migrated) = if let Some(bytes) = fs_os::read_file_bytes(&cfg_path, MAX_VDF_BYTES) {
        (Some(parse_mods_cfg(&bytes)), false)
    } else if !legacy_path.is_empty()
        && let Some(old_bytes) = fs_os::read_file_bytes(&legacy_path, MAX_VDF_BYTES)
    {
        let old = parse_workshop_cfg(&old_bytes);
        (Some(migrate_legacy_workshop_cfg(&old)), true)
    } else {
        (None, false)
    };

    let mut mig_applied = false;
    let pending = {
        let mut g = state().lock();
        if g.cfg_loaded || g.cfg_path != cfg_path {
            None
        } else {
            g.cfg_loaded = true;
            if let Some(cfg) = loaded_cfg {
                g.user_cfg = cfg;
                g.plan_epoch = g.plan_epoch.saturating_add(1);
            }
            if migrated {
                mig_applied = true;
                prepare_cfg_write_locked(&g)
            } else {
                None
            }
        }
    };
    if mig_applied {
        global_always("Mods: migrated cx-workshop.cfg -> cx-mods.cfg");
    }
    flush_cfg_write(pending);
}

pub fn set_cfg_dir_and_reload_cb(cfg_dir: &str, reload_cb: Option<ReloadCallbackFn>) {
    let cb_ptr = match reload_cb {
        Some(f) => f as *const () as *mut c_void,
        None => core::ptr::null_mut(),
    };
    ON_RELOAD_CB.store(cb_ptr, Ordering::Release);

    let need_load = {
        let mut g = state().lock();
        let is_win = cfg!(target_os = "windows");
        let trimmed = cfg_dir.trim();
        if trimmed.is_empty() {
            g.cfg_dir.clear();
            g.cfg_path.clear();
            g.legacy_cfg_path.clear();
            g.cfg_loaded = false;
            false
        } else {
            let path = join_path(trimmed, "cx-mods.cfg", is_win);
            let legacy = join_path(trimmed, "cx-workshop.cfg", is_win);
            let changed = g.cfg_path != path;
            g.cfg_dir = String::from(trimmed);
            g.cfg_path = path;
            g.legacy_cfg_path = legacy;
            if g.user_dir.is_empty() {
                g.user_dir = String::from(trimmed);
            }
            if changed {
                g.cfg_loaded = false;
            }
            !g.cfg_loaded
        }
    };
    if need_load {
        ensure_cfg_loaded_unlocked();
    }
}

pub fn configure(enabled_boot: bool, priority_mode: u8, recursive: bool, custom_path: &str) {
    let (dev_prio, hot_reload) = {
        let g = state().lock();
        (g.dev_priority_mode as u8, g.hot_reload_enabled)
    };
    configure_ext(enabled_boot, priority_mode, dev_prio, recursive, hot_reload, custom_path);
}

pub fn configure_ext(
    enabled_boot: bool,
    override_priority_mode: u8,
    dev_priority_mode: u8,
    recursive: bool,
    hot_reload_enabled: bool,
    custom_path: &str,
) {
    ENABLED_BOOT.store(enabled_boot, Ordering::Release);
    HOT_RELOAD_ENABLED.store(hot_reload_enabled, Ordering::Release);
    let pmode = PriorityMode::from_u8(override_priority_mode);
    let dpmode = PriorityMode::from_u8(dev_priority_mode);
    let mut turned_off_watch = false;
    let (need_recompute, pre_boot) = {
        let mut g = state().lock();
        let prio_changed = g.priority_mode != pmode;
        let dev_prio_changed = g.dev_priority_mode != dpmode;
        let rec_changed = g.recursive != recursive;
        let hot_changed = g.hot_reload_enabled != hot_reload_enabled;
        let custom_changed = g.custom_path != custom_path;
        g.enabled_boot = enabled_boot;
        g.priority_mode = pmode;
        g.dev_priority_mode = dpmode;
        g.recursive = recursive;
        g.hot_reload_enabled = hot_reload_enabled;
        g.custom_path = String::from(custom_path);
        if hot_changed && !hot_reload_enabled {
            g.watch_file_count = 0;
            g.dev_pending_changes.clear();
            HOT_RELOAD_PENDING.store(false, Ordering::Release);
            turned_off_watch = true;
        } else if hot_changed && hot_reload_enabled {
            WATCH_RESYNC_NEEDED.store(true, Ordering::Release);
        }
        if prio_changed || dev_prio_changed {
            g.plan_epoch = g.plan_epoch.saturating_add(1);
        }
        if rec_changed || custom_changed {
            g.scan_epoch = g.scan_epoch.saturating_add(1);
        }
        let mut recompute = false;
        if g.boot_scanned {
            if prio_changed || rec_changed || custom_changed {
                g.pending_apply = true;
            }
            if dev_prio_changed {
                DEV_LIVE_REMOUNT_PENDING.store(true, Ordering::Release);
            }
            if prio_changed || dev_prio_changed || rec_changed || custom_changed {
                recompute = true;
            }
        }
        (recompute, !g.has_mounted_override)
    };
    if need_recompute {
        recompute_staged_plan_unlocked();
        if pre_boot {
            commit_hot_lookup_unlocked(true, true);
        }
    }
    if turned_off_watch {
        DEV_WATCH_RESET.store(true, Ordering::Release);
        if let Some(mut wg) = watch_state().try_lock()
            && let Some(dw) = wg.as_mut()
        {
            *dw = DevWatchRuntime::default();
            DEV_WATCH_RESET.store(false, Ordering::Release);
        }
    }
}

fn prepare_cfg_write_locked(rt: &WorkshopRuntime) -> Option<(u64, String, Vec<u8>)> {
    if rt.cfg_path.is_empty() {
        return None;
    }
    let write_gen = CFG_WRITE_GEN.fetch_add(1, Ordering::AcqRel) + 1;
    Some((write_gen, rt.cfg_path.clone(), format_mods_cfg(&rt.user_cfg)))
}

fn flush_cfg_write(pending: Option<(u64, String, Vec<u8>)>) {
    if let Some(item) = pending {
        let mut slot = pending_cfg_write_slot().lock();
        if slot.as_ref().is_none_or(|cur| item.0 >= cur.0) {
            *slot = Some(item);
        }
    } else {
        return;
    }
    loop {
        if CFG_WRITE_BUSY
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        loop {
            let next = pending_cfg_write_slot().lock().take();
            let Some((_, path, bytes)) = next else {
                break;
            };
            if !fs_os::write_file_atomic(&path, &bytes) {
                global_info("Mods: could not write cx-mods.cfg");
            }
        }
        CFG_WRITE_BUSY.store(false, Ordering::Release);
        if pending_cfg_write_slot().lock().is_none() {
            break;
        }
    }
}

fn mark_tier_pending_locked(rt: &mut WorkshopRuntime, tier: ModTier) {
    match tier {
        ModTier::Override => rt.pending_apply = true,
        ModTier::Development => DEV_LIVE_REMOUNT_PENDING.store(true, Ordering::Release),
    }
}

fn mutate_cfg_and_flush(
    pending_tier: Option<ModTier>,
    f: impl FnOnce(&mut WorkshopRuntime) -> bool,
) -> bool {
    let (changed, to_write, pre_boot) = {
        let mut g = state().lock();
        let changed = f(&mut g);
        let to_write = if changed {
            g.plan_epoch = g.plan_epoch.saturating_add(1);
            if let Some(t) = pending_tier {
                mark_tier_pending_locked(&mut g, t);
            }
            prepare_cfg_write_locked(&g)
        } else {
            None
        };
        (changed, to_write, !g.has_mounted_override)
    };
    if changed {
        recompute_staged_plan_unlocked();
        if pre_boot {
            commit_hot_lookup_unlocked(true, true);
        }
    }
    flush_cfg_write(to_write);
    changed
}

fn build_warnings(
    plan: &WorkshopPlan,
    scanned: &[ScannedPackage],
    local_override_files: &BTreeSet<String>,
    scan_warnings: &[String],
) -> Vec<String> {
    let mut warnings = Vec::new();
    for sw in scan_warnings {
        warnings.push(sw.clone());
    }
    for m in &plan.mods {
        if m.source_kind.is_orphan() {
            warnings.push(format!(
                "Workshop #{}: folder exists on disk without an entry in appworkshop_704450.acf (left unmounted)",
                m.steam_id
            ));
            continue;
        }
        if m.vanilla_shd_count > 0 {
            warnings.push(format!(
                "{} ({}): contains {} vanilla .shd file(s), ignored cleanly because Alloy uses its own shaders",
                m.display_title, m.uid, m.vanilla_shd_count
            ));
        }
        if m.misplaced_root_files > 0 {
            warnings.push(format!(
                "{} ({}): {} NWN resource file(s) sit in the Workshop root instead of override/ or another subfolder",
                m.display_title, m.uid, m.misplaced_root_files
            ));
        }
        if m.oversized_resref_count > 0 {
            warnings.push(format!(
                "{} ({}): {} override file(s) exceed NWN's 16-character ResRef limit",
                m.display_title, m.uid, m.oversized_resref_count
            ));
        }
        if m.mounted && m.total_files == 0 && m.misplaced_root_files == 0 {
            warnings.push(format!(
                "{} ({}): no NWN resource files found in package",
                m.display_title, m.uid
            ));
        }
    }
    for c in &plan.conflicts {
        if c.pin_stale {
            warnings.push(format!(
                "[PIN] {}: pinned winner '{}' is inactive/missing (fell back to load order)",
                c.filename, c.pinned_target
            ));
        }
    }
    for u in &plan.unmatched_pins {
        if !u.target_active {
            warnings.push(format!(
                "[PIN] {}: pinned winner '{}' is inactive/missing",
                u.filename, u.pinned_target
            ));
        }
    }
    for iss in &plan.dep_issues {
        warnings.push(format!("[DEP] {}", iss.message));
    }
    for sh in cx_core::services::workshop::cross_tier_dev_shadows(plan, scanned, local_override_files) {
        warnings.push(format!(
            "[DEV] {} ({}): shadows {} Override-tier file(s) (Dev tier 70M+ always overrides Override & server files)",
            sh.dev_title, sh.dev_uid, sh.shadowed_files
        ));
    }
    warnings
}

fn recompute_staged_plan_unlocked() {
    for attempt in 0..4u8 {
        let (epoch_before, scanned, user_cfg, pmode, dpmode, local_ovr, local_dev, scan_warnings) = {
            let g = state().lock();
            (
                g.plan_epoch,
                g.scanned_cache.clone(),
                g.user_cfg.clone(),
                g.priority_mode,
                g.dev_priority_mode,
                g.local_override_files.clone(),
                g.local_dev_files.clone(),
                g.scan_warnings.clone(),
            )
        };
        let new_plan = cx_core::services::workshop::build_mods_plan(
            &scanned,
            &user_cfg,
            pmode,
            dpmode,
            &local_ovr,
            &local_dev,
        );
        let new_warnings = build_warnings(&new_plan, &scanned, &local_ovr, &scan_warnings);
        drop(scanned);
        drop(user_cfg);
        drop(local_ovr);
        drop(local_dev);
        drop(scan_warnings);

        let (committed, drop_plan, drop_warnings) = {
            let mut g = state().lock();
            if attempt < 3 && g.plan_epoch != epoch_before {
                (false, Some(new_plan), Some(new_warnings))
            } else {
                let old_p = core::mem::replace(&mut g.plan, new_plan);
                let old_w = core::mem::replace(&mut g.warnings, new_warnings);
                (true, Some(old_p), Some(old_w))
            }
        };
        drop(drop_plan);
        drop(drop_warnings);
        if committed {
            break;
        }
    }
}

fn commit_hot_lookup_unlocked(commit_override: bool, commit_dev: bool) {
    let (ovr_idx, ovr_mode, dev_idx, dev_mode, local_buckets) = {
        let mut g = state().lock();
        if commit_override {
            g.committed_override_index = g.plan.override_index.clone();
            g.committed_priority_mode = g.priority_mode;
        }
        if commit_dev {
            g.committed_dev_index = g.plan.dev_index.clone();
            g.committed_dev_priority_mode = g.dev_priority_mode;
        }
        (
            g.committed_override_index.clone(),
            g.committed_priority_mode,
            g.committed_dev_index.clone(),
            g.committed_dev_priority_mode,
            g.local_bucket_files.clone(),
        )
    };
    let merged = cx_core::services::workshop::WorkshopIndex::merge_committed(&ovr_idx, &dev_idx);
    let has_excl = merged.has_any_keytable_exclusions();
    drop(ovr_idx);
    drop(dev_idx);
    let fresh = build_hot_lookup(merged, ovr_mode, dev_mode, local_buckets);
    HAS_KEYTABLE_EXCLUSIONS.store(has_excl, Ordering::Release);
    let old = swap_hot_lookup(fresh);
    retire_hot_lookup(old);
    drain_retired_hot_lookups(false);
}

#[cfg(test)]
fn recompute_plan_locked(rt: &mut WorkshopRuntime) {
    rt.plan = cx_core::services::workshop::build_mods_plan(
        &rt.scanned_cache,
        &rt.user_cfg,
        rt.priority_mode,
        rt.dev_priority_mode,
        &rt.local_override_files,
        &rt.local_dev_files,
    );
    rt.warnings = build_warnings(&rt.plan, &rt.scanned_cache, &rt.local_override_files, &rt.scan_warnings);
}

fn resolve_user_dir_str(exo_base: isize, fallback_cfg_dir: &str) -> String {
    if exo_base != 0 {
        let user_dir_ptr = unsafe { CExoBase::new(exo_base).user_dir() };
        if user_dir_ptr != 0 {
            let (dir_bytes, _) = unsafe { native::c_chars(user_dir_ptr as *const u8, 4096) };
            let s = native::decode_engine_path_to_utf8(dir_bytes);
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return String::from(trimmed);
            }
        }
    }
    String::from(fallback_cfg_dir.trim())
}

fn insert_winner_if_higher(
    out: &mut BTreeMap<(String, String), WinningResource>,
    key: (String, String),
    cand: WinningResource,
) {
    if let Some(cur) = out.get_mut(&key) {
        if cand.priority > cur.priority || cand.source_id == cur.source_id {
            *cur = cand;
        }
    } else {
        out.insert(key, cand);
    }
}

fn collect_tier_winning_resources_locked(
    rt: &WorkshopRuntime,
    tier: ModTier,
) -> BTreeMap<(String, String), WinningResource> {
    let mut out = BTreeMap::new();
    let is_win = cfg!(target_os = "windows");

    let (local_sub, local_prio, local_src, local_title, local_files, local_stats, mount_order) = match tier {
        ModTier::Override => (
            "override",
            LOCAL_OVERRIDE_PRIORITY,
            "local:override",
            "override/",
            &rt.local_override_files,
            &rt.local_override_stats,
            &rt.plan.override_mount_order,
        ),
        ModTier::Development => (
            "development",
            LOCAL_DEV_PRIORITY,
            "local:development",
            "development/",
            &rt.local_dev_files,
            &rt.local_dev_stats,
            &rt.plan.dev_mount_order,
        ),
    };

    let local_dir = if rt.user_dir.is_empty() {
        String::new()
    } else {
        join_path(&rt.user_dir, local_sub, is_win)
    };
    for fname in local_files {
        let local_excluded = match tier {
            ModTier::Override => rt.plan.index.is_local_override_excluded(fname),
            ModTier::Development => rt.plan.index.is_local_dev_excluded(fname),
        };
        if local_excluded {
            continue;
        }
        if let Some((stem, ext)) = split_stem_ext_lower(fname)
            && (ext_to_restype(&ext).is_some() || ext == "otf")
        {
            let (size_bytes, mtime_ns) = local_stats.get(fname).copied().unwrap_or((0, 0));
            let disk_path = if local_dir.is_empty() {
                fname.clone()
            } else {
                join_path(&local_dir, fname, is_win)
            };
            insert_winner_if_higher(
                &mut out,
                (stem, ext),
                WinningResource {
                    priority: local_prio,
                    source_id: String::from(local_src),
                    package_title: String::from(local_title),
                    disk_path,
                    size_bytes,
                    mtime_ns,
                },
            );
        }
    }

    let mut pkg_by_hash: BTreeMap<u64, &ScannedPackage> = BTreeMap::new();
    for p in &rt.scanned_cache {
        pkg_by_hash.insert(p.uid_hash, p);
    }
    let mut title_by_hash: BTreeMap<u64, &str> = BTreeMap::new();
    for m in &rt.plan.mods {
        title_by_hash.insert(m.id, m.display_title.as_str());
    }

    for uid_hash in mount_order {
        let Some(spec) = rt.plan.mount_specs.get(uid_hash) else {
            continue;
        };
        let Some(pkg) = pkg_by_hash.get(uid_hash) else {
            continue;
        };
        let title = title_by_hash
            .get(uid_hash)
            .copied()
            .filter(|s| !s.is_empty())
            .unwrap_or(&spec.uid);
        if pkg.is_archive {
            let mtime_ns = rt.archive_mtimes.get(&spec.disk_path).copied().unwrap_or(0);
            let size_bytes = pkg.archive_size_bytes;
            for f in &pkg.files {
                let key = format!("{}.{}", f.stem_lower, f.ext_lower);
                if rt.plan.index.is_archive_file_excluded(*uid_hash, &key) {
                    continue;
                }
                insert_winner_if_higher(
                    &mut out,
                    (f.stem_lower.clone(), f.ext_lower.clone()),
                    WinningResource {
                        priority: spec.priority,
                        source_id: spec.uid.clone(),
                        package_title: String::from(title),
                        disk_path: f.exact_disk_path.clone(),
                        size_bytes,
                        mtime_ns,
                    },
                );
            }
        } else {
            for f in &pkg.files {
                let in_tier_bucket = f.bucket == AliasBucket::Override
                    || (tier == ModTier::Development && f.bucket == AliasBucket::Development);
                if !in_tier_bucket {
                    continue;
                }
                let key = format!("{}.{}", f.stem_lower, f.ext_lower);
                if rt.plan.index.lookup_mod_override_key(*uid_hash, &key) != Some(f.exact_disk_path.as_str()) {
                    continue;
                }
                let mtime_ns = rt.pkg_file_mtimes.get(&f.exact_disk_path).copied().unwrap_or(0);
                insert_winner_if_higher(
                    &mut out,
                    (f.stem_lower.clone(), f.ext_lower.clone()),
                    WinningResource {
                        priority: spec.priority,
                        source_id: spec.uid.clone(),
                        package_title: String::from(title),
                        disk_path: f.exact_disk_path.clone(),
                        size_bytes: f.size_bytes,
                        mtime_ns,
                    },
                );
            }
        }
    }

    out
}

fn merge_winning_tiers(
    ovr: &BTreeMap<(String, String), WinningResource>,
    dev: &BTreeMap<(String, String), WinningResource>,
) -> BTreeMap<(String, String), WinningResource> {
    let mut out = ovr.clone();
    for (k, v) in dev {
        insert_winner_if_higher(&mut out, k.clone(), v.clone());
    }
    out
}

#[cfg(test)]
fn collect_winning_resources_locked(
    rt: &WorkshopRuntime,
) -> BTreeMap<(String, String), WinningResource> {
    let ovr = collect_tier_winning_resources_locked(rt, ModTier::Override);
    let dev = collect_tier_winning_resources_locked(rt, ModTier::Development);
    merge_winning_tiers(&ovr, &dev)
}

fn diff_winning_resources(
    before: &BTreeMap<(String, String), WinningResource>,
    after: &BTreeMap<(String, String), WinningResource>,
) -> Vec<HotReloadDispatchItem> {
    let mut out = Vec::new();
    for (key, cur) in after {
        let action = match before.get(key) {
            None => Some("added"),
            Some(prev) if prev.source_id != cur.source_id || prev.disk_path != cur.disk_path => {
                Some("swapped")
            }
            Some(prev) if prev.size_bytes != cur.size_bytes || prev.mtime_ns != cur.mtime_ns => {
                Some("modified")
            }
            _ => None,
        };
        if let Some(act) = action {
            out.push(HotReloadDispatchItem {
                resref_lower: key.0.clone(),
                ext_lower: key.1.clone(),
                package_name: cur.package_title.clone(),
                action: String::from(act),
            });
        }
    }
    for (key, prev) in before {
        if !after.contains_key(key) {
            out.push(HotReloadDispatchItem {
                resref_lower: key.0.clone(),
                ext_lower: key.1.clone(),
                package_name: prev.package_title.clone(),
                action: String::from("removed"),
            });
        }
    }
    out
}

fn collect_loose_files_in_dir(
    dir: &str,
    skip_archives: bool,
) -> (BTreeSet<String>, BTreeMap<String, (u64, i64)>) {
    let mut out = BTreeSet::new();
    let mut stats = BTreeMap::new();
    if dir.is_empty() {
        return (out, stats);
    }
    if let Some(entries) = fs_os::read_dir(dir) {
        for ent in entries {
            if ent.is_dir || is_ignored_file_name(&ent.name, &[]) {
                continue;
            }
            if let Some((stem, ext)) = split_stem_ext_lower(&ent.name) {
                if skip_archives && matches!(ext.as_str(), "hak" | "erf" | "mod" | "nwm") {
                    continue;
                }
                let key = format!("{stem}.{ext}");
                out.insert(key.clone());
                stats.insert(key, (ent.size, ent.mtime_ns));
            }
        }
    }
    (out, stats)
}

fn read_local_description(path: &str) -> String {
    let Some(bytes) = fs_os::read_file_bytes(path, MAX_LOCAL_DESC_FILE_BYTES) else {
        return String::new();
    };
    let text = String::from_utf8_lossy(&bytes);
    clean_steam_description(&text, MAX_LOCAL_DESC_CLEAN_BYTES)
}

fn read_local_tags(path: &str) -> String {
    let Some(bytes) = fs_os::read_file_bytes(path, MAX_LOCAL_TAGS_FILE_BYTES) else {
        return String::new();
    };
    let text = String::from_utf8_lossy(&bytes);
    let mut tags: Vec<String> = Vec::new();
    for part in text.split([',', '\r', '\n']) {
        let trimmed = part.trim();
        if !trimmed.is_empty() && !tags.iter().any(|t| t.eq_ignore_ascii_case(trimmed)) {
            tags.push(String::from(trimmed));
        }
    }
    tags.join(", ")
}

fn read_package_manifest(pkg_dir: &str) -> (bool, Option<ModManifest>) {
    let is_win = cfg!(target_os = "windows");
    let toml_path = join_path(pkg_dir, "cx-mod.toml", is_win);
    if let Some(bytes) = fs_os::read_file_bytes(&toml_path, MAX_MANIFEST_BYTES)
        && let Ok(txt) = core::str::from_utf8(&bytes)
    {
        match parse_cx_mod_toml(txt) {
            Ok(m) => return (true, Some(m)),
            Err(err) => global_info(&format!("Mods: invalid {toml_path}: {err}")),
        }
    }
    let json_path = join_path(pkg_dir, "manifest.json", is_win);
    if let Some(bytes) = fs_os::read_file_bytes(&json_path, MAX_MANIFEST_BYTES)
        && let Ok(txt) = core::str::from_utf8(&bytes)
    {
        match parse_manifest_json(txt) {
            Ok(m) => return (true, Some(m)),
            Err(err) => global_info(&format!("Mods: invalid {json_path}: {err}")),
        }
    }
    (false, None)
}

/// Reject UNC/network/device paths and arbitrary filesystem traversal in `.git` `gitdir:` pointers.
/// Only relative paths staying inside `pkg_dir` (no `..` escape) or local `.git/worktrees/` / `.git/modules/`
/// targets without UNC/device prefixes are accepted.
fn resolve_safe_gitdir(pkg_dir: &str, target: &str, is_win: bool) -> Option<String> {
    let t = target.trim();
    if t.is_empty() || t.as_bytes().contains(&0) {
        return None;
    }
    let bytes = t.as_bytes();
    // Always reject UNC, NT device, and Windows root-relative prefixes on every OS so SMB/Net-NTLMv2 leaks cannot happen.
    if (bytes.len() >= 2 && matches!((bytes[0], bytes[1]), (b'/', b'/') | (b'\\', b'\\') | (b'/', b'\\') | (b'\\', b'/')))
        || t.starts_with(r"\??\")
    {
        return None;
    }
    let is_abs = if is_win {
        if bytes[0] == b'/' || bytes[0] == b'\\' {
            return None;
        }
        bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && (bytes[2] == b'\\' || bytes[2] == b'/')
    } else {
        bytes[0] == b'/'
    };
    let is_local_git_meta = |p: &str| {
        let norm = p.replace('\\', "/");
        norm.contains("/.git/worktrees/") || norm.contains("/.git/modules/")
    };
    let has_parent_escape = t.split(['/', '\\']).any(|seg| seg == "..");
    if is_abs {
        // An absolute target must name a worktree/submodule dir itself, never climb out of one with `..`.
        if has_parent_escape || !is_local_git_meta(t) {
            return None;
        }
        return Some(String::from(t));
    }
    let joined = join_path(pkg_dir, t, is_win);
    if !has_parent_escape {
        return Some(joined);
    }
    // Allow relative `../.../.git/worktrees/...` or `../.../.git/modules/...` only for local dev worktrees/submodules.
    if is_local_git_meta(&joined) {
        Some(joined)
    } else {
        None
    }
}

fn read_git_branch(pkg_dir: &str) -> String {
    let is_win = cfg!(target_os = "windows");
    let dot_git = join_path(pkg_dir, ".git", is_win);
    if fs_os::is_dir(&dot_git) {
        let head = join_path(&dot_git, "HEAD", is_win);
        if let Some(bytes) = fs_os::read_file_bytes(&head, 4096)
            && let Ok(s) = core::str::from_utf8(&bytes)
            && let Some(b) = parse_git_head(s)
        {
            return b;
        }
    } else if fs_os::path_exists(&dot_git)
        && let Some(ptr_bytes) = fs_os::read_file_bytes(&dot_git, 4096)
        && let Ok(ptr_str) = core::str::from_utf8(&ptr_bytes)
        && let Some(target_gitdir) = parse_gitdir_pointer(ptr_str)
        && let Some(resolved) = resolve_safe_gitdir(pkg_dir, &target_gitdir, is_win)
    {
        let head = join_path(&resolved, "HEAD", is_win);
        if let Some(bytes) = fs_os::read_file_bytes(&head, 4096)
            && let Ok(s) = core::str::from_utf8(&bytes)
            && let Some(b) = parse_git_head(s)
        {
            return b;
        }
    }
    String::new()
}

fn join_rel(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        String::from(name)
    } else {
        format!("{prefix}/{name}")
    }
}

fn classify_pkg_rel_file(
    pkg_dir: &str,
    full_path: &str,
    is_workshop: bool,
    recursive: bool,
    extra_ignore: &[String],
    size_bytes: u64,
) -> Option<ScannedFile> {
    let rel = rel_path_under(pkg_dir, full_path, "");
    if rel.is_empty() || is_ignored_rel_path(&rel, extra_ignore) {
        return None;
    }
    let parts: Vec<&str> = rel.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        return None;
    }
    let leaf = parts[parts.len() - 1];
    let (stem_lower, ext_lower) = split_stem_ext_lower(leaf)?;
    if !is_bucket_nwn_resource_ext(&ext_lower) {
        return None;
    }
    if parts.len() == 1 {
        if is_workshop || matches!(ext_lower.as_str(), "hak" | "erf" | "mod" | "nwm") {
            return None;
        }
        return Some(ScannedFile {
            bucket: AliasBucket::Override,
            rel_depth: 0,
            stem_lower,
            ext_lower,
            exact_disk_path: String::from(full_path),
            had_uppercase: leaf.bytes().any(|b| b.is_ascii_uppercase()),
            had_nested_subdir: false,
            size_bytes,
        });
    }
    if parts[..parts.len() - 1].iter().any(|d| is_ignored_dir_name(d)) {
        return None;
    }
    let (bucket, rel_depth) = if let Some(b) = AliasBucket::from_subdir_name(parts[0]) {
        let allow_recurse = match b {
            AliasBucket::Override | AliasBucket::Portraits | AliasBucket::Music | AliasBucket::Ambient => recursive,
            _ => false,
        };
        let rd = (parts.len() - 2) as u8;
        if (rd > 0 && !allow_recurse) || rd > MAX_MOD_SCAN_DEPTH {
            return None;
        }
        (b, rd)
    } else if !is_workshop && recursive {
        let rd = (parts.len() - 1) as u8;
        if rd > MAX_MOD_SCAN_DEPTH {
            return None;
        }
        (AliasBucket::Override, rd)
    } else {
        return None;
    };
    Some(ScannedFile {
        bucket,
        rel_depth,
        stem_lower,
        ext_lower,
        exact_disk_path: String::from(full_path),
        had_uppercase: leaf.bytes().any(|b| b.is_ascii_uppercase()),
        had_nested_subdir: rel_depth > 0,
        size_bytes,
    })
}

#[allow(clippy::too_many_arguments)]
fn scan_bucket_dir(
    dir: &str,
    rel_prefix: &str,
    bucket: AliasBucket,
    depth: u8,
    allow_recurse: bool,
    extra_ignore: &[String],
    visited: &mut BTreeSet<String>,
    out_files: &mut Vec<ScannedFile>,
    out_mtimes: &mut BTreeMap<String, i64>,
    hint_candidates: &mut Vec<String>,
) {
    let is_win = cfg!(target_os = "windows");
    if depth > MAX_MOD_SCAN_DEPTH {
        return;
    }
    let canon = dedup_key(&fs_os::canonicalize_dir(dir), is_win);
    if !visited.insert(canon) {
        return;
    }
    let Some(entries) = fs_os::read_dir(dir) else {
        return;
    };
    for ent in entries {
        let rel = join_rel(rel_prefix, &ent.name);
        if ent.is_dir {
            if !allow_recurse || depth >= MAX_MOD_SCAN_DEPTH || is_ignored_dir_name(&ent.name) {
                continue;
            }
            let full = join_path(dir, &ent.name, is_win);
            scan_bucket_dir(
                &full,
                &rel,
                bucket,
                depth + 1,
                true,
                extra_ignore,
                visited,
                out_files,
                out_mtimes,
                hint_candidates,
            );
            continue;
        }
        if is_ignored_rel_path(&rel, extra_ignore) {
            continue;
        }
        let Some((stem_lower, ext_lower)) = split_stem_ext_lower(&ent.name) else {
            continue;
        };
        if !is_bucket_nwn_resource_ext(&ext_lower) {
            continue;
        }
        let full = join_path(dir, &ent.name, is_win);
        if matches!(ext_lower.as_str(), "mod" | "nwm" | "hak")
            && let Some((orig_stem, _)) = ent.name.rsplit_once('.')
            && !orig_stem.is_empty()
        {
            hint_candidates.push(String::from(orig_stem));
        }
        let had_uppercase = ent.name.bytes().any(|b| b.is_ascii_uppercase());
        out_mtimes.insert(full.clone(), ent.mtime_ns);
        out_files.push(ScannedFile {
            bucket,
            rel_depth: depth,
            stem_lower,
            ext_lower,
            exact_disk_path: full,
            had_uppercase,
            had_nested_subdir: depth > 0,
            size_bytes: ent.size,
        });
    }
}

struct ScannedFolderResult {
    files: Vec<ScannedFile>,
    file_mtimes: BTreeMap<String, i64>,
    hints: Vec<String>,
    misplaced_root_files: u32,
    local_description: String,
    local_tags: String,
    has_manifest: bool,
    manifest: Option<ModManifest>,
    git_branch: String,
}

fn scan_package_folder(
    mod_dir: &str,
    source_kind: ModSourceKind,
    recursive: bool,
) -> ScannedFolderResult {
    let is_win = cfg!(target_os = "windows");
    let (has_manifest, manifest) = read_package_manifest(mod_dir);
    let extra_ignore: Vec<String> = manifest
        .as_ref()
        .map(|m| m.ignore.clone())
        .unwrap_or_default();
    let is_workshop = matches!(
        source_kind,
        ModSourceKind::WorkshopAcf | ModSourceKind::WorkshopScan | ModSourceKind::WorkshopOrphan
    );
    // Untrusted Steam Workshop packages never get `.git` inspection (prevents gitdir pointer abuse).
    let git_branch = if is_workshop {
        String::new()
    } else {
        read_git_branch(mod_dir)
    };

    let mut files = Vec::new();
    let mut file_mtimes = BTreeMap::new();
    let mut hints = Vec::new();
    let mut misplaced_root_files = 0u32;
    let mut local_description = String::new();
    let mut local_tags = String::new();

    if let Some(top_entries) = fs_os::read_dir(mod_dir) {
        let mut visited_loose = BTreeSet::new();
        for sub in top_entries {
            let sub_path = join_path(mod_dir, &sub.name, is_win);
            if sub.is_dir {
                if is_ignored_dir_name(&sub.name) {
                    continue;
                }
                if let Some(bucket) = AliasBucket::from_subdir_name(&sub.name) {
                    let allow_recurse = match bucket {
                        AliasBucket::Override | AliasBucket::Portraits | AliasBucket::Music | AliasBucket::Ambient => recursive,
                        _ => false,
                    };
                    let mut visited = BTreeSet::new();
                    scan_bucket_dir(
                        &sub_path,
                        &sub.name,
                        bucket,
                        0,
                        allow_recurse,
                        &extra_ignore,
                        &mut visited,
                        &mut files,
                        &mut file_mtimes,
                        &mut hints,
                    );
                } else if !is_workshop && recursive {
                    // Non-Workshop packages (git repos, unpacked Dev/Override folders) can nest shaders/textures cleanly.
                    scan_bucket_dir(
                        &sub_path,
                        &sub.name,
                        AliasBucket::Override,
                        1,
                        true,
                        &extra_ignore,
                        &mut visited_loose,
                        &mut files,
                        &mut file_mtimes,
                        &mut hints,
                    );
                }
            } else if sub.name.eq_ignore_ascii_case("description.txt") && local_description.is_empty() {
                local_description = read_local_description(&sub_path);
            } else if (sub.name.eq_ignore_ascii_case("tags.txt")
                || sub.name.eq_ignore_ascii_case("tags.txt.txt"))
                && local_tags.is_empty()
            {
                local_tags = read_local_tags(&sub_path);
            } else if !is_ignored_rel_path(&sub.name, &extra_ignore) {
                if is_workshop {
                    if is_misplaced_root_nwn_file(&sub.name) {
                        misplaced_root_files = misplaced_root_files.saturating_add(1);
                    }
                } else if let Some((stem_lower, ext_lower)) = split_stem_ext_lower(&sub.name)
                    && is_bucket_nwn_resource_ext(&ext_lower)
                    && !matches!(ext_lower.as_str(), "hak" | "erf" | "mod" | "nwm")
                {
                    let had_uppercase = sub.name.bytes().any(|b| b.is_ascii_uppercase());
                    file_mtimes.insert(sub_path.clone(), sub.mtime_ns);
                    files.push(ScannedFile {
                        bucket: AliasBucket::Override,
                        rel_depth: 0,
                        stem_lower,
                        ext_lower,
                        exact_disk_path: sub_path,
                        had_uppercase,
                        had_nested_subdir: false,
                        size_bytes: sub.size,
                    });
                }
            }
        }
    }

    ScannedFolderResult {
        files,
        file_mtimes,
        hints,
        misplaced_root_files,
        local_description,
        local_tags,
        has_manifest,
        manifest,
        git_branch,
    }
}

fn scan_archive_package(
    archive_path: &str,
    uid: String,
    tier: ModTier,
    source_kind: ModSourceKind,
    display_name: String,
    archive_restype: u16,
    file_size: u64,
) -> (ScannedPackage, i64) {
    let mtime_ns = fs_os::file_mtime_ns(archive_path).unwrap_or(0);
    let mut files = Vec::new();
    if let Some(hdr_bytes) = fs_os::read_file_range(archive_path, 0, ERF_HEADER_SIZE)
        && let Some(hdr) = parse_erf_header(&hdr_bytes)
        && hdr.entry_count > 0
    {
        let want = (hdr.entry_count as usize)
            .saturating_mul(hdr.key_entry_size)
            .min(MAX_ERF_KEY_BYTES);
        if let Some(key_bytes) =
            fs_os::read_file_range(archive_path, hdr.offset_to_key_list as u64, want)
        {
            for ke in parse_erf_key_list_with_stride(&key_bytes, hdr.entry_count, hdr.key_entry_size) {
                if let Some(ext_lower) = restype_to_ext(ke.res_type) {
                    files.push(ScannedFile {
                        bucket: AliasBucket::Override,
                        rel_depth: 0,
                        stem_lower: ke.resref_lower,
                        ext_lower: String::from(ext_lower),
                        exact_disk_path: String::from(archive_path),
                        had_uppercase: false,
                        had_nested_subdir: false,
                        size_bytes: 0,
                    });
                }
            }
        }
    }
    let uid_hash = mod_uid_hash(&uid);
    let pkg = ScannedPackage {
        uid,
        uid_hash,
        steam_id: 0,
        tier,
        source_kind,
        is_archive: true,
        archive_restype,
        archive_size_bytes: file_size,
        has_manifest: false,
        manifest: None,
        git_branch: String::new(),
        install_path: String::from(archive_path),
        acf_present_for_root: false,
        acf_installed: None,
        acf_time_updated: 0,
        hint_title: display_name,
        local_description: String::from("Mounted HAK/ERF archive"),
        local_tags: String::from("archive"),
        files,
        misplaced_root_files: 0,
        userpatch_index: None,
    };
    (pkg, mtime_ns)
}

fn resolve_patch_dir(exo_base: isize, user_dir: &str, is_win: bool) -> String {
    if exo_base != 0 {
        let alias_list = unsafe { CExoBase::new(exo_base).alias_list() };
        if !alias_list.is_null() {
            let key_exo = OwnedExoString::new(b"PATCH");
            let path_ptr = unsafe { alias_list.alias_get_path(key_exo.as_isize(), 0) };
            drop(key_exo);
            if let Some(ptr) = path_ptr
                && ptr != 0
            {
                let (bytes, cut) = unsafe { native::read_exo_bytes(ptr as *const u8, 4096) };
                if !cut && !bytes.is_empty() {
                    let decoded = native::decode_engine_path_to_utf8(bytes);
                    let norm = normalize_path(&decoded, is_win);
                    if !norm.is_empty() {
                        return norm;
                    }
                }
            }
        }
    }
    let nwn_ini = join_path(user_dir, "nwn.ini", is_win);
    if let Some(bytes) = fs_os::read_file_bytes(&nwn_ini, MAX_MANIFEST_BYTES)
        && let Some(raw_alias) = parse_nwn_ini_alias(&bytes, "PATCH")
        && let Some(resolved) = resolve_nwn_ini_alias_dir(user_dir, &raw_alias, is_win)
    {
        return resolved;
    }
    join_path(user_dir, "patch", is_win)
}

fn find_file_case_insensitive_posix(path: &str) -> Option<(String, u64)> {
    let pdir = parent_dir(path, false)?;
    let want_leaf = base_name(path);
    if want_leaf.is_empty() {
        return None;
    }
    let entries = fs_os::read_dir(&pdir)?;
    for ent in entries {
        if !ent.is_dir && ent.name.eq_ignore_ascii_case(want_leaf) {
            return Some((join_path(&pdir, &ent.name, false), ent.size));
        }
    }
    None
}

fn resolve_userpatch_archive(
    patch_dir: &str,
    raw_val: &str,
    is_win: bool,
) -> Option<(String, u16, u64)> {
    let trimmed = raw_val.trim().trim_start_matches(['/', '\\']);
    if is_unsafe_userpatch_value(trimmed) {
        return None;
    }
    let rel_owned: String;
    let rel = if !is_win && trimmed.contains('\\') {
        rel_owned = trimmed.replace('\\', "/");
        rel_owned.as_str()
    } else {
        trimmed
    };
    let base = join_path(patch_dir, rel, is_win);
    if base.is_empty() {
        return None;
    }
    for &(ext, restype, expected_magic) in USERPATCH_PROBE_EXTS {
        let cand = format!("{base}.{ext}");
        let found = if let Some((_, sz)) = fs_os::file_stat(&cand) {
            Some((cand, sz))
        } else if !is_win {
            find_file_case_insensitive_posix(&cand)
        } else {
            None
        };
        if let Some((path, sz)) = found
            && let Some(hdr_bytes) = fs_os::read_file_range(&path, 0, ERF_HEADER_SIZE)
            && let Some(hdr) = parse_erf_header(&hdr_bytes)
            && &hdr.file_type == expected_magic
        {
            return Some((path, restype, sz));
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn scan_userpatch_ini(
    user_dir: &str,
    exo_base: isize,
    is_win: bool,
    seen_roots: &mut BTreeSet<String>,
    roots_found: &mut Vec<String>,
    seen_uids: &mut BTreeSet<String>,
    seen_paths: &mut BTreeSet<String>,
    out_pkgs: &mut Vec<ScannedPackage>,
    out_archive_mtimes: &mut BTreeMap<String, i64>,
    out_warnings: &mut Vec<String>,
) {
    let ini_path = join_path(user_dir, "userpatch.ini", is_win);
    let Some(bytes) = fs_os::read_file_bytes(&ini_path, MAX_VDF_BYTES) else {
        return;
    };
    let parsed = parse_userpatch_ini(&bytes);
    if let Some(gap_idx) = parsed.first_gap_index {
        for skipped in &parsed.skipped_after_gap {
            out_warnings.push(format!(
                "userpatch.ini: PatchFile{:03} ('{}') skipped because PatchFile{:03} is missing (NWN stops at the first gap)",
                skipped.index, skipped.raw_value, gap_idx
            ));
        }
    }
    if parsed.entries.is_empty() {
        return;
    }
    let patch_dir = resolve_patch_dir(exo_base, user_dir, is_win);
    if seen_roots.insert(dedup_key(&ini_path, is_win)) {
        roots_found.push(ini_path);
    }

    for entry in parsed.entries {
        if is_unsafe_userpatch_value(&entry.raw_value) {
            out_warnings.push(format!(
                "userpatch.ini: PatchFile{:03} ('{}') has an unsupported path and was skipped",
                entry.index, entry.raw_value
            ));
            continue;
        }
        let Some((file_path, restype, file_size)) =
            resolve_userpatch_archive(&patch_dir, &entry.raw_value, is_win)
        else {
            let trimmed = entry.raw_value.trim().trim_start_matches(['/', '\\']);
            let rel = if !is_win && trimmed.contains('\\') {
                trimmed.replace('\\', "/")
            } else {
                String::from(trimmed)
            };
            let literal = join_path(&patch_dir, &rel, is_win);
            if split_stem_ext_lower(&literal)
                .is_some_and(|(_, ext)| matches!(ext.as_str(), "hak" | "erf" | "mod" | "nwm" | "sav"))
                && fs_os::path_exists(&literal)
            {
                out_warnings.push(format!(
                    "userpatch.ini: PatchFile{:03} ('{}') includes a file extension — NWN appends .hak automatically; omit the extension in userpatch.ini",
                    entry.index, entry.raw_value
                ));
            } else {
                out_warnings.push(format!(
                    "userpatch.ini: PatchFile{:03} ('{}') was not found in {}",
                    entry.index, entry.raw_value, patch_dir
                ));
            }
            continue;
        };

        let dk = dedup_key(&file_path, is_win);
        if !seen_paths.insert(dk) {
            continue;
        }
        let leaf = base_name(&file_path);
        let base_slug = slugify_folder_name(leaf);
        let mut uid = format!("patch:{base_slug}");
        let mut suffix = 2u32;
        while !seen_uids.insert(uid.clone()) {
            uid = format!("patch:{base_slug}_{suffix}");
            suffix += 1;
        }
        let (mut pkg, mt) = scan_archive_package(
            &file_path,
            uid,
            ModTier::Override,
            ModSourceKind::UserPatchArchive,
            String::from(leaf),
            restype,
            file_size,
        );
        pkg.userpatch_index = Some(entry.index);
        pkg.local_description = format!("Mounted via userpatch.ini (PatchFile{:03})", entry.index);
        pkg.local_tags = String::from("userpatch, archive");
        out_archive_mtimes.insert(pkg.install_path.clone(), mt);
        out_pkgs.push(pkg);
    }
}

fn harvest_steam_titles_unlocked() -> (bool, Vec<(u64, String)>) {
    let steam = load_ptr_sym(&EXO_STEAM_SYM);
    if steam == 0 {
        return (false, Vec::new());
    }
    let orig_ptr = ORIG_STEAM_GET_SUBSCRIBED.load(Ordering::Acquire);
    if orig_ptr.is_null() {
        return (false, Vec::new());
    }

    let mut list_buf = AlignedExoArray::zeroed();
    let list_ptr = (&mut list_buf as *mut AlignedExoArray).cast::<c_void>();
    #[cfg(target_os = "windows")]
    unsafe {
        let orig = crate::services::read_trampoline::<GetSubscribedItemsWin64Fn>(&ORIG_STEAM_GET_SUBSCRIBED);
        if let Some(f) = orig {
            let _ = f(steam, list_ptr);
        }
    }
    #[cfg(not(target_os = "windows"))]
    unsafe {
        let orig = crate::services::read_trampoline::<GetSubscribedItemsItaniumFn>(&ORIG_STEAM_GET_SUBSCRIBED);
        if let Some(f) = orig {
            let _ = f(list_ptr, steam);
        }
    }

    let base = list_buf.0.items;
    let count = list_buf.0.count;
    let mut titles = Vec::new();
    if base != 0 && count > 0 && count <= 10_000 {
        let mods = CSteamInstalledMod::new(base);
        for i in 0..(count as usize) {
            let item = mods.at(i as isize);
            let id = unsafe { item.id() };
            let title_ptr = item.title_ptr();
            let (title_bytes, cut) = unsafe { native::read_exo_bytes(title_ptr.cast::<u8>(), 512) };
            if id != 0 && !cut && !title_bytes.is_empty() {
                let t = native::decode_engine_bytes_to_utf8(title_bytes);
                let trimmed = t.trim();
                if !trimmed.is_empty() {
                    titles.push((id, String::from(trimmed)));
                }
            }
        }
    }
    if base != 0
        && let Some(set_size) = crate::engine::engine_gen::fns::installed_mod_list_set_size()
    {
        unsafe { set_size(list_ptr as isize, 0) };
    }
    (true, titles)
}

fn scan_directory_source(
    root_dir: &str,
    tier: ModTier,
    folder_kind: ModSourceKind,
    archive_kind: Option<ModSourceKind>,
    uid_prefix: &str,
    recursive: bool,
    seen_uids: &mut BTreeSet<String>,
    seen_paths: &mut BTreeSet<String>,
    out_pkgs: &mut Vec<ScannedPackage>,
    out_pkg_mtimes: &mut BTreeMap<String, i64>,
    out_archive_mtimes: &mut BTreeMap<String, i64>,
) {
    let is_win = cfg!(target_os = "windows");
    let Some(mut entries) = fs_os::read_dir(root_dir) else {
        return;
    };
    entries.sort_by(|a, b| {
        a.is_dir
            .cmp(&b.is_dir)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
    for ent in entries {
        if ent.is_dir {
            if is_ignored_dir_name(&ent.name) {
                continue;
            }
            let dir_path = join_path(root_dir, &ent.name, is_win);
            let canon = dedup_key(&fs_os::canonicalize_dir(&dir_path), is_win);
            if !seen_paths.insert(canon) {
                continue;
            }
            let base_slug = slugify_folder_name(&ent.name);
            let mut uid = format!("{uid_prefix}{base_slug}");
            let mut suffix = 2u32;
            while !seen_uids.insert(uid.clone()) {
                uid = format!("{uid_prefix}{base_slug}_{suffix}");
                suffix += 1;
            }
            let scan = scan_package_folder(&dir_path, folder_kind, recursive);
            out_pkg_mtimes.extend(scan.file_mtimes);
            let uid_hash = mod_uid_hash(&uid);
            out_pkgs.push(ScannedPackage {
                uid,
                uid_hash,
                steam_id: 0,
                tier,
                source_kind: folder_kind,
                is_archive: false,
                archive_restype: 0,
                archive_size_bytes: 0,
                has_manifest: scan.has_manifest,
                manifest: scan.manifest,
                git_branch: scan.git_branch,
                install_path: dir_path,
                acf_present_for_root: false,
                acf_installed: None,
                acf_time_updated: 0,
                hint_title: ent.name,
                local_description: scan.local_description,
                local_tags: scan.local_tags,
                files: scan.files,
                misplaced_root_files: scan.misplaced_root_files,
                userpatch_index: None,
            });
        } else if let Some(akind) = archive_kind
            && !is_ignored_file_name(&ent.name, &[])
            && let Some((_, ext_lower)) = split_stem_ext_lower(&ent.name)
            && let Some(rt) = match ext_lower.as_str() {
                "hak" => Some(2061u16),
                "erf" => Some(9997u16),
                _ => None,
            }
        {
            let file_path = join_path(root_dir, &ent.name, is_win);
            let dk = dedup_key(&file_path, is_win);
            if !seen_paths.insert(dk) {
                continue;
            }
            let base_slug = slugify_folder_name(&ent.name);
            let mut uid = format!("{uid_prefix}{base_slug}");
            let mut suffix = 2u32;
            while !seen_uids.insert(uid.clone()) {
                uid = format!("{uid_prefix}{base_slug}_{suffix}");
                suffix += 1;
            }
            let (pkg, mt) = scan_archive_package(
                &file_path,
                uid,
                tier,
                akind,
                ent.name,
                rt,
                ent.size,
            );
            out_archive_mtimes.insert(pkg.install_path.clone(), mt);
            out_pkgs.push(pkg);
        }
    }
}

fn collect_local_bucket_files(
    user_dir: &str,
    exe_dir: &str,
) -> BTreeMap<AliasBucket, BTreeSet<String>> {
    let is_win = cfg!(target_os = "windows");
    let mut base_dirs: Vec<String> = Vec::new();
    if !user_dir.is_empty() {
        base_dirs.push(String::from(user_dir));
    }
    if !exe_dir.is_empty() {
        for rel in ["../..", "..", "."] {
            let root = cx_core::services::workshop::normalize_path(&join_path(exe_dir, rel, is_win), is_win);
            if root.is_empty() {
                continue;
            }
            let data_sub = join_path(&root, "data", is_win);
            if fs_os::is_dir(&data_sub) {
                base_dirs.push(data_sub);
            }
            base_dirs.push(root);
        }
    }
    let mut map: BTreeMap<AliasBucket, BTreeSet<String>> = BTreeMap::new();
    for bucket in AliasBucket::ALL {
        if bucket == AliasBucket::Override || bucket == AliasBucket::Development {
            continue;
        }
        let sub_label = bucket.as_label();
        let mut seen_dirs = BTreeSet::new();
        let mut names = BTreeSet::new();
        for base in &base_dirs {
            let sub = join_path(base, sub_label, is_win);
            if !fs_os::is_dir(&sub) {
                continue;
            }
            let key = dedup_key(&fs_os::canonicalize_dir(&sub), is_win);
            if !seen_dirs.insert(key) {
                continue;
            }
            if let Some(entries) = fs_os::read_dir(&sub) {
                for ent in entries {
                    if !ent.is_dir && !ent.name.is_empty() {
                        names.insert(ent.name.to_ascii_lowercase());
                    }
                }
            }
        }
        if !names.is_empty() {
            map.insert(bucket, names);
        }
    }
    map
}

fn has_steam_marker_in_dir(exe_dir: &str, is_win: bool) -> bool {
    if exe_dir.trim().is_empty() {
        return false;
    }
    let markers: &[&str] = if is_win {
        &["steam_api64.dll", "steam_appid.txt"]
    } else {
        &["libsteam_api.so", "libsteam_api64.so", "steam_appid.txt"]
    };
    markers
        .iter()
        .any(|m| fs_os::path_exists(&join_path(exe_dir, m, is_win)))
}

fn is_steam_install(exe_dir: &str, is_win: bool) -> bool {
    STEAM_UGC_SEEN.load(Ordering::Acquire)
        || cx_core::services::workshop::is_steam_exe_dir(exe_dir)
        || has_steam_marker_in_dir(exe_dir, is_win)
}

fn scan_disk_and_plan_unlocked() {
    let t0 = monotonic_ms();
    let is_win = cfg!(target_os = "windows");

    ensure_cfg_loaded_unlocked();

    for attempt in 0..3 {
        let (scan_epoch_start, cfg_dir, custom_path, recursive, steam_harvested, links, cached_user_dir, pmode, dpmode) = {
            let g = state().lock();
            (
                g.scan_epoch,
                g.cfg_dir.clone(),
                g.custom_path.clone(),
                g.recursive,
                g.steam_harvested,
                g.user_cfg.links.clone(),
                g.user_dir.clone(),
                g.priority_mode,
                g.dev_priority_mode,
            )
        };

        let exo_base = load_ptr_sym(&EXO_BASE_SYM);
        let user_dir = if !cached_user_dir.is_empty() {
            resolve_user_dir_str(exo_base, &cached_user_dir)
        } else {
            resolve_user_dir_str(exo_base, &cfg_dir)
        };

        let exe_dir = fs_os::current_exe_dir().unwrap_or_default();
        let steam_install = is_steam_install(&exe_dir, is_win);
        let has_custom_path = !custom_path.trim().is_empty();
        let candidates = if steam_install {
            let env = SteamEnv {
                is_windows: is_win,
                custom_path,
                exe_dir: exe_dir.clone(),
                home: fs_os::get_env("HOME").unwrap_or_default(),
                xdg_data_home: fs_os::get_env("XDG_DATA_HOME").unwrap_or_default(),
                program_files_x86: fs_os::get_env("ProgramFiles(x86)").unwrap_or_default(),
                program_files: fs_os::get_env("ProgramFiles").unwrap_or_default(),
                registry_steam_paths: if is_win {
                    fs_os::windows_steam_registry_paths()
                } else {
                    Vec::new()
                },
            };

            let steam_roots = cx_core::services::workshop::candidate_steam_roots(&env);
            let mut libraries: Vec<SteamLibrary> = Vec::new();
            let mut lib_seen = BTreeSet::new();
            for sroot in &steam_roots {
                for rel in ["steamapps/libraryfolders.vdf", "config/libraryfolders.vdf"] {
                    let vdf_path = join_path(sroot, rel, is_win);
                    if let Some(bytes) = fs_os::read_file_bytes(&vdf_path, MAX_VDF_BYTES) {
                        for lib in parse_library_folders(&bytes) {
                            let k = dedup_key(&lib.path, is_win);
                            if lib_seen.insert(k) {
                                libraries.push(lib);
                            }
                        }
                    }
                }
            }

            derive_workshop_candidates_for_session(&env, &libraries, true)
        } else if has_custom_path {
            let env = SteamEnv {
                is_windows: is_win,
                custom_path,
                ..SteamEnv::default()
            };
            derive_workshop_candidates_for_session(&env, &[], false)
        } else {
            if !STEAM_SKIP_LOGGED.swap(true, Ordering::AcqRel) {
                global_info("Mods: non-Steam install and workshop.path unset -- skipping Steam Workshop auto-discovery");
            }
            Vec::new()
        };
        let has_custom_steam = candidates
            .iter()
            .any(|c| c.source_label == "custom-steam" && fs_os::is_dir(&c.content_dir));
        let mut seen_roots = BTreeSet::new();
        let mut seen_uids = BTreeSet::new();
        let mut seen_paths = BTreeSet::new();
        let mut roots_found = Vec::new();
        let mut acf_found = 0u32;
        let mut scanned_pkgs = Vec::new();
        let mut pkg_file_mtimes = BTreeMap::new();
        let mut archive_mtimes = BTreeMap::new();
        let mut scan_warnings = Vec::new();

        for cand in candidates {
            if cand.source_label == "custom" && has_custom_steam {
                continue;
            }
            if !fs_os::is_dir(&cand.content_dir) {
                continue;
            }
        let canon_root = fs_os::canonicalize_dir(&cand.content_dir);
        let root_key = dedup_key(&canon_root, is_win);
        if !seen_roots.insert(root_key) {
            continue;
        }
        roots_found.push(canon_root.clone());

        let acf: Option<AppWorkshopManifest> = fs_os::read_file_bytes(&cand.acf_path, MAX_VDF_BYTES)
            .map(|b| {
                acf_found = acf_found.saturating_add(1);
                parse_appworkshop_acf(&b)
            });

        let Some(mut id_dirs) = fs_os::read_dir(&canon_root) else {
            continue;
        };
        id_dirs.sort_by(|a, b| {
            a.is_dir
                .cmp(&b.is_dir)
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
                .then_with(|| a.name.cmp(&b.name))
        });
        for ent in id_dirs {
            if !ent.is_dir || !ent.name.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            let Ok(id) = ent.name.parse::<u64>() else {
                continue;
            };
            let uid = format!("ws:{id}");
            if !seen_uids.insert(uid.clone()) {
                continue;
            }
            let mod_dir = join_path(&canon_root, &ent.name, is_win);
            let _ = seen_paths.insert(dedup_key(&fs_os::canonicalize_dir(&mod_dir), is_win));

            let acf_present_for_root = acf.as_ref().is_some_and(|a| a.has_installed_section);
            let acf_installed = acf.as_ref().and_then(|a| a.installed.get(&id).cloned());
            let acf_time_updated = acf
                .as_ref()
                .and_then(|a| a.details.get(&id).map(|d| d.time_updated))
                .unwrap_or(0);
            let source_kind = if acf_present_for_root {
                if acf_installed.is_some() {
                    ModSourceKind::WorkshopAcf
                } else {
                    ModSourceKind::WorkshopOrphan
                }
            } else {
                ModSourceKind::WorkshopScan
            };

            let scan = scan_package_folder(&mod_dir, source_kind, recursive);
            pkg_file_mtimes.extend(scan.file_mtimes);
            let hint_title = if scan.hints.len() == 1 {
                scan.hints.into_iter().next().unwrap_or_default()
            } else {
                String::new()
            };
            let uid_hash = mod_uid_hash(&uid);
            scanned_pkgs.push(ScannedPackage {
                uid,
                uid_hash,
                steam_id: id,
                tier: ModTier::Override,
                source_kind,
                is_archive: false,
                archive_restype: 0,
                archive_size_bytes: 0,
                has_manifest: scan.has_manifest,
                manifest: scan.manifest,
                git_branch: scan.git_branch,
                install_path: mod_dir,
                acf_present_for_root,
                acf_installed,
                acf_time_updated,
                hint_title,
                local_description: scan.local_description,
                local_tags: scan.local_tags,
                files: scan.files,
                misplaced_root_files: scan.misplaced_root_files,
                userpatch_index: None,
            });
        }
    }

    let mut local_override_files = BTreeSet::new();
    let mut local_override_stats = BTreeMap::new();
    let mut local_dev_files = BTreeSet::new();
    let mut local_dev_stats = BTreeMap::new();

    if !user_dir.is_empty() {
        let ovr_dir = join_path(&user_dir, "override", is_win);
        if fs_os::is_dir(&ovr_dir) {
            (local_override_files, local_override_stats) = collect_loose_files_in_dir(&ovr_dir, false);
            scan_directory_source(
                &ovr_dir,
                ModTier::Override,
                ModSourceKind::LocalOverrideFolder,
                None,
                "ovr:",
                recursive,
                &mut seen_uids,
                &mut seen_paths,
                &mut scanned_pkgs,
                &mut pkg_file_mtimes,
                &mut archive_mtimes,
            );
        }
        let mods_dir = join_path(&user_dir, "mods", is_win);
        if fs_os::is_dir(&mods_dir) {
            let canon = fs_os::canonicalize_dir(&mods_dir);
            if seen_roots.insert(dedup_key(&canon, is_win)) {
                roots_found.push(canon);
            }
            scan_directory_source(
                &mods_dir,
                ModTier::Override,
                ModSourceKind::LocalModsFolder,
                Some(ModSourceKind::LocalModsArchive),
                "mod:",
                recursive,
                &mut seen_uids,
                &mut seen_paths,
                &mut scanned_pkgs,
                &mut pkg_file_mtimes,
                &mut archive_mtimes,
            );
        }
        if !HOOKS_ACTIVE.load(Ordering::Acquire) || USERPATCH_INTERCEPTED.load(Ordering::Acquire) {
            scan_userpatch_ini(
                &user_dir,
                exo_base,
                is_win,
                &mut seen_roots,
                &mut roots_found,
                &mut seen_uids,
                &mut seen_paths,
                &mut scanned_pkgs,
                &mut archive_mtimes,
                &mut scan_warnings,
            );
        }
        let dev_dir = join_path(&user_dir, "development", is_win);
        if fs_os::is_dir(&dev_dir) {
            let canon = fs_os::canonicalize_dir(&dev_dir);
            if seen_roots.insert(dedup_key(&canon, is_win)) {
                roots_found.push(canon);
            }
            (local_dev_files, local_dev_stats) = collect_loose_files_in_dir(&dev_dir, true);
            scan_directory_source(
                &dev_dir,
                ModTier::Development,
                ModSourceKind::DevFolder,
                Some(ModSourceKind::DevArchive),
                "dev:",
                recursive,
                &mut seen_uids,
                &mut seen_paths,
                &mut scanned_pkgs,
                &mut pkg_file_mtimes,
                &mut archive_mtimes,
            );
        }
    }

    // Linked folders / archives ([links]).
    for link in links {
        let uid = link.uid();
        if !seen_uids.insert(uid.clone()) {
            continue;
        }
        let src_kind = match link.tier {
            ModTier::Override => ModSourceKind::LinkedOverride,
            ModTier::Development => ModSourceKind::LinkedDev,
        };
        if fs_os::is_dir(&link.path) {
            let scan = scan_package_folder(&link.path, src_kind, recursive);
            pkg_file_mtimes.extend(scan.file_mtimes);
            let uid_hash = mod_uid_hash(&uid);
            scanned_pkgs.push(ScannedPackage {
                uid,
                uid_hash,
                steam_id: 0,
                tier: link.tier,
                source_kind: src_kind,
                is_archive: false,
                archive_restype: 0,
                archive_size_bytes: 0,
                has_manifest: scan.has_manifest,
                manifest: scan.manifest,
                git_branch: scan.git_branch,
                install_path: link.path,
                acf_present_for_root: false,
                acf_installed: None,
                acf_time_updated: 0,
                hint_title: link.slug,
                local_description: scan.local_description,
                local_tags: scan.local_tags,
                files: scan.files,
                misplaced_root_files: scan.misplaced_root_files,
                userpatch_index: None,
            });
        } else if let Some((_, ext)) = split_stem_ext_lower(&link.path)
            && matches!(ext.as_str(), "hak" | "erf")
            && fs_os::path_exists(&link.path)
        {
            let rt = if ext == "hak" { 2061u16 } else { 9997u16 };
            let file_size = fs_os::file_stat(&link.path).map(|(_, sz)| sz).unwrap_or(0);
            let (pkg, mt) = scan_archive_package(&link.path, uid, link.tier, src_kind, link.slug, rt, file_size);
            archive_mtimes.insert(pkg.install_path.clone(), mt);
            scanned_pkgs.push(pkg);
        } else {
            let uid_hash = mod_uid_hash(&uid);
            scanned_pkgs.push(ScannedPackage {
                uid,
                uid_hash,
                steam_id: 0,
                tier: link.tier,
                source_kind: src_kind,
                is_archive: false,
                archive_restype: 0,
                archive_size_bytes: 0,
                has_manifest: false,
                manifest: None,
                git_branch: String::new(),
                install_path: link.path,
                acf_present_for_root: false,
                acf_installed: None,
                acf_time_updated: 0,
                hint_title: format!("{} (missing)", link.slug),
                local_description: String::from("Linked path was not found on disk"),
                local_tags: String::from("linked"),
                files: Vec::new(),
                misplaced_root_files: 0,
                userpatch_index: None,
            });
        }
    }

    let (did_harvest, harvested_titles) = if steam_install && !steam_harvested {
        harvest_steam_titles_unlocked()
    } else {
        (false, Vec::new())
    };

    let (cfg_for_plan, epoch_before, pending_write) = {
        let mut g = state().lock();
        let mut titles_updated = false;
        if did_harvest {
            g.steam_harvested = true;
            for (id, title) in &harvested_titles {
                let meta = SteamItemMeta {
                    id: *id,
                    title: title.clone(),
                    description: String::new(),
                    tags: String::new(),
                    time_updated: 0,
                };
                if set_steam_meta_cfg(&mut g.user_cfg, &meta) {
                    titles_updated = true;
                }
            }
        }
        let pending_write = if titles_updated {
            g.plan_epoch = g.plan_epoch.saturating_add(1);
            prepare_cfg_write_locked(&g)
        } else {
            None
        };
        (g.user_cfg.clone(), g.plan_epoch, pending_write)
    };
    flush_cfg_write(pending_write);

    let pre_plan = cx_core::services::workshop::build_mods_plan(
        &scanned_pkgs,
        &cfg_for_plan,
        pmode,
        dpmode,
        &local_override_files,
        &local_dev_files,
    );
    drop(cfg_for_plan);
    let pre_warnings = build_warnings(&pre_plan, &scanned_pkgs, &local_override_files, &scan_warnings);
    let pre_local_bucket_files = collect_local_bucket_files(&user_dir, &exe_dir);

    let (retry, need_recompute_plan, pre_boot, old_plan, old_warnings) = {
        let mut g = state().lock();
        if attempt < 2 && g.scan_epoch != scan_epoch_start {
            (true, false, false, Some(pre_plan), Some(pre_warnings))
        } else {
            if !user_dir.is_empty() {
                g.user_dir = user_dir;
            }
            g.local_override_files = local_override_files;
            g.local_override_stats = local_override_stats;
            g.local_dev_files = local_dev_files;
            g.local_dev_stats = local_dev_stats;
            g.local_bucket_files = pre_local_bucket_files;
            g.pkg_file_mtimes = pkg_file_mtimes;
            g.archive_mtimes = archive_mtimes;
            g.discovered_roots = roots_found;
            g.acf_found_count = acf_found;
            g.scanned_cache = scanned_pkgs;
            g.scan_warnings = scan_warnings;
            g.boot_scanned = true;
            let (need_recompute, drop_p, drop_w) = if g.plan_epoch == epoch_before
                && g.priority_mode == pmode
                && g.dev_priority_mode == dpmode
            {
                (
                    false,
                    Some(core::mem::replace(&mut g.plan, pre_plan)),
                    Some(core::mem::replace(&mut g.warnings, pre_warnings)),
                )
            } else {
                (true, Some(pre_plan), Some(pre_warnings))
            };
            g.scan_ms = monotonic_ms().saturating_sub(t0) as u32;
            (false, need_recompute, !g.has_mounted_override, drop_p, drop_w)
        }
    };
    drop(old_plan);
    drop(old_warnings);
    if retry {
        continue;
    }
    if need_recompute_plan {
        recompute_staged_plan_unlocked();
    }
    if pre_boot {
        commit_hot_lookup_unlocked(true, true);
    }
    break;
    }
}

#[inline]
fn ensure_boot_scanned_unlocked() {
    let already = { state().lock().boot_scanned };
    if !already {
        scan_disk_and_plan_unlocked();
    }
}

fn find_mount_disk_subdir(mod_dir: &str) -> String {
    let is_win = cfg!(target_os = "windows");
    if let Some(entries) = fs_os::read_dir(mod_dir) {
        for e in entries {
            if e.is_dir && e.name.eq_ignore_ascii_case("override") {
                return join_path(mod_dir, &e.name, is_win);
            }
        }
    }
    String::from(mod_dir)
}

unsafe extern "C" fn cx_keytable_filter(
    table: isize,
    resref_ptr: *const u8,
    res_type: u16,
) -> u8 {
    if !HAS_KEYTABLE_EXCLUSIONS.load(Ordering::Acquire) || table == 0 || resref_ptr.is_null() {
        return 1;
    }
    let Some(ext) = restype_to_ext(res_type) else {
        return 1;
    };
    let (name_bytes, cut) = unsafe {
        native::read_exo_bytes(CExoKeyTable::new(table).name_ptr().cast::<u8>(), 256)
    };
    if cut || name_bytes.is_empty() {
        return 1;
    }
    let Ok(name_str) = core::str::from_utf8(name_bytes) else {
        return 1;
    };
    let clean_prefix = name_str.split(':').next().unwrap_or("");
    if clean_prefix.is_empty() {
        return 1;
    }

    let mut key_buf = [0u8; 48];
    let mut n = 0usize;
    while n < ResRef::CHARS {
        let b = unsafe { *resref_ptr.add(n) };
        if b == 0 {
            break;
        }
        key_buf[n] = b.to_ascii_lowercase();
        n += 1;
    }
    if n == 0 {
        return 1;
    }
    key_buf[n] = b'.';
    n += 1;
    let ext_b = ext.as_bytes();
    if n + ext_b.len() > key_buf.len() {
        return 1;
    }
    key_buf[n..n + ext_b.len()].copy_from_slice(ext_b);
    n += ext_b.len();
    let Ok(key_str) = core::str::from_utf8(&key_buf[..n]) else {
        return 1;
    };

    let snap = Arc::clone(&*hot_index().lock());
    if clean_prefix.eq_ignore_ascii_case("OVERRIDE") {
        u8::from(!snap.index.is_local_override_excluded(key_str))
    } else if clean_prefix.eq_ignore_ascii_case("DEVELOPMENT") {
        u8::from(!snap.index.is_local_dev_excluded(key_str))
    } else if let Some(ParsedModAlias::ArchiveHash(uid_hash)) = parse_mod_alias(clean_prefix) {
        u8::from(!snap.index.is_archive_file_excluded(uid_hash, key_str))
    } else {
        1
    }
}

unsafe fn attach_local_keytable_filter(resman: isize) {
    let Some(rem_dir) = crate::engine::engine_gen::fns::res_man_remove_resource_directory() else {
        return;
    };
    let Some(add_dir) = crate::engine::engine_gen::fns::res_man_add_resource_directory() else {
        return;
    };
    let filter_addr = cx_keytable_filter as *const () as usize as isize;
    for (alias, priority, allow_dyn) in [
        ("OVERRIDE:", 12_000_000u32, 0i32),
        ("DEVELOPMENT:", 71_000_000u32, 1i32),
    ] {
        let exo = OwnedExoString::new(alias.as_bytes());
        let _ = unsafe { rem_dir(resman, exo.as_isize()) };
        let _ = unsafe { add_dir(resman, exo.as_isize(), priority, allow_dyn, filter_addr) };
    }
}

unsafe fn mount_tier_on_main(resman: isize, tier: ModTier) -> (usize, u32) {
    let hot_snap = Arc::clone(&*hot_index().lock());
    let (specs, files_cnt) = {
        let g = state().lock();
        let ids = match tier {
            ModTier::Override => &g.plan.override_mount_order,
            ModTier::Development => &g.plan.dev_mount_order,
        };
        let specs: Vec<(cx_core::services::workshop::MountSpec, bool)> = ids
            .iter()
            .filter_map(|h| {
                g.plan
                    .mount_specs
                    .get(h)
                    .cloned()
                    .map(|s| (s, hot_snap.index.is_archive_excluded(*h)))
            })
            .collect();
        let files_cnt = match tier {
            ModTier::Override => g.plan.mounted_override_files,
            ModTier::Development => g.plan.mounted_dev_files,
        };
        (specs, files_cnt)
    };
    drop(hot_snap);

    let exo_base = load_ptr_sym(&EXO_BASE_SYM);
    if exo_base == 0 || resman == 0 || specs.is_empty() {
        let mut g = state().lock();
        match tier {
            ModTier::Override => {
                g.mounted_override.clear();
                g.pending_apply = false;
            }
            ModTier::Development => {
                g.mounted_dev.clear();
            }
        }
        return (0, files_cnt);
    }

    let alias_list = unsafe { CExoBase::new(exo_base).alias_list() };
    let add_dir = crate::engine::engine_gen::fns::res_man_add_resource_directory();
    let add_erf = crate::engine::engine_gen::fns::res_man_add_encapsulated_resource_file();
    let add_kt = crate::engine::engine_gen::fns::res_man_add_key_table();
    let filter_addr = cx_keytable_filter as *const () as usize as isize;
    if alias_list.is_null() {
        return (0, files_cnt);
    }

    let allow_dyn = i32::from(tier == ModTier::Development);
    let mut mounted = Vec::with_capacity(specs.len());
    for (spec, archive_has_excl) in specs {
        if spec.is_archive {
            if spec.disk_path.is_empty() {
                continue;
            }
            let key_exo = OwnedExoString::new(spec.alias.as_bytes());
            let ok = if archive_has_excl {
                let Some(add_k) = add_kt else {
                    continue;
                };
                with_alias_call_str(spec.alias_key.as_bytes(), |a_ptr| {
                    with_alias_call_path(spec.disk_path.as_bytes(), |p_ptr| {
                        unsafe { alias_list.alias_add(a_ptr, p_ptr) };
                    });
                });
                unsafe { add_k(resman, spec.priority, key_exo.as_isize(), 3, allow_dyn, filter_addr) != 0 }
            } else {
                let Some(add_e) = add_erf else {
                    continue;
                };
                with_alias_call_str(spec.alias_key.as_bytes(), |a_ptr| {
                    with_alias_call_path(spec.disk_path.as_bytes(), |p_ptr| {
                        unsafe { alias_list.alias_add(a_ptr, p_ptr) };
                    });
                });
                unsafe { add_e(resman, key_exo.as_isize(), spec.priority) != 0 }
            };
            drop(key_exo);
            if !ok {
                global_info(&format!("Mods: failed to mount archive {}", spec.alias));
                with_alias_call_str(spec.alias_key.as_bytes(), |a_ptr| {
                    unsafe { alias_list.alias_delete(a_ptr) };
                });
                continue;
            }
            mounted.push(MountedEntry {
                alias_no_colon: spec.alias_key,
                alias_with_colon: spec.alias,
                is_archive: true,
            });
        } else {
            let Some(add_d) = add_dir else {
                continue;
            };
            let target_dir = find_mount_disk_subdir(&spec.disk_path);
            if target_dir.is_empty() {
                continue;
            }
            with_alias_call_str(spec.alias_key.as_bytes(), |a_ptr| {
                with_alias_call_path(target_dir.as_bytes(), |p_ptr| {
                    unsafe { alias_list.alias_add(a_ptr, p_ptr) };
                });
            });
            let key_exo = OwnedExoString::new(spec.alias.as_bytes());
            let ok = unsafe { add_d(resman, key_exo.as_isize(), spec.priority, allow_dyn, 0) != 0 };
            drop(key_exo);
            if !ok {
                global_info(&format!("Mods: failed to mount directory {}", spec.alias));
                with_alias_call_str(spec.alias_key.as_bytes(), |a_ptr| {
                    unsafe { alias_list.alias_delete(a_ptr) };
                });
                continue;
            }
            mounted.push(MountedEntry {
                alias_no_colon: spec.alias_key,
                alias_with_colon: spec.alias,
                is_archive: false,
            });
        }
    }

    let count = mounted.len();
    let mut g = state().lock();
    match tier {
        ModTier::Override => {
            g.mounted_override = mounted;
            g.pending_apply = false;
        }
        ModTier::Development => {
            g.mounted_dev = mounted;
        }
    }
    (count, files_cnt)
}

unsafe fn unmount_tier_on_main(resman: isize, tier: ModTier) {
    let old = {
        let mut g = state().lock();
        match tier {
            ModTier::Override => core::mem::take(&mut g.mounted_override),
            ModTier::Development => core::mem::take(&mut g.mounted_dev),
        }
    };
    if old.is_empty() {
        return;
    }

    let exo_base = load_ptr_sym(&EXO_BASE_SYM);
    let alias_list = if exo_base != 0 {
        unsafe { CExoBase::new(exo_base).alias_list() }
    } else {
        CExoAliasList::new(0)
    };
    let rem_dir = crate::engine::engine_gen::fns::res_man_remove_resource_directory();
    let rem_erf = crate::engine::engine_gen::fns::res_man_remove_encapsulated_resource_file();

    for entry in old {
        if resman != 0 {
            let key_exo = OwnedExoString::new(entry.alias_with_colon.as_bytes());
            if entry.is_archive {
                if let Some(rem_e) = rem_erf {
                    let _ = unsafe { rem_e(resman, key_exo.as_isize(), 0) };
                }
            } else if let Some(rem_d) = rem_dir {
                let _ = unsafe { rem_d(resman, key_exo.as_isize()) };
            }
        }
        if !alias_list.is_null() {
            with_alias_call_str(entry.alias_no_colon.as_bytes(), |a_ptr| {
                unsafe { alias_list.alias_delete(a_ptr) };
            });
        }
    }
}

unsafe fn dump_cached_res(resman: isize, resref_lower: &str, restype: u16) {
    if resman == 0 || restype == 0xFFFF || resref_lower.is_empty() || resref_lower.len() > 16 {
        return;
    }
    let Some(get_key) = crate::engine::engine_gen::fns::res_man_get_key_entry() else {
        return;
    };
    let Some(res_dump) = crate::engine::engine_gen::fns::c_res_dump() else {
        return;
    };
    let mut rr = ResRef::of_bytes(resref_lower.as_bytes(), true);
    let mut table_out: isize = 0;
    let mut entry_out: isize = 0;
    let ok = unsafe { get_key(resman, &mut rr, restype, &mut table_out, &mut entry_out, 0) };
    if ok != 0 && entry_out != 0 {
        let cres = unsafe { CKeyTableEntry::new(entry_out).res() };
        if cres != 0 {
            unsafe { res_dump(cres, 1) };
        }
    }
}

fn enqueue_hot_reload_items_locked(items: Vec<HotReloadDispatchItem>) {
    if items.is_empty() {
        return;
    }
    let now_ms = monotonic_ms();
    let mut g = state().lock();
    for it in items {
        let file_label = if it.resref_lower == "*" && it.ext_lower == "dev_refresh" {
            String::from("(all live assets)")
        } else if it.resref_lower == "*" && it.ext_lower == "archive_refresh" {
            String::from("(archives refreshed)")
        } else {
            format!("{}.{}", it.resref_lower, it.ext_lower)
        };
        g.hot_reload_events.push(HotReloadEvent {
            timestamp_ms: now_ms,
            package_name: it.package_name.clone(),
            file_label,
            action: it.action.clone(),
        });
        g.hot_reload_outbox.push(it);
    }
    if g.hot_reload_events.len() > MAX_HOT_EVENTS_HISTORY {
        let drain_n = g.hot_reload_events.len() - MAX_HOT_EVENTS_HISTORY;
        g.hot_reload_events.drain(0..drain_n);
    }
}

unsafe fn dump_diff_on_main(resman: isize, items: &[HotReloadDispatchItem]) {
    let mut dumped = BTreeSet::new();
    for it in items {
        if it.resref_lower.is_empty() || it.resref_lower == "*" {
            continue;
        }
        if let Some(rt) = ext_to_restype(&it.ext_lower)
            && dumped.insert((it.resref_lower.clone(), rt))
        {
            unsafe { dump_cached_res(resman, &it.resref_lower, rt) };
        }
    }
}

fn collect_mounted_archive_mtimes_locked(
    rt: &WorkshopRuntime,
    tier_filter: Option<ModTier>,
) -> BTreeMap<String, i64> {
    let mut out = BTreeMap::new();
    for m in &rt.plan.mods {
        if m.mounted && m.is_archive && tier_filter.is_none_or(|t| m.tier == t) {
            let mt = rt.archive_mtimes.get(&m.install_path).copied().unwrap_or(0);
            out.insert(m.uid.clone(), mt);
        }
    }
    out
}

unsafe fn apply_dev_live_remount_on_main(resman: isize) {
    let forced = FORCE_DEV_REFRESH.swap(false, Ordering::AcqRel);
    let (before, prev_archives) = {
        let mut g = state().lock();
        g.dev_pending_changes.clear();
        HOT_RELOAD_PENDING.store(false, Ordering::Release);
        (
            merge_winning_tiers(&g.mounted_override_winning, &g.mounted_dev_winning),
            collect_mounted_archive_mtimes_locked(&g, Some(ModTier::Development)),
        )
    };
    unsafe { unmount_tier_on_main(resman, ModTier::Development) };
    scan_disk_and_plan_unlocked();
    commit_hot_lookup_unlocked(false, true);
    let (dev_cnt, dev_files) = unsafe { mount_tier_on_main(resman, ModTier::Development) };
    if let Some(update_dir) = crate::engine::engine_gen::fns::res_man_update_resource_directory() {
        let exo = OwnedExoString::new(b"DEVELOPMENT:");
        let _ = unsafe { update_dir(resman, exo.as_isize()) };
    }
    let (after, after_archives) = {
        let mut g = state().lock();
        let new_dev = collect_tier_winning_resources_locked(&g, ModTier::Development);
        let merged = merge_winning_tiers(&g.mounted_override_winning, &new_dev);
        g.mounted_dev_winning = new_dev;
        (merged, collect_mounted_archive_mtimes_locked(&g, Some(ModTier::Development)))
    };
    let mut diff = diff_winning_resources(&before, &after);
    unsafe { dump_diff_on_main(resman, &diff) };
    if prev_archives != after_archives {
        diff.push(HotReloadDispatchItem {
            resref_lower: String::from("*"),
            ext_lower: String::from("archive_refresh"),
            package_name: String::from("Archives"),
            action: String::from("refresh"),
        });
    }
    if diff.is_empty() && forced {
        diff.push(HotReloadDispatchItem {
            resref_lower: String::from("*"),
            ext_lower: String::from("dev_refresh"),
            package_name: String::from("Development"),
            action: String::from("refresh"),
        });
    }
    let diff_cnt = diff.len();
    enqueue_hot_reload_items_locked(diff);
    WATCH_RESYNC_NEEDED.store(true, Ordering::Release);
    if let Some(cb) = unsafe { crate::services::read_trampoline::<ReloadCallbackFn>(&ON_RELOAD_CB) } {
        unsafe { cb() };
    }
    global_always(&format!(
        "Mods: Dev tier live remounted ({dev_cnt} package(s), {dev_files} file(s), {diff_cnt} changed asset(s))"
    ));
}

unsafe fn apply_hot_reload_on_main(resman: isize) {
    let changes: Vec<PendingDevChange> = {
        let mut g = state().lock();
        if g.dev_pending_changes.is_empty() {
            Vec::new()
        } else {
            core::mem::take(&mut g.dev_pending_changes)
                .into_values()
                .collect()
        }
    };
    if changes.is_empty() {
        return;
    }

    // Apply file metadata updates incrementally in-place; newly populated Dev packages,
    // non-mount bucket files, or exclusion changes escalate to `apply_dev_live_remount_on_main`.
    let (need_live_remount, plan_dirty, before, before_dev_excl) = {
        let mut g = state().lock();
        let before = merge_winning_tiers(&g.mounted_override_winning, &g.mounted_dev_winning);
        let before_dev_excl = (
            g.committed_dev_index.excluded_local_dev.clone(),
            g.committed_dev_index.archive_excluded_by_mod.clone(),
        );
        let recursive = g.recursive;
        let mounted_aliases: BTreeSet<String> = g
            .mounted_dev
            .iter()
            .map(|m| m.alias_with_colon.clone())
            .collect();
        let mut plan_dirty = false;
        let mut need_live_remount = false;
        for ch in &changes {
            if ch.is_dev_root {
                let key = format!("{}.{}", ch.resref_lower, ch.ext_lower);
                if ch.action == "removed" {
                    if g.local_dev_files.remove(&key) {
                        plan_dirty = true;
                    }
                    g.local_dev_stats.remove(&key);
                } else {
                    if g.local_dev_files.insert(key.clone()) {
                        plan_dirty = true;
                    }
                    g.local_dev_stats.insert(key, (ch.size_bytes, ch.mtime_ns));
                }
            } else if ch.is_archive {
                g.archive_mtimes.insert(ch.full_path.clone(), ch.mtime_ns);
            } else if !ch.full_path.is_empty() {
                if ch.action == "removed" {
                    g.pkg_file_mtimes.remove(&ch.full_path);
                    if let Some(pkg) = g.scanned_cache.iter_mut().find(|p| p.uid == ch.pkg_uid) {
                        if pkg.files.iter().any(|f| {
                            f.exact_disk_path == ch.full_path
                                && !matches!(f.bucket, AliasBucket::Override | AliasBucket::Development)
                        }) {
                            need_live_remount = true;
                        }
                        let old_len = pkg.files.len();
                        pkg.files.retain(|f| f.exact_disk_path != ch.full_path);
                        if pkg.files.len() != old_len {
                            plan_dirty = true;
                        }
                    }
                } else {
                    g.pkg_file_mtimes.insert(ch.full_path.clone(), ch.mtime_ns);
                    if let Some(pkg) = g.scanned_cache.iter_mut().find(|p| p.uid == ch.pkg_uid) {
                        if let Some(existing) = pkg.files.iter_mut().find(|f| f.exact_disk_path == ch.full_path) {
                            existing.size_bytes = ch.size_bytes;
                        } else {
                            let is_workshop = matches!(
                                pkg.source_kind,
                                ModSourceKind::WorkshopAcf
                                    | ModSourceKind::WorkshopScan
                                    | ModSourceKind::WorkshopOrphan
                            );
                            let extra_ignore: Vec<String> = pkg
                                .manifest
                                .as_ref()
                                .map(|m| m.ignore.clone())
                                .unwrap_or_default();
                            if let Some(sf) = classify_pkg_rel_file(
                                &pkg.install_path,
                                &ch.full_path,
                                is_workshop,
                                recursive,
                                &extra_ignore,
                                ch.size_bytes,
                            ) {
                                if !matches!(sf.bucket, AliasBucket::Override | AliasBucket::Development)
                                    || ch.alias_with_colon.is_empty()
                                    || !mounted_aliases.contains(&ch.alias_with_colon)
                                {
                                    need_live_remount = true;
                                }
                                pkg.files.push(sf);
                                plan_dirty = true;
                            }
                        }
                    }
                }
            }
        }
        (need_live_remount, plan_dirty, before, before_dev_excl)
    };
    if need_live_remount {
        unsafe { apply_dev_live_remount_on_main(resman) };
        return;
    }
    if plan_dirty {
        recompute_staged_plan_unlocked();
        let excl_changed = {
            let g = state().lock();
            g.plan.dev_index.excluded_local_dev != before_dev_excl.0
                || g.plan.dev_index.archive_excluded_by_mod != before_dev_excl.1
        };
        if excl_changed {
            unsafe { apply_dev_live_remount_on_main(resman) };
            return;
        }
        commit_hot_lookup_unlocked(false, true);
    }

    let diff = {
        let mut g = state().lock();
        let new_dev = collect_tier_winning_resources_locked(&g, ModTier::Development);
        let after = merge_winning_tiers(&g.mounted_override_winning, &new_dev);
        g.mounted_dev_winning = new_dev;
        diff_winning_resources(&before, &after)
    };

    let update_dir = crate::engine::engine_gen::fns::res_man_update_resource_directory();
    let update_erf = crate::engine::engine_gen::fns::res_man_update_encapsulated_resource_file();
    let mut updated_aliases = BTreeSet::new();

    for ch in &changes {
        if !ch.alias_with_colon.is_empty()
            && updated_aliases.insert((ch.alias_with_colon.clone(), ch.is_archive))
        {
            if ch.is_archive {
                if let Some(ue) = update_erf {
                    let exo = OwnedExoString::new(ch.alias_with_colon.as_bytes());
                    let _ = unsafe { ue(resman, exo.as_isize()) };
                }
            } else if let Some(ud) = update_dir {
                let exo = OwnedExoString::new(ch.alias_with_colon.as_bytes());
                let _ = unsafe { ud(resman, exo.as_isize()) };
            }
        }
        if ch.is_dev_root
            && updated_aliases.insert((String::from("DEVELOPMENT:"), false))
            && let Some(ud) = update_dir
        {
            let exo = OwnedExoString::new(b"DEVELOPMENT:");
            let _ = unsafe { ud(resman, exo.as_isize()) };
        }
    }

    unsafe { dump_diff_on_main(resman, &diff) };
    enqueue_hot_reload_items_locked(diff);
}

unsafe fn apply_reload_on_main_thread() {
    let resman = load_ptr_sym(&EXO_RESMAN_SYM);
    if resman == 0 {
        return;
    }

    let (before, prev_archives) = {
        let mut g = state().lock();
        g.dev_pending_changes.clear();
        HOT_RELOAD_PENDING.store(false, Ordering::Release);
        (
            merge_winning_tiers(&g.mounted_override_winning, &g.mounted_dev_winning),
            collect_mounted_archive_mtimes_locked(&g, None),
        )
    };
    FORCE_DEV_REFRESH.store(false, Ordering::Release);
    DEV_LIVE_REMOUNT_PENDING.store(false, Ordering::Release);

    unsafe { unmount_tier_on_main(resman, ModTier::Override) };
    unsafe { unmount_tier_on_main(resman, ModTier::Development) };
    scan_disk_and_plan_unlocked();
    commit_hot_lookup_unlocked(true, true);
    let (ovr_cnt, ovr_files) = unsafe { mount_tier_on_main(resman, ModTier::Override) };
    let (dev_cnt, dev_files) = unsafe { mount_tier_on_main(resman, ModTier::Development) };

    if let Some(update_dir) = crate::engine::engine_gen::fns::res_man_update_resource_directory() {
        for alias in ["OVERRIDE:", "DEVELOPMENT:"] {
            let exo = OwnedExoString::new(alias.as_bytes());
            let _ = unsafe { update_dir(resman, exo.as_isize()) };
        }
    }

    let (after, after_archives) = {
        let mut g = state().lock();
        let new_ovr = collect_tier_winning_resources_locked(&g, ModTier::Override);
        let new_dev = collect_tier_winning_resources_locked(&g, ModTier::Development);
        let merged = merge_winning_tiers(&new_ovr, &new_dev);
        g.mounted_override_winning = new_ovr;
        g.mounted_dev_winning = new_dev;
        (merged, collect_mounted_archive_mtimes_locked(&g, None))
    };
    let mut diff = diff_winning_resources(&before, &after);
    unsafe { dump_diff_on_main(resman, &diff) };
    if prev_archives != after_archives {
        diff.push(HotReloadDispatchItem {
            resref_lower: String::from("*"),
            ext_lower: String::from("archive_refresh"),
            package_name: String::from("Archives"),
            action: String::from("refresh"),
        });
    }
    let diff_cnt = diff.len();
    enqueue_hot_reload_items_locked(diff);
    WATCH_RESYNC_NEEDED.store(true, Ordering::Release);

    if let Some(cb) = unsafe { crate::services::read_trampoline::<ReloadCallbackFn>(&ON_RELOAD_CB) } {
        unsafe { cb() };
    }
    let summary = status_line();
    global_always(&format!(
        "Mods: live refresh applied ({ovr_cnt} override mod(s)/{ovr_files} files, {dev_cnt} dev pkg(s)/{dev_files} files, {diff_cnt} changed asset(s)); {summary}"
    ));
}

unsafe extern "C" fn on_frame_start(_ctx: usize) {
    if !HOOKS_ACTIVE.load(Ordering::Acquire) || !ENABLED_BOOT.load(Ordering::Acquire) {
        return;
    }
    if HAS_RETIRED_HOT.load(Ordering::Acquire) {
        drain_retired_hot_lookups(true);
    }
    let dev_remount = DEV_LIVE_REMOUNT_PENDING.load(Ordering::Acquire);
    let hot_reload = HOT_RELOAD_PENDING.load(Ordering::Acquire);
    let full_reload = RELOAD_REQUESTED.load(Ordering::Acquire);
    if !dev_remount && !hot_reload && !full_reload {
        return;
    }
    let resman = load_ptr_sym(&EXO_RESMAN_SYM);
    if resman == 0 {
        return;
    }
    if full_reload && RELOAD_REQUESTED.swap(false, Ordering::AcqRel) {
        unsafe { apply_reload_on_main_thread() };
        return;
    }
    if dev_remount && DEV_LIVE_REMOUNT_PENDING.swap(false, Ordering::AcqRel) {
        unsafe { apply_dev_live_remount_on_main(resman) };
        return;
    }
    if hot_reload && HOT_RELOAD_PENDING.swap(false, Ordering::AcqRel) {
        unsafe { apply_hot_reload_on_main(resman) };
    }
}

unsafe extern "C" fn on_setup_default_search_path(resman: isize) {
    let orig = unsafe { crate::services::read_trampoline::<ResManSetupDefaultSearchPathFn>(&ORIG_SETUP_SEARCH_PATH) };
    if !HOOKS_ACTIVE.load(Ordering::Acquire) || !ENABLED_BOOT.load(Ordering::Acquire) {
        if let Some(f) = orig {
            unsafe { f(resman) };
        }
        return;
    }

    let already_mounted = {
        let g = state().lock();
        !g.mounted_override.is_empty() || !g.mounted_dev.is_empty()
    };
    if already_mounted {
        unsafe {
            unmount_tier_on_main(resman, ModTier::Override);
            unmount_tier_on_main(resman, ModTier::Development);
        }
    }

    scan_disk_and_plan_unlocked();
    state().lock().has_mounted_override = true;
    commit_hot_lookup_unlocked(true, true);

    if let Some(f) = orig {
        unsafe { f(resman) };
    }

    unsafe { attach_local_keytable_filter(resman) };
    let _ = unsafe { mount_tier_on_main(resman, ModTier::Override) };
    let _ = unsafe { mount_tier_on_main(resman, ModTier::Development) };
    {
        let mut g = state().lock();
        g.mounted_override_winning = collect_tier_winning_resources_locked(&g, ModTier::Override);
        g.mounted_dev_winning = collect_tier_winning_resources_locked(&g, ModTier::Development);
    }
    WATCH_RESYNC_NEEDED.store(true, Ordering::Release);
    global_always(&status_line());
}

/// Intercept stock `userpatch.ini` (`PATCH:<entry>`, table kind 3, priority 13M band) mounts from
/// `SetupDefaultSearchPath` and `CClientExoAppInternal::AttachPatchFiles` so the Mod Manager owns
/// their load order, toggles, file pins, and live refresh cleanly without duplicate 13M key tables.
unsafe extern "C" fn on_add_key_table(
    resman: isize,
    priority: u32,
    alias: isize,
    table_kind: u32,
    allow_dyn: i32,
    filter_fn: isize,
) -> i32 {
    if HOOKS_ACTIVE.load(Ordering::Acquire)
        && ENABLED_BOOT.load(Ordering::Acquire)
        && USERPATCH_INTERCEPTED.load(Ordering::Acquire)
        && table_kind == 3
        && (13_000_000..14_000_000).contains(&priority)
        && alias != 0
    {
        let (raw, cut) = unsafe { native::read_exo_bytes(alias as *const u8, 256) };
        if !cut && raw.len() >= 6 && raw[..6].eq_ignore_ascii_case(b"PATCH:") {
            return 1;
        }
    }
    if let Some(orig) = unsafe { crate::services::read_slot::<ResManAddKeyTableFn>(&ORIG_ADD_KEY_TABLE) } {
        unsafe { orig(resman, priority, alias, table_kind, allow_dyn, filter_fn) }
    } else {
        0
    }
}

#[inline]
unsafe fn resolve_ext_lower_for(res_type: u16, leaf_bytes: &[u8], out: &mut [u8; 32]) -> (usize, bool) {
    if res_type != 0xFFFF {
        let exo_base = load_ptr_sym(&EXO_BASE_SYM);
        if exo_base != 0
            && let Some(ext_ptr) = unsafe { CExoBase::new(exo_base).exo_base_get_resource_extension(res_type) }
            && ext_ptr != 0
        {
            let (eb, cut) = unsafe { native::read_exo_bytes(ext_ptr as *const u8, 32) };
            if !cut && !eb.is_empty() && eb.len() <= out.len() {
                for (i, &b) in eb.iter().enumerate() {
                    out[i] = b.to_ascii_lowercase();
                }
                return (eb.len(), false);
            }
        }
    }
    if let Some(dot) = leaf_bytes.iter().rposition(|&b| b == b'.') {
        let ext = &leaf_bytes[dot + 1..];
        if !ext.is_empty() && ext.len() <= out.len() {
            for (i, &b) in ext.iter().enumerate() {
                out[i] = b.to_ascii_lowercase();
            }
            return (ext.len(), true);
        }
    }
    (0, false)
}

#[inline]
fn build_lookup_key<'a>(
    rem: &[u8],
    ext_str: &str,
    ext_from_leaf: bool,
    key_buf: &'a mut [u8; 240],
) -> Option<&'a str> {
    let stem_bytes = if ext_from_leaf {
        match rem.iter().rposition(|&b| b == b'.') {
            Some(dot) => &rem[..dot],
            None => rem,
        }
    } else {
        rem
    };
    if stem_bytes.is_empty() || stem_bytes.len() > 200 {
        return None;
    }
    let ext_bytes = ext_str.as_bytes();
    let key_len = stem_bytes.len() + 1 + ext_bytes.len();
    if key_len > key_buf.len() {
        return None;
    }
    for (i, &b) in stem_bytes.iter().enumerate() {
        key_buf[i] = b.to_ascii_lowercase();
    }
    key_buf[stem_bytes.len()] = b'.';
    key_buf[stem_bytes.len() + 1..key_len].copy_from_slice(ext_bytes);
    core::str::from_utf8(&key_buf[..key_len]).ok()
}

#[inline]
unsafe fn resolve_alias_path_impl(
    sret: *mut c_void,
    this: isize,
    name: isize,
    res_type: u16,
    forward_orig: impl FnOnce(*mut c_void, isize, isize, u16) -> *mut c_void,
) -> *mut c_void {
    if !HOOKS_ACTIVE.load(Ordering::Acquire) || !ENABLED_BOOT.load(Ordering::Acquire) || name == 0 {
        return forward_orig(sret, this, name, res_type);
    }
    let (raw_bytes, cut) = unsafe { native::read_exo_bytes(name as *const u8, 1024) };
    if cut || raw_bytes.is_empty() {
        return forward_orig(sret, this, name, res_type);
    }
    let Some(colon) = raw_bytes.iter().position(|&b| b == b':') else {
        return forward_orig(sret, this, name, res_type);
    };
    let Ok(prefix) = core::str::from_utf8(&raw_bytes[..colon]) else {
        return forward_orig(sret, this, name, res_type);
    };

    // Archive alias probe filter: CExoEncapsulatedFile::LoadHeader probes .mod/.nwm/.erf/.hak;
    // return disk path ONLY when res_type matches the archive's real container type, else empty string.
    if let Some(ParsedModAlias::ArchiveHash(uid_hash)) = parse_mod_alias(prefix) {
        let snap = Arc::clone(&*hot_index().lock());
        if let Some(exact) = snap.lookup_archive_path_bytes(uid_hash, res_type) {
            unsafe { init_preencoded_exo_path_at(sret, exact) };
        } else {
            unsafe { init_exo_at(sret, b"") };
        }
        return sret;
    }

    let mut rem = &raw_bytes[colon + 1..];
    while rem.starts_with(b"/") || rem.starts_with(b"\\") {
        rem = &rem[1..];
    }
    if rem.is_empty() {
        return forward_orig(sret, this, name, res_type);
    }

    let mut ext_buf = [0u8; 32];
    let (ext_len, ext_from_leaf) = unsafe { resolve_ext_lower_for(res_type, rem, &mut ext_buf) };
    if ext_len == 0 {
        return forward_orig(sret, this, name, res_type);
    }
    let ext_str = core::str::from_utf8(&ext_buf[..ext_len]).unwrap_or("");
    if ext_str.is_empty() {
        return forward_orig(sret, this, name, res_type);
    }

    let mut key_buf = [0u8; 240];
    let Some(key_str) = build_lookup_key(rem, ext_str, ext_from_leaf, &mut key_buf) else {
        return forward_orig(sret, this, name, res_type);
    };

    if let Some(parsed) = parse_mod_alias(prefix) {
        let snap = Arc::clone(&*hot_index().lock());
        if let Some(exact) = snap.lookup_parsed_alias_bytes(parsed, key_str) {
            unsafe { init_preencoded_exo_path_at(sret, exact) };
            return sret;
        }
        return forward_orig(sret, this, name, res_type);
    }

    if let Some(bucket) = AliasBucket::from_alias(prefix)
        && bucket != AliasBucket::Override
        && bucket != AliasBucket::Development
        && !is_user_writable_bucket(bucket)
    {
        let snap = Arc::clone(&*hot_index().lock());
        if snap.index.is_bucket_local_pinned(bucket, key_str) {
            return forward_orig(sret, this, name, res_type);
        }
        let Some((tier, ws_bytes)) = snap.lookup_bucket_bytes(bucket, key_str) else {
            return forward_orig(sret, this, name, res_type);
        };
        let mode = match tier {
            ModTier::Override => snap.priority_mode,
            ModTier::Development => snap.dev_priority_mode,
        };
        if snap.index.is_bucket_mod_pinned_over_local(bucket, key_str)
            || mode == PriorityMode::AboveOverride
        {
            unsafe { init_preencoded_exo_path_at(sret, ws_bytes) };
            return sret;
        }
        if snap
            .local_bucket_files
            .get(&bucket)
            .is_some_and(|set| set.contains(key_str))
        {
            return forward_orig(sret, this, name, res_type);
        }
        unsafe { init_preencoded_exo_path_at(sret, ws_bytes) };
        return sret;
    }

    forward_orig(sret, this, name, res_type)
}

#[inline]
const fn is_user_writable_bucket(bucket: AliasBucket) -> bool {
    matches!(
        bucket,
        AliasBucket::LocalVault | AliasBucket::DmVault | AliasBucket::ServerVault | AliasBucket::Database
    )
}

#[cfg(not(target_os = "windows"))]
#[inline]
unsafe fn forward_resolve_itanium(
    sret: *mut c_void,
    this: isize,
    name: isize,
    res_type: u16,
) -> *mut c_void {
    if let Some(orig) = unsafe { crate::services::read_trampoline::<ResolveFileNameItaniumFn>(&ORIG_RESOLVE_FILENAME) } {
        unsafe { orig(sret, this, name, res_type) }
    } else {
        if !sret.is_null() {
            unsafe { core::ptr::write_bytes(sret.cast::<u8>(), 0, 16) };
        }
        sret
    }
}

#[cfg(target_os = "windows")]
#[inline]
unsafe fn forward_resolve_win64(
    sret: *mut c_void,
    this: isize,
    name: isize,
    res_type: u16,
) -> *mut c_void {
    if let Some(orig) = unsafe { crate::services::read_trampoline::<ResolveFileNameWin64Fn>(&ORIG_RESOLVE_FILENAME) } {
        unsafe { orig(this, sret, name, res_type) }
    } else {
        if !sret.is_null() {
            unsafe { core::ptr::write_bytes(sret.cast::<u8>(), 0, 16) };
        }
        sret
    }
}

#[cfg(not(target_os = "windows"))]
unsafe extern "C" fn on_resolve_file_name_itanium(
    sret: *mut c_void,
    this: isize,
    name: isize,
    res_type: u16,
) -> *mut c_void {
    unsafe { resolve_alias_path_impl(sret, this, name, res_type, |r, t, n, rt| forward_resolve_itanium(r, t, n, rt)) }
}

#[cfg(target_os = "windows")]
unsafe extern "C" fn on_resolve_file_name_win64(
    this: isize,
    sret: *mut c_void,
    name: isize,
    res_type: u16,
) -> *mut c_void {
    unsafe { resolve_alias_path_impl(sret, this, name, res_type, |r, t, n, rt| forward_resolve_win64(r, t, n, rt)) }
}

unsafe fn ext_filter_for_res_type(exo_base: isize, res_type: u16) -> Option<String> {
    if res_type == 0xFFFF || exo_base == 0 {
        return None;
    }
    let ext_ptr = unsafe { CExoBase::new(exo_base).exo_base_get_resource_extension(res_type) }?;
    if ext_ptr == 0 {
        return None;
    }
    let (eb, cut) = unsafe { native::read_exo_bytes(ext_ptr as *const u8, 32) };
    if cut || eb.is_empty() {
        return None;
    }
    let s = core::str::from_utf8(eb).ok()?;
    Some(s.to_ascii_lowercase())
}

unsafe fn read_exo_array_lower_names(out_list: isize) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    if out_list == 0 {
        return set;
    }
    let hdr = core::ptr::with_exposed_provenance::<u8>(out_list as usize);
    let data = unsafe { core::ptr::read_unaligned(hdr.cast::<isize>()) };
    let count = unsafe { core::ptr::read_unaligned(hdr.add(8).cast::<i32>()) };
    if data == 0 || count <= 0 || count > 200_000 {
        return set;
    }
    for i in 0..(count as usize) {
        let elem = core::ptr::with_exposed_provenance::<u8>((data as usize) + i * 16);
        let (bytes, cut) = unsafe { native::read_exo_bytes(elem, 512) };
        if !cut && !bytes.is_empty() {
            let s = native::decode_engine_path_to_utf8(bytes);
            if !s.is_empty() {
                set.insert(s.to_ascii_lowercase());
            }
        }
    }
    set
}

#[repr(C)]
#[derive(Copy, Clone)]
struct RawExoStringSlot {
    buf: *mut u8,
    len: u32,
    _pad: [core::mem::MaybeUninit<u8>; 4],
}
const _: () = assert!(core::mem::size_of::<RawExoStringSlot>() == 16);

unsafe fn sort_exo_string_array(out_list: isize) {
    if out_list == 0 {
        return;
    }
    let hdr = core::ptr::with_exposed_provenance::<u8>(out_list as usize);
    let data = unsafe { core::ptr::read_unaligned(hdr.cast::<isize>()) };
    let count = unsafe { core::ptr::read_unaligned(hdr.add(8).cast::<i32>()) };
    if data == 0 || count <= 1 || count > 200_000 {
        return;
    }
    let n = count as usize;
    let base = core::ptr::with_exposed_provenance_mut::<RawExoStringSlot>(data as usize);
    let mut pairs: Vec<(String, RawExoStringSlot)> = Vec::with_capacity(n);
    for i in 0..n {
        let slot = unsafe { base.add(i) };
        let (bytes, _) = unsafe { native::read_exo_bytes(slot.cast::<u8>(), 512) };
        let key = native::decode_engine_path_to_utf8(bytes).to_ascii_lowercase();
        let raw = unsafe { core::ptr::read_unaligned(slot) };
        pairs.push((key, raw));
    }
    pairs.sort_by(|a, b| a.0.cmp(&b.0));
    for (i, (_, raw)) in pairs.into_iter().enumerate() {
        unsafe { core::ptr::write_unaligned(base.add(i), raw) };
    }
}

unsafe fn push_filename_list(
    list_add: crate::engine::engine_gen::fns::ExoStringListAddFn,
    out_list: isize,
    names: Vec<String>,
) {
    for name in names {
        let s = OwnedExoString::new(name.as_bytes());
        unsafe { list_add(out_list, s.as_isize()) };
        #[cfg(target_os = "windows")]
        s.drop_shell_only();
        #[cfg(not(target_os = "windows"))]
        drop(s);
    }
}

unsafe extern "C" fn on_get_dir_and_workshop_list(
    this: isize,
    out_list: isize,
    dir_alias: isize,
    res_type: u16,
    get_dirs: i32,
    sort: i32,
) -> i32 {
    let orig = unsafe { crate::services::read_trampoline::<ExoBaseGetDirAndWorkshopListFn>(&ORIG_GET_DIR_WORKSHOP_LIST) };
    if !HOOKS_ACTIVE.load(Ordering::Acquire) || !ENABLED_BOOT.load(Ordering::Acquire) || dir_alias == 0 {
        return match orig {
            Some(f) => unsafe { f(this, out_list, dir_alias, res_type, get_dirs, sort) },
            None => 0,
        };
    }

    let alias_owned = {
        let (raw, cut) = unsafe { native::read_exo_bytes(dir_alias as *const u8, 256) };
        if cut {
            String::new()
        } else {
            String::from_utf8_lossy(raw).into_owned()
        }
    };
    let clean_alias = alias_owned.trim_end_matches(':');

    if let Some(parsed) = parse_mod_alias(clean_alias) {
        if !matches!(parsed, ParsedModAlias::ArchiveHash(_))
            && get_dirs == 0
            && out_list != 0
            && let Some(list_add) = crate::engine::engine_gen::fns::exo_string_list_add()
        {
            let ext_filter = unsafe { ext_filter_for_res_type(this, res_type) };
            let names: Vec<String> = {
                let snap = Arc::clone(&*hot_index().lock());
                let target_hash = match parsed {
                    ParsedModAlias::Workshop(sid) => {
                        snap.index.steam_id_to_hash.get(&sid).copied().unwrap_or(sid)
                    }
                    ParsedModAlias::OverrideHash(h) | ParsedModAlias::DevHash(h) => h,
                    ParsedModAlias::ArchiveHash(h) => h,
                };
                snap.index
                    .mod_override_files(target_hash)
                    .iter()
                    .filter(|f| ext_filter.as_ref().is_none_or(|ext| &f.lower_ext == ext))
                    .map(|f| f.lower_name.clone())
                    .collect()
            };
            if !names.is_empty() {
                unsafe { push_filename_list(list_add, out_list, names) };
                if sort != 0 {
                    unsafe { sort_exo_string_array(out_list) };
                }
            }
        }
        #[cfg(target_os = "windows")]
        unsafe {
            native::destroy_exo_string(dir_alias as *mut c_void);
        }
        return 1;
    }

    let mut ret = match orig {
        Some(f) => unsafe { f(this, out_list, dir_alias, res_type, get_dirs, sort) },
        None => 0,
    };

    if get_dirs == 0
        && out_list != 0
        && let Some(bucket) = AliasBucket::from_alias(clean_alias)
        && bucket != AliasBucket::Override
        && bucket != AliasBucket::Development
        && !is_user_writable_bucket(bucket)
        && let Some(list_add) = crate::engine::engine_gen::fns::exo_string_list_add()
    {
        let ext_filter = unsafe { ext_filter_for_res_type(this, res_type) };
        let existing = unsafe { read_exo_array_lower_names(out_list) };
        let to_add: Vec<String> = {
            let snap = Arc::clone(&*hot_index().lock());
            snap.index
                .bucket_files(bucket)
                .iter()
                .filter(|f| ext_filter.as_ref().is_none_or(|ext| &f.lower_ext == ext))
                .filter(|f| !existing.contains(&f.lower_name))
                .map(|f| f.lower_name.clone())
                .collect()
        };
        if !to_add.is_empty() {
            unsafe { push_filename_list(list_add, out_list, to_add) };
            if sort != 0 {
                unsafe { sort_exo_string_array(out_list) };
            }
            ret |= 1;
        }
    }

    ret
}

unsafe extern "C" fn on_steam_resolve_workshop_filename(
    this: isize,
    filename: isize,
    res_type: u16,
    out_dir: isize,
) -> i32 {
    if HOOKS_ACTIVE.load(Ordering::Acquire) && ENABLED_BOOT.load(Ordering::Acquire) {
        return 0;
    }
    if let Some(orig) = unsafe { crate::services::read_trampoline::<SteamResolveWorkshopFilenameFn>(&ORIG_STEAM_RESOLVE_FILENAME) } {
        unsafe { orig(this, filename, res_type, out_dir) }
    } else {
        0
    }
}

#[cfg(not(target_os = "windows"))]
unsafe extern "C" fn on_get_workshop_paths_itanium(
    sret: *mut c_void,
    this: isize,
    alias: isize,
) -> *mut c_void {
    if HOOKS_ACTIVE.load(Ordering::Acquire) && ENABLED_BOOT.load(Ordering::Acquire) {
        if !sret.is_null() {
            unsafe { core::ptr::write_bytes(sret.cast::<u8>(), 0, 16) };
        }
        return sret;
    }
    if let Some(orig) = unsafe { crate::services::read_trampoline::<GetWorkshopPathsItaniumFn>(&ORIG_STEAM_GET_PATHS) } {
        unsafe { orig(sret, this, alias) }
    } else {
        if !sret.is_null() {
            unsafe { core::ptr::write_bytes(sret.cast::<u8>(), 0, 16) };
        }
        sret
    }
}

#[cfg(target_os = "windows")]
unsafe extern "C" fn on_get_workshop_paths_win64(
    this: isize,
    sret: *mut c_void,
    alias: isize,
) -> *mut c_void {
    if HOOKS_ACTIVE.load(Ordering::Acquire) && ENABLED_BOOT.load(Ordering::Acquire) {
        if !sret.is_null() {
            unsafe { core::ptr::write_bytes(sret.cast::<u8>(), 0, 16) };
        }
        return sret;
    }
    if let Some(orig) = unsafe { crate::services::read_trampoline::<GetWorkshopPathsWin64Fn>(&ORIG_STEAM_GET_PATHS) } {
        unsafe { orig(this, sret, alias) }
    } else {
        if !sret.is_null() {
            unsafe { core::ptr::write_bytes(sret.cast::<u8>(), 0, 16) };
        }
        sret
    }
}

unsafe fn populate_subscribed_items_impl(sret: *mut c_void) {
    if sret.is_null() {
        return;
    }
    unsafe { core::ptr::write_bytes(sret.cast::<u8>(), 0, 16) };
    ensure_boot_scanned_unlocked();
    let enabled: Vec<(u64, String, String, String, u32, u64)> = {
        let g = state().lock();
        g.plan
            .mods
            .iter()
            .filter(|m| m.mounted && m.steam_id > 0)
            .map(|m| {
                (
                    m.steam_id,
                    m.install_path.clone(),
                    m.display_title.clone(),
                    m.summary_desc.clone(),
                    m.time_updated as u32,
                    m.size_bytes,
                )
            })
            .collect()
    };
    if enabled.is_empty() {
        return;
    }
    let Some(set_size) = crate::engine::engine_gen::fns::installed_mod_list_set_size() else {
        return;
    };
    unsafe { set_size(sret as isize, enabled.len() as i32) };
    let list_hdr = unsafe { core::ptr::read_unaligned(sret.cast::<crate::engine::abi::ExoArrayRec>()) };
    if list_hdr.items == 0 || list_hdr.count < enabled.len() as i32 {
        return;
    }
    let mods = CSteamInstalledMod::new(list_hdr.items);
    for (i, (id, path, title, desc, time_upd, size)) in enabled.into_iter().enumerate() {
        let item = mods.at(i as isize);
        unsafe {
            item.set_id(id);
            let enc = fs_os::engine_fs_path_bytes(&path);
            init_preencoded_exo_path_at(item.path_ptr().cast::<c_void>(), &enc);
            init_exo_utf8_at(item.title_ptr().cast::<c_void>(), title.as_bytes());
            init_exo_utf8_at(item.desc_ptr().cast::<c_void>(), desc.as_bytes());
            item.set_state(0);
            item.set_time_updated(time_upd);
            item.set_size(size);
        }
    }
}

#[cfg(not(target_os = "windows"))]
unsafe extern "C" fn on_get_subscribed_items_itanium(sret: *mut c_void, this: isize) -> *mut c_void {
    if !HOOKS_ACTIVE.load(Ordering::Acquire) || !ENABLED_BOOT.load(Ordering::Acquire) {
        if let Some(orig) = unsafe { crate::services::read_trampoline::<GetSubscribedItemsItaniumFn>(&ORIG_STEAM_GET_SUBSCRIBED) } {
            return unsafe { orig(sret, this) };
        }
        if !sret.is_null() {
            unsafe { core::ptr::write_bytes(sret.cast::<u8>(), 0, 16) };
        }
        return sret;
    }
    unsafe { populate_subscribed_items_impl(sret) };
    sret
}

#[cfg(target_os = "windows")]
unsafe extern "C" fn on_get_subscribed_items_win64(this: isize, sret: *mut c_void) -> *mut c_void {
    if !HOOKS_ACTIVE.load(Ordering::Acquire) || !ENABLED_BOOT.load(Ordering::Acquire) {
        if let Some(orig) = unsafe { crate::services::read_trampoline::<GetSubscribedItemsWin64Fn>(&ORIG_STEAM_GET_SUBSCRIBED) } {
            return unsafe { orig(this, sret) };
        }
        if !sret.is_null() {
            unsafe { core::ptr::write_bytes(sret.cast::<u8>(), 0, 16) };
        }
        return sret;
    }
    unsafe { populate_subscribed_items_impl(sret) };
    sret
}

unsafe extern "C" fn on_steam_ugc_load(steam_internal: isize) {
    // CSteamInternal::CSteamInternal only invokes UGCLoad after steam_api64 loads and SteamAPI_Init
    // succeeds (before SetupDefaultSearchPath), so observing this call proves a live Steam session.
    STEAM_UGC_SEEN.store(true, Ordering::Release);
    if HOOKS_ACTIVE.load(Ordering::Acquire) && ENABLED_BOOT.load(Ordering::Acquire) {
        return;
    }
    if let Some(orig) = unsafe { crate::services::read_trampoline::<SteamUgcLoadFn>(&ORIG_STEAM_UGC_LOAD) } {
        unsafe { orig(steam_internal) };
    }
}

fn rel_path_under(root: &str, full: &str, fallback_leaf: &str) -> String {
    let r = root.trim_end_matches(['/', '\\']);
    if !r.is_empty() && full.len() > r.len() {
        let (head, tail) = if full.is_char_boundary(r.len()) {
            (&full[..r.len()], &full[r.len()..])
        } else {
            ("", "")
        };
        if head.eq_ignore_ascii_case(r)
            && let Some(stripped) = tail.strip_prefix('/').or_else(|| tail.strip_prefix('\\'))
            && !stripped.is_empty()
        {
            return String::from(stripped);
        }
    }
    String::from(fallback_leaf)
}

#[allow(clippy::too_many_arguments)]
fn watch_walk_dir(
    dir: &str,
    rel_prefix: &str,
    depth: u8,
    allow_recurse: bool,
    recursive: bool,
    extra_ignore: &[String],
    pkg_uid: &str,
    pkg_title: &str,
    alias_with_colon: &str,
    visited: &mut BTreeSet<String>,
    out: &mut BTreeMap<String, WatchDiskEntry>,
) {
    let is_win = cfg!(target_os = "windows");
    if depth > MAX_MOD_SCAN_DEPTH {
        return;
    }
    let canon = dedup_key(&fs_os::canonicalize_dir(dir), is_win);
    if !visited.insert(canon) {
        return;
    }
    let Some(entries) = fs_os::read_dir(dir) else {
        return;
    };
    for ent in entries {
        let rel = join_rel(rel_prefix, &ent.name);
        if ent.is_dir {
            if depth >= MAX_MOD_SCAN_DEPTH || is_ignored_dir_name(&ent.name) {
                continue;
            }
            let child_allow = if depth == 0 {
                if let Some(bucket) = AliasBucket::from_subdir_name(&ent.name) {
                    match bucket {
                        AliasBucket::Override | AliasBucket::Portraits | AliasBucket::Music | AliasBucket::Ambient => recursive,
                        _ => false,
                    }
                } else {
                    if !recursive {
                        continue;
                    }
                    true
                }
            } else {
                if !allow_recurse {
                    continue;
                }
                true
            };
            let sub = join_path(dir, &ent.name, is_win);
            watch_walk_dir(
                &sub,
                &rel,
                depth + 1,
                child_allow,
                recursive,
                extra_ignore,
                pkg_uid,
                pkg_title,
                alias_with_colon,
                visited,
                out,
            );
            continue;
        }
        if is_ignored_rel_path(&rel, extra_ignore) {
            continue;
        }
        let Some((stem_lower, ext_lower)) = split_stem_ext_lower(&ent.name) else {
            continue;
        };
        if depth == 0 && matches!(ext_lower.as_str(), "hak" | "erf" | "mod" | "nwm") {
            continue;
        }
        if ext_to_restype(&ext_lower).is_none() && !is_bucket_nwn_resource_ext(&ext_lower) {
            continue;
        }
        let full = join_path(dir, &ent.name, is_win);
        out.insert(
            full,
            WatchDiskEntry {
                mtime_ns: ent.mtime_ns,
                size: ent.size,
                resref_lower: stem_lower,
                ext_lower,
                pkg_uid: String::from(pkg_uid),
                pkg_title: String::from(pkg_title),
                alias_with_colon: String::from(alias_with_colon),
                is_archive: false,
                is_dev_root: false,
            },
        );
    }
}

fn collect_watch_targets() -> (bool, String, bool, Vec<WatchTarget>, Vec<(String, u8)>, BTreeSet<String>) {
    let is_win = cfg!(target_os = "windows");
    let (user_dir, recursive, raw_targets) = {
        let g = state().lock();
        if !g.boot_scanned {
            return (true, String::new(), g.recursive, Vec::new(), Vec::new(), BTreeSet::new());
        }
        if g.plan.dev_master_off {
            return (false, g.user_dir.clone(), g.recursive, Vec::new(), Vec::new(), BTreeSet::new());
        }
        let mut raw = Vec::new();
        for m in &g.plan.mods {
            if m.tier != ModTier::Development || !m.mounted {
                continue;
            }
            let alias = g
                .plan
                .mount_specs
                .get(&m.id)
                .map(|s| s.alias.clone())
                .unwrap_or_default();
            let extra_ignore = g
                .scanned_cache
                .iter()
                .find(|p| p.uid == m.uid)
                .and_then(|p| p.manifest.as_ref())
                .map(|man| man.ignore.clone())
                .unwrap_or_default();
            raw.push((
                m.uid.clone(),
                m.display_title.clone(),
                alias,
                m.install_path.clone(),
                m.is_archive,
                extra_ignore,
            ));
        }
        (g.user_dir.clone(), g.recursive, raw)
    };

    let mut targets = Vec::new();
    let mut roots: Vec<(String, u8)> = Vec::new();
    let mut root_idx_by_key: BTreeMap<String, usize> = BTreeMap::new();
    let mut top_subdirs = BTreeSet::new();

    let mut push_root = |path: String, canon_key: String, depth: u8| {
        if let Some(&idx) = root_idx_by_key.get(&canon_key) {
            if depth > roots[idx].1 {
                roots[idx] = (path, depth);
            }
        } else {
            root_idx_by_key.insert(canon_key, roots.len());
            roots.push((path, depth));
        }
    };

    if !user_dir.is_empty() {
        let dev_root = join_path(&user_dir, "development", is_win);
        let canon = fs_os::canonicalize_dir(&dev_root);
        let canon_key = dedup_key(&canon, is_win);
        if fs_os::is_dir(&dev_root) {
            if let Some(entries) = fs_os::read_dir(&dev_root) {
                for e in entries {
                    if e.is_dir && !is_ignored_dir_name(&e.name) {
                        top_subdirs.insert(dedup_key(&e.name, is_win));
                    }
                }
            }
            push_root(dev_root.clone(), canon_key.clone(), 0);
        }
        targets.push(WatchTarget {
            pkg_uid: String::from("dev_root"),
            pkg_title: String::from("development/"),
            alias_with_colon: String::from("DEVELOPMENT:"),
            dir: dev_root,
            canon_dir: canon_key,
            is_archive: false,
            is_dev_root: true,
            extra_ignore: Vec::new(),
        });
    }

    for (pkg_uid, pkg_title, alias_with_colon, install_path, is_archive, extra_ignore) in raw_targets {
        let canon_dir = if is_archive {
            dedup_key(&install_path, is_win)
        } else {
            let cd = fs_os::canonicalize_dir(&install_path);
            let ck = dedup_key(&cd, is_win);
            if fs_os::is_dir(&install_path) {
                push_root(install_path.clone(), ck.clone(), MAX_MOD_SCAN_DEPTH);
            }
            ck
        };
        targets.push(WatchTarget {
            pkg_uid,
            pkg_title,
            alias_with_colon,
            dir: install_path,
            canon_dir,
            is_archive,
            is_dev_root: false,
            extra_ignore,
        });
    }

    (false, user_dir, recursive, targets, roots, top_subdirs)
}

fn build_dev_watch_snap(targets: &[WatchTarget], recursive: bool) -> BTreeMap<String, WatchDiskEntry> {
    let is_win = cfg!(target_os = "windows");
    let mut new_snap = BTreeMap::new();
    for tgt in targets {
        if tgt.is_dev_root {
            if let Some(entries) = fs_os::read_dir(&tgt.dir) {
                for ent in entries {
                    if ent.is_dir || is_ignored_file_name(&ent.name, &[]) {
                        continue;
                    }
                    let Some((stem_lower, ext_lower)) = split_stem_ext_lower(&ent.name) else {
                        continue;
                    };
                    if matches!(ext_lower.as_str(), "hak" | "erf" | "mod" | "nwm") {
                        continue;
                    }
                    if ext_to_restype(&ext_lower).is_none() && !is_bucket_nwn_resource_ext(&ext_lower) {
                        continue;
                    }
                    let full = join_path(&tgt.dir, &ent.name, is_win);
                    new_snap.insert(
                        full,
                        WatchDiskEntry {
                            mtime_ns: ent.mtime_ns,
                            size: ent.size,
                            resref_lower: stem_lower,
                            ext_lower,
                            pkg_uid: tgt.pkg_uid.clone(),
                            pkg_title: tgt.pkg_title.clone(),
                            alias_with_colon: tgt.alias_with_colon.clone(),
                            is_archive: false,
                            is_dev_root: true,
                        },
                    );
                }
            }
        } else if tgt.is_archive {
            if let Some((mt, sz)) = fs_os::file_stat(&tgt.dir)
                && let Some((stem, ext)) = split_stem_ext_lower(&tgt.dir)
            {
                new_snap.insert(
                    tgt.dir.clone(),
                    WatchDiskEntry {
                        mtime_ns: mt,
                        size: sz,
                        resref_lower: stem,
                        ext_lower: ext,
                        pkg_uid: tgt.pkg_uid.clone(),
                        pkg_title: tgt.pkg_title.clone(),
                        alias_with_colon: tgt.alias_with_colon.clone(),
                        is_archive: true,
                        is_dev_root: false,
                    },
                );
            }
        } else {
            let mut visited = BTreeSet::new();
            watch_walk_dir(
                &tgt.dir,
                "",
                0,
                recursive,
                recursive,
                &tgt.extra_ignore,
                &tgt.pkg_uid,
                &tgt.pkg_title,
                &tgt.alias_with_colon,
                &mut visited,
                &mut new_snap,
            );
        }
    }
    new_snap
}

fn diff_watch_snaps(
    old_snap: &BTreeMap<String, WatchDiskEntry>,
    new_snap: &BTreeMap<String, WatchDiskEntry>,
    out: &mut BTreeMap<String, PendingDevChange>,
) -> bool {
    let mut remount_needed = false;
    for (path, cur) in new_snap {
        let act = match old_snap.get(path) {
            None => Some("added"),
            Some(prev) if prev.mtime_ns != cur.mtime_ns || prev.size != cur.size => Some("modified"),
            _ => None,
        };
        if let Some(action) = act {
            if cur.is_archive {
                remount_needed = true;
            }
            out.insert(
                path.clone(),
                PendingDevChange {
                    full_path: path.clone(),
                    resref_lower: cur.resref_lower.clone(),
                    ext_lower: cur.ext_lower.clone(),
                    pkg_uid: cur.pkg_uid.clone(),
                    pkg_title: cur.pkg_title.clone(),
                    alias_with_colon: cur.alias_with_colon.clone(),
                    is_archive: cur.is_archive,
                    is_dev_root: cur.is_dev_root,
                    size_bytes: cur.size,
                    mtime_ns: cur.mtime_ns,
                    action: String::from(action),
                },
            );
        }
    }
    for (path, prev) in old_snap {
        if !new_snap.contains_key(path) {
            if prev.is_archive {
                remount_needed = true;
            }
            out.insert(
                path.clone(),
                PendingDevChange {
                    full_path: path.clone(),
                    resref_lower: prev.resref_lower.clone(),
                    ext_lower: prev.ext_lower.clone(),
                    pkg_uid: prev.pkg_uid.clone(),
                    pkg_title: prev.pkg_title.clone(),
                    alias_with_colon: prev.alias_with_colon.clone(),
                    is_archive: prev.is_archive,
                    is_dev_root: prev.is_dev_root,
                    size_bytes: prev.size,
                    mtime_ns: prev.mtime_ns,
                    action: String::from("removed"),
                },
            );
        }
    }
    remount_needed
}

fn find_matching_dir_target<'a>(dir: &str, targets: &'a [WatchTarget]) -> Option<&'a WatchTarget> {
    let is_win = cfg!(target_os = "windows");
    let canon = dedup_key(&fs_os::canonicalize_dir(dir), is_win);
    let mut best: Option<(&WatchTarget, usize)> = None;
    for tgt in targets {
        if tgt.is_archive {
            continue;
        }
        if tgt.is_dev_root {
            if canon == tgt.canon_dir && best.is_none() {
                best = Some((tgt, tgt.canon_dir.len()));
            }
            continue;
        }
        let matches = canon == tgt.canon_dir
            || (canon.starts_with(&tgt.canon_dir)
                && canon.as_bytes().get(tgt.canon_dir.len()).is_some_and(|&b| b == b'/' || b == b'\\'));
        if matches && best.is_none_or(|(_, blen)| tgt.canon_dir.len() >= blen) {
            best = Some((tgt, tgt.canon_dir.len()));
        }
    }
    best.map(|(t, _)| t)
}

fn reroot_event_dir(ev_dir: &str, tgt: &WatchTarget) -> String {
    let is_win = cfg!(target_os = "windows");
    let ev_canon = fs_os::canonicalize_dir(ev_dir);
    let ev_key = dedup_key(&ev_canon, is_win);
    if ev_key == tgt.canon_dir {
        return tgt.dir.clone();
    }
    if ev_key.starts_with(&tgt.canon_dir)
        && ev_key
            .as_bytes()
            .get(tgt.canon_dir.len())
            .is_some_and(|&b| b == b'/' || b == b'\\')
    {
        let base_segs = tgt
            .canon_dir
            .split(['/', '\\'])
            .filter(|s| !s.is_empty())
            .count();
        let mut out = tgt.dir.clone();
        for seg in ev_canon
            .split(['/', '\\'])
            .filter(|s| !s.is_empty())
            .skip(base_segs)
        {
            out = join_path(&out, seg, is_win);
        }
        return out;
    }
    String::from(ev_dir)
}

fn current_top_subdirs(user_dir: &str) -> BTreeSet<String> {
    if user_dir.is_empty() {
        return BTreeSet::new();
    }
    let is_win = cfg!(target_os = "windows");
    let dev_root = join_path(user_dir, "development", is_win);
    let mut cur = BTreeSet::new();
    if let Some(entries) = fs_os::read_dir(&dev_root) {
        for e in entries {
            if e.is_dir && !is_ignored_dir_name(&e.name) {
                cur.insert(dedup_key(&e.name, is_win));
            }
        }
    }
    cur
}

/// Watch Dev tier packages and `<userdir>/development/` loose files using OS-native directory notifications
/// (`inotify` on Linux, `FindFirstChangeNotificationW` on Windows).
/// Returns: `0` when idle after a kernel wait, `1` when changes were queued, or `2` when paused/fallback so callers sleep briefly.
pub fn poll_dev_watch() -> u8 {
    struct WatchReturnGuard(Option<DevWatchRuntime>);
    impl Drop for WatchReturnGuard {
        fn drop(&mut self) {
            if let Some(mut dw) = self.0.take() {
                if DEV_WATCH_RESET.swap(false, Ordering::AcqRel) {
                    dw = DevWatchRuntime::default();
                }
                *watch_state().lock() = Some(dw);
            }
        }
    }

    if !ENABLED_BOOT.load(Ordering::Acquire) || !HOT_RELOAD_ENABLED.load(Ordering::Acquire) {
        if DEV_WATCH_RESET.swap(false, Ordering::AcqRel)
            && let Some(mut guard) = watch_state().try_lock()
            && let Some(dw) = guard.as_mut()
        {
            *dw = DevWatchRuntime::default();
        }
        return 2;
    }
    if !state().lock().boot_scanned || DEV_LIVE_REMOUNT_PENDING.load(Ordering::Acquire) {
        return 2;
    }

    let is_win = cfg!(target_os = "windows");
    let taken = watch_state().lock().take();
    let Some(initial_dw) = taken else {
        return 2;
    };
    let mut guard = WatchReturnGuard(Some(initial_dw));
    let dw = guard.0.as_mut().unwrap();
    if DEV_WATCH_RESET.swap(false, Ordering::AcqRel) {
        *dw = DevWatchRuntime::default();
    }
    if !dw.watcher_init_tried {
        dw.watcher_init_tried = true;
        dw.watcher = fs_os::DirWatcher::new();
        if let Some(w) = &dw.watcher {
            global_info(&format!("Mods: Dev watch armed ({})", w.backend_name()));
        } else {
            global_info("Mods: OS DirWatcher unavailable; using fallback scan");
        }
    }

    if !dw.baseline_ready || WATCH_RESYNC_NEEDED.swap(false, Ordering::AcqRel) {
        let (_dev_off, udir, recursive, targets, roots, top_subdirs) = collect_watch_targets();
        dw.recursive = recursive;
        dw.user_dir = udir;
        dw.top_subdirs = top_subdirs;
        dw.targets = targets;
        dw.roots = roots;
        dw.snap = build_dev_watch_snap(&dw.targets, dw.recursive);
        dw.baseline_ready = true;
        let count = dw.snap.len() as u32;
        state().lock().watch_file_count = count;
        let DevWatchRuntime {
            watcher,
            roots,
            user_dir,
            ..
        } = &mut *dw;
        if let Some(w) = watcher {
            if roots.is_empty() && !user_dir.is_empty() && fs_os::is_dir(user_dir) {
                let fallback = [(user_dir.clone(), 0u8)];
                w.sync_roots_with_depths(&fallback);
            } else {
                w.sync_roots_with_depths(roots);
            }
        }
    }

    let mut staged = BTreeMap::new();
    let mut need_full_rescan_diff = false;
    let mut need_remount = false;
    let mut used_native_wait = false;

    if dw.watcher.is_some() {
        used_native_wait = true;
        let mut evs = Vec::new();
        let had = dw.watcher.as_mut().unwrap().wait_events(250, &mut evs);
        if had {
            let t_start = monotonic_ms();
            let mut iters = 0usize;
            while iters < DEV_WATCH_MAX_COALESCE_ITERS
                && monotonic_ms().saturating_sub(t_start) < DEV_WATCH_COALESCE_MS
            {
                if !dw.watcher.as_mut().unwrap().wait_events(12, &mut evs) {
                    break;
                }
                iters += 1;
            }

            let has_dir_struct = evs
                .iter()
                .any(|e| e.kind == fs_os::WatchEventKind::DirStructureChanged);
            let has_overflow = evs
                .iter()
                .any(|e| e.kind == fs_os::WatchEventKind::Overflow);
            if has_dir_struct || has_overflow {
                need_full_rescan_diff = true;
                if has_dir_struct {
                    need_remount = true;
                }
            } else {
                let DevWatchRuntime {
                    recursive: dw_recursive,
                    targets,
                    snap,
                    ..
                } = &mut *dw;
                for ev in &evs {
                    if ev.name.is_empty() {
                        continue;
                    }
                    let full = join_path(&ev.dir, &ev.name, is_win);
                    let dk_full = dedup_key(&full, is_win);
                    if targets
                        .iter()
                        .any(|t| t.is_archive && dedup_key(&t.dir, is_win) == dk_full)
                    {
                        need_remount = true;
                        break;
                    }
                    let Some((stem_lower, ext_lower)) = split_stem_ext_lower(&ev.name) else {
                        continue;
                    };
                    if matches!(ext_lower.as_str(), "hak" | "erf" | "mod" | "nwm") {
                        let ev_canon = dedup_key(&fs_os::canonicalize_dir(&ev.dir), is_win);
                        if targets.iter().any(|t| t.is_dev_root && t.canon_dir == ev_canon) {
                            need_remount = true;
                            break;
                        }
                        continue;
                    }
                    let Some(tgt) = find_matching_dir_target(&ev.dir, targets) else {
                        continue;
                    };
                    let logical_dir = reroot_event_dir(&ev.dir, tgt);
                    let full = join_path(&logical_dir, &ev.name, is_win);
                    let rel = rel_path_under(&tgt.dir, &full, &ev.name);
                    if is_ignored_rel_path(&rel, &tgt.extra_ignore) {
                        continue;
                    }
                    if ext_to_restype(&ext_lower).is_none() && !is_bucket_nwn_resource_ext(&ext_lower) {
                        continue;
                    }
                    if !tgt.is_dev_root
                        && classify_pkg_rel_file(&tgt.dir, &full, false, *dw_recursive, &tgt.extra_ignore, 0).is_none()
                    {
                        continue;
                    }
                    match ev.kind {
                        fs_os::WatchEventKind::Removed => {
                            if let Some(prev) = snap.remove(&full) {
                                staged.insert(
                                    full.clone(),
                                    PendingDevChange {
                                        full_path: full,
                                        resref_lower: prev.resref_lower,
                                        ext_lower: prev.ext_lower,
                                        pkg_uid: prev.pkg_uid,
                                        pkg_title: prev.pkg_title,
                                        alias_with_colon: prev.alias_with_colon,
                                        is_archive: prev.is_archive,
                                        is_dev_root: prev.is_dev_root,
                                        size_bytes: prev.size,
                                        mtime_ns: prev.mtime_ns,
                                        action: String::from("removed"),
                                    },
                                );
                            }
                        }
                        fs_os::WatchEventKind::Changed => {
                            let Some((mt, ent_size)) = fs_os::file_stat(&full) else {
                                continue;
                            };
                            let act = if snap.contains_key(&full) {
                                "modified"
                            } else {
                                "added"
                            };
                            snap.insert(
                                full.clone(),
                                WatchDiskEntry {
                                    mtime_ns: mt,
                                    size: ent_size,
                                    resref_lower: stem_lower.clone(),
                                    ext_lower: ext_lower.clone(),
                                    pkg_uid: tgt.pkg_uid.clone(),
                                    pkg_title: tgt.pkg_title.clone(),
                                    alias_with_colon: tgt.alias_with_colon.clone(),
                                    is_archive: false,
                                    is_dev_root: tgt.is_dev_root,
                                },
                            );
                            staged.insert(
                                full.clone(),
                                PendingDevChange {
                                    full_path: full,
                                    resref_lower: stem_lower,
                                    ext_lower,
                                    pkg_uid: tgt.pkg_uid.clone(),
                                    pkg_title: tgt.pkg_title.clone(),
                                    alias_with_colon: tgt.alias_with_colon.clone(),
                                    is_archive: false,
                                    is_dev_root: tgt.is_dev_root,
                                    size_bytes: ent_size,
                                    mtime_ns: mt,
                                    action: String::from(act),
                                },
                            );
                        }
                        _ => {}
                    }
                }
            }
        } else {
            // Check standalone archive mtime/size/presence (for linked .hak/.erf outside watched folders).
            for tgt in &dw.targets {
                if !tgt.is_archive {
                    continue;
                }
                let changed = match (fs_os::file_stat(&tgt.dir), dw.snap.get(&tgt.dir)) {
                    (Some((mt, sz)), Some(prev)) => prev.mtime_ns != mt || prev.size != sz,
                    (None, Some(_)) | (Some(_), None) => true,
                    (None, None) => false,
                };
                if changed {
                    need_remount = true;
                    break;
                }
            }
        }
    } else {
        need_full_rescan_diff = true;
    }

    if need_full_rescan_diff {
        let mut archive_in_dev_changed = false;
        if !dw.user_dir.is_empty() {
            let fresh_subdirs = current_top_subdirs(&dw.user_dir);
            if fresh_subdirs != dw.top_subdirs {
                dw.top_subdirs = fresh_subdirs;
                need_remount = true;
            }
            let dev_root = join_path(&dw.user_dir, "development", is_win);
            if let Some(entries) = fs_os::read_dir(&dev_root) {
                for e in entries {
                    if !e.is_dir
                        && let Some((_, ext)) = split_stem_ext_lower(&e.name)
                        && matches!(ext.as_str(), "hak" | "erf")
                    {
                        let p = join_path(&dev_root, &e.name, is_win);
                        if !dw.targets.iter().any(|t| t.is_archive && dedup_key(&t.dir, is_win) == dedup_key(&p, is_win)) {
                            archive_in_dev_changed = true;
                            break;
                        }
                    }
                }
            }
        }
        let new_snap = build_dev_watch_snap(&dw.targets, dw.recursive);
        let old_snap = core::mem::replace(&mut dw.snap, new_snap);
        if diff_watch_snaps(&old_snap, &dw.snap, &mut staged) || archive_in_dev_changed {
            need_remount = true;
        }
        let DevWatchRuntime {
            watcher,
            roots,
            user_dir,
            ..
        } = &mut *dw;
        if !need_remount && let Some(w) = watcher {
            if roots.is_empty() && !user_dir.is_empty() && fs_os::is_dir(user_dir) {
                let fallback = [(user_dir.clone(), 0u8)];
                w.sync_roots_with_depths(&fallback);
            } else {
                w.sync_roots_with_depths(roots);
            }
        }
    }

    if DEV_WATCH_RESET.load(Ordering::Acquire) || !HOT_RELOAD_ENABLED.load(Ordering::Acquire) {
        return 2;
    }

    let snap_len = dw.snap.len() as u32;
    drop(guard);

    if need_remount {
        DEV_LIVE_REMOUNT_PENDING.store(true, Ordering::Release);
        state().lock().watch_file_count = snap_len;
        return 2;
    }

    if !staged.is_empty() {
        {
            let mut g = state().lock();
            g.watch_file_count = snap_len;
            for (k, v) in staged {
                g.dev_pending_changes.insert(k, v);
            }
        }
        HOT_RELOAD_PENDING.store(true, Ordering::Release);
        return 1;
    }

    if used_native_wait {
        0
    } else {
        2
    }
}

pub fn take_hot_reload_items() -> Vec<HotReloadDispatchItem> {
    let mut g = state().lock();
    if g.hot_reload_outbox.is_empty() {
        Vec::new()
    } else {
        core::mem::take(&mut g.hot_reload_outbox)
    }
}

pub fn encode_hot_reload_batch(items: &[HotReloadDispatchItem]) -> Vec<u8> {
    let mut out = Vec::with_capacity(64);
    let cnt = items.len().min(u16::MAX as usize);
    out.extend_from_slice(&(cnt as u16).to_le_bytes());
    for it in items.iter().take(cnt) {
        push_str16(&mut out, &it.resref_lower);
        push_str16(&mut out, &it.ext_lower);
        push_str16(&mut out, &it.package_name);
        push_str16(&mut out, &it.action);
    }
    out
}

#[inline]
fn str16_clamped_len(s: &str) -> usize {
    let mut n = s.len().min(u16::MAX as usize);
    while n > 0 && !s.is_char_boundary(n) {
        n -= 1;
    }
    n
}

#[inline]
fn hot_reload_item_encoded_len(it: &HotReloadDispatchItem) -> usize {
    let f = |s: &str| 2 + str16_clamped_len(s);
    f(&it.resref_lower) + f(&it.ext_lower) + f(&it.package_name) + f(&it.action)
}

fn drain_hot_reload_batch_from(
    outbox: &mut Vec<HotReloadDispatchItem>,
    max_bytes: usize,
) -> Vec<u8> {
    if max_bytes < 2 || outbox.is_empty() {
        return Vec::new();
    }
    let mut used = 2usize;
    let mut take_n = 0usize;
    for it in outbox.iter() {
        if take_n >= u16::MAX as usize {
            break;
        }
        let item_bytes = hot_reload_item_encoded_len(it);
        if used.saturating_add(item_bytes) > max_bytes {
            break;
        }
        used += item_bytes;
        take_n += 1;
    }
    if take_n == 0 {
        return encode_hot_reload_batch(&outbox[..1]);
    }
    let items: Vec<HotReloadDispatchItem> = outbox.drain(0..take_n).collect();
    encode_hot_reload_batch(&items)
}

/// Drain as many queued hot-reload items from the front as fit inside `max_bytes`,
/// leaving any remaining items in `hot_reload_outbox` for subsequent chunked calls.
pub fn take_hot_reload_batch_encoded(max_bytes: usize) -> Vec<u8> {
    let mut g = state().lock();
    drain_hot_reload_batch_from(&mut g.hot_reload_outbox, max_bytes)
}

pub fn request_reload() -> u8 {
    if !ENABLED_BOOT.load(Ordering::Acquire) {
        return 0;
    }
    ensure_boot_scanned_unlocked();
    RELOAD_REQUESTED.store(true, Ordering::Release);
    1
}

pub fn force_dev_reload() -> u8 {
    if !ENABLED_BOOT.load(Ordering::Acquire) {
        return 0;
    }
    ensure_boot_scanned_unlocked();
    FORCE_DEV_REFRESH.store(true, Ordering::Release);
    DEV_LIVE_REMOUNT_PENDING.store(true, Ordering::Release);
    1
}

// Resolve legacy u64 IDs against either exact `uid_hash` or Steam `steam_id`.
fn resolve_uid_and_tier_locked(rt: &WorkshopRuntime, legacy_id: u64) -> Option<(String, ModTier)> {
    if let Some(m) = rt
        .plan
        .mods
        .iter()
        .find(|m| m.id == legacy_id || (m.steam_id != 0 && m.steam_id == legacy_id))
    {
        return Some((m.uid.clone(), m.tier));
    }
    Some((format!("ws:{legacy_id}"), ModTier::Override))
}

pub fn set_mod_enabled_uid(tier: u8, uid: &str, enabled: bool) -> bool {
    if is_separator_uid(uid) {
        return false;
    }
    let t = ModTier::from_u8(tier);
    mutate_cfg_and_flush(Some(t), |g| toggle_mod_uid(&mut g.user_cfg, t, uid, enabled))
}

pub fn set_mod_enabled(mod_id: u64, enabled: bool) -> bool {
    mutate_cfg_and_flush(None, |g| {
        let Some((uid, t)) = resolve_uid_and_tier_locked(g, mod_id) else {
            return false;
        };
        if is_separator_uid(&uid) {
            return false;
        }
        let chg = toggle_mod_uid(&mut g.user_cfg, t, &uid, enabled);
        if chg {
            mark_tier_pending_locked(g, t);
        }
        chg
    })
}

pub fn move_mod_uid_delta(tier: u8, uid: &str, delta: i32) -> bool {
    let t = ModTier::from_u8(tier);
    let pending = if is_separator_uid(uid) { None } else { Some(t) };
    mutate_cfg_and_flush(pending, |g| {
        let visible = match t {
            ModTier::Override => g.plan.override_visible_uids.clone(),
            ModTier::Development => g.plan.dev_visible_uids.clone(),
        };
        move_mod_uid(&mut g.user_cfg, t, uid, delta, &visible)
    })
}

pub fn move_mod(mod_id: u64, delta: i32) -> bool {
    mutate_cfg_and_flush(None, |g| {
        let Some((uid, t)) = resolve_uid_and_tier_locked(g, mod_id) else {
            return false;
        };
        let visible = match t {
            ModTier::Override => g.plan.override_visible_uids.clone(),
            ModTier::Development => g.plan.dev_visible_uids.clone(),
        };
        let chg = move_mod_uid(&mut g.user_cfg, t, &uid, delta, &visible);
        if chg {
            mark_tier_pending_locked(g, t);
        }
        chg
    })
}

pub fn move_mod_to(mod_id: u64, new_index: usize) -> bool {
    mutate_cfg_and_flush(None, |g| {
        let Some((uid, t)) = resolve_uid_and_tier_locked(g, mod_id) else {
            return false;
        };
        let visible = match t {
            ModTier::Override => g.plan.override_visible_uids.clone(),
            ModTier::Development => g.plan.dev_visible_uids.clone(),
        };
        let chg = move_mod_uid_to(&mut g.user_cfg, t, &uid, new_index, &visible);
        if chg {
            mark_tier_pending_locked(g, t);
        }
        chg
    })
}

pub fn set_mod_title_uid(uid: &str, title: &str) -> bool {
    mutate_cfg_and_flush(None, |g| set_title_uid(&mut g.user_cfg, uid, title))
}

pub fn set_mod_title(mod_id: u64, title: &str) -> bool {
    mutate_cfg_and_flush(None, |g| {
        let Some((uid, _)) = resolve_uid_and_tier_locked(g, mod_id) else {
            return false;
        };
        set_title_uid(&mut g.user_cfg, &uid, title)
    })
}

pub fn activate_mod_uid_at_slot(tier: u8, uid: &str, target_active_idx: usize) -> bool {
    let t = ModTier::from_u8(tier);
    let pending = if is_separator_uid(uid) { None } else { Some(t) };
    mutate_cfg_and_flush(pending, |g| {
        if !g
            .plan
            .mods
            .iter()
            .any(|m| m.uid == uid && m.tier == t && !m.source_kind.is_orphan())
        {
            return false;
        }
        let active_order: Vec<String> = g
            .plan
            .mods
            .iter()
            .filter(|m| m.tier == t && m.enabled && !m.source_kind.is_orphan())
            .map(|m| m.uid.clone())
            .collect();
        activate_mod_uid_at(&mut g.user_cfg, t, uid, target_active_idx, &active_order)
    })
}

pub fn activate_mod_at(mod_id: u64, target_active_idx: usize) -> bool {
    mutate_cfg_and_flush(None, |g| {
        let Some((uid, t)) = resolve_uid_and_tier_locked(g, mod_id) else {
            return false;
        };
        if !g
            .plan
            .mods
            .iter()
            .any(|m| m.uid == uid && !m.source_kind.is_orphan())
        {
            return false;
        }
        let active_order: Vec<String> = g
            .plan
            .mods
            .iter()
            .filter(|m| m.tier == t && m.enabled && !m.source_kind.is_orphan())
            .map(|m| m.uid.clone())
            .collect();
        let chg = activate_mod_uid_at(&mut g.user_cfg, t, &uid, target_active_idx, &active_order);
        if chg && !is_separator_uid(&uid) {
            mark_tier_pending_locked(g, t);
        }
        chg
    })
}

pub fn add_separator(tier: u8, title: &str, color: u8, insert_at: i32) -> String {
    let t = ModTier::from_u8(tier);
    let mut created_uid = String::new();
    let _ = mutate_cfg_and_flush(None, |g| {
        let active_order: Vec<String> = g
            .plan
            .mods
            .iter()
            .filter(|m| m.tier == t && m.enabled && !m.source_kind.is_orphan())
            .map(|m| m.uid.clone())
            .collect();
        let slot = if insert_at < 0 {
            0
        } else {
            (insert_at as usize).min(active_order.len())
        };
        created_uid = core_add_separator(&mut g.user_cfg, t, title, color, &active_order, Some(slot));
        !created_uid.is_empty()
    });
    created_uid
}

pub fn remove_separator(tier: u8, uid: &str) -> bool {
    let t = ModTier::from_u8(tier);
    mutate_cfg_and_flush(None, |g| core_remove_separator(&mut g.user_cfg, t, uid))
}

pub fn set_separator_collapsed(uid: &str, collapsed: bool) -> bool {
    mutate_cfg_and_flush(None, |g| {
        core_set_separator_collapsed(&mut g.user_cfg, uid, collapsed)
    })
}

pub fn set_separator_color(uid: &str, color: u8) -> bool {
    mutate_cfg_and_flush(None, |g| {
        core_set_separator_color(&mut g.user_cfg, uid, color)
    })
}

pub fn set_all_enabled_tier(tier: u8, enabled: bool) -> bool {
    let t = ModTier::from_u8(tier);
    mutate_cfg_and_flush(Some(t), |g| {
        let eligible: Vec<String> = g
            .plan
            .mods
            .iter()
            .filter(|m| m.tier == t && !m.source_kind.is_orphan() && !m.source_kind.is_separator())
            .map(|m| m.uid.clone())
            .collect();
        set_tier_all_enabled(&mut g.user_cfg, t, &eligible, enabled)
    })
}

pub fn set_all_enabled(enabled: bool) -> bool {
    set_all_enabled_tier(ModTier::Override as u8, enabled)
}

pub fn reset_order_tier(tier: u8) -> bool {
    let t = ModTier::from_u8(tier);
    mutate_cfg_and_flush(Some(t), |g| reset_tier_order(&mut g.user_cfg, t))
}

pub fn reset_order() -> bool {
    reset_order_tier(ModTier::Override as u8)
}

pub fn auto_sort_tier(tier: u8) -> (bool, String) {
    let t = ModTier::from_u8(tier);
    let mut note = String::new();
    let changed = mutate_cfg_and_flush(Some(t), |g| {
        let active_nodes: Vec<cx_core::services::mod_manifest::DepNode> = g
            .plan
            .mods
            .iter()
            .filter(|m| {
                m.tier == t
                    && m.enabled
                    && !m.source_kind.is_orphan()
                    && !m.source_kind.is_separator()
            })
            .map(|m| {
                let man_id = g
                    .scanned_cache
                    .iter()
                    .find(|p| p.uid == m.uid)
                    .and_then(|p| p.manifest.as_ref())
                    .and_then(|x| x.id.clone());
                let man_prio = g
                    .scanned_cache
                    .iter()
                    .find(|p| p.uid == m.uid)
                    .and_then(|p| p.manifest.as_ref())
                    .and_then(|x| x.priority)
                    .unwrap_or(0);
                cx_core::services::mod_manifest::DepNode {
                    uid: m.uid.clone(),
                    manifest_id: man_id,
                    display_name: m.display_title.clone(),
                    priority: man_prio,
                    requires: m.requires.clone(),
                    load_after: m.load_after.clone(),
                    load_before: m.load_before.clone(),
                    incompatible: m.incompatible.clone(),
                }
            })
            .collect();
        let (chg, notes) = core_auto_sort_tier(&mut g.user_cfg, t, &active_nodes);
        if !notes.is_empty() {
            note = notes.join(" | ");
        }
        chg
    });
    (changed, note)
}

pub fn set_dev_master_off(off: bool) -> bool {
    mutate_cfg_and_flush(Some(ModTier::Development), |g| {
        core_set_dev_master_off(&mut g.user_cfg, off)
    })
}

pub fn set_file_pin_host(tier: u8, bucket: &str, filename: &str, target_uid: &str) -> bool {
    let Some(b) = AliasBucket::from_alias(bucket) else {
        return false;
    };
    let t = ModTier::from_u8(tier);
    mutate_cfg_and_flush(Some(t), |g| {
        set_file_pin(&mut g.user_cfg, t, b, filename, target_uid)
    })
}

pub fn clear_file_pin_host(tier: u8, bucket: &str, filename: &str) -> bool {
    let Some(b) = AliasBucket::from_alias(bucket) else {
        return false;
    };
    let t = ModTier::from_u8(tier);
    mutate_cfg_and_flush(Some(t), |g| clear_file_pin(&mut g.user_cfg, t, b, filename))
}

pub fn clear_all_file_pins_host() -> bool {
    mutate_cfg_and_flush(None, |g| {
        let (changed, had_ovr, had_dev) = clear_all_file_pins(&mut g.user_cfg);
        if changed {
            if had_ovr {
                mark_tier_pending_locked(g, ModTier::Override);
            }
            if had_dev {
                mark_tier_pending_locked(g, ModTier::Development);
            }
        }
        changed
    })
}

pub fn create_manifest_uid(uid: &str) -> bool {
    let (pkg_dir, slug, display_title, is_archive) = {
        let g = state().lock();
        let Some(m) = g.plan.mods.iter().find(|m| m.uid == uid) else {
            return false;
        };
        let slug = slugify_folder_name(&m.uid.split(':').nth(1).unwrap_or(&m.uid));
        (m.install_path.clone(), slug, m.display_title.clone(), m.is_archive)
    };
    if is_archive || pkg_dir.is_empty() || !fs_os::is_dir(&pkg_dir) {
        return false;
    }
    let is_win = cfg!(target_os = "windows");
    let toml_path = join_path(&pkg_dir, "cx-mod.toml", is_win);
    if fs_os::path_exists(&toml_path) {
        return false;
    }
    let body = generate_starter_toml(&slug, &display_title);
    if !fs_os::write_file_atomic(&toml_path, body.as_bytes()) {
        return false;
    }
    scan_disk_and_plan_unlocked();
    true
}

pub fn profile_select(name: &str) -> bool {
    let ok = mutate_cfg_and_flush(Some(ModTier::Override), |g| select_profile(&mut g.user_cfg, name));
    if ok {
        DEV_LIVE_REMOUNT_PENDING.store(true, Ordering::Release);
    }
    ok
}

pub fn profile_create(name: &str, clone_active: bool) -> bool {
    let ok = mutate_cfg_and_flush(if clone_active { None } else { Some(ModTier::Override) }, |g| {
        create_profile(&mut g.user_cfg, name, clone_active).is_ok()
    });
    if ok && !clone_active {
        DEV_LIVE_REMOUNT_PENDING.store(true, Ordering::Release);
    }
    ok
}

pub fn profile_delete(name: &str) -> bool {
    let mut was_active = false;
    let ok = mutate_cfg_and_flush(None, |g| {
        was_active = g.user_cfg.active_profile.eq_ignore_ascii_case(name.trim());
        let changed = delete_profile(&mut g.user_cfg, name);
        if changed && was_active {
            g.pending_apply = true;
        }
        changed
    });
    if ok && was_active {
        DEV_LIVE_REMOUNT_PENDING.store(true, Ordering::Release);
    }
    ok
}

pub fn profile_export_code() -> String {
    let g = state().lock();
    export_profile_code(&g.user_cfg)
}

pub fn profile_import_code(raw: &str) -> Result<String, String> {
    let mut imported_name = String::new();
    let mut err_msg = String::new();
    let ok = mutate_cfg_and_flush(Some(ModTier::Override), |g| {
        match import_profile_code(&mut g.user_cfg, raw) {
            Ok(name) => {
                imported_name = name;
                true
            }
            Err(e) => {
                err_msg = e;
                false
            }
        }
    });
    if ok {
        DEV_LIVE_REMOUNT_PENDING.store(true, Ordering::Release);
        Ok(imported_name)
    } else {
        Err(err_msg)
    }
}

pub fn link_add(tier: u8, path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() || !fs_os::path_exists(trimmed) {
        return false;
    }
    let t = ModTier::from_u8(tier);
    let is_win = cfg!(target_os = "windows");
    let mut valid = false;
    let mutated = mutate_cfg_and_flush(Some(t), |g| {
        let before = g.user_cfg.links.len();
        valid = add_linked_folder(&mut g.user_cfg, t, trimmed, is_win).is_ok();
        let added = valid && g.user_cfg.links.len() != before;
        if added {
            g.scan_epoch = g.scan_epoch.saturating_add(1);
        }
        added
    });
    if mutated && (t != ModTier::Development || !HOOKS_ACTIVE.load(Ordering::Acquire)) {
        scan_disk_and_plan_unlocked();
    }
    valid
}

pub fn link_remove(uid_or_slug: &str) -> bool {
    let mut removed_tier: Option<ModTier> = None;
    let ok = mutate_cfg_and_flush(None, |g| {
        let matched: Vec<ModTier> = if uid_or_slug.contains(':') {
            g.user_cfg
                .links
                .iter()
                .filter(|l| l.uid() == uid_or_slug)
                .map(|l| l.tier)
                .collect()
        } else {
            g.user_cfg
                .links
                .iter()
                .filter(|l| l.slug == uid_or_slug)
                .map(|l| l.tier)
                .collect()
        };
        let changed = remove_linked_folder(&mut g.user_cfg, uid_or_slug);
        if changed {
            g.scan_epoch = g.scan_epoch.saturating_add(1);
            if let Some(&t) = matched.first() {
                removed_tier = Some(t);
                mark_tier_pending_locked(g, t);
            }
        }
        changed
    });
    if ok && (removed_tier != Some(ModTier::Development) || !HOOKS_ACTIVE.load(Ordering::Acquire)) {
        scan_disk_and_plan_unlocked();
    }
    ok
}

pub fn missing_meta_ids(include_cached: bool) -> Vec<u64> {
    let g = state().lock();
    g.plan
        .mods
        .iter()
        .filter(|m| m.steam_id > 0 && (include_cached || !g.user_cfg.steam_titles.contains_key(&m.steam_id)))
        .map(|m| m.steam_id)
        .collect()
}

pub fn ingest_steam_details_json(bytes: &[u8]) -> usize {
    let items = parse_steam_details_json(bytes);
    if items.is_empty() {
        return 0;
    }
    let (updated, pre_boot, to_write) = {
        let mut g = state().lock();
        let mut installed_ids = BTreeSet::new();
        for p in &g.scanned_cache {
            if p.steam_id > 0 {
                installed_ids.insert(p.steam_id);
            }
        }
        for m in &g.plan.mods {
            if m.steam_id > 0 {
                installed_ids.insert(m.steam_id);
            }
        }
        let mut updated = 0usize;
        for item in &items {
            if installed_ids.contains(&item.id) && set_steam_meta_cfg(&mut g.user_cfg, item) {
                updated += 1;
            }
        }
        let to_write = if updated > 0 {
            g.plan_epoch = g.plan_epoch.saturating_add(1);
            prepare_cfg_write_locked(&g)
        } else {
            None
        };
        (updated, !g.has_mounted_override, to_write)
    };
    if updated > 0 {
        recompute_staged_plan_unlocked();
        if pre_boot {
            commit_hot_lookup_unlocked(true, true);
        }
    }
    flush_cfg_write(to_write);
    updated
}

fn format_status_line_locked(rt: &WorkshopRuntime) -> String {
    if !rt.enabled_boot {
        return String::from("Workshop: off (stock engine handling active)");
    }
    let ovr_total = rt
        .plan
        .mods
        .iter()
        .filter(|m| m.tier == ModTier::Override && !m.source_kind.is_separator())
        .count();
    let ovr_en = rt
        .plan
        .mods
        .iter()
        .filter(|m| m.tier == ModTier::Override && m.enabled && !m.source_kind.is_separator())
        .count();
    let dev_total = rt
        .plan
        .mods
        .iter()
        .filter(|m| m.tier == ModTier::Development && !m.source_kind.is_separator())
        .count();
    let dev_en = rt
        .plan
        .mods
        .iter()
        .filter(|m| m.tier == ModTier::Development && m.mounted && !m.source_kind.is_separator())
        .count();
    let orphans = rt
        .plan
        .mods
        .iter()
        .filter(|m| m.source_kind.is_orphan())
        .count();
    let pending = if rt.pending_apply { " [refresh pending]" } else { "" };
    let dev_off = if rt.plan.dev_master_off { " [DEV OFF]" } else { "" };
    let pins_part = if rt.plan.file_pin_count > 0 {
        format!(", {} pin(s)", rt.plan.file_pin_count)
    } else {
        String::new()
    };
    format!(
        "Workshop: {} root(s), Override {}/{} ({} file(s), {} mounted), Dev {}/{} ({} file(s)), {} orphan(s), {} overlap(s) ({} 2DA){}, {} ms{}{}",
        rt.discovered_roots.len(),
        ovr_en,
        ovr_total,
        rt.plan.mounted_override_files,
        rt.mounted_override.len(),
        dev_en,
        dev_total,
        rt.plan.mounted_dev_files,
        orphans,
        rt.plan.conflicts.len(),
        rt.plan.two_da_conflicts,
        pins_part,
        rt.scan_ms,
        pending,
        dev_off
    )
}

pub fn status_line() -> String {
    let g = state().lock();
    format_status_line_locked(&g)
}

pub fn report_text() -> String {
    let g = state().lock();
    let mut out = format_status_line_locked(&g);
    out.push('\n');
    out.push_str(&format!(
        "Config file: {}\nProfile: {} | Dev Master Off: {} | Priority mode: {} | Dev Priority: {} | Watchdog: {} ({} files) | File pins: {} ({} stale)\n",
        if g.cfg_path.is_empty() { "<none>" } else { &g.cfg_path },
        g.user_cfg.active_profile,
        if g.plan.dev_master_off { "yes" } else { "no" },
        match g.priority_mode {
            PriorityMode::BelowOverride => "Below local override",
            PriorityMode::AboveOverride => "Above local override (stock)",
        },
        match g.dev_priority_mode {
            PriorityMode::BelowOverride => "Below DEVELOPMENT:",
            PriorityMode::AboveOverride => "Above DEVELOPMENT:",
        },
        if g.hot_reload_enabled { "on" } else { "off" },
        g.watch_file_count,
        g.plan.file_pin_count,
        g.plan.stale_pin_count,
    ));
    if let Some(prof) = g.user_cfg.active_profile_ref()
        && !prof.file_pins.is_empty()
    {
        out.push_str("File pins:\n");
        for (k, target) in &prof.file_pins {
            out.push_str(&format!(
                "  - [{}/{}] {} -> {}\n",
                k.tier.as_label(),
                k.bucket.as_label(),
                k.filename,
                target
            ));
        }
    }
    let diag_exe_dir = fs_os::current_exe_dir().unwrap_or_default();
    let diag_steam = is_steam_install(&diag_exe_dir, cfg!(target_os = "windows"));
    out.push_str(&format!(
        "Steam install: {} (ugc_seen={})\n",
        if diag_steam { "yes" } else { "no" },
        if STEAM_UGC_SEEN.load(Ordering::Acquire) { "yes" } else { "no" }
    ));
    if g.discovered_roots.is_empty() {
        out.push_str("Discovered roots: none\n");
    } else {
        out.push_str("Discovered roots:\n");
        for r in &g.discovered_roots {
            out.push_str(&format!("  - {r}\n"));
        }
    }
    if !g.user_cfg.links.is_empty() {
        out.push_str("Linked folders:\n");
        for l in &g.user_cfg.links {
            out.push_str(&format!("  - [{}] {} -> {}\n", l.tier.as_label(), l.uid(), l.path));
        }
    }
    if !g.plan.mods.is_empty() {
        out.push_str("Packages (priority order):\n");
        for (i, m) in g.plan.mods.iter().enumerate() {
            let st = if m.source_kind.is_orphan() {
                "ORPHAN"
            } else if m.mounted {
                "ON"
            } else if m.enabled {
                "HOLD"
            } else {
                "OFF"
            };
            out.push_str(&format!(
                "  #{idx} [{tier}/{badge} {st}] {uid} \"{title}\" ({ovr} ovr / {tot} files, wins={w}, lost={l}, 2da={tda})\n",
                idx = i + 1,
                tier = m.tier.as_label(),
                badge = m.source_kind.badge(),
                uid = m.uid,
                title = m.display_title,
                ovr = m.override_files,
                tot = m.total_files,
                w = m.conflict_wins,
                l = m.conflict_losses,
                tda = m.two_da_conflict_count,
            ));
        }
    }
    if !g.warnings.is_empty() {
        out.push_str("Warnings:\n");
        for w in &g.warnings {
            out.push_str(&format!("  ! {w}\n"));
        }
    }
    out
}

fn sanitize_tsv_field(s: &str) -> String {
    s.replace(['\t', '\r', '\n'], " ")
}

fn find_tileset_culprits_in_runtime(rt: &WorkshopRuntime, tileset: &str) -> String {
    let ts = tileset.trim().to_ascii_lowercase();
    if ts.is_empty() {
        return String::new();
    }
    let set_file = format!("{ts}.set");
    let prefix = format!("{ts}_");

    let mut set_lines: Vec<String> = Vec::new();
    let mut asset_lines: Vec<String> = Vec::new();

    if rt.local_dev_files.contains(&set_file) {
        set_lines.push(format!(
            "SET\tDEV\tlocal:development\tLocal development/\tprovides {set_file}"
        ));
    }
    if rt.local_override_files.contains(&set_file) {
        set_lines.push(format!(
            "SET\tOVR\tlocal:override\tLocal override/\tprovides {set_file}"
        ));
    }

    let pkg_by_hash: BTreeMap<u64, &ScannedPackage> =
        rt.scanned_cache.iter().map(|p| (p.uid_hash, p)).collect();

    for m in &rt.plan.mods {
        if !m.mounted || m.source_kind == ModSourceKind::Separator {
            continue;
        }
        let Some(pkg) = pkg_by_hash.get(&m.id) else {
            continue;
        };
        let mut has_set = false;
        let mut asset_count = 0u32;
        for f in &pkg.files {
            if f.stem_lower == ts && f.ext_lower == "set" {
                has_set = true;
            } else if f.stem_lower == ts || f.stem_lower.starts_with(&prefix) {
                asset_count = asset_count.saturating_add(1);
            }
        }
        if !has_set && asset_count == 0 {
            continue;
        }
        let badge = sanitize_tsv_field(m.source_kind.badge());
        let uid = sanitize_tsv_field(&m.uid);
        let title = sanitize_tsv_field(if m.display_title.trim().is_empty() {
            &m.uid
        } else {
            &m.display_title
        });
        if has_set {
            let detail = if asset_count > 0 {
                format!("provides {set_file} (+{asset_count} tileset files)")
            } else {
                format!("provides {set_file}")
            };
            set_lines.push(format!("SET\t{badge}\t{uid}\t{title}\t{detail}"));
        } else if asset_lines.len() < 8 {
            asset_lines.push(format!(
                "ASSET\t{badge}\t{uid}\t{title}\t{asset_count} tileset file(s)"
            ));
        }
    }

    let mut out = String::new();
    for line in set_lines.into_iter().chain(asset_lines.into_iter()) {
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// Return tab-separated lines describing mounted mods and local folders that provide `<tileset>.set`
/// (`SET`) or other `<tileset>_*` assets (`ASSET`), in priority order.
pub fn find_tileset_culprits_text(tileset: &str) -> String {
    let g = state().lock();
    find_tileset_culprits_in_runtime(&g, tileset)
}

fn push_str16(dst: &mut Vec<u8>, s: &str) {
    let b = s.as_bytes();
    let n = str16_clamped_len(s);
    dst.extend_from_slice(&(n as u16).to_le_bytes());
    dst.extend_from_slice(&b[..n]);
}

fn encode_runtime_snapshot(rt: &WorkshopRuntime, in_module: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(8192);
    out.extend_from_slice(&SNAPSHOT_MAGIC.to_le_bytes());
    out.extend_from_slice(&SNAPSHOT_VERSION.to_le_bytes());
    let mut flags: u16 = 0;
    if rt.enabled_boot {
        flags |= 1 << 0;
    }
    if rt.pending_apply {
        flags |= 1 << 1;
    }
    if rt.recursive {
        flags |= 1 << 2;
    }
    if rt.boot_scanned {
        flags |= 1 << 3;
    }
    if rt.plan.dev_master_off {
        flags |= 1 << 4;
    }
    if rt.hot_reload_enabled {
        flags |= 1 << 5;
    }
    if in_module {
        flags |= 1 << 6;
    }
    out.extend_from_slice(&flags.to_le_bytes());
    out.push(rt.priority_mode as u8);
    out.push(rt.dev_priority_mode as u8);
    out.extend_from_slice(&rt.acf_found_count.to_le_bytes());
    out.extend_from_slice(&rt.scan_ms.to_le_bytes());
    out.extend_from_slice(&(rt.mounted_override.len() as u32).to_le_bytes());
    out.extend_from_slice(&rt.plan.mounted_override_files.to_le_bytes());
    out.extend_from_slice(&(rt.mounted_dev.len() as u32).to_le_bytes());
    out.extend_from_slice(&rt.plan.mounted_dev_files.to_le_bytes());
    out.extend_from_slice(&(rt.plan.conflicts.len() as u32).to_le_bytes());
    out.extend_from_slice(&rt.plan.two_da_conflicts.to_le_bytes());
    out.extend_from_slice(&rt.watch_file_count.to_le_bytes());
    out.extend_from_slice(&rt.plan.file_pin_count.to_le_bytes());
    out.extend_from_slice(&rt.plan.stale_pin_count.to_le_bytes());
    push_str16(&mut out, &rt.last_error);
    push_str16(&mut out, &rt.user_cfg.active_profile);

    let p_count = rt.user_cfg.profiles.len().min(u16::MAX as usize);
    out.extend_from_slice(&(p_count as u16).to_le_bytes());
    for pname in rt.user_cfg.profiles.keys().take(p_count) {
        push_str16(&mut out, pname);
    }

    let root_count = rt.discovered_roots.len().min(u16::MAX as usize);
    out.extend_from_slice(&(root_count as u16).to_le_bytes());
    for r in rt.discovered_roots.iter().take(root_count) {
        push_str16(&mut out, r);
    }

    let l_count = rt.user_cfg.links.len().min(u16::MAX as usize);
    out.extend_from_slice(&(l_count as u16).to_le_bytes());
    for l in rt.user_cfg.links.iter().take(l_count) {
        out.push(l.tier as u8);
        push_str16(&mut out, &l.uid());
        push_str16(&mut out, &l.slug);
        push_str16(&mut out, &l.path);
    }

    out.extend_from_slice(&(rt.plan.mods.len() as u32).to_le_bytes());
    for m in &rt.plan.mods {
        out.extend_from_slice(&m.id.to_le_bytes());
        out.extend_from_slice(&m.steam_id.to_le_bytes());
        push_str16(&mut out, &m.uid);
        out.push(m.tier as u8);
        out.push(u8::from(m.enabled));
        out.push(u8::from(m.mounted));
        out.push(m.source as u8);
        out.push(m.source_kind as u8);
        out.push(m.title_source as u8);
        let mut mflags = 0u8;
        if m.has_manifest {
            mflags |= 1 << 0;
        }
        if m.is_archive {
            mflags |= 1 << 1;
        }
        if m.source_kind.is_separator() {
            mflags |= 1 << 2;
        }
        if m.sep_collapsed {
            mflags |= 1 << 3;
        }
        mflags |= (m.sep_color & 0x07) << 4;
        out.push(mflags);
        out.extend_from_slice(&m.override_files.to_le_bytes());
        out.extend_from_slice(&m.total_files.to_le_bytes());
        out.extend_from_slice(&m.size_bytes.to_le_bytes());
        out.extend_from_slice(&m.conflict_wins.to_le_bytes());
        out.extend_from_slice(&m.conflict_losses.to_le_bytes());
        out.extend_from_slice(&m.vanilla_shd_count.to_le_bytes());
        out.extend_from_slice(&m.uppercase_repaired.to_le_bytes());
        out.extend_from_slice(&m.nested_repaired.to_le_bytes());
        out.extend_from_slice(&m.misplaced_root_files.to_le_bytes());
        out.extend_from_slice(&m.oversized_resref_count.to_le_bytes());
        out.extend_from_slice(&m.dep_issue_count.to_le_bytes());
        out.extend_from_slice(&m.two_da_conflict_count.to_le_bytes());
        out.extend_from_slice(&m.pin_wins.to_le_bytes());
        out.extend_from_slice(&m.pin_losses.to_le_bytes());
        out.extend_from_slice(&m.time_updated.to_le_bytes());
        out.extend_from_slice(&m.buckets_mask.to_le_bytes());
        push_str16(&mut out, &m.display_title);
        push_str16(&mut out, &m.summary_desc);
        push_str16(&mut out, &m.install_path);
        push_str16(&mut out, &m.version);
        push_str16(&mut out, &m.author);
        push_str16(&mut out, &m.git_branch);
        push_str16(&mut out, &m.description);
        push_str16(&mut out, &m.tags);
        let rc = m.requires.len().min(u16::MAX as usize);
        out.extend_from_slice(&(rc as u16).to_le_bytes());
        for req in m.requires.iter().take(rc) {
            push_str16(&mut out, req);
        }
    }

    let c_count = rt.plan.conflicts.len().min(MAX_SNAPSHOT_CONFLICTS);
    out.extend_from_slice(&(c_count as u32).to_le_bytes());
    let pinned_conflicts = rt.plan.conflicts.iter().filter(|c| !c.pinned_target.is_empty());
    let unpinned_conflicts = rt.plan.conflicts.iter().filter(|c| c.pinned_target.is_empty());
    for c in pinned_conflicts.chain(unpinned_conflicts).take(c_count) {
        out.push(c.tier as u8);
        let mut cflags = 0u8;
        if c.winner_is_local {
            cflags |= 1 << 0;
        }
        if c.is_2da {
            cflags |= 1 << 1;
        }
        if !c.pinned_target.is_empty() {
            cflags |= 1 << 2;
        }
        if c.pin_stale {
            cflags |= 1 << 3;
        }
        if c.local_participates {
            cflags |= 1 << 4;
        }
        if c.natural_winner_is_local {
            cflags |= 1 << 5;
        }
        out.push(cflags);
        push_str16(&mut out, c.bucket.as_label());
        push_str16(&mut out, &c.filename);
        out.extend_from_slice(&c.winner_id.to_le_bytes());
        push_str16(&mut out, &c.winner_uid);
        push_str16(&mut out, &c.natural_winner_uid);
        push_str16(&mut out, &c.pinned_target);
        let sc = c.shadowed_ids.len().min(u16::MAX as usize);
        out.extend_from_slice(&(sc as u16).to_le_bytes());
        for idx in 0..sc {
            out.extend_from_slice(&c.shadowed_ids[idx].to_le_bytes());
            let suid = c.shadowed_uids.get(idx).map(String::as_str).unwrap_or("");
            push_str16(&mut out, suid);
        }
        let cc = c.candidate_uids.len().min(u16::MAX as usize);
        out.extend_from_slice(&(cc as u16).to_le_bytes());
        for cuid in c.candidate_uids.iter().take(cc) {
            push_str16(&mut out, cuid);
        }
    }

    let up_count = rt.plan.unmatched_pins.len().min(u16::MAX as usize);
    out.extend_from_slice(&(up_count as u16).to_le_bytes());
    for u in rt.plan.unmatched_pins.iter().take(up_count) {
        out.push(u.tier as u8);
        out.push(u8::from(u.target_active));
        push_str16(&mut out, u.bucket.as_label());
        push_str16(&mut out, &u.filename);
        push_str16(&mut out, &u.pinned_target);
    }

    let di_count = rt.plan.dep_issues.len().min(u16::MAX as usize);
    out.extend_from_slice(&(di_count as u16).to_le_bytes());
    for iss in rt.plan.dep_issues.iter().take(di_count) {
        out.push(iss.kind as u8);
        push_str16(&mut out, &iss.mod_uid);
        push_str16(&mut out, &iss.target);
        push_str16(&mut out, &iss.message);
    }

    let he_count = rt.hot_reload_events.len().min(u16::MAX as usize);
    out.extend_from_slice(&(he_count as u16).to_le_bytes());
    for ev in rt.hot_reload_events.iter().rev().take(he_count) {
        out.extend_from_slice(&ev.timestamp_ms.to_le_bytes());
        push_str16(&mut out, &ev.package_name);
        push_str16(&mut out, &ev.file_label);
        push_str16(&mut out, &ev.action);
    }

    let w_count = rt.warnings.len().min(u16::MAX as usize);
    out.extend_from_slice(&(w_count as u16).to_le_bytes());
    for w in rt.warnings.iter().take(w_count) {
        push_str16(&mut out, w);
    }

    out
}

pub fn encode_snapshot() -> Vec<u8> {
    let in_module = !unsafe { live_module(&APP_MGR_SYM) }.is_null();
    let g = state().lock();
    encode_runtime_snapshot(&g, in_module)
}

pub struct WorkshopRustService;

impl RustService for WorkshopRustService {
    fn name(&self) -> &'static str {
        "WorkshopService"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        if !ENABLED_BOOT.load(Ordering::Acquire) {
            ctx.log
                .info("Workshop: disabled by config (workshop.enabled=0) -- running stock");
            return Ok(());
        }

        if !require_classes(
            ctx,
            &["CExoBase", "CExoKeyTable", "CKeyTableEntry", "CSteamInstalledMod"],
            "Workshop",
        ) {
            let mut g = state().lock();
            g.last_error = String::from("CExoBase/CExoKeyTable/CKeyTableEntry/CSteamInstalledMod layout row unresolved");
            return Err("Workshop: missing required layout");
        }

        let required_syms = [
            SymId::AppManager,
            SymId::ExoBase,
            SymId::ExoResMan,
            SymId::AliasAdd,
            SymId::AliasDelete,
            SymId::AliasResolveFileName,
            SymId::ExoBaseGetDirAndWorkshopList,
            SymId::ExoBaseGetResourceExtension,
            SymId::ResManAddResourceDirectory,
            SymId::ResManRemoveResourceDirectory,
            SymId::ResManUpdateResourceDirectory,
            SymId::ResManAddEncapsulatedResourceFile,
            SymId::ResManAddKeyTable,
            SymId::ResManRemoveEncapsulatedResourceFile,
            SymId::ResManUpdateEncapsulatedResourceFile,
            SymId::ResManGetKeyEntry,
            SymId::CResDump,
            SymId::ResManSetupDefaultSearchPath,
            SymId::ExoStringListAdd,
            SymId::ExoStringInit,
            SymId::ExoStringDtor,
            SymId::InstalledModListSetSize,
        ];
        if !require_syms(ctx, &required_syms, "Workshop") {
            let mut g = state().lock();
            g.last_error = String::from("Required ResMan/Alias symbol unresolved");
            return Err("Workshop: missing required symbol");
        }

        APP_MGR_SYM.store(
            core::ptr::with_exposed_provenance_mut(ctx.symbols.resolve(ctx.builds, SymId::AppManager) as usize),
            Ordering::Release,
        );
        EXO_BASE_SYM.store(
            core::ptr::with_exposed_provenance_mut(ctx.symbols.resolve(ctx.builds, SymId::ExoBase) as usize),
            Ordering::Release,
        );
        EXO_RESMAN_SYM.store(
            core::ptr::with_exposed_provenance_mut(ctx.symbols.resolve(ctx.builds, SymId::ExoResMan) as usize),
            Ordering::Release,
        );
        let steam_sym = ctx.symbols.resolve(ctx.builds, SymId::ExoSteam);
        EXO_STEAM_SYM.store(
            if steam_sym > 0 {
                core::ptr::with_exposed_provenance_mut(steam_sym as usize)
            } else {
                core::ptr::null_mut()
            },
            Ordering::Release,
        );

        let setup_orig = ctx
            .hooks
            .install_sym(SymId::ResManSetupDefaultSearchPath, on_setup_default_search_path as *const () as usize as isize);
        if !store_trampoline(&ORIG_SETUP_SEARCH_PATH, setup_orig) {
            let msg = "Workshop: SetupDefaultSearchPath hook refused -- standing down";
            state().lock().last_error = String::from(msg);
            ctx.log.always(msg);
            return Err(msg);
        }

        let kt_slot = ctx.hooks.chain_sym(
            SymId::ResManAddKeyTable,
            on_add_key_table as *const () as usize as isize,
            100,
        );
        ORIG_ADD_KEY_TABLE.store(kt_slot.cast::<c_void>(), Ordering::Release);
        if !kt_slot.is_null() {
            USERPATCH_INTERCEPTED.store(true, Ordering::Release);
        } else {
            ctx.log.always(
                "Workshop: ResManAddKeyTable hook refused -- stock userpatch.ini mounts will remain unmanaged at 13M",
            );
        }

        let dir_orig = ctx
            .hooks
            .install_sym(SymId::ExoBaseGetDirAndWorkshopList, on_get_dir_and_workshop_list as *const () as usize as isize);
        if !store_trampoline(&ORIG_GET_DIR_WORKSHOP_LIST, dir_orig) {
            let msg = "Workshop: GetDirectoryAndWorkshopList hook refused -- standing down";
            state().lock().last_error = String::from(msg);
            ctx.log.always(msg);
            return Err(msg);
        }

        #[cfg(target_os = "windows")]
        let resolve_handler = on_resolve_file_name_win64 as *const () as usize as isize;
        #[cfg(not(target_os = "windows"))]
        let resolve_handler = on_resolve_file_name_itanium as *const () as usize as isize;
        let res_orig = ctx.hooks.install_sym(SymId::AliasResolveFileName, resolve_handler);
        if !store_trampoline(&ORIG_RESOLVE_FILENAME, res_orig) {
            let msg = "Workshop: AliasResolveFileName hook refused -- standing down";
            state().lock().last_error = String::from(msg);
            ctx.log.always(msg);
            return Err(msg);
        }

        if ctx.symbols.resolve(ctx.builds, SymId::SteamResolveWorkshopFilename) > 0 {
            let o = ctx.hooks.install_sym(
                SymId::SteamResolveWorkshopFilename,
                on_steam_resolve_workshop_filename as *const () as usize as isize,
            );
            if !store_trampoline(&ORIG_STEAM_RESOLVE_FILENAME, o) {
                let msg = "Workshop: SteamResolveWorkshopFilename hook refused";
                state().lock().last_error = String::from(msg);
                ctx.log.always(msg);
            }
        }
        if ctx.symbols.resolve(ctx.builds, SymId::SteamGetWorkshopPathsForAlias) > 0 {
            #[cfg(target_os = "windows")]
            let h = on_get_workshop_paths_win64 as *const () as usize as isize;
            #[cfg(not(target_os = "windows"))]
            let h = on_get_workshop_paths_itanium as *const () as usize as isize;
            let o = ctx.hooks.install_sym(SymId::SteamGetWorkshopPathsForAlias, h);
            if !store_trampoline(&ORIG_STEAM_GET_PATHS, o) {
                let msg = "Workshop: SteamGetWorkshopPathsForAlias hook refused -- standing down";
                state().lock().last_error = String::from(msg);
                ctx.log.always(msg);
                return Err(msg);
            }
        }
        if ctx.symbols.resolve(ctx.builds, SymId::SteamGetSubscribedWorkshopItems) > 0 {
            #[cfg(target_os = "windows")]
            let h = on_get_subscribed_items_win64 as *const () as usize as isize;
            #[cfg(not(target_os = "windows"))]
            let h = on_get_subscribed_items_itanium as *const () as usize as isize;
            let o = ctx.hooks.install_sym(SymId::SteamGetSubscribedWorkshopItems, h);
            if !store_trampoline(&ORIG_STEAM_GET_SUBSCRIBED, o) {
                let msg = "Workshop: SteamGetSubscribedWorkshopItems hook refused";
                state().lock().last_error = String::from(msg);
                ctx.log.always(msg);
            }
        }
        if ctx.symbols.resolve(ctx.builds, SymId::SteamUgcLoad) > 0 {
            let o = ctx
                .hooks
                .install_sym(SymId::SteamUgcLoad, on_steam_ugc_load as *const () as usize as isize);
            if !store_trampoline(&ORIG_STEAM_UGC_LOAD, o) {
                // On Linux, CSteamInternal::UGCLoad opens with a 6-byte early-return prologue
                // (mov/test/jne/repz ret) that funchook refuses to patch. UGCLoad only populates
                // CSteamInternal's internal metadata array and mounts no KeyTables; all actual
                // Workshop path/file resolution is already intercepted by the hooks above.
                ctx.log.info("Workshop: SteamUgcLoad hook unavailable -- continuing with ResMan/Steam path hooks");
            }
        }

        let _ = ctx.frames.register_native(PHASE_START, 4, on_frame_start, 0, "Workshop");
        HOOKS_ACTIVE.store(true, Ordering::Release);
        ctx.log.info("Workshop: hooks installed (ready for multi-tier search-path mount)");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::services::workshop::{InstalledAcfEntry, LOCAL_PIN_TARGET};

    fn read_u16(b: &[u8], pos: &mut usize) -> u16 {
        let v = u16::from_le_bytes([b[*pos], b[*pos + 1]]);
        *pos += 2;
        v
    }
    fn read_u32(b: &[u8], pos: &mut usize) -> u32 {
        let v = u32::from_le_bytes([b[*pos], b[*pos + 1], b[*pos + 2], b[*pos + 3]]);
        *pos += 4;
        v
    }
    fn read_str16(b: &[u8], pos: &mut usize) -> String {
        let len = read_u16(b, pos) as usize;
        let s = String::from_utf8(b[*pos..*pos + len].to_vec()).unwrap();
        *pos += len;
        s
    }

    #[test]
    fn snapshot_v4_roundtrip() {
        let mut rt = WorkshopRuntime::default();
        rt.enabled_boot = true;
        rt.boot_scanned = true;
        rt.hot_reload_enabled = true;
        rt.user_dir = String::from("/mem/nwn");
        rt.cfg_dir = String::from("/mem/nwn");
        rt.user_cfg.titles.insert(String::from("ws:42"), String::from("Alpha Workshop"));
        rt.user_cfg.steam_descs.insert(42, String::from("Workshop desc"));
        assert!(set_file_pin(&mut rt.user_cfg, ModTier::Override, AliasBucket::Override, "unmatched.tga", "ws:42"));
        rt.scanned_cache = vec![ScannedPackage {
            uid: String::from("ws:42"),
            uid_hash: mod_uid_hash("ws:42"),
            steam_id: 42,
            tier: ModTier::Override,
            source_kind: ModSourceKind::WorkshopAcf,
            is_archive: false,
            archive_restype: 0,
            archive_size_bytes: 0,
            has_manifest: false,
            manifest: None,
            git_branch: String::new(),
            install_path: String::from("/steam/704450/42"),
            acf_present_for_root: true,
            acf_installed: Some(InstalledAcfEntry {
                size: 100,
                time_updated: 77,
                manifest: String::from("1"),
            }),
            acf_time_updated: 77,
            hint_title: String::new(),
            local_description: String::new(),
            local_tags: String::new(),
            files: Vec::new(),
            misplaced_root_files: 0,
            userpatch_index: None,
        }];
        rt.hot_reload_events.push(HotReloadEvent {
            timestamp_ms: 1234,
            package_name: String::from("Live Shader Repo"),
            file_label: String::from("cx_own_fs.shd"),
            action: String::from("modified"),
        });
        recompute_plan_locked(&mut rt);

        let bytes = encode_runtime_snapshot(&rt, false);
        let mut pos = 0usize;
        assert_eq!(read_u32(&bytes, &mut pos), SNAPSHOT_MAGIC);
        assert_eq!(read_u16(&bytes, &mut pos), 4);
        let _flags = read_u16(&bytes, &mut pos);
        let _pm = bytes[pos]; pos += 1;
        let _dpm = bytes[pos]; pos += 1;
        let _acf = read_u32(&bytes, &mut pos);
        let _ms = read_u32(&bytes, &mut pos);
        let _mo = read_u32(&bytes, &mut pos);
        let _mof = read_u32(&bytes, &mut pos);
        let _md = read_u32(&bytes, &mut pos);
        let _mdf = read_u32(&bytes, &mut pos);
        let _tc = read_u32(&bytes, &mut pos);
        let _tda = read_u32(&bytes, &mut pos);
        let _wf = read_u32(&bytes, &mut pos);
        assert_eq!(read_u32(&bytes, &mut pos), 1); // file_pin_count
        assert_eq!(read_u32(&bytes, &mut pos), 0); // stale_pin_count
        let _err = read_str16(&bytes, &mut pos);
        assert_eq!(read_str16(&bytes, &mut pos), "default");
        let profs = read_u16(&bytes, &mut pos);
        assert_eq!(profs, 1);
        assert_eq!(read_str16(&bytes, &mut pos), "default");
        assert!(bytes.windows(b"unmatched.tga".len()).any(|w| w == b"unmatched.tga"));
    }

    // Exercise real `fs_os` directory traversal and atomic file writes (stubbed under `cfg(miri)`).
    #[cfg(not(miri))]
    #[test]
    fn multisource_folder_scan_reads_manifest_git_and_ignores_dotgit() {
        let base = std::env::temp_dir()
            .join(format!("cx-ws-multi-{}", monotonic_ms()))
            .to_string_lossy()
            .into_owned();
        let dev_repo = format!("{base}/development/test_repo");
        let ovr_pack = format!("{base}/override/ui_pack/override");
        assert!(fs_os::create_dir_all(&format!("{dev_repo}/.git")));
        assert!(fs_os::create_dir_all(&format!("{dev_repo}/shaders")));
        assert!(fs_os::create_dir_all(&ovr_pack));

        assert!(fs_os::write_file_atomic(
            &format!("{dev_repo}/.git/HEAD"),
            b"ref: refs/heads/feat/live-shaders\n"
        ));
        assert!(fs_os::write_file_atomic(
            &format!("{dev_repo}/cx-mod.toml"),
            b"id = \"test_repo\"\nname = \"Live Shader Repo\"\nversion = \"1.2.0\"\nrequires = [\"ui_pack\"]\n"
        ));
        assert!(fs_os::write_file_atomic(
            &format!("{dev_repo}/shaders/cx_own_fs.shd"),
            b"void main() {}\n"
        ));
        assert!(fs_os::write_file_atomic(
            &format!("{ovr_pack}/appearance.2da"),
            b"2DA V2.0\n"
        ));

        let scan = scan_package_folder(&dev_repo, ModSourceKind::DevFolder, true);
        assert!(scan.has_manifest);
        assert_eq!(scan.git_branch, "feat/live-shaders");
        assert!(scan.files.iter().any(|f| f.stem_lower == "cx_own_fs" && f.ext_lower == "shd"));
        // `.git` contents must be ignored cleanly
        assert!(!scan.files.iter().any(|f| f.exact_disk_path.contains(".git")));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn winning_resources_and_diff_handle_toggles_reorders_prio_mode_and_archives() {
        let mut rt = WorkshopRuntime::default();
        rt.enabled_boot = true;
        rt.boot_scanned = true;
        rt.priority_mode = PriorityMode::BelowOverride;
        rt.dev_priority_mode = PriorityMode::AboveOverride;
        rt.local_override_files.insert(String::from("local_only.tga"));
        rt.local_override_files.insert(String::from("shared.tga"));
        rt.local_override_stats.insert(String::from("local_only.tga"), (100, 10));
        rt.local_override_stats.insert(String::from("shared.tga"), (120, 10));

        let make_file = |stem: &str, ext: &str, path: &str, size: u64| ScannedFile {
            bucket: AliasBucket::Override,
            rel_depth: 0,
            stem_lower: String::from(stem),
            ext_lower: String::from(ext),
            exact_disk_path: String::from(path),
            had_uppercase: false,
            had_nested_subdir: false,
            size_bytes: size,
        };

        rt.scanned_cache = vec![
            ScannedPackage {
                uid: String::from("ws:100"),
                uid_hash: mod_uid_hash("ws:100"),
                steam_id: 100,
                tier: ModTier::Override,
                source_kind: ModSourceKind::WorkshopAcf,
                is_archive: false,
                archive_restype: 0,
                archive_size_bytes: 0,
                has_manifest: false,
                manifest: None,
                git_branch: String::new(),
                install_path: String::from("/mods/ws_100"),
                acf_present_for_root: false,
                acf_installed: None,
                acf_time_updated: 0,
                hint_title: String::from("Mod A"),
                local_description: String::new(),
                local_tags: String::new(),
                files: vec![
                    make_file("shared", "tga", "/mods/ws_100/shared.tga", 200),
                    make_file("mod_a", "mdl", "/mods/ws_100/mod_a.mdl", 300),
                ],
                misplaced_root_files: 0,
                userpatch_index: None,
            },
            ScannedPackage {
                uid: String::from("ws:200"),
                uid_hash: mod_uid_hash("ws:200"),
                steam_id: 200,
                tier: ModTier::Override,
                source_kind: ModSourceKind::WorkshopAcf,
                is_archive: false,
                archive_restype: 0,
                archive_size_bytes: 0,
                has_manifest: false,
                manifest: None,
                git_branch: String::new(),
                install_path: String::from("/mods/ws_200"),
                acf_present_for_root: false,
                acf_installed: None,
                acf_time_updated: 0,
                hint_title: String::from("Mod B"),
                local_description: String::new(),
                local_tags: String::new(),
                files: vec![
                    make_file("shared", "tga", "/mods/ws_200/shared.tga", 220),
                    make_file("mod_b", "2da", "/mods/ws_200/mod_b.2da", 400),
                ],
                misplaced_root_files: 0,
                userpatch_index: None,
            },
            ScannedPackage {
                uid: String::from("dev:my_pack"),
                uid_hash: mod_uid_hash("dev:my_pack"),
                steam_id: 0,
                tier: ModTier::Development,
                source_kind: ModSourceKind::DevFolder,
                is_archive: false,
                archive_restype: 0,
                archive_size_bytes: 0,
                has_manifest: false,
                manifest: None,
                git_branch: String::new(),
                install_path: String::from("/dev/my_pack"),
                acf_present_for_root: false,
                acf_installed: None,
                acf_time_updated: 0,
                hint_title: String::from("My Dev Pack"),
                local_description: String::new(),
                local_tags: String::new(),
                files: vec![make_file("dev_tex", "dds", "/dev/my_pack/dev_tex.dds", 50)],
                misplaced_root_files: 0,
                userpatch_index: None,
            },
            ScannedPackage {
                uid: String::from("dev:arch_hak"),
                uid_hash: mod_uid_hash("dev:arch_hak"),
                steam_id: 0,
                tier: ModTier::Development,
                source_kind: ModSourceKind::DevArchive,
                is_archive: true,
                archive_restype: 2061,
                archive_size_bytes: 512,
                has_manifest: false,
                manifest: None,
                git_branch: String::new(),
                install_path: String::from("/dev/arch.hak"),
                acf_present_for_root: false,
                acf_installed: None,
                acf_time_updated: 0,
                hint_title: String::from("arch.hak"),
                local_description: String::new(),
                local_tags: String::new(),
                files: vec![make_file("hak_res", "mdl", "/dev/arch.hak", 0)],
                misplaced_root_files: 0,
                userpatch_index: None,
            },
        ];
        rt.pkg_file_mtimes.insert(String::from("/mods/ws_100/shared.tga"), 100);
        rt.pkg_file_mtimes.insert(String::from("/mods/ws_100/mod_a.mdl"), 100);
        rt.pkg_file_mtimes.insert(String::from("/mods/ws_200/shared.tga"), 200);
        rt.pkg_file_mtimes.insert(String::from("/mods/ws_200/mod_b.2da"), 200);
        rt.pkg_file_mtimes.insert(String::from("/dev/my_pack/dev_tex.dds"), 200);
        rt.archive_mtimes.insert(String::from("/dev/arch.hak"), 300);

        let _ = toggle_mod_uid(&mut rt.user_cfg, ModTier::Override, "ws:100", true);
        let _ = toggle_mod_uid(&mut rt.user_cfg, ModTier::Override, "ws:200", true);
        let _ = toggle_mod_uid(&mut rt.user_cfg, ModTier::Development, "dev:my_pack", true);
        let _ = toggle_mod_uid(&mut rt.user_cfg, ModTier::Development, "dev:arch_hak", true);
        let _ = activate_mod_uid_at(&mut rt.user_cfg, ModTier::Override, "ws:200", 0, &[String::from("ws:100"), String::from("ws:200")]);
        recompute_plan_locked(&mut rt);

        let snap0 = collect_winning_resources_locked(&rt);
        assert_eq!(snap0[&(String::from("shared"), String::from("tga"))].source_id, "local:override");
        assert_eq!(snap0[&(String::from("hak_res"), String::from("mdl"))].mtime_ns, 300);

        // Priority mode flip: AboveOverride makes ws:200 overtake local:override for shared.tga.
        rt.priority_mode = PriorityMode::AboveOverride;
        recompute_plan_locked(&mut rt);
        let snap1 = collect_winning_resources_locked(&rt);
        let d1 = diff_winning_resources(&snap0, &snap1);
        assert_eq!(snap1[&(String::from("shared"), String::from("tga"))].source_id, "ws:200");
        assert!(d1.iter().any(|it| it.resref_lower == "shared" && it.ext_lower == "tga" && it.action == "swapped"));

        // Reorder ws:100 above ws:200: shared.tga swaps to ws:100.
        let vis = rt.plan.override_visible_uids.clone();
        assert!(move_mod_uid(&mut rt.user_cfg, ModTier::Override, "ws:100", -1, &vis));
        recompute_plan_locked(&mut rt);
        let snap2 = collect_winning_resources_locked(&rt);
        let d2 = diff_winning_resources(&snap1, &snap2);
        assert_eq!(snap2[&(String::from("shared"), String::from("tga"))].source_id, "ws:100");
        assert!(d2.iter().any(|it| it.resref_lower == "shared" && it.action == "swapped" && it.package_name == "Mod A"));

        // Disable ws:200: mod_b.2da disappears ("removed").
        assert!(toggle_mod_uid(&mut rt.user_cfg, ModTier::Override, "ws:200", false));
        recompute_plan_locked(&mut rt);
        let snap3 = collect_winning_resources_locked(&rt);
        let d3 = diff_winning_resources(&snap2, &snap3);
        assert!(d3.iter().any(|it| it.resref_lower == "mod_b" && it.ext_lower == "2da" && it.action == "removed"));

        // Archive & loose file mtime bumps show as "modified".
        rt.archive_mtimes.insert(String::from("/dev/arch.hak"), 450);
        rt.pkg_file_mtimes.insert(String::from("/dev/my_pack/dev_tex.dds"), 999);
        let snap4 = collect_winning_resources_locked(&rt);
        let d4 = diff_winning_resources(&snap3, &snap4);
        assert!(d4.iter().any(|it| it.resref_lower == "hak_res" && it.ext_lower == "mdl" && it.action == "modified"));
        assert!(d4.iter().any(|it| it.resref_lower == "dev_tex" && it.ext_lower == "dds" && it.action == "modified"));
    }

    #[test]
    fn chunked_hot_reload_outbox_drains_all_items_without_truncation() {
        let mut outbox: Vec<HotReloadDispatchItem> = (0..12)
            .map(|i| HotReloadDispatchItem {
                resref_lower: format!("asset_{i:02}"),
                ext_lower: String::from("tga"),
                package_name: String::from("Dev Pack Alpha"),
                action: String::from("modified"),
            })
            .collect();

        let mut decoded = Vec::new();
        let mut chunks = 0usize;
        loop {
            let chunk = drain_hot_reload_batch_from(&mut outbox, 120);
            if chunk.is_empty() {
                break;
            }
            assert!(chunk.len() <= 120);
            chunks += 1;
            let mut pos = 0usize;
            let cnt = read_u16(&chunk, &mut pos) as usize;
            for _ in 0..cnt {
                let rr = read_str16(&chunk, &mut pos);
                let ext = read_str16(&chunk, &mut pos);
                let pkg = read_str16(&chunk, &mut pos);
                let act = read_str16(&chunk, &mut pos);
                decoded.push(HotReloadDispatchItem {
                    resref_lower: rr,
                    ext_lower: ext,
                    package_name: pkg,
                    action: act,
                });
            }
            assert_eq!(pos, chunk.len());
        }

        assert!(chunks >= 3, "expected multiple chunks under 120-byte budget, got {chunks}");
        assert_eq!(decoded.len(), 12);
        for (i, it) in decoded.iter().enumerate() {
            assert_eq!(it.resref_lower, format!("asset_{i:02}"));
            assert_eq!(it.ext_lower, "tga");
            assert_eq!(it.action, "modified");
        }
        assert!(outbox.is_empty());
    }

    #[test]
    fn dev_watch_defaults_off_and_separator_host_ops_preserve_pending_flags() {
        assert!(!HOT_RELOAD_ENABLED.load(Ordering::Acquire));
        let mut rt = WorkshopRuntime::default();
        rt.enabled_boot = true;
        rt.recursive = true;
        rt.hot_reload_enabled = false;
        assert!(!rt.hot_reload_enabled);

        let uid_mod = String::from("ovr:mod_one");
        rt.scanned_cache.push(ScannedPackage {
            uid: uid_mod.clone(),
            uid_hash: mod_uid_hash(&uid_mod),
            steam_id: 0,
            tier: ModTier::Override,
            source_kind: ModSourceKind::LocalOverrideFolder,
            is_archive: false,
            archive_restype: 0,
            archive_size_bytes: 0,
            has_manifest: false,
            manifest: None,
            git_branch: String::new(),
            install_path: String::from("/ovr/mod_one"),
            acf_present_for_root: false,
            acf_installed: None,
            acf_time_updated: 0,
            hint_title: String::from("Mod One"),
            local_description: String::new(),
            local_tags: String::new(),
            files: Vec::new(),
            misplaced_root_files: 0,
            userpatch_index: None,
        });
        recompute_plan_locked(&mut rt);
        let sep_uid = core_add_separator(
            &mut rt.user_cfg,
            ModTier::Override,
            "Lighting Section",
            3,
            &rt.plan.override_visible_uids,
            Some(0),
        );
        assert!(is_separator_uid(&sep_uid));
        assert!(core_set_separator_collapsed(&mut rt.user_cfg, &sep_uid, true));
        assert!(core_set_separator_color(&mut rt.user_cfg, &sep_uid, 5));
        recompute_plan_locked(&mut rt);

        let snap_bytes = encode_runtime_snapshot(&rt, false);
        assert!(snap_bytes.windows(sep_uid.len()).any(|w| w == sep_uid.as_bytes()));
        let mod_row = rt.plan.mods.iter().find(|m| m.uid == sep_uid).unwrap();
        assert_eq!(mod_row.sep_color, 5);
        assert!(mod_row.sep_collapsed);
        assert!(mod_row.source_kind.is_separator());

        // Snapshot status line counts only real mods, not separators.
        let status = format_status_line_locked(&rt);
        assert!(status.contains("Override 1/1"));
        assert!(core_remove_separator(&mut rt.user_cfg, ModTier::Override, &sep_uid));
    }

    #[test]
    fn mounted_baseline_diffs_override_toggle_after_plan_recompute() {
        let mut rt = WorkshopRuntime::default();
        rt.enabled_boot = true;
        rt.recursive = true;
        rt.user_dir = String::from("/nwn");

        let ovr_uid = String::from("ws:4242");
        let ovr_files = vec![
            ScannedFile {
                bucket: AliasBucket::Override,
                rel_depth: 1,
                stem_lower: String::from("ttf01_a01_01"),
                ext_lower: String::from("mdl"),
                exact_disk_path: String::from("/ws/4242/override/ttf01_a01_01.mdl"),
                had_uppercase: false,
                had_nested_subdir: false,
                size_bytes: 1200,
            },
            ScannedFile {
                bucket: AliasBucket::Override,
                rel_depth: 1,
                stem_lower: String::from("ttf01_dirt"),
                ext_lower: String::from("dds"),
                exact_disk_path: String::from("/ws/4242/override/ttf01_dirt.dds"),
                had_uppercase: false,
                had_nested_subdir: false,
                size_bytes: 2048,
            },
            ScannedFile {
                bucket: AliasBucket::Override,
                rel_depth: 1,
                stem_lower: String::from("ttf01_dirt"),
                ext_lower: String::from("mtr"),
                exact_disk_path: String::from("/ws/4242/override/ttf01_dirt.mtr"),
                had_uppercase: false,
                had_nested_subdir: false,
                size_bytes: 256,
            },
        ];
        rt.scanned_cache.push(ScannedPackage {
            uid: ovr_uid.clone(),
            uid_hash: mod_uid_hash(&ovr_uid),
            steam_id: 4242,
            tier: ModTier::Override,
            source_kind: ModSourceKind::WorkshopAcf,
            is_archive: false,
            archive_restype: 0,
            archive_size_bytes: 0,
            has_manifest: false,
            manifest: None,
            git_branch: String::new(),
            install_path: String::from("/ws/4242"),
            acf_present_for_root: true,
            acf_installed: Some(InstalledAcfEntry {
                size: 100,
                time_updated: 1,
                manifest: String::from("1"),
            }),
            acf_time_updated: 1,
            hint_title: String::from("Tileset Overhaul"),
            local_description: String::new(),
            local_tags: String::new(),
            files: ovr_files,
            misplaced_root_files: 0,
            userpatch_index: None,
        });
        for p in &rt.scanned_cache[0].files {
            rt.pkg_file_mtimes.insert(p.exact_disk_path.clone(), 100);
        }

        recompute_plan_locked(&mut rt);
        rt.mounted_override_winning = collect_tier_winning_resources_locked(&rt, ModTier::Override);
        rt.mounted_dev_winning = collect_tier_winning_resources_locked(&rt, ModTier::Development);
        assert_eq!(rt.mounted_override_winning.len(), 3);

        // Disabling the override mod recomputes rt.plan immediately before reload runs.
        assert!(toggle_mod_uid(&mut rt.user_cfg, ModTier::Override, &ovr_uid, false));
        recompute_plan_locked(&mut rt);

        // Diffing against the last mounted baseline still detects all 3 removed assets.
        let before_disable = merge_winning_tiers(&rt.mounted_override_winning, &rt.mounted_dev_winning);
        let new_ovr = collect_tier_winning_resources_locked(&rt, ModTier::Override);
        let new_dev = collect_tier_winning_resources_locked(&rt, ModTier::Development);
        let after_disable = merge_winning_tiers(&new_ovr, &new_dev);
        let removed = diff_winning_resources(&before_disable, &after_disable);
        assert_eq!(removed.len(), 3);
        assert!(removed.iter().all(|it| it.action == "removed"));

        // Dev-tier live remount while an Override change is pending must NOT swallow pending Override diffs.
        let dev_after_remount = merge_winning_tiers(&rt.mounted_override_winning, &new_dev);
        assert_eq!(diff_winning_resources(&before_disable, &dev_after_remount).len(), 0);

        // Record disabled mount state, then re-enable: diff emits 3 added assets.
        rt.mounted_override_winning = new_ovr;
        rt.mounted_dev_winning = new_dev;
        assert!(toggle_mod_uid(&mut rt.user_cfg, ModTier::Override, &ovr_uid, true));
        recompute_plan_locked(&mut rt);

        let before_enable = merge_winning_tiers(&rt.mounted_override_winning, &rt.mounted_dev_winning);
        let after_enable = collect_winning_resources_locked(&rt);
        let added = diff_winning_resources(&before_enable, &after_enable);
        assert_eq!(added.len(), 3);
        assert!(added.iter().all(|it| it.action == "added"));
    }

    #[test]
    fn file_pin_swaps_winning_resource_and_emits_single_hot_reload_diff() {
        let mut rt = WorkshopRuntime::default();
        rt.enabled_boot = true;
        rt.boot_scanned = true;
        rt.priority_mode = PriorityMode::AboveOverride;
        rt.local_override_files.insert(String::from("shared.tga"));
        rt.local_override_stats.insert(String::from("shared.tga"), (50, 5));

        let mk = |stem: &str, ext: &str, path: &str| ScannedFile {
            bucket: AliasBucket::Override,
            rel_depth: 0,
            stem_lower: String::from(stem),
            ext_lower: String::from(ext),
            exact_disk_path: String::from(path),
            had_uppercase: false,
            had_nested_subdir: false,
            size_bytes: 100,
        };
        rt.scanned_cache = vec![
            ScannedPackage {
                uid: String::from("ws:10"),
                uid_hash: mod_uid_hash("ws:10"),
                steam_id: 10,
                tier: ModTier::Override,
                source_kind: ModSourceKind::WorkshopAcf,
                is_archive: false,
                archive_restype: 0,
                archive_size_bytes: 0,
                has_manifest: false,
                manifest: None,
                git_branch: String::new(),
                install_path: String::from("/ws/10"),
                acf_present_for_root: false,
                acf_installed: None,
                acf_time_updated: 0,
                hint_title: String::from("Mod Ten"),
                local_description: String::new(),
                local_tags: String::new(),
                files: vec![
                    mk("shared", "tga", "/ws/10/shared.tga"),
                    mk("only_ten", "tga", "/ws/10/only_ten.tga"),
                ],
                misplaced_root_files: 0,
                userpatch_index: None,
            },
            ScannedPackage {
                uid: String::from("ws:20"),
                uid_hash: mod_uid_hash("ws:20"),
                steam_id: 20,
                tier: ModTier::Override,
                source_kind: ModSourceKind::WorkshopAcf,
                is_archive: false,
                archive_restype: 0,
                archive_size_bytes: 0,
                has_manifest: false,
                manifest: None,
                git_branch: String::new(),
                install_path: String::from("/ws/20"),
                acf_present_for_root: false,
                acf_installed: None,
                acf_time_updated: 0,
                hint_title: String::from("Mod Twenty"),
                local_description: String::new(),
                local_tags: String::new(),
                files: vec![mk("shared", "tga", "/ws/20/shared.tga")],
                misplaced_root_files: 0,
                userpatch_index: None,
            },
        ];
        rt.user_cfg.ensure_active_profile().override_order =
            vec![String::from("ws:10"), String::from("ws:20")];
        rt.pkg_file_mtimes.insert(String::from("/ws/10/shared.tga"), 10);
        rt.pkg_file_mtimes.insert(String::from("/ws/10/only_ten.tga"), 10);
        rt.pkg_file_mtimes.insert(String::from("/ws/20/shared.tga"), 20);

        recompute_plan_locked(&mut rt);
        let base_win = collect_winning_resources_locked(&rt);
        assert_eq!(base_win[&(String::from("shared"), String::from("tga"))].source_id, "ws:10");

        // Pin shared.tga -> ws:20: emits single swapped diff for shared.tga -> Mod Twenty.
        assert!(set_file_pin(&mut rt.user_cfg, ModTier::Override, AliasBucket::Override, "shared.tga", "ws:20"));
        recompute_plan_locked(&mut rt);
        let pin_mod_win = collect_winning_resources_locked(&rt);
        assert_eq!(pin_mod_win[&(String::from("shared"), String::from("tga"))].source_id, "ws:20");
        assert_eq!(pin_mod_win[&(String::from("only_ten"), String::from("tga"))].source_id, "ws:10");
        let diff_pin = diff_winning_resources(&base_win, &pin_mod_win);
        assert_eq!(diff_pin.len(), 1);
        assert_eq!(diff_pin[0].resref_lower, "shared");
        assert_eq!(diff_pin[0].action, "swapped");
        assert_eq!(diff_pin[0].package_name, "Mod Twenty");

        // Pin shared.tga -> "local": local override/ wins cleanly despite AboveOverride.
        assert!(set_file_pin(&mut rt.user_cfg, ModTier::Override, AliasBucket::Override, "shared.tga", LOCAL_PIN_TARGET));
        recompute_plan_locked(&mut rt);
        let pin_loc_win = collect_winning_resources_locked(&rt);
        assert_eq!(pin_loc_win[&(String::from("shared"), String::from("tga"))].source_id, "local:override");
        let diff_loc = diff_winning_resources(&pin_mod_win, &pin_loc_win);
        assert_eq!(diff_loc.len(), 1);
        assert_eq!(diff_loc[0].resref_lower, "shared");
        assert_eq!(diff_loc[0].action, "swapped");

        // Clearing pin restores natural ws:10 winner cleanly.
        assert!(clear_file_pin(&mut rt.user_cfg, ModTier::Override, AliasBucket::Override, "shared.tga"));
        recompute_plan_locked(&mut rt);
        let restored = collect_winning_resources_locked(&rt);
        assert_eq!(restored[&(String::from("shared"), String::from("tga"))].source_id, "ws:10");
        let diff_clr = diff_winning_resources(&pin_loc_win, &restored);
        assert_eq!(diff_clr.len(), 1);
        assert_eq!(diff_clr[0].resref_lower, "shared");
        assert_eq!(diff_clr[0].action, "swapped");
        assert_eq!(diff_clr[0].package_name, "Mod Ten");

        // `hot_reload_item_encoded_len` matches `push_str16` char-boundary truncation so
        // an oversized multi-byte UTF-8 field drains cleanly when given the measured `batch.len()`.
        let oversized_pkg = format!("a{}", "\u{6F22}".repeat(22_000));
        let huge_item = HotReloadDispatchItem {
            resref_lower: String::from("hero"),
            ext_lower: String::from("mdl"),
            package_name: oversized_pkg,
            action: String::from("modified"),
        };
        let mut outbox = alloc::vec![huge_item.clone()];
        let measured = drain_hot_reload_batch_from(&mut outbox, 1024);
        assert_eq!(outbox.len(), 1, "first small cap peeks item without draining");
        assert_eq!(measured.len(), 2 + hot_reload_item_encoded_len(&huge_item));
        let drained = drain_hot_reload_batch_from(&mut outbox, measured.len());
        assert!(outbox.is_empty(), "exact measured capacity must drain item cleanly");
        assert_eq!(drained, measured);

        // Phase 3 regressions: writable bucket bypass, per-tier bucket_tiers lookup,
        // sort_exo_string_array, reroot_event_dir symlink mapping, and profile/ingest filtering.
        assert!(is_user_writable_bucket(AliasBucket::LocalVault));
        assert!(is_user_writable_bucket(AliasBucket::DmVault));
        assert!(is_user_writable_bucket(AliasBucket::ServerVault));
        assert!(is_user_writable_bucket(AliasBucket::Database));
        assert!(!is_user_writable_bucket(AliasBucket::Portraits));

        let mut merged_idx = cx_core::services::workshop::WorkshopIndex::default();
        merged_idx
            .bucket_entries
            .entry(AliasBucket::Portraits)
            .or_default()
            .insert(String::from("p_dev.tga"), (99, String::from("/dev/pack/portraits/p_dev.tga")));
        merged_idx
            .bucket_tiers
            .entry(AliasBucket::Portraits)
            .or_default()
            .insert(String::from("p_dev.tga"), ModTier::Development);
        let hl = build_hot_lookup(
            merged_idx,
            PriorityMode::BelowOverride,
            PriorityMode::AboveOverride,
            BTreeMap::new(),
        );
        let (b_tier, b_bytes) = hl
            .lookup_bucket_bytes(AliasBucket::Portraits, "p_dev.tga")
            .expect("bucket lookup returns preencoded bytes + tier");
        assert_eq!(b_tier, ModTier::Development);
        assert_eq!(b_bytes, b"/dev/pack/portraits/p_dev.tga");
        assert_eq!(hl.dev_priority_mode, PriorityMode::AboveOverride);
        assert_eq!(hl.priority_mode, PriorityMode::BelowOverride);

        let wt = WatchTarget {
            pkg_uid: String::from("dev:sym"),
            pkg_title: String::from("Sym"),
            alias_with_colon: String::from("CXDV_0000000000000001:"),
            dir: String::from("/tmp/dev_root_x/sym_pack"),
            canon_dir: String::from("/opt/repo/pack"),
            is_archive: false,
            is_dev_root: false,
            extra_ignore: Vec::new(),
        };
        assert_eq!(
            reroot_event_dir("/opt/repo/pack/override/sub", &wt),
            "/tmp/dev_root_x/sym_pack/override/sub"
        );

        let mut raw_a = b"zeta.tga\0".to_vec();
        let mut raw_b = b"Alpha.tga\0".to_vec();
        let mut raw_c = b"mid.tga\0".to_vec();
        let (len_a, len_b, len_c) = (raw_a.len() as u32, raw_b.len() as u32, raw_c.len() as u32);
        let (ptr_a, ptr_b, ptr_c) = (raw_a.as_mut_ptr(), raw_b.as_mut_ptr(), raw_c.as_mut_ptr());
        let mut arr_slots = [
            RawExoStringSlot {
                buf: ptr_a,
                len: len_a,
                _pad: [core::mem::MaybeUninit::new(0); 4],
            },
            RawExoStringSlot {
                buf: ptr_b,
                len: len_b,
                _pad: [core::mem::MaybeUninit::new(0); 4],
            },
            RawExoStringSlot {
                buf: ptr_c,
                len: len_c,
                _pad: [core::mem::MaybeUninit::new(0); 4],
            },
        ];
        let mut hdr = crate::engine::abi::ExoArrayRec {
            items: arr_slots.as_mut_ptr().expose_provenance() as isize,
            count: 3,
            alloc: 3,
        };
        unsafe { sort_exo_string_array((&raw mut hdr).expose_provenance() as isize) };
        let sorted_ptrs: Vec<*mut u8> = arr_slots.iter().map(|s| s.buf).collect();
        assert_eq!(sorted_ptrs, alloc::vec![ptr_b, ptr_c, ptr_a]);
        let sorted_bytes: Vec<&[u8]> = arr_slots
            .iter()
            .map(|s| unsafe { native::read_exo_bytes((s as *const RawExoStringSlot).cast::<u8>(), 64).0 })
            .collect();
        assert_eq!(
            sorted_bytes,
            alloc::vec![&b"Alpha.tga\0"[..], &b"mid.tga\0"[..], &b"zeta.tga\0"[..]]
        );
    }

    #[test]
    fn find_tileset_culprits_reports_set_providers_and_asset_mods() {
        let mut rt = WorkshopRuntime::default();
        rt.local_override_files.insert(String::from("tno01.set"));

        let uid_set = String::from("ws:1335795863");
        let hash_set = mod_uid_hash(&uid_set);
        let uid_tex = String::from("ws:2222");
        let hash_tex = mod_uid_hash(&uid_tex);

        let pkg_set = ScannedPackage {
            uid: uid_set.clone(),
            uid_hash: hash_set,
            steam_id: 1335795863,
            tier: ModTier::Override,
            source_kind: ModSourceKind::WorkshopAcf,
            is_archive: false,
            archive_restype: 0,
            archive_size_bytes: 0,
            has_manifest: false,
            manifest: None,
            git_branch: String::new(),
            install_path: String::from("/steam/704450/1335795863"),
            acf_present_for_root: true,
            acf_installed: Some(InstalledAcfEntry {
                size: 100,
                time_updated: 1,
                manifest: String::new(),
            }),
            acf_time_updated: 1,
            hint_title: String::from("Verdant Wilderness"),
            local_description: String::new(),
            local_tags: String::new(),
            files: alloc::vec![
                ScannedFile {
                    bucket: AliasBucket::Override,
                    rel_depth: 0,
                    stem_lower: String::from("tno01"),
                    ext_lower: String::from("set"),
                    exact_disk_path: String::from("/steam/704450/1335795863/override/tno01.set"),
                    had_uppercase: false,
                    had_nested_subdir: false,
                    size_bytes: 100,
                },
                ScannedFile {
                    bucket: AliasBucket::Override,
                    rel_depth: 0,
                    stem_lower: String::from("tno01_grass"),
                    ext_lower: String::from("dds"),
                    exact_disk_path: String::from("/steam/704450/1335795863/override/tno01_grass.dds"),
                    had_uppercase: false,
                    had_nested_subdir: false,
                    size_bytes: 200,
                },
            ],
            misplaced_root_files: 0,
            userpatch_index: None,
        };
        let pkg_tex = ScannedPackage {
            uid: uid_tex.clone(),
            uid_hash: hash_tex,
            steam_id: 2222,
            tier: ModTier::Override,
            source_kind: ModSourceKind::WorkshopAcf,
            is_archive: false,
            archive_restype: 0,
            archive_size_bytes: 0,
            has_manifest: false,
            manifest: None,
            git_branch: String::new(),
            install_path: String::from("/steam/704450/2222"),
            acf_present_for_root: true,
            acf_installed: Some(InstalledAcfEntry {
                size: 50,
                time_updated: 1,
                manifest: String::new(),
            }),
            acf_time_updated: 1,
            hint_title: String::from("Rural Retexture"),
            local_description: String::new(),
            local_tags: String::new(),
            files: alloc::vec![ScannedFile {
                bucket: AliasBucket::Override,
                rel_depth: 0,
                stem_lower: String::from("tno01_wall01"),
                ext_lower: String::from("dds"),
                exact_disk_path: String::from("/steam/704450/2222/override/tno01_wall01.dds"),
                had_uppercase: false,
                had_nested_subdir: false,
                size_bytes: 50,
            }],
            misplaced_root_files: 0,
            userpatch_index: None,
        };

        let cfg = ModManagerConfig::default();
        rt.plan = cx_core::services::workshop::build_mods_plan(
            &[pkg_set.clone(), pkg_tex.clone()],
            &cfg,
            PriorityMode::BelowOverride,
            PriorityMode::BelowOverride,
            &rt.local_override_files,
            &rt.local_dev_files,
        );
        rt.scanned_cache = alloc::vec![pkg_set, pkg_tex];

        let out = find_tileset_culprits_in_runtime(&rt, "TNO01");
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].starts_with("SET\tOVR\tlocal:override\t"));
        assert!(lines[1].starts_with("SET\tWS\tws:1335795863\t"));
        assert!(lines[1].contains("provides tno01.set (+1 tileset files)"));
        assert!(lines[2].starts_with("ASSET\tWS\tws:2222\t"));
        assert!(lines[2].contains("1 tileset file(s)"));
    }

    #[test]
    fn safe_gitdir_rejects_unc_and_traversal_paths() {
        // UNC / SMB / NT device prefixes must always be rejected on both OSes.
        assert!(resolve_safe_gitdir("/mods/a", "//attacker/share", true).is_none());
        assert!(resolve_safe_gitdir("/mods/a", r"\\attacker\share", true).is_none());
        assert!(resolve_safe_gitdir("/mods/a", "//attacker/share", false).is_none());
        assert!(resolve_safe_gitdir("/mods/a", r"\\?\C:\Windows\System32", true).is_none());
        assert!(resolve_safe_gitdir("/mods/a", r"\??\C:\secret", true).is_none());
        assert!(resolve_safe_gitdir("/mods/a", "/etc/passwd", false).is_none());
        assert!(resolve_safe_gitdir("/mods/a", "../../../etc", false).is_none());
        // Absolute worktree/submodule targets must not climb out with `..`.
        assert!(resolve_safe_gitdir("/mods/a", "/r/.git/worktrees/../../../../etc", false).is_none());
        assert!(resolve_safe_gitdir("C:\\mods\\a", "C:\\r\\.git\\modules\\..\\..\\..\\Windows", true).is_none());
        // Safe local worktree / submodule pointers and in-package dirs remain accepted.
        assert!(resolve_safe_gitdir("/mods/a", "../.git/worktrees/a", false).is_some());
        assert!(resolve_safe_gitdir("C:\\mods\\a", "C:\\repos\\cx\\.git\\worktrees\\a", true).is_some());
        assert!(resolve_safe_gitdir("/mods/a", "subgit", false).is_some());
    }

    #[cfg(not(miri))]
    fn make_minimal_erf(magic: &[u8; 4], entries: &[(&str, u16)]) -> Vec<u8> {
        let count = entries.len() as u32;
        let off_keys = ERF_HEADER_SIZE as u32;
        let off_res = off_keys + count * 24;
        let mut buf = alloc::vec![0u8; off_res as usize + entries.len() * 8];
        buf[0..4].copy_from_slice(magic);
        buf[4..8].copy_from_slice(b"V1.0");
        buf[16..20].copy_from_slice(&count.to_le_bytes());
        buf[24..28].copy_from_slice(&off_keys.to_le_bytes());
        buf[28..32].copy_from_slice(&off_res.to_le_bytes());
        for (i, &(resref, restype)) in entries.iter().enumerate() {
            let k = off_keys as usize + i * 24;
            let b = resref.as_bytes();
            let n = b.len().min(16);
            buf[k..k + n].copy_from_slice(&b[..n]);
            buf[k + 16..k + 20].copy_from_slice(&(i as u32).to_le_bytes());
            buf[k + 20..k + 22].copy_from_slice(&restype.to_le_bytes());
        }
        buf
    }

    #[cfg(not(miri))]
    #[test]
    fn userpatch_ini_scans_haks_relative_paths_and_reports_conflicts_and_warnings() {
        let base = std::env::temp_dir()
            .join(format!("cx-ws-userpatch-{}", monotonic_ms()))
            .to_string_lossy()
            .into_owned();
        let patch_dir = format!("{base}/patch");
        let hak_dir = format!("{base}/hak");
        assert!(fs_os::create_dir_all(&patch_dir));
        assert!(fs_os::create_dir_all(&hak_dir));

        let hak_base = make_minimal_erf(b"HAK ", &[("shared_tex", 2033), ("appearance", 2017)]);
        let hak_top = make_minimal_erf(b"HAK ", &[("shared_tex", 2033), ("tno01", 2013)]);
        assert!(fs_os::write_file_atomic(&format!("{patch_dir}/a_base.hak"), &hak_base));
        assert!(fs_os::write_file_atomic(&format!("{hak_dir}/z_top.hak"), &hak_top));
        assert!(fs_os::write_file_atomic(&format!("{patch_dir}/ext_mistake.hak"), &hak_base));

        let ini = b"[Patch]\r\n\
            PatchFile000=a_base\r\n\
            PatchFile001=..\\hak\\z_top\r\n\
            PatchFile002=ext_mistake.hak\r\n\
            PatchFile003=missing_pack\r\n\
            PatchFile005=after_gap\r\n";
        assert!(fs_os::write_file_atomic(&format!("{base}/userpatch.ini"), ini));

        let mut seen_roots = BTreeSet::new();
        let mut roots_found = Vec::new();
        let mut seen_uids = BTreeSet::new();
        let mut seen_paths = BTreeSet::new();
        let mut pkgs = Vec::new();
        let mut archive_mtimes = BTreeMap::new();
        let mut warnings = Vec::new();

        scan_userpatch_ini(
            &base,
            0,
            cfg!(target_os = "windows"),
            &mut seen_roots,
            &mut roots_found,
            &mut seen_uids,
            &mut seen_paths,
            &mut pkgs,
            &mut archive_mtimes,
            &mut warnings,
        );

        assert_eq!(pkgs.len(), 2);
        assert_eq!(pkgs[0].uid, "patch:a_base.hak");
        assert_eq!(pkgs[0].source_kind, ModSourceKind::UserPatchArchive);
        assert_eq!(pkgs[0].userpatch_index, Some(0));
        assert_eq!(pkgs[0].archive_restype, 2061);
        assert_eq!(pkgs[0].files.len(), 2);
        assert_eq!(pkgs[1].uid, "patch:z_top.hak");
        assert_eq!(pkgs[1].userpatch_index, Some(1));
        assert_eq!(pkgs[1].files.len(), 2);
        assert!(roots_found.iter().any(|r| r.ends_with("userpatch.ini")));
        assert!(warnings.iter().any(|w| w.contains("PatchFile002") && w.contains("omit the extension")));
        assert!(warnings.iter().any(|w| w.contains("PatchFile003") && w.contains("not found")));
        assert!(warnings.iter().any(|w| w.contains("PatchFile005") && w.contains("PatchFile004")));

        let cfg = ModManagerConfig::default();
        let empty = BTreeSet::new();
        let plan = cx_core::services::workshop::build_mods_plan(
            &pkgs,
            &cfg,
            PriorityMode::BelowOverride,
            PriorityMode::BelowOverride,
            &empty,
            &empty,
        );
        // PatchFile001 (z_top.hak) wins over PatchFile000 (a_base.hak) by default.
        assert_eq!(plan.override_visible_uids, alloc::vec![String::from("patch:z_top.hak"), String::from("patch:a_base.hak")]);
        assert_eq!(plan.conflicts.len(), 1);
        assert_eq!(plan.conflicts[0].filename, "shared_tex.dds");
        assert_eq!(plan.conflicts[0].winner_uid, "patch:z_top.hak");
        assert!(plan.mount_specs[&mod_uid_hash("patch:z_top.hak")].priority > plan.mount_specs[&mod_uid_hash("patch:a_base.hak")].priority);

        // nwn.ini [Alias] PATCH=... redirect works cleanly when exo_base == 0.
        let custom_dir = format!("{base}/custom_patches");
        assert!(fs_os::create_dir_all(&custom_dir));
        assert!(fs_os::write_file_atomic(&format!("{custom_dir}/redirected.hak"), &hak_top));
        assert!(fs_os::write_file_atomic(&format!("{base}/nwn.ini"), b"[Alias]\nPATCH=./custom_patches\n"));
        assert!(fs_os::write_file_atomic(&format!("{base}/userpatch.ini"), b"[Patch]\nPatchFile000=redirected\n"));
        let mut pkgs2 = Vec::new();
        scan_userpatch_ini(
            &base,
            0,
            cfg!(target_os = "windows"),
            &mut BTreeSet::new(),
            &mut Vec::new(),
            &mut BTreeSet::new(),
            &mut BTreeSet::new(),
            &mut pkgs2,
            &mut BTreeMap::new(),
            &mut Vec::new(),
        );
        assert_eq!(pkgs2.len(), 1);
        assert_eq!(pkgs2[0].uid, "patch:redirected.hak");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn dev_disable_and_master_off_emit_palette_reload_diff_and_shadow_warning() {
        let mut rt = WorkshopRuntime::default();
        let ovr_uid = String::from("ws:777");
        let dev_uid = String::from("dev:palettes");
        let ovr_pkg = ScannedPackage {
            uid: ovr_uid.clone(),
            uid_hash: mod_uid_hash(&ovr_uid),
            steam_id: 777,
            tier: ModTier::Override,
            source_kind: ModSourceKind::WorkshopAcf,
            is_archive: false,
            archive_restype: 0,
            archive_size_bytes: 0,
            has_manifest: false,
            manifest: None,
            git_branch: String::new(),
            install_path: String::from("/steam/704450/777"),
            acf_present_for_root: true,
            acf_installed: None,
            acf_time_updated: 1,
            hint_title: String::from("Override Palettes"),
            local_description: String::new(),
            local_tags: String::new(),
            files: alloc::vec![ScannedFile {
                bucket: AliasBucket::Override,
                rel_depth: 0,
                stem_lower: String::from("pal_skin01"),
                ext_lower: String::from("tga"),
                exact_disk_path: String::from("/steam/704450/777/override/pal_skin01.tga"),
                had_uppercase: false,
                had_nested_subdir: false,
                size_bytes: 100,
            }],
            misplaced_root_files: 0,
            userpatch_index: None,
        };
        let dev_pkg = ScannedPackage {
            uid: dev_uid.clone(),
            uid_hash: mod_uid_hash(&dev_uid),
            steam_id: 0,
            tier: ModTier::Development,
            source_kind: ModSourceKind::DevFolder,
            is_archive: false,
            archive_restype: 0,
            archive_size_bytes: 0,
            has_manifest: false,
            manifest: None,
            git_branch: String::new(),
            install_path: String::from("/nwn/development/palettes"),
            acf_present_for_root: true,
            acf_installed: None,
            acf_time_updated: 1,
            hint_title: String::from("Dev Palettes"),
            local_description: String::new(),
            local_tags: String::new(),
            files: alloc::vec![
                ScannedFile {
                    bucket: AliasBucket::Development,
                    rel_depth: 0,
                    stem_lower: String::from("pal_skin01"),
                    ext_lower: String::from("tga"),
                    exact_disk_path: String::from("/nwn/development/palettes/pal_skin01.tga"),
                    had_uppercase: false,
                    had_nested_subdir: false,
                    size_bytes: 120,
                },
                ScannedFile {
                    bucket: AliasBucket::Development,
                    rel_depth: 0,
                    stem_lower: String::from("pal_hair01"),
                    ext_lower: String::from("tga"),
                    exact_disk_path: String::from("/nwn/development/palettes/pal_hair01.tga"),
                    had_uppercase: false,
                    had_nested_subdir: false,
                    size_bytes: 120,
                },
            ],
            misplaced_root_files: 0,
            userpatch_index: None,
        };
        rt.scanned_cache = alloc::vec![ovr_pkg, dev_pkg];

        recompute_plan_locked(&mut rt);
        assert!(rt.warnings.iter().any(|w| w.contains("[DEV]") && w.contains("shadows 1 Override-tier file(s)")));
        let before = collect_winning_resources_locked(&rt);
        assert_eq!(before.get(&(String::from("pal_skin01"), String::from("tga"))).unwrap().source_id, "dev:palettes");

        // Disabling dev:palettes swaps pal_skin01.tga back to Override and removes pal_hair01.tga.
        assert!(toggle_mod_uid(&mut rt.user_cfg, ModTier::Development, &dev_uid, false));
        recompute_plan_locked(&mut rt);
        assert!(!rt.warnings.iter().any(|w| w.contains("[DEV]")));
        let after_dis = collect_winning_resources_locked(&rt);
        let diff_dis = diff_winning_resources(&before, &after_dis);
        assert!(diff_dis.iter().any(|d| d.resref_lower == "pal_skin01" && d.ext_lower == "tga" && d.action == "swapped"));
        assert!(diff_dis.iter().any(|d| d.resref_lower == "pal_hair01" && d.ext_lower == "tga" && d.action == "removed"));

        // Re-enabling dev:palettes and then pausing via dev_master_off emits the same reload diff.
        assert!(toggle_mod_uid(&mut rt.user_cfg, ModTier::Development, &dev_uid, true));
        recompute_plan_locked(&mut rt);
        let before_pause = collect_winning_resources_locked(&rt);
        assert!(core_set_dev_master_off(&mut rt.user_cfg, true));
        recompute_plan_locked(&mut rt);
        assert!(!rt.warnings.iter().any(|w| w.contains("[DEV]")));
        let after_pause = collect_winning_resources_locked(&rt);
        let diff_pause = diff_winning_resources(&before_pause, &after_pause);
        assert!(diff_pause.iter().any(|d| d.resref_lower == "pal_skin01" && d.ext_lower == "tga" && d.action == "swapped"));
        assert!(diff_pause.iter().any(|d| d.resref_lower == "pal_hair01" && d.ext_lower == "tga" && d.action == "removed"));
    }
}
