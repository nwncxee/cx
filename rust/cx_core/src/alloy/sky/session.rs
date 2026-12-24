//! The sky engine's session: the server's `sky.*` lines and the player's own (`/sky key=value`) over one
//! [`SkyEngine`], the switch (`sky.engine` auto|on|off) and the build-failure latch. A local line overrides the
//! server's line for the same key until `/sky clear`; the server's line is still checked and kept, so it takes over
//! the moment the local one goes. `sky.look` and `sky.blend` both choose what draws, so a local line for either
//! hides the server's lines for both. Keys are matched with ASCII case ignored, as the policy channel matches them.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use super::world::{World, world};
use super::{DirectSky, LookSet, SKY_FLOATS, SkyEngine};
use crate::nui::cx_windows::{JsonKind, parse_json};

/// The simple key, and the fields its chat forms may set.
const SCENE: &str = "sky.scene";
const SCENE_FIELDS: [&str; 7] = ["sun", "moon", "phase", "stars", "cover", "storm", "tint"];

/// The key that holds a look.
const LOOK: &str = "sky.look";

/// The keys that choose what draws: a local line for one hides the server's lines for all of them.
const DRAW_KEYS: [&str; 2] = ["sky.look", "sky.blend"];
/// The server's overlays lie over what those keys draw, so they are hidden with them.
const OVER: &str = "sky.over.";

/// The server's question (`sky.report`, any whole number): the client answers with what it holds and draws ([`Report`]).
const REPORT: &str = "sky.report";
/// Lines that happen once and are over: they are no part of what a client holds.
const MOMENTS: [&str; 3] = ["sky.flash", "sky.comet", REPORT];

/// The answer to one `sky.report`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct Report {
    /// The question's own number, handed back.
    pub asked: i32,
    /// 1 idle (nothing drives the engine), 2 drawing, 3 switched off by the player, 4 its program would not build.
    pub state: i32,
    /// How many of the server's lines were refused since the last report.
    pub refused: i32,
    /// FNV-1a over the server's lines as held, `key=value\n` each in the order of their keys, the top bit dropped: equal
    /// on two clients that hold the same sky, and to what a server works out from the lines it sent.
    pub held: i32,
}

/// `sky.engine=auto`: the engine draws when the server drives it (`sky.driver=server`).
pub const MODE_AUTO: u8 = 0;
/// `sky.engine=on`: the engine draws whatever the server says.
pub const MODE_ON: u8 = 1;
/// `sky.engine=off`: never; the sky is what it was before the engine.
pub const MODE_OFF: u8 = 2;

/// One line as it arrived: its key (lowercased), its value, and the monotonic second it arrived at, which a
/// rebuild replays it at so a clock or a turn keeps its phase.
struct Line {
    key: String,
    value: String,
    at: f64,
}

/// The session: the [`SkyEngine`] that draws, fed by both sets of lines, and one that hears the server alone.
pub struct SkySession {
    engine: SkyEngine,
    /// The server's lines and every ease they are in, whatever the player lays over them: what draws again the moment
    /// the player's line goes, and what the server's lines are checked against.
    theirs: SkyEngine,
    mode: u8,
    failed: bool,
    /// Photo mode's "CX sky" switch is off: the engine rests whoever drives it.
    muted: bool,
    server: Vec<Line>,
    local: Vec<Line>,
    /// Counts every change to the server's lines, so a reader of [`Self::server_values`] knows when to read again.
    server_gen: u32,
    refused: i32,
    asked: Option<i32>,
    /// What the last drawn frame's sky does to the world.
    world: World,
}

impl Default for SkySession {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn starts_ci(key: &str, prefix: &str) -> bool {
    key.len() >= prefix.len() && key.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

/// `held` (a scene line already taken, or none) with `fields`' entries over it, as one JSON object. A field the
/// scene does not know is refused here, so every key written back is a plain name.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn merge_scene(held: Option<&str>, fields: &str) -> Result<String, String> {
    let entries = |src: &str| match parse_json(src).map(|n| n.kind) {
        Ok(JsonKind::Obj(e)) => Ok(e),
        Ok(_) => Err(format!("{SCENE}: not a JSON object")),
        Err(()) => Err(format!("{SCENE}: not valid JSON")),
    };
    let new = entries(fields)?;
    if let Some((k, _)) = new.iter().find(|(k, _)| !SCENE_FIELDS.contains(&k.as_str())) {
        return Err(format!("{SCENE}: unknown field {k}"));
    }
    let mut out = String::from("{");
    let mut put = |k: &str, raw: &str| {
        if out.len() > 1 {
            out.push(',');
        }
        out.push_str(&format!("\"{k}\":{raw}"));
    };
    if let Some(held) = held {
        for (k, v) in entries(held)?.iter().filter(|(k, _)| !new.iter().any(|(n, _)| n == k)) {
            put(k, v.raw(held));
        }
    }
    for (k, v) in new.iter() {
        put(k, v.raw(fields));
    }
    out.push('}');
    Ok(out)
}

/// Whether a local line for `local` hides the server's line for `server`: the same key, or two keys that choose what
/// draws. Both are lowercased already.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn hides(local: &str, server: &str) -> bool {
    local == server || (DRAW_KEYS.contains(&local) && (DRAW_KEYS.contains(&server) || server.starts_with(OVER)))
}

/// Keep `key`'s latest line: replace it, drop it for an empty value, else append it.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn record(lines: &mut Vec<Line>, key: String, value: &str, at: f64) {
    lines.retain(|l| l.key != key);
    if !value.trim().is_empty() {
        lines.push(Line { key, value: String::from(value), at });
    }
}

impl SkySession {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        Self {
            engine: SkyEngine::new(),
            theirs: SkyEngine::new(),
            mode: MODE_AUTO,
            failed: false,
            muted: false,
            server: Vec::new(),
            local: Vec::new(),
            server_gen: 0,
            refused: 0,
            asked: None,
            world: World::default(),
        }
    }

    /// The engine both sets of lines feed.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn engine(&self) -> &SkyEngine {
        &self.engine
    }

    /// The engine, for the storm's state that is not a line (the area's weather, the fed strike, a taken request).
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn engine_mut(&mut self) -> &mut SkyEngine {
        &mut self.engine
    }

    /// The looks were read again (the game's resources changed): the engine draws the new set from now on. A held
    /// `sky.look` stays held by id, so it draws the new file's look of that id, or the defaults when the file lost it.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn set_looks(&mut self, looks: LookSet) {
        let looks = Arc::new(looks);
        self.theirs.set_looks(looks.clone());
        self.engine.set_looks(looks);
    }

    /// Photo mode's animation draws `sky` in place of every line until `None`. See [`SkyEngine::set_direct`].
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn photo_direct(&mut self, sky: Option<&DirectSky>) {
        match sky {
            Some(d) => {
                self.engine.set_direct(d);
            }
            None => self.engine.clear_direct(),
        }
    }

    /// Photo mode's animation runs the sky's clock. See [`SkyEngine::set_sky_clock`].
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn photo_clock(&mut self, time: Option<f64>, lapse: [f32; 2]) {
        self.engine.set_sky_clock(time, lapse);
    }

    /// Set the switch; an unknown value is auto. Setting it again is the player's retry, so it lifts the latch.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn set_mode(&mut self, mode: u8) {
        self.mode = if mode <= MODE_OFF { mode } else { MODE_AUTO };
        self.failed = false;
    }

    /// `sky.clouds`: 0 low, 1 normal, 2 high, 3 photo.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn set_clouds(&mut self, quality: u8) {
        self.engine.live_mut().clouds = Some(quality);
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn mode(&self) -> u8 {
        self.mode
    }

    /// The engine program would not build: draw the old sky until the switch is set again or the device is new.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn fail(&mut self) {
        self.failed = true;
    }

    /// A new device: the next frame may try the build again.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn unfail(&mut self) {
        self.failed = false;
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn failed(&self) -> bool {
        self.failed
    }

    /// Does the engine draw the sky this frame? Off, or latched failed: no. On: yes. Auto: when the server drives it.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn engine_on(&self) -> bool {
        !self.failed && !self.muted && (self.mode == MODE_ON || (self.mode == MODE_AUTO && self.engine.driver_on()))
    }

    /// Would the engine draw with the server's lines and the switch alone, without a line of the player's own?
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn draws_unasked(&self) -> bool {
        !self.failed && (self.mode == MODE_ON || (self.mode == MODE_AUTO && self.theirs.driver_on()))
    }

    /// Photo mode's switch: see [`Self::muted`].
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
    }

    /// The server's line. Checked whether or not a local line hides it: a refusal is the server's to see.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn server_apply(&mut self, key: &str, value: &str, now: f64) -> Result<(), String> {
        let taken = self.take(key.to_ascii_lowercase(), value, now);
        self.refused = self.refused.saturating_add(taken.is_err() as i32);
        taken
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn take(&mut self, key: String, value: &str, now: f64) -> Result<(), String> {
        if key == REPORT {
            let asked = value.trim().parse::<i32>().ok().filter(|n| *n >= 0);
            self.asked = Some(asked.ok_or_else(|| format!("{REPORT}: not a whole number from 0"))?);
            return Ok(());
        }
        // the area's weather is where an unsaid field eases from
        self.theirs.live = self.engine.live;
        self.theirs.apply(&key, value, now)?;
        if !self.local.iter().any(|l| hides(&l.key, &key)) {
            // the player's own profiles can fill the last place; the server's draws once theirs go
            let _ = self.engine.apply(&key, value, now);
        }
        record(&mut self.server, key, value, now);
        self.server_gen = self.server_gen.wrapping_add(1);
        Ok(())
    }

    /// The answer to the last `sky.report`, once.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn report(&mut self) -> Option<Report> {
        let asked = self.asked.take()?;
        let state = match (self.failed, self.mode, self.engine_on()) {
            (true, ..) => 4,
            (_, MODE_OFF, _) => 3,
            (.., true) => 2,
            _ => 1,
        };
        let refused = core::mem::take(&mut self.refused);
        Some(Report { asked, state, refused, held: self.held() })
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn held(&self) -> i32 {
        let mut lines: Vec<&Line> = self.server.iter().filter(|l| !MOMENTS.contains(&l.key.as_str())).collect();
        lines.sort_unstable_by(|a, b| a.key.cmp(&b.key));
        let bytes = lines.iter().flat_map(|l| [l.key.as_bytes(), b"=", l.value.as_bytes(), b"\n"]).flatten();
        let h = bytes.fold(0x811c_9dc5u32, |h, b| (h ^ *b as u32).wrapping_mul(0x0100_0193));
        (h & 0x7fff_ffff) as i32
    }

    /// The sky block for this frame ([`SkyEngine::pack_frame`]), and what it does to the world kept for [`Self::world`].
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn pack_frame(&mut self, now: f64, out: &mut [f32]) -> bool {
        let packed = self.engine.pack_frame(now, out);
        self.world = if packed { world(out) } else { World::default() };
        packed
    }

    /// What the last drawn sky does to the world: nothing while the engine does not draw.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn world(&self) -> World {
        if self.engine_on() { self.world } else { World::default() }
    }

    /// The server released every key under `prefix`: a local line there still stands.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn server_release(&mut self, prefix: &str) {
        self.server.retain(|l| !starts_ci(&l.key, prefix));
        self.server_gen = self.server_gen.wrapping_add(1);
        self.theirs.release(prefix);
        if self.local.is_empty() {
            self.engine.release(prefix);
        } else {
            self.rebuild();
        }
    }

    /// The server's policy was cleared (a new login): its lines go, the player's stay.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn server_clear(&mut self) {
        self.server.clear();
        self.server_gen = self.server_gen.wrapping_add(1);
        self.theirs = SkyEngine::with_looks(self.engine.looks().clone());
        // the next server answers for its own lines
        self.refused = 0;
        self.asked = None;
        self.rebuild();
    }

    /// Changes whenever the server's lines change (a line, a release, a clear).
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn server_generation(&self) -> u32 {
        self.server_gen
    }

    /// The profile values the server's lines alone draw (no local line over them) once their fades are over, packed into
    /// `out` (resized to [`SKY_FLOATS`]).
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn server_values(&self, out: &mut Vec<f32>) {
        out.resize(SKY_FLOATS, 0.0);
        self.theirs.pack_settled(out);
    }

    /// The player's own line, through the same parse as the server's. An empty value drops the local line and lets
    /// the server's take over again.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn local_apply(&mut self, key: &str, value: &str, now: f64) -> Result<(), String> {
        let key = key.trim().to_ascii_lowercase();
        if value.trim().is_empty() {
            if !self.local.iter().any(|l| l.key == key) {
                return Err(format!("{key}: no local line to drop"));
            }
            self.local.retain(|l| l.key != key);
            self.rebuild();
            return Ok(());
        }
        self.engine.apply(&key, value, now)?;
        let draws = DRAW_KEYS.contains(&key.as_str());
        record(&mut self.local, key, value, now);
        if draws {
            // the server's sky.look or sky.blend may be in the engine still; this line hides both
            self.rebuild();
        }
        Ok(())
    }

    /// The player's chat forms (`/sky sun 180 30`): `fields`, a JSON object of `sky.scene` fields, merged into the
    /// local `sky.scene` line, each field replacing the one it names and the rest kept. The merged line is checked
    /// whole; refused, nothing changes.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn local_scene(&mut self, fields: &str, now: f64) -> Result<(), String> {
        let held = self.local.iter().find(|l| l.key == SCENE).map(|l| l.value.as_str());
        let merged = merge_scene(held, fields)?;
        self.local_apply(SCENE, &merged, now)
    }

    /// `/sky clear`: every local line goes; the server's lines stand as they arrived.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn local_clear(&mut self) {
        self.local.clear();
        self.rebuild();
    }

    /// The keys the player holds, in the order they were set.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn local_keys(&self) -> impl Iterator<Item = &str> {
        self.local.iter().map(|l| l.key.as_str())
    }

    /// The engine rebuilt: what the server's lines have come to, less what a local line hides, then the player's lines,
    /// each at the second it arrived. A line that was taken once is taken again, so nothing here is refused, except a
    /// `sky.look` whose look a reread file lost: that one stays held by id and draws the defaults, as it did before.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn rebuild(&mut self) {
        let mut fresh = self.theirs.twin();
        fresh.live = self.engine.live;
        fresh.keep_direct(&mut self.engine);
        for l in self.local.iter() {
            if DRAW_KEYS.contains(&l.key.as_str()) {
                fresh.forget_drawn();
            } else {
                fresh.forget(&l.key);
            }
        }
        let mut old = core::mem::replace(&mut self.engine, fresh);
        for l in self.local.iter() {
            if self.engine.apply(&l.key, &l.value, l.at).is_err() && l.key == LOOK {
                self.engine.hold_look(&l.value);
            }
        }
        self.engine.keep_eases(&mut old);
    }

    /// `/sky`'s line: the engine's status, the switch, and which keys are local.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn status(&self, now: f64) -> String {
        let mode = match self.mode {
            MODE_ON => "on",
            MODE_OFF => "off",
            _ => "auto",
        };
        let mut s = format!(
            "{}; engine {} (sky.engine={mode}{})",
            self.engine.status(now),
            if self.engine_on() { "drawing" } else { "idle" },
            if self.failed { ", failed to build" } else { "" }
        );
        if self.engine.direct_on() {
            s.push_str("; photo mode's animation draws over the lines");
        }
        if self.local.is_empty() {
            s.push_str("; local: none");
        } else {
            s.push_str("; local:");
            for l in self.local.iter() {
                s.push(' ');
                s.push_str(&l.key);
            }
        }
        s
    }
}
