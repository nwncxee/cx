#version 460 core
// Per-crown splash pre-pass: evaluates cover landing, scene contact visibility, area wetness map standing
// water, sky horizon tint, clustered lamp lighting, and sun shadow visibility ONCE per crown (instead of
// redundantly across all 6 quad parts x 4 vertices = 24 vertex invocations in cx_wx_spmain).
layout(local_size_x = 64) in;
layout(std430, binding = 15) writeonly buffer CxWxDropsOut { vec4 uSplashOut[]; };

uniform mat4 uView;
uniform mat4 uProj;
uniform vec3 uEye;
uniform int uLit;
uniform vec4 uSplashP;
uniform vec3 uSplashC;
uniform vec2 uSplashV;
uniform sampler2D uCoverDepth;
uniform mat4 uCoverVp;
uniform mat4 uCoverVpInv;
uniform sampler2D uSceneDepth;
uniform int uWxViz;
uniform int uSplashRain;
uniform int uSplashCrowns;
const int CX_FOOT_MAX = 16;
uniform vec4 uFoot[CX_FOOT_MAX];
uniform vec2 uFootW;
#include "cx_wx_map.glsl"
#include "cx_pass.glsl"

vec2 cxClusterXY;
#define CX_CLUSTER_XY cxClusterXY
#define CX_LIGHT_LITE 1
#define CX_LOCAL_NO_DYN 1
#include "cx_wx_hash.glsl"
#include "cx_localshadow.glsl"
#include "cx_lightfrag.glsl"
#include "cx_sunshadow.glsl"
#include "cx_probeshape.glsl"
bool cxWxSkipLocal = false;
float CxWxLocalShadow(int slot, vec3 wp, vec3 l, float r2, float b, float vd, bool dyn)
{
    return cxWxSkipLocal ? 1.0 : CxLocalShadowQ(slot, wp, l, r2, b, vd, dyn);
}
#define CX_WX_LAMPS 1
#define CxLocalShadowQ CxWxLocalShadow
#include "cx_wx_shade.glsl"
#undef CxLocalShadowQ
#include "cx_wx_sky.glsl"
#include "cx_wx_hit.glsl"
#include "cx_wx_spland.glsl"

void main()
{
    uint absCrown = gl_GlobalInvocationID.x;
    if (absCrown >= uint(uSplashCrowns)) return;
    uint rainCrowns = uint(uSplashRain) / uint(CX_SPLASH_PARTS);
    bool foot = absCrown >= rainCrowns;
    uint crown = foot ? absCrown - rainCrowns : absCrown;
    vec3 hc = CxHash3(crown * 2654435761u + 7u);
    float ph = uSplashP.x / uSplashP.y + hc.z;
    float slice = floor(ph);
    float age = fract(ph);
    float gain = 1.0, v0k = 1.0, ringM = CX_SPLASH_RING_M, standing = 0.0;
    vec3 L, up = vec3(0.0, 0.0, 1.0);
    bool alive;
    if (foot)
    {
        vec4 f = uFoot[min(crown / uint(CX_FOOT_CROWNS), uint(CX_FOOT_MAX - 1))];
        vec3 hf = CxHash3(crown * 374761393u + 11u);
        age = (f.w - hf.z * CX_FOOT_STAGGER) / CX_FOOT_LIFE;
        slice = float(crown);
        float fr = CX_FOOT_SPREAD * sqrt(hf.x), fa = hf.y * 6.2831853;
        L = f.xyz + vec3(cos(fa) * fr, sin(fa) * fr, 0.0);
        vec3 n;
        bool onPlane;
        vec3 ground = CxSplashLand(L.xy, n, onPlane);
        if (onPlane && abs(ground.z - L.z) < CX_FOOT_GROUND_M) { L = ground; up = n; }
        vec4 m = CxWetMap(L.xy);
        bool mapped = CxWetMapped(m);
        float wet = mapped ? clamp(m.x * uWxMapXf.w, 0.0, 1.0) * CxWetShelter(m, L.z) : uFootW.x;
        float pool = mapped ? smoothstep(0.0, max(uWxMapP.y, 1e-4), CxWetDepth(m)) : 0.0;
        v0k = mix(CX_FOOT_V0.x, CX_FOOT_V0.y, pool);
        ringM = CX_SPLASH_RING_M * mix(CX_FOOT_RING.x, CX_FOOT_RING.y, pool);
        gain = uFootW.y * smoothstep(CX_FOOT_WET.x, CX_FOOT_WET.y, wet);
        alive = age >= 0.0 && age < 1.0 && gain > 0.0 && uWxViz != CX_SPLASH_FATE_VIZ;
        age = clamp(age, 0.0, 1.0);
    }
    else
    {
        vec3 hp = CxHash3(crown * 374761393u + uint(slice) * 668265263u + 1u);
        float rad = uSplashP.z * sqrt(hp.x);
        float ang = hp.y * 6.2831853;
        vec2 xy = uSplashC.xy - uSplashV * (age * uSplashP.y) + vec2(cos(ang), sin(ang)) * rad;
        bool ok;
        L = CxSplashLand(xy, up, ok);
        float edge = 1.0 - smoothstep(0.75, 1.0, rad / max(uSplashP.z, 1e-3));
        bool inRange = fract(hp.z * 91.7) <= edge;
        if (uWxViz == CX_SPLASH_FATE_VIZ)
        {
            alive = inRange;
            if (cxLandFate == CX_FATE_DRAWN && !CxSplashSeen(L)) cxLandFate = CX_FATE_UNSEEN;
            ringM = CX_SPLASH_FATE_DOT_M;
        }
        else
        {
            alive = ok && inRange && CxSplashSeen(L);
        }
        if (alive)
        {
            vec4 m = CxWetMap(L.xy);
            standing = CxWetMapped(m) ? smoothstep(0.0, max(uWxMapP.y, 1e-4), CxWetDepth(m)) * smoothstep(0.9, 0.98, up.z) : 0.0;
        }
    }
    vec3 lampDir = vec3(0.0, 0.0, 1.0), lamps = vec3(0.0), skyLow = vec3(0.0);
    float sunVis = 1.0;
    if (!alive)
    {
        gain = 0.0;
    }
    else if (uWxViz == CX_SPLASH_FATE_VIZ)
    {
        lamps = cxLandFate;
    }
    else
    {
        vec3 toEye = uEye - L;
        vec3 low = vec3(-toEye.xy, 0.0);
        low = dot(low, low) > 1e-8 ? normalize(low) : vec3(1.0, 0.0, 0.0);
        skyLow = CxWxSky(low);
        if (uLit != 0)
        {
            vec4 cv = uView * vec4(L, 1.0);
            vec4 cc = uProj * cv;
            cxClusterXY = (cc.xy / max(cc.w, 1e-3) * 0.5 + 0.5) * vec2(uGrid.xy);
            cxWxSkipLocal = dot(toEye, toEye) > 14.0 * 14.0;
            lamps = CxWxLampsDir(L + up * 0.03, max(-cv.z, 1e-3), lampDir);
            sunVis = CxSunShadow(L + up * 0.03, uAreaDir, 1.0, 1.0);
        }
    }
    float seed = 0.4 + 0.6 * fract(hc.x * 7.31);
    uint at = absCrown * 6u;
    uSplashOut[at]      = vec4(L, age);
    uSplashOut[at + 1u] = vec4(up, gain);
    uSplashOut[at + 2u] = vec4(lamps, standing);
    uSplashOut[at + 3u] = vec4(lampDir, sunVis);
    uSplashOut[at + 4u] = vec4(skyLow, ringM);
    uSplashOut[at + 5u] = vec4(v0k, seed, slice, hc.y);
}
