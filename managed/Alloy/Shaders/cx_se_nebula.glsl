//=============================================================================
//
// cx_se_nebula.glsl
//
// The sky engine's nebula (NEBULA_*): luminous gas behind the stars -- a
// nebula, the Milky Way, the Astral's drifting colour. It lives in the star
// frame, so it rises and sets with the stars.
//
// It is a volume, marched front to back through noise of its own (skyGas,
// cx_se_gas): soft masses stirred into threads, dust drifting in front of the
// glow and hiding what lies behind it, and hearts where young stars light the
// gas from inside -- their colour (NEBULA_COL3) dies away through NEBULA_COL2
// to the cold gas's NEBULA_COL, and the dust round a heart catches its light
// along the edge. NEBULA_BAND gathers it all into a band across the sky.
//
// Its light is in display terms, like the stars', so it reads the same at any
// exposure. The main view reads it from skyNebula, marched at half resolution
// (cx_se_gasview); a probe face marches a few steps of its own.
//=============================================================================

#ifndef CX_SE_NEBULA
#define CX_SE_NEBULA

#include "cx_se_luts.glsl"
#include "cx_se_night.glsl"

uniform sampler3D skyGas;

const float NEBULA_GAIN = 0.8;             // display brightness of the gas at NEBULA 1
const float NEBULA_TILE = 0.3;             // skyGas tiles a radian at NEBULA_SCALE 1: some 4 clouds a tile
const float NEBULA_DEPTH = 0.75;           // how deep the gas is, as a share of its distance
const float NEBULA_DRIFT_HZ = 1.0 / 2400.0; // turns of the drift's loop a second at NEBULA_DRIFT 1
const float NEBULA_DENSE = 9.0;            // the dust's optical depth through all of it at NEBULA_DUST 1

/// The gas toward star-frame direction `ds`: rgb its light (display-linear), a the share of what lies behind it that its
/// dust hides. `pix` is the pixel's angular size, `steps` the march's, `dither` 0..1 where in a step it starts.
vec4 Nebula(vec3 ds, float pix, float time, int steps, float dither)
{
    float f = max(NEBULA_SCALE, 0.05) * NEBULA_TILE;
    float lod = max(log2(pix * f * 128.0), 0.0);
    // the drift: the layers circle through the noise on planes of their own, so the gas roils rather than slides, and
    // come round to where they began as the day does
    float ph = SKY_TAU * SkyLoopCycles(time, NEBULA_DRIFT * NEBULA_DRIFT_HZ);
    vec3 d1 = vec3(0.31, 0.77, 0.13) + vec3(cos(ph), sin(ph), 0.0) * 0.12;
    vec3 d2 = vec3(0.61, 0.17, 0.43) + vec3(0.0, cos(ph), -sin(ph)) * 0.2;

    vec3 axis = vec3(0.0, 0.0, 1.0);
    bool banded = NEBULA_BAND > 0.0 && dot(NEBULA_BAND_AXIS, NEBULA_BAND_AXIS) > 1e-6;
    if (banded)
        axis = normalize(NEBULA_BAND_AXIS);
    float lat = asin(clamp(dot(ds, axis), -1.0, 1.0)) * (180.0 / SKY_PI);
    float hw = 0.5 * NEBULA_BAND;

    float stringy = SkySat(NEBULA_SHAPE.x), contrast = SkySat(NEBULA_SHAPE.y), dusty = SkySat(NEBULA_DUST);
    vec3 c1 = ApplyColorSpace(NEBULA_COL), c2 = ApplyColorSpace(NEBULA_COL2), c3 = ApplyColorSpace(NEBULA_COL3);
    vec3 cd = ApplyColorSpace(NEBULA_DUST_COL);
    float lo = mix(0.2, 0.52, contrast), hi = mix(0.8, 0.82, contrast);

    vec3 L = vec3(0.0);
    float T = 1.0, dt = 1.0 / float(steps);
    for (int i = 0; i < steps; i++)
    {
        float z = (float(i) + dither) * dt;
        vec3 p = ds * (f * (1.0 + NEBULA_DEPTH * z));
        vec4 a = textureLod(skyGas, p + d1, lod);
        vec3 pw = p + (a.rgb - 0.5) * 0.16;
        vec4 b = textureLod(skyGas, pw * 2.7 + d2, lod + 1.4);

        float body = 0.62 * a.r + 0.38 * b.r;
        float m = smoothstep(lo, hi, body);
        if (banded)
        {
            float l = lat + (a.b - 0.5) * hw * 1.6;
            float band = exp(-0.693 * l * l / (hw * hw));
            m = band * (0.25 + 0.9 * m);
        }
        vec4 c = textureLod(skyGas, pw * 7.3 + d1.zxy, lod + 2.9);
        // threads in the mass, finer ones on them
        float thread = pow(b.g, mix(1.2, 2.6, stringy)) * (0.45 + 1.1 * c.g);
        float gas = m * mix(0.45 + 0.9 * b.r * (0.6 + 0.8 * c.r), 0.12 + 3.2 * thread, stringy);

        // a heart: the light of the young stars in it, falling off outward
        float near = a.b + 0.3 * (b.r - 0.5);
        float heart = smoothstep(0.55, 1.0, near), core = smoothstep(0.78, 1.08, near);
        float hot = heart * NEBULA_HEARTS;
        float lean = smoothstep(0.3, 0.66, near + 0.25 * thread);
        vec3 col = mix(c1, c2, lean) * (1.0 - 0.75 * min(hot, 1.0)) + c3 * (hot * 1.7)
                 + mix(c3, vec3(1.0), 0.6) * (core * core * 5.0 * NEBULA_HEARTS);

        // the dust: torn sheets, thickest at the near side of the gas, with an edge the hearts light
        float d = 0.5 * b.b + 0.25 * a.a + 0.3 * b.a + 0.14 * (c.a - 0.4);
        float sheet = smoothstep(0.47, 0.6, d) * smoothstep(0.02, 0.3, m) * dusty;
        float rim = smoothstep(0.4, 0.47, d) * (1.0 - smoothstep(0.47, 0.56, d)) * dusty;
        L += T * dt * (gas * col * (1.0 - 0.85 * sheet) + cd * (rim * m * (0.12 + 3.0 * hot)));
        T *= exp(-sheet * NEBULA_DENSE * dt * mix(1.8, 0.5, z));
    }
    L *= NEBULA * NEBULA_GAIN * 2.0;
    // a soft roll-off, so a heart burns bright without a flat white patch
    float top = max(L.r, max(L.g, L.b));
    L *= 1.0 / (1.0 + 0.35 * top);
    return vec4(L, 1.0 - T);
}

#endif
