//! The GUI pass's decisions for server NUI windows (`cx_host::services::nui::window_style` walks nuklear's queue with
//! them): the window key, the server's id, the properties' ranges, when a window opened, the fade in and fade out, and
//! the copy a fade out keeps. Verus-specified where the decision is integer; the float ones are exercised by tests.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Bytes of `nk_window::name`; the key reads at most one fewer, the last being the terminator.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NAME_BYTES: usize = 64;
/// nuklear's `NK_WINDOW_HIDDEN`; `nk__begin` skips a window carrying it.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WIN_HIDDEN: u32 = 0x4000;
/// A command walk longer than this is a corrupt chain, not a window; a window list longer than this is one too.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_COMMANDS: u32 = 1 << 20;
/// A window's commands are a few KiB; past this one is not copied for a fade out.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_SNAPSHOT: u64 = 1 << 20;
/// More than `nk_window`'s size, which is under 0x200 on both builds: the stand-in window a ghost draws through.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FAKE_WINDOW_BYTES: usize = 0x400;
/// The `nk_command_type`s the pass reads by kind: the clip, the filled rectangle and the image.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CMD_SCISSOR: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CMD_RECT_FILLED: i32 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CMD_IMAGE: i32 = 17;
/// The policy keys' property names, in the order a window reads them.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const PROPS: [&[u8]; 4] = [b"opacity", b"background", b"fadein", b"fadeout"];
/// NUI begins its windows as `JsonWindow::<id>`; the id is what the server chose.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const JSON_PREFIX: &[u8] = b"JsonWindow::";

#[cfg_attr(verus_keep_ghost, verifier::external)]
const FNV_BASIS: u64 = 14_695_981_039_346_656_037;
#[cfg_attr(verus_keep_ghost, verifier::external)]
const FNV_PRIME: u64 = 1_099_511_628_211;

/// A window's key: FNV-1a 64 over its name up to the terminator, at most `NAME_BYTES - 1` bytes.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn name_hash(name: &[u8]) -> u64 {
    let mut h = FNV_BASIS;
    for &b in name.iter().take(NAME_BYTES - 1) {
        if b == 0 {
            break;
        }
        h = (h ^ b as u64).wrapping_mul(FNV_PRIME);
    }
    h
}

/// The name's bytes before the terminator, at most `NAME_BYTES - 1`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn name_bytes(name: &[u8]) -> &[u8] {
    let max = name.len().min(NAME_BYTES - 1);
    let len = name[..max].iter().position(|&b| b == 0).unwrap_or(max);
    &name[..len]
}

/// The server's id of a window: its name past the `JsonWindow::` prefix, or the whole name without one.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn id_of(name: &[u8]) -> &[u8] {
    name.strip_prefix(JSON_PREFIX).unwrap_or(name)
}

/// A policy number: an invariant-culture float, blanks around it allowed, finite. `None` is refused.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn parse_number(text: &[u8]) -> Option<f32> {
    let s = core::str::from_utf8(text).ok()?.trim();
    let v: f32 = s.parse().ok()?;
    if v.is_finite() { Some(v) } else { None }
}

/// A property's value in its range: opacity and background in `[0, 1]`, the fades not below zero. `prop` indexes
/// [`PROPS`].
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn clamp_prop(prop: usize, v: f32) -> f32 {
    if prop < 2 { v.clamp(0.0, 1.0) } else { v.max(0.0) }
}

/// A property's value when the window has none (or a refused one): opaque, no fades.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn default_prop(prop: usize) -> f32 {
    if prop < 2 { 1.0 } else { 0.0 }
}

/// A window whose properties change nothing.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn plain(opacity: f32, background: f32, fade_in_ms: f32, fade_out_ms: f32) -> bool {
    opacity >= 1.0 && background >= 1.0 && fade_in_ms <= 0.0 && fade_out_ms <= 0.0
}

/// The player's `nui.opacity` as the background factor every framed window takes.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn global_background(knob: f32) -> f32 {
    knob.clamp(0.25, 1.0)
}

/// How far a fade of `ms` milliseconds is after `elapsed` ticks of a `freq`-per-second clock, in `[0, 1]`. In
/// single precision, as the managed pass worked it.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn fade(elapsed: i64, freq: i64, ms: f32) -> f32 {
    ((elapsed as f32) * 1000.0 / (freq as f32) / ms).clamp(0.0, 1.0)
}

/// How far a fade out is, unclamped: at one or past it the ghost is gone.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn fade_out_t(elapsed: i64, freq: i64, ms: f32) -> f32 {
    (elapsed as f32) * 1000.0 / (freq as f32) / ms
}

/// A window drawn this frame that was not drawn the frame before has just opened.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        frame > i64::MIN,
    ensures
        r == (last_frame != frame - 1),
))]
pub fn opened(last_frame: i64, frame: i64) -> bool {
    last_frame != frame - 1
}

/// When a window's ghost started fading: the frame after it was last drawn, unless it already had.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        frame > i64::MIN,
    ensures
        (last_frame == frame - 1 && ghost_at == 0) ==> r == now,
        !(last_frame == frame - 1 && ghost_at == 0) ==> r == ghost_at,
))]
pub fn ghost_start(last_frame: i64, frame: i64, ghost_at: i64, now: i64) -> i64 {
    if last_frame == frame - 1 && ghost_at == 0 { now } else { ghost_at }
}

/// The bytes a fade out copies of a window's commands, `[begin, min(end, allocated))`, or zero when that is empty
/// or past [`MAX_SNAPSHOT`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= MAX_SNAPSHOT,
        r > 0 ==> r == (if end < allocated { end } else { allocated }) - begin,
        (if end < allocated { end } else { allocated }) <= begin ==> r == 0,
))]
pub fn snapshot_len(begin: u64, end: u64, allocated: u64) -> u64 {
    let end = if end < allocated { end } else { allocated };
    if end <= begin || end - begin > MAX_SNAPSHOT { 0 } else { end - begin }
}

/// The step a copied command chain takes: on to `rel` while it moves forward inside the copy of `len` bytes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (rel > pos && rel < len),
))]
pub fn chain_continues(rel: u64, pos: u64, len: u64) -> bool {
    rel > pos && rel < len
}

/// The alpha of a framed window's drop shadow when the window has properties to apply: none below a twentieth of
/// background or opacity, none on a fade in's opening frame, otherwise opacity times background, times the fade in.
/// `fade_in` is the fade in's progress, or `None` with no fade in; `shown` is whether the window has been drawn
/// this frame since it opened.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn shadow_alpha(opacity: f32, background: f32, fade_in: Option<f32>, shown: bool) -> f32 {
    if background <= 0.05 || opacity <= 0.05 {
        return 0.0;
    }
    let a = opacity * background;
    match fade_in {
        None => a,
        Some(_) if !shown => 0.0,
        Some(t) => a * t,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_of_ab_is_fnv1a64() {
        assert_eq!(name_hash(b"ab\0garbage"), 0x089c_4407_b545_986a);
        assert_eq!(name_hash(b"ab"), 0x089c_4407_b545_986a);
        assert_eq!(name_hash(b""), FNV_BASIS);
    }

    #[test]
    fn hash_reads_at_most_63_bytes() {
        let long = [b'x'; 80];
        assert_eq!(name_hash(&long), name_hash(&long[..63]));
        assert_ne!(name_hash(&long[..63]), name_hash(&long[..62]));
        assert_eq!(name_bytes(&long).len(), 63);
        assert_eq!(name_bytes(b"ab\0cd"), b"ab");
    }

    #[test]
    fn id_strips_the_json_prefix_only() {
        assert_eq!(id_of(b"JsonWindow::cxladder_nui"), b"cxladder_nui");
        assert_eq!(id_of(b"ContentIndex::Browser"), b"ContentIndex::Browser");
    }

    #[test]
    fn numbers_parse_like_invariant_floats() {
        assert_eq!(parse_number(b"0.5"), Some(0.5));
        assert_eq!(parse_number(b" 150 "), Some(150.0));
        assert_eq!(parse_number(b"1e2"), Some(100.0));
        assert_eq!(parse_number(b"-.5"), Some(-0.5));
        assert_eq!(parse_number(b"banana"), None);
        assert_eq!(parse_number(b"inf"), None);
        assert_eq!(parse_number(b"NaN"), None);
        assert_eq!(parse_number(b""), None);
    }

    #[test]
    fn props_clamp_into_range() {
        assert_eq!(clamp_prop(0, 0.5), 0.5);
        assert_eq!(clamp_prop(1, 2.0), 1.0);
        assert_eq!(clamp_prop(0, -1.0), 0.0);
        assert_eq!(clamp_prop(2, 150.0), 150.0);
        assert_eq!(clamp_prop(3, -5.0), 0.0);
        assert_eq!(default_prop(0), 1.0);
        assert_eq!(default_prop(3), 0.0);
    }

    #[test]
    fn a_default_window_is_plain() {
        assert!(plain(1.0, 1.0, 0.0, 0.0));
        assert!(!plain(0.9, 1.0, 0.0, 0.0));
        assert!(!plain(1.0, 1.0, 0.0, 10.0));
    }

    #[test]
    fn fades_and_opening() {
        assert_eq!(fade(500, 1000, 1000.0), 0.5);
        assert_eq!(fade(5000, 1000, 1000.0), 1.0);
        assert_eq!(fade(-1, 1000, 1000.0), 0.0);
        assert_eq!(fade_out_t(2000, 1000, 1000.0), 2.0);
        assert!(opened(5, 10));
        assert!(!opened(9, 10));
        assert_eq!(ghost_start(9, 10, 0, 77), 77);
        assert_eq!(ghost_start(9, 10, 12, 77), 12);
        assert_eq!(ghost_start(4, 10, 0, 77), 0);
        assert_eq!(global_background(0.1), 0.25);
    }

    #[test]
    fn snapshots_are_bounded() {
        assert_eq!(snapshot_len(100, 300, 1000), 200);
        assert_eq!(snapshot_len(100, 300, 200), 100);
        assert_eq!(snapshot_len(300, 300, 1000), 0);
        assert_eq!(snapshot_len(0, MAX_SNAPSHOT + 1, u64::MAX), 0);
        assert!(chain_continues(80, 0, 240));
        assert!(!chain_continues(240, 160, 240));
        assert!(!chain_continues(80, 80, 240));
    }

    #[test]
    fn shadow_follows_opacity_background_and_fade() {
        assert_eq!(shadow_alpha(1.0, 0.04, None, true), 0.0);
        assert_eq!(shadow_alpha(0.5, 0.5, None, true), 0.25);
        assert_eq!(shadow_alpha(1.0, 1.0, Some(0.5), false), 0.0);
        assert_eq!(shadow_alpha(1.0, 0.5, Some(0.5), true), 0.25);
    }
}
