//! Auto-buff sequences: the text codec of a stored step list, and the paced runner that sends one step,
//! waits for the server to spend it, and only then sends the next. A step is a spell, a feat or a
//! spell-like ability; the runner sees only a step's uses left, so it paces all three alike.

use super::spellbook::{MAX_CLASS_SLOTS, MAX_SPELL_LEVELS, is_valid_single_meta};

/// The most steps one sequence holds.
pub const MAX_BUFF_STEPS: usize = 64;
/// `BuffStep::flags` bit: the cast is a Cleric/Druid spontaneous conversion.
pub const BUFF_FLAG_SPONTANEOUS: u8 = 0x01;

/// `BuffStep::kind`: a spell from a class's spellbook.
pub const BUFF_KIND_SPELL: u8 = 0;
/// `BuffStep::kind`: a feat with a use count; `BuffStep::spell_id` is the feat id and `BuffStep::sub` the
/// sub-feat picked for a feat that offers a choice.
pub const BUFF_KIND_FEAT: u8 = 1;
/// `BuffStep::kind`: a spell-like ability; `BuffStep::spell_id` is its spell and
/// `BuffStep::caster_level` the level the creature holds it at.
pub const BUFF_KIND_ABILITY: u8 = 2;

/// The runner is not running.
pub const BUFF_PHASE_IDLE: u8 = 0;
/// The runner is about to send `BuffRun::step`.
pub const BUFF_PHASE_READY: u8 = 1;
/// The runner sent `BuffRun::step` and waits for its uses to drop.
pub const BUFF_PHASE_WAITING: u8 = 2;

/// Nothing to do this tick.
pub const BUFF_ACT_NONE: u8 = 0;
/// Cast `BuffRun::step` now.
pub const BUFF_ACT_CAST: u8 = 1;
/// The step had no uses left and was passed over; `BuffRun::step` already names the next one.
pub const BUFF_ACT_SKIP: u8 = 2;
/// Every step is behind the runner; it is idle again.
pub const BUFF_ACT_DONE: u8 = 3;
/// The sent step was never spent within the stall window (the player moved, or the server refused it);
/// the run is over and `BuffRun::step` still names that step.
pub const BUFF_ACT_STALLED: u8 = 4;

/// A sequence's hotkey with no run in progress: start that sequence.
pub const BUFF_KEY_START: u8 = 0;
/// A sequence's hotkey while that same sequence runs: stop it.
pub const BUFF_KEY_STOP: u8 = 1;
/// A sequence's hotkey while another sequence runs: refuse, and tell the player.
pub const BUFF_KEY_BUSY: u8 = 2;

/// What a sequence's hotkey does: one run at a time, so a press for another sequence never cuts a run short.
#[must_use]
pub const fn buff_key_action(running: bool, same_sequence: bool) -> u8 {
    if !running {
        BUFF_KEY_START
    } else if same_sequence {
        BUFF_KEY_STOP
    } else {
        BUFF_KEY_BUSY
    }
}

/// One step of a sequence, used on the caster: a spell as the spellbook's own "Cast on Self" sends it, a
/// feat, or a spell-like ability. `class_idx`, `domain_level`, `meta` and `flags` belong to a spell
/// step and are zero on the others; `caster_level` belongs to an ability step and `sub` to a feat step.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BuffStep {
    /// The spell, or the feat for a `BUFF_KIND_FEAT` step.
    pub spell_id: u32,
    pub class_idx: u8,
    pub domain_level: u8,
    pub meta: u8,
    pub flags: u8,
    /// A `BUFF_KIND_*` value.
    pub kind: u8,
    pub caster_level: u8,
    /// The sub-feat of a feat step: the high word the engine sends with the feat, 0 for a feat with no choice.
    pub sub: u16,
}

/// A run over a sequence of `count` steps.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BuffRun {
    pub phase: u8,
    /// Uses the waiting step had when it was sent.
    pub uses_before: u8,
    pub step: u16,
    pub count: u16,
    pub cast: u16,
    pub skipped: u16,
    pub _pad0: u16,
    pub _pad1: u32,
    pub sent_at_ms: i64,
}

const fn step_is_valid(s: &BuffStep) -> bool {
    if s.spell_id > u16::MAX as u32 {
        return false;
    }
    let spell_fields_clear = s.class_idx == 0 && s.domain_level == 0 && s.meta == 0 && s.flags == 0;
    match s.kind {
        BUFF_KIND_SPELL => {
            (s.class_idx as usize) < MAX_CLASS_SLOTS
                && (s.domain_level as usize) < MAX_SPELL_LEVELS
                && is_valid_single_meta(s.meta)
                && s.flags <= BUFF_FLAG_SPONTANEOUS
                && s.caster_level == 0
                && s.sub == 0
        }
        BUFF_KIND_FEAT => spell_fields_clear && s.caster_level == 0,
        BUFF_KIND_ABILITY => spell_fields_clear && s.sub == 0,
        _ => false,
    }
}

/// The letter a record of this kind starts with, or 0 for a spell record, which starts with its id: a
/// sequence saved before feats and abilities existed is all spell records and reads back unchanged.
const fn kind_letter(kind: u8) -> u8 {
    match kind {
        BUFF_KIND_FEAT => b'f',
        BUFF_KIND_ABILITY => b'a',
        _ => 0,
    }
}

fn write_dec(mut val: u32, out: &mut [u8], pos: usize) -> Option<usize> {
    let mut digits = [0u8; 10];
    let mut n = 0;
    loop {
        digits[n] = b'0' + (val % 10) as u8;
        n += 1;
        val /= 10;
        if val == 0 {
            break;
        }
    }
    if pos.checked_add(n)? > out.len() {
        return None;
    }
    for i in 0..n {
        out[pos + i] = digits[n - 1 - i];
    }
    Some(pos + n)
}

fn parse_dec(field: &[u8]) -> Option<u32> {
    if field.is_empty() || field.len() > 10 {
        return None;
    }
    let mut v: u64 = 0;
    for &b in field {
        if !b.is_ascii_digit() {
            return None;
        }
        v = v * 10 + (b - b'0') as u64;
    }
    u32::try_from(v).ok()
}

/// Encode steps as records separated by `;`: a spell is `spell_id,class_idx,domain_level,meta,flags`, a feat
/// `f<feat_id>` or `f<feat_id>,<sub>`, and a spell-like ability `a<spell_id>,<caster_level>`. A step no record can carry ends the
/// text, as does one that does not fit whole; the return is the bytes written.
pub fn encode_buff_seq(steps: &[BuffStep], out: &mut [u8]) -> usize {
    let mut written = 0;
    for s in steps.iter().take(MAX_BUFF_STEPS) {
        if !step_is_valid(s) {
            break;
        }
        let spell = [s.spell_id, s.class_idx as u32, s.domain_level as u32, s.meta as u32, s.flags as u32];
        let ability = [s.spell_id, s.caster_level as u32];
        let feat = [s.spell_id, s.sub as u32];
        let fields: &[u32] = match s.kind {
            BUFF_KIND_FEAT if s.sub == 0 => &feat[..1],
            BUFF_KIND_FEAT => &feat,
            BUFF_KIND_ABILITY => &ability,
            _ => &spell,
        };
        let mut lead = [0u8; 2];
        let mut lead_len = 0;
        if written > 0 {
            lead[lead_len] = b';';
            lead_len += 1;
        }
        if kind_letter(s.kind) != 0 {
            lead[lead_len] = kind_letter(s.kind);
            lead_len += 1;
        }
        let mut p = written;
        let mut ok = p + lead_len <= out.len();
        if ok {
            out[p..p + lead_len].copy_from_slice(&lead[..lead_len]);
            p += lead_len;
        }
        for (i, f) in fields.iter().enumerate() {
            if !ok {
                break;
            }
            if i > 0 {
                if p < out.len() {
                    out[p] = b',';
                    p += 1;
                } else {
                    ok = false;
                    break;
                }
            }
            match write_dec(*f, out, p) {
                Some(next) => p = next,
                None => ok = false,
            }
        }
        if !ok {
            break;
        }
        written = p;
    }
    written
}

/// Decode what `encode_buff_seq` wrote. A record that is malformed, or names a class slot, spell level,
/// metamagic, flag or level no step can carry, is passed over; the return is the steps written to `out`.
pub fn decode_buff_seq(data: &[u8], out: &mut [BuffStep]) -> usize {
    let cap = out.len().min(MAX_BUFF_STEPS);
    let mut count = 0;
    for rec in data.split(|b| *b == b';') {
        if count >= cap {
            break;
        }
        let (kind, body, least, most) = match rec.first() {
            Some(b'f') => (BUFF_KIND_FEAT, &rec[1..], 1, 2),
            Some(b'a') => (BUFF_KIND_ABILITY, &rec[1..], 2, 2),
            _ => (BUFF_KIND_SPELL, rec, 5, 5),
        };
        let mut vals = [0u32; 5];
        let mut n = 0;
        let mut ok = true;
        for field in body.split(|b| *b == b',') {
            match parse_dec(field) {
                Some(v) if n < most => {
                    vals[n] = v;
                    n += 1;
                }
                _ => {
                    ok = false;
                    break;
                }
            }
        }
        let field_max = if kind == BUFF_KIND_FEAT { u16::MAX as u32 } else { u8::MAX as u32 };
        if !ok || n < least || vals[1..].iter().any(|v| *v > field_max) {
            continue;
        }
        let step = match kind {
            BUFF_KIND_FEAT => BuffStep { spell_id: vals[0], kind, sub: vals[1] as u16, ..BuffStep::default() },
            BUFF_KIND_ABILITY => {
                BuffStep { spell_id: vals[0], kind, caster_level: vals[1] as u8, ..BuffStep::default() }
            }
            _ => BuffStep {
                spell_id: vals[0],
                class_idx: vals[1] as u8,
                domain_level: vals[2] as u8,
                meta: vals[3] as u8,
                flags: vals[4] as u8,
                ..BuffStep::default()
            },
        };
        if step_is_valid(&step) {
            out[count] = step;
            count += 1;
        }
    }
    count
}

/// A run about to send step 0 of `count`.
pub const fn buff_run_start(count: u16) -> BuffRun {
    BuffRun {
        phase: BUFF_PHASE_READY,
        uses_before: 0,
        step: 0,
        count,
        cast: 0,
        skipped: 0,
        _pad0: 0,
        _pad1: 0,
        sent_at_ms: 0,
    }
}

/// Advance a run. `uses_left` is the live uses of step `run.step` as read before the call. At most one
/// cast is ever outstanding: the next step is sent only after the server has spent the one before it, so the
/// engine's action queue never holds more than the cast in progress and the one behind it.
pub fn buff_run_tick(run: &mut BuffRun, now_ms: i64, uses_left: u8, stall_ms: i64) -> u8 {
    match run.phase {
        BUFF_PHASE_READY => {
            if run.step >= run.count {
                run.phase = BUFF_PHASE_IDLE;
                return BUFF_ACT_DONE;
            }
            if uses_left == 0 {
                run.skipped = run.skipped.saturating_add(1);
                run.step += 1;
                return BUFF_ACT_SKIP;
            }
            run.uses_before = uses_left;
            run.sent_at_ms = now_ms;
            run.phase = BUFF_PHASE_WAITING;
            BUFF_ACT_CAST
        }
        BUFF_PHASE_WAITING => {
            if uses_left < run.uses_before {
                run.cast = run.cast.saturating_add(1);
                run.step += 1;
                run.phase = BUFF_PHASE_READY;
                BUFF_ACT_NONE
            } else if now_ms.saturating_sub(run.sent_at_ms) >= stall_ms {
                run.phase = BUFF_PHASE_IDLE;
                BUFF_ACT_STALLED
            } else {
                BUFF_ACT_NONE
            }
        }
        _ => BUFF_ACT_NONE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(spell_id: u32, class_idx: u8, domain_level: u8, meta: u8, flags: u8) -> BuffStep {
        BuffStep { spell_id, class_idx, domain_level, meta, flags, ..BuffStep::default() }
    }

    fn feat(feat_id: u32) -> BuffStep {
        BuffStep { spell_id: feat_id, kind: BUFF_KIND_FEAT, ..BuffStep::default() }
    }

    fn feat_sub(feat_id: u32, sub: u16) -> BuffStep {
        BuffStep { spell_id: feat_id, kind: BUFF_KIND_FEAT, sub, ..BuffStep::default() }
    }

    fn ability(spell_id: u32, caster_level: u8) -> BuffStep {
        BuffStep { spell_id, kind: BUFF_KIND_ABILITY, caster_level, ..BuffStep::default() }
    }

    #[test]
    fn feats_and_abilities_share_a_sequence_with_spells() {
        // Barbarian Rage is feat 293, Aura of Courage's spell-like twin stands in as spell 761 at level 12.
        // Feat 305 with sub-feat 401 is the shape of a feat that offers a choice of forms.
        let steps = [feat(293), step(102, 1, 0, 2, 0), ability(761, 12), feat(0), feat_sub(305, 401)];
        let mut buf = [0u8; 64];
        let n = encode_buff_seq(&steps, &mut buf);
        assert_eq!(&buf[..n], b"f293;102,1,0,2,0;a761,12;f0;f305,401");
        let mut back = [BuffStep::default(); 8];
        assert_eq!(decode_buff_seq(&buf[..n], &mut back), 5);
        assert_eq!(&back[..5], &steps);
        assert_eq!((back[0].kind, back[1].kind, back[2].kind), (1, 0, 2));

        // A feat record carries one number or two, an ability two; ids stay within u16 and a level within u8.
        let text = b"f;f1,2,3;f1,70000;fx;f70000;a5;a5,6,7;a5,300;a70000,1;g5;a9,0;f65535";
        assert_eq!(decode_buff_seq(text, &mut back), 2);
        assert_eq!(&back[..2], &[ability(9, 0), feat(65535)]);
    }

    #[test]
    fn encode_stops_at_a_step_no_record_can_carry() {
        let mut bad_kind = feat(5);
        bad_kind.kind = 3;
        let mut feat_with_meta = feat(5);
        feat_with_meta.meta = 2;
        let mut ability_with_sub = ability(7, 3);
        ability_with_sub.sub = 1;
        let mut buf = [0u8; 64];
        assert_eq!(encode_buff_seq(&[feat(1), bad_kind, feat(2)], &mut buf), 2);
        assert_eq!(&buf[..2], b"f1");
        assert_eq!(encode_buff_seq(&[feat_with_meta], &mut buf), 0);
        assert_eq!(encode_buff_seq(&[ability_with_sub], &mut buf), 0);
        // "f1" is 2 bytes and ";a7,3" 5 more: short of all 7, only the feat is kept.
        for cap in 2..7 {
            assert_eq!(encode_buff_seq(&[feat(1), ability(7, 3)], &mut buf[..cap]), 2, "cap {cap}");
        }
        assert_eq!(encode_buff_seq(&[feat(1), ability(7, 3)], &mut buf[..7]), 7);
    }

    #[test]
    fn codec_writes_the_documented_text_and_reads_it_back() {
        let steps = [step(102, 0, 0, 0, 0), step(74, 1, 3, 0x02, 1), step(0, 7, 9, 0x20, 0)];
        let mut buf = [0u8; 64];
        let n = encode_buff_seq(&steps, &mut buf);
        assert_eq!(&buf[..n], b"102,0,0,0,0;74,1,3,2,1;0,7,9,32,0");
        let mut back = [BuffStep::default(); 4];
        assert_eq!(decode_buff_seq(&buf[..n], &mut back), 3);
        assert_eq!(&back[..3], &steps);
    }

    #[test]
    fn encode_never_leaves_half_a_step() {
        let steps = [step(102, 0, 0, 0, 0), step(74, 1, 3, 2, 1)];
        // "102,0,0,0,0" is 11 bytes; every size short of the whole second record keeps only the first.
        for cap in 11..22 {
            let mut buf = [0u8; 22];
            assert_eq!(encode_buff_seq(&steps, &mut buf[..cap]), 11, "cap {cap}");
        }
        let mut small = [0u8; 10];
        assert_eq!(encode_buff_seq(&steps, &mut small), 0);
        assert_eq!(encode_buff_seq(&steps, &mut []), 0);
    }

    #[test]
    fn decode_passes_over_what_no_cast_can_carry() {
        let mut out = [BuffStep::default(); 8];
        // garbage, short record, long record, class slot 8, level 10, two metamagics at once, flag 2,
        // spell id past u16, a negative, an empty record, then one good step.
        let text = b"x;1,2,3;1,2,3,4,5,6;5,8,0,0,0;5,0,10,0,0;5,0,0,3,0;5,0,0,0,2;65536,0,0,0,0;-1,0,0,0,0;;9,2,0,4,0";
        assert_eq!(decode_buff_seq(text, &mut out), 1);
        assert_eq!(out[0], step(9, 2, 0, 4, 0));
        assert_eq!(decode_buff_seq(b"", &mut out), 0);
        assert_eq!(decode_buff_seq(b"99999999999,0,0,0,0", &mut out), 0);
        // The output's size bounds the count.
        assert_eq!(decode_buff_seq(b"1,0,0,0,0;2,0,0,0,0;3,0,0,0,0", &mut out[..2]), 2);
    }

    #[test]
    fn run_sends_one_step_at_a_time_and_waits_for_each_to_be_spent() {
        let mut run = buff_run_start(2);
        assert_eq!(buff_run_tick(&mut run, 1_000, 3, 15_000), BUFF_ACT_CAST);
        assert_eq!((run.phase, run.step, run.uses_before), (BUFF_PHASE_WAITING, 0, 3));
        // Uses unchanged: nothing more is sent, however often it is asked.
        assert_eq!(buff_run_tick(&mut run, 2_000, 3, 15_000), BUFF_ACT_NONE);
        assert_eq!(buff_run_tick(&mut run, 9_000, 3, 15_000), BUFF_ACT_NONE);
        assert_eq!(run.step, 0);
        // The server spent it: the run moves on, and the next tick sends step 1.
        assert_eq!(buff_run_tick(&mut run, 9_200, 2, 15_000), BUFF_ACT_NONE);
        assert_eq!((run.phase, run.step, run.cast), (BUFF_PHASE_READY, 1, 1));
        assert_eq!(buff_run_tick(&mut run, 9_400, 1, 15_000), BUFF_ACT_CAST);
        assert_eq!(buff_run_tick(&mut run, 12_000, 0, 15_000), BUFF_ACT_NONE);
        assert_eq!(buff_run_tick(&mut run, 12_200, 0, 15_000), BUFF_ACT_DONE);
        assert_eq!((run.phase, run.cast, run.skipped), (BUFF_PHASE_IDLE, 2, 0));
        assert_eq!(buff_run_tick(&mut run, 13_000, 5, 15_000), BUFF_ACT_NONE);
    }

    #[test]
    fn a_hotkey_starts_stops_its_own_run_and_is_refused_during_another() {
        assert_eq!(buff_key_action(false, false), 0);
        assert_eq!(buff_key_action(false, true), 0);
        assert_eq!(buff_key_action(true, true), 1);
        assert_eq!(buff_key_action(true, false), 2);
    }

    #[test]
    fn run_skips_spent_steps_and_stops_when_a_cast_never_lands() {
        let mut run = buff_run_start(3);
        assert_eq!(buff_run_tick(&mut run, 0, 0, 15_000), BUFF_ACT_SKIP);
        assert_eq!((run.step, run.skipped), (1, 1));
        assert_eq!(buff_run_tick(&mut run, 200, 1, 15_000), BUFF_ACT_CAST);
        // A rest that raises the count is not a cast.
        assert_eq!(buff_run_tick(&mut run, 5_000, 4, 15_000), BUFF_ACT_NONE);
        assert_eq!(buff_run_tick(&mut run, 15_199, 1, 15_000), BUFF_ACT_NONE);
        assert_eq!(buff_run_tick(&mut run, 15_200, 1, 15_000), BUFF_ACT_STALLED);
        assert_eq!((run.phase, run.step, run.cast, run.skipped), (BUFF_PHASE_IDLE, 1, 0, 1));

        let mut empty = buff_run_start(0);
        assert_eq!(buff_run_tick(&mut empty, 0, 9, 15_000), BUFF_ACT_DONE);
        let mut idle = BuffRun::default();
        assert_eq!(buff_run_tick(&mut idle, 0, 9, 15_000), BUFF_ACT_NONE);
    }
}
