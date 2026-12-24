//=============================================================================
// cx_se_const -- sky pass: the frame's constants (skyConst, 16 x 1).
// Light colours at the eye and at the clouds, the sky's ambient and horizon,
// and the exposure and phase scalars -- computed once here, read with one
// texelFetch by every later pass and by the dome (texel map: cx_se_luts).
//=============================================================================
#define CX_SE_WRITING_CONST
#include "cx_se_luts.glsl"
#include "cx_se_bank.glsl"

layout(local_size_x = 8) in;
layout(rgba16f) uniform writeonly image2D skyConst;
layout(rgba32f) uniform readonly image2D skySunSeen;
layout(rgba32f) uniform image2D skyCloudClock;   // the clouds' clock: this frame's SKY_TIME, last frame's, SkyMark, and
                                                 // how many frames in a row nothing the sky is drawn from has changed

/// One number for all the sky is drawn from, the whole block and the view: the same from one frame to the next only
/// when neither moved (24 bits, which a float holds exactly).
float SkyMark()
{
    uint h = 2166136261u;
    for (int i = 0; i < CX_SKY_VEC4S + 4; i++)
    {
        uvec4 u = floatBitsToUint(i < 4 ? cxInvVp[i] : cxSkyV[i - 4]);
        h = (h ^ u.x) * 16777619u;
        h = (h ^ u.y) * 16777619u;
        h = (h ^ u.z) * 16777619u;
        h = (h ^ u.w) * 16777619u;
    }
    return float((h ^ (h >> 24)) & 0xFFFFFFu);
}

/// Cosine-weighted irradiance from the sky above the horizon, off the sky-view LUT.
vec3 Ambient()
{
    vec3 e = vec3(0.0);
    const int AZ = 12, EL = 6;
    for (int j = 0; j < EL; j++)
    {
        // cosine-weighted rings: sin(el) uniform in (0,1)
        float s = (float(j) + 0.5) / float(EL);
        float cel = sqrt(1.0 - s * s);
        for (int i = 0; i < AZ; i++)
        {
            float a = (float(i) + 0.5) / float(AZ) * 2.0 * SKY_PI;
            e += SkyViewRadiance(vec3(sin(a) * cel, cos(a) * cel, s));
        }
    }
    return e * (SKY_PI / float(AZ * EL));
}

vec3 Horizon()
{
    vec3 h = vec3(0.0);
    for (int i = 0; i < 16; i++)
    {
        float a = (float(i) + 0.5) / 16.0 * 2.0 * SKY_PI;
        h += SkyViewRadiance(vec3(sin(a), cos(a), FOG_HORIZON_ELEV));
    }
    return h / 16.0;
}

/// The horizon as the dome composes a clear-air pixel there -- the air under the deck at the sky's exposure
/// and the night's glow, through the shoulder -- so the area's fog meets the sky in its own colour.
/// The clouds' own light (SkyLitAir) is in it, as the dome adds it to the air.
/// shortcut: the air only; scattered cloud along the horizon whitens the real one a little at noon -- the
/// panorama's lowest row is where to average it in if that ever shows.
vec3 FogColour()
{
    vec3 air = SkyUnderDeck(Horizon()) * SkyExposure();
    if (CLOUD_GLOW > 0.0 || CLOUD_UNDERLIGHT > 0.0 || VEINS > 0.0)
        air += SkyLitAir(FOG_HORIZON_ELEV) * CLOUDS;
    if (AURORA > 0.0)
        air += SkyAuroraAir(FOG_HORIZON_ELEV, SkyStarNight());
    air += ApplyColorSpace(NIGHT_GLOW * 0.5) * SkyStarNight();
    if (FOGBANK > 0.0)
    {
        float r0 = SkyEyeR(), high = SkySunDir().z, k = 1.0 - exp(-SkyBankDepth(FOG_HORIZON_ELEV));
        vec3 glow = ApplyColorSpace(NIGHT_GLOW * 0.35) * (SkyLuma(ApplyColorSpace(FOGBANK_COL)) * SkyStarNight());
        air = mix(air, SkyBankLight(Ambient(), SkySunIllum() * SkyLightTrans(r0, high), high, SkyExposure()) + glow, k);
    }
    return Shoulder(air);
}

// A flare comes from the sun's core: a disc whose middle is hidden -- a figure narrower than it standing in front --
// flares little however much of its rim shows. The cells count by a Gaussian of LENS_CORE's width, in disc radii.

/// The sun as the camera sees it, from the cells of its disc the dome stamped last frame: where the light it showed is
/// centred on the screen, the disc's radius there, and the share it showed, weighted to the disc's core (LENS_CORE). A
/// cell with an older stamp was not drawn -- the scene covers it, or it is off the screen -- and shows nothing.
/// `S` and `R` are the sun's direction and radius, `grid` which of skySunSeen's grids is its own.
vec4 LensSun(vec3 S, float R, int grid)
{
    if (S.z < -R)
        return vec4(0.0);
    vec3 side, up;
    SunAxes(S, side, up);
    float last = float((cxFrame - 1) & 0xFFFF), seen = 0.0, cells = 0.0;
    vec2 at = vec2(0.0);
    for (int j = 0; j < SUN_SEEN_GRID; j++)
    for (int i = 0; i < SUN_SEEN_GRID; i++)
    {
        vec2 cell = SunSeenCell(ivec2(i, j));
        if (dot(cell, cell) > 1.0)
            continue;
        float k = exp(-dot(cell, cell) / (2.0 * LENS_CORE * LENS_CORE));
        cells += k;
        vec4 s = imageLoad(skySunSeen, ivec2(i, j + grid * SUN_SEEN_GRID));
        float w = abs(s.g - last) < 0.5 ? s.r * k : 0.0;
        seen += w;
        at += w * cell;
    }
    mat4 vp = inverse(cxInvVp);
    vec4 c = vp * vec4(cxEye + SunSeenDir(S, R, side, up, at / max(seen, 1e-6)) * 1000.0, 1.0);
    vec4 o = vp * vec4(cxEye + S * 1000.0, 1.0);
    vec4 e = vp * vec4(cxEye + SunSeenDir(S, R, side, up, vec2(1.0, 0.0)) * 1000.0, 1.0);
    if (seen <= 0.0 || c.w <= 0.0 || o.w <= 0.0)
        return vec4(0.0);
    float rad = length((e.xy / e.w - o.xy / o.w) * 0.5 * vec2(float(cxView.x) / float(cxView.y), 1.0));
    return vec4(c.xy / c.w * 0.5 + 0.5, rad, seen / cells);
}

void main()
{
    int i = int(gl_GlobalInvocationID.x);
    if (i >= imageSize(skyConst).x)
        return;
    if (i == 0)
    {
        vec4 was = imageLoad(skyCloudClock, ivec2(0));
        float mark = SkyMark();
        imageStore(skyCloudClock, ivec2(0),
                   vec4(SKY_TIME, was.x, mark, cxFresh == 0 && was.z == mark ? min(was.w + 1.0, 65536.0) : 0.0));
    }
    vec3 S = SkySunDir(), M = SkyMoonDir();
    float r0 = SkyEyeR(), rc = SKY_RG + CLOUD_MID_KM;
    vec4 v = vec4(0.0);
    if (i == SKYC_SUN_EYE)        v = vec4(SkySunIllum() * SkyLightTrans(r0, S.z), S.z);
    else if (i == SKYC_MOON_EYE)  v = vec4(SkyMoonIllum() * SkyLuma(SkyLightTrans(r0, M.z)), M.z);
    else if (i == SKYC_AMBIENT)   v = vec4(Ambient(), 1.0);
    else if (i == SKYC_HORIZON)   v = vec4(Horizon(), 1.0);
    else if (i == SKYC_FRAME)     v = vec4(SkyExposure(), SkyDayness(), SkyStarNight(), max(SkyEclipse(), SkySunCover()));
    else if (i == SKYC_SUN_CLOUD) v = vec4(SkySunIllum() * SkyLightTrans(rc, S.z), S.z);
    else if (i == SKYC_MOON_CLOUD) v = vec4(SkyMoonIllum() * SkyLightTrans(rc, M.z), M.z);
    else if (i == SKYC_ZENITH)    v = vec4(SkyViewRadiance(vec3(0.0, 0.0, 1.0)), 1.0);
    else if (i == SKYC_FOG)       v = vec4(FogColour(), 1.0);
    else if (i == SKYC_LENS)      v = LensSun(S, SUN_ANG_RADIUS, 0);
    else
    {
        int k = (i - SKYC_LENS_MORE) % SUN_MORE;
        if (SunMoreGain(k) > 0.0)
        {
            vec3 D = SunMoreDir(k);
            v = i < SKYC_SUN_MORE ? LensSun(D, SunMoreRadius(k), k + 1)
                                  : vec4(SunMoreIllum(k) * SkyLightTrans(r0, D.z), D.z);
        }
    }
    imageStore(skyConst, ivec2(i, 0), v);
}
