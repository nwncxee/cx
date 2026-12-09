#version 460 core
// Fullscreen radial reveal sweeping from the captured pre-change screen into the live new-theme frame.
layout(binding = 0) uniform sampler2D uSnap;
uniform vec4 uWave;    // xy = origin px (top-left), z = radius px, w = feather px
uniform vec4 uGlow;    // rgb = accent colour, a = glow strength (0..1)
uniform vec2 uView;    // viewport size in px
in vec2 vUV;
out vec4 oColor;
void main()
{
    vec2 uv = vec2(vUV.x, 1.0 - vUV.y);
    vec2 px = uv * uView;
    float d = length(px - uWave.xy);
    float f = max(uWave.w, 1.0);
    float mask = smoothstep(uWave.z - f, uWave.z + f, d);
    float band = (d - uWave.z) / f;
    float ring = exp(-band * band * 2.5) * uGlow.a;
    vec3 snap = texture(uSnap, uv).rgb;
    float a = clamp(mask + ring, 0.0, 1.0);
    vec3 col = a > 1e-4 ? (snap * mask + uGlow.rgb * ring) / a : vec3(0.0);
    oColor = vec4(col, a);
}
