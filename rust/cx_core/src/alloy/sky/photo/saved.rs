//! What was made in photo mode as a file the player keeps: the look, the fields moved off it, the scene and the whole
//! animation with its camera path, picture and color grading, as JSON. Fields go by their schema names and only where they differ, so a file outlives the schema it was
//! written with: a name this build lacks is left out and counted, a value is clamped to its range, and a look the
//! loaded file lacks is said. Nothing changes until the whole file has been read.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use super::super::engine::number;
use super::super::looks::{count_fits, writable};
use super::super::timeline::{CURVE_EASY, Curve, Ease, KEYS_MAX, SkyState};
use super::super::{FIELDS, SkySession};
use super::animate::Put;
use super::{
    Photo, SCENE_COVER, SCENE_HOUR, SCENE_MOON_AZ, SCENE_PHASE, SCENE_RANGE, SCENE_SLOTS, SCENE_STARS, SCENE_STORM,
    SCENE_SUN_AZ, SCENE_TINT_R, clamp_to, partners, put_num,
};
use crate::alloy::pass::grade::file::CURVE_KEYS;
use crate::alloy::pass::grade::mix::{Look, MIX_MAX, Other};
use crate::alloy::pass::grade::{CURVES, Curve as ToneCurve, PARAMS, Start};
use crate::camera::film::{CamState, PIC_SLOTS, PicState};
use crate::nui::cx_windows::{JsonKind, JsonNode, parse_json, write_json_quoted};

/// The most characters a saved sky's name has.
pub const NAME_MAX: usize = 40;
/// The key every file starts with, holding the format's number.
const MARK: &str = "cx_photo_sky";
/// The scene's slots by name, in slot order.
const SLOTS: [&str; SCENE_SLOTS] = [
    "hour", "sun_azimuth", "sun_elevation", "selune_azimuth", "selune_elevation", "selune_phase", "star_rotation", "cover",
    "storm", "tint_red", "tint_green", "tint_blue",
];
const EASES: [&str; 4] = ["smooth", "linear", "hold", "curve"];
/// The picture's slots by name, in slot order.
const PICTURE: [&str; PIC_SLOTS] = ["focus", "range", "blur", "look", "bars", "fade"];

/// Why `name` cannot be a saved sky's (it is the file's name on every system), or `None` when it can.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn name_refusal(name: &str) -> Option<&'static str> {
    const DEVICES: [&str; 6] = ["con", "prn", "aux", "nul", "com", "lpt"];
    if name.is_empty() {
        return Some("Give it a name first.");
    }
    if name.chars().count() > NAME_MAX {
        return Some("That name is too long.");
    }
    if !name.chars().all(|c| c.is_alphanumeric() || " -_'(),&!+".contains(c)) || name.trim() != name {
        return Some("A name takes letters, numbers, spaces and - _ ' ( ) , & ! +");
    }
    // Windows keeps these for devices, whatever extension follows
    let low = name.to_ascii_lowercase();
    let port = low.len() == 4 && low.as_bytes()[3].is_ascii_digit();
    let device = DEVICES.iter().enumerate().any(|(i, d)| if i < 4 { low == *d } else { port && low.starts_with(d) });
    device.then_some("Windows does not take that name for a file.")
}

/// The fields of `vals` that `keep` says, as a JSON object.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn put_fields(out: &mut String, vals: &[f32], keep: impl Fn(usize) -> bool) {
    out.push('{');
    let mut first = true;
    for (i, f) in FIELDS.iter().enumerate().filter(|(i, f)| writable(f) && keep(*i)) {
        debug_assert!(keep(i));
        if !core::mem::take(&mut first) {
            out.push_str(", ");
        }
        let _ = write!(out, "\"{}\": ", f.name);
        put_list(out, &vals[f.offset..f.offset + f.width], f.width == 1 && !f.array);
    }
    out.push('}');
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn put_list(out: &mut String, v: &[f32], bare: bool) {
    if bare {
        put_num(out, v[0]);
        return;
    }
    out.push('[');
    for (k, x) in v.iter().enumerate() {
        if k > 0 {
            out.push(',');
        }
        put_num(out, *x);
    }
    out.push(']');
}

/// The scene's slots that `keep` says, as a JSON object.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn put_scene(out: &mut String, v: &[f32; SCENE_SLOTS], keep: impl Fn(usize) -> bool) {
    out.push('{');
    let mut first = true;
    for i in (0..SCENE_SLOTS).filter(|i| keep(*i)) {
        if !core::mem::take(&mut first) {
            out.push_str(", ");
        }
        let _ = write!(out, "\"{}\": ", SLOTS[i]);
        put_num(out, v[i]);
    }
    out.push('}');
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn put_look(out: &mut String, base: &Option<String>) {
    if let Some(id) = base {
        out.push_str("\"look\": ");
        write_json_quoted(out, id);
        out.push_str(", ");
    }
}

/// `"time": 1, "ease": "curve", "curve": [..], `: how a key of any track starts. The curve only where it was shaped.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn put_key<S>(out: &mut String, first: bool, k: &Put<S>) {
    let _ = write!(out, "{}\n    {{\"time\": {}, \"ease\": \"{}\", ", if first { "" } else { "," }, k.time, EASES[k.ease as usize]);
    if k.curve != CURVE_EASY {
        out.push_str("\"curve\": ");
        put_list(out, &k.curve, false);
        out.push_str(", ");
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn put_picture(out: &mut String, p: &PicState) {
    for (i, name) in PICTURE.iter().enumerate() {
        let _ = write!(out, "{}\"{name}\": ", if i > 0 { ", " } else { "" });
        put_num(out, p.0[i]);
    }
}

/// A color look: only the numbers and curves off neutral, and the LUTs it starts from by name and sum.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn put_grading(out: &mut String, l: &Look) {
    out.push_str("\"numbers\": {");
    let mut first = true;
    for (p, v) in PARAMS.iter().zip(l.recipe.v).filter(|(p, v)| *v != p.def) {
        let _ = write!(out, "{}\"{}\": ", if core::mem::take(&mut first) { "" } else { ", " }, p.key);
        put_num(out, v);
    }
    out.push('}');
    for (name, c) in CURVE_KEYS.iter().zip(&l.recipe.curves).filter(|(_, c)| !c.is_straight()) {
        let _ = write!(out, ", \"{name}\": ");
        put_list(out, c.points().as_flattened(), false);
    }
    if let Some(s) = &l.recipe.start {
        let _ = write!(out, ", \"start\": \"{}\", \"start_sum\": \"{:016x}\"", s.name, s.sum);
    }
    if !l.others.is_empty() {
        out.push_str(", \"beside\": [");
        for (i, o) in l.others.iter().enumerate() {
            let sep = if i > 0 { ", " } else { "" };
            let _ = write!(out, "{sep}{{\"start\": \"{}\", \"start_sum\": \"{:016x}\", \"amount\": ", o.start.name, o.start.sum);
            put_num(out, o.amount);
            out.push('}');
        }
        out.push(']');
    }
}

/// A key's scene, slot by slot.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn slots_of(st: &SkyState) -> [f32; SCENE_SLOTS] {
    let ([sa, se], [ma, me], [r, g, b]) = (st.sun, st.moon, st.tint);
    [st.hour, sa, se, ma, me, st.phase, st.stars, st.cover, st.storm, r, g, b]
}

/// What a file says, read against this build: what it had that this build lacks.
struct Reader<'a> {
    src: &'a str,
    /// Fields left out: a name the schema lacks, or a value of another shape.
    skipped: usize,
    /// Looks the loaded file lacks.
    missing: Vec<String>,
}

impl Reader<'_> {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn num(&self, n: Option<&JsonNode>) -> Option<f64> {
        n.and_then(|n| number(n, self.src))
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn flag(n: Option<&JsonNode>) -> Option<bool> {
        match n?.kind {
            JsonKind::Bool(b) => Some(b),
            _ => None,
        }
    }

    /// A finite f32, so a number past its range is none.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn float(&self, n: &JsonNode) -> Option<f32> {
        number(n, self.src).map(|v| v as f32).filter(|v| v.is_finite())
    }

    /// The object's fields into `vals`, each told to `took`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn fields(&mut self, n: Option<&JsonNode>, vals: &mut [f32], mut took: impl FnMut(usize)) {
        let Some(JsonKind::Obj(entries)) = n.map(|n| &n.kind) else { return };
        for (name, node) in entries {
            let known = FIELDS.iter().position(|f| f.name == name && writable(f));
            let one = core::slice::from_ref(node);
            let items = match &node.kind {
                JsonKind::Arr(items) => &items[..],
                _ => one,
            };
            let read: Option<Vec<f32>> = items.iter().map(|n| self.float(n)).collect();
            let (Some(i), Some(read)) = (known, read) else {
                self.skipped += 1;
                continue;
            };
            let f = &FIELDS[i];
            if !count_fits(f, read.len()) {
                self.skipped += 1;
                continue;
            }
            for (slot, v) in vals[f.offset..f.offset + f.width].iter_mut().zip(read) {
                *slot = clamp_to(f, v);
            }
            took(i);
        }
    }

    /// The object's scene slots into `v`, each told to `took`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn scene(&self, n: Option<&JsonNode>, v: &mut [f32; SCENE_SLOTS], mut took: impl FnMut(usize)) {
        let Some(n) = n else { return };
        for i in 0..SCENE_SLOTS {
            if let Some(x) = n.get_prop(SLOTS[i]).and_then(|n| self.float(n)) {
                v[i] = x.clamp(SCENE_RANGE[i].0, SCENE_RANGE[i].1);
                took(i);
            }
        }
    }

    /// The look `n` names, by the id the loaded file has it under.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn look(&mut self, n: Option<&JsonNode>, s: &SkySession) -> Option<String> {
        let Some(JsonKind::Str(id)) = n.map(|n| &n.kind) else { return None };
        let found = s.engine().looks().find(id).map(String::from);
        if found.is_none() && !self.missing.contains(id) {
            self.missing.push(id.clone());
        }
        found
    }

    /// As many numbers as `N` in an array, or `None`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn list<const N: usize>(&self, n: Option<&JsonNode>) -> Option<[f32; N]> {
        let JsonKind::Arr(items) = &n?.kind else { return None };
        let read: Vec<f32> = items.iter().map(|n| self.float(n)).collect::<Option<_>>()?;
        read.try_into().ok()
    }

    /// A key's time, easing and curve, of any track, with `state`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn put<S>(&self, n: &JsonNode, state: S) -> Option<Put<S>> {
        let ease = match n.get_prop("ease").map(|n| &n.kind) {
            Some(JsonKind::Str(e)) => Ease::of(EASES.iter().position(|x| x == e).unwrap_or(0) as u32),
            _ => Ease::Smooth,
        };
        let curve: Curve = self.list(n.get_prop("curve")).unwrap_or(CURVE_EASY);
        Some(Put { time: self.num(n.get_prop("time"))?, ease, curve, state })
    }

    /// A camera key; none without a whole place.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn camera(&self, n: &JsonNode) -> Option<Put<CamState>> {
        let pos: [f32; 3] = self.list(n.get_prop("at"))?;
        let or = |name: &str, d: f32| n.get_prop(name).and_then(|n| self.float(n)).unwrap_or(d);
        let state = CamState {
            pos,
            from: self.list(n.get_prop("from")).unwrap_or(pos),
            yaw: or("yaw", 0.0) % 360.0,
            pitch: or("pitch", 90.0).clamp(0.0, 180.0),
            roll: or("roll", 0.0) % 360.0,
            fov: or("fov", 55.0).clamp(1.0, 170.0),
            shake: or("shake", 0.0).clamp(0.0, 1.0),
        };
        self.put(n, state)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn picture(&self, n: &JsonNode) -> PicState {
        let mut p = PicState::default();
        for (i, name) in PICTURE.iter().enumerate() {
            if let Some(v) = n.get_prop(name).and_then(|n| self.float(n)) {
                p.set(i, v);
            }
        }
        p
    }

    /// The starting LUT `n` names.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn start(n: &JsonNode) -> Option<Start> {
        let text = |name: &str| match n.get_prop(name).map(|n| &n.kind) {
            Some(JsonKind::Str(s)) => Some(s.as_str()),
            _ => None,
        };
        let name = text("start").filter(|s| crate::alloy::pass::grade::file::name_refusal(s).is_none())?;
        Some(Start { name: name.into(), sum: u64::from_str_radix(text("start_sum")?, 16).ok()? })
    }

    /// A color look, its starting LUTs by name alone. A number or curve this build lacks is counted.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn grading(&mut self, n: &JsonNode) -> Look {
        let mut l = Look::default();
        if let Some(JsonKind::Obj(entries)) = n.get_prop("numbers").map(|n| &n.kind) {
            for (name, node) in entries {
                let at = PARAMS.iter().position(|p| p.key == name);
                let set = at.zip(self.float(node)).is_some_and(|(i, v)| l.recipe.set(i, v));
                self.skipped += usize::from(!set);
            }
        }
        for c in 0..CURVES {
            let Some(JsonKind::Arr(items)) = n.get_prop(CURVE_KEYS[c]).map(|n| &n.kind) else { continue };
            let read: Vec<f32> = items.iter().filter_map(|n| self.float(n)).collect();
            let points: Vec<[f32; 2]> = read.chunks_exact(2).map(|p| [p[0], p[1]]).collect();
            match ToneCurve::of(&points).filter(|_| read.len() == items.len() && read.len() % 2 == 0) {
                Some(curve) => l.recipe.curves[c] = curve,
                None => self.skipped += 1,
            }
        }
        l.recipe.start = Self::start(n);
        if let Some(JsonKind::Arr(items)) = n.get_prop("beside").map(|n| &n.kind) {
            l.others = items
                .iter()
                .take(MIX_MAX - 1)
                .filter_map(|n| {
                    let amount = n.get_prop("amount").and_then(|n| self.float(n))?.clamp(0.0, 100.0);
                    Some(Other { start: Self::start(n)?, base: None, amount })
                })
                .collect();
        }
        l
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn key(&mut self, n: &JsonNode, s: &SkySession, defaults: &[f32]) -> Option<Put<SkyState>> {
        let mut vals = Vec::from(defaults);
        self.fields(n.get_prop("fields"), &mut vals, |_| ());
        let mut v = SCENE_RANGE.map(|(_, _, d)| d);
        self.scene(n.get_prop("scene"), &mut v, |_| ());
        let state = SkyState {
            base: self.look(n.get_prop("look"), s),
            vals,
            place: Self::flag(n.get_prop("place")).unwrap_or(false),
            hour: v[SCENE_HOUR],
            days: self.num(n.get_prop("days")).unwrap_or(0.0) as u32,
            sun: [v[SCENE_SUN_AZ], v[SCENE_SUN_AZ + 1]],
            moon: [v[SCENE_MOON_AZ], v[SCENE_MOON_AZ + 1]],
            stars: v[SCENE_STARS],
            phase: v[SCENE_PHASE],
            moon_on: Self::flag(n.get_prop("selune")).unwrap_or(true),
            tears_on: Self::flag(n.get_prop("tears")).unwrap_or(true),
            seed: n.get_prop("tears_seed").and_then(|n| self.float(n)).unwrap_or(0.0),
            cover: v[SCENE_COVER],
            storm: v[SCENE_STORM],
            tint: [v[SCENE_TINT_R], v[SCENE_TINT_R + 1], v[SCENE_TINT_R + 2]],
        };
        self.put(n, state)
    }
}

impl Photo {
    /// The sky as made, for a file: the player's own edits and the animation, whatever plays or is under the playhead.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn to_file(&self) -> String {
        let own = self.own();
        let mut out = format!("{{\n  \"{MARK}\": 1,\n  ");
        put_look(&mut out, &own.base);
        out.push_str("\"fields\": ");
        put_fields(&mut out, &own.vals, |i| own.touched[i]);
        let _ = write!(out, ",\n  \"place\": {}, \"scene\": ", own.place);
        put_scene(&mut out, &own.scene, |i| own.scene_touched[i]);
        if let Some(on) = own.moon {
            let _ = write!(out, ",\n  \"selune\": {on}");
        }
        if let Some((on, seed)) = own.tears {
            let _ = write!(out, ",\n  \"tears\": {on}, \"tears_seed\": ");
            put_num(&mut out, seed);
        }
        let a = self.kept();
        let _ = write!(
            out,
            ",\n  \"animation\": {{\"on\": {}, \"mode\": {}, \"length\": {}, \"speed\": {}, \"run\": {}, \"motion\": {}, \"keys\": [",
            a.on, a.mode, a.length, a.speed, a.run, a.motion
        );
        for (n, k) in a.keys.iter().enumerate() {
            put_key(&mut out, n == 0, k);
            let st = &k.state;
            put_look(&mut out, &st.base);
            let _ = write!(out, "\"days\": {}, \"place\": {}, \"scene\": ", st.days, st.place);
            put_scene(&mut out, &slots_of(st), |_| true);
            let _ = write!(out, ", \"selune\": {}, \"tears\": {}, \"tears_seed\": ", st.moon_on, st.tears_on);
            put_num(&mut out, st.seed);
            out.push_str(", \"fields\": ");
            put_fields(&mut out, &st.vals, |i| {
                let r = FIELDS[i].offset..FIELDS[i].offset + FIELDS[i].width;
                st.vals[r.clone()] != self.defaults[r]
            });
            out.push('}');
        }
        out.push_str("]}");
        // a file with neither is as it always was
        if !a.cam.is_empty() || a.shake > 0.0 || a.cam_flags != 0 {
            let _ = write!(out, ",\n  \"camera\": {{\"flags\": {}, \"shake\": {}, \"keys\": [", a.cam_flags, a.shake);
            for (n, k) in a.cam.iter().enumerate() {
                put_key(&mut out, n == 0, k);
                let c = &k.state;
                out.push_str("\"at\": ");
                put_list(&mut out, &c.pos, false);
                out.push_str(", \"from\": ");
                put_list(&mut out, &c.from, false);
                for (name, v) in [("yaw", c.yaw), ("pitch", c.pitch), ("roll", c.roll), ("fov", c.fov), ("shake", c.shake)] {
                    let _ = write!(out, ", \"{name}\": ");
                    put_num(&mut out, v);
                }
                out.push('}');
            }
            out.push_str("]}");
        }
        if !a.pic.is_empty() || a.still != PicState::default() {
            out.push_str(",\n  \"picture\": {");
            put_picture(&mut out, &a.still);
            out.push_str(", \"keys\": [");
            for (n, k) in a.pic.iter().enumerate() {
                put_key(&mut out, n == 0, k);
                put_picture(&mut out, &k.state);
                out.push('}');
            }
            out.push_str("]}");
        }
        if !a.look.is_empty() || a.look_made {
            out.push_str(",\n  \"color\": {");
            if a.look_made {
                out.push_str("\"look\": {");
                put_grading(&mut out, &a.own_look);
                out.push_str("}, ");
            }
            out.push_str("\"keys\": [");
            for (n, k) in a.look.iter().enumerate() {
                put_key(&mut out, n == 0, k);
                put_grading(&mut out, &k.state);
                out.push('}');
            }
            out.push_str("]}");
        }
        // a path made with the server's sky, or indoors, does not bring a sky with it
        if !self.sky && !a.cam.is_empty() {
            out.push_str(",\n  \"sky\": false");
        }
        out.push_str("\n}\n");
        out
    }

    /// The sky `text` holds, in place of everything the tab and the timeline have; the CX sky is switched on. What the
    /// player should know about it (empty: all of it came), or why it was refused, with nothing changed.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn open_file(&mut self, s: &SkySession, text: &str) -> Result<String, String> {
        let root = parse_json(text).map_err(|_| String::from("That file is damaged: it is not valid JSON."))?;
        if root.get_prop(MARK).is_none() {
            return Err(String::from("That file is not a sky saved in photo mode."));
        }
        let mut r = Reader { src: text, skipped: 0, missing: Vec::new() };
        let mut own = Photo::new().own();
        own.base = r.look(root.get_prop("look"), s);
        let touched = &mut own.touched;
        r.fields(root.get_prop("fields"), &mut own.vals, |i| touched[i] = true);
        own.place = Reader::flag(root.get_prop("place")).unwrap_or(false);
        let moved = &mut own.scene_touched;
        r.scene(root.get_prop("scene"), &mut own.scene, |i| {
            moved[i] = true;
            partners(i).iter().for_each(|p| moved[*p] = true);
        });
        own.moon = Reader::flag(root.get_prop("selune"));
        let seed = root.get_prop("tears_seed").and_then(|n| r.float(n)).unwrap_or(0.0);
        own.tears = Reader::flag(root.get_prop("tears")).map(|on| (on, seed));

        let mut kept = Photo::new().kept();
        if let Some(a) = root.get_prop("animation") {
            let or = |name: &str, d: f64| r.num(a.get_prop(name)).unwrap_or(d);
            kept.on = Reader::flag(a.get_prop("on")).unwrap_or(false);
            kept.mode = or("mode", 0.0) as u32;
            kept.length = or("length", kept.length);
            kept.speed = or("speed", kept.speed);
            kept.run = or("run", kept.run);
            kept.motion = or("motion", kept.motion);
            if let Some(JsonKind::Arr(keys)) = a.get_prop("keys").map(|n| &n.kind) {
                for k in keys.iter().take(KEYS_MAX) {
                    kept.keys.extend(r.key(k, s, &self.defaults));
                }
            }
        }
        let keys = |n: &JsonNode| match n.get_prop("keys").map(|n| &n.kind) {
            Some(JsonKind::Arr(keys)) => keys.iter().take(KEYS_MAX).cloned().collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        if let Some(c) = root.get_prop("camera") {
            kept.cam_flags = r.num(c.get_prop("flags")).unwrap_or(0.0) as u32;
            kept.shake = c.get_prop("shake").and_then(|n| r.float(n)).unwrap_or(0.0);
            kept.cam.extend(keys(c).iter().filter_map(|k| r.camera(k)));
        }
        if let Some(p) = root.get_prop("picture") {
            kept.still = r.picture(p);
            kept.pic.extend(keys(p).iter().filter_map(|k| r.put(k, r.picture(k))));
        }
        // a file that says nothing of the color look leaves the player's as it is
        let mine = self.kept();
        (kept.own_look, kept.look_made) = (mine.own_look, mine.look_made);
        if let Some(c) = root.get_prop("color") {
            if let Some(l) = c.get_prop("look") {
                (kept.own_look, kept.look_made) = (r.grading(l), true);
            }
            for k in keys(c) {
                let look = r.grading(&k);
                kept.look.extend(r.put(&k, look));
            }
        }
        let was = self.open_step(0);
        self.put_back(own, kept);
        self.close_step(0, was, true);
        self.set_sky(Reader::flag(root.get_prop("sky")).unwrap_or(true));
        (self.flash, self.comet, self.hold) = (None, None, false);
        self.dirty = true;
        self.filed = Some(self.to_file());

        let mut note = String::new();
        if !r.missing.is_empty() {
            let _ = write!(note, " It uses a look this game does not have: {}.", r.missing.join(", "));
        }
        if r.skipped > 0 {
            let _ = write!(note, " Left out, unknown to this version: {}.", r.skipped);
        }
        Ok(note)
    }

    /// What was made is in a file now.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn mark_filed(&mut self, text: String) {
        self.filed = Some(text);
    }

    /// Something was made or changed since the last save or load.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn unfiled(&self) -> bool {
        let now = self.to_file();
        match &self.filed {
            Some(was) => *was != now,
            None => Photo::new().to_file() != now,
        }
    }
}
