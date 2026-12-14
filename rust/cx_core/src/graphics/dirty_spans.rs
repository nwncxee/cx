#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

pub const CAP: usize = 32;

/// Half-open dirty element spans `[from, to)` pending upload to a device buffer.
/// Merges into the first overlapping/touching span, or extends the nearest
/// span past `CAP` so distant unchanged regions need no upload.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirtySpans {
    pub from: [i32; CAP],
    pub to: [i32; CAP],
    pub n: u32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExDirtySpans(DirtySpans);

    pub spec const SPEC_CAP: int = 32;

    impl DirtySpans {
        pub open spec fn wf(&self) -> bool {
            &&& (self.n as int) <= SPEC_CAP
            &&& forall|i: int| 0 <= i < (self.n as int) ==> self.from[i] < self.to[i]
        }

        pub open spec fn covers(&self, x: int) -> bool {
            exists|i: int| 0 <= i < (self.n as int) && self.from[i] <= x && x < self.to[i]
        }
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl Default for DirtySpans {
    fn default() -> Self {
        Self::new()
    }
}

impl DirtySpans {
    pub fn new() -> DirtySpans {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::ensures(|r: DirtySpans|
                r.wf() && r.n == 0 && forall|x: int| !r.covers(x)
            );
        });
        DirtySpans {
            from: [0; CAP],
            to: [0; CAP],
            n: 0,
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            forall|x: int| old(self).covers(x) ==> final(self).covers(x),
            from < to ==> forall|x: int| from <= x && x < to ==> final(self).covers(x),
    ))]
    pub fn add(&mut self, from: i32, to: i32) {
        if to <= from {
            return;
        }
        let n = self.n as usize;
        let mut i: usize = 0;
        while i < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= n,
                    n == self.n as usize,
                    self.wf(),
                    from < to,
                    *self == *old(self),
                ]);
                verus_builtin::decreases(n - i);
            });
            if from <= self.to[i] && to >= self.from[i] {
                if from < self.from[i] {
                    self.from[i] = from;
                }
                if to > self.to[i] {
                    self.to[i] = to;
                }
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert forall|x: int| old(self).covers(x) implies self.covers(x) by {
                        let j = choose|j: int|
                            0 <= j < (old(self).n as int)
                                && old(self).from[j] <= x
                                && x < old(self).to[j];
                        assert(self.from[j] <= x && x < self.to[j]);
                    }
                    assert forall|x: int| from <= x && x < to implies self.covers(x) by {
                        assert(self.from[i as int] <= x && x < self.to[i as int]);
                    }
                }
                return;
            }
            i += 1;
        }

        if n < 32 {
            self.from[n] = from;
            self.to[n] = to;
            self.n = (n + 1) as u32;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|x: int| old(self).covers(x) implies self.covers(x) by {
                    let j = choose|j: int|
                        0 <= j < (old(self).n as int)
                            && old(self).from[j] <= x
                            && x < old(self).to[j];
                    assert(0 <= j < (self.n as int) && self.from[j] <= x && x < self.to[j]);
                }
                assert forall|x: int| from <= x && x < to implies self.covers(x) by {
                    assert(self.from[n as int] <= x && x < self.to[n as int]);
                }
            }
            return;
        }

        // At capacity, extend the closest existing span. Retain the other gaps: they
        // can cover most of a large vertex buffer even when very little has changed.
        let mut nearest: usize = 0;
        let mut gap = i64::MAX;
        let mut k: usize = 0;
        while k < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    k <= n,
                    nearest < n,
                    n == self.n as usize,
                    self.wf(),
                    from < to,
                    *self == *old(self),
                ]);
                verus_builtin::decreases(n - k);
            });
            // Widen before subtracting. A valid interval can start at i32::MIN.
            let distance = if self.to[k] < from {
                from as i64 - self.to[k] as i64
            } else {
                self.from[k] as i64 - to as i64
            };
            if distance < gap {
                nearest = k;
                gap = distance;
            }
            k += 1;
        }
        if from < self.from[nearest] {
            self.from[nearest] = from;
        }
        if to > self.to[nearest] {
            self.to[nearest] = to;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|x: int| old(self).covers(x) implies self.covers(x) by {
                let j = choose|j: int|
                    0 <= j < (old(self).n as int)
                        && old(self).from[j] <= x
                        && x < old(self).to[j];
                assert(self.from[j] <= x && x < self.to[j]);
            }
            assert forall|x: int| from <= x && x < to implies self.covers(x) by {
                assert(self.from[nearest as int] <= x && x < self.to[nearest as int]);
            }
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).wf(),
            high > 0 ==> final(self).n == 1 && final(self).from[0] == 0 && final(self).to[0] == high,
            high <= 0 ==> final(self).n == 0,
            forall|x: int| final(self).covers(x) <==> (0 <= x && x < high),
    ))]
    pub fn all(&mut self, high: i32) {
        self.n = 0;
        if high > 0 {
            self.from[0] = 0;
            self.to[0] = high;
            self.n = 1;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|x: int| 0 <= x && x < high implies self.covers(x) by {
                    assert(self.from[0] <= x && x < self.to[0]);
                }
            }
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).wf(),
            final(self).n == 0,
            forall|x: int| !final(self).covers(x),
    ))]
    pub fn clear(&mut self) {
        self.n = 0;
    }

    /// Compact a refused span from `src` down to `dst` (`dst <= src < self.n`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            old(self).wf(),
            (dst as int) <= (src as int),
            (src as int) < (old(self).n as int),
        ensures
            final(self).wf(),
            final(self).n == old(self).n,
            final(self).from[dst as int] == old(self).from[src as int],
            final(self).to[dst as int] == old(self).to[src as int],
            forall|i: int| 0 <= i < (final(self).n as int) && i != (dst as int) ==>
                final(self).from[i] == old(self).from[i] && final(self).to[i] == old(self).to[i],
    ))]
    pub fn keep(&mut self, dst: usize, src: usize) {
        self.from[dst] = self.from[src];
        self.to[dst] = self.to[src];
    }

    /// Finish a pump walk: only the first `kept` spans remain dirty.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            old(self).wf(),
            (kept as int) <= (old(self).n as int),
        ensures
            final(self).wf(),
            final(self).n == kept,
            forall|i: int| 0 <= i < (kept as int) ==>
                final(self).from[i] == old(self).from[i] && final(self).to[i] == old(self).to[i],
    ))]
    pub fn cut(&mut self, kept: u32) {
        self.n = kept;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_touching_and_preserves_distant_gaps_past_cap() {
        let mut s = DirtySpans::new();
        s.add(10, 20);
        s.add(20, 30);
        assert_eq!(s.n, 1);
        assert_eq!((s.from[0], s.to[0]), (10, 30));

        s.clear();
        for i in 0..(CAP as i32) {
            s.add(i * 10, i * 10 + 5);
        }
        assert_eq!(s.n, CAP as u32);
        s.add(1000, 1005);
        assert_eq!(s.n, CAP as u32);
        assert_eq!((s.from[31], s.to[31]), (310, 1005));
        s.add(18, 19);
        assert_eq!((s.from[2], s.to[2]), (18, 25));
        s.add(i32::MIN, i32::MIN + 1);
        s.add(i32::MAX - 1, i32::MAX);
        assert_eq!(s.from[0], i32::MIN);
        assert_eq!(s.to[31], i32::MAX);
    }

    #[test]
    fn sparse_uploads_keep_all_changes_and_retry_exactly_the_refused_ranges() {
        let mut s = DirtySpans::new();
        let mut touched = [false; 8192];
        for i in 0..400 {
            let start = (i * 181) % 8184;
            s.add(start, start + 7);
            touched[start as usize..start as usize + 7].fill(true);
        }
        let mut covered = [false; 8192];
        let mut retry = Vec::new();
        for i in 0..s.n as usize {
            covered[s.from[i] as usize..s.to[i] as usize].fill(true);
            if i % 3 == 2 {
                s.keep(retry.len(), i);
                retry.push((s.from[i], s.to[i]));
            }
        }
        assert!(touched.iter().zip(covered).all(|(&a, b)| !a || b));
        s.cut(retry.len() as u32);
        for (i, pair) in retry.into_iter().enumerate() {
            assert_eq!((s.from[i], s.to[i]), pair);
        }
    }

    #[test]
    fn keep_and_cut_preserve_refused_span() {
        let mut s = DirtySpans::new();
        s.add(0, 10);
        s.add(20, 30);
        s.add(40, 50);
        s.keep(0, 1);
        s.cut(1);
        assert_eq!(s.n, 1);
        assert_eq!((s.from[0], s.to[0]), (20, 30));
    }
}
