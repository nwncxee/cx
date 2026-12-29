//! C ABI of the emitters' particles (`cx_core::alloy::sims::emitters`), C# side `managed/Alloy/Scene/EmitterSim.Native.cs`.
//!
//! # Safety, for every call here
//! `t` is what [`cxrs_emitter_sim_new`] answered and not given back, and `view` has room for one. The game thread alone makes these
//! calls, and what a view shows lies there until the next one.

use alloc::boxed::Box;

use cx_core::alloy::core::world_impulses::WorldImpulsesCore;
use cx_core::alloy::db::arena::layout::sqrt;
use cx_core::alloy::scene::types::WindSourceRec;
use cx_core::alloy::db::emitter_models::Models;
use cx_core::alloy::db::emitters::Emitters;
use cx_core::alloy::sims::emitters::{
    Answer, Ask, Blast, Cast, Deed, Frame, Kept, Line, Look, Maths, Particle, Picture, Say, Seen, Sim, Sleeper, Slot, Source, Tell, View, Wake, Wind, World, halt, request_bursts,
};
use cx_host::services::alloy::emitters::live;
use cx_host::services::alloy::scene::scene;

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
    /// What the walk alone reads: where the camera looks and how, and the scene.
    pub fwd: [f32; 3],
    pub fovy: f32,
    pub aspect: f32,
    pub near: f32,
    pub far: f32,
    pub scene: u32,
    pub only: u32,
    pub steps: u8,
    pub animates: u8,
    pub first: u8,
    pub last: u8,
    pub again: u8,
    pub has_eye: u8,
    pub wind: u8,
    pub stirs: u8,
    /// There is a camera to cull by; the air is on; the ground mist takes emitters; the dust of steps is somebody else's.
    pub culls: u8,
    pub air: u8,
    pub mist: u8,
    pub dust: u8,
}

/// What C# has a handle of.
pub struct EmitterSim {
    sim: Sim,
    /// The scene the walk goes over, none for a simulation that is only asked by hand.
    world: Option<World>,
    /// What was said before a check began to listen.
    aside: Option<Say>,
}

/// Every struct of this ABI, as `EmitterSim.Open` measures it.
const LAYOUT: [usize; 307] = layout! {
    Particle { own head pos roll inh_decay inh_vel gap quat frame frame_time splat_normal vel prev_pos splat pad age }
    Kept { pos orient prev_pos prev_rot prev_world_pos prev_world_rot bx by bz leftover spawn_acc mode_clock seeded birthing fast_steps bolt_last_delta bolt_last_pos }
    Slot { index part part_gen kept tex tex_wait base cap live mode mover seen dist rng gob order opened chunk chunk_active }
    Ask { part obj scene part_gen owner_gen tex model flags mode kind order chunk looped trail has_owner has_target faded detonate tex_pending taken on_creature projectile cone_cap wind_strength wind_length birth_rate life velocity rand_vel spread spin gravity bounce combine_time drag pull bezier2 bezier3 dead_space spawn_x spawn_y blur_length bolt_delay bolt_radius zig_zag frame_start frame_end size_start scale part_scale world_pos world_rot owner_pos owner_rot target_pos target_rot tint glow }
    Answer { slot faded rate0 asked pad }
    Cast { ask rec scene was end point normal chunk hit }
    Wake { was now }
    Blast { ask obj model at strength length tint glow projectile }
    Tell { emitters particles born died no_target capped cap_peak cap_lost reclaimed full faded rate0 held no_wind casts hits landed astray idle chunks aimed }
    View { slots index records slot_of chunk_obj chunk_flags drawn casts wakes released freed grew answers tell seen pictures sources lines deeds thrown asks slots_n arena chunk_n drawn_n casts_n wakes_n released_n freed_n grew_n answers_n pictures_n sources_n lines_n deeds_n asks_n top free_n held_n blast }
    FrameIn { field_a field_b sources field_n sources_n frame dt t max_yaw max_pitch strength gain base eye fwd fovy aspect near far scene only steps animates first last again has_eye wind stirs culls air mist dust }
    Seen { in_scene in_view out_of_view dead hidden nowhere elsewhere no_def least most }
    Picture { part tex of }
    Source { at reach }
    Line { what verdict numbers faded looped chunk trail driven in_view aims pad part obj scene tex mode kind rate life velocity size alpha_start alpha_end radius away at target }
    Deed { what turns begins pad slot part rec obj scene scale roll at axis }
    Sleeper { kind out_plane driven in_view radius at }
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

impl FrameIn {
    /// # Safety
    /// What it points at is there while the result is used.
    unsafe fn frame(&self) -> Frame<'_> {
        // SAFETY: the caller's.
        let (field_a, field_b, sources) = unsafe { (these(self.field_a, self.field_n), these(self.field_b, self.field_n), these(self.sources, self.sources_n)) };
        let wind = Wind { field_a, field_b, t: self.t, base: self.base, max_yaw: self.max_yaw, max_pitch: self.max_pitch, sources };
        Frame {
            frame: self.frame, dt: self.dt, steps: self.steps != 0, animates: self.animates != 0, first: self.first != 0, last: self.last != 0, again: self.again != 0,
            has_eye: self.has_eye != 0, eye: self.eye, wind: (self.wind != 0).then_some(wind), stirs: self.stirs != 0, strength: self.strength, gain: self.gain,
        }
    }
}

/// The particles of at most `emitters` emitters whose parts are below `parts` and whose objects are below `objects`. The walk goes over the live
/// scene with `filed`, `models` and `composed`, one number an object, unless one of them is null. Null when C# lays one of the structs out in another way:
/// `theirs` are its numbers for [`LAYOUT`].
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_emitter_sim_new(
    emitters: i32, parts: i32, objects: i32, filed: *const Emitters, models: *mut Models, composed: *const i32, view: *mut View, theirs: *const i32, n: i32,
) -> *mut EmitterSim {
    // SAFETY: the module's, and `theirs` has `n` numbers.
    unsafe {
        let (Ok(emitters), Ok(parts), Ok(objects), true) = (usize::try_from(emitters), usize::try_from(parts), usize::try_from(objects), laid_out(theirs, n, &LAYOUT)) else {
            return core::ptr::null_mut();
        };
        let world = (!filed.is_null() && !models.is_null() && !composed.is_null()).then(|| live(filed, models, composed));
        let mut t = Box::new(EmitterSim { sim: Sim::new(emitters, parts, objects), world, aside: None });
        view.write(t.sim.view());
        Box::into_raw(t)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_sim_free(t: *mut EmitterSim) {
    if !t.is_null() {
        // SAFETY: the module's.
        drop(unsafe { Box::from_raw(t) });
    }
}

/// Steps `n` emitters: see [`Sim::run`], which says when C# calls again with the same ones. `air` are the blasts and wakes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_sim_run(t: *mut EmitterSim, f: *const FrameIn, air: *mut WorldImpulsesCore, asks: *const Ask, n: i32, view: *mut View) -> i32 {
    // SAFETY: the module's; `f` and what it points at, `air` and the `n` asks are there during the call.
    unsafe {
        let (t, f) = (&mut (*t).sim, &*f);
        t.heard();
        t.begin(f.frame);
        let why = t.run::<C>(&f.frame(), air.as_mut(), these(asks, n));
        view.write(t.view());
        why
    }
}

/// A frame of the emitters of a scene: see [`Sim::walk`], which says when C# calls again. `air` are the blasts and wakes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_sim_walk(t: *mut EmitterSim, f: *const FrameIn, air: *mut WorldImpulsesCore, view: *mut View) -> i32 {
    // SAFETY: the module's; `f` and what it points at and `air` are there during the call.
    unsafe {
        let (t, f) = (&mut *t, &*f);
        let look = Look {
            frame: f.frame(), scene: f.scene, culls: f.culls != 0, fwd: f.fwd, fovy: f.fovy, aspect: f.aspect, near: f.near, far: f.far, air: f.air != 0, mist: f.mist != 0,
            dust: f.dust != 0, blows: f.base, only: f.only,
        };
        t.sim.heard();
        t.sim.begin(f.frame);
        let why = t.world.as_ref().map_or(halt::DONE, |w| t.sim.walk::<C>(&look, w, air.as_mut()));
        view.write(t.sim.view());
        why
    }
}

/// The event `Detonate` of `obj`: see [`request_bursts`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_sim_detonate(t: *const EmitterSim, obj: u32) {
    // SAFETY: the module's; the game thread alone goes over the links, and nobody has them now.
    unsafe {
        if let Some(w) = &(*t).world {
            request_bursts(w, &mut scene().links(), obj);
        }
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
    // A check's alone.
    /// The slot whose turn it is this frame is looked over.
    pub const AUDIT: i32 = 3;
    /// The first few emitters are told of whole, or none is any more.
    pub const TELL_WHOLE: i32 = 4;
    pub const TELL_SHORT: i32 = 5;
    /// What was said of the emitters is put aside, as if nothing had been, and put back.
    pub const PUT_ASIDE: i32 = 6;
    pub const PUT_BACK: i32 = 7;
}

/// One of [`wish`], about `part` where it is about one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_sim_do(t: *mut EmitterSim, what: i32, part: i32, frame: i32, view: *mut View) {
    // SAFETY: the module's.
    let EmitterSim { sim: t, world, aside } = unsafe { &mut *t };
    t.heard();
    t.begin(frame);
    match (what, usize::try_from(part)) {
        (wish::FORGET, Ok(part)) => t.part_died(part),
        (wish::RESET, _) => t.reset_all(),
        (wish::BEGIN_ANEW, _) => t.begin_anew(),
        (wish::AUDIT, _) => {
            if let Some(w) = world {
                t.audit(w);
            }
        }
        (wish::TELL_WHOLE | wish::TELL_SHORT, _) => t.say().tell_whole(what == wish::TELL_WHOLE),
        (wish::PUT_ASIDE, _) => {
            *aside = Some(t.say().clone());
            t.say().unsay();
        }
        (wish::PUT_BACK, _) => {
            if let Some(had) = aside.take() {
                *t.say() = had;
            }
        }
        _ => {}
    }
    // SAFETY: the module's.
    unsafe { view.write(t.view()) };
}

/// For checks: what emitter `part` would be asked for in this frame, and how far it reaches in the wind. 0 for a part that is no emitter.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_sim_ask_of(t: *mut EmitterSim, part: i32, whole: u8, wind: f32, ask: *mut Ask, reach: *mut f32) -> u8 {
    // SAFETY: the module's; there is room for an ask and a number.
    unsafe {
        let (t, Ok(part)) = (&*t, usize::try_from(part)) else { return 0 };
        let Some((a, r)) = t.world.as_ref().and_then(|w| t.sim.ask_of::<C>(w, part, whole != 0, wind)) else { return 0 };
        ask.write(a);
        reach.write(r);
        1
    }
}

/// For checks: as what the emitter of `part` sleeps. 0 for one that does not.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_sim_sleeper(t: *mut EmitterSim, part: i32, to: *mut Sleeper) -> u8 {
    // SAFETY: the module's; there is room for one.
    unsafe {
        let Some(s) = usize::try_from(part).ok().and_then(|p| (*t).sim.sleeper(p)) else { return 0 };
        to.write(s);
        1
    }
}

/// For checks: [`Sim::throw`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_sim_throw(t: *mut EmitterSim, slot: i32, scene: u32, spins: u8, scale: f32, view: *mut View) {
    // SAFETY: the module's.
    unsafe {
        let EmitterSim { sim, world, .. } = &mut *t;
        sim.heard();
        if let (Some(w), Ok(s)) = (world, usize::try_from(slot)) {
            sim.throw(w, s, scene, spins != 0, scale);
        }
        view.write(sim.view());
    }
}

#[cfg(test)]
mod tests {
    use core::mem::MaybeUninit;
    use core::ptr::{null, null_mut};

    use cx_core::alloy::sims::emitters::mode;

    use super::*;

    const OURS: [i32; 307] = {
        let (mut a, mut i) = ([0; 307], 0);
        while i < 307 {
            a[i] = LAYOUT[i] as i32;
            i += 1;
        }
        a
    };

    fn sim(theirs: &[i32]) -> (*mut EmitterSim, View) {
        let mut view = MaybeUninit::uninit();
        // SAFETY: a view and the numbers are there; the view is written when there is a sim.
        unsafe {
            let t = cxrs_emitter_sim_new(8, 16, 16, null(), null_mut(), null(), view.as_mut_ptr(), theirs.as_ptr(), theirs.len() as i32);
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
        for at in [0, 7, 306] {
            let mut theirs = OURS;
            theirs[at] += 4;
            assert!(sim(&theirs).0.is_null(), "number {at}");
        }
        assert!(sim(&OURS[..306]).0.is_null());
        // SAFETY: null is allowed for all of these.
        unsafe {
            assert!(cxrs_emitter_sim_new(-1, 16, 16, null(), null_mut(), null(), null_mut(), OURS.as_ptr(), 307).is_null());
            assert!(cxrs_emitter_sim_new(8, 16, 16, null(), null_mut(), null(), null_mut(), null(), 307).is_null());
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
            let asks = [ask(1, mode::FOUNTAIN), bomb, Ask { chunk: 1, flags: 0x10, scene: 1, velocity: 1.0, ..ask(5, mode::SINGLE) }];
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

            assert_eq!(run(&frame(3), &[], &mut v), halt::DONE);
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
            for what in [99, wish::AUDIT, wish::PUT_BACK, wish::PUT_ASIDE, wish::TELL_WHOLE, wish::PUT_BACK, wish::TELL_SHORT] {
                cxrs_emitter_sim_do(t, what, 0, 3, &mut v);
            }
            let (mut a, mut r, mut z) = (ask(1, 0), 0.0, Sleeper::default());
            assert_eq!([1, -1, 99].map(|p| (cxrs_emitter_sim_ask_of(t, p, 1, 0.0, &mut a, &mut r), cxrs_emitter_sim_sleeper(t, p, &mut z))), [(0, 0); 3], "there is no scene");
            cxrs_emitter_sim_detonate(t, 1);
            assert_eq!(cxrs_emitter_sim_walk(t, &frame(3), null_mut(), &mut v), halt::DONE);
            cxrs_emitter_sim_throw(t, 0, 1, 1, 1.0, &mut v);
            assert_eq!((v.deeds_n, v.lines_n), (0, 0));
            cxrs_emitter_sim_do(t, wish::RESET, 0, 3, &mut v);
            assert!(these(v.index, v.arena).iter().all(|&e| e == 0) && v.arena > 0);
            cxrs_emitter_sim_do(t, wish::BEGIN_ANEW, 0, 3, &mut v);
            assert_eq!((v.slots_n, v.arena), (0, 0));
            assert_eq!(cxrs_emitter_sim_run(t, &frame(4), null_mut(), null(), 5, &mut v), halt::DONE, "no asks are none");
            cxrs_emitter_sim_free(t);
        }
    }
}
