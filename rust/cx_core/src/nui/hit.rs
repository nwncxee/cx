//! Verus-verified NUI element hit-test data types, depth stack resolution,
//! off-screen rectangle checks, and GL image-spot table
//! (`managed/Services/Nui/NuiHitTest.cs`, `NuiImageSpot.cs`, `NuiService.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Capacity in UTF-8 bytes of `NuiHit::token_bytes`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TOKEN_CAP: usize = 64;

/// Capacity in bytes of `NuiHit::image_bytes`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IMAGE_CAP: usize = 96;

/// `NK_WINDOW_HIDDEN | NK_WINDOW_CLOSED`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WIN_OUT_OF_PLAY: u32 = 0x4400;

/// Maximum watched GL image spot slots: a model view's by its doll's slot, then a still's by its place in the book
/// (`NuiImageSpot`), spare up to 64.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_SPOTS: usize = 64;

/// Nuklear window list traversal safety bound (`NuiHitTest.MaxWindows`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_WINDOWS: usize = 256;

/// NUI element id-map traversal safety bound (`NuiHitTest.MaxNodes`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_ID_NODES: usize = 100_000;

/// Nuklear window name fixed buffer size (`NK_WINDOW_MAX_NAME`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NK_WINDOW_NAME_BYTES: usize = 64;

/// Off-screen cull margin around the panel clip in pixels.
pub const CULL_MARGIN: f32 = 32.0;

/// Exact C ABI mirror of C# `CX.Services.Nui.NuiHit` (208 bytes on 64-bit).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct NuiHit {
    pub window: isize,
    pub element: isize,
    pub row: i32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub token_len: i32,
    pub image_len: i32,
    pub token_bytes: [u8; TOKEN_CAP],
    pub image_bytes: [u8; IMAGE_CAP],
}

impl Default for NuiHit {
    fn default() -> Self {
        Self::zeroed()
    }
}

impl NuiHit {
    pub const fn zeroed() -> Self {
        Self {
            window: 0,
            element: 0,
            row: 0,
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
            token_len: 0,
            image_len: 0,
            token_bytes: [0; TOKEN_CAP],
            image_bytes: [0; IMAGE_CAP],
        }
    }
}

/// Depth-priority accumulator for deepest/latest widget under the pointer within one frame.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct HitDepthState {
    pub has_pending: bool,
    pub has_published: bool,
    pub capturing: bool,
    pub cap_len: usize,
    pub depth: i32,
    pub pending_depth: i32,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExHitDepthState(HitDepthState);

#[verifier::external_type_specification]
pub struct ExSpotEntry(SpotEntry);

#[verifier::external_type_specification]
pub struct ExSpotTable(SpotTable);

} // verus!

impl HitDepthState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            has_pending: false,
            has_published: false,
            capturing: false,
            cap_len: 0,
            depth: 0,
            pending_depth: 0,
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).cap_len == 0,
            final(self).capturing == can_capture,
            final(self).has_pending == old(self).has_pending,
            final(self).has_published == old(self).has_published,
            final(self).pending_depth == old(self).pending_depth,
            old(self).depth < i32::MAX ==> final(self).depth == old(self).depth + 1,
    ))]
    pub fn begin(&mut self, can_capture: bool) {
        self.cap_len = 0;
        if self.depth < i32::MAX {
            self.depth += 1;
        }
        self.capturing = can_capture;
    }

    /// Finish a rendered candidate widget. Returns `true` if it replaces `pending` (deeper or later sibling).
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(accept =>
        ensures
            !final(self).capturing,
            old(self).depth > i32::MIN ==> final(self).depth == old(self).depth - 1,
            accept <==> (!old(self).has_pending || old(self).depth >= old(self).pending_depth),
            accept ==> (final(self).has_pending && final(self).pending_depth == old(self).depth),
            !accept ==> (final(self).has_pending == old(self).has_pending && final(self).pending_depth == old(self).pending_depth),
    ))]
    pub fn finish_record(&mut self) -> bool {
        let d = self.depth;
        if self.depth > i32::MIN {
            self.depth -= 1;
        }
        self.capturing = false;
        if self.has_pending && d < self.pending_depth {
            return false;
        }
        self.pending_depth = d;
        self.has_pending = true;
        true
    }

    /// Flip pending into published at end of frame. Returns `(changed, now_published)`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r.0 == (old(self).has_pending || old(self).has_published),
            r.1 == old(self).has_pending,
            !final(self).has_pending,
            final(self).has_published == old(self).has_pending,
            final(self).depth == 0,
    ))]
    pub fn publish(&mut self) -> (bool, bool) {
        let changed = self.has_pending || self.has_published;
        let pub_now = self.has_pending;
        self.has_published = pub_now;
        self.has_pending = false;
        self.depth = 0;
        (changed, pub_now)
    }
}

/// One watched GL texture spot tracked across Nuklear window draw commands.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct SpotEntry {
    pub tex: u32,
    pub found: bool,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Fixed-capacity watched texture spot table ([`MAX_SPOTS`]).
pub struct SpotTable {
    pub entries: [SpotEntry; MAX_SPOTS],
    pub any: bool,
}

impl SpotTable {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            entries: [SpotEntry {
                tex: 0,
                found: false,
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
            }; MAX_SPOTS],
            any: false,
        }
    }

    /// Set watched GL texture id for `slot` (`0` stops watching) and refresh `self.any`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            slot < MAX_SPOTS,
        ensures
            final(self).entries[slot as int].tex == tex,
            tex == 0 ==> !final(self).entries[slot as int].found,
            final(self).any <==> exists|k: int| 0 <= k < MAX_SPOTS && final(self).entries[k].tex != 0,
    ))]
    pub fn watch(&mut self, slot: usize, tex: u32) {
        self.entries[slot].tex = tex;
        if tex == 0 {
            self.entries[slot].found = false;
        }
        let mut any = false;
        let mut i: usize = 0;
        while i < MAX_SPOTS {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    0 <= i <= MAX_SPOTS,
                    any <==> exists|k: int| 0 <= k < i && self.entries@[k].tex != 0,
                ]);
                verus_builtin::decreases(MAX_SPOTS - i);
            });
            if self.entries[i].tex != 0 {
                any = true;
            }
            i += 1;
        }
        self.any = any;
    }

    /// Reset `found` on every entry at start of frame flush.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            forall|k: int| 0 <= k < MAX_SPOTS ==> !final(self).entries[k].found,
    ))]
    pub fn clear_found(&mut self) {
        let mut i: usize = 0;
        while i < MAX_SPOTS {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    0 <= i <= MAX_SPOTS,
                    forall|k: int| 0 <= k < i ==> !self.entries@[k].found,
                ]);
                verus_builtin::decreases(MAX_SPOTS - i);
            });
            self.entries[i].found = false;
            i += 1;
        }
    }

    /// Update any spot entries watching `tex` with the image command rectangle.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn record_image(&mut self, tex: u32, x: f32, y: f32, w: f32, h: f32) {
        if tex == 0 {
            return;
        }
        for e in &mut self.entries {
            if e.tex != 0 && e.tex == tex {
                e.found = true;
                e.x = x;
                e.y = y;
                e.w = w;
                e.h = h;
            }
        }
    }
}

impl Default for SpotTable {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

/// Resref portion length of an image-cache key (`<resref>.<type>`), stripping the trailing dot suffix when dot > 0.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= key.len(),
        r == 0 || r <= key.len(),
))]
pub fn resref_length(key: &[u8]) -> usize {
    let n = key.len();
    let mut i = n;
    while i > 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == key@.len(),
                0 <= i <= n,
            ]);
            verus_builtin::decreases(i);
        });
        i -= 1;
        if key[i] == b'.' {
            return if i > 0 { i } else { n };
        }
    }
    n
}

/// Compute index of first NUL byte or slice length.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= bytes.len(),
))]
pub fn cstr_len(bytes: &[u8]) -> usize {
    let n = bytes.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == bytes@.len(),
                0 <= i <= n,
            ]);
            verus_builtin::decreases(n - i);
        });
        if bytes[i] == 0 {
            return i;
        }
        i += 1;
    }
    n
}

/// Half-open rectangle containment test `[x, x + w) x [y, y + h)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn contains(x: f32, y: f32, w: f32, h: f32, px: f32, py: f32) -> bool {
    px >= x && px < x + w && py >= y && py < y + h
}

/// True when `[x, y, w, h]` lies wholly outside the clip box expanded by `margin`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn box_offscreen(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    clip_x: f32,
    clip_y: f32,
    clip_w: f32,
    clip_h: f32,
    margin: f32,
) -> bool {
    !(x + w + margin > clip_x
        && x - margin < clip_x + clip_w
        && y + h + margin > clip_y
        && y - margin < clip_y + clip_h)
}
