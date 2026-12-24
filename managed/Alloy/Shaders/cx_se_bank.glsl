//=============================================================================
//
// cx_se_bank.glsl
//
// A bank of fog, smoke or blown dust about the viewer (the fogbank group), as
// the sky shows it: a layer FOGBANK_HEIGHT deep whose air hides things
// FOGBANK_SEE away. A look along the ground crosses kilometres of it and sees
// nothing else; a look up crosses only its depth, so a low bank leaves the
// zenith clear. The area's own fog takes the same colour (cx_se_const) and
// closes in to the same distance (the host, SceneFog).
//=============================================================================

#ifndef CX_SE_BANK
#define CX_SE_BANK

const float BANK_FAR = 4000.0;      // m of it a level look crosses
const float BANK_SEE = 3.0;         // the optical depth at which a thing is lost to sight

/// How much of the bank a look at elevation sine `up` crosses, as an optical depth.
float SkyBankDepth(float up)
{
    float high = max(FOGBANK_HEIGHT, 1.0);
    return BANK_SEE * SkySat(FOGBANK) / max(FOGBANK_SEE, 1.0) * high / max(up, high / BANK_FAR);
}

/// The bank's own look, display-linear: its colour under the light of the sky (`ambient`, an irradiance) and what the
/// sun (`sun`, its light at the eye, `high` its elevation sine) sheds into it, at exposure `K`.
vec3 SkyBankLight(vec3 ambient, vec3 sun, float high, float K)
{
    vec3 lit = SkyUnderDeck(ambient) * 0.3 + sun * (0.09 * max(high, 0.0) * (1.0 - 0.8 * SkyDeckClosed()));
    return ApplyColorSpace(FOGBANK_COL) * (lit * K);
}

#endif // CX_SE_BANK
