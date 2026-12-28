//! A texture's `.txi`, read once for all who take words from it: how the image is sampled, the material words, the grid and its
//! flipbook, the ripple, and what the texture is to a material. A line's first word is its key, as the engine reads one, so a
//! commented line is nothing and a word nobody knows is passed over; the last line that names a key wins.

use core::ops::Range;

use super::tex_slots::{CLAMP, MIPMAP, NEAREST, Sampler};
use crate::alloy::assets::tables::{ArturoTxiParse, TxiCycleParse, txi_parse_arturo, txi_parse_cycle};

/// Everything a texture's `.txi` says.
#[derive(Clone, Debug)]
pub struct Txi {
    /// The material words and the grid.
    pub words: TxiCycleParse,
    pub arturo: ArturoTxiParse,
    /// The sampler's axes the file names, and what it sets each to: one it does not name stays where it was.
    pub which: u8,
    pub sampler: Sampler,
    /// Where in the text the name of its environment map is, which makes the image's alpha reflectivity.
    pub env_map: Option<Range<usize>>,
    /// It is a cube map.
    pub cube: bool,
    /// Where in the text the bumpy-shiny target's name is.
    pub bumpy: Option<Range<usize>>,
}

impl Txi {
    /// The engine looks for a compressed file only for a texture with neither a controller nor a grid.
    pub fn procedural(&self) -> bool {
        self.arturo.on != 0 || self.words.num_x.wrapping_mul(self.words.num_y) > 1
    }
}

/// Reads the text of one `.txi`.
pub fn read(text: &str) -> Txi {
    let mut t = Txi {
        words: txi_parse_cycle(text.as_bytes()),
        arturo: txi_parse_arturo(text.as_bytes()),
        which: 0,
        sampler: Sampler(0),
        env_map: None,
        cube: false,
        bumpy: None,
    };
    for line in text.split('\n') {
        let line = line.trim();
        let Some(gap) = line.find(BLANK) else { continue };
        // Never empty: the line was trimmed, so something comes after its first gap.
        let (key, rest) = (&line[..gap], line[gap + 1..].trim());
        let word = rest.split(BLANK).next().unwrap_or("");
        let is = |name: &str| key.eq_ignore_ascii_case(name);
        let named = || {
            let at = word.as_ptr() as usize - text.as_ptr() as usize;
            names(word).then_some(at..at + word.len())
        };
        if is("clamp") {
            // One flag stands for both axes, so a clamp of one clamps the other too.
            t.say(CLAMP, number(rest).map(|v| v & 3 != 0));
        } else if is("filter") {
            t.say(NEAREST, number(rest).map(|v| v == 0));
        } else if is("mipmap") {
            t.say(MIPMAP, number(rest).map(|v| v != 0));
        } else if is("cube") {
            t.cube = match word {
                "1" => true,
                "0" => false,
                w if w.eq_ignore_ascii_case("true") => true,
                w if w.eq_ignore_ascii_case("false") => false,
                _ => t.cube,
            };
        } else if is("envmaptexture") {
            t.env_map = named();
        } else if is("bumpyshinytexture") {
            t.bumpy = named();
        }
    }
    t
}

const BLANK: [char; 2] = [' ', '\t'];

/// `NULL` names nothing.
fn names(word: &str) -> bool {
    !word.eq_ignore_ascii_case("null")
}

impl Txi {
    fn say(&mut self, axis: u8, on: Option<bool>) {
        let Some(on) = on else { return };
        self.which |= axis;
        self.sampler.0 = if on { self.sampler.0 | axis } else { self.sampler.0 & !axis };
    }
}

/// The whole of `s` as a number. NULs after it are let pass, as they always were.
fn number(s: &str) -> Option<i32> {
    let bare = s.trim_end_matches('\0');
    let bare = if bare.len() < s.len() { bare.trim_end_matches([' ', '\t', '\r', '\x0b', '\x0c']) } else { bare };
    bare.parse().ok()
}

// Safe code over short texts: Miri has nothing to find, and takes long over the words.
#[cfg(all(test, not(miri)))]
mod tests {
    use super::*;

    fn axes(text: &str) -> (u8, u8) {
        let t = read(text);
        (t.which, t.sampler.0)
    }

    #[test]
    fn only_the_axes_a_file_names_are_spoken_of() {
        assert_eq!(axes("clamp 3\r\nmipmap 0\r\nfilter 0\r\n"), (7, CLAMP | NEAREST));
        assert_eq!(axes("proceduretype cycle\r\nnumx 4\r\nblending additive\r\ndecal 1\r\n"), (0, 0));
        assert_eq!(axes("CLAMP 4\nfilter 1\nfilter 0\nmipmap 1"), (7, NEAREST | MIPMAP));
        assert_eq!(axes("#clamp 1\nclamp\nclamp 1 2\nclamp x\nclamp 4294967297\nclamp +"), (0, 0));
        assert_eq!(axes("clamp 1\0"), (CLAMP, CLAMP));
        assert_eq!(axes("clamp 1 \0\0"), (CLAMP, CLAMP));
        assert_eq!(axes("clamp \0\nfilter 1\0 1\nmipmap 1\0 \0"), (0, 0));
    }

    #[test]
    fn a_name_is_the_last_one_given_and_null_is_none() {
        let bumpy = |text: &str| read(text).bumpy.map(|r| alloc::string::String::from(&text[r]));
        assert_eq!(bumpy("# x\nBumpyShinyTexture  TM_Refl_Glass4 b\r\n").as_deref(), Some("TM_Refl_Glass4"));
        assert_eq!(bumpy("bumpyshinytexture a\nbumpyshinytexture\t \nbumpyshinytexture b\n").as_deref(), Some("b"));
        assert_eq!(bumpy("bumpyshinytexture a\nbumpyshinytexture Null"), None);
        assert_eq!(bumpy("#bumpyshinytexture a"), None);
        let env = |text: &str| read(text).env_map.map(|r| alloc::string::String::from(&text[r]));
        assert_eq!(env("decal 1\r\nEnvMapTexture\ttm_refl_glass5 x\r\n").as_deref(), Some("tm_refl_glass5"));
        assert_eq!((env("envmaptexture a\nenvmaptexture NULL"), env("#envmaptexture a\nenvmaptexture")), (None, None));
    }

    #[test]
    fn a_cube_map_says_so() {
        assert!(read("cube 1\nfilerange 6").cube && read("Cube\tTRUE x").cube && read("cube 1\ncube yes").cube);
        assert!(!read("cube 1\ncube 0").cube && !read("cube 1\ncube False").cube && !read("#cube 1").cube && !read("cube 01").cube);
    }

    #[test]
    fn a_grid_or_a_controller_is_procedural() {
        assert!(read("numx 4\nnumy 4").procedural() && read("proceduretype arturo").procedural());
        assert!(!read("numx 1\nnumy 1").procedural() && !read("envmaptexture a").procedural());
    }
}
