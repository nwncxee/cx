// The stock GUI colour pipeline (fst/fstc/fs over inc_standard): texture, vertex colour and globalColor are
// taken to linear, multiplied and re-encoded -- so display = globalColor * vcolor * texture, alpha multiplied straight.
// The records hold the engine's sRGB caches; its uniforms went through GetColorSpaceFromSRGB @0x55db30 (rgb ^ 2.2),
// hence the GuiLin on globalColor and the material. Lit draws (the model view, the compass) take the engine's fixed key light, or a server's when the record says so.
in vec2 vUv;
in vec4 vColor;
in vec3 vNrm;
in vec3 vPos;
flat in int vRec;
layout(std430, binding = 8) readonly buffer CxGuiBuf { vec4 uGui[]; };
layout(binding = 0) uniform sampler2D uTex;
layout(binding = 12) uniform sampler2D uEnvMap;   // the environment map a part reflects (TextureSlots.GuiEnv)
layout(binding = 19) uniform sampler2D uPltPal;
uniform int uGamma;   // GAMMA_CORRECTION: the engine's ApplyColorSpace/RevertColorSpace pair is live
out vec4 frag;

// CX-120: a PLT icon. An item's icon texture is a PAIR texture -- intensity in R, layer in G -- and its
// colour is master[row[layer]][intensity], the same lookup cx_plt.glsl performs for the world. Drawn without
// it the pair data IS the picture: the solid red cloak in the native Examine panel (user-shots/22.png).
// The rows live in this record rather than in CxPltBuf because a GUI record is not a world record slot, and
// the resolve is level 0 only: a GUI icon is drawn at its own size, never minified.
float GuiPltRow(int r, int layer)
{
    return layer < 4  ? uGui[r + 14][layer]
         : layer < 8  ? uGui[r + 15][layer - 4]
         : layer == 8 ? uGui[r + 13].z : uGui[r + 13].w;
}

vec4 GuiPltTexel(int r, int flags, ivec2 p, ivec2 dim)
{
    ivec2 q = clamp(p, ivec2(0), dim - 1);
    vec2 rg;
    if ((flags & 1024) != 0)
    {
        uint slot = uint(max(uGui[r + 10].w, 0.0) + 0.5);
        rg = texelFetch(sampler2D(uvec2(slot, 0u)), q, 0).rg;
    }
    else
        rg = texelFetch(uTex, q, 0).rg;
    int layer = min(int(rg.g * 255.0 + 0.5), 9);
    return texelFetch(uPltPal, ivec2(int(rg.r * 255.0 + 0.5), int(GuiPltRow(r, layer))), 0);
}

// Bilinear over RESOLVED colours: the pair texture itself must never be filtered, because the mean of two
// layer indices is a third layer.
vec4 GuiPlt(int r, int flags, vec2 uv)
{
    ivec2 dim;
    if ((flags & 1024) != 0)
    {
        uint slot = uint(max(uGui[r + 10].w, 0.0) + 0.5);
        dim = max(textureSize(sampler2D(uvec2(slot, 0u)), 0), ivec2(1));
    }
    else
        dim = max(textureSize(uTex, 0), ivec2(1));
    vec2 t = uv * vec2(dim) - 0.5;
    vec2 f = fract(t);
    ivec2 p = ivec2(floor(t));
    return mix(mix(GuiPltTexel(r, flags, p + ivec2(0, 0), dim), GuiPltTexel(r, flags, p + ivec2(1, 0), dim), f.x),
               mix(GuiPltTexel(r, flags, p + ivec2(0, 1), dim), GuiPltTexel(r, flags, p + ivec2(1, 1), dim), f.x), f.y);
}

vec3 GuiLin(vec3 c) { return uGamma != 0 ? sign(c) * pow(abs(c), vec3(2.2)) : c; }
vec3 GuiEnc(vec3 c) { return uGamma != 0 ? sign(c) * pow(abs(c), vec3(0.45454545)) : c; }

// inc_envmap.shd CalculateEnvironmentTexCoords, verbatim: the engine's own framing of its env textures.
vec2 GuiEnvCoords(vec3 n, vec3 pos)
{
    vec2 e = n.xy / (1.0 + abs(n.z));
    e += 0.5 * (pos.xy / (-pos.z + 0.2));
    return 0.5 * e + vec2(0.5, 0.25);
}

// An env-mapped part's texture alpha is its reflectivity (inc_standard.shd, the vertex-lit path a GUI scene takes): the
// colour is mix(texture, environment texel, 1 - alpha) before the light. A part whose object names no map (or one that does
// not load) takes the grey bake instead.
vec3 GuiEnvTexel(vec3 n)
{
    int r = vRec * 16;
    int flags = int(uGui[r + 13].x);
    vec2 uv = GuiEnvCoords(n, vPos);
    vec3 rgb;
    if ((flags & 2048) != 0)
    {
        uint slot = uint(max(uGui[r + 12].w, 0.0) + 0.5);
        rgb = texture(sampler2D(uvec2(slot, 0u)), uv).rgb;
    }
    else
        rgb = texture(uEnvMap, uv).rgb;
    return GuiLin(rgb);
}

vec4 GuiSampleTex(int r, int flags, vec2 uv)
{
    if ((flags & 1024) != 0)
    {
        uint slot = uint(max(uGui[r + 10].w, 0.0) + 0.5);
        return texture(sampler2D(uvec2(slot, 0u)), uv);
    }
    return texture(uTex, uv);
}

// The draw's surface texel. FlagSolidTexel: the alpha is never opacity. An env-mapped part with a map to reflect spends
// it as reflectivity in GuiShade; any other takes the engine's env-off bake (rgb = mix(env grey, rgb, a), then a = 1;
// cx_ownlit_head.glsl's CX_ENV_GREY).
vec4 GuiTexel(int r, int flags, out float envLevel)
{
    vec4 t = (flags & 32) != 0 ? GuiPlt(r, flags, vUv)
           : (flags & 1) != 0  ? GuiSampleTex(r, flags, vUv) : vec4(1.0);
    envLevel = 1.0 - t.a;
    if ((flags & 64) != 0 && (flags & 768) != 768) { t.rgb = mix(vec3(0.666667), t.rgb, t.a); t.a = 1.0; }
    else if ((flags & 64) != 0) t.a = 1.0;
    return t;
}

// The light a lit draw's surface takes, ambient plus diffuse and still linear, and its one directional light: a
// server's (the record's direction and colour lanes), else the engine's fixed key, whose directional share is 0.75.
vec3 GuiLight(int r, int flags, vec3 un, bool nrm, out vec3 keyDir, out vec3 keyCol)
{
    if ((flags & 128) != 0)
    {
        keyDir = normalize(uGui[r + 9].xyz);
        keyCol = uGui[r + 11].rgb;
        float k = nrm ? max(dot(un, keyDir), 0.0) : 1.0;
        return uGui[r + 10].rgb + keyCol * k;
    }
    keyDir = normalize(vec3(0.35, 0.5, 0.8));
    keyCol = vec3(0.75);
    float k = nrm ? max(dot(un, keyDir), 0.0) : 1.0;
    return GuiLin(uGui[r + 10].rgb) * 0.3 + GuiLin(uGui[r + 11].rgb) * (0.25 + 0.75 * k);
}

// A lit surface colour off its light: the server's light adds the emissive after the albedo, the fixed key under it.
vec3 GuiLitColour(int r, int flags, vec3 albedo, vec3 lit)
{
    vec3 emi = GuiLin(uGui[r + 12].rgb);
    return (flags & 128) != 0 ? albedo * lit + emi : albedo * (lit + emi);
}

// A linear surface colour under the draw's light or its globalColor, still linear.
vec4 GuiShade(int r, int flags, vec3 albedo, float alpha, float envLevel, vec3 n)
{
    if ((flags & 4) != 0)
    {
        bool nrm = dot(n, n) > 1e-8;
        vec3 un = nrm ? normalize(n) : vec3(0.0, 0.0, 1.0);
        vec3 keyDir, keyCol;
        vec3 lit = GuiLight(r, flags, un, nrm, keyDir, keyCol);
        if ((flags & 768) == 768) albedo = mix(albedo, GuiEnvTexel(un), envLevel);
        return vec4(GuiLitColour(r, flags, albedo, lit), alpha * uGui[r + 11].a);
    }
    vec4 g = uGui[r + 9];
    vec4 vc = (flags & 2) != 0 ? vec4(GuiLin(vColor.rgb), vColor.a) : vec4(1.0);
    return vec4(vc.rgb * GuiLin(g.rgb) * albedo, vc.a * g.a * alpha);
}
