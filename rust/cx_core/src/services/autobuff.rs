//! Auto-buff sequences: the text codec of a stored step list, and the paced runner that casts one step,
//! waits for the server to spend it, and only then sends the next.

use super::spellbook::{MAX_CLASS_SLOTS, MAX_SPELL_LEVELS, is_valid_single_meta};

/// The most steps one sequence holds.
pub const MAX_BUFF_STEPS: usize = 64;
/// `BuffStep::flags` bit: the cast is a Cleric/Druid spontaneous conversion.
pub const BUFF_FLAG_SPONTANEOUS: u8 = 0x01;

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

/// One step of a sequence: a spell cast on the caster, as the spellbook's own "Cast on Self" sends it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BuffStep {
    pub spell_id: u32,
    pub class_idx: u8,
    pub domain_level: u8,
    pub meta: u8,
    pub flags: u8,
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
    s.spell_id <= u16::MAX as u32
        && (s.class_idx as usize) < MAX_CLASS_SLOTS
        && (s.domain_level as usize) < MAX_SPELL_LEVELS
        && is_valid_single_meta(s.meta)
        && s.flags <= BUFF_FLAG_SPONTANEOUS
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

/// Encode steps as `spell_id,class_idx,domain_level,meta,flags` records separated by `;`. A step that does
/// not fit whole is left out, and so is every one after it; the return is the bytes written.
pub fn encode_buff_seq(steps: &[BuffStep], out: &mut [u8]) -> usize {
    let mut written = 0;
    for s in steps.iter().take(MAX_BUFF_STEPS) {
        let fields = [s.spell_id, s.class_idx as u32, s.domain_level as u32, s.meta as u32, s.flags as u32];
        let mut p = written;
        let mut ok = true;
        if written > 0 {
            if p < out.len() {
                out[p] = b';';
                p += 1;
            } else {
                ok = false;
            }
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
/// metamagic or flag no cast can carry, is passed over; the return is the steps written to `out`.
pub fn decode_buff_seq(data: &[u8], out: &mut [BuffStep]) -> usize {
    let cap = out.len().min(MAX_BUFF_STEPS);
    let mut count = 0;
    for rec in data.split(|b| *b == b';') {
        if count >= cap {
            break;
        }
        let mut vals = [0u32; 5];
        let mut n = 0;
        let mut ok = true;
        for field in rec.split(|b| *b == b',') {
            match parse_dec(field) {
                Some(v) if n < vals.len() => {
                    vals[n] = v;
                    n += 1;
                }
                _ => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok || n != vals.len() || vals[1..].iter().any(|v| *v > u8::MAX as u32) {
            continue;
        }
        let step = BuffStep {
            spell_id: vals[0],
            class_idx: vals[1] as u8,
            domain_level: vals[2] as u8,
            meta: vals[3] as u8,
            flags: vals[4] as u8,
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

    const fn step(spell_id: u32, class_idx: u8, domain_level: u8, meta: u8, flags: u8) -> BuffStep {
        BuffStep { spell_id, class_idx, domain_level, meta, flags }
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
