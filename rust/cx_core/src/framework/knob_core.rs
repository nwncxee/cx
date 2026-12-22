//! Verus-verified configuration & knob core (`BootWriteHold`, `HexColour`, `TextList`, `Settings` retired keys, `Knob` hold/clamp).

extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BootHoldState {
    pub holding: bool,
    pub first_run_pending: bool,
    pub held_arms: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KnobHoldModel {
    pub v: i64,
    pub user: i64,
    pub boot: i64,
    pub default_val: i64,
    pub enforced: bool,
    pub persisted: bool,
    pub session_only: bool,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExBootHoldState(BootHoldState);

    #[verifier::external_type_specification]
    pub struct ExKnobHoldModel(KnobHoldModel);

    pub open spec fn spec_is_hex_digit(b: u8) -> bool {
        (b'0' <= b && b <= b'9') || (b'a' <= b && b <= b'f') || (b'A' <= b && b <= b'F')
    }

    pub open spec fn spec_ascii_lower(b: u8) -> u8 {
        if b'A' <= b && b <= b'Z' { (b + 32) as u8 } else { b }
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.holding,
        !r.first_run_pending,
        r.held_arms == 0,
))]
pub fn boot_hold_new() -> BootHoldState {
    BootHoldState {
        holding: true,
        first_run_pending: false,
        held_arms: 0,
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> !old(s).holding,
        final(s).holding == old(s).holding,
        final(s).first_run_pending == old(s).first_run_pending,
        !r ==> final(s).held_arms >= old(s).held_arms,
))]
pub fn boot_hold_arm(s: &mut BootHoldState) -> bool {
    if !s.holding {
        return true;
    }
    if s.held_arms < u32::MAX {
        s.held_arms += 1;
    }
    false
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(s).first_run_pending,
        final(s).holding == old(s).holding,
        final(s).held_arms == old(s).held_arms,
))]
pub fn boot_hold_arm_first_run(s: &mut BootHoldState) {
    s.first_run_pending = true;
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !final(s).holding,
        final(s).first_run_pending == old(s).first_run_pending,
        final(s).held_arms == old(s).held_arms,
        r <==> (old(s).holding && old(s).first_run_pending),
))]
pub fn boot_hold_end(s: &mut BootHoldState) -> bool {
    if !s.holding {
        return false;
    }
    s.holding = false;
    s.first_run_pending
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        -1 <= r && r <= 15,
        (r >= 0) <==> spec_is_hex_digit(b),
))]
pub const fn hex_digit(b: u8) -> i8 {
    if b >= b'0' && b <= b'9' {
        (b - b'0') as i8
    } else if b >= b'a' && b <= b'f' {
        (b - b'a' + 10) as i8
    } else if b >= b'A' && b <= b'F' {
        (b - b'A' + 10) as i8
    } else {
        -1
    }
}

/// Parse `#RRGGBB` (alpha `0xFF`) or `#RRGGBBAA` into packed `0xRRGGBBAA`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (s@.len() != 7 && s@.len() != 9) ==> r.is_none(),
        (s@.len() == 7 || s@.len() == 9) && s@[0] != b'#' ==> r.is_none(),
        s@.len() == 7 && r.is_some() ==> (r.unwrap() % 256u32 == 0xFFu32),
))]
pub fn parse_hex_colour(s: &[u8]) -> Option<u32> {
    if (s.len() != 7 && s.len() != 9) || s[0] != b'#' {
        return None;
    }
    let mut v: u64 = 0;
    let mut i: usize = 1;
    let mut pow_bound: u64 = 1;
    while i < s.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= i <= s.len(),
                s.len() == 7 || s.len() == 9,
                v < pow_bound,
                i == 1 ==> pow_bound == 1,
                i == 2 ==> pow_bound == 16,
                i == 3 ==> pow_bound == 256,
                i == 4 ==> pow_bound == 4096,
                i == 5 ==> pow_bound == 65536,
                i == 6 ==> pow_bound == 1048576,
                i == 7 ==> pow_bound == 16777216,
                i == 8 ==> pow_bound == 268435456,
                i == 9 ==> pow_bound == 4294967296,
            ]);
            verus_builtin::decreases(s.len() - i);
        });
        let d = hex_digit(s[i]);
        if d < 0 {
            return None;
        }
        v = v * 16 + (d as u64);
        pow_bound = pow_bound * 16;
        i += 1;
    }
    if s.len() == 7 {
        Some((v as u32) * 256u32 + 0xFFu32)
    } else {
        Some(v as u32)
    }
}

/// Extract `[R, G, B, A]` bytes from packed `0xRRGGBBAA`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r[0] == ((rgba >> 24) & 0xFF) as u8,
        r[3] == (rgba & 0xFF) as u8,
))]
pub const fn rgba_bytes(rgba: u32) -> [u8; 4] {
    [
        ((rgba >> 24) & 0xFF) as u8,
        ((rgba >> 16) & 0xFF) as u8,
        ((rgba >> 8) & 0xFF) as u8,
        (rgba & 0xFF) as u8,
    ]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn rgba_channels(rgba: u32) -> [f32; 4] {
    let b = rgba_bytes(rgba);
    [
        b[0] as f32 / 255.0,
        b[1] as f32 / 255.0,
        b[2] as f32 / 255.0,
        b[3] as f32 / 255.0,
    ]
}

/// Parse an 8-digit hex swatch (`rrggbbaa` without `#`) matching `KnobCodec<uint>`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        s@.len() != 8 ==> r.is_none(),
))]
pub fn parse_swatch_hex8(s: &[u8]) -> Option<u32> {
    if s.len() != 8 {
        return None;
    }
    let mut v: u64 = 0;
    let mut i: usize = 0;
    let mut pow_bound: u64 = 1;
    while i < 8 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= 8,
                s.len() == 8,
                v < pow_bound,
                i == 0 ==> pow_bound == 1,
                i == 1 ==> pow_bound == 16,
                i == 2 ==> pow_bound == 256,
                i == 3 ==> pow_bound == 4096,
                i == 4 ==> pow_bound == 65536,
                i == 5 ==> pow_bound == 1048576,
                i == 6 ==> pow_bound == 16777216,
                i == 7 ==> pow_bound == 268435456,
                i == 8 ==> pow_bound == 4294967296,
            ]);
            verus_builtin::decreases(8 - i);
        });
        let d = hex_digit(s[i]);
        if d < 0 {
            return None;
        }
        v = v * 16 + (d as u64);
        pow_bound = pow_bound * 16;
        i += 1;
    }
    Some(v as u32)
}

/// Format non-empty items joined with `|`, escaping `|` and `\` with `\`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn text_list_format(items: &[&[u8]]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut first = true;
    let mut idx: usize = 0;
    while idx < items.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([idx <= items.len()]);
            verus_builtin::decreases(items.len() - idx);
        });
        let item = items[idx];
        if !item.is_empty() {
            if !first {
                out.push(b'|');
            }
            first = false;
            let mut j: usize = 0;
            while j < item.len() {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([j <= item.len()]);
                    verus_builtin::decreases(item.len() - j);
                });
                let c = item[j];
                if c == b'|' || c == b'\\' {
                    out.push(b'\\');
                }
                out.push(c);
                j += 1;
            }
        }
        idx += 1;
    }
    out
}

/// Parse a `|`-delimited text list with `\` escapes; drops empty items (trailing lone `\` kept literally).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        forall|k: int| 0 <= k < r@.len() ==> r@[k]@.len() > 0,
))]
pub fn text_list_parse(raw: &[u8]) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut cur: Vec<u8> = Vec::new();
    let mut i: usize = 0;
    while i < raw.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= raw.len(),
                forall|k: int| 0 <= k < out@.len() ==> out@[k]@.len() > 0,
            ]);
            verus_builtin::decreases(raw.len() - i);
        });
        let c = raw[i];
        if c == b'\\' && raw.len() - i > 1 {
            cur.push(raw[i + 1]);
            i += 2;
        } else if c == b'|' {
            if !cur.is_empty() {
                out.push(cur);
                cur = Vec::new();
            }
            i += 1;
        } else {
            cur.push(c);
            i += 1;
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_ascii_lower(b),
))]
const fn ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' { b + 32 } else { b }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (a@.len() == b@.len()
            && forall|k: int| 0 <= k < a@.len() ==> spec_ascii_lower(a@[k]) == spec_ascii_lower(b@[k])),
))]
fn ascii_eq_ignore_case(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < a.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= a.len(),
                a.len() == b.len(),
                forall|k: int| 0 <= k < i ==> spec_ascii_lower(a@[k]) == spec_ascii_lower(b@[k]),
            ]);
            verus_builtin::decreases(a.len() - i);
        });
        if ascii_lower(a[i]) != ascii_lower(b[i]) {
            return false;
        }
        i += 1;
    }
    true
}

/// Retired `cx.cfg` keys dropped on boot read and migrated once if needed (`managed/Framework/Settings.cs`). Photo
/// mode was the free camera: its `free.*` keys carry on as the `photo.*` keys of the same names.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r => ensures true))]
pub fn is_retired_key(key: &[u8]) -> bool {
    ascii_eq_ignore_case(key, b"chase.actionkey")
        || ascii_eq_ignore_case(key, b"topdown.actionkey")
        || ascii_eq_ignore_case(key, b"driving.actionkey")
        || ascii_eq_ignore_case(key, b"general.logs")
        || ascii_eq_ignore_case(key, b"walls.margin")
        || ascii_eq_ignore_case(key, b"walls.armin")
        || ascii_eq_ignore_case(key, b"walls.armout")
        || ascii_eq_ignore_case(key, b"walls.armradius")
        || ascii_eq_ignore_case(key, b"walls.fade")
        || ascii_eq_ignore_case(key, b"walls.floor")
        || ascii_eq_ignore_case(key, b"walls.radius")
        || ascii_eq_ignore_case(key, b"vfog.mist")
        || ascii_eq_ignore_case(key, b"chat.complete")
        || ascii_eq_ignore_case(key, b"water.rect")
        || ascii_eq_ignore_case(key, b"free.enabled")
        || ascii_eq_ignore_case(key, b"free.exitoncombat")
        || ascii_eq_ignore_case(key, b"free.togglekey")
        || ascii_eq_ignore_case(key, b"free.upkey")
        || ascii_eq_ignore_case(key, b"free.downkey")
        || ascii_eq_ignore_case(key, b"free.rollleftkey")
        || ascii_eq_ignore_case(key, b"free.rollrightkey")
        || ascii_eq_ignore_case(key, b"free.speed")
        || ascii_eq_ignore_case(key, b"free.leash")
        || ascii_eq_ignore_case(key, b"free.fov")
        || ascii_eq_ignore_case(key, b"free.sens")
        || ascii_eq_ignore_case(key, b"free.turn")
        || ascii_eq_ignore_case(key, b"free.roll")
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r => ensures true))]
pub fn parse_knob_bool(s: &[u8]) -> Option<bool> {
    if ascii_eq_ignore_case(s, b"1")
        || ascii_eq_ignore_case(s, b"true")
        || ascii_eq_ignore_case(s, b"yes")
        || ascii_eq_ignore_case(s, b"on")
    {
        Some(true)
    } else if ascii_eq_ignore_case(s, b"0")
        || ascii_eq_ignore_case(s, b"false")
        || ascii_eq_ignore_case(s, b"no")
        || ascii_eq_ignore_case(s, b"off")
    {
        Some(false)
    } else {
        None
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        lo <= hi,
    ensures
        lo <= r && r <= hi,
        (lo <= v && v <= hi) ==> r == v,
        v < lo ==> r == lo,
        v > hi ==> r == hi,
))]
pub const fn clamp_i32(v: i32, lo: i32, hi: i32) -> i32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn clamp_f32(v: f32, lo: f32, hi: f32) -> f32 {
    if v.total_cmp(&lo).is_lt() {
        lo
    } else if v.total_cmp(&hi).is_gt() {
        hi
    } else {
        v
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.v == bound,
        r.user == bound,
        r.boot == bound,
        r.default_val == default_val,
        !r.enforced,
        r.persisted == persisted,
        !r.session_only,
))]
pub fn knob_model_new(bound: i64, default_val: i64, persisted: bool) -> KnobHoldModel {
    KnobHoldModel {
        v: bound,
        user: bound,
        boot: bound,
        default_val,
        enforced: false,
        persisted,
        session_only: false,
    }
}

/// Set user value: under a server hold, updates only `user` and leaves live `v` intact; never touches `boot`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(m).boot == old(m).boot,
        final(m).enforced == old(m).enforced,
        old(m).enforced ==> (final(m).v == old(m).v && final(m).user == val),
        !old(m).enforced ==> (final(m).v == val && final(m).user == val),
))]
pub fn knob_model_set(m: &mut KnobHoldModel, val: i64) {
    m.user = val;
    if !m.enforced {
        m.v = val;
    }
}

/// Server policy enforce: refuses when non-persisted or session-only; never alters `boot` or `user` once enforced.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        final(m).boot == old(m).boot,
        (!old(m).persisted || old(m).session_only) ==> (!r && final(m).enforced == old(m).enforced && final(m).v == old(m).v && final(m).user == old(m).user),
        (old(m).persisted && !old(m).session_only) ==> (r && final(m).enforced && final(m).v == val && final(m).user == (if old(m).enforced { old(m).user } else { old(m).v })),
))]
pub fn knob_model_enforce(m: &mut KnobHoldModel, val: i64) -> bool {
    if !m.persisted || m.session_only {
        return false;
    }
    if !m.enforced {
        m.user = m.v;
    }
    m.enforced = true;
    m.v = val;
    true
}

/// Release server hold, restoring `v == user` without altering `boot`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(m).boot == old(m).boot,
        !final(m).enforced,
        old(m).enforced ==> final(m).v == old(m).user,
        !old(m).enforced ==> (final(m).v == old(m).v && final(m).user == old(m).user),
))]
pub fn knob_model_release(m: &mut KnobHoldModel) {
    if !m.enforced {
        return;
    }
    m.enforced = false;
    m.v = m.user;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boot_hold_hex_colour_and_text_list_match_selfchecks() {
        let mut h = boot_hold_new();
        assert!(!boot_hold_arm(&mut h));
        assert_eq!(h.held_arms, 1);
        boot_hold_arm_first_run(&mut h);
        assert!(boot_hold_end(&mut h));
        assert!(!boot_hold_end(&mut h));
        assert!(boot_hold_arm(&mut h));

        assert_eq!(parse_hex_colour(b"#112233"), Some(0x112233FF));
        assert_eq!(parse_hex_colour(b"#11223344"), Some(0x11223344));
        assert_eq!(parse_hex_colour(b"#aBcDeF"), Some(0xABCDEFFF));
        assert_eq!(parse_hex_colour(b"#000000"), Some(0x000000FF));
        for bad in [b"".as_slice(), b"#", b"#12345", b"#1234567", b"#123456789", b"#GGGGGG", b"112233"] {
            assert_eq!(parse_hex_colour(bad), None);
        }
        let ch = rgba_channels(0xFF000080);
        assert!((ch[0] - 1.0).abs() < 1e-6 && ch[1] == 0.0 && (ch[3] - 0.5019608).abs() < 1e-6);

        let formatted = text_list_format(&[b";bow *bows*", b"", b"a|b", b"back\\slash", b"x\\"]);
        let parsed = text_list_parse(&formatted);
        assert_eq!(
            parsed,
            alloc::vec![b";bow *bows*".to_vec(), b"a|b".to_vec(), b"back\\slash".to_vec(), b"x\\".to_vec()]
        );
        assert!(text_list_parse(b"|||").is_empty());

        assert!(is_retired_key(b"Walls.Radius"));
        assert!(is_retired_key(b"Chat.Complete"));
        assert!(is_retired_key(b"Water.Rect"));
        assert!(!is_retired_key(b"walls.other"));
        assert!(is_retired_key(b"free.enabled") && is_retired_key(b"Free.RollRightKey") && is_retired_key(b"free.togglekey"));
        assert!(!is_retired_key(b"photo.enabled") && !is_retired_key(b"free.enter"));

        let mut km = knob_model_new(1, 1, true);
        assert!(knob_model_enforce(&mut km, 0));
        knob_model_set(&mut km, 99);
        assert_eq!((km.v, km.user, km.boot), (0, 99, 1));
        knob_model_release(&mut km);
        assert_eq!((km.v, km.enforced, km.boot), (99, false, 1));
    }
}
