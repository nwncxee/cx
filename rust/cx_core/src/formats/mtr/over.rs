//! One material laid over another, for `cx_materials.2da`: what the upper one states replaces what the lower one says, and
//! what it leaves out stays. A line that says a thing again wins over the line before it ([`Material::fold`], the content rows,
//! [`Facts`]), so the two are read as one file, the upper one last, without the lines of it that state nothing here.

use super::*;

/// The words that make a material glass or shape it. `CxPaneMask` is none: it also tells the glossy part of an opaque clearcoat.
const GLASS: [&[u8]; 11] = [
    b"cxtransmission",
    b"cxior",
    b"cxthickness",
    b"cxattenuationcolor",
    b"cxattenuationdistance",
    b"cxdiffusetransmission",
    b"cxbacking",
    b"cxbackingcolor",
    b"cxbackingglow",
    b"cxsolid",
    b"cxdispersion",
];

/// The pictures only CX draws, `texture13` in the place of `texture0` and `texture14` in that of `texture1`: which of the two.
fn picture_of(key: &[u8]) -> Option<usize> {
    texture_of(key).and_then(|t| t.checked_sub(PICTURES)).filter(|&t| t < 2)
}

impl Material {
    /// `over` laid over `own`, both files as they are read; `own` may be empty, for a mesh with no material file. Where `over`
    /// states a colour or a normal map, `own`'s picture for CX goes too, which would else be drawn in its place.
    pub fn parse_over(own: &[u8], over: &[u8]) -> Option<Material> {
        let mut stated = [false; 2];
        for line in over.split(|&b| b == b'\n' || b == b'\r') {
            let (key, rest) = first_word(trim(&line[..line.len().min(LINE)]));
            if let Some(t @ 0..2) = texture_of(key) {
                stated[t] |= states(key, trim(rest));
            }
        }
        Material::parse_kept(own, |key, _| !picture_of(key).is_some_and(|t| stated[t]), over)
    }

    /// `own` with no word of glass, nor the pictures only CX draws: a mesh kept off glass shows what the stock game does.
    pub fn parse_without_glass(own: &[u8]) -> Option<Material> {
        let glass = |key: &[u8], rest: &[u8]| {
            key.eq_ignore_ascii_case(b"parameter") && {
                let name = first_word(trim_start(first_word(rest).1)).0;
                GLASS.iter().any(|g| name.eq_ignore_ascii_case(g))
            }
        };
        Material::parse_kept(own, |key, rest| !glass(key, rest) && picture_of(key).is_none(), b"")
    }

    fn parse_kept(own: &[u8], keep: impl Fn(&[u8], &[u8]) -> bool, over: &[u8]) -> Option<Material> {
        let mut both = Vec::new();
        both.try_reserve_exact(own.len() + over.len() + 2).ok()?;
        lay(&mut both, own, keep);
        lay(&mut both, over, states);
        Material::parse(&both)
    }
}

/// Puts the lines of `file` that `keep` wants behind `all`: it is asked with a line's first word and what follows it.
fn lay(all: &mut Vec<u8>, file: &[u8], keep: impl Fn(&[u8], &[u8]) -> bool) {
    for line in file.split(|&b| b == b'\n' || b == b'\r') {
        let line = trim(&line[..line.len().min(LINE)]);
        let (key, rest) = first_word(line);
        if !line.is_empty() && keep(key, trim(rest)) {
            all.extend_from_slice(line);
            all.push(b'\n');
        }
    }
}

/// Does a line of the upper file state something that replaces what is under it? A shader pair stays the lower one's.
fn states(key: &[u8], rest: &[u8]) -> bool {
    let word = first_word(rest).0;
    if texture_of(key).is_some() {
        !word.is_empty() && !word.eq_ignore_ascii_case(b"null")
    } else if key.eq_ignore_ascii_case(b"renderhint") {
        mtr_extract_render_hint(word) != 0
    } else {
        ![&b"customshadervs"[..], b"customshaderfs", b"customshadergs"].iter().any(|s| key.eq_ignore_ascii_case(s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(m: &Material) -> ParamRowPod {
        let mut row = ParamRowPod::default();
        m.fold(&mut row);
        row
    }

    const WINDOW: &[u8] = b"customshadervs vs_a\ncustomshaderfs fs_a\nrenderhint NormalAndSpecMapped\ntexture0 win\ntexture1 win_n\n\
        texture3 win_r\ntwosided 1\nparameter float Roughness 0.5\nparameter float Specularity 0.25\nparameter float CxTransmission 0.4";

    #[test]
    fn what_the_upper_one_states_replaces_and_the_rest_stays() {
        let m = Material::parse_over(
            WINDOW,
            b"texture1 null\ntexture3 pane_r\ntexture2\ntransparency 1\ntwosided 0\nrenderhint gibberish\ncustomshaderfs fs_b\n\
              parameter float roughness 0.1\nparameter float CxTransmission 1\nparameter float CxIor 1.4\n",
        )
        .unwrap();
        let f = &m.facts;
        let texture = |k: usize| m.word(f.textures[k]);
        assert_eq!([texture(0), texture(1), texture(2), texture(3)], [&b"win"[..], b"win_n", b"", b"pane_r"]);
        assert_eq!((m.word(f.shaders[0]), m.word(f.shaders[1])), (&b"vs_a"[..], &b"fs_a"[..]), "its shader pair is not taken");
        assert_eq!((f.render_hint, f.bits), (2, bit::TRANSPARENCY));
        let r = row(&m);
        assert_eq!((r.roughness, r.specularity, r.glass[0][..2].to_vec()), (0.1, 0.25, [1.0, 1.4].to_vec()));
    }

    #[test]
    fn it_lies_as_well_over_a_mesh_with_no_file() {
        let over = b"parameter float CxTransmission 1\r\nrenderhint none\r\n";
        let m = Material::parse_over(b"", over).unwrap();
        assert_eq!((m.facts.textures, m.facts.render_hint, row(&m)), (Default::default(), 1, row(&Material::parse(over).unwrap())));
    }

    #[test]
    fn a_material_over_nothing_is_itself() {
        let (own, laid) = (Material::parse(WINDOW).unwrap(), Material::parse_over(WINDOW, b"// says nothing\n").unwrap());
        assert_eq!((own.text, own.params, own.values, own.facts), (laid.text, laid.params, laid.values, laid.facts));
    }

    #[test]
    fn a_colour_or_normal_map_laid_over_takes_the_place_of_the_picture_only_cx_draws() {
        let own = b"texture0 ruby\ntexture1 ruby_n\ntexture11 ruby_o\ntexture13 cut\ntexture14 cut_n\n";
        let pictures = |over: &[u8]| {
            let m = Material::parse_over(own, over).unwrap();
            [0, 1, 11, 13, 14].map(|t| m.word(m.facts.textures[t]).to_vec())
        };
        let said = |all: [&[u8]; 5]| all.map(<[u8]>::to_vec);
        assert_eq!(pictures(b"parameter float CxIor 2\n"), said([b"ruby", b"ruby_n", b"ruby_o", b"cut", b"cut_n"]));
        assert_eq!(pictures(b"texture0 ice\n"), said([b"ice", b"ruby_n", b"ruby_o", b"", b"cut_n"]));
        assert_eq!(pictures(b"bitmap ice\ntexture13 ice_cx\n"), said([b"ice", b"ruby_n", b"ruby_o", b"ice_cx", b"cut_n"]));
        assert_eq!(pictures(b"texture0 null\ntexture1 flat_n\n"), said([b"ruby", b"flat_n", b"ruby_o", b"cut", b""]));
        let off = Material::parse_without_glass(own).unwrap();
        assert_eq!([0, 11, 13, 14].map(|t| off.word(off.facts.textures[t])), [&b"ruby"[..], b"ruby_o", b"", b""]);
    }

    #[test]
    fn an_exempt_mesh_keeps_all_but_the_words_of_glass() {
        let own = [WINDOW, b"\nPARAMETER  float  cxAttenuationColor 1 0 0\nparameter float CxRoughness 0.3\nparameter float CxPaneMask 1 0 1\nparameter float CxBacking 2\n"].concat();
        let m = Material::parse_without_glass(&own).unwrap();
        let said: Vec<_> = m.params.iter().map(|p| m.word(p.name)).collect();
        assert_eq!(said, [&b"Roughness"[..], b"Specularity", b"CxRoughness", b"CxPaneMask"]);
        assert_eq!((row(&m).glass, m.word(m.facts.textures[0]), m.facts.bits), ([[0.0; 4]; 2], &b"win"[..], bit::TWO_SIDED));
    }
}
