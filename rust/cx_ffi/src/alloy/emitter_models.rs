//! C ABI of what models say of their emitters (`cx_core::alloy::db::emitter_models`), C# side `managed/Alloy/Db/EmitterModels.cs`.
//!
//! # Safety, for every call here
//! `t` is what [`cxrs_emitter_models_new`] answered and not given back. The game thread alone makes these calls.

use alloc::boxed::Box;

use cx_core::alloy::db::emitter_models::{Facts, Models, Node, View};

use crate::{laid_out, layout};

/// Every struct of this ABI, as `EmitterModels.Open` measures it.
const LAYOUT: [usize; 34] = layout! {
    Node { node flags mode kind order chunk looped trail pictured mist pad cone_cap blast_radius blast_length size_mid size_mid_y reach color_start rest }
    Facts { hash effect flies foot_dust has_lamp has_kin pad lamp kin }
    View { ids users rows }
};

/// `view` is where C# reads the rows for as long as they live. Null when C# lays one of the structs out in another way: `theirs` are its
/// numbers for [`LAYOUT`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_models_new(view: *mut View, theirs: *const i32, n: i32) -> *mut Models {
    // SAFETY: `view` has room for one and `theirs` has `n` numbers.
    unsafe {
        if !laid_out(theirs, n, &LAYOUT) {
            return core::ptr::null_mut();
        }
        let t = Box::new(Models::new());
        view.write(t.view());
        Box::into_raw(t)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_models_free(t: *mut Models) {
    if !t.is_null() {
        // SAFETY: see the module's.
        drop(unsafe { Box::from_raw(t) });
    }
}

/// A model of `nodes` nodes, `n` of which emit, says this. For `id` 0 it is a new one and has the id that is answered, 0 when there is no
/// room; else it is the one that has that id: see [`Models::intern`] and [`Models::state`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_models_state(t: *mut Models, id: u32, facts: *const Facts, nodes: i32, emitters: *const Node, n: i32) -> u32 {
    // SAFETY: see the module's; `facts` is one and `emitters` are `n`.
    let (t, facts, emitters) = unsafe {
        let n = usize::try_from(n).unwrap_or(0);
        (&mut *t, *facts, if n == 0 || emitters.is_null() { &[] } else { core::slice::from_raw_parts(emitters, n) })
    };
    let nodes = usize::try_from(nodes).unwrap_or(0);
    if id == 0 {
        return t.intern(facts, nodes, emitters);
    }
    t.state(id, facts, nodes, emitters);
    id
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr::{null, null_mut};

    #[test]
    fn the_calls_as_csharp_makes_them() {
        let ours = LAYOUT.map(|n| n as i32);
        let n = ours.len() as i32;
        let mut other = ours;
        other[20] += 4;
        let mut view = core::mem::MaybeUninit::<View>::uninit();
        // SAFETY: every pointer is to a local with room; the rows are freed once.
        unsafe {
            assert!(cxrs_emitter_models_new(view.as_mut_ptr(), other.as_ptr(), n).is_null());
            assert!(cxrs_emitter_models_new(view.as_mut_ptr(), ours.as_ptr(), n - 1).is_null());
            let t = cxrs_emitter_models_new(view.as_mut_ptr(), ours.as_ptr(), n);
            let view = view.assume_init();
            let (facts, nodes) = (Facts { hash: 5, ..Facts::default() }, [Node { node: 1, mode: 2, ..Node::default() }]);
            let id = cxrs_emitter_models_state(t, 0, &facts, 2, nodes.as_ptr(), 1);
            let row = view.ids.add((id & 0xf_ffff) as usize);
            *view.users.add((id & 0xf_ffff) as usize) += 1;
            assert_eq!((*row, (*t).emitter(id, 1).map(|n| n.mode)), (id, Some(2)));
            assert_eq!(cxrs_emitter_models_state(t, id, &facts, 2, null(), 1), id);
            assert!((*t).emitter(id, 1).is_none());
            assert_ne!(cxrs_emitter_models_state(t, 0, &facts, -1, null(), -1), 0);
            (*t).sweep();
            assert_eq!((*row, (*t).live()), (id, 1));
            cxrs_emitter_models_free(t);
            cxrs_emitter_models_free(null_mut());
        }
    }
}
