use super::surfaces::{Frame, Surfaces, stained};

fn on(weather: [f32; 4]) -> Surfaces {
    Surfaces::on(&Frame { weather, spills: false })
}

#[test]
fn a_frame_takes_the_cut_that_lacks_nothing_it_has() {
    assert_eq!(on([0.0; 4]), Surfaces::Dry);
    assert_eq!(on([-0.0; 4]), Surfaces::Dry);
    // the last of the wet, minutes after the rain, is still rain
    assert_eq!(on([f32::from_bits(1), 0.0, 0.0, 0.0]), Surfaces::Rain);
    assert_eq!(on([0.0, 0.0, 1e-30, 0.0]), Surfaces::Rain);
    assert_eq!(on([0.4, 0.0, 0.2, 0.0]), Surfaces::Rain);
    assert_eq!(on([0.0, 1e-30, 0.0, 0.0]), Surfaces::Snow);
    // rain on snow that has not melted
    assert_eq!(on([1.0, 0.1, 0.0, 0.0]), Surfaces::Any);
    assert_eq!(on([0.0, 0.1, 0.1, 0.0]), Surfaces::Any);
}

#[test]
fn a_view_a_pool_and_what_is_no_number_take_the_whole_text() {
    for weather in [[0.0, 0.0, 0.0, 2.0], [1.0, 0.0, 0.0, 4.0], [0.0, 1.0, 0.0, 3.0], [0.0, 0.0, 0.0, f32::NAN]] {
        assert_eq!(on(weather), Surfaces::Any, "{weather:?}");
    }
    for weather in [[0.0; 4], [1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0]] {
        assert_eq!(Surfaces::on(&Frame { weather, spills: true }), Surfaces::Any, "{weather:?}");
    }
    assert_eq!(on([f32::NAN, 0.0, 0.0, 0.0]), Surfaces::Rain);
    assert_eq!(on([f32::NAN, f32::NAN, 0.0, 0.0]), Surfaces::Any);
}

/// Every cut lacks a term only where [`Surfaces::on`] names it for frames without that term.
#[test]
fn no_frame_draws_with_a_text_that_lacks_what_it_has() {
    let amounts = [0.0, f32::from_bits(1), 0.5, 1.0, -1.0, f32::NAN, f32::INFINITY];
    for wet in amounts {
        for snow in amounts {
            for puddles in amounts {
                for view in amounts {
                    for spills in [false, true] {
                        let weather = [wet, snow, puddles, view];
                        let text = Surfaces::on(&Frame { weather, spills }).cut("#version 460\n");
                        let lacks = |what| text.contains(what);
                        assert!(!lacks("CX_NO_RAIN") || wet == 0.0 && puddles == 0.0 && view == 0.0, "{weather:?}");
                        assert!(!lacks("CX_NO_SNOW") || snow == 0.0 && view == 0.0, "{weather:?}");
                        assert!(!lacks("CX_NO_STAINS") || !spills, "{weather:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_cut_says_what_it_lacks_ahead_of_the_text() {
    let fs = "#version 460 core\n#define CX_DEFERRED 1\nvoid main() { }\n";
    assert_eq!(Surfaces::Any.cut(fs), fs);
    assert_eq!(
        Surfaces::Dry.cut(fs),
        "#version 460 core\n#define CX_NO_RAIN 1\n#define CX_NO_SNOW 1\n#define CX_NO_STAINS 1\n\
         #define CX_DEFERRED 1\nvoid main() { }\n"
    );
    assert!(!Surfaces::Rain.cut(fs).contains("CX_NO_RAIN") && !Surfaces::Snow.cut(fs).contains("CX_NO_SNOW"));
    for (n, on) in [Surfaces::Any, Surfaces::Dry, Surfaces::Rain, Surfaces::Snow].into_iter().enumerate() {
        assert_eq!((Surfaces::of(n as u32), on as usize), (Some(on), n));
    }
    assert_eq!(Surfaces::of(4), None);
}

#[test]
fn the_material_s_own_four_bits_are_no_stain() {
    for word in 0..16u8 {
        assert!(!stained(f32::from(word)), "{word}");
    }
    // the least water there is, a pool's worth of it, and blood, which is below zero
    for word in [16.0, (1 << 24) as f32, -16.0, -(0x125 as f32), f32::NAN] {
        assert!(stained(word), "{word}");
    }
}
