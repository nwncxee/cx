// The scene's highlight texture (fxpa_dot02) times the quad's colour, added at alpha -- the engine's
// SetBlendFunc(0, 2) over the display-space frame, unlit and unfogged.
#version 460 core
in vec2 vUV;
in vec4 vColor;
in float vViewZ;
uniform sampler2D uTex;
uniform sampler2D uGlowMask;
uniform vec4 uViewRect;   // the target's viewport: its origin, then 1 / its size (origin and height flipped on a top-down screen), so the depth fetch works under a render scale
uniform vec2 uUnjitter;   // the depth/mask's camera jitter in uv, read back out
uniform float uMaskOn;    // 1 when uGlowMask holds the glowing objects' opaque/cutout silhouette
#include "cx_scenedepth.glsl"
void main()
{
    vec2 uv = (gl_FragCoord.xy - uViewRect.xy) * uViewRect.zw + uUnjitter;
    // DoHighlightGob runs before RenderDynamicGeometry with depth test on: a quad fragment behind the
    // scene surface is hidden, and opaque/cutout geometry of the highlighted object draws over it.
    if (-vViewZ > CxSceneViewZ(uv)) discard;
    float keep = 1.0 - uMaskOn * texture(uGlowMask, uv).a;
    if (keep <= 0.001) discard;
    vec4 t = texture(uTex, vUV);
    frag = vec4(vColor.rgb * t.rgb * (vColor.a * t.a * keep), 0.0);
}
