//! Host-side live scalar knob store backed by lock-free atomics for hot Rust hooks.
//!
//! C# `Knob<T>` binds registered scalar knobs once at construction and writes updates to `LIVE` / `BOOT`.
//! Rust hooks cache slots lazily via [`KnobRef`] and read atomics with zero FFI callbacks or locks.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicU8, AtomicU16, AtomicU64, Ordering};

use cx_core::framework::knob_store::{
    INVALID_SLOT, KnobScalarKind, MAX_KNOB_KEY_BYTES, MAX_KNOB_SLOTS, ascii_eq_ignore_case,
    decode_bool, decode_f32, decode_i32, decode_u32, encode_bool, encode_f32, encode_i32,
    encode_u32, kind_from_u8, kind_to_u8,
};

use crate::platform::sync::{LazyGlobal, SpinMutex};

static LIVE: [AtomicU64; MAX_KNOB_SLOTS] = [const { AtomicU64::new(0) }; MAX_KNOB_SLOTS];
static BOOT: [AtomicU64; MAX_KNOB_SLOTS] = [const { AtomicU64::new(0) }; MAX_KNOB_SLOTS];
static KINDS: [AtomicU8; MAX_KNOB_SLOTS] = [const { AtomicU8::new(0) }; MAX_KNOB_SLOTS];
static BOUND: [AtomicU8; MAX_KNOB_SLOTS] = [const { AtomicU8::new(0) }; MAX_KNOB_SLOTS];

static KEYS: LazyGlobal<SpinMutex<Vec<Vec<u8>>>> = LazyGlobal::new();

#[inline]
fn keys_lock() -> &'static SpinMutex<Vec<Vec<u8>>> {
    KEYS.get_or_init(|| SpinMutex::new(Vec::new()))
}

#[inline]
fn slot_is_bound(slot: u16) -> Option<usize> {
    let idx = slot as usize;
    if idx < MAX_KNOB_SLOTS && BOUND[idx].load(Ordering::Acquire) != 0 {
        Some(idx)
    } else {
        None
    }
}

/// Number of scalar knob keys currently bound in the live store.
pub fn count() -> usize {
    keys_lock().lock().len()
}

/// Maximum number of scalar knob slots in the live store.
pub const fn capacity() -> usize {
    MAX_KNOB_SLOTS
}

/// Bind (or re-bind) a registered scalar knob key to a stable atomic slot index (`0..MAX_KNOB_SLOTS`).
pub fn bind(key: &[u8], kind: KnobScalarKind, live: u64, boot: u64) -> Option<u16> {
    if key.is_empty() || key.len() > MAX_KNOB_KEY_BYTES {
        return None;
    }
    let mut keys = keys_lock().lock();
    for (idx, existing) in keys.iter().enumerate() {
        if ascii_eq_ignore_case(existing.as_slice(), key) {
            LIVE[idx].store(live, Ordering::Release);
            BOOT[idx].store(boot, Ordering::Release);
            KINDS[idx].store(kind_to_u8(kind), Ordering::Release);
            BOUND[idx].store(1, Ordering::Release);
            return Some(idx as u16);
        }
    }
    let idx = keys.len();
    if idx >= MAX_KNOB_SLOTS {
        drop(keys);
        let name = core::str::from_utf8(key).unwrap_or("<non-utf8>");
        crate::runtime::log::global_always(&alloc::format!(
            "knobs: live store full ({MAX_KNOB_SLOTS}/{MAX_KNOB_SLOTS}), refused '{name}'"
        ));
        return None;
    }
    keys.push(key.to_vec());
    LIVE[idx].store(live, Ordering::Release);
    BOOT[idx].store(boot, Ordering::Release);
    KINDS[idx].store(kind_to_u8(kind), Ordering::Release);
    BOUND[idx].store(1, Ordering::Release);
    Some(idx as u16)
}

/// Bind a knob key using raw ABI scalar kind (`0=Bool, 1=I32, 2=F32, 3=U32`).
#[inline]
pub fn bind_u8(key: &[u8], kind: u8, live: u64, boot: u64) -> Option<u16> {
    let k = kind_from_u8(kind)?;
    bind(key, k, live, boot)
}

/// Case-insensitive key lookup returning the bound slot index if registered.
pub fn lookup_slot(key: &[u8]) -> Option<u16> {
    if key.is_empty() || key.len() > MAX_KNOB_KEY_BYTES {
        return None;
    }
    let keys = keys_lock().lock();
    for (idx, existing) in keys.iter().enumerate() {
        if ascii_eq_ignore_case(existing.as_slice(), key) {
            return Some(idx as u16);
        }
    }
    None
}

#[inline]
pub fn set_live(slot: u16, bits: u64) -> bool {
    let Some(idx) = slot_is_bound(slot) else {
        return false;
    };
    LIVE[idx].store(bits, Ordering::Release);
    true
}

#[inline]
pub fn set_boot(slot: u16, bits: u64) -> bool {
    let Some(idx) = slot_is_bound(slot) else {
        return false;
    };
    BOOT[idx].store(bits, Ordering::Release);
    true
}

#[inline]
pub fn get_live_bits(slot: u16) -> Option<u64> {
    let idx = slot_is_bound(slot)?;
    Some(LIVE[idx].load(Ordering::Acquire))
}

#[inline]
pub fn get_boot_bits(slot: u16) -> Option<u64> {
    let idx = slot_is_bound(slot)?;
    Some(BOOT[idx].load(Ordering::Acquire))
}

#[inline]
pub fn get_kind(slot: u16) -> Option<KnobScalarKind> {
    let idx = slot_is_bound(slot)?;
    kind_from_u8(KINDS[idx].load(Ordering::Acquire))
}

#[inline]
pub fn read_bool(slot: u16) -> Option<bool> {
    get_live_bits(slot).map(decode_bool)
}

#[inline]
pub fn read_i32(slot: u16) -> Option<i32> {
    get_live_bits(slot).map(decode_i32)
}

#[inline]
pub fn read_u32(slot: u16) -> Option<u32> {
    get_live_bits(slot).map(decode_u32)
}

#[inline]
pub fn read_f32(slot: u16) -> Option<f32> {
    get_live_bits(slot).map(decode_f32)
}

#[inline]
pub fn read_bool_boot(slot: u16) -> Option<bool> {
    get_boot_bits(slot).map(decode_bool)
}

#[inline]
pub fn read_i32_boot(slot: u16) -> Option<i32> {
    get_boot_bits(slot).map(decode_i32)
}

#[inline]
pub fn read_u32_boot(slot: u16) -> Option<u32> {
    get_boot_bits(slot).map(decode_u32)
}

#[inline]
pub fn read_f32_boot(slot: u16) -> Option<f32> {
    get_boot_bits(slot).map(decode_f32)
}

/// Zero-alloc lock-free cached reference to a bound scalar knob.
///
/// First lookup searches the key table once; subsequent hot reads touch only atomic slot storage.
pub struct KnobRef {
    key: &'static [u8],
    slot: AtomicU16,
}

impl KnobRef {
    pub const fn new(key: &'static [u8]) -> Self {
        Self {
            key,
            slot: AtomicU16::new(INVALID_SLOT),
        }
    }

    #[inline]
    pub fn slot(&self) -> Option<u16> {
        let cached = self.slot.load(Ordering::Acquire);
        if cached != INVALID_SLOT {
            return Some(cached);
        }
        let found = lookup_slot(self.key)?;
        self.slot.store(found, Ordering::Release);
        Some(found)
    }

    #[inline]
    pub fn bool_or(&self, fallback: bool) -> bool {
        self.slot().and_then(read_bool).unwrap_or(fallback)
    }

    #[inline]
    pub fn i32_or(&self, fallback: i32) -> i32 {
        self.slot().and_then(read_i32).unwrap_or(fallback)
    }

    #[inline]
    pub fn u32_or(&self, fallback: u32) -> u32 {
        self.slot().and_then(read_u32).unwrap_or(fallback)
    }

    #[inline]
    pub fn f32_or(&self, fallback: f32) -> f32 {
        self.slot().and_then(read_f32).unwrap_or(fallback)
    }

    #[inline]
    pub fn boot_bool_or(&self, fallback: bool) -> bool {
        self.slot().and_then(read_bool_boot).unwrap_or(fallback)
    }

    #[inline]
    pub fn boot_i32_or(&self, fallback: i32) -> i32 {
        self.slot().and_then(read_i32_boot).unwrap_or(fallback)
    }

    #[inline]
    pub fn boot_f32_or(&self, fallback: f32) -> f32 {
        self.slot().and_then(read_f32_boot).unwrap_or(fallback)
    }

    #[inline]
    pub fn clear_cache(&self) {
        self.slot.store(INVALID_SLOT, Ordering::Release);
    }
}

#[inline]
pub fn bind_bool(key: &[u8], live: bool, boot: bool) -> Option<u16> {
    bind(key, KnobScalarKind::Bool, encode_bool(live), encode_bool(boot))
}

#[inline]
pub fn bind_i32(key: &[u8], live: i32, boot: i32) -> Option<u16> {
    bind(key, KnobScalarKind::I32, encode_i32(live), encode_i32(boot))
}

#[inline]
pub fn bind_u32(key: &[u8], live: u32, boot: u32) -> Option<u16> {
    bind(key, KnobScalarKind::U32, encode_u32(live), encode_u32(boot))
}

#[inline]
pub fn bind_f32(key: &[u8], live: f32, boot: f32) -> Option<u16> {
    bind(key, KnobScalarKind::F32, encode_f32(live), encode_f32(boot))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bind_lookup_and_typed_readers() {
        static K_BOOL: KnobRef = KnobRef::new(b"test.knobs.bool");
        static K_FLOAT: KnobRef = KnobRef::new(b"test.knobs.float");
        static K_INT: KnobRef = KnobRef::new(b"test.knobs.int");

        assert!(!K_BOOL.bool_or(false));
        assert!(K_BOOL.bool_or(true));

        let sb = bind_bool(b"Test.Knobs.Bool", true, false).unwrap();
        let sf = bind_f32(b"Test.Knobs.Float", 2.5, 1.0).unwrap();
        let si = bind_i32(b"Test.Knobs.Int", -42, 7).unwrap();

        assert_eq!(lookup_slot(b"TEST.KNOBS.BOOL"), Some(sb));
        assert!(K_BOOL.bool_or(false));
        assert!(!K_BOOL.boot_bool_or(true));
        assert!((K_FLOAT.f32_or(0.0) - 2.5).abs() < 1e-6);
        assert!((K_FLOAT.boot_f32_or(0.0) - 1.0).abs() < 1e-6);
        assert_eq!(K_INT.i32_or(0), -42);
        assert_eq!(K_INT.boot_i32_or(0), 7);

        assert!(set_live(si, encode_i32(123)));
        assert!(set_boot(si, encode_i32(99)));
        assert_eq!(K_INT.i32_or(0), 123);
        assert_eq!(K_INT.boot_i32_or(0), 99);

        // Rebinding updates existing slot in-place rather than allocating a duplicate slot.
        let sb2 = bind_bool(b"test.knobs.bool", false, true).unwrap();
        assert_eq!(sb2, sb);
        assert!(!K_BOOL.bool_or(true));
        assert!(K_BOOL.boot_bool_or(false));

        // Invalid slots/keys fail gracefully.
        assert_eq!(bind(b"", KnobScalarKind::Bool, 0, 0), None);
        assert!(!set_live(INVALID_SLOT, 1));
        assert_eq!(get_live_bits(sb), Some(encode_bool(false)));
        assert_eq!(get_kind(sf), Some(KnobScalarKind::F32));
        assert_eq!(capacity(), MAX_KNOB_SLOTS);
        assert!(count() >= 3);
    }
}
