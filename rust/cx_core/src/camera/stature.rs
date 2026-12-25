//! How tall a creature stands, and the camera height that fits it. A custom camera offset is tuned on one
//! character: these are the rules that carry it to a taller or a shorter one.

use crate::math::{abs_f32, clamp_f32, max_f32, quat_mul, quat_transform};

/// Metres from the floor to the head bone of the stock human male (`pmh0`), standing. The size an offset means what it says.
pub const HUMAN_HEAD: f32 = 1.733;
/// `appearance.2da` HEIGHT of a human, the engine's own camera height for one.
const HUMAN_HEIGHT: f32 = 2.0;
/// The engine's top-down camera looks this much under HEIGHT.
const TOP_DOWN_DROP: f32 = 0.5;
/// The engine never looks lower than this.
const LOWEST_FOCUS: f32 = 1.0;
/// A head lower than this is a broken rig, not a small creature.
const LOWEST_HEAD: f32 = 0.05;
/// An ooze has no head to speak of, and the camera is not to lie on the floor with it.
const RATIO_MIN: f32 = 0.25;
const RATIO_MAX: f32 = 10.0;
/// Deepest node a rig is walked to, and the most nodes looked at: a damaged model ends the walk.
const MAX_DEPTH: u32 = 64;
const MAX_NODES: u32 = 4096;

/// The height over the floor the engine points its camera at, for a creature of this `appearance.2da` HEIGHT.
#[inline]
pub fn engine_focus(height: f32, top_down: bool) -> f32 {
    max_f32(LOWEST_FOCUS, height - if top_down { TOP_DOWN_DROP } else { 0.0 })
}

/// The height offset to add to the engine's focus so that `off_y`, tuned on a human, frames a creature whose head stands
/// `head` metres up the same way.
///
/// `focus` is where the engine points now, `height` the creature's `appearance.2da` HEIGHT. A focus that is not the
/// engine's own for that height was set by the server: it stays, and only the offset is sized. A `head` nobody could
/// measure returns `off_y`.
pub fn fit_rise(off_y: f32, focus: f32, height: f32, top_down: bool, head: f32) -> f32 {
    if !(head.is_finite() && head >= LOWEST_HEAD && focus.is_finite()) {
        return off_y;
    }
    let ratio = clamp_f32(head / HUMAN_HEAD, RATIO_MIN, RATIO_MAX);
    if !height.is_finite() || abs_f32(focus - engine_focus(height, top_down)) > 1e-3 {
        return ratio * off_y;
    }
    ratio * (engine_focus(HUMAN_HEIGHT, top_down) + off_y) - focus
}

/// A node's name as a model file holds one, NUL after it.
pub type NodeName = [u8; 32];

/// The bytes before the first NUL.
pub fn text(s: &[u8]) -> &[u8] {
    &s[..s.iter().position(|&b| b == 0).unwrap_or(s.len())]
}

/// Is this one of the points spell effects hang from? They float over the body or in front of it.
fn is_effect_anchor(name: &[u8]) -> bool {
    name.eq_ignore_ascii_case(b"impact") || name.windows(7).any(|w| w.eq_ignore_ascii_case(b"conjure"))
}

/// Finds how high a body's head is from its nodes' heights, whatever its maker called them: the bone the body's
/// `appearance.2da` row names if the model has it, else the highest mesh, which is the head or on it in nearly every
/// model, else the highest node at all, for a body that is one skin over bare bones.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct HeadPick {
    pub named: f32,
    pub mesh: f32,
    pub node: f32,
}

impl HeadPick {
    /// Take in one node: is it a rigid mesh, and how high does it stand? `head` is the bone the row names.
    pub fn note(&mut self, name: &[u8], mesh: bool, z: f32, head: &[u8]) {
        if !z.is_finite() {
            return;
        }
        if self.named < LOWEST_HEAD && name.eq_ignore_ascii_case(head) {
            self.named = z;
        }
        if mesh {
            self.mesh = max_f32(self.mesh, z);
        }
        if !is_effect_anchor(name) {
            self.node = max_f32(self.node, z);
        }
    }

    /// The head's height, 0 when the body has none to speak of.
    pub fn height(&self) -> f32 {
        if self.named >= LOWEST_HEAD {
            self.named
        } else if self.mesh >= LOWEST_HEAD && self.mesh * 2.0 >= self.node {
            self.mesh
        } else if self.node >= LOWEST_HEAD {
            self.node
        } else {
            0.0
        }
    }
}

/// One node of a model's tree, or of an animation's.
pub trait RigNode: Copy {
    fn name(self) -> NodeName;
    /// A mesh its own node carries, not a skin that hangs on others.
    fn is_rigid_mesh(self) -> bool;
    fn child_count(self) -> usize;
    fn child(self, i: usize) -> Option<Self>;
    /// The node's place under its parent, if it states one: an animation leaves out what it does not move.
    fn position(self) -> Option<[f32; 3]>;
    /// Its turn, XYZW.
    fn rotation(self) -> Option<[f32; 4]>;
    /// What it scales the nodes under it by.
    fn scale(self) -> Option<f32>;
}

/// How high over its model's origin the head of the tree under `root` is, 0 when it has none, with the first keys of
/// `anim` on it. `anim` is the animation's own tree and the scale its positions play at; a node it does not name keeps
/// the model's rest pose.
pub fn head_height<N: RigNode>(root: N, anim: Option<(N, f32)>, head: &[u8]) -> f32 {
    let mut walk = Walk { head, pick: HeadPick::default(), left: MAX_NODES };
    walk.visit(root, anim, Frame { at: [0.0; 3], turn: [0.0, 0.0, 0.0, 1.0], scale: 1.0 }, MAX_DEPTH);
    walk.pick.height()
}

/// Where a node stands, and how it turns and scales what is under it.
#[derive(Clone, Copy)]
struct Frame {
    at: [f32; 3],
    turn: [f32; 4],
    scale: f32,
}

struct Walk<'a> {
    head: &'a [u8],
    pick: HeadPick,
    left: u32,
}

impl Walk<'_> {
    /// Note `node` and all under it; `up` is its parent's frame.
    fn visit<N: RigNode>(&mut self, node: N, anim: Option<(N, f32)>, up: Frame, depth: u32) {
        self.left -= 1;
        let keyed = anim.and_then(|(a, scale)| a.position().map(|p| p.map(|v| v * scale)));
        let p = keyed.or_else(|| node.position()).unwrap_or([0.0; 3]);
        let p = quat_transform(up.turn, p.map(|v| v * up.scale));
        let at = [up.at[0] + p[0], up.at[1] + p[1], up.at[2] + p[2]];
        self.pick.note(text(&node.name()), node.is_rigid_mesh(), at[2], self.head);
        if depth == 0 {
            return;
        }
        let turn = anim.and_then(|(a, _)| a.rotation()).or_else(|| node.rotation());
        let scale = anim.and_then(|(a, _)| a.scale()).or_else(|| node.scale());
        let own = Frame {
            at,
            turn: turn.map_or(up.turn, |q| quat_mul(up.turn, q)),
            scale: up.scale * scale.unwrap_or(1.0),
        };
        for i in 0..node.child_count() {
            if self.left == 0 {
                return;
            }
            let Some(kid) = node.child(i) else { continue };
            let name = kid.name();
            let kid_anim = anim.and_then(|(a, scale)| {
                (0..a.child_count())
                    .filter_map(|k| a.child(k))
                    .find(|k| text(&k.name()).eq_ignore_ascii_case(text(&name)))
                    .map(|k| (k, scale))
            });
            self.visit(kid, kid_anim, own, depth - 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f32, b: f32) -> bool {
        abs_f32(a - b) < 1e-3
    }

    #[test]
    fn a_human_keeps_the_offset_it_was_tuned_with() {
        for off in [-1.5, -0.25, 0.0, 0.75, 4.0] {
            assert!(near(fit_rise(off, 2.0, 2.0, false, HUMAN_HEAD), off));
            assert!(near(fit_rise(off, 1.5, 2.0, true, HUMAN_HEAD), off));
        }
    }

    #[test]
    fn the_camera_height_follows_the_head() {
        // Head heights measured in the game's own models, standing: dwarf male 1.280, half-orc male 1.908.
        // 0.35 m under a human's focus is 1.65 m, 0.952 of a human's 1.733 m head.
        for (height, head) in [(1.5, 1.280), (2.25, 1.908)] {
            let camera = height + fit_rise(-0.35, height, height, false, head);
            assert!(near(camera / head, 0.952), "{camera} for a head at {head}");
        }
        // A custom minotaur whose row leaves HEIGHT at 1: the engine looks at its hips.
        let camera = 1.0 + fit_rise(-0.35, 1.0, 1.0, false, 2.152);
        assert!(near(camera / 2.152, 0.952));
        // Top-down looks 0.5 m lower, on a human as on a dwarf.
        let camera = 1.0 + fit_rise(-0.35, 1.0, 1.5, true, 1.280);
        assert!(near(camera / 1.280, 1.15 / 1.733));
    }

    #[test]
    fn a_height_the_server_set_stays() {
        // SetCameraHeight(3) on a dwarf: the focus is the server's, the player's half metre is sized to the body.
        assert!(near(fit_rise(0.5, 3.0, 1.5, false, 1.280), 0.5 * 1.280 / 1.733));
        assert_eq!(fit_rise(0.0, 3.0, 1.5, false, 1.280), 0.0);
    }

    #[test]
    fn what_cannot_be_measured_leaves_the_offset_alone() {
        for head in [0.0, -1.0, 0.01, f32::NAN, f32::INFINITY] {
            assert_eq!(fit_rise(0.75, 1.5, 1.5, false, head), 0.75);
        }
        assert_eq!(fit_rise(0.75, f32::NAN, 1.5, false, 1.28), 0.75);
        assert!(fit_rise(10.0, 1.0, 1.0, false, 1e9).is_finite());
        assert!(fit_rise(10.0, 1.0, f32::NAN, false, 1.28).is_finite());
    }

    #[derive(Clone, Copy)]
    struct Fake<'a>(&'a [Row], usize);
    /// Name, parent, mesh, position, rotation.
    type Row = (&'static str, usize, bool, Option<[f32; 3]>, Option<[f32; 4]>);
    const TOP: usize = usize::MAX;

    fn name_of(s: &str) -> NodeName {
        core::array::from_fn(|i| s.as_bytes().get(i).copied().unwrap_or(0))
    }

    impl RigNode for Fake<'_> {
        fn name(self) -> NodeName {
            name_of(self.0[self.1].0)
        }
        fn is_rigid_mesh(self) -> bool {
            self.0[self.1].2
        }
        fn child_count(self) -> usize {
            self.0.iter().filter(|r| r.1 == self.1).count()
        }
        fn child(self, i: usize) -> Option<Self> {
            let at = (0..self.0.len()).filter(|&k| self.0[k].1 == self.1).nth(i)?;
            Some(Fake(self.0, at))
        }
        fn position(self) -> Option<[f32; 3]> {
            self.0[self.1].3
        }
        fn rotation(self) -> Option<[f32; 4]> {
            self.0[self.1].4
        }
        fn scale(self) -> Option<f32> {
            self.0[self.1].0.eq_ignore_ascii_case("half").then_some(0.5)
        }
    }

    const BODY: [Row; 6] = [
        ("pmx0", TOP, false, None, None),
        ("rootdummy", 0, false, Some([0.0, 0.0, 1.0]), None),
        ("lthigh_g", 1, true, Some([0.1, 0.0, -0.1]), None),
        ("torso_g", 1, true, Some([0.0, 0.0, 0.3]), None),
        ("Head_g", 3, true, Some([0.0, 0.1, 0.4]), None),
        ("headconjure", 4, false, Some([0.0, 0.0, 0.7]), None),
    ];

    #[test]
    fn the_head_is_found_up_the_rest_pose() {
        assert!(near(head_height(Fake(&BODY, 0), None, b"head_g"), 1.7));
    }

    #[test]
    fn a_body_whose_bones_have_other_names_is_measured_all_the_same() {
        // The row names a bone the model does not have: the highest mesh is the head.
        assert!(near(head_height(Fake(&BODY, 0), None, b"wolf_head"), 1.7));
        // One skin over bare bones: no mesh stands anywhere, the highest bone does. The effect point over it does not count.
        let mut skinned = BODY;
        for (row, name) in skinned.iter_mut().zip(["dragonborn", "Bip01", "Bip01 L Thigh", "Bip01 Spine", "Bip01 Neck", "headconjure"]) {
            row.0 = name;
            row.2 = false;
        }
        assert!(near(head_height(Fake(&skinned, 0), None, b"head_g"), 1.7));
        // A shadow mesh at the feet does not make such a body a small one.
        skinned[2].2 = true;
        skinned[2].3 = Some([0.0, 0.0, -0.8]);
        assert!(near(head_height(Fake(&skinned, 0), None, b"head_g"), 1.7));
    }

    #[test]
    fn a_node_scales_what_is_under_it() {
        // The hips keep their own metre; torso and head over them shrink.
        let mut body = BODY;
        body[1].0 = "half";
        assert!(near(head_height(Fake(&body, 0), None, b"head_g"), 1.0 + 0.5 * 0.7));
    }

    #[test]
    fn a_named_head_left_at_the_feet_is_not_the_head() {
        let rows: [Row; 3] =
            [("a", TOP, false, None, None), ("head_g", 0, false, None, None), ("skull", 0, true, Some([0.0, 0.0, 2.0]), None)];
        assert!(near(head_height(Fake(&rows, 0), None, b"head_g"), 2.0));
    }

    #[test]
    fn the_standing_animation_moves_what_it_names() {
        // The hips drop to 0.8 at half scale, the torso bends a quarter forward about x, the thigh is not keyed.
        let half = core::f32::consts::FRAC_1_SQRT_2;
        let pause: [Row; 3] = [
            ("pmx0", TOP, false, Some([0.0; 3]), None),
            ("ROOTDUMMY", 0, false, Some([0.0, 0.0, 1.6]), None),
            ("torso_g", 1, false, None, Some([-half, 0.0, 0.0, half])),
        ];
        let high = head_height(Fake(&BODY, 0), Some((Fake(&pause, 0), 0.5)), b"head_g");
        // 0.8 hips + 0.3 torso, then the head's 0.4 up lies forward and its 0.1 forward points down.
        assert!(near(high, 0.8 + 0.3 - 0.1), "{high}");
    }

    #[test]
    fn a_node_under_another_parent_is_not_the_same_node() {
        let pause: [Row; 2] = [("pmx0", TOP, false, None, None), ("head_g", 0, false, Some([0.0, 0.0, 9.0]), None)];
        assert!(near(head_height(Fake(&BODY, 0), Some((Fake(&pause, 0), 1.0)), b"head_g"), 1.7));
    }

    /// A tree with no end: every node has many children, each the same again.
    #[derive(Clone, Copy)]
    struct Loop;
    impl RigNode for Loop {
        fn name(self) -> NodeName {
            name_of("loop")
        }
        fn is_rigid_mesh(self) -> bool {
            false
        }
        fn child_count(self) -> usize {
            1_000_000
        }
        fn child(self, _: usize) -> Option<Self> {
            Some(Loop)
        }
        fn position(self) -> Option<[f32; 3]> {
            None
        }
        fn rotation(self) -> Option<[f32; 4]> {
            None
        }
        fn scale(self) -> Option<f32> {
            None
        }
    }

    #[test]
    fn a_damaged_tree_ends_the_walk() {
        assert_eq!(head_height(Loop, None, b"head_g"), 0.0);
    }

    #[test]
    fn a_height_that_is_no_number_is_no_height() {
        let bad: [Row; 2] = [("a", TOP, false, None, None), ("head_g", 0, true, Some([0.0, 0.0, f32::NAN]), None)];
        assert_eq!(head_height(Fake(&bad, 0), None, b"head_g"), 0.0);
    }
}
