// Area border tile treatment (alloy.borderfade):
//   uBorderBox.xy = playable area world XY extent (m), [0, extent.x] x [0, extent.y]
//   uBorderBox.z  = 0 off (self-filled pass blocks / bake), 1 vanilla flat darkening, 2 smooth context-aware recession
//   uBorderBox.w  = 1 interior / no-skybox / blind (dark tabletop framing), 0 exterior with skybox (aerial recession)
//   uBorderColor.rgb = vanilla AurGetTileColor() (0.5 * display-space area diffuse)
#ifndef CX_BORDER
#define CX_BORDER

// bit 23 of DrawRecord.pbr.w: area border ring tile (TileData->border != 0, _Edge.2da ring). Exact in float32.
const int CX_SLOT_BORDER = 8388608;

/// Euclidean distance in metres outside the playable area rectangle [0, uBorderBox.x] x [0, uBorderBox.y].
float CxBorderDist(vec3 world)
{
    if (uBorderBox.x <= 0.0 || uBorderBox.y <= 0.0) return 0.0;
    vec2 over = max(max(-world.xy, world.xy - uBorderBox.xy), vec2(0.0));
    return length(over);
}

/// Sine-free 2D hash in [0, 1] for low-frequency outer-ring macro variation.
float CxBorderHash(vec2 p)
{
    p = fract(p * vec2(0.1031, 0.1030));
    p += dot(p, p.yx + 33.33);
    return fract((p.x + p.y) * p.x);
}

/// Smooth low-frequency 2D value noise in [0, 1].
float CxBorderNoise(vec2 p)
{
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 u = f * f * (3.0 - 2.0 * f);
    return mix(mix(CxBorderHash(i), CxBorderHash(i + vec2(1.0, 0.0)), u.x),
               mix(CxBorderHash(i + vec2(0.0, 1.0)), CxBorderHash(i + vec2(1.0, 1.0)), u.x), u.y);
}

/// Border shading multipliers for lit terrain/tiles and grass:
///   shadeMul multiplies material diffuse & ambient;
///   specMul  damps specular & IBL reflection contrast on border tiles;
///   haze     adds gentle aerial recession into the horizon/fog colour.
void CxBorderTerms(vec3 world, out vec3 shadeMul, out float specMul, out float haze)
{
    if (uBorderBox.z < 1.5)
    {
        shadeMul = uBorderColor.rgb;
        specMul = 1.0;
        haze = 0.0;
        return;
    }
    float d = CxBorderDist(world);
    // Start smoothly right at the playable boundary (0..2.5m) so area edges and transition triggers read clearly
    // at a glance without vanilla's razor-sharp 1-pixel step, then deepen into the horizon/void across outer rings.
    float tEdge = smoothstep(0.0, 2.5, d);
    float tMid = smoothstep(1.5, 14.0, d);
    float tFar = smoothstep(8.0, 45.0, d);
    float indoors = uBorderBox.w;
    float inDim = mix(1.0, 0.38, tEdge) * mix(1.0, 0.50, tMid) * mix(1.0, 0.42, tFar);
    float outDim = mix(1.0, 0.56, tEdge) * mix(1.0, 0.78, tMid) * mix(1.0, 0.85, tFar);
    float shade = mix(outDim, inDim, indoors);
    // Subtle ~28.5m wavelength variation strictly on outer rings (tFar) to soften replayed border strips.
    shade *= 1.0 + (CxBorderNoise(world.xy * 0.035) - 0.5) * (0.14 * tFar);
    shadeMul = vec3(shade);
    specMul = mix(1.0, mix(0.35, 0.12, indoors), tEdge) * mix(1.0, 0.30, tFar);
    float outHaze = uFogParams.x > 0.0
        ? (0.14 * tEdge + 0.16 * tMid + 0.36 * tFar)
        : (0.08 * tEdge + 0.10 * tMid + 0.24 * tFar);
    float inHaze = uFogParams.x > 0.0 ? (0.08 * tMid + 0.18 * tFar) : 0.0;
    haze = mix(outHaze, inHaze, indoors);
}

/// Border shading terms for water in smooth recession mode: indoors dims with the surrounding room,
/// outdoors applies a gentle edge dim so the playable shoreline reads clearly and recedes into horizon haze.
void CxBorderWaterTerms(vec3 world, out float dimMul, out float haze)
{
    float d = CxBorderDist(world);
    float tEdge = smoothstep(0.0, 2.5, d);
    float tMid = smoothstep(1.5, 14.0, d);
    float tFar = smoothstep(8.0, 45.0, d);
    float indoors = uBorderBox.w;
    float inDim = mix(1.0, 0.38, tEdge) * mix(1.0, 0.50, tMid) * mix(1.0, 0.42, tFar);
    float outDim = mix(1.0, 0.78, tEdge);
    dimMul = mix(outDim, inDim, indoors);
    float outHaze = uFogParams.x > 0.0
        ? (0.14 * tEdge + 0.16 * tMid + 0.36 * tFar)
        : (0.08 * tEdge + 0.10 * tMid + 0.24 * tFar);
    float inHaze = uFogParams.x > 0.0 ? (0.08 * tMid + 0.18 * tFar) : 0.0;
    haze = mix(outHaze, inHaze, indoors);
}

/// Blend linear lit colour toward the area's horizon/fog target by the border haze share.
vec3 CxBorderHaze(vec3 lin, float haze)
{
    if (haze <= 0.0) return lin;
    vec3 target = uFogParams.x > 0.0
        ? mix(uFogColor.rgb, uFogSkyColor, uFogSky.x * 0.65)
        : uFogSkyColor;
    return mix(lin, target, haze);
}

#endif
