use super::*;
use crate::alloy::renderer_batches::types::{NO_SNOW_BIT, SNOW_LESS_MAX, SNOW_LESS_SHIFT};
use alloc::format;
use alloc::string::String;
use alloc::vec;

fn read(text: &str) -> Material {
    let bytes: Vec<u8> = text.chars().map(|c| c as u8).collect();
    Material::parse(&bytes).unwrap()
}

fn float(word: &str) -> Option<f32> {
    let m = read(&format!("parameter float p {word} x\n"));
    m.values.first().copied()
}

#[test]
fn a_file_as_an_artist_writes_one() {
    let m = read(
        "// water\r\ncustomshaderVS vslit_nm\r\nCustomShaderFS fslit_nm\r\nrenderhint NormalAndSpecMapped\r\n\
         texture0 Rock\r\n\ttexture1\tRock_n  \r\ntexture12 flow\r\nparameter float Specularity 0.5\r\n\
         parameter int NWN_ALPHA_MODE 2\r\nparameter float cx_fluid_flow 1 -2.5\r\ntwosided 1\r\n",
    );
    let f = &m.facts;
    assert_eq!((m.word(f.textures[0]), m.word(f.textures[1]), m.word(f.textures[2])), (&b"Rock"[..], &b"Rock_n"[..], &b""[..]));
    assert_eq!((m.word(f.shaders[0]), m.word(f.shaders[1]), m.word(f.shaders[2])), (&b"vslit_nm"[..], &b"fslit_nm"[..], &b""[..]));
    assert_eq!((f.render_hint, f.alpha_mode, f.flow, f.bits), (2, 2, [1.0, -2.5, 0.0], bit::TWO_SIDED | bit::FLUID | bit::FLOW));
    let said: Vec<_> = m.params.iter().map(|p| (m.word(p.name), m.values_of(p), p.int)).collect();
    assert_eq!(said, [(&b"Specularity"[..], &[0.5f32][..], 0), (b"NWN_ALPHA_MODE", &[2.0], 1), (b"cx_fluid_flow", &[1.0, -2.5], 0)]);
    assert!(!m.cut_short);
}

/// What `float.TryParse` answers, as .NET 10 gave it.
#[test]
fn a_number_is_what_dotnet_calls_one() {
    for (word, bits) in [
        ("1", 0x3f80_0000u32), ("-0", 0x8000_0000), ("+.5", 0x3f00_0000), ("5.", 0x40a0_0000), ("00012", 0x4140_0000),
        ("1e39", 0x7f80_0000), ("-1e39", 0xff80_0000), ("1e-46", 0), ("1e-45", 1), ("nan", 0xffc0_0000), ("-NaN", 0xffc0_0000),
        ("Infinity", 0x7f80_0000), ("-infinity", 0xff80_0000), ("1e99999999999999999999", 0x7f80_0000), ("0e99999999999", 0),
        ("2.00000011920928955078125", 0x4000_0000), ("2.000000119209289550781250000001", 0x4000_0001), ("1\u{b}\0\0", 0x3f80_0000),
    ] {
        assert_eq!(float(word).map(f32::to_bits), Some(bits), "{word}");
    }
    for word in [".", "1e", "1e+", "0x10", "1f", "1,5", "inf", "+", "--1", "1_0", "(1)", "1\u{85}", "1\0\u{b}", "+\u{b}nan", "e5", ".e5", "\u{bd}"] {
        assert_eq!(float(word), None, "{word}");
    }
}

#[test]
fn a_whole_number_flag_or_hint_that_is_none_changes_nothing() {
    let sf = |v: &str| read(&format!("sample_framebuffer 9\nsample_framebuffer {v}\n")).facts.sample_framebuffer;
    for (v, want) in [("2", 2), ("-3", -3), ("TRUE", 1), ("false", 0), ("2.0", 9), ("", 9), ("99999999999", 9), ("-2147483648", i32::MIN), ("2147483648", 9)] {
        assert_eq!(sf(v), want, "{v}");
    }
    let two = |v: &str| read(&format!("twosided 1\ntwosided {v}\n")).facts.bits & bit::TWO_SIDED != 0;
    assert_eq!([two("0"), two("yes"), two(""), two("False x")], [false, true, true, false]);
    assert_eq!(read("renderhint none\nrenderhint x\n").facts.render_hint, 0);
}

#[test]
fn a_line_counts_to_its_512th_character() {
    let long = "a".repeat(600);
    assert_eq!(read(&format!("texture1 {long}\n")).facts.textures[1].len, 512 - 9);
    let m = read(&format!("parameter float p{}1 2 3 4 5 6 7 8 9\n", " ".repeat(484)));
    assert_eq!(m.values, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
}

/// Every line taken back a hundred thousand times, and far more parameters than are kept.
#[test]
#[cfg_attr(miri, ignore = "megabytes of text, byte by byte")]
fn what_is_kept_of_a_hostile_file_is_bounded() {
    let m = Material::parse("texture3 abcdefgh\ncustomshadervs qwertyui\n".repeat(100_000).as_bytes()).unwrap();
    assert_eq!((m.text.len(), m.cut_short), (16, false));
    let mut text = String::new();
    for k in 0..MAX_PARAMS + 10 {
        text += &format!("parameter float p{k} {k}\n");
    }
    let m = read(&(text + "texture2 last\n"));
    assert_eq!((m.params.len(), m.cut_short, m.word(m.facts.textures[2])), (MAX_PARAMS, true, &b"last"[..]));
    let wide = format!("parameter float p{}\n", " 1".repeat(247)).repeat(1000);
    let m = read(&wide);
    assert!(m.cut_short && m.values.len() <= MAX_VALUES && m.values.len() > MAX_VALUES - 1000);
}

/// No bytes make it panic, and every place it hands out is inside.
#[test]
fn any_bytes_are_a_file() {
    let words: [&[u8]; 14] = [
        b"parameter", b"float", b"int", b"cx_fluid_flow", b"texture12", b"texture", b"bitmap", b" ", b"\t", b"\n", b"1e", b".5", b"\0", b"twosided",
    ];
    let mut seed = 7u32;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as usize % n
    };
    for _ in 0..if cfg!(miri) { 60 } else { 20_000 } {
        let mut file = vec![];
        for _ in 0..next(24) {
            match next(4) {
                0 => file.push(next(256) as u8),
                1 => file.extend_from_slice(b"\nparameter float "),
                _ => file.extend_from_slice(words[next(words.len())]),
            }
        }
        let m = Material::parse(&file).unwrap();
        let places = m.facts.textures.iter().chain(&m.facts.shaders).chain(m.params.iter().map(|p| &p.name));
        assert_eq!(places.map(|w| m.word(*w).len()).sum::<usize>(), m.text.len());
        assert_eq!(m.params.iter().map(|p| m.values_of(p).len()).sum::<usize>(), m.values.len());
    }
}

#[test]
fn the_last_line_of_a_word_is_what_a_draw_hears() {
    let fold = |text: &str| {
        let mut row = ParamRowPod { roughness: 0.25, displacement_offset: 9.0, ..Default::default() };
        read(text).fold(&mut row);
        row
    };
    let row = fold(
        "parameter float Roughness 0.5\nparameter float roughness 0.75\nparameter int Roughness 3\nparameter float Metallicness\n\
         parameter float CxMetallic 50\nparameter float CxSheenColor 1 2\nparameter float CustomSpecularColor 0 0 0.5\n\
         parameter float DisplacementOffset 1\nparameter int CxSnowCover 0\nparameter float CxRainWetness 0.4\nparameter float CxOrm 0.5\n",
    );
    assert_eq!((row.roughness, row.metallicness, row.ext0[0], row.ext1), (0.75, 0.0, 1.0, [0.0; 4]));
    assert_eq!((row.custom_b, row.custom_declared, row.displacement_offset, row.ext2[1]), (0.5, 1.0, 9.0, 0.0));
    assert_eq!(row.slot_flags, NO_SNOW_BIT | NO_WET_BIT);
    let held = |line: &str| fold(line).slot_flags;
    assert_eq!(held("parameter float CxSnowCover 0.5\n"), 4 << SNOW_LESS_SHIFT, "half of what open ground holds");
    assert_eq!(held("parameter float cxsnowcover 0.01\n"), SNOW_LESS_MAX << SNOW_LESS_SHIFT, "little is not none");
    assert_eq!(held("parameter float CxSnowCover 0.5\nparameter int CxSnowCover 0\n"), NO_SNOW_BIT);
    assert_eq!(held("parameter float CxSnowCover nan\n"), NO_SNOW_BIT, "no number is no snow");
    assert_eq!(held("parameter int CxSnowCover 0\nparameter float CxSnowCover 0.5\n"), 4 << SNOW_LESS_SHIFT);
    for whole in ["int CxSnowCover 1", "int CxSnowCover 2", "float CxSnowCover 1", "float CxSnowCover 7"] {
        assert_eq!(held(&format!("parameter float CxSnowCover 0.25\nparameter {whole}\n")), 0, "{whole}");
    }
    assert_eq!(fold("customshadervs a\ncustomshaderfs b\nparameter float DisplacementOffset 1\n").displacement_offset, 1.0);
    let row = fold(
        "parameter float CxTransmission 4\nparameter float cxior 1.33\nparameter float CxThickness 0.2\n\
         parameter float CxAttenuationDistance 0.5\nparameter float CxAttenuationColor 0.1 2 0.3\nparameter int CxTransmission 0\n",
    );
    assert_eq!(row.glass, [[1.0, 1.33, 0.2, 0.5], [0.1, 1.0, 0.3, 1.0]]);
    assert_eq!(fold("parameter float CxTransmissionX 1\nparameter float CxRoughness 0\n").glass, [[0.0; 4]; 2], "no word of glass");
    assert_eq!(row.look, [[0.0; 4]; 4], "no word of its look");
    let row = fold(
        "parameter float CxPaneMask 3 0.8 -1\nparameter float CxDiffuseTransmission 7\nparameter float CxBacking 2.5\n\
         parameter float CxBackingColor 0 0.5 2\nparameter float cxbackingglow 4 99 -1\nparameter int CxSolid 1\n\
         parameter float CxDispersion 0.25\nparameter int CxBacking 9\nparameter float CxPaneMask 1 0\n",
    );
    assert_eq!(row.look, [[3.0, 0.8, 0.0, 1.0], [0.0, 0.5, 1.0, 2.5], [4.0, 16.0, 0.0, 1.0], [1.0, 0.25, 0.0, 0.0]]);
    assert_eq!(fold("parameter float CxPaneMask 9 0 1\nparameter float CxSolid 0\n").look, [[0.0; 4]; 4]);
    assert_eq!(fold("parameter float CxSolid 2\n").look[3], [2.0, 0.0, 0.0, 0.0]);
    assert_eq!(read("parameter float a 1\nparameter float A 2\nparameter int a 3\nparameter float a\n").float(b"a"), Some(2.0));
}

/// Cloth, skin or strands: one of them, whatever the order of the lines, and the file says when it stated more.
#[test]
fn a_material_is_one_kind_of_surface() {
    let of = |text: &str| {
        let m = read(text);
        let mut row = ParamRowPod { ext1: [0.0, 0.0, 0.0, -1.0], ..Default::default() };
        m.fold(&mut row);
        (row.ext1, m.facts.bits & bit::TWO_KINDS != 0)
    };
    const SHEEN: &str = "parameter float CxSheenColor 0.5 0.25 1\nparameter float CxSheenRoughness 0.75\n";
    const SKIN: &str = "parameter float CxThinness 0.25\nparameter float CxSkin 1\n";
    const STRAND: &str = "parameter float CxStrand 0.5\n";
    assert_eq!(of(SHEEN), ([0.5, 0.25, 1.0, 0.75], false));
    assert_eq!(of(SKIN), ([1.0, 0.5, 0.25, 2.0], false));
    assert_eq!(of(STRAND), ([0.5, 0.35, 0.0, 3.0], false));
    assert_eq!(of(&format!("{SHEEN}{SKIN}")), of(&format!("{SKIN}{SHEEN}")));
    assert_eq!(of(&format!("{SHEEN}{SKIN}")), ([1.0, 0.5, 0.25, 2.0], true));
    assert_eq!(of(&format!("{STRAND}{SHEEN}{SKIN}")), ([0.5, 0.35, 0.0, 3.0], true));
    const HAIR: &str = "parameter float CxStrandSecond 0\nparameter float CxStrandAngle 270\nparameter float CxStrandRoughness 0.5\n";
    assert_eq!(of(&format!("{HAIR}{STRAND}")), ([0.5, 0.5, 0.75, 3.0], false));
    assert_eq!(of(&format!("{STRAND}{SKIN}{HAIR}")), ([0.5, 0.5, 0.75, 3.0], true));
    // neither a sheen's roughness alone nor a line that is not read is a kind
    assert_eq!(of(&format!("parameter float CxSheenRoughness 0.75\n{SKIN}")).1, false);
    assert_eq!(of(&format!("parameter int CxStrand 1\nparameter float CxSheenColor 1 1\n{SKIN}")), of(SKIN));
    // a wild value is held to what the word can say
    assert_eq!(of("parameter float CxSkin 50\nparameter float CxSkinSoftness nan\n").0, [1.0, 0.0, 0.0, 2.0]);
}
