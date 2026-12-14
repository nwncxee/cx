//! Verus-verified pure cores for NUI tail services (`HeldImageModel`, `HeldPicks`,
//! `NuiItemIcons`, `NuiModelVfx`) and `TilesetGuardService`.

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ---------------------------------------------------------------------------
// HeldImageModel core
// ---------------------------------------------------------------------------

/// Default grace period (ms) before an unanswered pick drops on quiet NUI.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_DEFAULT_GRACE_MS: i32 = 500;

/// Maximum length of a plain texture resref.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_RESREF_MAX: usize = 16;

/// `HeldKind` discriminant values matching C# `CX.Services.Nui.HeldKind`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_KIND_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_KIND_RESREF: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_KIND_ITEM: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_KIND_LOOK: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_KIND_MODEL: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_KIND_OTHER: u8 = 5;

/// POD state mirror of `HeldImageModel` (zero heap allocations, `#[repr(C)]`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct HeldModelState {
    pub grace_ms: i32,
    pub kind: u8,
    pub pending: u8,
    pub carried: u8,
    pub enabled: u8,
    pub oid: u32,
    pub epoch: i32,
    pub pick_stamp: i32,
    pub _pad0: i32,
    pub drawn: i64,
    pub drawn_at: i64,
    pub pick_at: i64,
    pub confirm_ms: i64,
}

impl Default for HeldModelState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

/// Classification result for a held-image value.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct HeldClass {
    pub kind: u8,
    pub _pad: [u8; 3],
    pub oid: u32,
}

// ---------------------------------------------------------------------------
// HeldPicks core constants
// ---------------------------------------------------------------------------

/// Maximum number of pick keys held simultaneously (`PolicyIndex.MaxKeys`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_PICK_KEYS: usize = 256;

/// Maximum UTF-8 byte length of a pick key (`PolicyIndex.MaxKeyBytes`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_PICK_KEY_BYTES: usize = 96;

/// Result codes for `HeldPickStore::set`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PICK_SET_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PICK_SET_BAD_KEY: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PICK_SET_FULL: u8 = 2;

// ---------------------------------------------------------------------------
// NuiItemIcons core constants & types
// ---------------------------------------------------------------------------

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ITEM_REF_LEN: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TGA_HEADER_BYTES: usize = 18;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LOOK_MODELS: usize = 19;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LOOK_COLORS: usize = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LOOK_PART_COLORS: usize = LOOK_MODELS * LOOK_COLORS;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LOOK_TEXT_MAX: usize = 510;

/// Exact C ABI mirror of `NuiItemIcons.Look`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct LookData {
    pub base_item: u32,
    pub gender: u8,
    pub visual_effect: u8,
    pub models: [u16; LOOK_MODELS],
    pub colors: [u8; LOOK_COLORS],
    pub part_colors: [u8; LOOK_PART_COLORS],
}

impl Default for LookData {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self {
            base_item: 0,
            gender: 0,
            visual_effect: 0,
            models: [0u16; LOOK_MODELS],
            colors: [0u8; LOOK_COLORS],
            part_colors: [0xFFu8; LOOK_PART_COLORS],
        }
    }
}

// ---------------------------------------------------------------------------
// NuiModelVfx core constants & types
// ---------------------------------------------------------------------------

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VFX_MAX_ROWS: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VFX_ROOT_PART: u8 = 255;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VFX_STEP_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VFX_STEP_APPEND: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VFX_STEP_REWEAR: u8 = 2;

/// Exact C ABI mirror of `NuiModelVfx.VfxRow`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct VfxRow {
    pub transform: u64,
    pub row: u16,
    pub part: u8,
    pub _pad: [u8; 5],
}

// ---------------------------------------------------------------------------
// TilesetGuard core types
// ---------------------------------------------------------------------------

/// Aggregated out-of-range tile lookup statistics for one area load.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TilesetMismatchStats {
    pub tile_count: i32,
    pub min_bad_id: i32,
    pub max_bad_id: i32,
    pub hits: i32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExHeldModelState(HeldModelState);

    #[verifier::external_type_specification]
    pub struct ExHeldClass(HeldClass);

    #[verifier::external_type_specification]
    pub struct ExLookData(LookData);

    #[verifier::external_type_specification]
    pub struct ExVfxRow(VfxRow);

    #[verifier::external_type_specification]
    pub struct ExTilesetMismatchStats(TilesetMismatchStats);

    proof fn lemma_mul_u32_255(a: u32, b: u32)
        requires
            a <= 255,
            b <= 255,
        ensures
            (a as int) * (b as int) <= 65025,
    {
        assert((a as int) * (b as int) <= 65025) by (nonlinear_arith)
            requires a <= 255, b <= 255;
    }
}

// ---------------------------------------------------------------------------
// Verus-verified helpers: hex & ASCII
// ---------------------------------------------------------------------------

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r < 0 || (0 <= r && r <= 15),
))]
pub fn hex_nibble(c: u8) -> i32 {
    if c >= b'0' && c <= b'9' {
        (c - b'0') as i32
    } else if c >= b'a' && c <= b'f' {
        (c - b'a' + 10) as i32
    } else if c >= b'A' && c <= b'F' {
        (c - b'A' + 10) as i32
    } else {
        -1
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (b >= b'A' && b <= b'Z') ==> r == b + 32,
        !(b >= b'A' && b <= b'Z') ==> r == b,
))]
pub fn ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' { b + 32 } else { b }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> ((b >= b'a' && b <= b'z')
            || (b >= b'A' && b <= b'Z')
            || (b >= b'0' && b <= b'9')
            || b == b'_'),
))]
pub fn is_resref_byte(b: u8) -> bool {
    (b >= b'a' && b <= b'z')
        || (b >= b'A' && b <= b'Z')
        || (b >= b'0' && b <= b'9')
        || b == b'_'
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (a.len() == b.len() && (forall|k: int| 0 <= k < a.len() ==> a[k] == b[k])),
))]
pub fn bytes_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let n = a.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= n,
                n == a.len(),
                n == b.len(),
                forall|k: int| 0 <= k < i as int ==> a[k] == b[k],
            ]);
            verus_builtin::decreases(n - i);
        });
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (s.len() >= prefix.len() && (forall|k: int| 0 <= k < prefix.len() ==> s[k] == prefix[k])),
))]
pub fn starts_with_bytes(s: &[u8], prefix: &[u8]) -> bool {
    let pl = prefix.len();
    if s.len() < pl {
        return false;
    }
    let mut i: usize = 0;
    while i < pl {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= pl,
                pl == prefix.len(),
                s.len() >= pl,
                forall|k: int| 0 <= k < i as int ==> s[k] == prefix[k],
            ]);
            verus_builtin::decreases(pl - i);
        });
        if s[i] != prefix[i] {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r ==> s.len() >= prefix.len(),
))]
pub fn starts_with_ascii_ci(s: &[u8], prefix: &[u8]) -> bool {
    let pl = prefix.len();
    if s.len() < pl {
        return false;
    }
    let mut i: usize = 0;
    while i < pl {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= pl,
                pl == prefix.len(),
                s.len() >= pl,
            ]);
            verus_builtin::decreases(pl - i);
        });
        if ascii_lower(s[i]) != ascii_lower(prefix[i]) {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r ==> a.len() == b.len(),
))]
pub fn eq_ascii_ci(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    starts_with_ascii_ci(a, b)
}

// ---------------------------------------------------------------------------
// Verus-verified HeldImageModel core
// ---------------------------------------------------------------------------

/// Parse `@item:<1..=8 hex digits>` (ignoring any suffix after the hex digits).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> bytes.len() >= 7,
))]
pub fn try_item_id(bytes: &[u8]) -> Option<u32> {
    if !starts_with_bytes(bytes, b"@item:") {
        return None;
    }
    let n = bytes.len();
    let mut val: u32 = 0;
    let mut digits: usize = 0;
    let mut i: usize = 6;
    while i < n && digits < 8 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                6 <= i <= n,
                n == bytes.len(),
                digits == i - 6,
                digits <= 8,
            ]);
            verus_builtin::decreases(8 - digits);
        });
        let d = hex_nibble(bytes[i]);
        if d < 0 {
            break;
        }
        val = (val << 4) | (d as u32);
        digits += 1;
        i += 1;
    }
    if digits > 0 { Some(val) } else { None }
}

/// Classify a held-image string into `(HeldKind, oid)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.kind <= HELD_KIND_OTHER,
        bytes.len() == 0 ==> (r.kind == HELD_KIND_NONE && r.oid == 0),
        r.kind != HELD_KIND_ITEM ==> r.oid == 0,
))]
pub fn classify_held(bytes: &[u8]) -> HeldClass {
    let n = bytes.len();
    if n == 0 {
        return HeldClass { kind: HELD_KIND_NONE, _pad: [0; 3], oid: 0 };
    }
    if starts_with_bytes(bytes, b"@item:") {
        return match try_item_id(bytes) {
            Some(oid) => HeldClass { kind: HELD_KIND_ITEM, _pad: [0; 3], oid },
            None => HeldClass { kind: HELD_KIND_OTHER, _pad: [0; 3], oid: 0 },
        };
    }
    if starts_with_bytes(bytes, b"@look:") {
        return HeldClass { kind: HELD_KIND_LOOK, _pad: [0; 3], oid: 0 };
    }
    if starts_with_bytes(bytes, b"@model:") {
        let kind = if n > 7 { HELD_KIND_MODEL } else { HELD_KIND_OTHER };
        return HeldClass { kind, _pad: [0; 3], oid: 0 };
    }
    if n > HELD_RESREF_MAX {
        return HeldClass { kind: HELD_KIND_OTHER, _pad: [0; 3], oid: 0 };
    }
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= n,
                n == bytes.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        if !is_resref_byte(bytes[i]) {
            return HeldClass { kind: HELD_KIND_OTHER, _pad: [0; 3], oid: 0 };
        }
        i += 1;
    }
    HeldClass { kind: HELD_KIND_RESREF, _pad: [0; 3], oid: 0 }
}

/// Reason `classify_held` produced `HELD_KIND_OTHER`, for `/policy`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn why_other(utf8: &[u8]) -> &'static str {
    if utf8.first() == Some(&b'@') {
        "an @item: id is up to eight hex digits, and @model: needs a key"
    } else {
        let utf16_len = core::str::from_utf8(utf8)
            .map(|s| s.encode_utf16().count())
            .unwrap_or(utf8.len());
        if utf16_len > HELD_RESREF_MAX {
            "a resref is at most 16 characters"
        } else {
            "a resref is letters, digits and _"
        }
    }
}

impl HeldModelState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            grace_ms: HELD_DEFAULT_GRACE_MS,
            kind: HELD_KIND_NONE,
            pending: 0,
            carried: 0,
            enabled: 1,
            oid: 0,
            epoch: -1,
            pick_stamp: 0,
            _pad0: 0,
            drawn: 0,
            drawn_at: 0,
            pick_at: 0,
            confirm_ms: 0,
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r <==> (self.kind != HELD_KIND_NONE),
    ))]
    pub fn active(&self) -> bool {
        self.kind != HELD_KIND_NONE
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r <==> (epoch != self.epoch || (enabled != (self.enabled != 0))),
    ))]
    pub fn stale(&self, epoch: i32, enabled: bool) -> bool {
        epoch != self.epoch || enabled != (self.enabled != 0)
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(changed =>
        requires
            self.kind <= HELD_KIND_OTHER,
        ensures
            final(self).kind <= HELD_KIND_OTHER,
            new_val.len() == 0 ==> final(self).kind == HELD_KIND_NONE,
            final(self).grace_ms == old(self).grace_ms,
    ))]
    fn apply_set(&mut self, cur_name: &[u8], new_val: &[u8]) -> bool {
        let cls = classify_held(new_val);
        let changed = cls.kind != self.kind || !bytes_eq(new_val, cur_name);
        self.kind = cls.kind;
        self.oid = cls.oid;
        changed
    }

    /// Release any held, pending, or carried image. Returns `true` when something was held.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(was =>
        ensures
            was <==> (old(self).kind != HELD_KIND_NONE),
            final(self).kind == HELD_KIND_NONE,
            final(self).oid == 0,
            final(self).carried == 0,
            final(self).pending == 0,
            old(self).carried != 0 ==> final(self).epoch == -1,
    ))]
    pub fn release(&mut self) -> bool {
        let was = self.active();
        if self.carried != 0 {
            self.epoch = -1;
        }
        self.carried = 0;
        self.pending = 0;
        self.kind = HELD_KIND_NONE;
        self.oid = 0;
        was
    }

    /// Player pressed a `held.pick` element: show `image` now, pending confirmation.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(changed =>
        requires
            self.kind <= HELD_KIND_OTHER,
        ensures
            final(self).kind <= HELD_KIND_OTHER,
            final(self).carried == 0,
            final(self).pending == (if final(self).kind != HELD_KIND_NONE { 1u8 } else { 0u8 }),
            final(self).pick_at == now_ms,
            final(self).confirm_ms == confirm_ms as i64,
            final(self).pick_stamp == stamp,
            final(self).drawn == drawn,
            final(self).drawn_at == now_ms,
    ))]
    pub fn pick(
        &mut self,
        cur_name: &[u8],
        image: &[u8],
        now_ms: i64,
        confirm_ms: i32,
        stamp: i32,
        drawn: i64,
    ) -> bool {
        let changed = self.apply_set(cur_name, image);
        self.carried = 0;
        self.pending = if self.active() { 1 } else { 0 };
        self.pick_at = now_ms;
        self.confirm_ms = confirm_ms as i64;
        self.pick_stamp = stamp;
        self.drawn = drawn;
        self.drawn_at = now_ms;
        changed
    }

    /// Drag gesture started: carry `image` at full strength until `release`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(changed =>
        requires
            self.kind <= HELD_KIND_OTHER,
        ensures
            final(self).kind <= HELD_KIND_OTHER,
            final(self).pending == 0,
            final(self).carried == (if final(self).kind != HELD_KIND_NONE { 1u8 } else { 0u8 }),
    ))]
    pub fn carry(&mut self, cur_name: &[u8], image: &[u8]) -> bool {
        let changed = self.apply_set(cur_name, image);
        self.pending = 0;
        self.carried = if self.active() { 1 } else { 0 };
        changed
    }

    /// One frame update matching `HeldImageModel.Update`.
    /// When `has_value` is true, `value` is the policy value; otherwise `value` is ignored.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(changed =>
        requires
            self.kind <= HELD_KIND_OTHER,
        ensures
            final(self).kind <= HELD_KIND_OTHER,
            (old(self).carried != 0 && enabled) ==> !changed,
            (old(self).carried != 0 && !enabled) ==> (changed && final(self).kind == HELD_KIND_NONE && final(self).carried == 0),
    ))]
    pub fn update(
        &mut self,
        epoch: i32,
        enabled: bool,
        has_value: bool,
        cur_name: &[u8],
        value: &[u8],
        drawn: i64,
        counting: bool,
        now_ms: i64,
        stamp: i32,
    ) -> bool {
        if self.carried != 0 {
            if enabled {
                return false;
            }
            let _ = self.release();
            return true;
        }
        if has_value {
            self.epoch = epoch;
            if self.pending != 0 && enabled && self.enabled != 0 && stamp == self.pick_stamp {
                return false;
            }
            self.enabled = if enabled { 1 } else { 0 };
            self.pending = 0;
            let effective: &[u8] = if enabled { value } else { b"" };
            let changed = self.apply_set(cur_name, effective);
            self.drawn = drawn;
            self.drawn_at = now_ms;
            return changed;
        }
        if self.pending != 0 && (now_ms as i128) - (self.pick_at as i128) >= (self.confirm_ms as i128) {
            self.pending = 0;
            self.kind = HELD_KIND_NONE;
            self.oid = 0;
            return true;
        }
        if !self.active() || !counting {
            return false;
        }
        if drawn != self.drawn {
            self.drawn = drawn;
            self.drawn_at = now_ms;
            return false;
        }
        if self.pending == 0
            || self.grace_ms <= 0
            || (now_ms as i128) - (self.drawn_at as i128) < (self.grace_ms as i128)
        {
            return false;
        }
        self.pending = 0;
        self.kind = HELD_KIND_NONE;
        self.oid = 0;
        true
    }
}

// ---------------------------------------------------------------------------
// HeldPicks core
// ---------------------------------------------------------------------------

/// Validate a trimmed pick key (`1..=96` UTF-8 bytes).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (key.len() > 0 && key.len() <= MAX_PICK_KEY_BYTES),
))]
pub fn pick_key_ok(key: &[u8]) -> bool {
    key.len() > 0 && key.len() <= MAX_PICK_KEY_BYTES
}

/// Check whether inserting `key` into a table of `count` keys exceeds capacity.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (count >= MAX_PICK_KEYS && !exists),
))]
pub fn pick_is_full(count: usize, exists: bool) -> bool {
    count >= MAX_PICK_KEYS && !exists
}

/// In-memory policy index for `held.pick.<key>=<image>` lines.
#[derive(Clone, Debug, Default)]
pub struct HeldPickStore {
    entries: Vec<(String, String)>,
}

impl HeldPickStore {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        Self { entries: Vec::new() }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn count(&self) -> usize {
        self.entries.len()
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn reset(&mut self) {
        self.entries.clear();
    }

    /// Set or remove (`value.is_empty()`) a pick key. Trims `key` before validation.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn set(&mut self, raw_key: &str, value: &str) -> u8 {
        let key = raw_key.trim();
        if !pick_key_ok(key.as_bytes()) {
            return PICK_SET_BAD_KEY;
        }
        let pos = self
            .entries
            .iter()
            .position(|(k, _)| eq_ascii_ci(k.as_bytes(), key.as_bytes()));
        if !value.is_empty() && pick_is_full(self.entries.len(), pos.is_some()) {
            return PICK_SET_FULL;
        }
        if value.is_empty() {
            if let Some(i) = pos {
                self.entries.swap_remove(i);
            }
        } else if let Some(i) = pos {
            self.entries[i].1.clear();
            self.entries[i].1.push_str(value);
        } else {
            self.entries.push((String::from(key), String::from(value)));
        }
        PICK_SET_OK
    }

    /// Drop every entry whose full policy key (`family + key`) starts with `prefix` (ASCII CI).
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn release(&mut self, family: &str, prefix: &str) {
        let fb = family.as_bytes();
        let pb = prefix.as_bytes();
        self.entries.retain(|(k, _)| {
            let kb = k.as_bytes();
            if pb.is_empty() {
                return false;
            }
            if pb.len() <= fb.len() {
                !starts_with_ascii_ci(fb, pb)
            } else {
                !(starts_with_ascii_ci(fb, &pb[..fb.len()])
                    && starts_with_ascii_ci(kb, &pb[fb.len()..]))
            }
        });
    }

    /// Find the image for element `id`: exact match (ASCII CI), else longest `prefix*` (len > 1).
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn find(&self, id: &str) -> Option<&str> {
        let ib = id.as_bytes();
        if ib.is_empty() {
            return None;
        }
        for (k, v) in &self.entries {
            if eq_ascii_ci(k.as_bytes(), ib) {
                return Some(v.as_str());
            }
        }
        let mut best_len: usize = 0;
        let mut best_val: Option<&str> = None;
        for (k, v) in &self.entries {
            let kb = k.as_bytes();
            if kb.len() > 1 && kb[kb.len() - 1] == b'*' {
                let pfx = &kb[..kb.len() - 1];
                if pfx.len() > best_len && starts_with_ascii_ci(ib, pfx) {
                    best_len = pfx.len();
                    best_val = Some(v.as_str());
                }
            }
        }
        best_val
    }
}

// ---------------------------------------------------------------------------
// NuiItemIcons pure cores (Verus-verified)
// ---------------------------------------------------------------------------

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        digits <= 8,
    ensures
        r.is_some() ==> (p + digits <= text.len()),
))]
fn parse_hex_field(text: &[u8], p: usize, digits: usize) -> Option<u32> {
    if p > text.len() || text.len() - p < digits {
        return None;
    }
    let mut val: u32 = 0;
    let mut i: usize = 0;
    while i < digits {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= digits,
                digits <= 8,
                p + digits <= text.len(),
            ]);
            verus_builtin::decreases(digits - i);
        });
        let d = hex_nibble(text[p + i]);
        if d < 0 {
            return None;
        }
        val = (val << 4) | (d as u32);
        i += 1;
    }
    Some(val)
}

/// Parse `"@look:<base:4><gender:2><vfx:2><19*models:4><6*colors:2>[114*part_colors:2]"`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok ==> (text.len() == 102 || text.len() == 330),
))]
pub fn parse_look(text: &[u8], out: &mut LookData) -> bool {
    if !starts_with_bytes(text, b"@look:") {
        return false;
    }
    let n = text.len();
    if n != 102 && n != 330 {
        return false;
    }
    let Some(base_item) = parse_hex_field(text, 6, 4) else {
        return false;
    };
    let Some(gender) = parse_hex_field(text, 10, 2) else {
        return false;
    };
    let Some(vfx) = parse_hex_field(text, 12, 2) else {
        return false;
    };
    out.base_item = base_item;
    out.gender = gender as u8;
    out.visual_effect = vfx as u8;

    let mut p: usize = 14;
    let mut i: usize = 0;
    while i < LOOK_MODELS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= LOOK_MODELS,
                p == 14 + i * 4,
                n == text.len(),
                n == 102 || n == 330,
            ]);
            verus_builtin::decreases(LOOK_MODELS - i);
        });
        let Some(v) = parse_hex_field(text, p, 4) else {
            return false;
        };
        out.models[i] = v as u16;
        p += 4;
        i += 1;
    }

    let mut c: usize = 0;
    while c < LOOK_COLORS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= c <= LOOK_COLORS,
                p == 90 + c * 2,
                n == text.len(),
                n == 102 || n == 330,
            ]);
            verus_builtin::decreases(LOOK_COLORS - c);
        });
        let Some(v) = parse_hex_field(text, p, 2) else {
            return false;
        };
        out.colors[c] = v as u8;
        p += 2;
        c += 1;
    }

    let has_parts = n == 330;
    let mut k: usize = 0;
    while k < LOOK_PART_COLORS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= k <= LOOK_PART_COLORS,
                p == 102 + (if has_parts { k * 2 } else { 0 }),
                n == text.len(),
                has_parts ==> n == 330,
            ]);
            verus_builtin::decreases(LOOK_PART_COLORS - k);
        });
        if has_parts {
            let Some(v) = parse_hex_field(text, p, 2) else {
                return false;
            };
            out.part_colors[k] = v as u8;
            p += 2;
        } else {
            out.part_colors[k] = 0xFF;
        }
        k += 1;
    }
    p == n
}

/// Normalize a `DefaultIcon` cell into a lowercase resref (`1..=16` of `[a-z0-9_]`) into `out`.
/// Returns `0` if invalid/blank, else the written length.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(len =>
    requires
        out.len() >= ITEM_REF_LEN,
    ensures
        len <= ITEM_REF_LEN,
))]
pub fn parse_stand_in(cell: &[u8], out: &mut [u8]) -> usize {
    let n = cell.len();
    let mut lo: usize = 0;
    while lo < n && (cell[lo] == b' ' || cell[lo] == b'\t' || cell[lo] == b'\r' || cell[lo] == b'\n') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= lo <= n,
                n == cell.len(),
            ]);
            verus_builtin::decreases(n - lo);
        });
        lo += 1;
    }
    let mut hi: usize = n;
    while hi > lo && (cell[hi - 1] == b' ' || cell[hi - 1] == b'\t' || cell[hi - 1] == b'\r' || cell[hi - 1] == b'\n') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                lo <= hi <= n,
                n == cell.len(),
            ]);
            verus_builtin::decreases(hi - lo);
        });
        hi -= 1;
    }
    let len = hi - lo;
    if len == 0 || len > ITEM_REF_LEN {
        return 0;
    }
    let mut i: usize = 0;
    while i < len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= len,
                len <= ITEM_REF_LEN,
                lo + len <= cell.len(),
                out.len() >= ITEM_REF_LEN,
            ]);
            verus_builtin::decreases(len - i);
        });
        let b = ascii_lower(cell[lo + i]);
        if !((b >= b'a' && b <= b'z') || (b >= b'0' && b <= b'9') || b == b'_') {
            return 0;
        }
        out[i] = b;
        i += 1;
    }
    len
}

/// Straight-alpha source-over blend of `src` onto `dst` (RGBA, R low byte), matching `NuiItemIcons.Blend`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        src.len() >= n,
        dst.len() >= n,
    ensures
        final(dst).len() == old(dst).len(),
))]
pub fn blend_over(src: &[u32], dst: &mut [u32], n: usize) {
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= n,
                src.len() >= n,
                dst.len() == old(dst).len(),
                dst.len() >= n,
            ]);
            verus_builtin::decreases(n - i);
        });
        let s = src[i];
        let sa = s / 0x0100_0000u32;
        if sa != 0 {
            let d = dst[i];
            let da = d / 0x0100_0000u32;
            if sa == 255 || da == 0 {
                dst[i] = s;
            } else {
                let inv_sa = 255 - sa;
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_mul_u32_255(da, inv_sa);
                }
                let keep = (da * inv_sa) / 255;
                let oa = sa + keep;
                let rs = s % 256;
                let gs = (s / 256) % 256;
                let bs = (s / 65536) % 256;
                let rd = d % 256;
                let gd = (d / 256) % 256;
                let bd = (d / 65536) % 256;
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_mul_u32_255(rs, sa);
                    lemma_mul_u32_255(rd, keep);
                    lemma_mul_u32_255(gs, sa);
                    lemma_mul_u32_255(gd, keep);
                    lemma_mul_u32_255(bs, sa);
                    lemma_mul_u32_255(bd, keep);
                }
                let r = (rs * sa + rd * keep) / oa;
                let g = (gs * sa + gd * keep) / oa;
                let b = (bs * sa + bd * keep) / oa;
                dst[i] = (oa << 24) | r | (g << 8) | (b << 16);
            }
        }
        i += 1;
    }
}

/// Emit cropped bottom-up 32-bit BGRA TGA from bottom-up RGBA `canvas` (`w` x `h`),
/// keeping columns `0..cw` of the last `ch` rows (`(h - ch)..h`). Returns bytes written (`0` on invalid bounds).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(written =>
    ensures
        written <= old(out).len(),
))]
pub fn emit_tga_cropped(
    canvas: &[u32],
    w: usize,
    h: usize,
    cw: usize,
    ch: usize,
    out: &mut [u8],
) -> usize {
    if cw == 0 || ch == 0 || cw > w || ch > h || cw > 0xFFFF || ch > 0xFFFF {
        return 0;
    }
    if out.len() < TGA_HEADER_BYTES {
        return 0;
    }

    let mut hdr_i: usize = 0;
    while hdr_i < TGA_HEADER_BYTES {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= hdr_i <= TGA_HEADER_BYTES,
                out.len() == old(out).len(),
                out.len() >= TGA_HEADER_BYTES,
            ]);
            verus_builtin::decreases(TGA_HEADER_BYTES - hdr_i);
        });
        out[hdr_i] = 0;
        hdr_i += 1;
    }
    out[2] = 2;
    out[12] = (cw & 0xFF) as u8;
    out[13] = ((cw >> 8) & 0xFF) as u8;
    out[14] = (ch & 0xFF) as u8;
    out[15] = ((ch >> 8) & 0xFF) as u8;
    out[16] = 32;
    out[17] = 8;

    let mut o: usize = TGA_HEADER_BYTES;
    let y_start = h - ch;
    let mut row_base: usize = 0;
    let mut y: usize = 0;
    while y < h {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= y <= h,
                cw <= w,
                out.len() == old(out).len(),
                o <= out.len(),
                row_base <= canvas.len(),
            ]);
            verus_builtin::decreases(h - y);
        });
        if canvas.len() - row_base < w {
            return 0;
        }
        if y >= y_start {
            let mut x: usize = 0;
            while x < cw {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        0 <= x <= cw,
                        cw <= w,
                        row_base + w <= canvas.len(),
                        out.len() == old(out).len(),
                        o <= out.len(),
                    ]);
                    verus_builtin::decreases(cw - x);
                });
                if out.len() - o < 4 {
                    return 0;
                }
                let p = canvas[row_base + x];
                out[o] = ((p >> 16) & 0xFF) as u8;
                out[o + 1] = ((p >> 8) & 0xFF) as u8;
                out[o + 2] = (p & 0xFF) as u8;
                out[o + 3] = ((p >> 24) & 0xFF) as u8;
                o += 4;
                x += 1;
            }
        }
        row_base += w;
        y += 1;
    }
    o
}

/// FNV-1a 32-bit hash over `bytes` (seeded with `2166136261`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut h: u32 = 2166136261;
    for &b in bytes {
        h = (h ^ (b as u32)).wrapping_mul(16777619);
    }
    h
}

/// Mix a TGA hash with a model view's UTF-16 `key` units (matching C# `foreach (char c in key)`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn model_ref_hash_u16(tga_hash: u32, key_utf16: &[u16]) -> u32 {
    let mut h = tga_hash;
    for &c in key_utf16 {
        h = (h ^ (c as u32)).wrapping_mul(16777619);
    }
    h
}

/// Compare two 16-byte resref slots for exact match (`NuiItemIcons.Ours`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        a.len() >= ITEM_REF_LEN,
        b.len() >= ITEM_REF_LEN,
    ensures
        r <==> (forall|k: int| 0 <= k < ITEM_REF_LEN ==> a[k] == b[k]),
))]
pub fn matches_resref_16(a: &[u8], b: &[u8]) -> bool {
    let mut i: usize = 0;
    while i < ITEM_REF_LEN {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= ITEM_REF_LEN,
                a.len() >= ITEM_REF_LEN,
                b.len() >= ITEM_REF_LEN,
                forall|k: int| 0 <= k < i as int ==> a[k] == b[k],
            ]);
            verus_builtin::decreases(ITEM_REF_LEN - i);
        });
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Safe PLT palette lookup (`ImageDecode` formula: `palette[(scheme[first + layer] << 8) + index]`).
/// Returns `0` (transparent) when out of bounds.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        ((layer as usize) >= count || (first as int) + (layer as int) >= (scheme.len() as int)) ==> r == 0,
        ((layer as usize) < count
            && (first as int) + (layer as int) < (scheme.len() as int)
            && ((scheme[(first as int) + (layer as int)] as usize) >= rows
                || (scheme[(first as int) + (layer as int)] as int) * 256 + (index as int) >= (palette.len() as int)))
            ==> r == 0,
        ((layer as usize) < count
            && (first as int) + (layer as int) < (scheme.len() as int)
            && (scheme[(first as int) + (layer as int)] as usize) < rows
            && (scheme[(first as int) + (layer as int)] as int) * 256 + (index as int) < (palette.len() as int))
            ==> r == palette[(scheme[(first as int) + (layer as int)] as int) * 256 + (index as int)],
))]
pub fn plt_texel(
    palette: &[u32],
    rows: usize,
    scheme: &[u16],
    first: usize,
    count: usize,
    index: u8,
    layer: u8,
) -> u32 {
    let l = layer as usize;
    if l >= count || first > usize::MAX - l {
        return 0;
    }
    let s_idx = first + l;
    if s_idx >= scheme.len() {
        return 0;
    }
    let row = scheme[s_idx] as usize;
    if row >= rows || row > usize::MAX / 256 {
        return 0;
    }
    let base = row * 256;
    let idx = index as usize;
    if base > usize::MAX - idx {
        return 0;
    }
    let p_idx = base + idx;
    if p_idx >= palette.len() {
        return 0;
    }
    palette[p_idx]
}

/// Bulk-decode `n` PLT `(index, layer)` byte pairs from `px` (`2 * n` bytes) into `dst` (`n` RGBA texels).
/// Out-of-bounds layers, palette rows, or palette entries decode to `0` (transparent).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        px.len() >= 2 * n,
        dst.len() >= n,
    ensures
        final(dst).len() == old(dst).len(),
))]
pub fn decode_plt_layer(
    palette: &[u32],
    rows: usize,
    scheme: &[u16],
    first: usize,
    count: usize,
    px: &[u8],
    dst: &mut [u32],
    n: usize,
) {
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= n,
                px.len() >= 2 * n,
                dst.len() == old(dst).len(),
                dst.len() >= n,
            ]);
            verus_builtin::decreases(n - i);
        });
        let off = i * 2;
        dst[i] = plt_texel(palette, rows, scheme, first, count, px[off], px[off + 1]);
        i += 1;
    }
}

// ---------------------------------------------------------------------------
// NuiModelVfx pure cores (Verus-verified)
// ---------------------------------------------------------------------------

/// Map an engine VFX node name to its body part (`handconjure`=0, `impact`=1, `monster0..9`=2..11, else 255).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= 11 || r == VFX_ROOT_PART,
))]
pub fn part_of_node(name: &[u8]) -> u8 {
    if bytes_eq(name, b"handconjure") {
        return 0;
    }
    if bytes_eq(name, b"impact") {
        return 1;
    }
    if name.len() == 8
        && starts_with_bytes(name, b"monster")
        && name[7] >= b'0'
        && name[7] <= b'9'
    {
        return 2 + (name[7] - b'0');
    }
    VFX_ROOT_PART
}

/// True iff `value` trimmed is ASCII case-insensitive `"all"`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r ==> value.len() >= 3,
))]
pub fn is_vfx_all(value: &[u8]) -> bool {
    let n = value.len();
    let mut lo: usize = 0;
    while lo < n && (value[lo] == b' ' || value[lo] == b'\t' || value[lo] == b'\r' || value[lo] == b'\n') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([0 <= lo <= n, n == value.len()]);
            verus_builtin::decreases(n - lo);
        });
        lo += 1;
    }
    let mut hi: usize = n;
    while hi > lo
        && (value[hi - 1] == b' '
            || value[hi - 1] == b'\t'
            || value[hi - 1] == b'\r'
            || value[hi - 1] == b'\n')
    {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([lo <= hi <= n, n == value.len()]);
            verus_builtin::decreases(hi - lo);
        });
        hi -= 1;
    }
    if hi - lo != 3 {
        return false;
    }
    ascii_lower(value[lo]) == b'a'
        && ascii_lower(value[lo + 1]) == b'l'
        && ascii_lower(value[lo + 2]) == b'l'
}

/// Decide how the doll's `worn[..worn_count]` transitions to `seen[..seen_count]`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(step =>
    requires
        worn_count <= worn.len(),
        seen_count <= seen.len(),
    ensures
        step == VFX_STEP_NONE || step == VFX_STEP_APPEND || step == VFX_STEP_REWEAR,
        (seen_count < worn_count) ==> step == VFX_STEP_REWEAR,
        (step == VFX_STEP_NONE) ==> seen_count == worn_count,
        (step == VFX_STEP_APPEND) ==> seen_count > worn_count,
))]
pub fn plan_vfx(worn: &[VfxRow], worn_count: usize, seen: &[VfxRow], seen_count: usize) -> u8 {
    if seen_count < worn_count {
        return VFX_STEP_REWEAR;
    }
    let mut i: usize = 0;
    while i < worn_count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= worn_count,
                worn_count <= worn.len(),
                worn_count <= seen_count,
                seen_count <= seen.len(),
            ]);
            verus_builtin::decreases(worn_count - i);
        });
        if seen[i].row != worn[i].row
            || seen[i].part != worn[i].part
            || seen[i].transform != worn[i].transform
        {
            return VFX_STEP_REWEAR;
        }
        i += 1;
    }
    if seen_count == worn_count {
        VFX_STEP_NONE
    } else {
        VFX_STEP_APPEND
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> (r.unwrap() <= 65535 && bytes.len() > 0),
))]
fn parse_u16_dec_trimmed(bytes: &[u8]) -> Option<u32> {
    let n = bytes.len();
    let mut lo: usize = 0;
    while lo < n && (bytes[lo] == b' ' || bytes[lo] == b'\t' || bytes[lo] == b'\r' || bytes[lo] == b'\n') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([0 <= lo <= n, n == bytes.len()]);
            verus_builtin::decreases(n - lo);
        });
        lo += 1;
    }
    let mut hi: usize = n;
    while hi > lo
        && (bytes[hi - 1] == b' '
            || bytes[hi - 1] == b'\t'
            || bytes[hi - 1] == b'\r'
            || bytes[hi - 1] == b'\n')
    {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([lo <= hi <= n, n == bytes.len()]);
            verus_builtin::decreases(hi - lo);
        });
        hi -= 1;
    }
    if lo == hi {
        return None;
    }
    let mut val: u32 = 0;
    let mut i: usize = lo;
    while i < hi {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                lo <= i <= hi,
                hi <= bytes.len(),
                val <= 65535,
            ]);
            verus_builtin::decreases(hi - i);
        });
        let c = bytes[i];
        if c < b'0' || c > b'9' {
            return None;
        }
        let d = (c - b'0') as u32;
        if val > 6553 || (val == 6553 && d > 5) {
            return None;
        }
        val = val * 10 + d;
        i += 1;
    }
    Some(val)
}

/// Parse one `row[:part]` token (matching `NuiModelVfx.One`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> token.len() > 0,
        (r.is_some() && (forall|k: int| 0 <= k < token.len() ==> token[k] != b':')) ==> r.unwrap().1 == 0,
        (exists|a: int, b: int| 0 <= a < b < token.len() && token[a] == b':' && token[b] == b':') ==> r.is_none(),
))]
pub fn parse_vfx_one(token: &[u8]) -> Option<(u16, u8)> {
    let n = token.len();
    let mut colon: usize = n;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= n,
                n == token.len(),
                colon <= n,
                colon == n ==> (forall|k: int| 0 <= k < i as int ==> token[k] != b':'),
                colon < n ==> (colon < i && token[colon as int] == b':'
                    && (forall|k: int| 0 <= k < i as int && k != colon as int ==> token[k] != b':')),
            ]);
            verus_builtin::decreases(n - i);
        });
        if token[i] == b':' {
            if colon < n {
                return None;
            }
            colon = i;
        }
        i += 1;
    }
    if colon == n {
        let row = parse_u16_dec_trimmed(token)?;
        Some((row as u16, 0))
    } else {
        let row = parse_u16_dec_trimmed(&token[..colon])?;
        let part = parse_u16_dec_trimmed(&token[colon + 1..])?;
        if part > 255 {
            return None;
        }
        Some((row as u16, part as u8))
    }
}

/// Parse a comma-separated `vfx` value into up to `VFX_MAX_ROWS` unique `(row, part)` entries.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(count =>
    requires
        out.len() >= VFX_MAX_ROWS,
    ensures
        count <= VFX_MAX_ROWS,
))]
pub fn parse_vfx_list(value: &[u8], out: &mut [VfxRow]) -> usize {
    let n = value.len();
    let mut count: usize = 0;
    let mut start: usize = 0;
    let mut done = false;
    while !done && count < VFX_MAX_ROWS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= n,
                n == value.len(),
                count <= VFX_MAX_ROWS,
                out.len() >= VFX_MAX_ROWS,
            ]);
            verus_builtin::decreases(if done { 0int } else { n - start + 1 });
        });
        let mut end = start;
        while end < n && value[end] != b',' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    start <= end <= n,
                    n == value.len(),
                ]);
                verus_builtin::decreases(n - end);
            });
            end += 1;
        }
        if let Some((row, part)) = parse_vfx_one(&value[start..end]) {
            let mut dup = false;
            let mut j: usize = 0;
            while j < count {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        0 <= j <= count,
                        count < VFX_MAX_ROWS,
                        out.len() >= VFX_MAX_ROWS,
                    ]);
                    verus_builtin::decreases(count - j);
                });
                if out[j].row == row && out[j].part == part {
                    dup = true;
                    break;
                }
                j += 1;
            }
            if !dup {
                out[count] = VfxRow {
                    transform: 0,
                    row,
                    part,
                    _pad: [0; 5],
                };
                count += 1;
            }
        }
        if end < n {
            start = end + 1;
        } else {
            done = true;
        }
    }
    count
}

/// Find the first problem token in a `vfx` value, matching `NuiModelVfx.Problem`.
/// Returns `Some((part, why))` when invalid, or `None` when every token is accepted.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn vfx_problem(value: &str, table_rows: i32) -> Option<(String, String)> {
    if is_vfx_all(value.as_bytes()) {
        return None;
    }
    let mut seen: Vec<(u16, u8)> = Vec::new();
    for raw in value.split(',') {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((row, part)) = parse_vfx_one(raw.as_bytes()) else {
            return Some((
                String::from(trimmed),
                String::from("not an effect row: a row 0-65535, then ':' and a part 0-255 if wanted"),
            ));
        };
        if table_rows >= 0 && (row as i32) >= table_rows {
            return Some((
                String::from(trimmed),
                format!("past the {table_rows} rows of the client's visualeffects.2da"),
            ));
        }
        if !seen.contains(&(row, part)) {
            seen.push((row, part));
            if seen.len() > VFX_MAX_ROWS {
                return Some((
                    String::from(trimmed),
                    format!("more than {VFX_MAX_ROWS} effects; the rest are not worn"),
                ));
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// TilesetGuard pure cores (Verus-verified)
// ---------------------------------------------------------------------------

/// True when `CNWTileSet::GetTileData` should fall back to tile 0 to avoid a NULL crash.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (tile_count > 0 && id != 0),
))]
pub fn should_substitute_tile0(tile_count: i32, id: i32) -> bool {
    tile_count > 0 && id != 0
}

impl TilesetMismatchStats {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn first(tile_count: i32, first_id: i32) -> Self {
        Self {
            tile_count,
            min_bad_id: first_id,
            max_bad_id: first_id,
            hits: 1,
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            self.min_bad_id <= self.max_bad_id,
            self.hits >= 1,
        ensures
            final(self).min_bad_id <= final(self).max_bad_id,
            final(self).min_bad_id <= id,
            final(self).max_bad_id >= id,
            old(self).hits < i32::MAX ==> final(self).hits == old(self).hits + 1,
    ))]
    pub fn record(&mut self, id: i32) {
        if id < self.min_bad_id {
            self.min_bad_id = id;
        }
        if id > self.max_bad_id {
            self.max_bad_id = id;
        }
        if self.hits < i32::MAX {
            self.hits += 1;
        }
    }
}

/// Copy up to 16 NUL-terminated ASCII bytes into `out`, lowercasing `A..=Z`. Returns written length.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(len =>
    requires
        out.len() >= ITEM_REF_LEN,
    ensures
        len <= ITEM_REF_LEN,
        len <= raw.len(),
))]
pub fn normalize_resref_ascii(raw: &[u8], out: &mut [u8]) -> usize {
    let lim = if raw.len() < ITEM_REF_LEN { raw.len() } else { ITEM_REF_LEN };
    let mut i: usize = 0;
    while i < lim {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= lim,
                lim <= ITEM_REF_LEN,
                lim <= raw.len(),
                out.len() >= ITEM_REF_LEN,
            ]);
            verus_builtin::decreases(lim - i);
        });
        let b = raw[i];
        if b == 0 {
            return i;
        }
        out[i] = ascii_lower(b);
        i += 1;
    }
    lim
}

/// True iff `s` is 40 lowercase hex digits (NWSync SHA-1 manifest key).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r ==> s.len() == 40,
))]
pub fn is_nwsync_sha1_hex(s: &[u8]) -> bool {
    if s.len() != 40 {
        return false;
    }
    let mut i: usize = 0;
    while i < 40 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([0 <= i <= 40, s.len() == 40]);
            verus_builtin::decreases(40 - i);
        });
        let c = s[i];
        if !((c >= b'0' && c <= b'9') || (c >= b'a' && c <= b'f')) {
            return false;
        }
        i += 1;
    }
    true
}

/// Human-readable formatting of the winning `.set` KeyTable name, matching `TilesetGuardService.FormatWinningSource`.
/// `culprits_tsv` is the raw TSV returned by `WorkshopFindTilesetCulprits`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn format_winning_source(raw_key_table: &str, culprits_tsv: &str, tileset: &str) -> String {
    let trimmed = raw_key_table.trim();
    if trimmed.is_empty() {
        return String::from("unknown");
    }
    let no_colon = trimmed.trim_end_matches(':');
    if starts_with_ascii_ci(no_colon.as_bytes(), b"CXWS_") {
        let ws_id = &no_colon[5..];
        let want_uid = format!("ws:{ws_id}");
        for line in culprits_tsv.lines() {
            let line = line.trim_end_matches('\r');
            let mut cols = line.split('\t');
            let _kind = cols.next();
            let _badge = cols.next();
            let Some(uid) = cols.next() else {
                continue;
            };
            let Some(title) = cols.next() else {
                continue;
            };
            let Some(_detail) = cols.next() else {
                continue;
            };
            if eq_ascii_ci(uid.as_bytes(), want_uid.as_bytes()) {
                return format!("Steam Workshop #{ws_id} ({title})");
            }
        }
        return format!("Steam Workshop #{ws_id}");
    }
    if starts_with_ascii_ci(no_colon.as_bytes(), b"CXAR_") {
        let stem = trimmed.split_once(':').map(|(_, s)| s).unwrap_or("");
        if !stem.is_empty() {
            for line in culprits_tsv.lines() {
                let line = line.trim_end_matches('\r');
                let mut cols = line.split('\t');
                let Some(kind) = cols.next() else {
                    continue;
                };
                let Some(badge) = cols.next() else {
                    continue;
                };
                let Some(_uid) = cols.next() else {
                    continue;
                };
                let Some(title) = cols.next() else {
                    continue;
                };
                if !eq_ascii_ci(kind.as_bytes(), b"SET") {
                    continue;
                }
                let title_stem = title.rsplit_once('.').map(|(s, _)| s).unwrap_or(title);
                if eq_ascii_ci(title_stem.as_bytes(), stem.as_bytes()) {
                    if eq_ascii_ci(badge.as_bytes(), b"PATCH") {
                        return format!("userpatch.ini ({title})");
                    }
                    return format!("Mod archive ({title})");
                }
            }
            return format!("Mod archive ({stem})");
        }
    }
    if starts_with_ascii_ci(trimmed.as_bytes(), b"PATCH:") {
        return format!("userpatch.ini ({})", &trimmed[6..]);
    }
    if eq_ascii_ci(no_colon.as_bytes(), b"OVERRIDE") {
        return format!("Local override/ ({tileset}.set)");
    }
    if eq_ascii_ci(no_colon.as_bytes(), b"DEVELOPMENT") {
        return format!("Local development/ ({tileset}.set)");
    }
    if starts_with_ascii_ci(trimmed.as_bytes(), b"HAK:") {
        return format!("Module HAK ({})", &trimmed[4..]);
    }
    if starts_with_ascii_ci(trimmed.as_bytes(), b"HD0INSTALL:") {
        return format!("Stock game data ({})", &trimmed[11..]);
    }
    if is_nwsync_sha1_hex(no_colon.as_bytes()) {
        return format!("Server NWSync manifest ({}...)", &no_colon[..10]);
    }
    String::from(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_classify_and_state_machine() {
        assert_eq!(classify_held(b""), HeldClass { kind: HELD_KIND_NONE, _pad: [0; 3], oid: 0 });
        assert_eq!(
            classify_held(b"@item:7F00a1ff2"),
            HeldClass { kind: HELD_KIND_ITEM, _pad: [0; 3], oid: 0x7f00a1ff }
        );
        assert_eq!(classify_held(b"@item:zz").kind, HELD_KIND_OTHER);
        assert_eq!(classify_held(b"@look:0010").kind, HELD_KIND_LOOK);
        assert_eq!(classify_held(b"@model:doll").kind, HELD_KIND_MODEL);
        assert_eq!(classify_held(b"@model:").kind, HELD_KIND_OTHER);
        assert_eq!(classify_held(b"iit_belt").kind, HELD_KIND_RESREF);
        assert_eq!(classify_held(b"has space").kind, HELD_KIND_OTHER);
        assert_eq!(classify_held(b"abcdefghijklmnopq").kind, HELD_KIND_OTHER);

        let mut st = HeldModelState::new();
        assert!(st.stale(0, true));
        assert!(!st.active());
        assert!(st.update(1, true, true, b"", b"iit_belt", 10, true, 1000, 0));
        assert_eq!(st.kind, HELD_KIND_RESREF);
        assert!(!st.stale(1, true));
        assert!(st.stale(2, true));
        assert!(st.stale(1, false));
        // Server hold outlives quiet NUI
        assert!(!st.update(1, true, false, b"iit_belt", b"", 10, true, 61_400, 0));
        assert!(st.active());

        // Pick drops on grace expiry
        let mut pk = HeldModelState::new();
        assert!(pk.pick(b"", b"iit_belt", 1000, 60_000, 5, 10));
        assert_eq!(pk.pending, 1);
        // Same stamp policy update does not clear pending
        assert!(!pk.update(2, true, true, b"iit_belt", b"", 10, true, 1100, 5));
        assert_eq!(pk.pending, 1);
        // Inside grace
        assert!(!pk.update(2, true, false, b"iit_belt", b"", 10, true, 1499, 5));
        // Past grace
        assert!(pk.update(2, true, false, b"iit_belt", b"", 10, true, 1500, 5));
        assert!(!pk.active());
        assert_eq!(pk.pending, 0);

        // Carry ignores policy updates while enabled, drops on disabled
        let mut cr = HeldModelState::new();
        assert!(cr.carry(b"", b"iit_belt"));
        assert_eq!(cr.carried, 1);
        assert!(!cr.update(3, true, true, b"iit_belt", b"", 10, true, 2000, 0));
        assert!(cr.active());
        assert!(cr.update(3, false, true, b"iit_belt", b"", 10, true, 2010, 0));
        assert!(!cr.active());
        assert_eq!(cr.epoch, -1);
    }

    #[test]
    fn held_picks_exact_longest_prefix_and_release() {
        let mut store = HeldPickStore::new();
        assert_eq!(store.set("  ", "img"), PICK_SET_BAD_KEY);
        assert_eq!(store.set("slot_*", "wild1"), PICK_SET_OK);
        assert_eq!(store.set("slot_eq_*", "wild2"), PICK_SET_OK);
        assert_eq!(store.set("slot_eq_0", "exact"), PICK_SET_OK);
        assert_eq!(store.count(), 3);
        assert_eq!(store.find("SLOT_EQ_0"), Some("exact"));
        assert_eq!(store.find("slot_eq_1"), Some("wild2"));
        assert_eq!(store.find("slot_bag"), Some("wild1"));
        assert_eq!(store.find("other"), None);
        assert_eq!(store.find(""), None);

        store.release("held.pick.", "held.pick.slot_eq_");
        assert_eq!(store.count(), 1);
        assert_eq!(store.find("slot_eq_0"), Some("wild1"));

        assert_eq!(store.set("slot_*", ""), PICK_SET_OK);
        assert_eq!(store.count(), 0);
    }

    #[test]
    fn item_icons_look_standin_blend_tga_and_plt() {
        let mut s = String::from("@look:00104d00");
        s.push_str("000300000000000000000000000a00070002");
        for _ in 0..9 {
            s.push_str("0000");
        }
        s.push_str("0012");
        s.push_str("0102030405ff");
        let mut look = LookData::default();
        assert!(parse_look(s.as_bytes(), &mut look));
        assert_eq!(look.base_item, 16);
        assert_eq!(look.gender, b'M');
        assert_eq!(look.models[6], 10);
        assert_eq!(look.models[7], 7);
        assert_eq!(look.models[18], 0x12);
        assert_eq!(look.colors, [1, 2, 3, 4, 5, 0xFF]);
        assert_eq!(look.part_colors[0], 0xFF);
        assert_eq!(look.part_colors[113], 0xFF);

        // With per-part colors
        let mut s2 = s.clone();
        for i in 0..114 {
            s2.push_str(if i == 42 { "2a" } else { "ff" });
        }
        assert!(parse_look(s2.as_bytes(), &mut look));
        assert_eq!(look.part_colors[42], 0x2a);
        assert_eq!(look.part_colors[41], 0xff);
        // Trailing nibble rejected
        s.push('f');
        assert!(!parse_look(s.as_bytes(), &mut look));

        let mut buf = [0u8; ITEM_REF_LEN];
        assert_eq!(parse_stand_in(b" ICloak_M_001 ", &mut buf), 12);
        assert_eq!(&buf[..12], b"icloak_m_001");
        assert_eq!(parse_stand_in(b"****", &mut buf), 0);
        assert_eq!(parse_stand_in(b"too_long_resref_17", &mut buf), 0);

        let src = [0x8000ff00u32, 0x80123456, 0];
        let mut dst = [0xff0000ffu32, 0, 0xff0000ff];
        blend_over(&src, &mut dst, 3);
        assert_eq!(dst[0] >> 24, 255);
        assert!((121..135).contains(&(dst[0] & 255)));
        assert!((121..135).contains(&((dst[0] >> 8) & 255)));
        assert_eq!(dst[1], 0x80123456);
        assert_eq!(dst[2], 0xff0000ff);

        let canvas = [0xff000001u32, 0xff000002, 0xff000003, 0xff000004];
        let mut tga = [0u8; TGA_HEADER_BYTES + 4];
        assert_eq!(emit_tga_cropped(&canvas, 2, 2, 1, 1, &mut tga), TGA_HEADER_BYTES + 4);
        assert_eq!(tga[2], 2);
        assert_eq!(tga[12], 1);
        assert_eq!(tga[14], 1);
        assert_eq!(tga[16], 32);
        assert_eq!(tga[17], 8);
        assert_eq!(tga[TGA_HEADER_BYTES + 2], 3);
        assert_eq!(tga[TGA_HEADER_BYTES + 3], 255);

        let mut pal = alloc::vec![0u32; 4 * 256];
        pal[2 * 256 + 7] = 0xff332211;
        let scheme = [0u16, 2, 99];
        assert_eq!(plt_texel(&pal, 4, &scheme, 0, 3, 7, 1), 0xff332211);
        assert_eq!(plt_texel(&pal, 4, &scheme, 0, 3, 7, 2), 0);
        assert_eq!(plt_texel(&pal, 4, &scheme, 0, 3, 7, 3), 0);

        let px = [7u8, 1, 7, 2, 7, 3];
        let mut layer_dst = [0xDEAD_BEEFu32; 3];
        decode_plt_layer(&pal, 4, &scheme, 0, 3, &px, &mut layer_dst, 3);
        assert_eq!(layer_dst, [0xff332211, 0, 0]);
    }

    #[test]
    fn vfx_parse_plan_and_problem() {
        assert!(is_vfx_all(b"  All "));
        assert!(!is_vfx_all(b"all,147"));
        assert_eq!(part_of_node(b"handconjure"), 0);
        assert_eq!(part_of_node(b"impact"), 1);
        assert_eq!(part_of_node(b"monster0"), 2);
        assert_eq!(part_of_node(b"monster9"), 11);
        assert_eq!(part_of_node(b"monster10"), 255);
        assert_eq!(part_of_node(b"root"), 255);

        let mut rows = [VfxRow::default(); VFX_MAX_ROWS];
        let n = parse_vfx_list(b"147:1, 147:5,147:1, 9:300, 9:x, 12:2:3, 7:255", &mut rows);
        assert_eq!(n, 3);
        assert_eq!((rows[0].row, rows[0].part), (147, 1));
        assert_eq!((rows[1].row, rows[1].part), (147, 5));
        assert_eq!((rows[2].row, rows[2].part), (7, 255));

        let a = VfxRow { transform: 0, row: 147, part: 0, _pad: [0; 5] };
        let b = VfxRow { transform: 0, row: 408, part: 1, _pad: [0; 5] };
        let a7 = VfxRow { transform: 7, row: 147, part: 0, _pad: [0; 5] };
        assert_eq!(plan_vfx(&[a, b], 2, &[a, b], 2), VFX_STEP_NONE);
        assert_eq!(plan_vfx(&[a], 1, &[a, b], 2), VFX_STEP_APPEND);
        assert_eq!(plan_vfx(&[a], 1, &[a7], 1), VFX_STEP_REWEAR);

        assert_eq!(vfx_problem("147,abc", -1).unwrap().0, "abc");
        assert_eq!(vfx_problem("147, 700", 612).unwrap().0, "700");
        assert!(vfx_problem("147,611", 612).is_none());
        assert!(vfx_problem("all", 612).is_none());
        assert_eq!(
            vfx_problem("1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17", 612)
                .unwrap()
                .0,
            "17"
        );
    }

    #[test]
    fn tileset_guard_bounds_and_formatting() {
        assert!(should_substitute_tile0(1240, 1272));
        assert!(!should_substitute_tile0(0, 1272));
        assert!(!should_substitute_tile0(1240, 0));

        let mut st = TilesetMismatchStats::first(1240, 1272);
        st.record(1275);
        st.record(1270);
        assert_eq!(st.min_bad_id, 1270);
        assert_eq!(st.max_bad_id, 1275);
        assert_eq!(st.hits, 3);

        let mut rr = [0u8; ITEM_REF_LEN];
        assert_eq!(normalize_resref_ascii(b"TNO01\0garbage", &mut rr), 5);
        assert_eq!(&rr[..5], b"tno01");

        let tsv = "SET\tWS\tws:1335795863\tVerdant Wilderness\tprovides tno01.set\n";
        assert_eq!(
            format_winning_source("CXWS_1335795863:", tsv, "tno01"),
            "Steam Workshop #1335795863 (Verdant Wilderness)"
        );
        assert_eq!(
            format_winning_source("OVERRIDE:", tsv, "tno01"),
            "Local override/ (tno01.set)"
        );
        assert_eq!(
            format_winning_source("HAK:cep3_core", tsv, "tno01"),
            "Module HAK (cep3_core)"
        );
        assert_eq!(
            format_winning_source("3d003fd65a20dd00676181e936d5165874c5cb79", tsv, "tno01"),
            "Server NWSync manifest (3d003fd65a...)"
        );
        assert_eq!(
            format_winning_source("PATCH:ctp_tiles", tsv, "tno01"),
            "userpatch.ini (ctp_tiles)"
        );
        let patch_tsv = "SET\tPATCH\tpatch:ctp_tiles.hak\tctp_tiles.hak\tprovides tno01.set\n";
        assert_eq!(
            format_winning_source("CXAR_0123456789abcdef:ctp_tiles", patch_tsv, "tno01"),
            "userpatch.ini (ctp_tiles.hak)"
        );
    }
}
