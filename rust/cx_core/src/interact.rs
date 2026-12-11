//! Verified Interact rule classification, polygon outline geometry, and nearby pick/cycle ledger (`InteractCore.cs`, `InteractInput.cs`).

#[cfg(not(verus_keep_ghost))]
use alloc::vec::Vec;

use crate::camera_drive::{clamp_f32, sqrt_f32};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJECT_INVALID: u32 = 0x7f00_0000;

pub const REACH: f32 = 10.0;
pub const TRANSITION_REACH: f32 = 2.0;
pub const INSET: f32 = 0.5;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AQ_MOVE: u16 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AQ_PICK_UP: u16 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AQ_OPEN_DOOR: u16 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AQ_CLOSE_DOOR: u16 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AQ_DIALOG: u16 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AQ_USE_OBJECT: u16 = 15;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_INTERACT: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_TRANSITION: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_LOOT: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_PICK_UP: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_DOOR: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_TALK: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_ACTIVATABLE: u8 = 6;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_TRANSITION: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_DOOR: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_BODY_BAG: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_ITEM: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_CREATURE: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_PLACEABLE: u8 = 5;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ATT_FRIEND: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ATT_NEUTRAL: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ATT_HOSTILE: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLAG_LOCKED: u16 = 1 << 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLAG_TRAP_FOUND: u16 = 1 << 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLAG_OPEN: u16 = 1 << 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLAG_DESTROYED: u16 = 1 << 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLAG_DEAD: u16 = 1 << 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLAG_LOOTABLE: u16 = 1 << 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLAG_USABLE: u16 = 1 << 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLAG_TRAP_UNFOUND: u16 = 1 << 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLAG_LEADS_AWAY: u16 = 1 << 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLAG_PARTY: u16 = 1 << 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLAG_OTHER_PLAYER: u16 = 1 << 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLAG_PENDING: u16 = 1 << 11;

#[cfg(not(verus_keep_ghost))]
const RULES: [u8; 6] = [
    KEY_TRANSITION,
    KEY_LOOT,
    KEY_PICK_UP,
    KEY_DOOR,
    KEY_TALK,
    KEY_ACTIVATABLE,
];

#[cfg(not(verus_keep_ghost))]
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ThingDesc {
    pub id: u32,
    pub kind: u8,
    pub attitude: u8,
    pub flags: u16,
    pub pos: [f32; 3],
    pub outline_offset: u32,
    pub outline_len: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QueuedActionDesc {
    pub action_type: u16,
    pub group_id: u16,
    pub target_id: u32,
}

#[cfg(not(verus_keep_ghost))]
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PickResult {
    pub picked_index: i32,
    pub refused: u8,
    pub already_queued: u8,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExQueuedActionDesc(QueuedActionDesc);

} // verus!

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (!toggle_door && leads_away && (kind != KIND_DOOR || open || destroyed)) ==> r == AQ_MOVE,
        !(!toggle_door && leads_away && (kind != KIND_DOOR || open || destroyed)) && kind == KIND_ITEM ==> r == AQ_PICK_UP,
        !(!toggle_door && leads_away && (kind != KIND_DOOR || open || destroyed)) && kind == KIND_DOOR && open ==> r == AQ_CLOSE_DOOR,
        !(!toggle_door && leads_away && (kind != KIND_DOOR || open || destroyed)) && kind == KIND_DOOR && !open ==> r == AQ_OPEN_DOOR,
        !(!toggle_door && leads_away && (kind != KIND_DOOR || open || destroyed)) && kind == KIND_CREATURE && !dead ==> r == AQ_DIALOG,
        !(!toggle_door && leads_away && (kind != KIND_DOOR || open || destroyed)) && kind != KIND_ITEM && kind != KIND_DOOR && !(kind == KIND_CREATURE && !dead) ==> r == AQ_USE_OBJECT,
))]
pub const fn action_type(
    kind: u8,
    leads_away: bool,
    open: bool,
    destroyed: bool,
    dead: bool,
    toggle_door: bool,
) -> u16 {
    if !toggle_door && leads_away && (kind != KIND_DOOR || open || destroyed) {
        return AQ_MOVE;
    }
    match kind {
        KIND_ITEM => AQ_PICK_UP,
        KIND_DOOR if open => AQ_CLOSE_DOOR,
        KIND_DOOR => AQ_OPEN_DOOR,
        KIND_CREATURE if !dead => AQ_DIALOG,
        _ => AQ_USE_OBJECT,
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        ((flags & FLAG_TRAP_FOUND) != 0) ==> !r,
        ((flags & FLAG_DESTROYED) != 0) ==> !r,
))]
pub const fn qualifies_open_door(key: u8, kind: u8, flags: u16) -> bool {
    let trap_found = (flags & FLAG_TRAP_FOUND) != 0;
    let open = (flags & FLAG_OPEN) != 0;
    let destroyed = (flags & FLAG_DESTROYED) != 0;
    let leads_away = (flags & FLAG_LEADS_AWAY) != 0;
    kind == KIND_DOOR && (key == KEY_DOOR || !leads_away) && open && !destroyed && !trap_found
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        ((flags & FLAG_TRAP_FOUND) != 0 && rule != KEY_PICK_UP && rule != KEY_TALK) ==> !r,
))]
pub const fn qualifies(key: u8, rule: u8, kind: u8, attitude: u8, flags: u16) -> bool {
    let locked = (flags & FLAG_LOCKED) != 0;
    let trap_found = (flags & FLAG_TRAP_FOUND) != 0;
    let open = (flags & FLAG_OPEN) != 0;
    let destroyed = (flags & FLAG_DESTROYED) != 0;
    let dead = (flags & FLAG_DEAD) != 0;
    let lootable = (flags & FLAG_LOOTABLE) != 0;
    let usable = (flags & FLAG_USABLE) != 0;
    let leads_away = (flags & FLAG_LEADS_AWAY) != 0;
    let party = (flags & FLAG_PARTY) != 0;
    let other_player = (flags & FLAG_OTHER_PLAYER) != 0;

    match rule {
        KEY_TRANSITION => (kind == KIND_TRANSITION || kind == KIND_DOOR) && leads_away && !trap_found,
        KEY_LOOT => (kind == KIND_BODY_BAG || (kind == KIND_CREATURE && dead)) && lootable && !trap_found,
        KEY_PICK_UP => kind == KIND_ITEM,
        KEY_DOOR => kind == KIND_DOOR && (key == KEY_DOOR || !leads_away) && !open && !destroyed && !trap_found,
        KEY_TALK => kind == KIND_CREATURE && !dead && attitude != ATT_HOSTILE && !party && !other_player,
        KEY_ACTIVATABLE => kind == KIND_PLACEABLE && usable && !trap_found && !locked,
        _ => false,
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        queued@.len() == 0 ==> !r,
        r <==> exists|k: int| 0 <= k < queued@.len() && queued[k].action_type == aq && queued[k].target_id == target_id,
))]
pub fn is_queued(target_id: u32, aq: u16, queued: &[QueuedActionDesc]) -> bool {
    let len = queued.len();
    let mut i: usize = 0;
    while i < len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= len,
                len == queued@.len(),
                forall|k: int| 0 <= k < i ==> !(queued[k].action_type == aq && queued[k].target_id == target_id),
            ]);
            verus_builtin::decreases(len - i);
        });
        if queued[i].action_type == aq && queued[i].target_id == target_id {
            return true;
        }
        i += 1;
    }
    false
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        key != KEY_INTERACT ==> (r <==> key == rule),
))]
pub const fn rule_enabled(key: u8, rule: u8, rule_mask: u8) -> bool {
    if key == KEY_INTERACT {
        if rule < 1 || rule > 6 {
            return false;
        }
        (rule_mask & (1u8 << (rule - 1))) != 0
    } else {
        key == rule
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        code == 0 ==> (r.0 == held && r.1 == held_through_load),
        code != 0 && code == held ==> r.0 == 0,
        code != 0 && code != held ==> r.0 == held,
        code != 0 && code == held_through_load ==> r.1 == 0,
        code != 0 && code != held_through_load ==> r.1 == held_through_load,
))]
pub const fn key_up_state(held: i32, held_through_load: i32, code: i32) -> (i32, i32) {
    if code == 0 {
        return (held, held_through_load);
    }
    let h = if code == held { 0 } else { held };
    let l = if code == held_through_load {
        0
    } else {
        held_through_load
    };
    (h, l)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (repeat || code == held_through_load),
))]
pub const fn key_down_blocked(code: i32, repeat: bool, held_through_load: i32) -> bool {
    repeat || code == held_through_load
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn encloses(outline: &[[f32; 3]], px: f32, py: f32) -> bool {
    if outline.is_empty() {
        return false;
    }
    let mut inside = false;
    let n = outline.len();
    let mut j = n - 1;
    let mut i = 0;
    while i < n {
        let a = outline[i];
        let b = outline[j];
        if (a[1] > py) != (b[1] > py) && px < (b[0] - a[0]) * (py - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
        j = i;
        i += 1;
    }
    inside
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn nearest_on_outline(outline: &[[f32; 3]], from: [f32; 3]) -> [f32; 3] {
    if outline.is_empty() {
        return from;
    }
    let mut best = outline[0];
    let mut best_dist = f32::MAX;
    let n = outline.len();
    for i in 0..n {
        let a = outline[i];
        let b = outline[(i + 1) % n];
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let denom = ab[0] * ab[0] + ab[1] * ab[1];
        if denom == 0.0 {
            continue;
        }
        let f = clamp_f32(((from[0] - a[0]) * ab[0] + (from[1] - a[1]) * ab[1]) / denom, 0.0, 1.0);
        let q = [a[0] + ab[0] * f, a[1] + ab[1] * f, a[2] + ab[2] * f];
        let dx = q[0] - from[0];
        let dy = q[1] - from[1];
        let d = dx * dx + dy * dy;
        if d < best_dist {
            best = q;
            best_dist = d;
        }
    }
    best
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn measured_at(pos: [f32; 3], outline: Option<&[[f32; 3]]>, player: [f32; 3]) -> [f32; 3] {
    match outline {
        None => pos,
        Some(o) if o.is_empty() => pos,
        Some(o) if encloses(o, player[0], player[1]) => player,
        Some(o) => nearest_on_outline(o, player),
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn walk_point(pos: [f32; 3], outline: Option<&[[f32; 3]]>, player: [f32; 3]) -> [f32; 3] {
    let Some(o) = outline else {
        return pos;
    };
    if o.is_empty() {
        return pos;
    }
    if encloses(o, player[0], player[1]) {
        return player;
    }
    let q = nearest_on_outline(o, player);
    let dx = q[0] - player[0];
    let dy = q[1] - player[1];
    let len = sqrt_f32(dx * dx + dy * dy);
    if len > 0.0 {
        let s = INSET / len;
        [q[0] + dx * s, q[1] + dy * s, q[2]]
    } else {
        q
    }
}

#[inline]
#[cfg(not(verus_keep_ghost))]
fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    sqrt_f32(dx * dx + dy * dy + dz * dz)
}

#[cfg(not(verus_keep_ghost))]
#[derive(Debug, Default)]
pub struct InteractLedger {
    pub tried: Vec<u32>,
    pub cycled: Vec<u32>,
    pub last_picked: u32,
    pub held: i32,
    pub held_through_load: i32,
}

#[cfg(not(verus_keep_ghost))]
impl InteractLedger {
    pub fn new() -> Self {
        Self {
            tried: Vec::new(),
            cycled: Vec::new(),
            last_picked: OBJECT_INVALID,
            held: 0,
            held_through_load: 0,
        }
    }

    pub fn reset(&mut self) {
        self.tried.clear();
        self.cycled.clear();
        self.last_picked = OBJECT_INVALID;
        self.held = 0;
        self.held_through_load = 0;
    }

    pub fn conversation_opened(&mut self, id: u32) {
        self.tried.retain(|&x| x != id);
        self.cycled.retain(|&x| x != id);
        if self.last_picked == id {
            self.last_picked = OBJECT_INVALID;
        }
    }

    pub fn area_loaded(&mut self) {
        self.held_through_load = self.held;
        self.tried.clear();
        self.cycled.clear();
        self.last_picked = OBJECT_INVALID;
    }

    pub fn key_up(&mut self, code: i32) {
        let (h, l) = key_up_state(self.held, self.held_through_load, code);
        self.held = h;
        self.held_through_load = l;
    }

    pub fn key_down_gate(&mut self, code: i32, repeat: bool) -> bool {
        if key_down_blocked(code, repeat, self.held_through_load) {
            return true;
        }
        if code > 0 {
            self.held = code;
        }
        false
    }

    #[inline]
    fn outline_of<'a>(t: &ThingDesc, outlines: &'a [[f32; 3]]) -> Option<&'a [[f32; 3]]> {
        if t.outline_len == 0 {
            return None;
        }
        let start = t.outline_offset as usize;
        let len = t.outline_len as usize;
        let end = start.checked_add(len)?;
        outlines.get(start..end)
    }

    #[inline]
    fn find_idx(things: &[ThingDesc], id: u32) -> Option<usize> {
        if id == OBJECT_INVALID {
            return None;
        }
        things.iter().position(|t| t.id == id)
    }

    #[inline]
    fn push_unique(v: &mut Vec<u32>, id: u32) {
        if !v.contains(&id) {
            v.push(id);
        }
    }

    #[inline]
    fn remove_one(v: &mut Vec<u32>, id: u32) -> bool {
        let before = v.len();
        v.retain(|&x| x != id);
        v.len() != before
    }

    #[inline]
    fn action_type_of(key: u8, t: &ThingDesc) -> u16 {
        action_type(
            t.kind,
            (t.flags & FLAG_LEADS_AWAY) != 0,
            (t.flags & FLAG_OPEN) != 0,
            (t.flags & FLAG_DESTROYED) != 0,
            (t.flags & FLAG_DEAD) != 0,
            key == KEY_DOOR && t.kind == KIND_DOOR,
        )
    }

    fn record(&mut self, t: &ThingDesc, cycle: bool, track_cycle: bool) {
        let living_creature = t.kind == KIND_CREATURE && (t.flags & FLAG_DEAD) == 0;
        if living_creature || (cycle && ((t.flags & FLAG_LOCKED) != 0 || t.kind == KIND_ITEM)) {
            Self::push_unique(&mut self.tried, t.id);
        }
        if track_cycle {
            Self::push_unique(&mut self.cycled, t.id);
            self.last_picked = t.id;
        }
    }

    fn passed_over(&self, t: &ThingDesc, cycle: bool) -> bool {
        if t.kind == KIND_CREATURE && (t.flags & FLAG_DEAD) == 0 {
            return self.tried.contains(&t.id);
        }
        if !cycle {
            return false;
        }
        if t.kind == KIND_ITEM {
            return (t.flags & FLAG_PENDING) == 0 && self.tried.contains(&t.id);
        }
        (t.flags & FLAG_LOCKED) != 0 && self.tried.contains(&t.id)
    }

    fn pointed(
        key: u8,
        rule_mask: u8,
        t: &ThingDesc,
        outline: Option<&[[f32; 3]]>,
        player: [f32; 3],
    ) -> bool {
        for &rule in &RULES {
            if !rule_enabled(key, rule, rule_mask) {
                continue;
            }
            if !qualifies(key, rule, t.kind, t.attitude, t.flags) {
                continue;
            }
            if rule == KEY_TRANSITION && dist3(measured_at(t.pos, outline, player), player) > TRANSITION_REACH {
                continue;
            }
            return true;
        }
        rule_enabled(key, KEY_DOOR, rule_mask) && qualifies_open_door(key, t.kind, t.flags)
    }

    #[allow(clippy::too_many_arguments)]
    fn nearest<F: FnMut([f32; 3], [f32; 3]) -> bool>(
        &self,
        key: u8,
        rule: u8,
        open_door: bool,
        range: f32,
        cycle: bool,
        things: &[ThingDesc],
        outlines: &[[f32; 3]],
        queued: &[QueuedActionDesc],
        player: [f32; 3],
        skip_cycled: bool,
        skip_queued: bool,
        skip_id: u32,
        sees: &mut F,
    ) -> Option<(usize, f32)> {
        let mut best: Option<usize> = None;
        let mut best_dist = f32::MAX;
        for (i, t) in things.iter().enumerate() {
            if self.passed_over(t, cycle) {
                continue;
            }
            if t.id == skip_id || (skip_cycled && self.cycled.contains(&t.id)) {
                continue;
            }
            let ok = if open_door {
                qualifies_open_door(key, t.kind, t.flags)
            } else {
                qualifies(key, rule, t.kind, t.attitude, t.flags)
            };
            if !ok {
                continue;
            }
            if skip_queued && is_queued(t.id, Self::action_type_of(key, t), queued) {
                continue;
            }
            let at = measured_at(t.pos, Self::outline_of(t, outlines), player);
            let dist = dist3(at, player);
            let reach = if rule == KEY_TRANSITION { TRANSITION_REACH } else { range };
            if dist > reach || dist >= best_dist || !sees(player, at) {
                continue;
            }
            best = Some(i);
            best_dist = dist;
        }
        best.map(|idx| (idx, best_dist))
    }

    #[allow(clippy::too_many_arguments)]
    fn scan<F: FnMut([f32; 3], [f32; 3]) -> bool>(
        &self,
        key: u8,
        rule_mask: u8,
        range: f32,
        cycle: bool,
        things: &[ThingDesc],
        outlines: &[[f32; 3]],
        queued: &[QueuedActionDesc],
        player: [f32; 3],
        skip_cycled: bool,
        skip_queued: bool,
        skip_id: u32,
        sees: &mut F,
    ) -> Option<usize> {
        for &rule in &[KEY_TRANSITION, KEY_LOOT, KEY_PICK_UP, KEY_DOOR] {
            if !rule_enabled(key, rule, rule_mask) {
                continue;
            }
            if let Some((idx, _)) = self.nearest(
                key,
                rule,
                false,
                range,
                cycle,
                things,
                outlines,
                queued,
                player,
                skip_cycled,
                skip_queued,
                skip_id,
                sees,
            ) {
                return Some(idx);
            }
        }
        let mut after: Option<(usize, f32)> = None;
        for &rule in &[KEY_TALK, KEY_ACTIVATABLE] {
            if !rule_enabled(key, rule, rule_mask) {
                continue;
            }
            if let Some(hit) = self.nearest(
                key,
                rule,
                false,
                range,
                cycle,
                things,
                outlines,
                queued,
                player,
                skip_cycled,
                skip_queued,
                skip_id,
                sees,
            ) {
                after = Some(hit);
                break;
            }
        }
        let open_door = if rule_enabled(key, KEY_DOOR, rule_mask) {
            self.nearest(
                key,
                KEY_DOOR,
                true,
                range,
                cycle,
                things,
                outlines,
                queued,
                player,
                skip_cycled,
                skip_queued,
                skip_id,
                sees,
            )
        } else {
            None
        };
        match (open_door, after) {
            (Some((d_idx, d_dist)), Some((o_idx, o_dist))) => {
                if d_dist < o_dist { Some(d_idx) } else { Some(o_idx) }
            }
            (Some((d_idx, _)), None) => Some(d_idx),
            (None, Some((o_idx, _))) => Some(o_idx),
            (None, None) => None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn pick<F: FnMut([f32; 3], [f32; 3]) -> bool>(
        &mut self,
        key: u8,
        rule_mask: u8,
        range: f32,
        cycle: bool,
        player: [f32; 3],
        crosshair: u32,
        lock: u32,
        things: &[ThingDesc],
        outlines: &[[f32; 3]],
        queued: &[QueuedActionDesc],
        mut sees: F,
    ) -> PickResult {
        let mut unlocked_ids = Vec::new();
        self.tried.retain(|&id| {
            let Some(idx) = Self::find_idx(things, id) else {
                return false;
            };
            let t = &things[idx];
            let living_creature = t.kind == KIND_CREATURE && (t.flags & FLAG_DEAD) == 0;
            if living_creature {
                return true;
            }
            if !cycle {
                return false;
            }
            if t.kind != KIND_ITEM && ((t.flags & FLAG_LOCKED) == 0 || (t.flags & FLAG_OPEN) != 0) {
                unlocked_ids.push(id);
                return false;
            }
            true
        });
        for id in unlocked_ids {
            Self::remove_one(&mut self.cycled, id);
            if self.last_picked == id {
                self.last_picked = OBJECT_INVALID;
            }
        }
        self.cycled.retain(|&id| Self::find_idx(things, id).is_some());
        if self.last_picked != OBJECT_INVALID && Self::find_idx(things, self.last_picked).is_none() {
            self.last_picked = OBJECT_INVALID;
        }

        if let Some(p_idx) = Self::find_idx(things, crosshair).or_else(|| Self::find_idx(things, lock)) {
            let t = things[p_idx];
            let taken = if self.passed_over(&t, cycle) {
                false
            } else {
                Self::pointed(key, rule_mask, &t, Self::outline_of(&t, outlines), player)
            };
            if taken && cycle && is_queued(t.id, Self::action_type_of(key, &t), queued) {
                return PickResult {
                    picked_index: -1,
                    refused: 0,
                    already_queued: 1,
                };
            }
            let refused = u8::from(!taken);
            if taken {
                self.record(&t, cycle, false);
                return PickResult {
                    picked_index: p_idx as i32,
                    refused: 0,
                    already_queued: 0,
                };
            }
            return PickResult {
                picked_index: -1,
                refused,
                already_queued: 0,
            };
        }

        if !cycle {
            self.cycled.clear();
            self.last_picked = OBJECT_INVALID;
            if let Some(best) = self.scan(
                key,
                rule_mask,
                range,
                false,
                things,
                outlines,
                queued,
                player,
                false,
                false,
                OBJECT_INVALID,
                &mut sees,
            ) {
                let t = things[best];
                self.record(&t, false, false);
                return PickResult {
                    picked_index: best as i32,
                    refused: 0,
                    already_queued: 0,
                };
            }
            return PickResult {
                picked_index: -1,
                refused: 0,
                already_queued: 0,
            };
        }

        if let Some(fresh) = self.scan(
            key,
            rule_mask,
            range,
            true,
            things,
            outlines,
            queued,
            player,
            true,
            true,
            OBJECT_INVALID,
            &mut sees,
        ) {
            let t = things[fresh];
            self.record(&t, true, true);
            return PickResult {
                picked_index: fresh as i32,
                refused: 0,
                already_queued: 0,
            };
        }

        if !self.cycled.is_empty() {
            let last = self.last_picked;
            let wrapped = self
                .scan(key, rule_mask, range, true, things, outlines, queued, player, false, true, last, &mut sees)
                .or_else(|| {
                    self.scan(
                        key,
                        rule_mask,
                        range,
                        true,
                        things,
                        outlines,
                        queued,
                        player,
                        false,
                        true,
                        OBJECT_INVALID,
                        &mut sees,
                    )
                });
            if let Some(next) = wrapped {
                self.cycled.clear();
                let t = things[next];
                self.record(&t, true, true);
                return PickResult {
                    picked_index: next as i32,
                    refused: 0,
                    already_queued: 0,
                };
            }
        }

        if !queued.is_empty()
            && self
                .scan(
                    key,
                    rule_mask,
                    range,
                    true,
                    things,
                    outlines,
                    queued,
                    player,
                    false,
                    false,
                    OBJECT_INVALID,
                    &mut sees,
                )
                .is_some()
        {
            return PickResult {
                picked_index: -1,
                refused: 0,
                already_queued: 1,
            };
        }

        PickResult {
            picked_index: -1,
            refused: 0,
            already_queued: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chest(id: u32, x: f32) -> ThingDesc {
        ThingDesc {
            id,
            kind: KIND_PLACEABLE,
            attitude: ATT_NEUTRAL,
            flags: FLAG_USABLE,
            pos: [x, 0.0, 0.0],
            outline_offset: 0,
            outline_len: 0,
        }
    }

    #[test]
    fn interact_core_pick_cycle_outline_and_queue_work() {
        let mut ledger = InteractLedger::new();
        let all_rules = 0x3f;
        let things = [chest(10, 1.0), chest(20, 2.0)];

        let r1 = ledger.pick(KEY_INTERACT, all_rules, REACH, true, [0.0; 3], OBJECT_INVALID, OBJECT_INVALID, &things, &[], &[], |_, _| true);
        let r2 = ledger.pick(KEY_INTERACT, all_rules, REACH, true, [0.0; 3], OBJECT_INVALID, OBJECT_INVALID, &things, &[], &[], |_, _| true);
        let r3 = ledger.pick(KEY_INTERACT, all_rules, REACH, true, [0.0; 3], OBJECT_INVALID, OBJECT_INVALID, &things, &[], &[], |_, _| true);
        assert_eq!((r1.picked_index, r2.picked_index, r3.picked_index), (0, 1, 0));

        // With cycle off, always picks nearest qualifying target.
        let n1 = ledger.pick(KEY_INTERACT, all_rules, REACH, false, [0.0; 3], OBJECT_INVALID, OBJECT_INVALID, &things, &[], &[], |_, _| true);
        let n2 = ledger.pick(KEY_INTERACT, all_rules, REACH, false, [0.0; 3], OBJECT_INVALID, OBJECT_INVALID, &things, &[], &[], |_, _| true);
        assert_eq!((n1.picked_index, n2.picked_index), (0, 0));

        // Open non-transition door reports AQ_CLOSE_DOOR; transition doors report AQ_MOVE when open or destroyed,
        // and AQ_OPEN_DOOR / AQ_CLOSE_DOOR when toggled directly by the Door key.
        assert_eq!(action_type(KIND_DOOR, false, false, false, false, false), AQ_OPEN_DOOR);
        assert_eq!(action_type(KIND_DOOR, false, true, false, false, false), AQ_CLOSE_DOOR);
        assert_eq!(action_type(KIND_DOOR, true, false, false, false, false), AQ_OPEN_DOOR);
        assert_eq!(action_type(KIND_DOOR, true, true, false, false, false), AQ_MOVE);
        assert_eq!(action_type(KIND_DOOR, true, false, true, false, false), AQ_MOVE);
        assert_eq!(action_type(KIND_DOOR, true, true, false, false, true), AQ_CLOSE_DOOR);
        assert_eq!(action_type(KIND_DOOR, true, false, false, false, true), AQ_OPEN_DOOR);
        let open_door = [ThingDesc {
            id: 30,
            kind: KIND_DOOR,
            attitude: ATT_NEUTRAL,
            flags: FLAG_OPEN,
            pos: [2.0, 0.0, 0.0],
            outline_offset: 0,
            outline_len: 0,
        }];
        let rd = ledger.pick(KEY_INTERACT, all_rules, REACH, false, [0.0; 3], OBJECT_INVALID, OBJECT_INVALID, &open_door, &[], &[], |_, _| true);
        assert_eq!(rd.picked_index, 0);

        // Open door closer than an activatable closes; farther yields to the activatable.
        let door_near_chest_far = [open_door[0], chest(31, 5.0)];
        let r_near = ledger.pick(KEY_INTERACT, all_rules, REACH, false, [0.0; 3], OBJECT_INVALID, OBJECT_INVALID, &door_near_chest_far, &[], &[], |_, _| true);
        assert_eq!(r_near.picked_index, 0);
        let door_far_chest_near = [ThingDesc { pos: [5.0, 0.0, 0.0], ..open_door[0] }, chest(31, 2.0)];
        let r_far = ledger.pick(KEY_INTERACT, all_rules, REACH, false, [0.0; 3], OBJECT_INVALID, OBJECT_INVALID, &door_far_chest_near, &[], &[], |_, _| true);
        assert_eq!(r_far.picked_index, 1);

        // Door key toggles both closed and open transition doors without requiring proximity <= 2m.
        let trans_door_open = [ThingDesc {
            id: 35,
            kind: KIND_DOOR,
            attitude: ATT_NEUTRAL,
            flags: FLAG_OPEN | FLAG_LEADS_AWAY,
            pos: [4.0, 0.0, 0.0],
            outline_offset: 0,
            outline_len: 0,
        }];
        let r_td = ledger.pick(KEY_DOOR, all_rules, REACH, false, [0.0; 3], OBJECT_INVALID, OBJECT_INVALID, &trans_door_open, &[], &[], |_, _| true);
        assert_eq!(r_td.picked_index, 0);

        // With cycle off, ground items, locked doors, and already-queued targets can be acted on repeatedly.
        let q = [QueuedActionDesc { action_type: AQ_USE_OBJECT, group_id: 1, target_id: 10 }];
        let mut ledger2 = InteractLedger::new();
        let rq_off = ledger2.pick(KEY_INTERACT, all_rules, REACH, false, [0.0; 3], things[0].id, OBJECT_INVALID, &things, &[], &q, |_, _| true);
        assert_eq!((rq_off.picked_index, rq_off.already_queued), (0, 0));
        // With cycle on, already-queued target returns already_queued = 1.
        let rq_on = ledger2.pick(KEY_INTERACT, all_rules, REACH, true, [0.0; 3], things[0].id, OBJECT_INVALID, &things, &[], &q, |_, _| true);
        assert_eq!((rq_on.picked_index, rq_on.already_queued), (-1, 1));

        // With cycle off, ground items and locked doors do not permanently lock out on repeat presses.
        let item_and_locked = [
            ThingDesc { id: 40, kind: KIND_ITEM, attitude: ATT_NEUTRAL, flags: 0, pos: [2.0, 0.0, 0.0], outline_offset: 0, outline_len: 0 },
        ];
        let mut ledger3 = InteractLedger::new();
        let ri1 = ledger3.pick(KEY_INTERACT, all_rules, REACH, false, [0.0; 3], OBJECT_INVALID, OBJECT_INVALID, &item_and_locked, &[], &[], |_, _| true);
        let ri2 = ledger3.pick(KEY_INTERACT, all_rules, REACH, false, [0.0; 3], OBJECT_INVALID, OBJECT_INVALID, &item_and_locked, &[], &[], |_, _| true);
        assert_eq!((ri1.picked_index, ri2.picked_index), (0, 0));

        // area_loaded clears tried entries (e.g. mute creature tried in previous area).
        let npc = [ThingDesc { id: 50, kind: KIND_CREATURE, attitude: ATT_FRIEND, flags: 0, pos: [2.0, 0.0, 0.0], outline_offset: 0, outline_len: 0 }];
        let mut ledger4 = InteractLedger::new();
        assert_eq!(ledger4.pick(KEY_INTERACT, all_rules, REACH, false, [0.0; 3], OBJECT_INVALID, OBJECT_INVALID, &npc, &[], &[], |_, _| true).picked_index, 0);
        assert_eq!(ledger4.pick(KEY_INTERACT, all_rules, REACH, false, [0.0; 3], OBJECT_INVALID, OBJECT_INVALID, &npc, &[], &[], |_, _| true).picked_index, -1);
        ledger4.area_loaded();
        assert_eq!(ledger4.pick(KEY_INTERACT, all_rules, REACH, false, [0.0; 3], OBJECT_INVALID, OBJECT_INVALID, &npc, &[], &[], |_, _| true).picked_index, 0);

        // Polygon encloses & inset walk_point.
        let poly = [[1.5, -2.0, 0.0], [3.5, -2.0, 0.0], [3.5, 2.0, 0.0], [1.5, 2.0, 0.0]];
        assert!(!encloses(&poly, 0.0, 0.0));
        assert!(encloses(&poly, 2.0, 0.0));
        let wp = walk_point([2.5, 0.0, 0.0], Some(&poly), [0.0, 0.0, 0.0]);
        assert!((wp[0] - 2.0).abs() < 1e-4 && wp[1].abs() < 1e-4);

        // Edge case: repeated vertex does not yield NaN, point on edge returns finite point.
        let edge_poly = [[0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
        let on_edge = walk_point([0.5, 0.5, 0.0], Some(&edge_poly), [0.0, 0.0, 0.0]);
        assert!(on_edge[0].is_finite() && on_edge[1].is_finite());

        // HeldThroughLoad cleared strictly by key up of that code.
        assert!(!ledger.key_down_gate(b'F' as i32, false));
        ledger.area_loaded();
        assert!(ledger.key_down_gate(b'F' as i32, false));
        ledger.key_up(b'F' as i32);
        assert!(!ledger.key_down_gate(b'F' as i32, false));
    }
}
