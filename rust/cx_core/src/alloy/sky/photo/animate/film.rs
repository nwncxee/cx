//! The timeline's camera and picture tracks: what their keys take, where the path has the camera now, and the moves a
//! path can start from. The curves between keys are `crate::camera::film`'s.
//!
//! The path has the camera while it plays, and after a scrub or a picked key until the player flies off it: flying
//! never changes a key by itself, "Set key" does. The picture is edited as the sky is: with keys on its track a moved
//! control is stored in the key under the playhead, else in a new one there.

use super::*;
use crate::camera::film::{EYES, Flown, PIC_BLUR, PIC_FOCUS, cam_at, distance, path_length, pic_at, shake};

/// The longest path a new key may stretch the timeline to.
const NEXT_MIN: f64 = 0.1;
/// How near the character a move may start: an orbit from inside them would spin on the spot.
const ORBIT_MIN: f32 = 2.0;
const ORBIT_KEYS: usize = 8;
/// "Rise" goes up by this many metres, and "Push in" to this share of the way left.
const RISE: f32 = 6.0;
const PUSH_TO: f32 = 0.4;

impl Photo {
    /// The path has the camera now.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn cam_drives(&self) -> bool {
        self.anim_on() && !self.anim.line.cam.keys().is_empty() && (self.anim.cam_held || self.anim.state == PLAYING)
    }

    /// The timeline plays: the camera is the path's, and flying waits.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn cam_plays(&self) -> bool {
        self.cam_drives() && self.anim.state == PLAYING
    }

    /// Where the path has the camera with the character at `anchor`, or `None` while the player flies it.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn cam_now(&self, anchor: [f32; 3]) -> Option<CamState> {
        if !self.cam_drives() {
            return None;
        }
        let (a, how) = (&self.anim, self.flown(anchor));
        match a.picked(LANE_CAM) {
            Some(i) => Some(how.take(&a.line.cam.keys()[i].state)),
            None => cam_at(&a.line.cam, a.head, a.ring(), &how),
        }
    }

    /// The path in `out.len()` places, evenly in time from its first key to its last; false with fewer than two keys.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn cam_path(&self, anchor: [f32; 3], out: &mut [[f32; 3]]) -> bool {
        let (line, how) = (&self.anim.line, self.flown(anchor));
        let keys = line.cam.keys();
        let (Some(first), true) = (keys.first(), self.anim_on() && keys.len() > 1 && out.len() > 1) else { return false };
        let (from, secs) = (first.time, line.cam.end() - first.time);
        let last = out.len() - 1;
        for (i, p) in out.iter_mut().enumerate() {
            let t = from + secs * i as f64 / last as f64;
            *p = cam_at(&line.cam, t, None, &how).map_or([0.0; 3], |c| c.pos);
        }
        true
    }

    /// Camera key `i`'s place with the character at `anchor`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn cam_key_place(&self, i: usize, anchor: [f32; 3]) -> Option<[f32; 3]> {
        self.anim.line.cam.keys().get(i).map(|k| self.flown(anchor).take(&k.state).pos)
    }

    /// The player flew off the path: the camera is theirs until the timeline moves again.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn cam_release(&mut self) {
        self.anim.cam_held = false;
    }

    /// The hand's shake now: degrees of yaw, pitch and roll over `amount`, and `amount` with no path under way.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn cam_shaken(&self, amount: f32) -> [f32; 3] {
        shake(self.anim.played, amount)
    }

    /// The slider's own shake, for a camera no path has.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn cam_steady(&self) -> f32 {
        self.anim.shake
    }

    /// How much the camera shakes: the path's under the playhead, else the slider's.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn cam_shake(&self) -> f32 {
        // the shake is the same wherever the character stands
        self.cam_now([0.0; 3]).map_or(self.anim.shake, |c| c.shake)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn cam_metres(&self) -> f32 {
        path_length(&self.anim.line.cam, &mut [])
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn flown(&self, anchor: [f32; 3]) -> Flown {
        let f = self.anim.cam_flags;
        Flown { follow: f & CAM_FOLLOW != 0, face: f & CAM_FACE != 0, anchor }
    }

    /// The camera as it is now into the selected camera key, else the one at the playhead, else a new one there.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn cam_store(&mut self, here: &CamState) -> bool {
        let state = CamState { shake: self.cam_shake(), ..*here };
        let head = self.anim.head;
        let at = self.anim.picked(LANE_CAM).or_else(|| at_head(self.anim.line.cam.keys(), head));
        let key = match at.and_then(|i| self.anim.line.cam.get_mut(i)) {
            Some(k) => {
                k.state = state;
                Some((k.id, k.time))
            }
            None => self.anim.line.cam.insert(head, Ease::Smooth, state).map(|id| (id, head)),
        };
        self.stand_on(LANE_CAM, key)
    }

    /// The picture now: the keys' under the playhead, else as the player set it.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn pic_shown(&self) -> PicState {
        let a = &self.anim;
        if !self.anim_on() {
            return a.still;
        }
        match a.picked(LANE_PIC) {
            Some(i) => a.line.pic.keys()[i].state,
            None => pic_at(&a.line.pic, a.head, None).unwrap_or(a.still),
        }
    }

    /// The picture for the renderer, `None` out of photo mode; and whether its focus is in use: a blur at this moment
    /// or, so a pull never hands over to the settings half way, anywhere on the track.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn pic_now(&self) -> Option<(PicState, bool)> {
        if !self.active {
            return None;
        }
        let keys = self.anim.line.pic.keys();
        let pic = self.pic_shown();
        let blurs = if self.anim_on() && !keys.is_empty() {
            keys.iter().any(|k| k.state.0[PIC_BLUR] > 0.0)
        } else {
            pic.0[PIC_BLUR] > 0.0
        };
        Some((pic, blurs))
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn pic_store(&mut self, state: PicState) -> bool {
        let head = self.anim.head;
        let at = self.anim.picked(LANE_PIC).or_else(|| at_head(self.anim.line.pic.keys(), head));
        let key = match at.and_then(|i| self.anim.line.pic.get_mut(i)) {
            Some(k) => {
                k.state = state;
                Some((k.id, k.time))
            }
            None => self.anim.line.pic.insert(head, Ease::Smooth, state).map(|id| (id, head)),
        };
        self.stand_on(LANE_PIC, key)
    }

    /// The camera's and the picture's own commands.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn film_do(&mut self, cmd: u32, arg: i32, v: f64, here: &CamState) -> bool {
        match cmd {
            DO_CAM_NEXT => {
                let a = &mut self.anim;
                let t = if a.line.cam.keys().is_empty() { 0.0 } else { a.line.cam.end() + v.max(NEXT_MIN) };
                if t > LENGTH_MAX {
                    return false;
                }
                // a timeline that ends with its last key goes on doing so; one made longer only grows
                let fits = a.line.is_empty() || a.line.length <= a.line.end().max(LENGTH_MIN);
                let state = CamState { shake: a.shake, ..*here };
                let key = a.line.cam.insert(t, Ease::Smooth, state).map(|id| (id, t));
                if key.is_some() {
                    a.line.length = if fits { a.line.end().max(LENGTH_MIN) } else { a.line.length.max(t) };
                }
                self.stand_on(LANE_CAM, key)
            }
            DO_CAM_PACE => self.cam_pace(),
            DO_CAM_FLAGS => {
                self.anim.cam_flags = arg.max(0) as u32 & CAM_BITS;
                true
            }
            DO_CAM_HERE => {
                let cam = &mut self.anim.line.cam;
                let Some(was) = cam.keys().first().map(|k| k.state.from) else { return false };
                let by = [0, 1, 2].map(|c| here.from[c] - was[c]);
                for i in 0..cam.keys().len() {
                    if let Some(k) = cam.get_mut(i) {
                        for c in 0..3 {
                            k.state.pos[c] += by[c];
                            k.state.from[c] += by[c];
                        }
                    }
                }
                self.anim.cam_held = true;
                true
            }
            DO_CAM_SHAKE => {
                let v = (v as f32).clamp(0.0, 1.0);
                match self.anim.picked(LANE_CAM).and_then(|i| self.anim.line.cam.get_mut(i)) {
                    Some(k) => k.state.shake = v,
                    None => self.anim.shake = v,
                }
                true
            }
            DO_CAM_LENS => {
                let Some(k) = self.anim.picked(LANE_CAM).and_then(|i| self.anim.line.cam.get_mut(i)) else { return false };
                if arg == 0 {
                    k.state.fov = (v as f32).clamp(1.0, 170.0);
                } else {
                    k.state.roll = (v as f32).clamp(-180.0, 180.0);
                }
                self.anim.cam_held = true;
                true
            }
            DO_PIC => {
                let mut state = self.pic_shown();
                if !state.set(arg.max(0) as usize, v as f32) {
                    return false;
                }
                if self.anim_on() && !self.anim.line.pic.keys().is_empty() {
                    return self.pic_store(state);
                }
                self.anim.still = state;
                true
            }
            DO_FOCUS_ME => {
                let away = [here.from[0], here.from[1], here.from[2] + EYES];
                let far = distance(away, here.pos);
                let blur = self.pic_shown().0[PIC_BLUR];
                self.film_do(DO_PIC, PIC_FOCUS as i32, far as f64, here)
                    && (blur > 0.0 || self.film_do(DO_PIC, PIC_BLUR as i32, 1.0, here))
            }
            DO_FIT => {
                let a = &mut self.anim;
                if a.line.is_empty() {
                    return false;
                }
                a.line.length = a.line.end().max(LENGTH_MIN);
                a.head = a.head.min(a.line.length);
                true
            }
            DO_ORBIT => self.orbit(here),
            DO_PUSH_IN => self.push_in(here),
            DO_RISE => self.rise(here),
            _ => false,
        }
    }

    /// The keys between the first and the last moved in time, so the camera covers as much of the path every second.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn cam_pace(&mut self) -> bool {
        let cam = &mut self.anim.line.cam;
        let (n, mut at) = (cam.keys().len(), [0.0f32; KEYS_MAX]);
        // the curve bends by the keys' times, so another timing makes a slightly other path: a few rounds settle it
        for _ in 0..4 {
            let total = path_length(cam, &mut at);
            if n < 3 || total <= 0.0 {
                return false;
            }
            let (from, secs) = (cam.keys()[0].time, cam.end() - cam.keys()[0].time);
            for (i, d) in at.iter().enumerate().take(n - 1).skip(1) {
                if let Some(k) = cam.get_mut(i) {
                    k.time = from + secs * (d / total) as f64;
                }
            }
        }
        if let Some(i) = self.anim.picked(LANE_CAM) {
            self.anim.head = self.anim.line.cam.keys()[i].time;
        }
        true
    }

    /// The camera's track replaced by `keys` over `length` seconds and set going; the other tracks stay.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn roll_camera(&mut self, length: f64, mode: u32, flags: u32, ease: Ease, keys: &[(f64, CamState)]) -> bool {
        self.halt();
        let a = &mut self.anim;
        a.line.cam.clear();
        a.line.length = length.max(a.line.end());
        for (t, st) in keys {
            a.line.cam.insert(*t, ease, *st);
        }
        // a path that goes with the character goes on doing so
        let flags = flags | a.cam_flags & CAM_FOLLOW;
        (a.on, a.lane, a.sel, a.head, a.mode, a.cam_flags) = (true, LANE_CAM, None, 0.0, mode, flags);
        (a.cam_held, a.state) = (true, PLAYING);
        true
    }

    /// Once round the character at the height and distance the camera has now, facing them.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn orbit(&mut self, here: &CamState) -> bool {
        let (c, p) = (here.from, here.pos);
        let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
        let flat = crate::math::scalar::sqrt_f32(dx * dx + dy * dy);
        let (r, start) = (flat.max(ORBIT_MIN), if flat > 0.01 { crate::math::scalar::atan2_f32(dy, dx) } else { 0.0 });
        // the ring closes from the last key to the first, so the timeline is as long as the turn
        let length = self.anim.line.sky.end().max(self.anim.line.pic.end()).max(self.anim.line.look.end()).max(24.0);
        let keys: [(f64, CamState); ORBIT_KEYS] = core::array::from_fn(|i| {
            let part = i as f32 / ORBIT_KEYS as f32;
            let at = start + part * core::f32::consts::TAU;
            let (sin, cos) = (crate::math::scalar::sin_f32(at), crate::math::scalar::cos_f32(at));
            (length * part as f64, CamState { pos: [c[0] + r * cos, c[1] + r * sin, p[2]], shake: 0.0, ..*here })
        });
        self.roll_camera(length, MODE_LOOP, CAM_FACE | CAM_CLOSED, Ease::Smooth, &keys)
    }

    /// From where the camera is, slowly in to the character.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn push_in(&mut self, here: &CamState) -> bool {
        let to = [here.from[0], here.from[1], here.from[2] + crate::camera::film::EYES];
        let pos = [0, 1, 2].map(|c| to[c] + (here.pos[c] - to[c]) * PUSH_TO);
        self.roll_camera(8.0, MODE_ONCE, CAM_FACE, Ease::Curve, &[(0.0, *here), (8.0, CamState { pos, ..*here })])
    }

    /// From where the camera is up over the character, looking down at them.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn rise(&mut self, here: &CamState) -> bool {
        let pos = [here.pos[0], here.pos[1], here.pos[2] + RISE];
        self.roll_camera(8.0, MODE_ONCE, CAM_FACE, Ease::Curve, &[(0.0, *here), (8.0, CamState { pos, ..*here })])
    }
}

/// The key the playhead at `head` stands on, near enough.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn at_head<S>(keys: &[Key<S>], head: f64) -> Option<usize> {
    keys.iter().position(|k| k.time >= head - 0.02 && k.time <= head + 0.02)
}
