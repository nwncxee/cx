//! Keys sorted together with what they are the keys of, to the order that .NET's `Array.Sort` leaves equal keys in: which of two casters
//! of one batch is drawn first was always that order's, and the tables of the tests hold it.

/// Runs this short are sorted by insertion.
const SHORT: usize = 16;

struct Pairs<'a> {
    key: &'a mut [i64],
    value: &'a mut [i32],
}

/// Sorts `value` by `key`, which it sorts as well. Both are as long as the shorter.
pub fn sort_by_key(key: &mut [i64], value: &mut [i32]) {
    let n = key.len().min(value.len());
    if n > 1 {
        let mut p = Pairs { key: &mut key[..n], value: &mut value[..n] };
        p.intro(0, n, 2 * (n.ilog2() + 1));
    }
}

impl Pairs<'_> {
    fn swap(&mut self, a: usize, b: usize) {
        self.key.swap(a, b);
        self.value.swap(a, b);
    }

    fn order(&mut self, a: usize, b: usize) {
        if self.key[a] > self.key[b] {
            self.swap(a, b);
        }
    }

    /// The `n` from `lo` on, by halves as long as `depth` lasts.
    fn intro(&mut self, lo: usize, mut n: usize, mut depth: u32) {
        while n > SHORT {
            if depth == 0 {
                self.heap(lo, n);
                return;
            }
            depth -= 1;
            let p = self.part(lo, n);
            self.intro(lo + p + 1, n - p - 1, depth);
            n = p;
        }
        match n {
            0 | 1 => {}
            2 => self.order(lo, lo + 1),
            3 => {
                self.order(lo, lo + 1);
                self.order(lo, lo + 2);
                self.order(lo + 1, lo + 2);
            }
            _ => self.insert(lo, n),
        }
    }

    /// Puts the lesser before a pivot and the others behind it, and says where that is, from `lo`.
    fn part(&mut self, lo: usize, n: usize) -> usize {
        let hi = n - 1;
        let middle = hi >> 1;
        self.order(lo, lo + middle);
        self.order(lo, lo + hi);
        self.order(lo + middle, lo + hi);
        let pivot = self.key[lo + middle];
        self.swap(lo + middle, lo + hi - 1);
        let (mut left, mut right) = (0, hi - 1);
        while left < right {
            while left < hi - 1 {
                left += 1;
                if pivot <= self.key[lo + left] {
                    break;
                }
            }
            while right > 0 {
                right -= 1;
                if pivot >= self.key[lo + right] {
                    break;
                }
            }
            if left >= right {
                break;
            }
            self.swap(lo + left, lo + right);
        }
        if left != hi - 1 {
            self.swap(lo + left, lo + hi - 1);
        }
        left
    }

    fn insert(&mut self, lo: usize, n: usize) {
        for i in lo + 1..lo + n {
            let (key, value) = (self.key[i], self.value[i]);
            let mut j = i;
            while j > lo && key < self.key[j - 1] {
                (self.key[j], self.value[j]) = (self.key[j - 1], self.value[j - 1]);
                j -= 1;
            }
            (self.key[j], self.value[j]) = (key, value);
        }
    }

    fn heap(&mut self, lo: usize, n: usize) {
        for i in (1..=n >> 1).rev() {
            self.sink(lo, i, n);
        }
        for i in (2..=n).rev() {
            self.swap(lo, lo + i - 1);
            self.sink(lo, 1, i - 1);
        }
    }

    /// Lets the `i`th of a heap of `n`, counted from one, sink to where it belongs.
    fn sink(&mut self, lo: usize, mut i: usize, n: usize) {
        let (key, value) = (self.key[lo + i - 1], self.value[lo + i - 1]);
        while i <= n >> 1 {
            let mut child = 2 * i;
            if child < n && self.key[lo + child - 1] < self.key[lo + child] {
                child += 1;
            }
            if key >= self.key[lo + child - 1] {
                break;
            }
            (self.key[lo + i - 1], self.value[lo + i - 1]) = (self.key[lo + child - 1], self.value[lo + child - 1]);
            i = child;
        }
        (self.key[lo + i - 1], self.value[lo + i - 1]) = (key, value);
    }
}
