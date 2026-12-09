#version 460 core
// The reflection's own history, independent of TAA: this frame's resolve (cx_ssrres_f) blended over last frame's
// result, reprojected by the point the reflection SHOWS -- along the view ray, as far again past the surface as the
// hit lies -- so a reflection keeps its place under a moving camera where the surface's own reprojection smears it.
// The history is clamped to this frame's 3x3 neighbourhood, and with none (a reset, off-screen) the resolve shows
// alone. Out: the new history, and the same correction added onto the frame under ONE/ONE.
layout(location = 0) out vec4 hist;
layout(location = 1) out vec4 frag;
uniform sampler2D uRes;      // this frame's resolve: rgb = the correction, a = the hit's distance (0 = the surface)
uniform sampler2D uHist;     // last frame's history
uniform sampler2D uDepth;    // the frame depth
uniform mat4 uInvProj, uPrevVpView;
uniform int uHistOn;         // 1 when uHist holds last frame's
// cx.shader slot "tblend": the frame's colour chain (half size), this frame's view-projection and inverse view, and
// whether this is a capture. This pass binds no pass block: cx.shader parameters arrive as loose uCxPlug.
uniform sampler2D uColor;
uniform mat4 uCurVp, uInvView;
uniform int uCapture;
#define CX_PLUG_LOOSE 1
uniform vec4 uCxPlug[16];   // the loose parameters: a CX_PLUG_LOOSE stage declares them, cx_plug_params.glsl only names them
#include "cx_plug_tblend.glsl"
/// The share of this frame's resolve in the blend: an eighth-ish converges the trace's noise in a few frames.
const float CX_SSR_BLEND = 0.15;
void main()
{
    ivec2 px = ivec2(gl_FragCoord.xy), lim = textureSize(uRes, 0) - 1;
    vec4 cur = texelFetch(uRes, px, 0);
    if (uHistOn == 0 && cur.rgb == vec3(0.0)) discard;
    vec3 res = cur.rgb;
    if (uHistOn != 0)
    {
        vec3 mn = cur.rgb, mx = cur.rgb;
        const ivec2 card[4] = ivec2[4](ivec2(-1, 0), ivec2(1, 0), ivec2(0, -1), ivec2(0, 1));
        const ivec2 diag[4] = ivec2[4](ivec2(-1, -1), ivec2(1, -1), ivec2(-1, 1), ivec2(1, 1));
        for (int i = 0; i < 4; i++)
        {
            vec3 c = texelFetch(uRes, clamp(px + card[i], ivec2(0), lim), 0).rgb;
            mn = min(mn, c); mx = max(mx, c);
        }
        // Fast reject on dry/matte pixels without fetching the four diagonal neighbours.
        if (cur.a <= 0.0 && mn == vec3(0.0) && mx == vec3(0.0)) discard;
        for (int i = 0; i < 4; i++)
        {
            vec3 c = texelFetch(uRes, clamp(px + diag[i], ivec2(0), lim), 0).rgb;
            mn = min(mn, c); mx = max(mx, c);
        }
        // uniform neighbourhood (all zero on matte pixels): clamping any history yields mn == cur.rgb
        if (any(notEqual(mn, mx)))
        {
            float depth = texelFetch(uDepth, px, 0).r;
            if (depth > 0.0)
            {
                vec2 uv = (vec2(px) + 0.5) / vec2(lim + 1);
                vec4 v = uInvProj * vec4(uv * 2.0 - 1.0, depth, 1.0);
                v.xyz /= v.w;
                float d = length(v.xyz);
                vec4 c = uPrevVpView * vec4(v.xyz * ((d + max(cur.a, 0.0)) / max(d, 1e-4)), 1.0);
                vec2 huv = c.xy / c.w * 0.5 + 0.5;
                if (c.w > 0.0 && all(greaterThanEqual(huv, vec2(0.0))) && all(lessThanEqual(huv, vec2(1.0))))
                    res = mix(clamp(textureLod(uHist, huv, 0.0).rgb, mn, mx), cur.rgb, CX_SSR_BLEND);
            }
        }
    }
    hist = vec4(res, 0.0);
    if (any(isnan(hist)) || any(isinf(hist)) || hist.rgb == vec3(0.0)) discard;
    frag = hist;
    vec3 add = uCapture != 0 ? vec3(0.0) : CxPlugTileBlend(px, vec2(lim + 1));
    if (!any(isnan(add)) && !any(isinf(add))) frag.rgb += add;
}
