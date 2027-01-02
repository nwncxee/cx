//! Meshes that change their form.

use super::*;

/// As `Dirty.Material`.
const MATERIAL: u32 = 1 << 1;
const REST: [V3; 3] = [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];

fn mesh() -> Node {
    Node { turn: [0.0, 0.0, 0.0, 1.0], places: REST.to_vec(), uv: vec![[0.5, 0.25]], ..Node::default() }
}

/// Shapes a second apart, each of which has every vertex at its number.
fn shapes(places: &[f32], uv: &[f32]) -> Shapes {
    Shapes { node: 0, places: places.iter().map(|&k| vec![[k; 3]; 3].into()).collect(), uv: uv.iter().map(|&k| vec![[k; 2]; 3].into()).collect(), period: 1.0 }
}

impl Town {
    fn morphs(&mut self, p: usize, to: &Shapes, t: f32, much: f32) -> bool {
        let w = self.w();
        loop {
            match self.air.cloths.morph(&w, p, to, t, much) {
                Ok(moved) => return moved,
                Err(need) => self.air.state(need.model),
            }
        }
    }

    fn form(&self, p: usize) -> Option<&Form> {
        self.air.cloths.part(p)?.form.as_ref()
    }
}

fn sent(p: usize) -> Option<(Vec<V3>, Vec<[f32; 2]>)> {
    SENT.with_borrow(|s| s.get(&(1000 + p as i32)).cloned())
}

#[test]
fn a_mesh_goes_from_one_shape_to_the_next() {
    let mut t = Town::new(4, 8);
    let id = t.hang([0.0; 3], vec![mesh()]);
    let (p, two) = (t.x.part(id, 1), shapes(&[2.0, 4.0], &[]));
    assert!(t.morphs(p, &two, 0.5, 1.0));
    assert_eq!(sent(p), None, "there is no place to send it to yet");
    let said = t.gives_ranges();
    assert_eq!((said.len(), said[0].what, said[0].part), (1, said::TAKE, p as i32));
    assert_eq!(sent(p).unwrap(), (vec![[3.0; 3]; 3], vec![]), "and then it is sent what it has become");
    assert!(!t.morphs(p, &two, 0.5, 1.0), "it has that shape");
    assert!(t.morphs(p, &two, 0.0, 0.5));
    assert_eq!(sent(p).unwrap().0, [[2.5; 3]; 3], "half of what it is, and half of the first shape");
    assert!(t.gives_ranges().is_empty());
    assert_eq!((t.view().morphs, t.view().uv_morphs), (2, 0));
}

#[test]
fn a_mesh_without_shapes_may_move_on_its_picture() {
    let mut t = Town::new(4, 8);
    let id = t.hang([0.0; 3], vec![mesh()]);
    let p = t.x.part(id, 1);
    assert!(t.morphs(p, &shapes(&[], &[1.0]), 0.0, 0.5));
    t.gives_ranges();
    assert_eq!(sent(p).unwrap(), (REST.to_vec(), vec![[0.75, 0.625], [0.5, 0.5], [0.5, 0.5]]), "a vertex the mesh has no place for begins at nought");
    assert_eq!((t.view().morphs, t.view().uv_morphs), (1, 1));
    assert!(!t.morphs(p, &shapes(&[], &[]), 0.0, 1.0), "nor has it any");
}

/// Shapes whose numbers are more or fewer than the mesh has vertices move as many as there are.
#[test]
fn shapes_of_another_size_move_what_they_reach() {
    let mut t = Town::new(4, 8);
    let id = t.hang([0.0; 3], vec![mesh()]);
    let p = t.x.part(id, 1);
    let odd = Shapes { node: 0, places: [vec![[9.0; 3]; 2].into(), vec![[9.0; 3]; 7].into()].into(), uv: [].into(), period: 1.0 };
    assert!(t.morphs(p, &odd, 0.5, 1.0));
    assert_eq!(super::facts::places(&t.form(p).unwrap().now), [[9.0; 3], [9.0; 3], REST[2]]);
    for at in [f32::NAN, f32::INFINITY, -1.0e30, 1.0e30] {
        t.morphs(p, &odd, at, 1.0);
        assert_eq!(t.form(p).unwrap().now.len(), 3);
    }
}

/// What C# got for somebody who let go of it meanwhile goes back.
#[test]
fn a_place_that_comes_too_late_is_given_back() {
    let mut t = Town::new(4, 8);
    let id = t.hang([0.0; 3], vec![mesh()]);
    let (p, one) = (t.x.part(id, 1), shapes(&[2.0], &[]));
    let got = Got { range: 7, recipe: 3, recipe_gen: 1 };
    t.morphs(p, &one, 0.0, 1.0);
    let old = t.form(p).unwrap().n;
    assert_ne!(t.p.marks(p) & crate::alloy::db::cloths::forms::DEFORM, 0);
    let w = t.w();
    t.air.cloths.gone(&w, t.x.part(id, 0), 2);
    assert!(t.form(p).is_none());
    assert_eq!(t.gives_late(p), 1, "it is told of nothing that went before anybody heard of it");
    assert!(!t.air.cloths.ranged(p, old, got));
    t.morphs(p, &one, 0.0, 1.0);
    assert!(!t.air.cloths.ranged(p, old, got), "nor does the next one there have it");
    let new = t.form(p).unwrap().n;
    assert!(t.air.cloths.ranged(p, new, got));
    assert!(!t.air.cloths.ranged(p, new, got), "and it has one only once");
    t.air.cloths.heard();
    t.air.recipe[p] = 3;
    t.p.settle();
    let w = t.w();
    t.air.cloths.recycled(&w, p);
    assert_eq!(t.p.marks(p) & MATERIAL, MATERIAL, "the recipe it is drawn with is another's next");
    let said = t.air.cloths.work.said.clone();
    assert_eq!(said, [Said { what: said::DROP, part: p as i32, form: new, lives: 1, got }]);
}

impl Town {
    /// How many of part `p` C# is told of.
    fn gives_late(&mut self, p: usize) -> usize {
        let n = self.air.cloths.work.said.iter().filter(|s| s.part == p as i32).count();
        self.air.cloths.heard();
        n
    }
}

/// More than a list begins with, and all of them go back.
#[test]
fn three_hundred_and_twenty_have_forms_and_lose_them() {
    const WANT: usize = if cfg!(miri) { 40 } else { 256 + 64 };
    let mut t = Town::new(WANT + 8, 2 * WANT + 16);
    let one = shapes(&[2.0], &[]);
    let ids: Vec<u32> = (0..WANT).map(|_| t.hang([0.0; 3], vec![mesh()])).collect();
    for &id in &ids {
        let p = t.x.part(id, 1);
        assert!(t.morphs(p, &one, 0.0, 1.0));
    }
    assert_eq!((t.air.cloths.work.forms.len(), t.gives_ranges().len()), (WANT, WANT));
    for (k, &id) in ids.iter().enumerate() {
        // (one from the front and one from the back)
        let id = if k % 2 == 0 { id } else { ids[WANT - k] };
        let w = t.w();
        t.air.cloths.gone(&w, t.x.part(id, 0), 2);
        t.s.audit_all(&w);
        assert_eq!(t.audited(), []);
    }
    for &id in &ids {
        let w = t.w();
        t.air.cloths.gone(&w, t.x.part(id, 0), 2);
    }
    assert_eq!(t.air.cloths.work.forms.len(), 0);
    assert_eq!(t.air.cloths.work.said.iter().filter(|s| s.what == said::DROP).count(), WANT, "each gives its place back once");
}

/// Whose mesh has another number of vertices gives up what it had, and takes a place that is as large.
#[test]
fn another_mesh_is_another_form() {
    let mut t = Town::new(4, 8);
    let id = t.hang([0.0; 3], vec![mesh()]);
    let p = t.x.part(id, 1);
    let takes = |t: &mut Town, n: usize| {
        let w = t.w();
        t.air.cloths.work.with(p, |work, h| work.take_form(&w, p, h, &vec![[0.0; 3]; n], true))
    };
    assert!(takes(&mut t, 3));
    t.air.hears();
    assert!(takes(&mut t, 3) && t.air.cloths.work.said.is_empty());
    assert!(takes(&mut t, 5));
    assert_eq!(t.air.cloths.work.said.iter().map(|s| s.what).collect::<Vec<_>>(), [said::DROP, said::TAKE]);
    assert_eq!(t.form(p).unwrap().now.len(), 5);
    let w = t.w();
    assert!(!t.air.cloths.work.with(p, |work, h| work.take_form(&w, p, h, &[], true)));
}
