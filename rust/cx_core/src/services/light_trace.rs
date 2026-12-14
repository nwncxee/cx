//! Verified lighting-trace predicates, labels, and edge tracking (`LightTraceLines.cs`, `LightTraceService.cs`).

use crate::math::abs_f32;
use crate::services::day_night::DayNightPhase;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PERIOD_MS: i64 = 1000;
pub const COLOUR_EPS: f32 = 0.5 / 255.0;
pub const DIR_EPS: f32 = 1e-3;
pub const FOG_EPS: f32 = 0.5;
pub const SHADOW_EPS: f32 = 0.01;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOG_AMOUNT_MINOR: u8 = 0x09;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= 7,
        (r == 1) <==> minor == 0x01,
        (r == 2) <==> minor == 0x05,
        (r == 3) <==> minor == 0x06,
        (r == 4) <==> minor == 0x08,
        (r == 5) <==> minor == 0x09,
        (r == 6) <==> (minor == 0x0e || minor == 0x0f || minor == 0x11 || minor == 0x12),
        (r == 7) <==> (minor == 0x10 || minor == 0x13),
))]
pub const fn minor_code(minor: u8) -> u8 {
    match minor {
        0x01 => 1,
        0x05 => 2,
        0x06 => 3,
        0x08 => 4,
        0x09 => 5,
        0x0e | 0x0f | 0x11 | 0x12 => 6,
        0x10 | 0x13 => 7,
        _ => 0,
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn minor_name(minor: u8) -> Option<&'static str> {
    match minor_code(minor) {
        1 => Some("area-entry"),
        2 => Some("static-lights"),
        3 => Some("change-day-night"),
        4 => Some("fog-colour"),
        5 => Some("fog-amount"),
        6 => Some("light-colour"),
        7 => Some("light-direction"),
        _ => None,
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (last_ms < 0 || (now_ms >= last_ms && now_ms - last_ms >= period_ms)),
))]
pub const fn due_window(now_ms: i64, last_ms: i64, period_ms: i64) -> bool {
    last_ms < 0 || (now_ms >= last_ms && now_ms - last_ms >= period_ms)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn moved_v3(ax: f32, ay: f32, az: f32, bx: f32, by: f32, bz: f32, eps: f32) -> bool {
    abs_f32(ax - bx) > eps || abs_f32(ay - by) > eps || abs_f32(az - bz) > eps
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn triples_differ(
    a_amb: [f32; 3],
    a_dif: [f32; 3],
    a_dir: [f32; 3],
    b_amb: [f32; 3],
    b_dif: [f32; 3],
    b_dir: [f32; 3],
) -> bool {
    moved_v3(a_amb[0], a_amb[1], a_amb[2], b_amb[0], b_amb[1], b_amb[2], COLOUR_EPS)
        || moved_v3(a_dif[0], a_dif[1], a_dif[2], b_dif[0], b_dif[1], b_dif[2], COLOUR_EPS)
        || moved_v3(a_dir[0], a_dir[1], a_dir[2], b_dir[0], b_dir[1], b_dir[2], DIR_EPS)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn due_triple(
    now_ms: i64,
    last_ms: i64,
    last_amb: [f32; 3],
    last_dif: [f32; 3],
    last_dir: [f32; 3],
    next_amb: [f32; 3],
    next_dif: [f32; 3],
    next_dir: [f32; 3],
) -> bool {
    if last_ms < 0 {
        return true;
    }
    due_window(now_ms, last_ms, PERIOD_MS)
        && triples_differ(next_amb, next_dif, next_dir, last_amb, last_dif, last_dir)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn due_scalar(now_ms: i64, last_ms: i64, last: f32, next: f32, eps: f32) -> bool {
    if last_ms < 0 {
        return true;
    }
    due_window(now_ms, last_ms, PERIOD_MS) && abs_f32(next - last) > eps
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn due_fog(
    now_ms: i64,
    last_ms: i64,
    last_n: f32,
    next_n: f32,
    last_rgb: [f32; 3],
    next_rgb: [f32; 3],
) -> bool {
    if last_ms < 0 {
        return true;
    }
    due_window(now_ms, last_ms, PERIOD_MS)
        && (abs_f32(next_n - last_n) > FOG_EPS
            || moved_v3(
                next_rgb[0],
                next_rgb[1],
                next_rgb[2],
                last_rgb[0],
                last_rgb[1],
                last_rgb[2],
                COLOUR_EPS,
            ))
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn fog_kept(x: f32, y: f32, z: f32) -> bool {
    x <= -1e6 && y <= -1e6 && z <= -1e6
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightTraceSnapshot {
    pub applied_amb: [f32; 3],
    pub applied_dif: [f32; 3],
    pub applied_dir: [f32; 3],
    pub sent_amb: [f32; 3],
    pub sent_dif: [f32; 3],
    pub sent_dir: [f32; 3],
    pub applied_at: i64,
    pub applied_seen: bool,
    pub alloy_amb: [f32; 3],
    pub alloy_dif: [f32; 3],
    pub alloy_dir: [f32; 3],
    pub alloy_at: i64,
    pub fog: f32,
    pub fog_sent: f32,
    pub fog_rgb: [f32; 3],
    pub fog_rgb_sent: [f32; 3],
    pub fog_at: i64,
    pub fog_seen: bool,
    pub in_fog_packet: bool,
    pub shadow_sent: f32,
    pub shadow_at: i64,
    pub transition: DayNightPhase,
    pub transition_at: i64,
    pub flashing: bool,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExLightTraceSnapshot(LightTraceSnapshot);

} // verus!

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !r.applied_seen && !r.fog_seen && !r.flashing && !r.in_fog_packet,
        r.applied_at == -1 && r.alloy_at == -1 && r.fog_at == -1 && r.shadow_at == -1,
        r.transition == DayNightPhase::None,
))]
pub fn light_trace_snapshot_new() -> LightTraceSnapshot {
    LightTraceSnapshot {
        applied_amb: [0.0; 3],
        applied_dif: [0.0; 3],
        applied_dir: [0.0; 3],
        sent_amb: [0.0; 3],
        sent_dif: [0.0; 3],
        sent_dir: [0.0; 3],
        applied_at: -1,
        applied_seen: false,
        alloy_amb: [0.0; 3],
        alloy_dif: [0.0; 3],
        alloy_dir: [0.0; 3],
        alloy_at: -1,
        fog: 0.0,
        fog_sent: 0.0,
        fog_rgb: [0.0; 3],
        fog_rgb_sent: [0.0; 3],
        fog_at: -1,
        fog_seen: false,
        in_fog_packet: false,
        shadow_sent: 0.0,
        shadow_at: -1,
        transition: DayNightPhase::None,
        transition_at: 0,
        flashing: false,
    }
}

impl LightTraceSnapshot {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            applied_amb: [0.0; 3],
            applied_dif: [0.0; 3],
            applied_dir: [0.0; 3],
            sent_amb: [0.0; 3],
            sent_dif: [0.0; 3],
            sent_dir: [0.0; 3],
            applied_at: -1,
            applied_seen: false,
            alloy_amb: [0.0; 3],
            alloy_dif: [0.0; 3],
            alloy_dir: [0.0; 3],
            alloy_at: -1,
            fog: 0.0,
            fog_sent: 0.0,
            fog_rgb: [0.0; 3],
            fog_rgb_sent: [0.0; 3],
            fog_at: -1,
            fog_seen: false,
            in_fog_packet: false,
            shadow_sent: 0.0,
            shadow_at: -1,
            transition: DayNightPhase::None,
            transition_at: 0,
            flashing: false,
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            !final(self).applied_seen && !final(self).fog_seen && !final(self).flashing,
            final(self).applied_at == -1 && final(self).alloy_at == -1 && final(self).fog_at == -1 && final(self).shadow_at == -1,
            final(self).in_fog_packet == old(self).in_fog_packet,
            final(self).transition == old(self).transition,
    ))]
    pub fn reset_on_arm(&mut self) {
        self.applied_seen = false;
        self.fog_seen = false;
        self.flashing = false;
        self.applied_at = -1;
        self.alloy_at = -1;
        self.fog_at = -1;
        self.shadow_at = -1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_trace_predicates_and_reset_match_selfcheck() {
        assert_eq!(minor_name(0x01), Some("area-entry"));
        assert_eq!(minor_name(0x09), Some("fog-amount"));
        assert_eq!(minor_name(0x13), Some("light-direction"));
        assert_eq!(minor_name(0x02), None);
        assert!(fog_kept(-1e7, -1e7, -1e7));
        assert!(!fog_kept(0.1, 0.2, 0.3));
        assert!(due_scalar(0, -1, 0.0, 0.0, SHADOW_EPS));
        assert!(!due_scalar(500, 0, 0.0, 0.5, SHADOW_EPS));
        assert!(due_scalar(1000, 0, 0.0, 0.02, SHADOW_EPS));
        assert!(!due_scalar(1000, 0, 0.5, 0.505, SHADOW_EPS));

        let z = [0.0; 3];
        let moved = [0.01, 0.0, 0.0];
        assert!(due_triple(0, -1, z, z, z, z, z, z));
        assert!(!due_triple(999, 0, z, z, z, moved, z, z));
        assert!(due_triple(1000, 0, z, z, z, moved, z, z));
        assert!(!due_triple(1000, 0, z, z, z, z, z, z));

        let mut s = light_trace_snapshot_new();
        s.applied_seen = true;
        s.fog_seen = true;
        s.flashing = true;
        s.applied_at = 500;
        s.reset_on_arm();
        assert!(!s.applied_seen && !s.fog_seen && !s.flashing && s.applied_at == -1);
    }
}
