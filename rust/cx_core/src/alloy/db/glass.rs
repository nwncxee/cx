//! What a `.mtr` says of glass: the ranges its words are held to, whether a material is glass at all, and how a glass draw's
//! record carries them. A material without `CxTransmission` is none, whatever else it says.

/// The least and the most a `CxIor` can be, and what a material that states none is made of: window glass.
pub const IOR: [f32; 2] = [1.0, 3.0];
pub const IOR_GLASS: f32 = 1.5;
/// The most metres of a `CxThickness` or `CxAttenuationDistance`.
pub const METRES: f32 = 100.0;

/// The words of a material, as its row keeps them: transmission, index of refraction, thickness and attenuation distance, then the
/// attenuation colour and 1 where one is stated, for black is a colour. Any other word that is 0 is not stated.
pub type Glass = [[f32; 4]; 2];

pub fn ior(x: f32) -> f32 {
    if x.is_finite() { x.clamp(IOR[0], IOR[1]) } else { 0.0 }
}

pub fn metres(x: f32) -> f32 {
    if x.is_finite() { x.clamp(0.0, METRES) } else { 0.0 }
}

/// Does a material that lets `transmission` of the light through draw as glass?
pub fn is(transmission: f32) -> bool {
    transmission > 0.0
}

/// The first two extension vectors of a glass draw's record, which has no metal, clearcoat or sheen to say there: transmission,
/// `roughness` as the material's own row has it, index of refraction and thickness; the attenuation colour and its distance.
pub fn lanes(g: &Glass, roughness: f32) -> Glass {
    let [[transmission, ior, thickness, distance], [r, green, b, coloured]] = *g;
    let [r, green, b] = if coloured > 0.0 { [r, green, b] } else { [1.0; 3] };
    [[transmission, roughness, if ior > 0.0 { ior } else { IOR_GLASS }, thickness], [r, green, b, distance]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_out_of_range_reads_as_the_nearest_that_is_in_it() {
        assert_eq!([ior(0.2), ior(1.33), ior(9.0), ior(f32::NAN)], [1.0, 1.33, 3.0, 0.0]);
        assert_eq!([metres(-1.0), metres(0.04), metres(1e9), metres(f32::INFINITY)], [0.0, 0.04, 100.0, 0.0]);
    }

    #[test]
    fn glass_that_states_no_index_is_window_glass() {
        let g = [[0.9, 0.0, 0.1, 2.0], [0.1, 0.2, 0.3, 1.0]];
        assert_eq!(lanes(&g, -1.0), [[0.9, -1.0, 1.5, 0.1], [0.1, 0.2, 0.3, 2.0]]);
        assert_eq!(lanes(&[[0.9, 2.4, 0.1, 2.0], [0.0; 4]], 0.5)[0], [0.9, 0.5, 2.4, 0.1]);
        assert_eq!(lanes(&[[0.9, 0.0, 0.0, 2.0], [0.0; 4]], 0.5)[1], [1.0, 1.0, 1.0, 2.0], "a distance with no colour takes nothing");
        assert_eq!(lanes(&[[0.9, 0.0, 0.0, 2.0], [0.0, 0.0, 0.0, 1.0]], 0.5)[1], [0.0, 0.0, 0.0, 2.0], "black is a colour");
        assert!(is(0.01) && !is(0.0));
    }
}
