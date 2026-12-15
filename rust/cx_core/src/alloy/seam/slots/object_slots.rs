//! Verus-verified pure domain logic for `ObjectSlots`, `ObjectSlots.Xform`, `ObjectFns`,
//! `ObjectTex`, `CreaturePrefetch`, and `ModelHotReload`.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::*;

// ===========================================================================
// 1. ObjectSlots Attach / Carry / Part Range / Scale Channel Validation
// ===========================================================================

/// Normalize `Gob::AttachToObject` flags (`ObjectSlots.Mode`): `0..=4` pass through,
/// anything else maps to `ATTACH_MODE_NONE` (`255`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (0 <= flags && (flags as u32) <= OBJECT_ATTACH_MODE_MAX) ==> r == (flags as u8),
        (flags < 0 || (flags as u32) > OBJECT_ATTACH_MODE_MAX) ==> r == ATTACH_MODE_NONE,
        r <= 4 || r == ATTACH_MODE_NONE,
))]
pub const fn object_attach_mode(flags: i32) -> u8 {
    if flags >= 0 && (flags as u32) <= OBJECT_ATTACH_MODE_MAX {
        flags as u8
    } else {
        ATTACH_MODE_NONE
    }
}

/// Overflow-free capacity plan for `ObjectSlots.AddAttachment` (`CExoArrayList<Gob*>` capped at 16).
/// Fixes C# `ObjectSlots.cs:576` signed `cap * 2` overflow when `cap` is corrupted/negative.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.ok == 0 || r.ok == 1,
        count >= OBJECT_ATTACH_MAX ==> r.ok == 0,
        count < OBJECT_ATTACH_MAX ==> r.ok == 1,
        (count < OBJECT_ATTACH_MAX && !(cap > count && cap <= OBJECT_ATTACH_MAX)) ==> r.new_cap == OBJECT_ATTACH_MAX,
        r.ok == 1 ==> (count < OBJECT_ATTACH_MAX && r.new_cap > count && r.new_cap <= OBJECT_ATTACH_MAX),
))]
pub const fn object_attach_grow_cap(count: usize, cap: usize) -> AttachCapResult {
    if count >= OBJECT_ATTACH_MAX {
        return AttachCapResult {
            new_cap: 0,
            ok: 0,
            _pad: [0; 7],
        };
    }
    if cap > count && cap <= OBJECT_ATTACH_MAX {
        return AttachCapResult {
            new_cap: cap,
            ok: 1,
            _pad: [0; 7],
        };
    }
    AttachCapResult {
        new_cap: OBJECT_ATTACH_MAX,
        ok: 1,
        _pad: [0; 7],
    }
}

/// Overflow-free stack growth plan for `ObjectSlots.PropagateScene` carry stack (`ObjectSlots.cs:432`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.ok == 0 || r.ok == 1,
        top >= OBJECT_CARRY_MAX_CAP ==> r.ok == 0,
        top < OBJECT_CARRY_MAX_CAP ==> r.ok == 1,
        r.ok == 1 ==> (r.new_cap > top && r.new_cap <= OBJECT_CARRY_MAX_CAP),
))]
pub const fn object_carry_next_cap(len: usize, top: usize) -> AttachCapResult {
    if top >= OBJECT_CARRY_MAX_CAP {
        return AttachCapResult {
            new_cap: 0,
            ok: 0,
            _pad: [0; 7],
        };
    }
    if len > top && len <= OBJECT_CARRY_MAX_CAP {
        return AttachCapResult {
            new_cap: len,
            ok: 1,
            _pad: [0; 7],
        };
    }
    let doubled = if len == 0 {
        256
    } else if len >= OBJECT_CARRY_MAX_CAP / 2 {
        OBJECT_CARRY_MAX_CAP
    } else {
        len * 2
    };
    let next = if doubled > top {
        doubled
    } else if top + 1 <= OBJECT_CARRY_MAX_CAP {
        top + 1
    } else {
        OBJECT_CARRY_MAX_CAP
    };
    AttachCapResult {
        new_cap: next,
        ok: 1,
        _pad: [0; 7],
    }
}

/// Depth guard for `ObjectSlots.Gather` (`GetAttachedGobs` transitive walk).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> depth <= OBJECT_GATHER_DEPTH_MAX,
))]
pub const fn object_gather_can_descend(depth: usize) -> bool {
    depth <= OBJECT_GATHER_DEPTH_MAX
}

/// Overflow-free part range check (`first >= 0 && count > 0 && first + count <= i32::MAX && first + count <= max_parts`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (first >= 0 && count > 0 && (first as int) + (count as int) <= i32::MAX as int && (first as int) + (count as int) <= max_parts as int),
))]
pub const fn object_part_range_valid(first: i32, count: i32, max_parts: usize) -> bool {
    if first < 0 || count <= 0 || first > i32::MAX - count {
        return false;
    }
    let f = first as usize;
    let c = count as usize;
    f <= max_parts && c <= max_parts - f
}

/// Finite-guarded two-channel scale update (`ObjectSlots.ApplyScale`, `ObjectSlots.Xform.cs:249`).
/// Fixes C# bug where `NaN` or `±Infinity` scale poisoned `ObjScale` and `ScaleBase`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn object_apply_scale_channel(
    ch0: f32,
    ch1: f32,
    scale: f32,
    channel: i32,
    has_model: bool,
) -> ScaleChannelResult {
    if !has_model || !(channel == 0 || channel == 1) || !scale.is_finite() {
        return ScaleChannelResult {
            ch0,
            ch1,
            final_scale: if (ch0 * ch1).is_finite() { ch0 * ch1 } else { 1.0 },
            ok: 0,
            _pad: [0; 3],
        };
    }
    let c0 = if channel == 0 {
        scale
    } else if ch0.is_finite() {
        ch0
    } else {
        1.0
    };
    let c1 = if channel == 1 {
        scale
    } else if ch1.is_finite() {
        ch1
    } else {
        1.0
    };
    let prod = c0 * c1;
    if !prod.is_finite() {
        return ScaleChannelResult {
            ch0,
            ch1,
            final_scale: if (ch0 * ch1).is_finite() { ch0 * ch1 } else { 1.0 },
            ok: 0,
            _pad: [0; 3],
        };
    }
    ScaleChannelResult {
        ch0: c0,
        ch1: c1,
        final_scale: prod,
        ok: 1,
        _pad: [0; 3],
    }
}

// ===========================================================================
// 2. ObjectFns: Twin Body Part Matcher & `.lod` Parser
// ===========================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (if b >= b'A' && b <= b'Z' { (b + 32) as u8 } else { b }),
))]
const fn to_ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' { b + 32 } else { b }
}

/// Match a 1-to-8 byte ASCII lowercase prefix `tok` at `s[start..]` case-insensitively.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= s.len(),
    ensures
        r ==> (s.len() - start > tok.len()),
))]
fn starts_with_icase_strictly_longer(s: &[u8], start: usize, tok: &[u8]) -> bool {
    if s.len() - start <= tok.len() {
        return false;
    }
    let mut k: usize = 0;
    while k < tok.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                k <= tok.len(),
                start + tok.len() < s.len(),
            ]);
            verus_builtin::decreases(tok.len() - k);
        });
        if to_ascii_lower(s[start + k]) != tok[k] {
            return false;
        }
        k += 1;
    }
    true
}

/// Map a left-side humanoid body part resref (e.g. `pmh0_footl001`) to its symmetric right-side twin
/// (`pmh0_footr001`) by returning the byte index to patch and replacement character (`'r'` or `'R'`).
/// Formally verifies `matched == 1 ==> side_idx < resref.len() && (rep_byte == b'r' || rep_byte == b'R')`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.matched == 0 || out.matched == 1,
        out.matched == 1 ==> (
            out.side_idx < resref.len()
            && (out.rep_byte == b'r' || out.rep_byte == b'R')
        ),
))]
pub fn object_try_twin_body_part(resref: &[u8]) -> TwinBodyPartResult {
    let miss = TwinBodyPartResult {
        side_idx: 0,
        rep_byte: 0,
        matched: 0,
        _pad: [0; 6],
    };
    // Find last '_' at index > 0.
    let mut u: usize = 0;
    let mut found_u = false;
    let mut i: usize = resref.len();
    while i > 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= resref.len(),
                found_u ==> (0 < u && u < resref.len()),
            ]);
            verus_builtin::decreases(i);
        });
        i -= 1;
        if resref[i] == b'_' {
            if i > 0 {
                u = i;
                found_u = true;
            }
            break;
        }
    }
    if !found_u {
        return miss;
    }
    // Check the 7 tokens from ObjectFns.LeftBodyTokens:
    // "_footl" (6), "_shinl" (6), "_legl" (5), "_bicepl" (7), "_forearml" (9), "_handl" (6), "_shol" (5)
    let tok_len: usize = if starts_with_icase_strictly_longer(resref, u, b"_footl") {
        6
    } else if starts_with_icase_strictly_longer(resref, u, b"_shinl") {
        6
    } else if starts_with_icase_strictly_longer(resref, u, b"_legl") {
        5
    } else if starts_with_icase_strictly_longer(resref, u, b"_bicepl") {
        7
    } else if starts_with_icase_strictly_longer(resref, u, b"_forearml") {
        9
    } else if starts_with_icase_strictly_longer(resref, u, b"_handl") {
        6
    } else if starts_with_icase_strictly_longer(resref, u, b"_shol") {
        5
    } else {
        return miss;
    };
    // Every trailing byte after `u + tok_len` must be an ASCII digit ('0'..'9').
    let mut k: usize = u + tok_len;
    while k < resref.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                u + tok_len <= k,
                k <= resref.len(),
                tok_len >= 5,
                u + tok_len < resref.len(),
                miss.matched == 0,
            ]);
            verus_builtin::decreases(resref.len() - k);
        });
        let c = resref[k];
        if c < b'0' || c > b'9' {
            return miss;
        }
        k += 1;
    }
    let side_idx = u + tok_len - 1;
    let rep_byte = if resref[side_idx] == b'L' { b'R' } else { b'r' };
    TwinBodyPartResult {
        side_idx,
        rep_byte,
        matched: 1,
        _pad: [0; 6],
    }
}

/// Scan the next whitespace-delimited token span `[start, end)` in `text` starting at `at`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    requires
        at <= text.len(),
    ensures
        out.0 <= out.1 && out.1 <= text.len(),
        out.0 < out.1 ==> out.1 > at,
))]
fn next_ws_token(text: &[u8], at: usize) -> (usize, usize) {
    let mut p = at;
    while p < text.len()
        && (text[p] == b' ' || text[p] == b'\t' || text[p] == b'\r' || text[p] == b'\n')
    {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([at <= p && p <= text.len()]);
            verus_builtin::decreases(text.len() - p);
        });
        p += 1;
    }
    let start = p;
    while p < text.len()
        && text[p] != b' '
        && text[p] != b'\t'
        && text[p] != b'\r'
        && text[p] != b'\n'
        && text[p] != 0
    {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([start <= p && p <= text.len()]);
            verus_builtin::decreases(text.len() - p);
        });
        p += 1;
    }
    (start, p)
}

/// Parse an ASCII decimal float strictly returning `Some(v)` iff `v` is finite (rejecting `NaN`/`Inf`).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn parse_finite_f32(tok: &[u8]) -> Option<f32> {
    let s = core::str::from_utf8(tok).ok()?;
    let v = s.parse::<f32>().ok()?;
    if v.is_finite() { Some(v) } else { None }
}

/// Parse a `.lod` text buffer (`m0 d1 m1 d2 m2`, matching `ObjectFns.ParseLod`).
/// Fixes C# `ObjectFns.cs:234` accepting `NaN`/`Infinity` LOD switch distances by rejecting non-finite floats.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn object_parse_lod_tokens(text: &[u8]) -> LodParseResult {
    let mut out = LodParseResult {
        m0_start: 0,
        m0_len: 0,
        m1_start: 0,
        m1_len: 0,
        m2_start: 0,
        m2_len: 0,
        d1: LOD_NO_SWITCH,
        d2: LOD_NO_SWITCH,
        fields: 0,
        _pad: [0; 7],
    };
    let (s0, e0) = next_ws_token(text, 0);
    if s0 == e0 {
        return out;
    }
    out.m0_start = s0;
    out.m0_len = e0 - s0;
    out.fields = 1;

    let (s1, e1) = next_ws_token(text, e0);
    let Some(d1) = parse_finite_f32(&text[s1..e1]) else {
        return out;
    };
    out.d1 = d1;
    out.fields = 2;

    let (s2, e2) = next_ws_token(text, e1);
    if s2 == e2 {
        return out;
    }
    out.m1_start = s2;
    out.m1_len = e2 - s2;
    out.fields = 3;

    let (s3, e3) = next_ws_token(text, e2);
    let Some(d2) = parse_finite_f32(&text[s3..e3]) else {
        return out;
    };
    out.d2 = d2;
    out.fields = 4;

    let (s4, e4) = next_ws_token(text, e3);
    if s4 < e4 {
        out.m2_start = s4;
        out.m2_len = e4 - s4;
        out.fields = 5;
    }
    out
}

// ===========================================================================
// 3. CreaturePrefetch Flag Decoding & Part Variation Selection
// ===========================================================================

/// Decode `CNWCCreature::SetAppearance` bitflags (`CreaturePrefetch.CollectModels`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.want_base <= 1 && r.want_body <= 1 && r.want_head <= 1
            && r.want_tail <= 1 && r.want_wing <= 1 && r.want_cloak <= 1,
        (r.want_base == 1) ==> (r.want_body == 0),
        hide_tail ==> (r.want_tail == 0),
        hide_wing ==> (r.want_wing == 0),
        has_helm ==> (r.want_head == 0),
        r.want_base == (if (flags & 0x40u8) != 0u8 { 1u8 } else { 0u8 }),
        r.want_body == (if (flags & 0x40u8) == 0u8 && (((flags & 0x01u8) != 0u8) || (((flags & 0x20u8) != 0u8) && ((flags & 0x41u8) == 0u8))) { 1u8 } else { 0u8 }),
        r.want_wing == (if !hide_wing && (((if (flags & 0x20u8) != 0u8 { flags | 0x1eu8 } else { flags }) & 0x08u8) != 0u8) { 1u8 } else { 0u8 }),
        r.want_cloak == (if (((if (flags & 0x20u8) != 0u8 { flags | 0x1eu8 } else { flags }) & 0x10u8) != 0u8) { 1u8 } else { 0u8 }),
))]
pub const fn creature_decode_flags(
    flags: u8,
    hide_tail: bool,
    hide_wing: bool,
    has_helm: bool,
) -> CreaturePrefetchFlags {
    let want_base = (flags & 0x40) != 0;
    let want_body = !want_base && (((flags & 0x01) != 0) || (((flags & 0x20) != 0) && ((flags & 0x41) == 0)));
    let attach_mask = if (flags & 0x20) != 0 {
        flags | 0x1e
    } else {
        flags
    };
    let want_head = !has_helm && ((attach_mask & 0x02) != 0);
    let want_tail = !hide_tail && ((attach_mask & 0x04) != 0);
    let want_wing = !hide_wing && ((attach_mask & 0x08) != 0);
    let want_cloak = (attach_mask & 0x10) != 0;
    CreaturePrefetchFlags {
        want_base: if want_base { 1 } else { 0 },
        want_body: if want_body { 1 } else { 0 },
        want_head: if want_head { 1 } else { 0 },
        want_tail: if want_tail { 1 } else { 0 },
        want_wing: if want_wing { 1 } else { 0 },
        want_cloak: if want_cloak { 1 } else { 0 },
        _pad: [0; 2],
    }
}

/// Select the body/armor part variation for slot `slot` (`0..CREATURE_PART_COUNT`).
/// Mirrors `CreaturePrefetch.cs:236-240`: armor `< 3` or `0xFF` falls back to `body_var`;
/// robe slot (`18`) requires variation `>= 3`; variation `0` is never emitted.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.emit == 0 || r.emit == 1,
        slot >= CREATURE_PART_COUNT ==> r.emit == 0,
        r.emit == 1 ==> r.model_id > 0,
        (slot == CREATURE_ROBE_PART && r.emit == 1) ==> r.model_id >= 3,
        (slot < CREATURE_PART_COUNT && armor_worn && armor_var >= 3 && armor_var != 0xff)
            ==> (r.emit == 1 && r.model_id == armor_var),
        (slot == CREATURE_ROBE_PART && armor_worn && (armor_var < 3 || armor_var == 0xff) && body_var < 3)
            ==> r.emit == 0,
))]
pub const fn creature_select_part_variation(
    slot: usize,
    armor_worn: bool,
    armor_var: u16,
    body_var: u16,
) -> CreaturePartChoice {
    if slot >= CREATURE_PART_COUNT {
        return CreaturePartChoice {
            model_id: 0,
            emit: 0,
            _pad: 0,
        };
    }
    let mut v = if armor_worn { armor_var } else { body_var };
    if armor_worn && (v < 3 || v == 0xff) {
        v = body_var;
    }
    if (slot == CREATURE_ROBE_PART && v < 3) || v == 0 {
        return CreaturePartChoice {
            model_id: 0,
            emit: 0,
            _pad: 0,
        };
    }
    CreaturePartChoice {
        model_id: v,
        emit: 1,
        _pad: 0,
    }
}

// ===========================================================================
// 4. ObjectTex & ModelHotReload Pure Policies
// ===========================================================================

/// Validate & classify an `ObjectTex.Replace` call (`ObjectTex.cs:21-23`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.valid == 0 || r.valid == 1,
        r.is_plt == 0 || r.is_plt == 1,
        r.use_mtr == 0 || r.use_mtr == 1,
        (to_len == 0 || slot < 0 || (slot as usize) >= PART_TEX_SLOTS) ==> r.valid == 0,
        (to_len > 0 && 0 <= slot && (slot as usize) < PART_TEX_SLOTS) ==> (
            r.valid == 1
            && r.is_plt == (if kind == TEX_KIND_PLT || has_rows || subtree { 1u8 } else { 0u8 })
            && r.use_mtr == (if !(kind == TEX_KIND_PLT || has_rows || subtree) && slot == 0 { 1u8 } else { 0u8 })
        ),
        r.is_plt == 1 ==> r.use_mtr == 0,
))]
pub const fn object_tex_classify_replace(
    slot: i32,
    to_len: usize,
    has_rows: bool,
    subtree: bool,
    kind: u8,
) -> ObjectTexReplaceMode {
    if to_len == 0 || slot < 0 || (slot as usize) >= PART_TEX_SLOTS {
        return ObjectTexReplaceMode {
            is_plt: 0,
            use_mtr: 0,
            valid: 0,
            _pad: 0,
        };
    }
    let is_plt = kind == TEX_KIND_PLT || has_rows || subtree;
    let use_mtr = !is_plt && slot == 0;
    ObjectTexReplaceMode {
        is_plt: if is_plt { 1 } else { 0 },
        use_mtr: if use_mtr { 1 } else { 0 },
        valid: 1,
        _pad: 0,
    }
}

/// True iff `name` clears an object's environment map (empty or ASCII case-insensitive `"NULL"`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        name.len() == 0 ==> r,
        (name.len() != 0 && name.len() != 4) ==> !r,
))]
pub const fn object_tex_is_clear_env(name: &[u8]) -> bool {
    if name.is_empty() {
        return true;
    }
    if name.len() != 4 {
        return false;
    }
    to_ascii_lower(name[0]) == b'n'
        && to_ascii_lower(name[1]) == b'u'
        && to_ascii_lower(name[2]) == b'l'
        && to_ascii_lower(name[3]) == b'l'
}

/// Two-pass part-override snapshot matcher (`ModelHotReload.RestorePartOverrides`, `ModelHotReload.cs:631-646`):
/// pass 1 prefers an unconsumed snapshot with matching name AND matching `target_lod`;
/// pass 2 falls back to the first unconsumed snapshot with matching name on any LOD.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    requires
        snap_lods.len() == snap_consumed.len(),
        snap_lods.len() == snap_name_matches.len(),
        snap_lods.len() <= i32::MAX as usize,
    ensures
        out.matched == 0 || out.matched == 1,
        out.matched == 0 ==> out.snap_idx == -1,
        out.matched == 1 ==> (
            0 <= out.snap_idx
            && (out.snap_idx as usize) < snap_lods.len()
            && snap_consumed[out.snap_idx as int] == 0
            && snap_name_matches[out.snap_idx as int] != 0
            && (out.exact_lod == 1 ==> snap_lods[out.snap_idx as int] == target_lod)
        ),
))]
pub fn hot_reload_match_part_snap(
    target_lod: u8,
    snap_lods: &[u8],
    snap_consumed: &[u8],
    snap_name_matches: &[u8],
) -> HotReloadPartMatch {
    let n = snap_lods.len();
    let mut k: usize = 0;
    while k < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                k <= n,
                n == snap_lods.len(),
                n == snap_consumed.len(),
                n == snap_name_matches.len(),
                n <= i32::MAX as usize,
            ]);
            verus_builtin::decreases(n - k);
        });
        if snap_consumed[k] == 0 && snap_lods[k] == target_lod && snap_name_matches[k] != 0 {
            return HotReloadPartMatch {
                snap_idx: k as i32,
                exact_lod: 1,
                matched: 1,
                _pad: [0; 2],
            };
        }
        k += 1;
    }
    let mut j: usize = 0;
    while j < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                j <= n,
                n == snap_lods.len(),
                n == snap_consumed.len(),
                n == snap_name_matches.len(),
                n <= i32::MAX as usize,
            ]);
            verus_builtin::decreases(n - j);
        });
        if snap_consumed[j] == 0 && snap_name_matches[j] != 0 {
            return HotReloadPartMatch {
                snap_idx: j as i32,
                exact_lod: 0,
                matched: 1,
                _pad: [0; 2],
            };
        }
        j += 1;
    }
    HotReloadPartMatch {
        snap_idx: -1,
        exact_lod: 0,
        matched: 0,
        _pad: [0; 2],
    }
}

// ===========================================================================
// End-to-End Verus Proof Lemma
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// End-to-end proof covering `ObjectSlots`, `ObjectFns`, `CreaturePrefetch`, `ObjectTex`,
    /// and `ModelHotReload` safety invariants.
    pub fn prove_object_slots_invariants() {
        let m0 = object_attach_mode(0);
        let m4 = object_attach_mode(4);
        let m5 = object_attach_mode(5);
        let mn = object_attach_mode(-1i32);
        assert(m0 == 0 && m4 == 4 && m5 == ATTACH_MODE_NONE && mn == ATTACH_MODE_NONE);

        let a_ok = object_attach_grow_cap(0, 0);
        assert(a_ok.ok == 1 && a_ok.new_cap == OBJECT_ATTACH_MAX);
        let a_full = object_attach_grow_cap(OBJECT_ATTACH_MAX, OBJECT_ATTACH_MAX);
        assert(a_full.ok == 0);

        let c_ok = object_carry_next_cap(256, 256);
        assert(c_ok.ok == 1 && c_ok.new_cap > 256 && c_ok.new_cap <= OBJECT_CARRY_MAX_CAP);
        let c_cap = object_carry_next_cap(OBJECT_CARRY_MAX_CAP, OBJECT_CARRY_MAX_CAP);
        assert(c_cap.ok == 0);

        let g16 = object_gather_can_descend(16);
        let g17 = object_gather_can_descend(17);
        let r0 = object_part_range_valid(0, 4, 4);
        let r1 = object_part_range_valid(-1i32, 4, 4);
        let r2 = object_part_range_valid(2, 4, 4);
        assert(g16 && !g17 && r0 && !r1 && !r2);

        let cf = creature_decode_flags(0x20, true, false, true);
        assert(
            (0x20u8 & 0x40u8) == 0u8
            && (0x20u8 & 0x20u8) != 0u8
            && (0x20u8 & 0x41u8) == 0u8
            && ((0x20u8 | 0x1eu8) & 0x08u8) != 0u8
            && ((0x20u8 | 0x1eu8) & 0x10u8) != 0u8
        ) by (bit_vector);
        assert(cf.want_body == 1 && cf.want_head == 0 && cf.want_tail == 0 && cf.want_wing == 1 && cf.want_cloak == 1);

        let robe_low = creature_select_part_variation(CREATURE_ROBE_PART, true, 2, 0);
        assert(robe_low.emit == 0);
        let robe_hi = creature_select_part_variation(CREATURE_ROBE_PART, true, 4, 0);
        assert(robe_hi.emit == 1 && robe_hi.model_id == 4);

        let rep = object_tex_classify_replace(0, 4, false, false, TEX_KIND_AUTO);
        assert(rep.valid == 1 && rep.is_plt == 0 && rep.use_mtr == 1);
        let rep_bad = object_tex_classify_replace(4, 4, false, false, TEX_KIND_AUTO);
        assert(rep_bad.valid == 0);
    }
}
