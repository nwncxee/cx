//! C ABI of the emitters' particles (`cx_core::alloy::sims::emitters`), C# side `managed/Alloy/Scene/EmitterSim.Native.cs`.
//!
//! # Safety, for every call here
//! `t` is what [`cxrs_emitter_sim_new`] answered and not given back, and `view` has room for one. The game thread alone makes these
//! calls, and what a view shows lies there until the next one.

use alloc::boxed::Box;

use cx_core::alloy::core::world_impulses::WorldImpulsesCore;
use cx_core::alloy::db::arena::layout::sqrt;
use cx_core::alloy::scene::types::WindSourceRec;
use cx_core::alloy::sims::emitters::{Answer, Ask, Blast, Cast, Frame, Kept, Maths, Particle, Sim, Slot, Tell, View, Wake, Wind};

use crate::{laid_out, layout};

/// What C# took its sine, cosine and power from; a root is the processor's.
struct C;

#[cfg(not(miri))]
impl Maths for C {
    fn sin(x: f32) -> f32 {
        sinf(x)
    }
    fn cos(x: f32) -> f32 {
        cosf(x)
    }
    fn pow(x: f32, y: f32) -> f32 {
        powf(x, y)
    }
    fn sqrt(x: f32) -> f32 {
        sqrt(x)
    }
}

#[cfg(not(miri))]
unsafe extern "C" {
    safe fn sinf(x: f32) -> f32;
    safe fn cosf(x: f32) -> f32;
    safe fn powf(x: f32, y: f32) -> f32;
}

/// Miri has no C library.
#[cfg(miri)]
impl Maths for C {
    fn sin(x: f32) -> f32 {
        x.sin()
    }
    fn cos(x: f32) -> f32 {
        x.cos()
    }
    fn pow(x: f32, y: f32) -> f32 {
        x.powf(y)
    }
    fn sqrt(x: f32) -> f32 {
        sqrt(x)
    }
}

/// [`Frame`] as C# hands it over.
#[repr(C)]
pub struct FrameIn {
    /// The two fields of the wind's noise, of `field_n` numbers each, and the gusts.
    pub field_a: *const f32,
    pub field_b: *const f32,
    pub sources: *const WindSourceRec,
    pub field_n: i32,
    pub sources_n: i32,
    pub frame: i32,
    pub dt: f32,
    pub t: f32,
    pub max_yaw: f32,
    pub max_pitch: f32,
    pub strength: f32,
    pub gain: f32,
    pub base: [f32; 3],
    pub eye: [f32; 3],
    pub steps: u8,
    pub animates: u8,
    pub first: u8,
    pub last: u8,
    pub again: u8,
    pub has_eye: u8,
    pub wind: u8,
    pub stirs: u8,
}

/// Every struct of this ABI, as `EmitterSim.Open` measures it.
const LAYOUT: [usize; 203] = layout! {
    Particle { own head pos roll inh_decay inh_vel gap quat frame frame_time splat_normal vel prev_pos splat pad age }
    Kept { pos orient prev_pos prev_rot prev_world_pos prev_world_rot bx by bz leftover spawn_acc mode_clock seeded birthing fast_steps bolt_last_delta bolt_last_pos }
    Slot { index part part_gen kept tex tex_wait base cap live mode mover seen dist rng gob order opened chunk chunk_active }
    Ask { part obj part_gen owner_gen tex model flags mode kind order chunk looped trail has_owner has_target has_scene faded detonate tex_pending taken on_creature projectile cone_cap wind_strength birth_rate life velocity rand_vel spread spin gravity bounce combine_time drag pull bezier2 bezier3 dead_space spawn_x spawn_y blur_length bolt_delay bolt_radius zig_zag frame_start frame_end size_start scale part_scale world_pos world_rot owner_pos owner_rot target_pos target_rot tint }
    Answer { slot faded rate0 asked pad }
    Cast { ask rec was end point normal hit }
    Wake { was now }
    Blast { ask at projectile }
    Tell { emitters particles born died no_target capped cap_peak cap_lost reclaimed full faded rate0 held no_wind casts hits landed astray }
    View { slots index records slot_of chunk_obj chunk_flags drawn casts wakes released freed grew answers tell slots_n arena chunk_n drawn_n casts_n wakes_n released_n freed_n grew_n answers_n top free_n blast }
    FrameIn { field_a field_b sources field_n sources_n frame dt t max_yaw max_pitch strength gain base eye steps animates first last again has_eye wind stirs }
};

/// The `n` things at `p`.
///
/// # Safety
/// They are there while the result is used, or `p` is null.
unsafe fn these<'a, T>(p: *const T, n: i32) -> &'a [T] {
    match usize::try_from(n) {
        // SAFETY: the caller's.
        Ok(n) if n > 0 && !p.is_null() => unsafe { core::slice::from_raw_parts(p, n) },
        _ => &[],
    }
}

/// The particles of at most `emitters` emitters whose parts are below `parts`. Null when C# lays one of the structs out in another way:
/// `theirs` are its numbers for [`LAYOUT`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_sim_new(emitters: i32, parts: i32, view: *mut View, theirs: *const i32, n: i32) -> *mut Sim {
    // SAFETY: the module's, and `theirs` has `n` numbers.
    unsafe {
        let (Ok(emitters), Ok(parts), true) = (usize::try_from(emitters), usize::try_from(parts), laid_out(theirs, n, &LAYOUT)) else { return core::ptr::null_mut() };
        let mut t = Box::new(Sim::new(emitters, parts));
        view.write(t.view());
        Box::into_raw(t)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_sim_free(t: *mut Sim) {
    if !t.is_null() {
        // SAFETY: the module's.
        drop(unsafe { Box::from_raw(t) });
    }
}

/// Steps `n` emitters: see [`Sim::run`], which says when C# calls again with the same ones. `air` are the blasts and wakes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_sim_run(t: *mut Sim, f: *const FrameIn, air: *mut WorldImpulsesCore, asks: *const Ask, n: i32, view: *mut View) -> i32 {
    // SAFETY: the module's; `f` and what it points at, `air` and the `n` asks are there during the call.
    unsafe {
        let (t, f) = (&mut *t, &*f);
        let (field_a, field_b) = (these(f.field_a, f.field_n), these(f.field_b, f.field_n));
        let wind = Wind { field_a, field_b, t: f.t, base: f.base, max_yaw: f.max_yaw, max_pitch: f.max_pitch, sources: these(f.sources, f.sources_n) };
        let frame = Frame {
            frame: f.frame, dt: f.dt, steps: f.steps != 0, animates: f.animates != 0, first: f.first != 0, last: f.last != 0, again: f.again != 0, has_eye: f.has_eye != 0, eye: f.eye,
            wind: (f.wind != 0).then_some(wind), stirs: f.stirs != 0, strength: f.strength, gain: f.gain,
        };
        t.heard();
        t.begin(f.frame);
        let why = t.run::<C>(&frame, air.as_mut(), these(asks, n));
        view.write(t.view());
        why
    }
}

/// [`Sim::rest`]: what [`cxrs_emitter_sim_run`] is without asks, for a frame it was not called in.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_sim_rest(t: *mut Sim, frame: i32, steps: u8, view: *mut View) {
    // SAFETY: the module's.
    unsafe {
        (*t).heard();
        (*t).rest(frame, steps != 0);
        view.write((*t).view());
    }
}

/// What C# asks for outside of a frame.
pub mod wish {
    /// The part is dead.
    pub const FORGET: i32 = 0;
    /// Every emitter is.
    pub const RESET: i32 = 1;
    /// Every emitter is dead, and the arena as small as at first.
    pub const BEGIN_ANEW: i32 = 2;
}

/// One of [`wish`], about `part` where it is about one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_sim_do(t: *mut Sim, what: i32, part: i32, frame: i32, view: *mut View) {
    // SAFETY: the module's.
    let t = unsafe { &mut *t };
    t.heard();
    t.begin(frame);
    match what {
        wish::FORGET if part >= 0 => t.forget_part(part),
        wish::RESET => t.reset_all(),
        wish::BEGIN_ANEW => t.begin_anew(),
        _ => {}
    }
    // SAFETY: the module's.
    unsafe { view.write(t.view()) };
}

#[cfg(test)]
mod tests {
    use core::mem::MaybeUninit;
    use core::ptr::{null, null_mut};

    use cx_core::alloy::sims::emitters::{halt, mode};

    use super::*;

    const OURS: [i32; 203] = {
        let (mut a, mut i) = ([0; 203], 0);
        while i < 203 {
            a[i] = LAYOUT[i] as i32;
            i += 1;
        }
        a
    };

    fn sim(theirs: &[i32]) -> (*mut Sim, View) {
        let mut view = MaybeUninit::uninit();
        // SAFETY: a view and the numbers are there; the view is written when there is a sim.
        unsafe {
            let t = cxrs_emitter_sim_new(8, 16, view.as_mut_ptr(), theirs.as_ptr(), theirs.len() as i32);
            (t, if t.is_null() { core::mem::zeroed() } else { view.assume_init() })
        }
    }

    fn frame(n: i32) -> FrameIn {
        // SAFETY: numbers and pointers, of which none is read when it is null.
        FrameIn { frame: n, dt: 0.1, steps: 1, animates: 1, first: 1, last: 1, ..unsafe { core::mem::zeroed() } }
    }

    fn ask(part: i32, mode: i32) -> Ask {
        Ask { part, mode, birth_rate: 4.0, life: 5.0, scale: 1.0, has_owner: 1, world_rot: [1.0, 0.0, 0.0, 0.0], owner_rot: [1.0, 0.0, 0.0, 0.0], ..Ask::default() }
    }

    #[test]
    fn another_layout_is_no_simulation() {
        for at in [0, 7, 202] {
            let mut theirs = OURS;
            theirs[at] += 4;
            assert!(sim(&theirs).0.is_null(), "number {at}");
        }
        assert!(sim(&OURS[..202]).0.is_null());
        // SAFETY: null is allowed for all of these.
        unsafe {
            assert!(cxrs_emitter_sim_new(-1, 16, null_mut(), OURS.as_ptr(), 203).is_null());
            assert!(cxrs_emitter_sim_new(8, 16, null_mut(), null(), 203).is_null());
            cxrs_emitter_sim_free(null_mut());
        }
    }

    /// The frames of a game: births, the air stirred, the ground asked, a part that dies, an area that ends. C# writes where it writes.
    #[test]
    fn frames_as_the_game_makes_them() {
        let (t, mut v) = sim(&OURS);
        let mut bomb = Ask { detonate: 1, wind_strength: 2.0, tex: 9, ..ask(3, mode::EXPLOSION) };
        // SAFETY: as in the game: `t` lives, every slice is there, what a view shows is read before the next call.
        unsafe {
            let asks = [ask(1, mode::FOUNTAIN), bomb, Ask { chunk: 1, flags: 0x10, has_scene: 1, velocity: 1.0, ..ask(5, mode::SINGLE) }];
            let run = |f: &FrameIn, asks: &[Ask], v: &mut View| cxrs_emitter_sim_run(t, f, null_mut(), asks.as_ptr(), asks.len() as i32, v);
            assert_eq!(run(&frame(1), &asks, &mut v), halt::BLAST);
            assert_eq!(v.blast.ask, 1);
            assert_eq!(run(&FrameIn { again: 1, ..frame(1) }, &asks, &mut v), halt::DONE);
            assert_eq!((v.slots_n, v.answers_n, v.drawn_n, (*v.tell).particles), (3, 3, 1, 4), "the object is drawn by who draws objects, the fountain has none yet");
            let slot = *v.slot_of.add(5) as usize - 1;
            let s = &mut *v.slots.add(slot);
            s.seen = 2;
            let rec = *v.index.add(s.base as usize) as usize - 1;
            (*v.chunk_obj.add(rec), *v.chunk_flags.add(rec)) = (77, 1);

            bomb.detonate = 0;
            let asks = [asks[0], bomb, asks[2]];
            assert_eq!(run(&frame(2), &asks, &mut v), halt::CASTS);
            assert_eq!(v.casts_n, 1);
            let c = &mut *v.casts;
            (c.hit, c.normal) = (1, [0.0, 0.0, 1.0]);
            assert_eq!(run(&FrameIn { again: 1, ..frame(2) }, &asks, &mut v), halt::DONE);
            assert_eq!((*v.tell).landed, 1);

            cxrs_emitter_sim_rest(t, 3, 1, &mut v);
            assert_eq!((v.drawn_n, v.answers_n, v.slots_n), (0, 0, 3));
            let forgotten = |part, v: &mut View| {
                cxrs_emitter_sim_do(t, wish::FORGET, part, 3, v);
                (these(v.freed, v.freed_n).to_vec(), these(v.released, v.released_n).to_vec())
            };
            assert_eq!(forgotten(5, &mut v), (vec![77], vec![]));
            assert_eq!(forgotten(3, &mut v), (vec![], vec![9]));
            for part in [-1, 3, i32::MAX, i32::MIN] {
                assert_eq!(forgotten(part, &mut v), (vec![], vec![]));
            }
            cxrs_emitter_sim_do(t, 99, 0, 3, &mut v);
            cxrs_emitter_sim_do(t, wish::RESET, 0, 3, &mut v);
            assert!(these(v.index, v.arena).iter().all(|&e| e == 0) && v.arena > 0);
            cxrs_emitter_sim_do(t, wish::BEGIN_ANEW, 0, 3, &mut v);
            assert_eq!((v.slots_n, v.arena), (0, 0));
            assert_eq!(cxrs_emitter_sim_run(t, &frame(4), null_mut(), null(), 5, &mut v), halt::DONE, "no asks are none");
            cxrs_emitter_sim_free(t);
        }
    }
}
