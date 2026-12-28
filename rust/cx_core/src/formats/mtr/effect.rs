//! The words that make a material a spell effect's: `CxEffect` asks for it, the others shape it, and the particles of an emitter
//! that draws with the material take the look. Everything is clamped here, so a slip of 5000 reads as the most there is.

use super::*;

/// How such particles look, as their program is told it (C# mirror `EffectLook`). The six lanes go over as they lie.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    /// Glow; cover; what the texture holds ([`ALPHA`], [`LIGHT`]); haze, in metres.
    pub body: [f32; 4],
    /// Kelvin at a particle's birth and at its death, 0 for the texture's own colours; two spare.
    pub heat: [f32; 4],
    /// The share gone at a particle's death, the grain across a frame, its speed, the softness of the edge.
    pub erode: [f32; 4],
    /// The colour of what covers, linear, and 1 where it is told rather than the texture's.
    pub soot: [f32; 4],
    /// How far the texture is stirred, in frames; the grain across a frame; its speed; one spare.
    pub churn: [f32; 4],
    /// A particle is a ball of gas and not a card: how thick it is, in opacities across its radius, 0 for a card; the lumps across
    /// it; how far it rolls over itself, in turns; how suddenly it swells to its size, 0 for one that is born with it.
    pub volume: [f32; 4],
    /// 1 where a flipbook's frames fade into each other.
    pub frames: u32,
    /// Times the emitter's size, at a particle's birth and at its death.
    pub size: [f32; 2],
    /// The metres over which it fades into what it stands in; 0 for the emitter's.
    pub soft: f32,
}

/// Alpha is how dense it is and the colour is its colour.
const ALPHA: f32 = 0.0;
/// The colour is light, and its brightness is how dense it is.
const LIGHT: f32 = 1.0;

/// Ten stops over white: past it the bloom takes the whole screen.
pub const MAX_GLOW: f32 = 64.0;

/// What covers where nothing says its colour and the texture is one of light, which has none of its own: soot.
const SOOT: [f32; 4] = [0.02, 0.018, 0.016, 1.0];

/// `x` between the two; no number is the least.
fn within(x: f32, lo: f32, hi: f32) -> f32 {
    if x > lo { x.min(hi) } else { lo }
}

impl Material {
    /// The look of an emitter's particles, or `None` where the material does not ask for one. `adds` is whether the emitter
    /// adds its light in vanilla: such a texture is black where there is nothing, and hides nothing unless told to.
    pub fn effect(&self, adds: bool) -> Option<Look> {
        let mut look = Look { frames: 1, size: [1.0; 2], ..Look::default() };
        let (mut asked, mut glow, mut cover, mut soot) = (false, None, None, None);
        for p in &self.params {
            let v = self.values_of(p);
            let Some(&x) = v.first() else { continue };
            let or = |k: usize, other: f32| v.get(k).copied().unwrap_or(other);
            let name = self.word(p.name);
            let is = |b: &[u8]| name.eq_ignore_ascii_case(b);
            if is(b"cxeffect") {
                asked = x >= 0.5;
            } else if is(b"cxeffectframes") {
                look.frames = u32::from(x >= 0.5);
            } else if p.int != 0 {
                continue;
            } else if is(b"cxeffectglow") {
                glow = Some(within(x, 0.0, MAX_GLOW));
            } else if is(b"cxeffectcover") {
                cover = Some(within(x, 0.0, 1.0));
            } else if is(b"cxeffecthaze") {
                look.body[3] = within(x, 0.0, 1.0);
            } else if is(b"cxeffectvolume") {
                look.volume = [within(x, 0.0, 64.0), within(or(1, 2.0), 0.1, 16.0), within(or(2, 0.0), -4.0, 4.0), within(or(3, 0.0), 0.0, 32.0)];
            } else if is(b"cxeffectsize") {
                look.size = [within(x, 0.05, 8.0), within(or(1, x), 0.05, 8.0)];
            } else if is(b"cxeffectsoft") {
                look.soft = within(x, 0.0, 10.0);
            } else if is(b"cxeffectheat") {
                let kelvin = |x: f32| within(x, 500.0, 12000.0);
                look.heat = if x > 0.0 { [kelvin(x), kelvin(or(1, x)), 0.0, 0.0] } else { [0.0; 4] };
            } else if is(b"cxeffecterode") {
                look.erode = [within(x, 0.0, 1.0), within(or(1, 3.0), 0.1, 32.0), within(or(2, 0.5), 0.0, 16.0), within(or(3, 0.2), 0.01, 1.0)];
            } else if is(b"cxeffectchurn") {
                look.churn = [within(x, 0.0, 0.5), within(or(1, 3.0), 0.1, 32.0), within(or(2, 1.0), 0.0, 16.0), 0.0];
            } else if is(b"cxeffectsoot") {
                if let &[r, g, b, ..] = v {
                    soot = Some([within(r, 0.0, 1.0), within(g, 0.0, 1.0), within(b, 0.0, 1.0), 1.0]);
                }
            }
        }
        // a ball of gas has no texture to take its density or its colour from
        let (light, gas) = (adds, look.volume[0] > 0.0);
        look.body[0] = glow.unwrap_or(if light { 1.0 } else { 0.0 });
        look.body[1] = cover.unwrap_or(if light && !gas { 0.0 } else { 1.0 });
        look.body[2] = if light { LIGHT } else { ALPHA };
        look.soot = soot.unwrap_or(if light || gas { SOOT } else { [0.0; 4] });
        asked.then_some(look)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(text: &str, adds: bool) -> Option<Look> {
        Material::parse(text.as_bytes()).unwrap().effect(adds)
    }

    #[test]
    fn a_material_that_does_not_ask_has_no_look() {
        assert_eq!(look("texture0 fire\nparameter float fEmissive 4\nparameter float CxEffectGlow 8\n", true), None);
        assert_eq!(look("parameter int CxEffect 1\nparameter int CxEffect 0\n", true), None, "the last line counts");
        assert_eq!(look("parameter float CxEffect nan\n", true), None);
    }

    #[test]
    fn a_bare_one_draws_what_its_emitter_did() {
        let fire = look("parameter int CxEffect 1\n", true).unwrap();
        assert_eq!((fire.body, fire.soot, fire.frames), ([1.0, 0.0, 1.0, 0.0], SOOT, 1), "light that hides nothing");
        let smoke = look("PARAMETER float cxeffect 1\n", false).unwrap();
        assert_eq!((smoke.body, smoke.soot, smoke.frames), ([0.0, 1.0, 0.0, 0.0], [0.0; 4], 1), "a body of the texture's colour");
        assert_eq!((fire.heat, fire.erode, fire.churn), ([0.0; 4], [0.0; 4], [0.0; 4]));
        assert_eq!((fire.volume, fire.size, fire.soft), ([0.0; 4], [1.0; 2], 0.0));
    }

    #[test]
    fn each_word_lands_in_its_place() {
        let l = look(
            "parameter int CxEffect 1\nparameter float CxEffectGlow 6\nparameter float CxEffectCover 0.8\nparameter float CxEffectHaze 0.1\n\
             parameter float CxEffectHeat 3200 900\nparameter float CxEffectErode 0.9 4 0.6 0.3\nparameter float CxEffectSoot 0.05 0.04 0.03\n\
             parameter float CxEffectChurn 0.08 2.5 1.5\nparameter int CxEffectFrames 0\n",
            true,
        )
        .unwrap();
        assert_eq!((l.body, l.heat), ([6.0, 0.8, 1.0, 0.1], [3200.0, 900.0, 0.0, 0.0]));
        assert_eq!((l.erode, l.soot, l.churn, l.frames), ([0.9, 4.0, 0.6, 0.3], [0.05, 0.04, 0.03, 1.0], [0.08, 2.5, 1.5, 0.0], 0));
    }

    #[test]
    fn a_ball_of_gas_covers_whatever_its_emitter_did() {
        let text = "parameter float CxEffectVolume 12 2.5 0.6 6\nparameter int CxEffect 1\nparameter float CxEffectSize 1 1.5\nparameter float CxEffectSoft 2\n";
        let [smoke, fire] = [look(text, false).unwrap(), look(text, true).unwrap()];
        assert_eq!((fire.body, smoke.body), ([1.0, 1.0, 1.0, 0.0], [0.0, 1.0, 0.0, 0.0]), "only one that adds glows unasked");
        assert_eq!((fire.soot, smoke.soot, fire.volume, fire.size, fire.soft), (SOOT, SOOT, [12.0, 2.5, 0.6, 6.0], [1.0, 1.5], 2.0));
        let bare = look("parameter int CxEffect 1\nparameter float CxEffectVolume 999\nparameter float CxEffectSize 0\n", true).unwrap();
        assert_eq!((bare.volume, bare.size), ([64.0, 2.0, 0.0, 0.0], [0.05; 2]));
        assert_eq!(look("parameter int CxEffect 1\nparameter float CxEffectVolume 0 3\n", true).unwrap().body[1], 0.0, "no thickness, no ball");
    }

    #[test]
    fn what_is_left_out_of_a_line_has_a_value_and_what_is_too_much_a_bound() {
        let l = look("parameter int CxEffect 1\nparameter float CxEffectHeat 2000\nparameter float CxEffectErode 7\nparameter float CxEffectChurn 0.1\nparameter float CxEffectSoot 1 1\n", false).unwrap();
        assert_eq!((l.heat[1], l.erode, l.churn, l.soot), (2000.0, [1.0, 3.0, 0.5, 0.2], [0.1, 3.0, 1.0, 0.0], [0.0; 4]));
        let l = look("parameter int CxEffect 1\nparameter float CxEffectGlow infinity\nparameter float CxEffectCover nan\nparameter float CxEffectHeat 99999 -5\nparameter float CxEffectErode 1 0 -1 0\n", true).unwrap();
        assert_eq!((l.body[0], l.body[1], l.heat, l.erode), (MAX_GLOW, 0.0, [12000.0, 500.0, 0.0, 0.0], [1.0, 0.1, 0.0, 0.01]));
    }
}
