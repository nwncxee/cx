//! GLSL to SPIR-V through the staged shaderc, and the SPIR-V cache in front of it.
//!
//! The compile targets Vulkan 1.3 (SPIR-V 1.6), shifts GL's binding spaces apart (samplers 0, uniform blocks
//! [`UNIFORM_BASE`], storage blocks [`STORAGE_BASE`], images [`IMAGE_BASE`]), auto-maps unlocated stage I/O, and
//! installs NO include callbacks, so shaderc can never open a file; a source with an unresolved `#include` is
//! refused before shaderc sees it (`cx_core` `has_unresolved_include`). Every module shaderc compiles here passes
//! `cx_core`'s header check; a cached file is served as its length and hash vouch for it, and the module's own
//! check is `pipeline::shaders::words_of`, where it becomes a `VkShaderModule`.
//!
//! Thread contract: any thread. shaderc's compiler object is created per compile (shaderc documents a compiler as
//! safe to share, but nothing here relies on that); the cache is a `SpinMutex` held only for lookup and insert,
//! never across a compile, a file read or a module copy: a module and the folder's name are shared (`Arc`),
//! cloned under the lock and copied outside it.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ffi::{CStr, c_char, c_int, c_void};
use core::fmt::Write;
use core::sync::atomic::Ordering;
use hashbrown::{HashMap, HashSet};

use cx_core::graphics::infra::{
    CACHE_HEADER_BYTES, CacheVerdict, SHADER_STALE_SECS, check_file, content_hash, encode_header, is_stale_age,
    should_report_damage,
};
use cx_core::graphics::vk::glsl::{
    tc_cache_key_header, tc_has_unresolved_include, tc_sanitize_ascii_in_place, tc_spirv_header_valid,
};
use cx_core::graphics::vk::spirv_exact::{source_wants_exact_arithmetic, spirv_exact_arithmetic};
use cx_host::platform::{clock, fs_os};
use cx_host::runtime::log;

use super::Toolchain;
use super::dylib::Library;
use crate::error::LineBuf;
use crate::types::ShaderKind;

/// The staged library's leaf name.
#[cfg(windows)]
pub const SHADERC_LIBRARY: &str = "shaderc_shared.dll";
/// The staged library's leaf name.
#[cfg(not(windows))]
pub const SHADERC_LIBRARY: &str = "libshaderc_shared.so";

/// Binding bases per GL binding space; the shim's `VulkanToolchain.SampledBase`..`ImageBase` hold the same
/// values.
pub const SAMPLED_BASE: u32 = 0;
/// Uniform blocks start here.
pub const UNIFORM_BASE: u32 = 48;
/// Storage blocks start here.
pub const STORAGE_BASE: u32 = 64;
/// Storage images start here.
pub const IMAGE_BASE: u32 = 80;
/// The bindless texture array's descriptor set (set 0 is the per-bind set).
pub const BINDLESS_SET: u32 = 1;

/// Bumped whenever the compile options or the key format change: a module cached under the old ones is then
/// never read. Part of every key; this toolchain is the only writer of the folder's `vk-*.spv` modules.
const CACHE_VERSION: u32 = 2;

/// How long the damage tally waits for more damage before it reports: an area's reads land over many frames, and
/// one line names them all.
const DAMAGE_QUIET_MS: i64 = 2_000;

// ---- shaderc enums (shaderc/env.h, shaderc/status.h, shaderc/shaderc.h) ----

/// `shaderc_target_env_vulkan`.
const TARGET_ENV_VULKAN: c_int = 0;
/// `shaderc_env_version_vulkan_1_3` (`1 << 22 | 3 << 12`): SPIR-V 1.6.
const ENV_VERSION_VULKAN_1_3: u32 = 0x0040_3000;
/// `shaderc_uniform_kind_image`.
const UNIFORM_KIND_IMAGE: c_int = 0;
/// `shaderc_uniform_kind_buffer`.
const UNIFORM_KIND_BUFFER: c_int = 3;
/// `shaderc_uniform_kind_storage_buffer`.
const UNIFORM_KIND_STORAGE_BUFFER: c_int = 4;
/// `shaderc_compilation_status_success`.
const STATUS_SUCCESS: c_int = 0;
/// `shaderc_compilation_status_compilation_error`: the source is at fault.
const STATUS_COMPILATION_ERROR: c_int = 2;

/// The `shaderc_shader_kind` a stage compiles as, also the kind word of the cache key: `vertex` 0, `fragment` 1,
/// `compute` 2, `geometry` 3, `task` 26, `mesh` 27. [`ShaderKind`]'s own numbering is the record byte, not this.
pub const fn shaderc_kind(kind: ShaderKind) -> u32 {
    match kind {
        ShaderKind::Vertex => 0,
        ShaderKind::Fragment => 1,
        ShaderKind::Compute => 2,
        ShaderKind::Geometry => 3,
        ShaderKind::Task => 26,
        ShaderKind::Mesh => 27,
    }
}

/// The name of a `shaderc_compilation_status`, the error a refused compile gives when shaderc wrote no message; a
/// status no name covers prints as its number.
fn write_status(status: c_int, out: &mut String) {
    let name = match status {
        0 => "Success",
        1 => "InvalidStage",
        2 => "CompilationError",
        3 => "InternalError",
        4 => "NullResultObject",
        5 => "InvalidAssembly",
        6 => "ValidationError",
        7 => "TransformationError",
        8 => "ConfigurationError",
        _ => {
            let _ = write!(out, "{status}");
            return;
        }
    };
    out.push_str(name);
}

/// Appends `dir` joined with `leaf` to `out`: one separator between them, none doubled when `dir` already ends in
/// one, and `leaf` alone when `dir` is empty. The separator is the OS's own (`\` on Windows, `/` elsewhere); a
/// trailing `/` also counts on Windows.
pub(crate) fn join_path(out: &mut String, dir: &str, leaf: &str) {
    out.push_str(dir);
    let ends_in_separator = dir.ends_with('/') || (cfg!(windows) && dir.ends_with('\\'));
    if !dir.is_empty() && !ends_in_separator {
        out.push(if cfg!(windows) { '\\' } else { '/' });
    }
    out.push_str(leaf);
}

/// The file-name part of `path`: after the last `/`, or on Windows the last `\`.
fn leaf_of(path: &str) -> &str {
    let cut = path.rfind(|c: char| c == '/' || (cfg!(windows) && c == '\\'));
    cut.map_or(path, |i| &path[i + 1..])
}

/// shaderc's C API, resolved from the staged `libshaderc_shared.so` / `shaderc_shared.dll`.
#[derive(Clone, Copy)]
pub struct Shaderc {
    pub(crate) compiler_initialize: unsafe extern "C" fn() -> *mut c_void,
    pub(crate) compiler_release: unsafe extern "C" fn(*mut c_void),
    pub(crate) options_initialize: unsafe extern "C" fn() -> *mut c_void,
    pub(crate) options_release: unsafe extern "C" fn(*mut c_void),
    pub(crate) options_set_target_env: unsafe extern "C" fn(*mut c_void, c_int, u32),
    pub(crate) options_set_auto_map_locations: unsafe extern "C" fn(*mut c_void, bool),
    pub(crate) options_set_binding_base: unsafe extern "C" fn(*mut c_void, c_int, u32),
    pub(crate) compile_into_spv: unsafe extern "C" fn(
        *mut c_void,
        *const c_char,
        usize,
        c_int,
        *const c_char,
        *const c_char,
        *mut c_void,
    ) -> *mut c_void,
    pub(crate) result_get_compilation_status: unsafe extern "C" fn(*mut c_void) -> c_int,
    pub(crate) result_get_length: unsafe extern "C" fn(*mut c_void) -> usize,
    pub(crate) result_get_bytes: unsafe extern "C" fn(*mut c_void) -> *const c_char,
    pub(crate) result_get_error_message: unsafe extern "C" fn(*mut c_void) -> *const c_char,
    pub(crate) result_release: unsafe extern "C" fn(*mut c_void),
}

impl Shaderc {
    /// Opens `folder`'s staged shaderc by absolute path and resolves its 13 exports; `None` with `why` naming
    /// the library and the OS's reason, or the first missing export. Game thread, from `Toolchain::load`.
    pub fn load(folder: &str, why: &mut LineBuf) -> Option<Shaderc> {
        let mut path = String::with_capacity(folder.len() + 1 + SHADERC_LIBRARY.len());
        join_path(&mut path, folder, SHADERC_LIBRARY);
        let Some(lib) = Library::open(&path) else {
            let _ = write!(why, "shaderc library '{SHADERC_LIBRARY}' could not be loaded");
            let mut os = LineBuf::new();
            Library::last_error(&mut os);
            if !os.as_str().is_empty() {
                let _ = write!(why, ": {}", os.as_str());
            }
            return None;
        };
        Self::resolve(&lib, why)
    }

    fn resolve(lib: &Library, why: &mut LineBuf) -> Option<Shaderc> {
        macro_rules! export {
            ($name:literal) => {
                match lib.sym($name) {
                    // SAFETY: `$name` is the shaderc C export of that name, the field it lands in is declared with
                    // its shaderc.h prototype (C ABI), and the library is never closed, so the pointer is valid for
                    // the session. A data pointer and a function pointer have one size here.
                    Some(p) => unsafe { core::mem::transmute::<*mut c_void, _>(p.as_ptr()) },
                    None => {
                        let _ = write!(why, "shaderc library '{SHADERC_LIBRARY}' has no export '{}'", $name.to_string_lossy());
                        return None;
                    }
                }
            };
        }
        Some(Shaderc {
            compiler_initialize: export!(c"shaderc_compiler_initialize"),
            compiler_release: export!(c"shaderc_compiler_release"),
            options_initialize: export!(c"shaderc_compile_options_initialize"),
            options_release: export!(c"shaderc_compile_options_release"),
            options_set_target_env: export!(c"shaderc_compile_options_set_target_env"),
            options_set_auto_map_locations: export!(c"shaderc_compile_options_set_auto_map_locations"),
            options_set_binding_base: export!(c"shaderc_compile_options_set_binding_base"),
            compile_into_spv: export!(c"shaderc_compile_into_spv"),
            result_get_compilation_status: export!(c"shaderc_result_get_compilation_status"),
            result_get_length: export!(c"shaderc_result_get_length"),
            result_get_bytes: export!(c"shaderc_result_get_bytes"),
            result_get_error_message: export!(c"shaderc_result_get_error_message"),
            result_release: export!(c"shaderc_result_release"),
        })
    }
}

/// A cache key: the SHA-256 of the 8-byte `(CACHE_VERSION, shaderc kind)` header and the source's UTF-8 bytes.
type Key = [u8; 32];

/// SPIR-V answered without shaderc, and the on-disk cache's place and damage tally. Lives in [`Toolchain`]'s
/// `spirv` lock.
pub struct SpirvCache {
    /// Modules by key. Filled only by [`precompile`] (one-off compiles stay out of it); [`try_cached`] reads only
    /// this.
    pub(crate) resident: HashMap<Key, Arc<[u8]>, rustc_hash::FxBuildHasher>,
    /// What shaderc said of the sources [`precompile`] found at fault, by key: the stage's load says it without a second
    /// compile. A repaired source has a key of its own.
    refused: HashMap<Key, Arc<str>, rustc_hash::FxBuildHasher>,
    /// The folder `vk-{key}.spv` files live in (the shim's `ShaderCache.Dir`); empty until [`set_cache_dir`], and
    /// while empty nothing is read from or written to disk.
    pub(crate) dir: Arc<str>,
    /// Leaf names of the damaged files thrown away since the last report.
    pub(crate) damaged: Vec<String>,
    /// [`clock::monotonic_ms`] when the last damaged file turned up.
    pub(crate) last_damage_ms: i64,
}

impl SpirvCache {
    /// An empty cache with no folder.
    pub fn new() -> Self {
        Self {
            resident: HashMap::with_hasher(rustc_hash::FxBuildHasher),
            refused: HashMap::with_hasher(rustc_hash::FxBuildHasher),
            dir: Arc::from(""),
            damaged: Vec::new(),
            last_damage_ms: 0,
        }
    }

    /// Whether [`precompile`] has its answer for `key`, a module or a refusal.
    fn settled(&self, key: &Key) -> bool {
        self.resident.contains_key(key) || self.refused.contains_key(key)
    }

    /// The damage line once none has turned up for `quiet_ms`, clearing the tally; `None` before then or when
    /// there is nothing to say, and then it allocates nothing.
    fn take_damage_line(&mut self, now_ms: i64, quiet_ms: i64) -> Option<String> {
        if !should_report_damage(self.damaged.len(), now_ms, self.last_damage_ms, quiet_ms) {
            return None;
        }
        let mut line = format!("CacheFile: {} damaged cache file(s) thrown away and rebuilt: ", self.damaged.len());
        for (i, name) in self.damaged.iter().enumerate() {
            if i > 0 {
                line.push_str(", ");
            }
            line.push_str(name);
        }
        self.damaged.clear();
        Some(line)
    }
}

impl Default for SpirvCache {
    fn default() -> Self {
        Self::new()
    }
}

/// One compile's answer, owned by the caller of `cxrs_vk_tc_compile` until `cxrs_vk_tc_result_free`.
pub struct CompileResult {
    /// The module; empty when refused or when a notice is owed.
    pub spirv: Vec<u8>,
    /// shaderc's diagnostic or the refusal's reason; empty on success.
    pub error: String,
    /// True when nothing cached held the module and the caller asked to be told first: shaderc has not run, and
    /// the caller shows its "compiling shaders" notice (the shim's `LightmapBake.CompileNotice`) and compiles
    /// again with `notify` false. The notice has to be on screen before the compile, and this crate calls no shim
    /// code.
    pub notice_owed: bool,
}

impl CompileResult {
    pub(crate) fn ok(spirv: Vec<u8>) -> Self {
        Self { spirv, error: String::new(), notice_owed: false }
    }

    fn refused(error: String) -> Self {
        Self { spirv: Vec::new(), error, notice_owed: false }
    }

    fn owed() -> Self {
        Self { spirv: Vec::new(), error: String::new(), notice_owed: true }
    }
}

/// Names the folder SPIR-V modules are cached in (the shim's `ShaderCache.Dir`: `shaders/` in CX's cache folder).
/// A folder the session moves to is swept of files older than [`SHADER_STALE_SECS`] once, by the call that names
/// it, outside the lock. False before [`Toolchain::init`]. Any thread.
pub fn set_cache_dir(dir: &str) -> bool {
    let Some(tc) = Toolchain::get() else {
        return false;
    };
    if &*tc.spirv.lock().dir == dir {
        return true;
    }
    // made before the lock and, for the name it replaces, dropped after it
    let mut name: Arc<str> = Arc::from(dir);
    let moved = {
        let mut cache = tc.spirv.lock();
        let moved = &*cache.dir != dir;
        if moved {
            core::mem::swap(&mut cache.dir, &mut name);
        }
        moved
    };
    drop(name);
    if moved && !dir.is_empty() {
        sweep(dir);
    }
    true
}

/// Notices owed by compiles that ran shaderc without asking first (a GLSL create inside this crate, which has no
/// way to put the notice up before it compiles), cleared by the read. The shim shows its notice when this is
/// non-zero, after the fact. Any thread; 0 before [`Toolchain::init`].
pub fn take_notices() -> u32 {
    Toolchain::get().map_or(0, |tc| tc.notices.swap(0, Ordering::Relaxed))
}

/// Counts one more notice for [`take_notices`]. Any thread.
pub fn owe_notice() {
    if let Some(tc) = Toolchain::get() {
        tc.notices.fetch_add(1, Ordering::Relaxed);
    }
}

/// Where the module for this source and kind lives on disk (`{dir}/vk-{key}.spv`), written into `out`; nothing
/// when no folder is set. For the shim's cache self-check, which plants and damages that file. Any thread.
pub fn cache_path(source: &str, kind: ShaderKind, out: &mut dyn Write) {
    let Some(tc) = Toolchain::get() else {
        return;
    };
    let key = cache_key(source, kind);
    let dir = cache_dir(tc);
    if let Some(path) = module_path(&dir, &key) {
        let _ = out.write_str(&path);
    }
}

/// Logs the damaged-file line once none has turned up for two seconds; true when it logged. Called every frame by
/// the shim, so it allocates nothing while there is nothing to say. Any thread.
pub fn report_damage_settled() -> bool {
    let now = i64::try_from(clock::monotonic_ms()).unwrap_or(i64::MAX);
    report_damage_at(now)
}

/// Logs the damaged-file line now, however recent the last damage; true when it logged.
pub fn report_damage_now() -> bool {
    report_damage_at(i64::MAX)
}

fn report_damage_at(now_ms: i64) -> bool {
    let Some(tc) = Toolchain::get() else {
        return false;
    };
    let line = tc.spirv.lock().take_damage_line(now_ms, DAMAGE_QUIET_MS);
    match line {
        Some(line) => {
            log::global_always(&line);
            true
        }
        None => false,
    }
}

/// Moves the damaged-file names not yet reported into `out`, one per line, and returns the bytes written: for a
/// caller that keeps one tally of every cache's damage and names it all in one line. Names that do not fit stay
/// for the next call, so the caller asks until this answers 0; a single name longer than `out` is cut to it.
/// Any thread.
pub fn take_damage(out: &mut [u8]) -> usize {
    let Some(tc) = Toolchain::get() else {
        return 0;
    };
    if out.is_empty() {
        return 0;
    }
    let mut names = core::mem::take(&mut tc.spirv.lock().damaged);
    let (taken, written) = write_names(&names, out);
    drop(names.drain(..taken));
    // What did not fit goes back ahead of damage that turned up meanwhile, joined outside the lock.
    while !names.is_empty() {
        let mut cache = tc.spirv.lock();
        if cache.damaged.is_empty() {
            core::mem::swap(&mut cache.damaged, &mut names);
            break;
        }
        let mut newer = core::mem::take(&mut cache.damaged);
        drop(cache);
        names.append(&mut newer);
    }
    written
}

/// Writes as many whole `names` as fit into `out`, a line feed between them: how many names and how many bytes.
/// A first name longer than `out` is written cut at a char boundary and counted, so a caller always moves on.
fn write_names(names: &[String], out: &mut [u8]) -> (usize, usize) {
    let (mut taken, mut at) = (0usize, 0usize);
    for name in names {
        let sep = usize::from(taken > 0);
        let room = out.len() - at;
        if sep + name.len() > room {
            if taken == 0 {
                let mut cut = room;
                while !name.is_char_boundary(cut) {
                    cut -= 1;
                }
                out[..cut].copy_from_slice(&name.as_bytes()[..cut]);
                return (1, cut);
            }
            break;
        }
        if sep == 1 {
            out[at] = b'\n';
            at += 1;
        }
        out[at..at + name.len()].copy_from_slice(name.as_bytes());
        at += name.len();
        taken += 1;
    }
    (taken, at)
}

/// Compiles one stage, answering from the cache when it holds the key. `notify` true counts a notice owed after
/// the fact ([`take_notices`]) when shaderc runs; false is the background variant. Returns the result even when
/// refused (`spirv` empty, `error` set). Any thread.
///
/// In order: refuse an unresolved `#include`; answer from the resident cache and the refusals kept beside it, then
/// from `{dir}/vk-{key}.spv` (touched so the sweep keeps it); else count a fresh compile, compile, and write the module
/// to disk (not to the resident cache).
pub fn compile(source: &str, name: &str, kind: ShaderKind, notify: bool) -> CompileResult {
    compile_with(source, name, kind, if notify { Notice::After } else { Notice::None })
}

/// [`compile`] for a caller that puts the notice up itself: on a full miss it returns at once with
/// [`CompileResult::notice_owed`] set and shaderc not run, so the notice can be on screen before the compile.
pub fn compile_noticed(source: &str, name: &str, kind: ShaderKind) -> CompileResult {
    compile_with(source, name, kind, Notice::Before)
}

/// How a compile that misses every cache tells the shim.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Notice {
    /// Not at all (background compiles).
    None,
    /// Counted in `Toolchain::notices` once shaderc has run.
    After,
    /// Returned to the caller before shaderc runs.
    Before,
}

fn compile_with(source: &str, name: &str, kind: ShaderKind, notice: Notice) -> CompileResult {
    if tc_has_unresolved_include(source.as_bytes()) {
        return CompileResult::refused(format!("refused '{name}': unresolved #include directive after CX splice"));
    }
    let Some(tc) = Toolchain::get() else {
        return CompileResult::refused(format!("shaderc library '{SHADERC_LIBRARY}' could not be loaded"));
    };
    compile_on(tc, source, name, kind, notice)
}

/// [`compile_with`] over `tc`, for a source with no include left.
fn compile_on(tc: &Toolchain, source: &str, name: &str, kind: ShaderKind, notice: Notice) -> CompileResult {
    let key = cache_key(source, kind);
    let (resident, refused, dir) = {
        let cache = tc.spirv.lock();
        (cache.resident.get(&key).cloned(), cache.refused.get(&key).cloned(), cache.dir.clone())
    };
    if let Some(resident) = resident {
        return CompileResult::ok(resident.to_vec());
    }
    if let Some(refused) = refused {
        return CompileResult::refused(String::from(&*refused));
    }
    let path = module_path(&dir, &key);
    if let Some(hit) = path.as_deref().and_then(|p| read_cached(tc, p)) {
        return CompileResult::ok(hit);
    }
    match notice {
        Notice::Before => return CompileResult::owed(),
        Notice::After => {
            tc.notices.fetch_add(1, Ordering::Relaxed);
        }
        Notice::None => {}
    }
    tc.fresh.fetch_add(1, Ordering::Relaxed);
    let Some(sh) = tc.shaderc.as_ref() else {
        return CompileResult::refused(format!("shaderc library '{SHADERC_LIBRARY}' could not be loaded"));
    };
    match compile_fresh(sh, source, name, kind) {
        Ok(spirv) => {
            if let Some(path) = path.as_deref() {
                write_cached(path, &spirv);
            }
            CompileResult::ok(spirv)
        }
        Err(refusal) => CompileResult::refused(refusal.error),
    }
}

/// The cached module for this source and kind, without compiling: `None` on a miss. Reads only the resident cache
/// [`precompile`] fills. Any thread.
pub fn try_cached(source: &str, kind: ShaderKind) -> Option<Vec<u8>> {
    let tc = Toolchain::get()?;
    let key = cache_key(source, kind);
    let resident = tc.spirv.lock().resident.get(&key).cloned()?;
    Some(resident.to_vec())
}

/// The folder modules are cached in; empty while none is set.
fn cache_dir(tc: &Toolchain) -> Arc<str> {
    tc.spirv.lock().dir.clone()
}

/// Makes `spirv` the resident module for `key` unless one already is. The module takes its shared form before
/// the lock and a loser is dropped after it, so the lock is held for the table's own insert alone.
fn keep_resident(tc: &Toolchain, key: Key, spirv: Vec<u8>) {
    let module: Arc<[u8]> = Arc::from(spirv);
    let spare = {
        let mut cache = tc.spirv.lock();
        if cache.resident.contains_key(&key) { Some(module) } else { cache.resident.insert(key, module) }
    };
    drop(spare);
}

/// Marks which stages of a batch [`precompile`] would compile, making every disk hit resident on the way, and
/// returns how many it marked. `missed[i]` is set for stage `i` (`missed` holds at least `stages.len()` flags);
/// empty and include-bearing sources, keys already resident or refused and repeats are not marked. The caller has the notice
/// put up when this is non-zero, then precompiles the marked stages. Any thread.
pub fn precompile_misses(stages: &[(&str, &str, ShaderKind)], missed: &mut [bool]) -> u32 {
    Toolchain::get().map_or(0, |tc| precompile_misses_on(tc, stages, missed))
}

fn precompile_misses_on(tc: &Toolchain, stages: &[(&str, &str, ShaderKind)], missed: &mut [bool]) -> u32 {
    let dir = cache_dir(tc);
    let mut seen: HashSet<Key, rustc_hash::FxBuildHasher> = HashSet::with_hasher(rustc_hash::FxBuildHasher);
    let mut count = 0u32;
    for (i, &(source, _, kind)) in stages.iter().enumerate() {
        let Some(flag) = missed.get_mut(i) else {
            break;
        };
        *flag = false;
        if source.is_empty() || tc_has_unresolved_include(source.as_bytes()) {
            continue;
        }
        let key = cache_key(source, kind);
        if tc.spirv.lock().settled(&key) || !seen.insert(key) {
            continue;
        }
        if let Some(hit) = module_path(&dir, &key).as_deref().and_then(|p| read_cached(tc, p)) {
            keep_resident(tc, key, hit);
            continue;
        }
        // without shaderc nothing would compile it: no notice is owed
        if tc.shaderc.is_none() {
            continue;
        }
        *flag = true;
        count += 1;
    }
    count
}

/// Precompiles a batch into the resident cache: compiles each stage not already cached and stores it; returns how
/// many were compiled fresh. Any thread (`cx_alloy::programs::warm` runs it a stage at a time on several).
///
/// Empty and include-bearing sources, keys already resident or refused and repeats are skipped; a disk hit becomes resident.
/// When misses are left and shaderc is loaded, each miss is compiled in turn with one compiler object, counted
/// fresh before it runs, and on success written to disk and made resident; what shaderc says of a source at fault is kept
/// for [`compile`]. It shows no notice: the caller asks
/// [`precompile_misses`] first and has one put up. Serial: this crate starts no threads.
pub fn precompile(stages: &[(&str, &str, ShaderKind)]) -> u32 {
    Toolchain::get().map_or(0, |tc| precompile_on(tc, stages))
}

fn precompile_on(tc: &Toolchain, stages: &[(&str, &str, ShaderKind)]) -> u32 {
    let dir = cache_dir(tc);
    let mut seen: HashSet<Key, rustc_hash::FxBuildHasher> = HashSet::with_hasher(rustc_hash::FxBuildHasher);
    let mut misses: Vec<(Key, Option<String>, &str, &str, ShaderKind)> = Vec::new();
    for &(source, name, kind) in stages {
        if source.is_empty() || tc_has_unresolved_include(source.as_bytes()) {
            continue;
        }
        let key = cache_key(source, kind);
        if tc.spirv.lock().settled(&key) || !seen.insert(key) {
            continue;
        }
        let path = module_path(&dir, &key);
        if let Some(hit) = path.as_deref().and_then(|p| read_cached(tc, p)) {
            keep_resident(tc, key, hit);
            continue;
        }
        misses.push((key, path, source, name, kind));
    }
    if misses.is_empty() {
        return 0;
    }
    let Some(sh) = tc.shaderc.as_ref() else {
        return 0;
    };
    // SAFETY: a shaderc export resolved at load; it takes nothing and returns an owned compiler or null.
    let compiler = unsafe { (sh.compiler_initialize)() };
    if compiler.is_null() {
        return 0;
    }
    let mut fresh = 0u32;
    for (key, path, source, name, kind) in misses {
        tc.fresh.fetch_add(1, Ordering::Relaxed);
        fresh += 1;
        match compile_raw(sh, compiler, source, name, kind) {
            Ok(spirv) => {
                if let Some(path) = path.as_deref() {
                    write_cached(path, &spirv);
                }
                keep_resident(tc, key, spirv);
            }
            Err(Refusal { error, source: true }) => {
                let error = Arc::from(error);
                tc.spirv.lock().refused.insert(key, error);
            }
            // it may compile yet
            Err(_) => {}
        }
    }
    // SAFETY: `compiler` came from `shaderc_compiler_initialize` above, is non-null, and is released once.
    unsafe { (sh.compiler_release)(compiler) };
    fresh
}

/// Why a compile gave no module.
#[derive(Debug)]
struct Refusal {
    error: String,
    /// shaderc read the source and found it at fault: it always will.
    source: bool,
}

impl From<String> for Refusal {
    fn from(error: String) -> Self {
        Self { error, source: false }
    }
}

impl From<&str> for Refusal {
    fn from(error: &str) -> Self {
        String::from(error).into()
    }
}

/// The compile itself, uncached, with its own compiler object.
fn compile_fresh(sh: &Shaderc, source: &str, name: &str, kind: ShaderKind) -> Result<Vec<u8>, Refusal> {
    // SAFETY: a shaderc export resolved at load; it takes nothing and returns an owned compiler or null.
    let compiler = unsafe { (sh.compiler_initialize)() };
    if compiler.is_null() {
        return Err("shaderc_compiler_initialize returned null".into());
    }
    let out = compile_raw(sh, compiler, source, name, kind);
    // SAFETY: `compiler` came from `shaderc_compiler_initialize` above, is non-null, and is released once.
    unsafe { (sh.compiler_release)(compiler) };
    out
}

/// One shaderc invocation with NO include callback installed: Vulkan 1.3, auto-mapped locations, the binding
/// bases, the source ASCII-sanitized, entry point `main`. The module must also pass `cx_core`'s SPIR-V 1.6 header
/// check. Callers have already refused unresolved includes. A source carrying `cx_core`'s `EXACT_PRAGMA` (a
/// server's own stage) has every float arithmetic result decorated `NoContraction`, so the driver evaluates it as
/// written, the way the engine's GL compile does.
fn compile_raw(
    sh: &Shaderc,
    compiler: *mut c_void,
    source: &str,
    name: &str,
    kind: ShaderKind,
) -> Result<Vec<u8>, Refusal> {
    // SAFETY: a shaderc export resolved at load; it takes nothing and returns owned options or null.
    let options = unsafe { (sh.options_initialize)() };
    if options.is_null() {
        return Err("shaderc_compile_options_initialize returned null".into());
    }
    let mut src = Vec::from(source.as_bytes());
    tc_sanitize_ascii_in_place(&mut src);
    let mut name_z = Vec::with_capacity(name.len() + 1);
    name_z.extend_from_slice(name.as_bytes());
    name_z.push(0);
    let entry: &CStr = c"main";
    // SAFETY: `options` is the live, non-null options object from above, used only on this thread.
    unsafe {
        (sh.options_set_target_env)(options, TARGET_ENV_VULKAN, ENV_VERSION_VULKAN_1_3);
        (sh.options_set_auto_map_locations)(options, true);
        (sh.options_set_binding_base)(options, UNIFORM_KIND_BUFFER, UNIFORM_BASE);
        (sh.options_set_binding_base)(options, UNIFORM_KIND_STORAGE_BUFFER, STORAGE_BASE);
        (sh.options_set_binding_base)(options, UNIFORM_KIND_IMAGE, IMAGE_BASE);
    }
    // SAFETY: `compiler` and `options` are live shaderc objects this call owns; `src` is read for exactly
    // `src.len()` bytes (shaderc takes a length, not a terminator); `name_z` and `entry` are NUL-terminated and
    // outlive the call, which copies what it keeps.
    let result = unsafe {
        (sh.compile_into_spv)(
            compiler,
            src.as_ptr().cast::<c_char>(),
            src.len(),
            shaderc_kind(kind) as c_int,
            name_z.as_ptr().cast::<c_char>(),
            entry.as_ptr(),
            options,
        )
    };
    let out = if result.is_null() {
        Err("shaderc_compile_into_spv returned null".into())
    } else {
        let read = read_result(sh, result);
        // SAFETY: `result` is the non-null result above, not used after this release.
        unsafe { (sh.result_release)(result) };
        read.and_then(|spirv| {
            if !source_wants_exact_arithmetic(source) {
                return Ok(spirv);
            }
            spirv_exact_arithmetic(&spirv)
                .ok_or_else(|| format!("refused '{name}': its SPIR-V could not be decorated for exact arithmetic").into())
        })
    };
    // SAFETY: `options` is the live options object from above, released once, after its last use.
    unsafe { (sh.options_release)(options) };
    out
}

/// The module or the diagnostic a live, non-null `shaderc_compilation_result` holds; copies either out.
fn read_result(sh: &Shaderc, result: *mut c_void) -> Result<Vec<u8>, Refusal> {
    // SAFETY: `result` is a live, non-null result object; the getter only reads it.
    let status = unsafe { (sh.result_get_compilation_status)(result) };
    if status == STATUS_SUCCESS {
        // SAFETY: as above; the length and bytes getters only read the result.
        let (len, ptr) = unsafe { ((sh.result_get_length)(result), (sh.result_get_bytes)(result)) };
        if ptr.is_null() || len == 0 || len > i32::MAX as usize {
            return Err("shaderc returned empty bytecode".into());
        }
        // SAFETY: shaderc owns `len` readable bytes at `ptr` until the result is released, which the caller
        // does only after this copy.
        let spirv = Vec::from(unsafe { core::slice::from_raw_parts(ptr.cast::<u8>(), len) });
        if !tc_spirv_header_valid(&spirv) {
            return Err("shaderc returned a module that is not SPIR-V 1.6".into());
        }
        return Ok(spirv);
    }
    // SAFETY: as above; the message is a NUL-terminated string the result owns, or null.
    let msg = unsafe { (sh.result_get_error_message)(result) };
    let mut error = String::new();
    if !msg.is_null() {
        // SAFETY: non-null, NUL-terminated, alive until the result is released after this copy.
        let text = unsafe { CStr::from_ptr(msg) };
        error.push_str(&String::from_utf8_lossy(text.to_bytes()));
    }
    if error.is_empty() {
        write_status(status, &mut error);
    }
    Err(Refusal { error, source: status == STATUS_COMPILATION_ERROR })
}

// ---- cache key ----

/// The cache key of one stage: SHA-256 over `cx_core`'s 8-byte `(CACHE_VERSION, kind)` header and the source's
/// UTF-8 bytes, streamed so the source is never copied.
fn cache_key(source: &str, kind: ShaderKind) -> Key {
    let mut header = [0u8; 8];
    let wrote = tc_cache_key_header(CACHE_VERSION, shaderc_kind(kind), &mut header);
    debug_assert!(wrote, "an 8-byte buffer always takes the key header");
    let mut sha = Sha256::new();
    sha.update(&header);
    sha.update(source.as_bytes());
    sha.finish()
}

/// SHA-256 of `texts`, each ahead of its length: equal for two programs of the same texts. Any thread.
pub fn digest(texts: &[&str]) -> [u8; 32] {
    let mut sha = Sha256::new();
    for t in texts {
        sha.update(t.as_bytes());
        sha.update(&(t.len() as u64).to_le_bytes());
    }
    sha.finish()
}

/// Appends `key` as 64 lowercase hex digits.
fn push_hex(out: &mut String, key: &Key) {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    for &b in key {
        out.push(DIGITS[usize::from(b >> 4)] as char);
        out.push(DIGITS[usize::from(b & 0xF)] as char);
    }
}

/// `{dir}/vk-{key}.spv`, or `None` while no folder is set.
fn module_path(dir: &str, key: &Key) -> Option<String> {
    if dir.is_empty() {
        return None;
    }
    let mut leaf = String::with_capacity(3 + 64 + 4);
    leaf.push_str("vk-");
    push_hex(&mut leaf, key);
    leaf.push_str(".spv");
    let mut path = String::with_capacity(dir.len() + 1 + leaf.len());
    join_path(&mut path, dir, &leaf);
    Some(path)
}

/// FIPS 180-4 SHA-256, streamed. Here because `cx_core`'s streamer is private to its module and yields only 64
/// bits.
struct Sha256 {
    h: [u32; 8],
    buf: [u8; 64],
    len: usize,
    total: u64,
}

const SHA256_K: [u32; 64] = [
    0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5, 0x3956_c25b, 0x59f1_11f1, 0x923f_82a4, 0xab1c_5ed5,
    0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3, 0x72be_5d74, 0x80de_b1fe, 0x9bdc_06a7, 0xc19b_f174,
    0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc, 0x2de9_2c6f, 0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da,
    0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7, 0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967,
    0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc, 0x5338_0d13, 0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85,
    0xa2bf_e8a1, 0xa81a_664b, 0xc24b_8b70, 0xc76c_51a3, 0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070,
    0x19a4_c116, 0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5, 0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
    0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208, 0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7, 0xc671_78f2,
];

const SHA256_H0: [u32; 8] =
    [0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a, 0x510e_527f, 0x9b05_688c, 0x1f83_d9ab, 0x5be0_cd19];

impl Sha256 {
    const fn new() -> Self {
        Self { h: SHA256_H0, buf: [0; 64], len: 0, total: 0 }
    }

    fn compress(h: &mut [u32; 8], block: &[u8]) {
        let mut w = [0u32; 64];
        for (i, word) in block.chunks_exact(4).take(16).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = *h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(SHA256_K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, v) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(v);
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total = self.total.wrapping_add(data.len() as u64);
        if self.len > 0 {
            let take = (64 - self.len).min(data.len());
            self.buf[self.len..self.len + take].copy_from_slice(&data[..take]);
            self.len += take;
            data = &data[take..];
            if self.len < 64 {
                return;
            }
            let block = self.buf;
            Self::compress(&mut self.h, &block);
            self.len = 0;
        }
        let mut blocks = data.chunks_exact(64);
        for block in &mut blocks {
            Self::compress(&mut self.h, block);
        }
        let rest = blocks.remainder();
        self.buf[..rest.len()].copy_from_slice(rest);
        self.len = rest.len();
    }

    fn finish(mut self) -> [u8; 32] {
        let bits = self.total.wrapping_mul(8);
        let padded = if self.len < 56 { 64 } else { 128 };
        let mut last = [0u8; 128];
        last[..self.len].copy_from_slice(&self.buf[..self.len]);
        last[self.len] = 0x80;
        last[padded - 8..padded].copy_from_slice(&bits.to_be_bytes());
        for block in last[..padded].chunks_exact(64) {
            Self::compress(&mut self.h, block);
        }
        let mut out = [0u8; 32];
        for (dst, word) in out.chunks_exact_mut(4).zip(self.h) {
            dst.copy_from_slice(&word.to_be_bytes());
        }
        out
    }
}

// ---- on-disk modules ----

/// The module cached at `path`, touched so the sweep keeps it; `None` when there is none, it cannot be read, or
/// it was refused. A file an older release wrote is deleted silently; a damaged one is deleted and counted for
/// the report. A whole file is served as written: its key names this toolchain's own compile of the source, and
/// its header's length and hash say the bytes are those.
fn read_cached(tc: &Toolchain, path: &str) -> Option<Vec<u8>> {
    let (_, size) = fs_os::file_stat(path)?;
    let verdict = if size > i32::MAX as u64 {
        CacheVerdict::Damaged
    } else {
        let mut bytes = fs_os::read_file_bytes(path, size as usize)?;
        match check_file(&bytes) {
            CacheVerdict::Whole => {
                bytes.drain(..CACHE_HEADER_BYTES);
                let _ = os::touch(path);
                return Some(bytes);
            }
            bad => bad,
        }
    };
    discard(tc, path, verdict);
    None
}

/// Deletes the refused cache file at `path`: one an older release wrote goes silently, a damaged one is counted
/// for the damage report. Any thread; the pipeline cache uses it too.
pub(crate) fn discard(tc: &Toolchain, path: &str, verdict: CacheVerdict) {
    let _ = fs_os::remove_file(path);
    if verdict == CacheVerdict::Damaged {
        let now = i64::try_from(clock::monotonic_ms()).unwrap_or(i64::MAX);
        let leaf = String::from(leaf_of(path));
        let mut cache = tc.spirv.lock();
        cache.damaged.push(leaf);
        cache.last_damage_ms = now;
    }
}

/// Puts `spirv` at `path` behind `cx_core`'s cache header, through a temporary beside it that `fs_os` syncs and
/// renames over it; false when it did not land. The folder is created first.
fn write_cached(path: &str, spirv: &[u8]) -> bool {
    let parent = &path[..path.len() - leaf_of(path).len()];
    let dir = parent.trim_end_matches(|c: char| c == '/' || (cfg!(windows) && c == '\\'));
    if !dir.is_empty() && !fs_os::create_dir_all(dir) {
        return false;
    }
    let mut framed = Vec::with_capacity(CACHE_HEADER_BYTES + spirv.len());
    framed.extend_from_slice(&encode_header(spirv.len() as u64, content_hash(spirv)));
    framed.extend_from_slice(spirv);
    fs_os::write_file_atomic(path, &framed)
}

/// Deletes the files in `dir` last written more than [`SHADER_STALE_SECS`] ago, logging what it freed and every
/// file that refused to go. A folder that does not exist yet has nothing to sweep.
fn sweep(dir: &str) {
    if !fs_os::is_dir(dir) {
        return;
    }
    let Some(entries) = fs_os::read_dir(dir) else {
        log::global_always(&format!("ShaderCache: {dir} could NOT be swept -- the folder could not be listed"));
        return;
    };
    let now_ns = os::now_unix_ns();
    let mut gone = 0u32;
    let mut freed = 0u64;
    let mut path = String::new();
    for entry in entries.iter().filter(|e| !e.is_dir) {
        let age_secs = now_ns.saturating_sub(entry.mtime_ns) / 1_000_000_000;
        if !is_stale_age(age_secs, SHADER_STALE_SECS) {
            continue;
        }
        path.clear();
        join_path(&mut path, dir, &entry.name);
        if let Err(code) = fs_os::remove_file(&path) {
            log::global_always(&format!("ShaderCache: {} is stale and was NOT deleted -- OS error {code}", entry.name));
            continue;
        }
        gone += 1;
        freed += entry.size;
    }
    if gone > 0 {
        log::global_info(&format!("ShaderCache: swept {gone} stale file(s), {} KiB", freed / 1024));
    }
}

/// Nanoseconds since the Unix epoch, the base `fs_os` file times use (0 under Miri, or when the clock refuses);
/// the pipeline cache's sweep ages its files against this too.
pub(crate) fn now_unix_ns() -> i64 {
    os::now_unix_ns()
}

/// What `cx_host::platform::fs_os` lacks: touching a file's write time, and the wall clock file times are
/// compared against. Deleting goes to [`fs_os::remove_file`].
#[cfg(all(not(windows), not(miri)))]
mod os {
    use alloc::vec::Vec;
    use core::ffi::{c_char, c_int, c_long};

    /// `struct timespec` (`time_t` is a `long` on the glibc targets this builds for).
    #[repr(C)]
    struct Timespec {
        tv_sec: c_long,
        tv_nsec: c_long,
    }

    const AT_FDCWD: c_int = -100;
    const CLOCK_REALTIME: c_int = 0;

    #[link(name = "c")]
    unsafe extern "C" {
        fn utimensat(dirfd: c_int, path: *const c_char, times: *const Timespec, flags: c_int) -> c_int;
        fn clock_gettime(clock: c_int, out: *mut Timespec) -> c_int;
    }

    /// `path` NUL-terminated; `None` when it holds a NUL of its own.
    fn c_path(path: &str) -> Option<Vec<u8>> {
        if path.as_bytes().contains(&0) {
            return None;
        }
        let mut z = Vec::with_capacity(path.len() + 1);
        z.extend_from_slice(path.as_bytes());
        z.push(0);
        Some(z)
    }

    /// Sets the file's access and write times to now; false when it did not take.
    pub(super) fn touch(path: &str) -> bool {
        let Some(z) = c_path(path) else {
            return false;
        };
        // SAFETY: `z` is NUL-terminated and outlives the call; a null `times` means "now" for both.
        unsafe { utimensat(AT_FDCWD, z.as_ptr().cast::<c_char>(), core::ptr::null(), 0) == 0 }
    }

    /// Nanoseconds since the Unix epoch, the base `fs_os` file times use; 0 when the clock refuses.
    pub(super) fn now_unix_ns() -> i64 {
        let mut ts = Timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: `ts` is a valid, writable timespec for the call.
        if unsafe { clock_gettime(CLOCK_REALTIME, &mut ts) } != 0 {
            return 0;
        }
        (ts.tv_sec as i64).saturating_mul(1_000_000_000).saturating_add(ts.tv_nsec as i64)
    }
}

/// What `cx_host::platform::fs_os` lacks: touching a file's write time, and the wall clock file times are
/// compared against. Deleting goes to [`fs_os::remove_file`].
#[cfg(all(windows, not(miri)))]
mod os {
    use alloc::vec::Vec;
    use core::ffi::c_void;

    type Handle = *mut c_void;

    /// `FILETIME`: 100 ns ticks since 1601-01-01.
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        lo: u32,
        hi: u32,
    }

    const FILE_WRITE_ATTRIBUTES: u32 = 0x0100;
    const FILE_SHARE_ALL: u32 = 0x1 | 0x2 | 0x4;
    const OPEN_EXISTING: u32 = 3;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
    /// 100 ns ticks from 1601-01-01 to 1970-01-01.
    const UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateFileW(
            path: *const u16,
            access: u32,
            share: u32,
            security: *mut c_void,
            disposition: u32,
            flags: u32,
            template: Handle,
        ) -> Handle;
        fn SetFileTime(file: Handle, created: *const FileTime, accessed: *const FileTime, written: *const FileTime) -> i32;
        fn GetSystemTimeAsFileTime(out: *mut FileTime);
        fn CloseHandle(handle: Handle) -> i32;
    }

    /// `path` as NUL-terminated UTF-16; `None` when it holds a NUL of its own.
    fn wide(path: &str) -> Option<Vec<u16>> {
        let mut w: Vec<u16> = path.encode_utf16().collect();
        if w.contains(&0) {
            return None;
        }
        w.push(0);
        Some(w)
    }

    /// Sets the file's write time to now; false when it did not take.
    pub(super) fn touch(path: &str) -> bool {
        let Some(w) = wide(path) else {
            return false;
        };
        // SAFETY: `w` is NUL-terminated and outlives the call; no security attributes, no template.
        let h = unsafe {
            CreateFileW(
                w.as_ptr(),
                FILE_WRITE_ATTRIBUTES,
                FILE_SHARE_ALL,
                core::ptr::null_mut(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                core::ptr::null_mut(),
            )
        };
        if h.is_null() || h as isize == -1 {
            return false;
        }
        let mut now = FileTime::default();
        // SAFETY: `now` is a valid, writable FILETIME; `h` is the open handle from above, given only the write
        // time and closed once.
        unsafe {
            GetSystemTimeAsFileTime(&mut now);
            let ok = SetFileTime(h, core::ptr::null(), core::ptr::null(), &now) != 0;
            CloseHandle(h);
            ok
        }
    }

    /// Nanoseconds since the Unix epoch, the base `fs_os` file times use.
    pub(super) fn now_unix_ns() -> i64 {
        let mut now = FileTime::default();
        // SAFETY: `now` is a valid, writable FILETIME.
        unsafe { GetSystemTimeAsFileTime(&mut now) };
        let ticks = ((u64::from(now.hi) << 32) | u64::from(now.lo)) as i64;
        ticks.saturating_sub(UNIX_EPOCH_TICKS).saturating_mul(100)
    }
}

/// Miri runs no file system (`fs_os` is stubbed there too): nothing is touched.
#[cfg(miri)]
mod os {
    pub(super) fn touch(_path: &str) -> bool {
        false
    }

    pub(super) fn now_unix_ns() -> i64 {
        0
    }
}

#[cfg(test)]
mod tests {
    use alloc::boxed::Box;
    use core::sync::atomic::AtomicU32;
    use cx_host::platform::sync::SpinMutex;

    use super::*;

    fn hex(bytes: &[u8; 32]) -> String {
        let mut s = String::new();
        push_hex(&mut s, bytes);
        s
    }

    fn sha(parts: &[&[u8]]) -> [u8; 32] {
        let mut h = Sha256::new();
        for p in parts {
            h.update(p);
        }
        h.finish()
    }

    /// shaderc's calls answered here: a source that says `wrong` is at fault, one that says `later` meets an internal
    /// error, and any other is five words of SPIR-V 1.6. A result is its status.
    mod fake {
        use super::*;

        static MODULE: [u32; 5] = [0x0723_0203, 0x0001_0600, 0, 1, 0];

        extern "C" fn made() -> *mut c_void {
            Box::into_raw(Box::new(0i32)).cast()
        }

        unsafe extern "C" fn gone(p: *mut c_void) {
            // SAFETY: made by `made` or `compile`, and released once
            drop(unsafe { Box::from_raw(p.cast::<c_int>()) });
        }

        unsafe extern "C" fn env(_: *mut c_void, _: c_int, _: u32) {}

        unsafe extern "C" fn map(_: *mut c_void, _: bool) {}

        unsafe extern "C" fn compile(
            _: *mut c_void,
            text: *const c_char,
            len: usize,
            _: c_int,
            _: *const c_char,
            _: *const c_char,
            _: *mut c_void,
        ) -> *mut c_void {
            // SAFETY: the caller lends `len` bytes
            let text = String::from_utf8_lossy(unsafe { core::slice::from_raw_parts(text.cast::<u8>(), len) });
            let status = if text.contains("wrong") { 2 } else if text.contains("later") { 3 } else { STATUS_SUCCESS };
            Box::into_raw(Box::new(status)).cast()
        }

        unsafe extern "C" fn status(r: *mut c_void) -> c_int {
            // SAFETY: a live result of `compile`
            unsafe { *r.cast::<c_int>() }
        }

        extern "C" fn length(_: *mut c_void) -> usize {
            size_of_val(&MODULE)
        }

        extern "C" fn bytes(_: *mut c_void) -> *const c_char {
            MODULE.as_ptr().cast()
        }

        extern "C" fn message(_: *mut c_void) -> *const c_char {
            c"no such word".as_ptr()
        }

        pub fn toolchain() -> Toolchain {
            Toolchain {
                vulkan: None,
                shaderc: Some(Shaderc {
                    compiler_initialize: made,
                    compiler_release: gone,
                    options_initialize: made,
                    options_release: gone,
                    options_set_target_env: env,
                    options_set_auto_map_locations: map,
                    options_set_binding_base: env,
                    compile_into_spv: compile,
                    result_get_compilation_status: status,
                    result_get_length: length,
                    result_get_bytes: bytes,
                    result_get_error_message: message,
                    result_release: gone,
                }),
                vma: None,
                spirv: SpinMutex::new(SpirvCache::new()),
                fresh: AtomicU32::new(0),
                notices: AtomicU32::new(0),
                refusal: SpinMutex::new(String::new()),
            }
        }
    }

    /// Oracle: the count of compiles started, and what the fake says of a source at fault.
    #[test]
    fn a_source_at_fault_is_compiled_ahead_once_and_its_load_says_why() {
        let tc = fake::toolchain();
        let fresh = || tc.fresh.load(Ordering::Relaxed);
        let ahead = |text| {
            let (stage, mut missed) = ([(text, "a stage", ShaderKind::Vertex)], [false]);
            let marked = precompile_misses_on(&tc, &stage, &mut missed);
            assert_eq!(marked, u32::from(missed[0]));
            (marked, precompile_on(&tc, &stage))
        };
        let load = |text, notice| {
            let r = compile_on(&tc, text, "a stage", ShaderKind::Vertex, notice);
            (!r.spirv.is_empty(), r.error, r.notice_owed)
        };
        let why = || String::from("no such word");
        assert_eq!((ahead("wrong"), fresh()), ((1, 1), 1));
        assert_eq!(load("wrong", Notice::Before), (false, why(), false), "no notice for what is not compiled");
        assert_eq!((load("wrong", Notice::None).1, ahead("wrong"), fresh()), (why(), (0, 0), 1));
        // the author has mended it
        assert_eq!((ahead("right"), load("right", Notice::Before).0, fresh()), ((1, 1), true, 2));
        // the compiler's own trouble says nothing of the source
        assert_eq!((ahead("later"), ahead("later"), fresh()), ((1, 1), (1, 1), 4));
        assert_eq!((load("later", Notice::None).0, fresh()), (false, 5));
        // and a load that was the first to ask keeps nothing
        assert_eq!((load("wrong too", Notice::None).1, load("wrong too", Notice::None).1, fresh()), (why(), why(), 7));
    }

    #[test]
    fn sha256_known_answers() {
        assert_eq!(hex(&sha(&[b""])), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(hex(&sha(&[b"abc"])), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(
            hex(&sha(&[b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"])),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn sha256_streaming_matches_one_shot_across_block_edges() {
        let data: Vec<u8> = (0..300u32).map(|i| (i * 7 + 3) as u8).collect();
        let whole = sha(&[&data]);
        for cut in [0, 1, 55, 56, 63, 64, 65, 128, 200, 300] {
            assert_eq!(sha(&[&data[..cut], &data[cut..]]), whole, "cut at {cut}");
        }
    }

    #[test]
    fn cache_key_is_sha256_of_header_and_source() {
        let mut header = [0u8; 8];
        assert!(tc_cache_key_header(CACHE_VERSION, 1, &mut header));
        let expected = sha(&[&header, b"void main(){}"]);
        assert_eq!(cache_key("void main(){}", ShaderKind::Fragment), expected);
        assert_ne!(cache_key("void main(){}", ShaderKind::Vertex), expected);
        let text = hex(&expected);
        assert_eq!(text.len(), 64);
        assert!(text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
    }

    #[test]
    fn kinds_map_to_shaderc_numbers() {
        assert_eq!(shaderc_kind(ShaderKind::Vertex), 0);
        assert_eq!(shaderc_kind(ShaderKind::Fragment), 1);
        assert_eq!(shaderc_kind(ShaderKind::Compute), 2);
        assert_eq!(shaderc_kind(ShaderKind::Geometry), 3);
        assert_eq!(shaderc_kind(ShaderKind::Task), 26);
        assert_eq!(shaderc_kind(ShaderKind::Mesh), 27);
    }

    #[test]
    fn status_names_match_csharp() {
        let name = |s| {
            let mut out = String::new();
            write_status(s, &mut out);
            out
        };
        assert_eq!(name(2), "CompilationError");
        assert_eq!(name(8), "ConfigurationError");
        assert_eq!(name(42), "42");
    }

    #[test]
    fn join_path_puts_one_separator() {
        let sep = if cfg!(windows) { "\\" } else { "/" };
        let mut out = String::new();
        join_path(&mut out, "dir", "leaf");
        assert_eq!(out, format!("dir{sep}leaf"));
        out.clear();
        join_path(&mut out, "dir/", "leaf");
        assert_eq!(out, "dir/leaf");
        out.clear();
        join_path(&mut out, "", "leaf");
        assert_eq!(out, "leaf");
        assert_eq!(leaf_of("a/b/vk-x.spv"), "vk-x.spv");
        assert_eq!(leaf_of("plain"), "plain");
    }

    #[test]
    fn module_path_names_the_key() {
        let key = [0xABu8; 32];
        assert_eq!(module_path("", &key), None);
        let path = module_path("cache", &key).unwrap_or_default();
        assert!(path.starts_with("cache"));
        assert_eq!(leaf_of(&path).len(), 3 + 64 + 4);
        assert!(leaf_of(&path).starts_with("vk-abab"));
        assert!(leaf_of(&path).ends_with("ab.spv"));
    }

    #[test]
    fn framing_round_trips_through_cx_core() {
        let mut spirv = Vec::from(0x0723_0203u32.to_le_bytes());
        spirv.extend_from_slice(&0x0001_0600u32.to_le_bytes());
        spirv.extend_from_slice(&[0; 4]);
        spirv.extend_from_slice(&1u32.to_le_bytes());
        spirv.extend_from_slice(&[0; 4]);
        assert!(tc_spirv_header_valid(&spirv));
        let mut framed = Vec::from(encode_header(spirv.len() as u64, content_hash(&spirv)));
        framed.extend_from_slice(&spirv);
        assert_eq!(check_file(&framed), CacheVerdict::Whole);
        let last = framed.len() - 1;
        framed[last] ^= 1;
        assert_eq!(check_file(&framed), CacheVerdict::Damaged);
    }

    #[test]
    fn damage_line_waits_for_quiet_and_names_every_file() {
        let mut cache = SpirvCache::new();
        assert_eq!(cache.take_damage_line(i64::MAX, DAMAGE_QUIET_MS), None);
        cache.damaged.push(String::from("vk-a.spv"));
        cache.damaged.push(String::from("vk-b.spv"));
        cache.last_damage_ms = 1_000;
        assert_eq!(cache.take_damage_line(2_000, DAMAGE_QUIET_MS), None);
        assert_eq!(
            cache.take_damage_line(3_000, DAMAGE_QUIET_MS).as_deref(),
            Some("CacheFile: 2 damaged cache file(s) thrown away and rebuilt: vk-a.spv, vk-b.spv")
        );
        assert!(cache.damaged.is_empty());
        assert_eq!(cache.take_damage_line(i64::MAX, DAMAGE_QUIET_MS), None);
    }

    #[test]
    fn damaged_names_are_handed_over_whole_and_the_rest_wait() {
        let names = [String::from("vk-a.spv"), String::from("vk-b.spv"), String::from("pipeline.bin")];
        let mut all = [0u8; 64];
        let (taken, written) = write_names(&names, &mut all);
        assert_eq!((taken, &all[..written]), (3, &b"vk-a.spv\nvk-b.spv\npipeline.bin"[..]));
        // room for two names and part of the third: the third waits whole
        let mut some = [0u8; 20];
        let (taken, written) = write_names(&names, &mut some);
        assert_eq!((taken, &some[..written]), (2, &b"vk-a.spv\nvk-b.spv"[..]));
        let (taken, written) = write_names(&names[2..], &mut some);
        assert_eq!((taken, &some[..written]), (1, &b"pipeline.bin"[..]));
        // a name no buffer this size holds is cut at a char boundary rather than asked for forever
        let long = [String::from("vk-\u{e9}\u{e9}.spv")];
        let mut tiny = [0u8; 4];
        let (taken, written) = write_names(&long, &mut tiny);
        assert_eq!((taken, &tiny[..written]), (1, &b"vk-"[..]));
        assert_eq!(write_names(&[], &mut tiny), (0, 0));
    }

    /// A save that fails leaves no part of the module in the cache folder. The failure here is one a test can
    /// make on any disk: a folder already sits under the module's name, so the finished temporary cannot be moved
    /// over it.
    #[cfg(not(miri))]
    #[test]
    fn a_module_that_cannot_be_saved_leaves_no_part_of_itself() {
        let listing = |dir: &std::path::Path| -> Vec<std::ffi::OsString> {
            let mut names: Vec<std::ffi::OsString> = std::fs::read_dir(dir)
                .map(|d| d.filter_map(Result::ok).map(|e| e.file_name()).collect())
                .unwrap_or_default();
            names.sort();
            names
        };
        let root = std::env::temp_dir().join(format!("cx-vk-shaderc-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let blocked = root.join("vk-blocked.spv");
        assert!(std::fs::create_dir_all(blocked.join("in-the-way")).is_ok());
        let module = [0x03u8, 0x02, 0x23, 0x07, 0, 6, 1, 0];
        assert!(!write_cached(blocked.to_str().unwrap_or_default(), &module));
        assert_eq!(listing(&root), [std::ffi::OsString::from("vk-blocked.spv")]);

        // the same write lands where nothing is in the way, as the one file it names, whole
        let good = root.join("fresh").join("vk-good.spv");
        assert!(write_cached(good.to_str().unwrap_or_default(), &module));
        assert_eq!(listing(&root.join("fresh")), [std::ffi::OsString::from("vk-good.spv")]);
        let framed = std::fs::read(&good).unwrap_or_default();
        assert_eq!(check_file(&framed), CacheVerdict::Whole);
        assert_eq!(&framed[CACHE_HEADER_BYTES..], &module[..]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// shaderc is given no include callback, so it cannot open a file whatever the source names: the refusal in
    /// front of it (`tc_has_unresolved_include`) is not the only thing between a source and the disk. Needs the
    /// staged library, which the build shells name in `CX_VK_NATIVE`; without it there is no shaderc to ask.
    #[cfg(not(miri))]
    #[test]
    fn shaderc_itself_refuses_an_include_without_reading_the_file() {
        let Ok(folder) = std::env::var("CX_VK_NATIVE") else {
            std::eprintln!("skipped: CX_VK_NATIVE names no staged shaderc");
            return;
        };
        let mut why = LineBuf::new();
        let Some(sh) = Shaderc::load(&folder, &mut why) else {
            std::eprintln!("skipped: {}", why.as_str());
            return;
        };
        const SENTINEL: &str = "CX_INCLUDE_PROBE_SECRET_TOKEN_98765";
        let probe = std::env::temp_dir().join(format!("cx-vk-inc-probe-{}.txt", std::process::id()));
        assert!(std::fs::write(&probe, SENTINEL).is_ok());
        let plain = "#version 450\nlayout(local_size_x = 1) in;\nvoid main() {}\n";
        let including = format!("#version 450\n#include \"{}\"\nlayout(local_size_x = 1) in;\nvoid main() {{}}\n", probe.display());
        let compiled = compile_fresh(&sh, plain, "cx_vk_raw_plain.comp", ShaderKind::Compute);
        let refused = compile_fresh(&sh, &including, "cx_vk_raw_inc.comp", ShaderKind::Compute);
        let _ = std::fs::remove_file(&probe);
        assert!(compiled.is_ok(), "the same stage without the include compiles: {compiled:?}");
        let error = refused.err().map(|r| r.error).unwrap_or_default();
        assert!(!error.is_empty() && !error.contains(SENTINEL), "shaderc compiled an unresolved #include, or read it: {error}");
    }

    /// A source carrying the pragma comes back with its float arithmetic decorated `NoContraction` (SPIR-V
    /// decoration 42), and the same source without it does not: the lattice hash below is the shape a driver
    /// regroups. Needs the staged library, as the include test does.
    #[cfg(not(miri))]
    #[test]
    fn a_source_with_the_exact_pragma_compiles_to_no_contraction() {
        let Ok(folder) = std::env::var("CX_VK_NATIVE") else {
            std::eprintln!("skipped: CX_VK_NATIVE names no staged shaderc");
            return;
        };
        let mut why = LineBuf::new();
        let Some(sh) = Shaderc::load(&folder, &mut why) else {
            std::eprintln!("skipped: {}", why.as_str());
            return;
        };
        let no_contraction = |spirv: &[u8]| -> usize {
            let w: Vec<u32> = spirv.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
            let (mut at, mut found) = (5usize, 0usize);
            while at < w.len() && (w[at] >> 16) != 0 {
                if w[at] & 0xFFFF == 71 && (w[at] >> 16) >= 3 && w[at + 2] == 42 {
                    found += 1;
                }
                at += (w[at] >> 16) as usize;
            }
            found
        };
        let plain = "#version 460 core\nlayout(location = 0) in vec2 uv;\nlayout(location = 0) out vec4 o;\n\
                     float hash(vec2 p) { p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }\n\
                     void main() { vec2 i = floor(uv); o = vec4(hash(i), hash(i + vec2(1.0, 0.0)), 0.0, 1.0); }\n";
        let exact = format!("{plain}{}\n", cx_core::graphics::vk::spirv_exact::EXACT_PRAGMA);
        let plain_spv = compile_fresh(&sh, plain, "cx_vk_exact_plain.frag", ShaderKind::Fragment).unwrap_or_default();
        let exact_spv = compile_fresh(&sh, &exact, "cx_vk_exact.frag", ShaderKind::Fragment).unwrap_or_default();
        assert!(tc_spirv_header_valid(&plain_spv) && tc_spirv_header_valid(&exact_spv));
        assert_eq!(no_contraction(&plain_spv), 0);
        // the multiply, the dot, the two adds and the product in the hash, and the add at the call
        assert!(no_contraction(&exact_spv) >= 6, "{} decorated", no_contraction(&exact_spv));
        assert_eq!(exact_spv.len(), plain_spv.len() + no_contraction(&exact_spv) * 12);
    }

    #[cfg(not(miri))]
    #[test]
    fn missing_library_names_itself() {
        let mut why = LineBuf::new();
        assert!(Shaderc::load("/nonexistent-cx-folder", &mut why).is_none());
        assert!(why.as_str().starts_with("shaderc library '"));
    }
}
