//! Which level of detail an object shows, by the engine's two distances and a band about each in which nothing changes.

use super::math::{V3, apart};
use super::world::{World, index};
use super::Xforms;
use crate::alloy::db::anim::dangly_lod::{lod_choose, lod_clamp_level};

/// `Dirty.Tree`.
const TREE: u32 = 1 << 4;
/// How far the eye may drift before anything is chosen anew, squared: well inside the band.
const DRIFT: f32 = 0.1 * 0.1;

/// An object's levels. `at` is its place in [`super::View::lod_list`] and 1, 0 for one that is not there.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Level {
    pub near: f32,
    pub far: f32,
    pub levels: i32,
    pub at: i32,
}

impl Xforms {
    /// Object `i` has `levels` levels.
    pub fn set_levels(&mut self, i: usize, levels: i32) {
        self.levels[i].levels = levels;
        let (at, n) = (self.levels[i].at as usize, self.head.lod_n as usize);
        if levels >= 2 && at == 0 {
            self.lod_list[n] = i as i32;
            self.levels[i].at = n as i32 + 1;
            self.head.lod_n += 1;
        } else if levels < 2 && at != 0 {
            let last = self.lod_list[n - 1];
            self.lod_list[at - 1] = last;
            self.levels[last as usize].at = at as i32;
            self.levels[i].at = 0;
            self.head.lod_n -= 1;
        }
    }

    pub(super) fn forget_levels(&mut self, w: &World, i: usize) {
        self.set_levels(i, 0);
        w.put_lod_shown(i, 0);
    }

    /// Chooses the level of every object of world scene `scene` that has some, seen from `eye`: one step at most, and none while neither the eye
    /// nor anything moved. `reach` is the player's own setting of how far a model is drawn in full.
    pub fn choose_levels(&mut self, w: &World, scene: usize, eye: V3, enabled: bool, reach: f32, band: f32) {
        let marks = w.marked();
        if apart(self.head.lod_eye, eye) <= DRIFT && marks == self.head.lod_mark {
            self.head.lod_settled += 1;
            return;
        }
        (self.head.lod_eye, self.head.lod_mark) = (eye, marks);
        for k in 0..self.head.lod_n as usize {
            let i = self.lod_list[k] as usize;
            let l = self.levels[i];
            if !w.objects().live_at(i) || index(w.obj_scene(i)) != scene {
                continue;
            }
            let [x, y, z, _] = w.obj_sphere(i);
            let shown = i32::from(w.obj_lod_shown(i));
            let want = lod_choose(apart([x, y, z], eye), l.near, l.far, shown, enabled, reach, band, true);
            let want = lod_clamp_level(want, l.levels as u8, enabled);
            if i32::from(want) == shown {
                self.head.lod_held += 1;
                continue;
            }
            w.put_lod_shown(i, want);
            self.head.lod_swaps += 1;
            self.head.lod_gen = self.head.lod_gen.wrapping_add(1);
            // both levels' records are there: whoever draws has to learn which one it is
            w.mark_object(i, TREE);
        }
    }
}
