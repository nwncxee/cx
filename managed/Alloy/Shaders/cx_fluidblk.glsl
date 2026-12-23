// Shared GPU fluid simulation uniform block (UboSlots.Fluid = 6) and clipmap sampling helpers.
// Read by cx_flobs_cs, cx_flfft_init_cs, cx_flfft_spec_cs, cx_flfft_pack_cs, cx_flns_adv_cs,
// cx_flns_div_cs, cx_flns_prj_cs, cx_flrip_cs, cx_flpart_cs, cx_flpart_vs, cx_flwater_vs, and cx_flwater_fs.
#ifndef CX_FLUID_BLOCK
#define CX_FLUID_BLOCK

const int   CX_FLUID_MAX_MOVERS     = 16;
const int   CX_FLUID_MAX_WATERFALLS = 8;
const float CX_FL_OBS_Z_BELOW     = 6.0;
const float CX_FL_OBS_Z_ABOVE     = 10.0;
const float CX_FL_OBS_SLAB_ABOVE  = 0.60;
const float CX_FL_WALL_HEIGHT_MAX = 6.375;
const float CX_FL_OBS_RES         = 512.0;
const float CX_FL_HULL_RES        = 1024.0;
const float CX_FL_HULL_CAP_STEP   = 0.05;

layout(std140, binding = 6) uniform CxFluid
{
    vec4  uFlOrigin;      // xy = ripple clipmap min XY (m), z = span (m), w = 1/span
    vec4  uFlTime;        // x = substep dt (s), y = total sim time (s), z = cellSize (m), w = rainRate (0..1)
    vec4  uFlShift;       // xy = clipmap shift in texels, z = gridSize, w = 1/gridSize
    vec4  uFlWind;        // xy = unit wind dir, z = wind speed (0..4), w = waveHeightScale
    vec4  uFlLook;        // x = clarity, y = caustics, z = foam, w = splashStrength
    ivec4 uFlCounts;      // x = moverCount, y = particleCap, z = flags (bit 0=reset, bit 1=splashesOn, bit 2=fftReady, bit 3=obsReady, bit 4=fftReset, bit 5=nsReady), w = frameSeed
    vec4  uFlOcean;       // x = L0 (48.0 m), y = L1 (9.0 m), z = chopScale (1.15), w = refWaterZ (m)
    vec4  uFlObsBounds;   // xy = obstacle/depth map min XY (m), z = obsSpan (128.0 m), w = 1/obsSpan
    vec4  uFlRiver;       // xy = focus river world velocity (m/s), z = turbulence, w = foamMult
    vec4  uFlMoverPos[16];
    vec4  uFlMoverVel[16];
    ivec4 uFlFallCtrl;    // x = waterfall count (0..8), y = smooth focusX bits, z = smooth focusY bits, w = hasFocus
    vec4  uFlFallSeg[8];  // xy = plunge p0 (m), zw = plunge p1 (m)
    vec4  uFlFallMeta[8]; // x = topZ (m), y = botZ (m), z = outDir.x, w = outDir.y
    vec4  uFlViscBox;     // xy = min XY (m), zw = max XY (m) of the focus viscous water body (cx_fluid_viscosity)
    vec4  uFlVisc;        // x = that body's viscosity (0 = water .. 1 = syrup), yzw unused
};

/// Closest point on 2D line segment [a, b] to p, returning parameter t in [0, 1].
vec2 CxFlClosestOnSeg(vec2 p, vec2 a, vec2 b, out float segT)
{
    vec2 ab = b - a;
    float ab2 = dot(ab, ab);
    segT = ab2 > 1e-6 ? clamp(dot(p - a, ab) / ab2, 0.0, 1.0) : 0.0;
    return a + ab * segT;
}

/// How much of a projectile's or a blow's wake reaches the water, by its height over the surface (m, below is
/// negative). A swing or a hit is emitted at chest height and a bolt flies there, so the air they push carries over a
/// metre down, as it does on stock water.
float CxFluidWakeGate(float zRel)
{
    return (1.0 - smoothstep(0.35, 1.35, zRel)) * (1.0 - smoothstep(1.2, 2.2, -zRel));
}

/// World XY (metres) to local interactive ripple clipmap UV in [0, 1].
vec2 CxFluidUv(vec2 worldXY)
{
    return (worldXY - uFlOrigin.xy) * uFlOrigin.w;
}

/// Continuous live focus XY (for smooth, snap-free radial clipmap fades).
vec2 CxFluidSmoothCenter()
{
    if (uFlFallCtrl.w != 0)
        return vec2(intBitsToFloat(uFlFallCtrl.y), intBitsToFloat(uFlFallCtrl.z));
    return uFlOrigin.xy + vec2(0.5 * uFlOrigin.z);
}

/// Smooth circular radial taper centered on the live focus XY so underlying 2 m clipmap snaps
/// occur strictly outside rOuter (weight = 0.000) with zero visible range stutter.
float CxFluidEdgeMask(vec2 uv)
{
    vec2 lo = smoothstep(vec2(0.0), vec2(0.04), uv);
    vec2 hi = smoothstep(vec2(0.0), vec2(0.04), vec2(1.0) - uv);
    float boxSafe = lo.x * lo.y * hi.x * hi.y;
    if (boxSafe <= 1e-4) return 0.0;
    vec2 worldXY = uFlOrigin.xy + uv * uFlOrigin.z;
    float halfSpan = 0.5 * uFlOrigin.z;
    float rOuter = min(max(halfSpan - 5.0, halfSpan * 0.65), 45.0);
    float rInner = max(rOuter - 10.0, halfSpan * 0.35);
    float d = length(worldXY - CxFluidSmoothCenter());
    return (1.0 - smoothstep(rInner, rOuter, d)) * boxSafe;
}

/// World XY (metres) to 128 m area/camera obstacle & water-depth map UV in [0, 1].
vec2 CxFluidObsUv(vec2 worldXY)
{
    return (worldXY - uFlObsBounds.xy) * uFlObsBounds.w;
}

/// Smooth border taper for the 128 m obstacle/depth map (~13 m gentle fade at the far 64 m rim).
float CxFluidObsMask(vec2 uv)
{
    vec2 lo = smoothstep(vec2(0.0), vec2(0.10), uv);
    vec2 hi = smoothstep(vec2(0.0), vec2(0.10), vec2(1.0) - uv);
    return lo.x * lo.y * hi.x * hi.y;
}

/// Sample interactive ripple/wake clipmap uFlSim (R=h, G=vh, B=foam, A=energy) at worldXY, masked to 0 at clipmap edges.
vec4 CxFluidRead(sampler2D sim, vec2 worldXY, out float edge)
{
    vec2 uv = CxFluidUv(worldXY);
    edge = CxFluidEdgeMask(uv);
    if (edge <= 1e-4) return vec4(0.0);
    return textureLod(sim, clamp(uv, vec2(0.002), vec2(0.998)), 0.0) * edge;
}

#endif
