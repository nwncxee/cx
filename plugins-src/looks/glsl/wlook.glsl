#include "decode.glsl"
// looks: water on painted water (cx.shader slot "wlook", lit stage, after decode.glsl). Painted water (code
// CX_WATER_LOOK) takes a water layer over its paint -- moving ripples on the normal, the standing-water film the
// reflection passes already draw, and the rain's rings on it. CX_PLUG_LOOKPAINT.x is its strength, CX_PLUG_LOOKWATER.z
// the ripples and .w the shine. Its ice is the icepaint slot's (CxPlugIcePaintCover/Surface/Albedo, filled by the
// ice plugin), open by default.
#include "cx_plug_params.glsl"

void CxPlugWaterLook(CxDraw d, vec3 V, inout vec3 N, inout vec3 albedo, inout float film, inout float filmRough,
                     inout float filmF0)
{
    float surf = CX_PLUG_LOOKPAINT.x, ripples = CX_PLUG_LOOKWATER.z, shine = CX_PLUG_LOOKWATER.w;
    if (surf <= 0.0 || abs(CxLookCode(d.leaf) - CX_WATER_LOOK) >= 0.5) return;
    vec3 wlNg = normalize(vNrm);
    if (wlNg.z <= 0.7) return;
    vec2 wlP = vWorld.xy;
    // the noise bends the trains' crests, so no straight wave line repeats across the pond
    wlP += (CxWxNoise(vWorld.xy * 0.5, 0.0).xy - 0.5) * 1.5;
    float wlT = CxClock() * 0.001;
    // cx_plug_icepaint: x ice, y frost on the painted water; 0 = open
    vec2 wlCover = CxPlugIcePaintCover(vWorld);
    float wlIce = wlCover.x, wlFrost = wlCover.y;
    vec2 wlTilt = vec2(0.0);
    for (int i = 0; i < 4; i++)
    {
        float a = 2.399963 * float(i) + 0.4;   // golden-angle spread of directions
        vec2 dir = vec2(cos(a), sin(a));
        float k = 2.3 * pow(1.6, float(i));    // wavenumber, rad per metre
        wlTilt -= dir * (cos(dot(wlP, dir) * k - wlT * (0.55 + 0.2 * float(i)) * 6.2831853) * (0.012 * k / (1.0 + float(i))));
    }
    wlTilt *= (0.6 + 1.8 * ripples) * (1.0 - wlIce);
    // near mirror: water's highlights are sharp glints, and a broad sheen is what reads as plastic
    float wlRing = 0.0, wlRough = 0.006;
    if (uCoverLayer.w > 0.0 && wlIce < 0.5)
    {
        wlTilt += CxWeatherRipple(vWorld.xy, uCoverLayer.w, CxWeatherImpactPx(vWorld, V), wlRing);
        wlRough = CxWeatherRippleRough(wlRough, wlRing, 1.0, uCoverLayer.w);
    }
    N = normalize(wlNg + vec3(wlTilt * surf, 0.0));
    // the film's coverage is its reflection's floor: the shine raises it toward a mirror head-on
    film = max(film, surf);
    // ice keeps a dull sheen; frost takes the film off
    filmRough = mix(wlRough, 0.04, wlIce);
    // the head-on reflection raised toward a mirror, as on real water; ice and frost give it up
    filmF0 = shine * 0.5 * surf * (1.0 - wlIce);
    film *= 1.0 - 0.8 * wlFrost;
    // cx_plug_icepaint: solid ice's own normal and sheen over that
    CxPlugIcePaintSurface(vWorld, wlCover, N, film, filmRough);
    // the bed seen through water: darker and richer than the dry paint, since the water absorbs what it does not reflect
    vec3 wlBed = albedo;
    albedo = CxWetSoak(albedo, 0.5 * surf) * mix(1.0, 0.45, surf);
    albedo = CxPlugIcePaintAlbedo(albedo, wlBed, wlCover);
}
