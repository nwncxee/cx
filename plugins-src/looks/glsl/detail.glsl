// looks: surface detail on plain textures (cx.shader slot "detail", lit stage). A plain lit surface with no map of its
// own takes a gentle bump from its diffuse's brightness. Never a cutout (its edges would bump), a PLT or a creature's
// skin (faces would crater), a content pair, an env-alpha material or a capture. CX_PLUG_LOOKLIT.x is its strength.
#include "cx_plug_params.glsl"
#define CX_DETAIL_SLOPE 4.0     // height slope per unit of luminance step at full strength
#define CX_DETAIL_FADE 1.5      // texels per pixel at which the bump has faded out

vec3 CxPlugDetail(vec3 N, vec2 uv, vec2 tapDx, vec2 tapDy, vec3 dp1, vec3 dp2, vec2 du1, vec2 du2, int feat, int slots, int draw)
{
    float s = CX_PLUG_LOOKLIT.x;
    if (s <= 0.0 || feat != 0 || uAlphaCut >= 0.0 || uCapture != 0 || (slots & CX_SLOT_ENV) != 0 || CxPltOn(draw)) return N;
    vec2 texel = 1.0 / vec2(textureSize(uTex, 0));
    // texels per pixel: the bump fades out as a texel shrinks under a pixel, where it would only shimmer
    float px = max(length(tapDx / texel), length(tapDy / texel));
    float k = s * CX_DETAIL_SLOPE * clamp(CX_DETAIL_FADE - px, 0.0, 1.0);
    if (k <= 0.0) return N;
    vec3 T, B;
    float inv = CxCotangentFrame(N, dp1, dp2, du1, du2, T, B);
    const vec3 lw = vec3(0.2126, 0.7152, 0.0722);
    float h0 = dot(textureGrad(uTex, uv, tapDx, tapDy).rgb, lw);
    float hu = dot(textureGrad(uTex, uv + vec2(texel.x, 0.0), tapDx, tapDy).rgb, lw);
    float hv = dot(textureGrad(uTex, uv + vec2(0.0, texel.y), tapDx, tapDy).rgb, lw);
    return normalize(mat3(T * inv, B * inv, N) * normalize(vec3((h0 - hu) * k, (h0 - hv) * k, 1.0)));
}
