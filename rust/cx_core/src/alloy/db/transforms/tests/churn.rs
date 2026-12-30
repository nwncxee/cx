//! Long sessions of anything, against a model that works out from nothing where everybody has to be.

use super::*;

struct Dice(u32);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as usize % n
    }
}

/// What is known without looking at the step: where whoever is carried by nobody was put, and what is on whom is in the columns.
struct Model<'a> {
    s: &'a Stage,
}

impl Model<'_> {
    fn carrier(&self, i: usize) -> Option<usize> {
        let w = &self.s.w;
        w.lives(w.obj_attach_to(i)).then(|| w.obj_attach_part(i) as usize)
    }

    fn pose(&self, i: usize) -> (V3, Quat) {
        let w = &self.s.w;
        let Some(p) = self.carrier(i) else { return (w.obj_pos(i), w.obj_rot(i)) };
        let m = self.part(p);
        (place_of(&m), if w.obj_attach_mode(i) == 3 { w.obj_rot(i) } else { turn_of(&m) })
    }

    fn above(&self, i: usize) -> f32 {
        let w = &self.s.w;
        if w.obj_seam_flags(i) & PIECE != 0 {
            return self.carrier(i).map_or(1.0, |p| scale_of(&self.part(p)));
        }
        let (mut s, mut up) = (1.0, w.obj_attach_to(i));
        for _ in 0..super::super::attach::MAX_SCALED {
            if !w.lives(up) {
                break;
            }
            s *= self.s.x.rows[index(up)].vis_scale * self.s.visual.get(&up).map_or(1.0, |v| v.1);
            up = w.obj_attach_to(index(up));
        }
        s
    }

    fn world(&self, i: usize) -> Mat {
        let w = &self.s.w;
        let (p, q) = self.pose(i);
        let (by, grows, _) = self.s.visual.get(&w.objects().id_at(i)).copied().unwrap_or(([0.0; 3], 1.0, false));
        build(w.obj_scale(i) * grows * self.above(i), q, add(p, by))
    }

    fn part(&self, p: usize) -> Mat {
        let w = &self.s.w;
        let up = w.part_parent(p);
        let up = if up < 0 { self.world(index(w.part_obj(p))) } else { self.part(up as usize) };
        times(&build(w.part_scale(p), w.part_rot(p), w.part_pos(p)), &up)
    }
}

fn same(a: &Mat, b: &Mat) -> bool {
    a.iter().zip(b).all(|(x, y)| abs(x - y) <= 2e-3 * (1.0 + abs(*y)))
}

/// Everybody is where the model says, and the lists of the carried are what the columns say.
fn hold(s: &mut Stage, of: &[u32], when: usize) {
    let m = Model { s };
    for &id in of {
        let i = index(id);
        assert!(same(&s.w.obj_world(i), &m.world(i)), "object {i} at {when}: {:?} for {:?}", s.w.obj_world(i), m.world(i));
        let [x, y, z, r] = s.w.obj_sphere(i);
        assert!(apart([x, y, z], place_of(&s.w.obj_world(i))) < 1e-6 && abs(r - scale_of(&s.w.obj_world(i))) < 1e-3);
        for p in s.w.parts_of(i) {
            assert!(same(&s.w.part_world(p), &m.part(p)), "part {p} of {i} at {when}: {:?} for {:?}", s.w.part_world(p), m.part(p));
        }
    }
    let mut hung = 0;
    for &id in of {
        let all = s.carries(id);
        hung += all.len();
        for c in all {
            assert_eq!(s.x.rows[c].kid_of as usize, index(id), "at {when}");
            // who left since is off the list only when it is looked at again, and then nobody follows it
            assert!(s.w.objects().live_at(c), "a rider that is gone at {when}");
        }
        assert_eq!(s.row(id).marks & mark::WAITS, 0);
        assert_eq!(s.row(id).flags & (flag::MOVED | flag::CHILDREN_DUE), 0, "nobody owes anything at {when}");
    }
    assert_eq!(hung, of.iter().filter(|&&id| s.x.rows[index(id)].kid_of != 0).count());
}

/// Whether `a` hangs on `b`, however far down.
fn hangs(s: &Stage, mut a: u32, b: u32) -> bool {
    while a != b {
        a = s.w.obj_attach_to(index(a));
        if !s.w.lives(a) {
            return false;
        }
    }
    true
}

fn session(seed: u32, frames: usize) {
    let mut s = Stage::new(40, 200);
    let mut d = Dice(seed);
    let mut of: Vec<u32> = vec![];
    for frame in 0..frames {
        for _ in 0..1 + d.roll(4) {
            if of.len() < 4 || of.len() < 28 && d.roll(4) == 0 {
                let id = s.make([d.roll(40) as f32, d.roll(40) as f32, 0.0], 1 + d.roll(4), d.roll(2) == 0);
                if d.roll(5) == 0 {
                    s.set(s.w.obj_flags, index(id), STATIC);
                }
                of.push(id);
                continue;
            }
            let (a, b) = (of[d.roll(of.len())], of[d.roll(of.len())]);
            let i = index(a);
            // whoever sits still is not told that one above it hangs elsewhere now
            s.x.head.scales += 1;
            match d.roll(12) {
                0 | 1 => s.goes(a, [d.roll(40) as f32, d.roll(40) as f32, d.roll(4) as f32]),
                2 => {
                    s.set(s.w.obj_rot, i, [UNTURNED, QUARTER][d.roll(2)]);
                    s.w.mark_object(i, XFORM);
                }
                3 | 4 if !hangs(&s, b, a) => {
                    let k = d.roll(s.w.parts_of(index(b)).len());
                    s.rides(a, b, k, [0, 0, 3][d.roll(3)]);
                    s.set(s.w.obj_seam_flags, i, if d.roll(3) == 0 { PIECE } else { 0 });
                    s.moved(a, XFORM);
                }
                5 => {
                    s.leaves(a);
                    s.set(s.w.obj_seam_flags, i, 0);
                    s.moved(a, XFORM);
                }
                6 => {
                    s.settle();
                    // who rode it stays where it was, for the game takes it off
                    for &c in &of {
                        if s.w.obj_attach_to(index(c)) == a {
                            s.leaves(c);
                            s.set(s.w.obj_seam_flags, index(c), 0);
                            s.moved(c, XFORM);
                        }
                    }
                    s.drop(a);
                    of.retain(|&x| x != a);
                }
                7 => {
                    let p = s.part(a, d.roll(s.w.parts_of(i).len()));
                    s.set(s.w.part_pos, p, [d.roll(3) as f32, 0.0, d.roll(3) as f32]);
                    s.w.mark_part(p, ANIM);
                }
                8 => {
                    s.x.rows[i].vis_scale = 0.5 + d.roll(4) as f32 * 0.5;
                    s.x.head.scales += 1;
                    s.moved(a, XFORM);
                }
                9 => {
                    s.visual.insert(a, ([0.0, d.roll(3) as f32, 0.0], 1.0 + d.roll(2) as f32, false));
                    s.x.rows[i].marks |= mark::ADJUSTED;
                    s.moved(a, XFORM);
                }
                10 => {
                    s.one(a, how::ALONE);
                    s.one(a, how::CARRIED);
                }
                _ => {
                    // whoever is asked for is where it has to be now, whatever else is still to be done
                    s.settle();
                    s.goes(a, [d.roll(40) as f32, 1.0, 0.0]);
                    s.one(b, 0);
                    let m = Model { s: &s };
                    if !hangs(&s, b, a) || !s.w.lives(s.w.obj_attach_to(i)) {
                        assert!(same(&s.w.obj_world(index(b)), &m.world(index(b))), "{b} asked for at {frame}");
                    }
                }
            }
            if d.roll(6) == 0 {
                s.pending();
            }
        }
        // a piece is not another for what became of the scales above it, and so does not look who rides on it
        for &c in &of {
            let up = s.w.obj_attach_to(index(c));
            if s.w.lives(up) && s.w.obj_seam_flags(index(up)) & PIECE != 0 {
                s.moved(c, XFORM);
            }
        }
        s.settle();
        hold(&mut s, &of, frame);
        let n = s.x.head.total;
        s.settle();
        assert_eq!(s.x.head.total, n, "a second settling finds nothing");
        if d.roll(8) != 0 {
            s.taken();
        }
    }
    for id in of {
        s.drop(id);
    }
    s.settle();
    for i in 0..s.w.object_count {
        let r = s.x.rows[i];
        assert_eq!((r.kid_head, r.kid_next, r.kid_of, r.flags & flag::MOVED), (0, 0, 0, 0), "row {i} holds on to somebody");
    }
    assert_eq!((s.w.objects().head().live, s.w.parts().head().live, s.x.head.lod_n), (0, 0, 0));
    assert!(s.x.events.capacity() < 4096);
}

#[test]
fn everybody_is_where_the_model_says() {
    let (seeds, frames) = if cfg!(miri) { (1_u32, 14) } else { (40, 400) };
    for seed in 1..=seeds {
        session(seed.wrapping_mul(0x9E37_79B9) | 1, frames);
    }
}
