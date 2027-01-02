#ifndef CX_WX_SNOWHOLD
#define CX_WX_SNOWHOLD
// How much snow a surface holds by what it is made of, whatever the ground map says of the place.
/// What a see-through sheet over the ground holds, a track or a splotch painted on it: a little less than the ground itself.
const float CX_SNOW_SHEET_HOLDS = 0.8;

/// 0..1 from a record's feat.w (cx_core's feat_w_with_snow): bits 2..4 are the eighths a material's CxSnowCover gives up, bit 5
/// is a sheet laid over the ground. `folded` is how much of this pixel such sheets took that were folded into the surface.
float CxSnowOwnHold(float featW, float folded)
{
    int w = int(abs(featW));
    float sheet = (w & 32) != 0 ? 1.0 : clamp(folded, 0.0, 1.0);
    return min(1.0 - float((w >> 2) & 7) * 0.125, mix(1.0, CX_SNOW_SHEET_HOLDS, sheet * clamp(uSnowForm.y, 0.0, 1.0)));
}
#endif
