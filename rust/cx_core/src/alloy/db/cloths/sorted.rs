//! `MemoryExtensions.Sort(keys, items)` of .NET for floats: which of two that are alike comes first is the algorithm's to say, and what a cloth
//! keeps clear of hangs on it. So it is that algorithm: thirds and insertion for the small, a pivot of three for the rest, a heap where that goes
//! too deep. Every key must be a number: NaN is not put first, as .NET would.

/// Up to so many are sorted by insertion.
const FEW: usize = 16;

/// Sorts `keys` from the least, and `items` with them.
pub fn sort_with(keys: &mut [f32], items: &mut [i32]) {
    let n = keys.len().min(items.len());
    if n > 1 {
        intro(&mut keys[..n], &mut items[..n], 2 * (n.ilog2() + 1));
    }
}

fn swap(keys: &mut [f32], items: &mut [i32], i: usize, j: usize) {
    keys.swap(i, j);
    items.swap(i, j);
}

fn in_order(keys: &mut [f32], items: &mut [i32], i: usize, j: usize) {
    if keys[i] > keys[j] {
        swap(keys, items, i, j);
    }
}

fn intro(keys: &mut [f32], items: &mut [i32], mut deep: u32) {
    let mut n = keys.len();
    while n > 1 {
        if n <= FEW {
            match n {
                2 => in_order(keys, items, 0, 1),
                3 => {
                    in_order(keys, items, 0, 1);
                    in_order(keys, items, 0, 2);
                    in_order(keys, items, 1, 2);
                }
                _ => insertion(&mut keys[..n], &mut items[..n]),
            }
            return;
        }
        if deep == 0 {
            return heap(&mut keys[..n], &mut items[..n]);
        }
        deep -= 1;
        let p = part(&mut keys[..n], &mut items[..n]);
        intro(&mut keys[p + 1..n], &mut items[p + 1..n], deep);
        n = p;
    }
}

/// Where the pivot lies, with what is less before it and what is more behind.
fn part(keys: &mut [f32], items: &mut [i32]) -> usize {
    let hi = keys.len() - 1;
    let middle = hi / 2;
    in_order(keys, items, 0, middle);
    in_order(keys, items, 0, hi);
    in_order(keys, items, middle, hi);
    let pivot = keys[middle];
    swap(keys, items, middle, hi - 1);
    let (mut left, mut right) = (0, hi - 1);
    while left < right {
        while left < hi - 1 {
            left += 1;
            if !(pivot > keys[left]) {
                break;
            }
        }
        while right > 0 {
            right -= 1;
            if !(pivot < keys[right]) {
                break;
            }
        }
        if left >= right {
            break;
        }
        swap(keys, items, left, right);
    }
    if left != hi - 1 {
        swap(keys, items, left, hi - 1);
    }
    left
}

fn heap(keys: &mut [f32], items: &mut [i32]) {
    let n = keys.len();
    for i in (1..=n / 2).rev() {
        sink(keys, items, i, n);
    }
    for i in (2..=n).rev() {
        swap(keys, items, 0, i - 1);
        sink(keys, items, 1, i - 1);
    }
}

fn sink(keys: &mut [f32], items: &mut [i32], mut i: usize, n: usize) {
    let (key, item) = (keys[i - 1], items[i - 1]);
    while i <= n / 2 {
        let mut child = 2 * i;
        if child < n && keys[child - 1] < keys[child] {
            child += 1;
        }
        if !(key < keys[child - 1]) {
            break;
        }
        (keys[i - 1], items[i - 1]) = (keys[child - 1], items[child - 1]);
        i = child;
    }
    (keys[i - 1], items[i - 1]) = (key, item);
}

fn insertion(keys: &mut [f32], items: &mut [i32]) {
    for i in 1..keys.len() {
        let (key, item) = (keys[i], items[i]);
        let mut j = i;
        while j > 0 && key < keys[j - 1] {
            (keys[j], items[j]) = (keys[j - 1], items[j - 1]);
            j -= 1;
        }
        (keys[j], items[j]) = (key, item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    fn order(mut keys: Vec<f32>) -> u32 {
        let mut items: Vec<i32> = (0..keys.len() as i32).collect();
        let was = keys.clone();
        sort_with(&mut keys, &mut items);
        assert!(keys.is_sorted());
        assert!(keys.iter().zip(&items).all(|(k, &i)| *k == was[i as usize]), "an item left its key");
        items.iter().fold(2_166_136_261, |h: u32, &i| (h ^ i as u32).wrapping_mul(16_777_619))
    }

    /// The order .NET 10 leaves the items in, where many keys are alike and where few are.
    #[test]
    fn those_alike_come_in_the_order_of_dotnet() {
        let of = [
            (2, [0x1076963Au32, 0x1076963A, 0xEB741D64, 0xEB741D64]),
            (3, [0x22AE7A28, 0x22AE7A28, 0x22AE7A28, 0x0DCA4792]),
            (5, [0xBA1E9FEF, 0xDF2118C5, 0xFEBFFE69, 0xC9DB86B3]),
            (16, [0xC8FFF215, 0x09B35199, 0x8D9119F7, 0x1117082D]),
            (17, [0x430AA4DB, 0xAC42D9E5, 0x969604AB, 0x9BA65A4F]),
            (40, [0x52EA9AE9, 0x093BECEB, 0x853881FB, 0x83502497]),
            (257, [0x5663A5C7, 0x5A60A501, 0x512E5327, 0xDF4E5FB3]),
            (1500, [0xFE2276B1, 0xD651178F, 0x34182771, 0x25F0108B]),
            (8192, [0xB822F45D, 0x8E06E367, 0x671BDEBB, 0x95DFF70B]),
        ];
        for (n, want) in of {
            if cfg!(miri) && n > 257 {
                continue;
            }
            for (kinds, want) in [1u32, 3, 50, 1_000_000].into_iter().zip(want) {
                let mut x = n as u32 * 31 + kinds;
                let keys = (0..n).map(|_| {
                    x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    ((x >> 8) % kinds) as f32
                });
                assert_eq!(order(keys.collect()), want, "{n} keys of {kinds} kinds");
            }
        }
    }

    /// Keys that make every pivot a bad one end in the heap.
    #[test]
    fn a_bad_pivot_every_time_comes_in_the_order_of_dotnet() {
        let n = if cfg!(miri) { return } else { 4096usize };
        let half = n / 2;
        let mut keys = alloc::vec![0.0; n];
        for i in 0..half {
            keys[i] = if i % 2 == 0 { i + 1 } else { half + i + 1 - half % 2 } as f32;
            keys[half + i] = (2 * (i + 1)) as f32;
        }
        assert_eq!(order(keys), 0x95F8_09E9);
    }
}
