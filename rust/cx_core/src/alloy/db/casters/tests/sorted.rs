//! The order of equal keys, against what .NET 10's `Array.Sort(long[], int[])` printed for the same keys.

use alloc::vec;
use alloc::vec::Vec;

use super::super::sort::sort_by_key;

/// Sorts the numbers from 0 by `key`, and answers an FNV hash of what comes out.
fn order(mut key: Vec<i64>) -> u32 {
    let mut value: Vec<i32> = (0..key.len() as i32).collect();
    let was = key.clone();
    sort_by_key(&mut key, &mut value);
    assert!(key.is_sorted() && value.iter().zip(&key).all(|(v, k)| was[*v as usize] == *k));
    value.iter().fold(2_166_136_261, |h, v| (h ^ *v as u32).wrapping_mul(16_777_619))
}

#[test]
fn equal_keys_stay_as_dotnet_leaves_them() {
    for (n, kinds, want) in [
        (2, 1, 0x1076_963a),
        (3, 2, 0x22ae_7a28),
        (16, 1, 0xc8ff_f215),
        (16, 4, 0xcfb5_99e1),
        (17, 1, 0x430a_a4db),
        (17, 3, 0x98ff_123f),
        (40, 40, 0x6b8a_302f),
        (200, 5, 0x2d75_80cf),
        (200, 1000, 0x0b75_4fe3),
        (3000, 7, 0xbda7_2d39_u32),
    ] {
        if cfg!(miri) && n > 200 {
            continue;
        }
        let mut s = 12345_u32;
        let mut next = || {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            i64::from((s >> 8) % kinds) << 42
        };
        assert_eq!(order((0..n).map(|_| next()).collect()), want, "{n} of {kinds} kinds");
    }
    assert_eq!((order(vec![]), order(vec![4])), (2_166_136_261, 0x050c_5d1f));
}

/// Keys whose pivot is always the second greatest, so that the halves run out and a heap sorts the rest.
#[test]
fn a_heap_takes_over_where_the_halves_are_uneven() {
    for (n, want) in [(512, 0xfbb8_17a3), (2000, 0x55ac_4def_u32)] {
        if cfg!(miri) && n > 512 {
            continue;
        }
        let (mut key, mut at, mut most) = (vec![-1; n], (0..n).collect::<Vec<_>>(), n as i64);
        for m in (17..=n).rev().step_by(2) {
            let (hi, middle) = (m - 1, (m - 1) >> 1);
            for (i, v) in [(middle, most - 1), (hi, most)] {
                if key[at[i]] < 0 {
                    key[at[i]] = v;
                }
            }
            most -= 2;
            at.swap(middle, hi - 1);
        }
        key.iter_mut().filter(|k| **k < 0).for_each(|k| *k = 0);
        assert_eq!(order(key), want, "{n}");
    }
}
