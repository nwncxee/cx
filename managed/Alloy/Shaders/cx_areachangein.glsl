// What the area change's look (cx_areachange) is handed, and the two pictures it may read. Screen positions run 0 to 1
// from the top left; positions in an area are metres from the player character, z up.
layout(binding = 0) uniform sampler2D uOldTex;
layout(binding = 1) uniform sampler2D uOldDepth;
layout(binding = 2) uniform sampler2D uNewTex;
layout(binding = 3) uniform sampler2D uNewDepth;
uniform mat4 uOldInvVp;    // clip to world, each picture's own camera
uniform mat4 uNewInvVp;
uniform vec4 uOldAt;       // xyz = the player
uniform vec4 uNewAt;
uniform vec4 uWhen;        // seconds since the old area was left, leave, arrive, progress
uniform vec4 uHow;         // aspect, seed, opacity, style
/// Which stock look the player picked (CxAreaChange.style).
const int CX_AREA_MIST = 1, CX_AREA_TILES = 2, CX_AREA_SKETCH = 3, CX_AREA_EMBERS = 4, CX_AREA_FADE = 5;
/// One pixel of the picture shown between two areas.
struct CxAreaChange
{
    vec2 uv;         // where on the screen, 0 to 1 from the top left
    float aspect;    // the screen's width over its height
    float time;      // seconds since the old area was left
    float leave;     // 0 to 1 over the first half second
    float arrive;    // 0 until the new area can be drawn, then 0 to 1 in half a second
    float progress;  // the loading bar, 0 to 1
    float seed;      // 0 to 1, another number for every area change
    int style;       // the stock look the player picked, a CX_AREA_ number; CX_AREA_FADE asks for nothing that moves
};
/// The area being left, as the player last saw it, without the interface.
vec3 CxAreaOld(vec2 uv) { return textureLod(uOldTex, uv, 0.0).rgb; }
/// The area being entered, as it is now. Black until arrive is above 0.
vec3 CxAreaNew(vec2 uv) { return uWhen.z > 0.0 ? textureLod(uNewTex, uv, 0.0).rgb : vec3(0.0); }
vec4 CxAreaAt(sampler2D depth, mat4 invVp, vec3 player, vec2 uv)
{
    vec2 at = clamp(vec2(uv.x, 1.0 - uv.y), 0.0, 1.0);
    float z = textureLod(depth, at, 0.0).r;   // reversed: 0 is the far plane
    vec4 h = invVp * vec4(at * 2.0 - 1.0, max(z, 1e-5), 1.0);
    return vec4(h.xyz / h.w - player, z > 0.0 ? 1.0 : 0.0);
}
/// What the pixel at uv shows: its place in metres from the player, and 1, or 0 for the sky.
vec4 CxAreaOldAt(vec2 uv) { return CxAreaAt(uOldDepth, uOldInvVp, uOldAt.xyz, uv); }
vec4 CxAreaNewAt(vec2 uv) { return uWhen.z > 0.0 ? CxAreaAt(uNewDepth, uNewInvVp, uNewAt.xyz, uv) : vec4(0.0); }
