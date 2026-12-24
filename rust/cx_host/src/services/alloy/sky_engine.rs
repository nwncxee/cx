//! Live owner of the sky engine's session (`cx_core::alloy::sky::SkySession`): one per client, fed by the server's
//! `sky.*` policy lines and the player's `/sky` lines, switched by `sky.engine`, and packed once a frame into the
//! sky block, and holding the looks read from `cx_skylooks.2da`. Nothing here logs: a line is applied silently and a
//! refusal goes back to the caller, and the looks' refusals are the caller's to read and log.

use alloc::format;
use alloc::string::String;

use cx_core::alloy::pass::grade::mix::Look;
use cx_core::alloy::sky::lightning::{self, Placement, StormIn, StormOut, StrikeFeed};
use cx_core::alloy::sky::photo::animate::{AnimView, DO_CAM_NEXT, DO_ON, DO_PLAY, DO_REPLACE, FIELD_STEP, LANE_CAM, SCENE_STEP};
use cx_core::alloy::sky::photo::saved::name_refusal;
use cx_core::alloy::sky::photo::{Photo, SCENE_SLOTS};
use cx_core::alloy::sky::{FIELDS, LookSet, LooksFrom, Report, SkySession, World};
use cx_core::camera::film::{CamState, PicState};

use super::color_look;
use super::photo_saved::{self, ASKS, DO_DELETE, DO_LOAD, DO_SAVE, DONE, REFUSED, SavedSkies};
use crate::platform::sync::{LazyGlobal, SpinMutex};

/// The service's one lifetime owner: the session, photo mode's Sky tab that feeds it, and the skies saved from it,
/// behind one lock.
struct SkyEngineState {
    session: SkySession,
    photo: Photo,
    saved: SavedSkies,
}

fn new_state() -> SpinMutex<SkyEngineState> {
    SpinMutex::new(SkyEngineState { session: SkySession::new(), photo: Photo::new(), saved: SavedSkies::default() })
}

static STATE: LazyGlobal<SpinMutex<SkyEngineState>> = LazyGlobal::new();

/// Runs `f` on the session under the owner's lock.
fn with<R>(f: impl FnOnce(&mut SkySession) -> R) -> R {
    let mut g = STATE.get_or_init(new_state).lock();
    f(&mut g.session)
}

/// Runs `f` on photo mode's Sky tab and the session it feeds, under the owner's one lock.
fn with_photo<R>(f: impl FnOnce(&mut Photo, &mut SkySession) -> R) -> R {
    let mut g = STATE.get_or_init(new_state).lock();
    let SkyEngineState { session, photo, .. } = &mut *g;
    f(photo, session)
}

/// As [`with_photo`] for an edit of the Sky tab's: with keys on the animation's timeline it is stored in one of them.
/// `step`: what a drag undoes as one ([`Photo::edit_step`]).
fn with_edit<R>(step: u32, f: impl FnOnce(&mut Photo, &SkySession) -> R) -> R {
    with_photo(|p, s| p.edit_step(s, step, f))
}

/// The Color tab's side of the timeline: what the player changed there goes in, and the look the keys have comes back.
/// The tab's own lock is taken inside this one's, never the other way.
fn sync_look(p: &mut Photo, edit: Option<(Look, bool, u32)>) {
    if let Some((look, made, gesture)) = edit {
        p.look_edit(&look, made, gesture);
    }
}

fn show_look(p: &mut Photo) {
    if let Some(due) = p.look_due() {
        color_look::show(&due);
    }
}

/// Photo mode came up: the Sky tab's kept edits go back in on the next flush.
pub fn photo_enter() {
    with_photo(|p, _| p.enter());
}

/// Photo mode went: every line the Sky tab holds is dropped now; the edits are kept for the session.
pub fn photo_leave(now: f64) {
    let edit = color_look::take_edit();
    with_photo(|p, s| {
        sync_look(p, edit);
        p.leave(s, now);
        show_look(p);
    });
}

/// Bring the session's lines to what the Sky tab says. Cheap when nothing changed. See [`Photo::flush`].
pub fn photo_flush(now: f64) -> bool {
    let edit = color_look::take_edit();
    with_photo(|p, s| {
        sync_look(p, edit);
        let moved = p.flush(s, now);
        show_look(p);
        moved
    })
}

pub fn photo_active() -> bool {
    with_photo(|p, _| p.active())
}

/// The "CX sky" switch.
pub fn photo_set_sky(on: bool) {
    with_photo(|p, _| p.set_sky(on));
}

pub fn photo_sky() -> bool {
    with_photo(|p, _| p.sky())
}

/// Draw over look `id`, or over the server's sky for an empty id; false for a look the loaded file lacks.
pub fn photo_set_base(id: &str) -> bool {
    with_photo(|p, s| p.edit_base(s, id))
}

/// The look the edits lie over; empty for the server's sky.
pub fn photo_base() -> String {
    with_photo(|p, _| String::from(p.base().unwrap_or("")))
}

/// Every shown value (`SKY_FLOATS`-shaped) and, per [`cx_core::alloy::sky::FIELDS`] index, 1 where the player moved
/// the field. Writes as much as fits; allocates nothing.
pub fn photo_view(vals: &mut [f32], touched: &mut [u8]) {
    with_photo(|p, s| {
        for (i, f) in FIELDS.iter().enumerate() {
            if let Some(t) = touched.get_mut(i) {
                *t = p.touched(i) as u8;
            }
            for c in 0..f.width {
                if let Some(v) = vals.get_mut(f.offset + c) {
                    *v = p.get(s, i, c);
                }
            }
        }
    });
}

/// Move component `comp` of field `i`, clamped to its range. See [`Photo::set`].
pub fn photo_set(i: usize, comp: usize, v: f32) -> bool {
    with_edit(FIELD_STEP | (i as u32 & 0xffff) << 8 | comp as u32 & 0xff, |p, s| p.set(s, i, comp, v))
}

pub fn photo_reset(i: usize) {
    with_edit(0, |p, _| p.reset(i));
}

pub fn photo_reset_all() {
    with_edit(0, |p, _| p.reset_all());
}

/// The scene slots' values (the player's where moved, else what is in force) and, per slot, 1 where the player moved
/// it.
pub fn photo_scene_view(vals: &mut [f32], touched: &mut [u8]) {
    with_photo(|p, s| {
        for slot in 0..SCENE_SLOTS {
            if let Some(v) = vals.get_mut(slot) {
                *v = p.scene(s, slot);
            }
            if let Some(t) = touched.get_mut(slot) {
                *t = p.scene_touched(slot) as u8;
            }
        }
    });
}

pub fn photo_set_scene(slot: usize, v: f32) -> bool {
    with_edit(SCENE_STEP | slot as u32 & 0xffff, |p, s| p.set_scene(s, slot, v))
}

pub fn photo_reset_scene(slot: usize) {
    with_edit(0, |p, _| p.reset_scene(slot));
}

/// Place the sun, moon and stars by hand (true) or by the hour.
pub fn photo_set_place(place: bool) {
    with_edit(0, |p, _| p.set_place(place));
}

pub fn photo_place() -> bool {
    with_photo(|p, _| p.place())
}

/// A flash or a comet (`EVENT_*`); false while the switch is off.
pub fn photo_event(kind: u8) -> bool {
    with_photo(|p, _| p.event(kind))
}

/// Photo mode's Hold is on.
pub fn photo_hold() -> bool {
    with_photo(|p, _| p.hold())
}

/// Whether Selune draws by what the Sky tab says. See [`Photo::moon_on`].
pub fn photo_moon() -> bool {
    with_photo(|p, s| p.moon_on(s))
}

/// The Moon switch. See [`Photo::set_moon`].
pub fn photo_set_moon(on: bool) {
    with_edit(0, |p, s| p.set_moon(s, on));
}

/// Whether the Tears draw by what the Sky tab says. See [`Photo::tears_on`].
pub fn photo_tears() -> bool {
    with_photo(|p, s| p.tears_on(s))
}

/// The Tears switch. See [`Photo::set_tears`].
pub fn photo_set_tears(on: bool) {
    with_edit(0, |p, s| p.set_tears(s, on));
}

/// "Shuffle": the Tears on, scattered anew.
pub fn photo_shuffle_tears() {
    with_edit(0, |p, s| p.shuffle_tears(s));
}

/// Why Selune, switched on, does not show: a `HINT_*` code. See [`Photo::moon_hint`].
pub fn photo_moon_hint() -> u8 {
    with_photo(|p, s| p.moon_hint(s))
}

/// How many fields the player moved.
pub fn photo_touched_count() -> usize {
    with_photo(|p, _| p.touched_count())
}

/// The last refusal a flush met, or empty.
pub fn photo_error() -> String {
    with_photo(|p, _| String::from(p.error()))
}

/// "Copy as 2DA row": a header naming the changed columns and one row. See [`Photo::export`].
pub fn photo_export() -> String {
    with_photo(|p, s| p.export(s))
}

/// Runs `f` on the saved skies' list under the owner's lock.
fn with_saved<R>(f: impl FnOnce(&mut SavedSkies) -> R) -> R {
    f(&mut STATE.get_or_init(new_state).lock().saved)
}

/// The skies saved in folder `dir`, read again; how many. The folder is read outside the lock.
pub fn photo_saved_open(dir: &str) -> usize {
    let names = photo_saved::list(dir);
    with_saved(|v| {
        v.dir.clear();
        v.dir.push_str(dir);
        v.names = names;
        v.names.len()
    })
}

/// Saved sky `i`'s name, or empty past the end.
pub fn photo_saved_name(i: usize) -> String {
    with_saved(|v| v.names.get(i).cloned().unwrap_or_default())
}

/// What the last [`photo_saved_do`] has to say to the player.
pub fn photo_saved_said() -> String {
    with_saved(|v| v.said.clone())
}

/// Save the sky the tab has under `name`, load the one saved so, or delete it (`photo_saved::DO_*`): one of its answers.
/// What would lose something (a sky of that name, changes in no file, the file itself) asks first unless `sure`.
pub fn photo_saved_do(cmd: u8, name: &str, sure: bool) -> u8 {
    let (dir, listed) = with_saved(|v| (v.dir.clone(), v.listed(name).map(String::from)));
    let (answer, said) = saved_do(cmd, name, sure, &dir, listed);
    let names = (answer == DONE).then(|| photo_saved::list(&dir));
    with_saved(|v| {
        v.said = said;
        v.names = names.unwrap_or_else(|| core::mem::take(&mut v.names));
    });
    answer
}

fn saved_do(cmd: u8, name: &str, sure: bool, dir: &str, listed: Option<String>) -> (u8, String) {
    if let Some(why) = name_refusal(name) {
        return (REFUSED, String::from(why));
    }
    if dir.is_empty() {
        return (REFUSED, String::from("There is no folder to save in."));
    }
    if cmd == DO_SAVE {
        if listed.is_some() && !sure {
            return (ASKS, format!("That replaces {name}: press it again."));
        }
        let text = with_photo(|p, _| p.to_file());
        let name = listed.as_deref().unwrap_or(name);
        if !photo_saved::write(dir, name, &text) {
            return (REFUSED, format!("Could not write in {dir}"));
        }
        with_photo(|p, _| p.mark_filed(text));
        return (DONE, format!("Saved {name}."));
    }
    let Some(name) = listed else { return (REFUSED, format!("There is no saved sky called {name}.")) };
    match cmd {
        DO_LOAD => {
            if !sure && with_photo(|p, _| p.unfiled()) {
                return (ASKS, String::from("That drops changes you have not saved: press it again."));
            }
            let Some(text) = photo_saved::read(dir, &name) else {
                return (REFUSED, format!("Could not read {name}."));
            };
            match with_photo(|p, s| p.open_file(s, &text)) {
                Ok(note) => (DONE, format!("Loaded {name}.{note}")),
                Err(why) => (REFUSED, why),
            }
        }
        DO_DELETE if !sure => (ASKS, format!("That deletes {name} for good: press it again.")),
        DO_DELETE if photo_saved::delete(dir, &name) => (DONE, format!("Deleted {name}.")),
        DO_DELETE => (REFUSED, format!("Could not delete {name}.")),
        _ => (REFUSED, String::new()),
    }
}

/// What the animation strip shows. See [`Photo::anim_view`].
pub fn photo_anim_view() -> AnimView {
    with_photo(|p, _| p.anim_view())
}

/// Track `lane`'s keys' times and easings, as many as fit; how many were written.
pub fn photo_anim_keys(lane: u32, times: &mut [f64], eases: &mut [u8]) -> usize {
    with_photo(|p, _| {
        let mut n = 0;
        for (i, (t, e)) in times.iter_mut().zip(eases.iter_mut()).enumerate() {
            let Some((time, ease)) = p.anim_lane_key(lane, i) else { break };
            (*t, *e) = (time, ease as u8);
            n = i + 1;
        }
        n
    })
}

/// The selected key's curve. See [`Photo::anim_set_curve`].
pub fn photo_anim_set_curve(curve: [f32; 4]) -> bool {
    with_photo(|p, _| p.anim_set_curve(curve))
}

/// Photo mode's camera this frame, as the timeline has it.
#[derive(Copy, Clone, Debug, Default)]
pub struct PhotoCamera {
    /// Where the path has the camera; `None` while the player flies it.
    pub path: Option<CamState>,
    /// The path plays: flying waits.
    pub plays: bool,
    /// The hand's shake over whichever of the two: degrees of yaw, pitch and roll.
    pub shake: [f32; 3],
}

/// The timeline's say in the camera with the character at `anchor`. Allocates nothing.
pub fn photo_camera(anchor: [f32; 3]) -> PhotoCamera {
    with_photo(|p, _| {
        let path = p.cam_now(anchor);
        PhotoCamera { path, plays: p.cam_plays(), shake: p.cam_shaken(path.map_or(p.cam_steady(), |c| c.shake)) }
    })
}

/// The player flew off the path. See [`Photo::cam_release`].
pub fn photo_camera_release() {
    with_photo(|p, _| p.cam_release());
}

pub fn photo_camera_plays() -> bool {
    with_photo(|p, _| p.cam_plays())
}

/// The path in `out.len()` places. See [`Photo::cam_path`].
pub fn photo_camera_path(anchor: [f32; 3], out: &mut [[f32; 3]]) -> bool {
    with_photo(|p, _| p.cam_path(anchor, out))
}

/// Camera key `i`'s place. See [`Photo::cam_key_place`].
pub fn photo_camera_key(i: usize, anchor: [f32; 3]) -> Option<[f32; 3]> {
    with_photo(|p, _| p.cam_key_place(i, anchor))
}

/// The picture's values while photo mode is on, and whether its focus is in use. See [`Photo::pic_now`].
pub fn photo_picture() -> Option<(PicState, bool)> {
    crate::services::camera::free_cam::active().then(|| with_photo(|p, _| p.pic_now()))?
}

/// `photo.pointkey`: the camera as it is becomes the path's next point, `secs` after the last, with Animate switched on
/// for it. False when the timeline is full or as long as it can be, or while it plays.
pub fn photo_path_point(secs: f64) -> bool {
    let here = crate::services::camera::free_cam::here();
    with_photo(|p, s| {
        if p.cam_plays() {
            return false;
        }
        p.anim_do(s, DO_ON, 1, 0.0);
        p.anim_do_at(s, DO_CAM_NEXT, 0, secs, &here) == cx_core::alloy::sky::photo::animate::DONE
            && p.anim_view().lane == LANE_CAM
    })
}

/// The index of the look the edits lie over; -1 for the server's sky, or a look the loaded file lost.
pub fn photo_base_index() -> i32 {
    with_photo(|p, s| {
        let looks = s.engine().looks().looks();
        p.base().and_then(|id| looks.iter().position(|l| l.id == id)).map_or(-1, |i| i as i32)
    })
}

/// One command of the strip's (`animate::DO_*`). See [`Photo::anim_do`].
pub fn photo_anim_do(cmd: u32, arg: i32, v: f64) -> u8 {
    // read before the lock: the camera's own is never taken inside this one
    let here = crate::services::camera::free_cam::here();
    with_photo(|p, s| p.anim_do_at(s, cmd, arg, v, &here))
}

/// The mouse button went up: the next change is one of its own to undo.
pub fn photo_settle() {
    with_photo(|p, _| p.settle());
}

/// `photo.replacekey`: the camera, the sky or the look as it is now into the key that is selected or under the playhead, on
/// the strip's track. False when there is none.
pub fn photo_replace_key() -> bool {
    let edit = color_look::take_edit();
    with_photo(|p, _| sync_look(p, edit));
    photo_anim_do(DO_REPLACE, 0, 0.0) == cx_core::alloy::sky::photo::animate::DONE
}

/// The starting LUT number `i` that the looks of a loaded file name and nothing has given yet; empty past the last.
pub fn photo_look_wanted(i: usize) -> String {
    with_photo(|p, _| p.looks_wanted().get(i).map(|s| String::from(&*s.name)).unwrap_or_default())
}

/// The LUT called `name`, for the looks that wait for it: false when it is not the one they were made from.
pub fn photo_look_give(name: &str, raw: &[u8], kind: u8) -> bool {
    let starts = with_photo(|p, _| p.looks_wanted());
    let mut given = false;
    for start in starts.iter().filter(|s| &*s.name == name) {
        if let Some(cube) = color_look::start_cube(start, (raw, kind)) {
            with_photo(|p, _| p.looks_give(start, &cube));
            given = true;
        }
    }
    given
}

/// `photo.playkey`: play or pause. False (the key is the game's) while the animation is off.
pub fn photo_anim_key_press(down: bool) -> bool {
    with_photo(|p, s| {
        let on = p.anim_on();
        if on && down {
            p.anim_do(s, DO_PLAY, 0, 0.0);
        }
        on
    })
}

/// How many looks the loaded file gave (`default` first).
pub fn photo_look_count() -> usize {
    with(|s| s.engine().looks().looks().len())
}

/// Look `i`'s id and description, or `None` past the end.
pub fn photo_look(i: usize) -> Option<(String, String)> {
    with(|s| s.engine().looks().looks().get(i).map(|l| (l.id.clone(), l.description.clone())))
}

/// Apply one of the server's `sky.*` policy lines at monotonic second `now`. See [`SkySession::server_apply`].
pub fn sky_apply(key: &str, value: &str, now: f64) -> Result<(), String> {
    with(|s| s.server_apply(key, value, now))
}

/// Release every server `sky.*` key under `prefix` (ASCII case ignored). See [`SkySession::server_release`].
pub fn sky_release(prefix: &str) {
    with(|s| s.server_release(prefix));
}

/// Policy cleared: the server's lines go, the player's stay.
pub fn sky_clear() {
    with(|s| s.server_clear());
}

/// The player's own line (`/sky key=value`). See [`SkySession::local_apply`].
pub fn sky_local(key: &str, value: &str, now: f64) -> Result<(), String> {
    with(|s| s.local_apply(key, value, now))
}

/// The player's `/sky sun ...` forms: `sky.scene` fields merged into the local scene line. See
/// [`SkySession::local_scene`].
pub fn sky_local_scene(fields: &str, now: f64) -> Result<(), String> {
    with(|s| s.local_scene(fields, now))
}

/// `/sky clear`: the player's lines go, photo mode's with them (they come back on its next change).
pub fn sky_local_clear() {
    with_photo(|p, s| {
        s.local_clear();
        p.forget_lines();
    });
}

/// The server drives the sky (`sky.driver=server`).
pub fn sky_driver_on() -> bool {
    with(|s| s.engine().driver_on())
}

/// `sky.engine`: 0 auto, 1 on, 2 off. Lifts the build-failure latch.
pub fn sky_set_mode(mode: u8) {
    with(|s| s.set_mode(mode));
}

/// `sky.clouds`: how finely the clouds are drawn, 0 low, 1 normal, 2 high, 3 photo.
pub fn sky_set_clouds(quality: u8) {
    with(|s| s.set_clouds(quality));
}

/// The engine program failed to build: latch off until the switch is set again or the device is new.
pub fn sky_fail() {
    with(|s| s.fail());
}

/// A new device: lift the latch.
pub fn sky_unfail() {
    with(|s| s.unfail());
}

pub fn sky_failed() -> bool {
    with(|s| s.failed())
}

/// Does the engine draw the sky this frame?
pub fn sky_engine_on() -> bool {
    with(|s| s.engine_on())
}

/// Write the whole sky block for monotonic second `now`; false when `out` is shorter than the block. Allocates
/// nothing once the owner exists.
pub fn sky_pack(now: f64, out: &mut [f32]) -> bool {
    with(|s| s.pack_frame(now, out))
}

/// What the last drawn sky does to the world. See [`SkySession::world`].
pub fn sky_world() -> World {
    with(|s| s.world())
}

/// The answer to the server's last `sky.report`, once. See [`SkySession::report`].
pub fn sky_report() -> Option<Report> {
    with(|s| s.report())
}

/// The looks, read again: `Some(bytes)`, the `cx_skylooks.2da` the game's resources hold (empty when it could not be
/// read, which refuses the whole file), or `None` when they hold none and CX's own file applies. A held look stays
/// held by id. See [`SkySession::set_looks`].
pub fn sky_load_looks(content: Option<&[u8]>) {
    let looks = match content {
        Some(bytes) => LookSet::parse(bytes, LooksFrom::Content),
        None => LookSet::shipped(),
    };
    with(|s| s.set_looks(looks));
}

/// `/sky looks`: one line per look, its id and its description.
pub fn sky_looks() -> String {
    with(|s| s.engine().looks().list())
}

/// Where the looks came from and what was refused: the summary line, then one line per refusal.
pub fn sky_looks_report() -> String {
    with(|s| s.engine().looks().report())
}

/// One status line for `/sky` and the logs.
pub fn sky_status(now: f64) -> String {
    with(|s| s.status(now))
}
/// The storm system's frame with the sky: the area's weather in, a request, the hold, the chance and the look's
/// lightning out. See [`lightning::storm_tick`].
pub fn sky_storm_tick(inp: &StormIn, out: &mut StormOut) {
    with(|s| lightning::storm_tick(s, inp, out));
}

/// Where a strike goes in the drawn sky now. See [`lightning::place`].
pub fn sky_strike_place(now: f64, eye_km: [f32; 2], azimuth: f32, seed: u32, bolt: bool) -> Placement {
    with(|s| lightning::place_now(s, now, eye_km, azimuth, seed, bolt))
}

/// The storm system's live strike this frame, for the engine to light its clouds with.
pub fn sky_strike_feed(f: &StrikeFeed, now: f64) {
    with(|s| s.engine_mut().live_mut().feed(*f, now));
}
