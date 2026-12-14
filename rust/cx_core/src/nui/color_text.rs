//! Verus-verified NUI inline color-token parser, frame stretch tracker, and
//! UTF-8/codepage run splitter (`managed/Services/Nui/NuiColorText.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Maximum nested `<c...>` color stack depth matching `ColorRunParser.MaxDepth`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_DEPTH: usize = 16;

/// Maximum color pieces one text draw can split into; past this trailing tokens show raw.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_PIECES: usize = 64;

/// Maximum edit-field / text-block command stretches recorded per frame.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_STRETCHES: usize = 1024;

/// Alpha mask preserved from the element's foreground `nk_color`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ALPHA_MASK: u32 = 0xFF00_0000;

/// One stretch of one NUI text draw in a single `nk_color`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct ColorPiece {
    pub start: i32,
    pub length: i32,
    pub x: f32,
    pub color: u32,
}

/// Command-buffer byte-offset span `[from, to)` emitted by an edit field or text block.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Stretch {
    pub from: u64,
    pub to: u64,
    pub edit: bool,
}

/// Per-frame NUI color layout state (fixed-size inline storage, zero hot allocations).
pub struct ColorTextState {
    pub stack: [u32; MAX_DEPTH],
    pub depth: usize,
    pub in_block: bool,
    pub edit: i32,
    pub codepoints: [i32; 128],
    pub mapped: bool,
    pub stretches: [Stretch; MAX_STRETCHES],
    pub stretch_count: usize,
    pub full: bool,
    pub last_stretch: i32,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExStretch(Stretch);

#[verifier::external_type_specification]
pub struct ExColorTextState(ColorTextState);

#[verifier::external_type_specification]
pub struct ExTokenParse(TokenParse);

} // verus!

impl ColorTextState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            stack: [0; MAX_DEPTH],
            depth: 0,
            in_block: false,
            edit: 0,
            codepoints: [0; 128],
            mapped: false,
            stretches: [Stretch {
                from: 0,
                to: 0,
                edit: false,
            }; MAX_STRETCHES],
            stretch_count: 0,
            full: false,
            last_stretch: -1,
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn begin_block(&mut self) {
        self.in_block = true;
        self.depth = 0;
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn end_block(&mut self) {
        self.in_block = false;
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn enter_edit(&mut self) {
        self.edit = self.edit.saturating_add(1);
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn leave_edit(&mut self) {
        self.edit = self.edit.saturating_sub(1);
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn end_frame(&mut self) {
        self.stretch_count = 0;
        self.full = false;
        self.last_stretch = -1;
        self.mapped = false;
        self.in_block = false;
    }

    /// Record a command stretch `[from, to)`, keeping stretches strictly ascending and bounded.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            old(self).stretch_count <= MAX_STRETCHES,
        ensures
            final(self).stretch_count <= MAX_STRETCHES,
            final(self).stretch_count >= old(self).stretch_count,
    ))]
    pub fn mark(&mut self, from: u64, to: u64, edit: bool) {
        if to <= from {
            return;
        }
        if self.stretch_count >= MAX_STRETCHES {
            self.full = true;
            return;
        }
        if self.stretch_count > 0 && from < self.stretches[self.stretch_count - 1].to {
            return;
        }
        self.stretches[self.stretch_count] = Stretch { from, to, edit };
        self.stretch_count += 1;
    }

    /// Binary-search the stretch enclosing buffer offset `at`, returning its index or `-1`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.stretch_count <= MAX_STRETCHES,
        ensures
            r == -1 || (0 <= r && (r as usize) < self.stretch_count),
    ))]
    pub fn find(&self, at: u64) -> isize {
        if self.stretch_count == 0 {
            return -1;
        }
        let mut lo: usize = 0;
        let mut hi: usize = self.stretch_count;
        while lo < hi {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    lo <= hi <= self.stretch_count <= MAX_STRETCHES,
                ]);
                verus_builtin::decreases(hi - lo);
            });
            let mid = lo + (hi - lo) / 2;
            let r = self.stretches[mid];
            if at < r.from {
                hi = mid;
            } else if at >= r.to {
                lo = mid + 1;
            } else {
                return mid as isize;
            }
        }
        -1
    }

    /// Prepare block/edit state for a command at offset `at`. Returns `false` if this command
    /// belongs to an edit field or past an overflowed frame cap (caller draws unchanged).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
        requires
            old(self).stretch_count <= MAX_STRETCHES,
        ensures
            final(self).stretch_count == old(self).stretch_count,
            ok ==> (final(self).last_stretch == -1
                || (0 <= final(self).last_stretch && (final(self).last_stretch as usize) < old(self).stretch_count)),
    ))]
    pub fn prepare_at(&mut self, at: u64) -> bool {
        if self.full && at >= self.stretches[MAX_STRETCHES - 1].to {
            return false;
        }
        let k = self.find(at);
        if k >= 0 && self.stretches[k as usize].edit {
            return false;
        }
        if k < 0 {
            self.in_block = false;
        } else if (k as i32) != self.last_stretch || !self.in_block {
            self.in_block = true;
            self.depth = 0;
        }
        self.last_stretch = k as i32;
        true
    }
}

impl Default for ColorTextState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

/// Decode one UTF-8 scalar at `t[start..]`, matching .NET `Rune.DecodeFromUtf8` consumed lengths.
/// Returns `(codepoint, bytes_consumed, valid)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start < t.len(),
    ensures
        1 <= r.1 <= 4,
        start + r.1 <= t.len(),
))]
pub fn decode_utf8_rune(t: &[u8], start: usize) -> (i32, usize, bool) {
    let rem = t.len() - start;
    let b0 = t[start];
    if b0 < 0x80 {
        return (b0 as i32, 1, true);
    }
    if b0 >= 0xC2 && b0 <= 0xDF {
        if rem >= 2 && (t[start + 1] & 0xC0) == 0x80 {
            let cp = (((b0 & 0x1F) as i32) << 6) | ((t[start + 1] & 0x3F) as i32);
            return (cp, 2, true);
        }
        return (0xFFFD, 1, false);
    }
    if b0 >= 0xE0 && b0 <= 0xEF {
        let b1_ok = if rem >= 2 {
            let b1 = t[start + 1];
            match b0 {
                0xE0 => b1 >= 0xA0 && b1 <= 0xBF,
                0xED => b1 >= 0x80 && b1 <= 0x9F,
                _ => (b1 & 0xC0) == 0x80,
            }
        } else {
            false
        };
        if rem >= 3 && b1_ok && (t[start + 2] & 0xC0) == 0x80 {
            let cp = (((b0 & 0x0F) as i32) << 12)
                | (((t[start + 1] & 0x3F) as i32) << 6)
                | ((t[start + 2] & 0x3F) as i32);
            return (cp, 3, true);
        }
        if rem >= 2 && b1_ok {
            return (0xFFFD, 2, false);
        }
        return (0xFFFD, 1, false);
    }
    if b0 >= 0xF0 && b0 <= 0xF4 {
        let b1_ok = if rem >= 2 {
            let b1 = t[start + 1];
            match b0 {
                0xF0 => b1 >= 0x90 && b1 <= 0xBF,
                0xF4 => b1 >= 0x80 && b1 <= 0x8F,
                _ => (b1 & 0xC0) == 0x80,
            }
        } else {
            false
        };
        if rem >= 4 && b1_ok && (t[start + 2] & 0xC0) == 0x80 && (t[start + 3] & 0xC0) == 0x80 {
            let cp = (((b0 & 0x07) as i32) << 18)
                | (((t[start + 1] & 0x3F) as i32) << 12)
                | (((t[start + 2] & 0x3F) as i32) << 6)
                | ((t[start + 3] & 0x3F) as i32);
            return (cp, 4, true);
        }
        if !b1_ok {
            return (0xFFFD, 1, false);
        }
        if rem == 2 {
            return (0xFFFD, 2, false);
        }
        if rem >= 3 && (t[start + 2] & 0xC0) == 0x80 {
            return (0xFFFD, 3, false);
        }
        return (0xFFFD, 2, false);
    }
    (0xFFFD, 1, false)
}

/// Map a decoded Unicode codepoint back to a NWN single-byte codepage value `[0, 255]`, or `-1`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == -1 || (0 <= r && r < 256),
))]
pub fn codepage_lookup(codepoints: &[i32; 128], cp: i32) -> i32 {
    if cp < 0 {
        return -1;
    }
    if cp < 0x80 {
        return cp;
    }
    let mut i: usize = 0;
    while i < 128 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= 128,
            ]);
            verus_builtin::decreases(128 - i);
        });
        if codepoints[i] == cp {
            return (i + 0x80) as i32;
        }
        i += 1;
    }
    -1
}

/// Token decode outcome at `t[start..]`.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct TokenParse {
    /// Total token length in bytes (`0` if `t[start..]` is not a token).
    pub len: usize,
    /// Packed `R | (G << 8) | (B << 16)` when `open == true`.
    pub rgb: u32,
    /// True for `<cRGB>`, false for `</c...>`.
    pub open: bool,
    /// True if parsing stopped at a `cp >= 0x80` before the frame's codepage table was populated.
    pub needs_map: bool,
}

/// Inspect whether `t[start..]` starts with an open (`<cRGB>`) or close (`</cX`) token.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= t.len(),
    ensures
        start + r.len <= t.len(),
))]
pub fn parse_token_at(
    t: &[u8],
    start: usize,
    mapped: bool,
    codepoints: &[i32; 128],
) -> TokenParse {
    let rem = t.len() - start;
    if rem < 3 || t[start] != b'<' {
        return TokenParse {
            len: 0,
            rgb: 0,
            open: false,
            needs_map: false,
        };
    }
    if t[start + 1] == b'/' {
        if t[start + 2] != b'c' {
            return TokenParse {
                len: 0,
                rgb: 0,
                open: false,
                needs_map: false,
            };
        }
        if rem == 3 {
            return TokenParse {
                len: 3,
                rgb: 0,
                open: false,
                needs_map: false,
            };
        }
        let (_, tail, _) = decode_utf8_rune(t, start + 3);
        return TokenParse {
            len: 3 + tail,
            rgb: 0,
            open: false,
            needs_map: false,
        };
    }
    if t[start + 1] != b'c' {
        return TokenParse {
            len: 0,
            rgb: 0,
            open: false,
            needs_map: false,
        };
    }
    let mut at: usize = start + 2;
    let mut rgb: u32 = 0;
    let mut k: u32 = 0;
    while k < 3 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                k <= 3,
                start <= at <= t.len(),
            ]);
            verus_builtin::decreases(3 - k);
        });
        if at >= t.len() {
            return TokenParse {
                len: 0,
                rgb: 0,
                open: false,
                needs_map: false,
            };
        }
        let (cp, step, ok) = decode_utf8_rune(t, at);
        if !ok {
            return TokenParse {
                len: 0,
                rgb: 0,
                open: false,
                needs_map: false,
            };
        }
        if cp >= 0x80 && !mapped {
            return TokenParse {
                len: 0,
                rgb: 0,
                open: false,
                needs_map: true,
            };
        }
        let b = codepage_lookup(codepoints, cp);
        if b <= 0 {
            return TokenParse {
                len: 0,
                rgb: 0,
                open: false,
                needs_map: false,
            };
        }
        rgb |= (b as u32) << (8 * k);
        at += step;
        k += 1;
    }
    if at >= t.len() || t[at] != b'>' {
        return TokenParse {
            len: 0,
            rgb: 0,
            open: false,
            needs_map: false,
        };
    }
    TokenParse {
        len: (at + 1) - start,
        rgb,
        open: true,
        needs_map: false,
    }
}

/// Find the first valid token in `t[from..]`. Returns `(at, len, rgb, open, needs_map)` with `len == 0` when none.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        from <= t.len(),
    ensures
        from <= r.0 <= t.len(),
        r.0 + r.1 <= t.len(),
))]
pub fn next_token(
    t: &[u8],
    from: usize,
    mapped: bool,
    codepoints: &[i32; 128],
) -> (usize, usize, u32, bool, bool) {
    let n = t.len();
    let mut at = from;
    while at < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == t@.len(),
                from <= at <= n,
            ]);
            verus_builtin::decreases(n - at);
        });
        if t[at] == b'<' {
            let p = parse_token_at(t, at, mapped, codepoints);
            if p.needs_map {
                return (at, 0, 0, false, true);
            }
            if p.len > 0 {
                return (at, p.len, p.rgb, p.open, false);
            }
        }
        at += 1;
    }
    (n, 0, 0, false, false)
}

/// Tail byte count of `t[start..]` that starts an incomplete color token (`<c...` or `</`) cut off by clamping.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= t.len(),
    ensures
        r <= t.len() - start,
))]
pub fn cut_token(t: &[u8], start: usize) -> usize {
    let n = t.len();
    let mut lt = n;
    let mut i = n;
    while i > start {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == t@.len(),
                start <= i <= n,
                lt == n || (start <= lt && lt < n),
            ]);
            verus_builtin::decreases(i - start);
        });
        i -= 1;
        if t[i] == b'<' {
            lt = i;
            break;
        }
    }
    if lt == n || n - lt < 2 {
        return 0;
    }
    let next = t[lt + 1];
    if next == b'/' {
        return if lt + 2 == n { n - lt } else { 0 };
    }
    if next != b'c' {
        return 0;
    }
    let mut j = lt + 2;
    let mut chars: usize = 0;
    while j < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == t@.len(),
                start <= lt,
                lt + 2 <= j <= n,
                chars <= 3,
            ]);
            verus_builtin::decreases(n - j);
        });
        let b = t[j];
        if b == b'>' {
            return 0;
        }
        if (b & 0xC0) != 0x80 {
            if chars >= 3 {
                return 0;
            }
            chars += 1;
        }
        j += 1;
    }
    n - lt
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == None || matches!(r, Some(idx) if idx < t.len()),
))]
pub fn index_of_lt(t: &[u8]) -> Option<usize> {
    let n = t.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == t@.len(),
                0 <= i <= n,
            ]);
            verus_builtin::decreases(n - i);
        });
        if t[i] == b'<' {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Apply one parsed open/close color token to `stack`/`depth` and return the resulting active color.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(color =>
    requires
        old(depth) <= MAX_DEPTH,
    ensures
        final(depth) <= MAX_DEPTH,
))]
pub fn step_color_stack(
    stack: &mut [u32; MAX_DEPTH],
    depth: &mut usize,
    fg: u32,
    rgb: u32,
    open: bool,
) -> u32 {
    if open {
        if *depth < MAX_DEPTH {
            stack[*depth] = rgb | (fg & ALPHA_MASK);
            *depth += 1;
        }
    } else if *depth > 0 {
        *depth -= 1;
    }
    if *depth > 0 {
        stack[*depth - 1]
    } else {
        fg
    }
}

/// Populate `state.codepoints` lazily via `codepoint_fn` when a non-ASCII token is met.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ensure_codepoints_mapped(state: &mut ColorTextState, mut codepoint_fn: impl FnMut(u8) -> i32) {
    if state.mapped {
        return;
    }
    for (b, slot) in state.codepoints.iter_mut().enumerate() {
        *slot = codepoint_fn((b + 0x80) as u8);
    }
    state.mapped = true;
}

/// Plan `ColorPiece`s for `utf8` in `fg`. Returns piece count or `-1` when draw goes ahead unchanged.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn plan(
    state: &mut ColorTextState,
    enabled: bool,
    utf8: &[u8],
    fg: u32,
    mut measure: impl FnMut(&[u8]) -> f32,
    mut codepoint_fn: impl FnMut(u8) -> i32,
    into: &mut [ColorPiece],
) -> i32 {
    if !enabled || state.edit != 0 {
        return -1;
    }
    if !state.in_block {
        state.depth = 0;
    }
    if index_of_lt(utf8).is_none() && state.depth == 0 {
        return -1;
    }
    let depth_in = state.depth;
    let mut n: usize = 0;
    let mut i: usize = 0;
    let mut tokens = false;
    let mut x = 0.0f32;
    let mut color = if state.depth > 0 {
        state.stack[state.depth - 1]
    } else {
        fg
    };
    let cap = into.len().saturating_sub(1);
    while n < cap {
        let (at, len, rgb, open, needs_map) =
            next_token(utf8, i, state.mapped, &state.codepoints);
        if needs_map {
            ensure_codepoints_mapped(state, &mut codepoint_fn);
            continue;
        }
        if len == 0 {
            break;
        }
        tokens = true;
        if at > i {
            into[n] = ColorPiece {
                start: i as i32,
                length: (at - i) as i32,
                x,
                color,
            };
            n += 1;
            x += measure(&utf8[i..at]);
        }
        color = step_color_stack(&mut state.stack, &mut state.depth, fg, rgb, open);
        i = at + len;
    }
    if !tokens && depth_in == 0 {
        return -1;
    }
    if i < utf8.len() && n < into.len() {
        into[n] = ColorPiece {
            start: i as i32,
            length: (utf8.len() - i) as i32,
            x,
            color,
        };
        n += 1;
    }
    n as i32
}

/// Measure visible width of `utf8` with color tokens and trailing cut tokens stripped.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn width(
    state: &mut ColorTextState,
    enabled: bool,
    utf8: &[u8],
    mut measure: impl FnMut(&[u8]) -> f32,
    mut codepoint_fn: impl FnMut(u8) -> i32,
) -> f32 {
    if !enabled || state.edit != 0 || index_of_lt(utf8).is_none() {
        return measure(utf8);
    }
    let mut w = 0.0f32;
    let mut i: usize = 0;
    loop {
        let (at, len, _, _, needs_map) = next_token(utf8, i, state.mapped, &state.codepoints);
        if needs_map {
            ensure_codepoints_mapped(state, &mut codepoint_fn);
            continue;
        }
        if len == 0 {
            break;
        }
        if at > i {
            w += measure(&utf8[i..at]);
        }
        i = at + len;
    }
    let end = utf8.len() - cut_token(utf8, i);
    if end > i {
        w += measure(&utf8[i..end]);
    }
    w
}

/// Plan `ColorPiece`s for the queued text command at buffer offset `at`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn plan_at(
    state: &mut ColorTextState,
    enabled: bool,
    at: u64,
    utf8: &[u8],
    fg: u32,
    measure: impl FnMut(&[u8]) -> f32,
    codepoint_fn: impl FnMut(u8) -> i32,
    into: &mut [ColorPiece],
) -> i32 {
    if !state.prepare_at(at) {
        return -1;
    }
    plan(state, enabled, utf8, fg, measure, codepoint_fn, into)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_utf8_rune_maximal_subpart_3byte_and_close_token() {
        assert_eq!(decode_utf8_rune(b"\xE2\x82X", 0), (0xFFFD, 2, false));
        assert_eq!(decode_utf8_rune(b"\xE2\x82", 0), (0xFFFD, 2, false));
        assert_eq!(decode_utf8_rune(b"\xE0\x80X", 0), (0xFFFD, 1, false));

        // Close token followed by truncated 3-byte prefix + 'X': must consume both invalid bytes (len 5)
        let s = b"</c\xE2\x82X";
        let cp = [0i32; 128];
        let (at, len, _, open, needs_map) = next_token(s, 0, true, &cp);
        assert!(!needs_map);
        assert_eq!(at, 0);
        assert_eq!(len, 5);
        assert!(!open);
    }
}
