use super::*;
use alloc::{boxed::Box, vec, vec::Vec};
use core::mem::MaybeUninit;
use core::ptr::{null, null_mut};
use core::sync::atomic::Ordering::Relaxed;

use cx_core::alloy::db::draw_recipe::RETIRE_ORPHANED;
use cx_core::alloy::db::recipes::{DYNAMIC, MESHED, STAGE_BLENDS};

/// What a buffer holds where nothing was written.
const UNSAID: i32 = -77;
/// The registry's slots these tests name: none a texture has, as no other test takes so many.
const DIFFUSE: u32 = 40;
const MAP: u32 = 41;

fn laid() -> Vec<i32> {
    LAYOUT.iter().map(|&n| n as i32).collect()
}

/// A table as C# has one.
struct Open {
    t: *mut Recipes,
    v: SharedView,
}

impl Open {
    fn new() -> Self {
        let mut v = MaybeUninit::uninit();
        // SAFETY: room for the view, and as many numbers as are said.
        unsafe {
            let t = cxrs_recipes_new(v.as_mut_ptr(), laid().as_ptr(), LAYOUT.len() as i32);
            assert!(!t.is_null());
            Open { t, v: v.assume_init() }
        }
    }

    /// A plain recipe of node 1 of `model`, and a dynamic one.
    fn take(&self, model: u32, name: Option<&[u16]>, dynamic: bool) -> i32 {
        let (at, len) = name.map_or((null(), -1), |n| (n.as_ptr(), n.len() as i32));
        // SAFETY: a name as long as it says.
        unsafe { cxrs_recipes_take(self.t, model, 1, at, len, dynamic as i32) }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: made by `new`, given back once.
        unsafe { cxrs_recipes_free(self.t) }
    }
}

/// Memory of its own, so that one step past the name is a step past the memory.
fn text(s: &str) -> Box<[u16]> {
    s.encode_utf16().collect()
}

fn gone() -> Gone {
    Gone { row: UNSAID, range: UNSAID, textures: [0; TEXTURES] }
}

/// `call` with room for `n`: what it wrote, and how many it says there are.
fn listed(n: usize, call: impl Fn(*mut i32, i32) -> i32) -> (Vec<i32>, i32) {
    let mut out = vec![UNSAID; n].into_boxed_slice();
    let there = call(out.as_mut_ptr(), n as i32);
    assert_eq!(call(null_mut(), 0), there, "no room is no fault");
    (out.into_vec(), there)
}

#[test]
fn a_table_is_made_only_for_structs_laid_out_alike() {
    let mut v = MaybeUninit::uninit();
    // SAFETY: as many numbers as are said, and nothing is written where the answer is null.
    let mut new = |at: *const i32, n: usize| unsafe { cxrs_recipes_new(v.as_mut_ptr(), at, n as i32) };
    assert!(new(null(), LAYOUT.len()).is_null());
    for (k, by) in [(0, 8), (LAYOUT.len() / 2, 1), (LAYOUT.len() - 1, -4)] {
        let mut other = laid();
        other[k] += by;
        assert!(new(other.as_ptr(), other.len()).is_null(), "number {k}");
    }
    let short = laid()[..LAYOUT.len() - 1].to_vec().into_boxed_slice();
    assert!(new(short.as_ptr(), short.len()).is_null() && new(laid().as_ptr(), 0).is_null());
    // SAFETY: null is nobody's.
    unsafe { cxrs_recipes_free(null_mut()) };
}

#[test]
fn a_recipe_is_found_filled_and_listed() {
    let (o, wood, caps) = (Open::new(), text("wood_\u{e4}"), text("WOOD_\u{c4}"));
    // SAFETY: every name and list is as long as it says.
    unsafe {
        let (plain, over) = (o.take(3, None, false), o.take(3, Some(&wood), false));
        assert_eq!((plain, over), (0, 1));
        let find = |text: *const u16, len| cxrs_recipes_find(o.t, 3, 1, text, len);
        assert_eq!((find(caps.as_ptr(), 6), find(caps.as_ptr(), 5), find(null(), 0), find(null(), -1)), (over, -1, -1, plain));
        assert_eq!((cxrs_recipes_find_overridden(o.t, 3, 1), cxrs_recipes_find_overridden(o.t, 4, 1)), (over, -1));

        let mut terms = Terms { feat: 2, content: 9, row: 5, waits: 0b10, flags: 1, said: MESHED, refused: 1, ..Terms::default() };
        (terms.textures[0], terms.textures[1], terms.params[21]) = (DIFFUSE, MAP, 1.5);
        cxrs_recipes_fill(o.t, plain, &terms, caps.as_ptr(), 6, 0);
        (terms.refused, terms.waits) = (0, 0);
        cxrs_recipes_fill(o.t, over, &terms, wood.as_ptr(), 6, 0);
        for nobody in [-1, 2, i32::MIN, i32::MAX] {
            cxrs_recipes_fill(o.t, nobody, &terms, null(), 0, 0);
            cxrs_recipes_fill_like(o.t, nobody, plain, &terms);
            cxrs_recipes_fill_like(o.t, plain, nobody, &terms);
        }
        let head = &*o.v.head;
        assert_eq!((head.count.load(Relaxed), head.tex_waits.load(Relaxed), head.refused.load(Relaxed)), (2, 1, 1));
        assert_eq!(((*o.v.row.add(1)).load(Relaxed), (*o.v.content).load(Relaxed), (*o.v.textures.add(1))[1].load(Relaxed)), (5, 9, MAP));
        assert_eq!((*o.v.params)[21].load(Relaxed), 1.5f32.to_bits());

        let under = |n: usize| listed(n, |out, room| cxrs_recipes_under(o.t, wood.as_ptr(), 6, out, room));
        assert_eq!((under(1), under(3)), ((vec![over], 2), (vec![over, plain, UNSAID], 2)));
        assert_eq!(cxrs_recipes_under(o.t, null(), 0, null_mut(), 0), 0);
        let list = |which, at| listed(2, |out, room| cxrs_recipes_list(o.t, which, at, out, room));
        assert_eq!((list(0, 0), list(1, 0)), ((vec![1, UNSAID], 1), (vec![plain, UNSAID], 1)));
        assert_eq!((list(2, DIFFUSE as i32), list(2, -1), list(3, 0)), ((vec![over, plain], 2), (vec![UNSAID; 2], 0), (vec![UNSAID; 2], 0)));
        assert_eq!(list(2, i32::MAX).1, 0);

        let name = |at, of, n: usize| {
            let mut out = vec![0u16; n].into_boxed_slice();
            (cxrs_recipes_name(o.t, at, of, out.as_mut_ptr(), n as i32), out)
        };
        assert_eq!((name(plain, 1, 6), name(over, 1, 2), name(0, 0, 6)), ((6, wood.clone()), (6, text("wo")), (6, wood.clone())));
        assert_eq!([name(-1, 0, 1).0, name(9, 0, 1).0, name(i32::MAX, 1, 1).0], [-1, -1, 0]);
        assert_eq!(cxrs_recipes_name(o.t, 0, 0, null_mut(), 0), 6);

        // a proxy of `over`, which is held to nothing of its own but its textures
        let proxy = o.take(0, None, true);
        cxrs_recipes_fill_like(o.t, proxy, over, &Terms::default());
        assert_eq!((under(3), (*o.v.row.add(2)).load(Relaxed)), ((vec![proxy, over, plain], 3), -1));
        assert_eq!((cxrs_recipes_ask_with(o.t, proxy, wood.as_ptr(), 4), (*o.v.said.add(2)).load(Relaxed) & DYNAMIC), (1, DYNAMIC));
        assert_eq!((cxrs_recipes_ask_with(o.t, proxy, null(), -1), cxrs_recipes_ask_with(o.t, 3, null(), -1)), (1, 0));
    }
}

#[test]
fn what_a_recipe_waits_for_comes_to_it() {
    let o = Open::new();
    let [a, b, c] = [1, 2, 3].map(|model| o.take(model, None, false));
    // SAFETY: every list is as long as it says.
    unsafe {
        let at = Place { centre: [1.0, 2.0, 3.0], radius: 4.0, bounds: [0.0, 0.0, 0.0, 5.0, 6.0, 7.0] };
        for r in [a, b, c, -1, 3] {
            cxrs_recipes_place(o.t, r, &at, -1);
        }
        assert_eq!(((*o.v.radius).load(Relaxed), (*o.v.bounds.add(2))[5].load(Relaxed)), (4f32.to_bits(), 7f32.to_bits()));
        let waits = |n: usize| {
            let mut out = vec![9u32; n].into_boxed_slice();
            (cxrs_recipes_range_waits(o.t, out.as_mut_ptr(), n as i32), out.into_vec())
        };
        assert_eq!((waits(3), waits(1)), ((3, vec![0, 1, 2]), (0, vec![9])));
        [a, b].iter().for_each(|&r| cxrs_recipes_range(o.t, r, -1, 1));
        assert_eq!((waits(1).0, (*o.v.head).range_waits.load(Relaxed)), (1, 0));
        assert_eq!(cxrs_recipes_range_waits(o.t, null_mut(), 0), 0);
        for r in [b, -1, 3, i32::MAX] {
            cxrs_recipes_range(o.t, r, 6, 0);
            cxrs_recipes_row(o.t, r, 8);
        }
        assert_eq!(((*o.v.range.add(1)).load(Relaxed), (*o.v.feat_f.add(1))[2].load(Relaxed)), (6, 8f32.to_bits()));

        let mut terms = Terms { feat: 2, said: MESHED, refused: 1, ..Terms::default() };
        cxrs_recipes_fill(o.t, b, &terms, null(), 0, 0);
        assert_eq!(cxrs_recipes_refused_next(o.t), b);
        for (r, s) in [(b, 0), (b, 11), (b, -1), (b, 12), (-1, 0), (3, 0)] {
            cxrs_recipes_give(o.t, r, s, DIFFUSE, 1);
        }
        for r in [b, -1, 3] {
            cxrs_recipes_forget_refusal(o.t, r);
        }
        cxrs_recipes_refuse_for_check(o.t, b, 77);
        cxrs_recipes_refuse_for_check(o.t, 3, 1);
        assert_eq!((cxrs_recipes_refused_next(o.t), (*o.v.textures.add(1))[11].load(Relaxed)), (-1, DIFFUSE));
        assert_eq!((cxrs_recipes_textures_landed(o.t), cxrs_recipes_textures_landed(o.t)), (2, 0), "the registry has no such texture on its way");

        // a material lands, and then the diffuse
        let late = Late { content: 7, said: 0, faces: 2, pad: 0 };
        let look = |r, late: *const Late| cxrs_recipes_look(o.t, r, late, 0, 1);
        look(b, null());
        cxrs_recipes_moved_none(o.t);
        assert_eq!([look(b, null()), look(-1, &late), look(3, &late)], [0; 3]);
        look(b, &late);
        assert_eq!(((*o.v.content.add(1)).load(Relaxed), (*o.v.faces.add(1)).load(Relaxed)), (7, 2));
        cxrs_recipes_moved_none(o.t);
        for r in [b, -1, 3] {
            cxrs_recipes_put_for_check(o.t, r, 0, 5, 6);
        }
        assert_eq!((*o.v.feat_f.add(1)).each_ref().map(|f| f.load(Relaxed))[..3], [5f32.to_bits(), 0, 6f32.to_bits()]);
        let slots = [-1, 3, i32::MIN, DIFFUSE as i32, i32::MAX].to_vec().into_boxed_slice();
        assert_eq!((cxrs_recipes_landed(o.t, null(), 0, 0), cxrs_recipes_landed(o.t, slots.as_ptr(), 3, 0)), (0, 0));
        assert_eq!(cxrs_recipes_landed(o.t, slots.as_ptr(), 5, 0), 1, "the flags put for the check are looked at again");
        assert_eq!(((*o.v.head).moved_named.load(Relaxed), (*o.v.head).moved[0].load(Relaxed)), (1, b));

        // its stage blends and it is lit: its content pair is wanted blended
        let mut feat = UNSAID;
        while cxrs_recipes_want(o.t, &mut feat) != 0 {}
        assert_eq!(cxrs_recipes_want(o.t, null_mut()), 0, "nothing is written for none");
        (terms.said, terms.refused) = (MESHED | STAGE_BLENDS, 0);
        cxrs_recipes_fill(o.t, c, &terms, null(), 0, 0);
        feat = UNSAID;
        assert_eq!((cxrs_recipes_want(o.t, &mut feat), feat), (1, 2));
    }
}

#[test]
fn a_recipe_goes_once_and_says_what_it_held() {
    let o = Open::new();
    let (plain, own) = (o.take(3, None, false), o.take(3, Some(&text("x")), true));
    // SAFETY: a null `gone` stands only where nothing is to be written.
    unsafe {
        let mut terms = Terms { row: 5, ..Terms::default() };
        terms.textures[11] = MAP;
        for r in [plain, own] {
            cxrs_recipes_fill(o.t, r, &terms, null(), 0, 0);
            cxrs_recipes_range(o.t, r, 4 + r, 0);
        }
        let generation = (*o.v.slot_gen.add(own as usize)).load(Relaxed);
        assert_eq!([cxrs_recipes_of_model(o.t, 3, -5), cxrs_recipes_of_model(o.t, 3, 1), cxrs_recipes_of_model(o.t, 3, 2)], [plain, own, -1]);
        assert_eq!([cxrs_recipes_of_model(o.t, 0, 0), cxrs_recipes_of_model(o.t, 3, i32::MAX)], [-1; 2]);

        for nobody in [-1, 2, i32::MIN, i32::MAX] {
            assert_eq!(cxrs_recipes_retire(o.t, nobody, null_mut()), RETIRE_NOT_HELD as i32);
            assert_eq!((cxrs_recipes_strip(o.t, nobody, null_mut()), cxrs_recipes_let_go(o.t, nobody, null_mut())), (0, 0));
            assert!(cxrs_recipes_retire_dynamic(o.t, nobody, generation, null_mut()) != RETIRE_NOW as i32);
            assert_eq!(cxrs_recipes_users(o.t, nobody), 0);
        }
        assert_eq!(cxrs_recipes_let_go(o.t, plain, null_mut()), 0, "it is held");
        assert_eq!(cxrs_recipes_retire_dynamic(o.t, own, generation.wrapping_add(1), null_mut()), 0, "another hand-out's");

        let mut had = gone();
        assert_eq!((cxrs_recipes_strip(o.t, plain, &mut had), had.row, had.range, had.textures[11]), (1, 5, 4, MAP));

        assert_eq!((cxrs_recipes_assign(o.t, -1, own), cxrs_recipes_users(o.t, own)), (-1, 1));
        assert_eq!(cxrs_recipes_retire_dynamic(o.t, own, generation, null_mut()), RETIRE_ORPHANED as i32);
        assert_eq!(listed(1, |out, n| cxrs_recipes_list(o.t, 3, 0, out, n)), (vec![own], 1));
        assert_eq!(cxrs_recipes_assign(o.t, own, plain), own);
        had = gone();
        assert_eq!((cxrs_recipes_let_go(o.t, own, &mut had), had.row, had.range, had.textures[11]), (1, 5, 5, MAP));
        assert_eq!(cxrs_recipes_assign(o.t, plain, -1), -1);
        assert_eq!((cxrs_recipes_retire(o.t, plain, &mut had), had.textures), (RETIRE_NOW as i32, [0; TEXTURES]));

        cxrs_recipes_cap(o.t, 1);
        assert_eq!((o.take(4, None, false), o.take(5, None, false)), (2, -1), "two slots rest and the cap is one");
        cxrs_recipes_cap(o.t, -1);
        (0..2).for_each(|_| cxrs_recipes_pump(o.t));
        assert!(o.take(5, None, false) < 2);
        cxrs_recipes_reset_counts(o.t);
        assert_eq!((*o.v.head).spilled.load(Relaxed), 0);
    }
}

#[test]
fn a_table_put_aside_comes_back_through_the_c_calls() {
    let o = Open::new();
    let r = o.take(3, None, false);
    // SAFETY: what is set aside comes back once.
    unsafe {
        let had = cxrs_recipes_set_aside(o.t, null_mut());
        assert_eq!((cxrs_recipes_find(o.t, 3, 1, null(), -1), (*o.v.held).load(Relaxed)), (-1, 0));
        assert!(cxrs_recipes_set_aside(o.t, had).is_null());
        assert_eq!((cxrs_recipes_find(o.t, 3, 1, null(), -1), (*o.v.held).load(Relaxed)), (r, 1));
    }
}

#[test]
#[cfg_attr(miri, ignore = "the scene's columns are of the real size: minutes before the first line")]
fn an_audit_reads_the_seats_it_is_given() {
    use super::super::content_table::{cxrs_content_free, tests::table};
    let (o, rows) = (Open::new(), table());
    let r = o.take(3, None, true);
    let (part, recipe) = (vec![-1, -1, -1].into_boxed_slice(), vec![r, r + 1, -1].into_boxed_slice());
    let feat = vec![0f32; 12].into_boxed_slice();
    // SAFETY: the columns are as long as `count` says, and no other test of the process asks for an audit.
    unsafe {
        let seats = Seats { part: part.as_ptr(), recipe: recipe.as_ptr(), feat: feat.as_ptr(), count: part.len() };
        let begun = cxrs_recipes_audit(o.t, rows, &seats);
        while cxrs_recipes_audit(o.t, rows, &seats) == begun {}
        let (mut name, mut len, mut kinds) = (null(), 0, 0);
        while cxrs_recipes_audited(kinds, &mut name, &mut len) >= 0 {
            assert!(!core::str::from_utf8(core::slice::from_raw_parts(name, len as usize)).unwrap().is_empty());
            kinds += 1;
        }
        assert_eq!(kinds, 9);
        assert_eq!((cxrs_recipes_audited(-1, null_mut(), null_mut()), cxrs_recipes_audited(9, null_mut(), null_mut())), (-1, -1));
        assert_eq!(cxrs_recipes_audited(3, &mut name, &mut len), 1, "the private recipe no part draws");
        cxrs_content_free(rows);
    }
}
