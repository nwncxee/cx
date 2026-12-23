//! Oracle: the offsets std140 gives the block, worked out by hand. The shim's self-check holds both layouts to the GLSL.

use alloc::vec;

use super::*;
use cx_host::services::alloy::owned_textures as tex;

fn at(b: &[u8], off: usize) -> f32 {
    f32::from_ne_bytes(b[off..off + 4].try_into().unwrap())
}

#[test]
fn a_wind_lane_takes_a_vec4_an_element_in_std140() {
    let mut t = EngineTerms::zeroed();
    (t.proj[6], t.view[0], t.view_inv[15]) = (1.0, 2.0, 3.0);
    t.wind_pos[1] = [4.0, 5.0, 6.0];
    for (k, lane) in t.wind.iter_mut().enumerate() {
        lane[127] = 10.0 + k as f32;
    }
    (t.tail.mouse[0], t.tail.weather_density) = (77, 9.0);
    let mut b = vec![0xEEu8; STD140_BYTES + 8];
    assert_eq!((t.write(false, &mut b), STD140_BYTES), (10504, 10504));
    assert_eq!((at(&b, 24), at(&b, 64), at(&b, 188)), (1.0, 2.0, 3.0));
    assert_eq!([at(&b, 208), at(&b, 212), at(&b, 216), at(&b, 220)], [4.0, 5.0, 6.0, 0.0], "its padding is zero");
    for k in 0..4 {
        let last = 192 + 2048 * (k + 2) - 16;
        assert_eq!([at(&b, last), at(&b, last + 4)], [10.0 + k as f32, 0.0]);
    }
    assert_eq!(i32::from_ne_bytes(b[10432..10436].try_into().unwrap()), 77);
    assert_eq!(at(&b, 10500), 9.0);
    assert!(b[STD140_BYTES..].iter().all(|&x| x == 0xEE), "nothing past the block");

    assert_eq!((t.write(true, &mut b), &b[..3848]), (3848, bytemuck::bytes_of(&t)));
    assert_eq!((t.write(true, &mut b[..3847]), t.write(false, &mut b[..10503])), (0, 0));
}

#[test]
fn the_noise_goes_as_an_index_and_the_black_maps_when_it_has_none() {
    let _serial = crate::TEST_SERIAL.lock();
    const GL: u32 = 0x7D00_0001;
    const INDEX: u32 = 91;
    let handle = [GL, 1 << 31];
    let ask = |noise, frame| {
        let mut t = EngineTerms::zeroed();
        t.tail.noise = noise;
        t.index_noise(43, frame);
        t.tail.noise
    };
    assert_eq!((ask([0, 0], None), ask(handle, None)), ([43, 0], [43, 0]), "none, and one nobody has");
    tex::vk_park_synthetic(GL);
    assert_eq!((ask(handle, None), tex::vk_is_wanted(GL)), ([43, 0], true), "asked for while it is away");
    tex::vk_commit_restore(GL, 5, INDEX, 7);
    let seen = (ask(handle, None), tex::vk_get_meta(GL).unwrap().drawn);
    let marked = (ask(handle, Some(66)), tex::vk_get_meta(GL).unwrap().drawn);
    tex::vk_unpark_synthetic(GL);
    assert_eq!((seen, marked), (([INDEX, 0], 7), ([INDEX, 0], 66)));
}
