// The blood on a weapon that struck (cx_core::alloy::sims::spill::blades), in the weapon's own space so that it stays where it
// is as the weapon moves. A blade runs along y from the hand, so it is bloodiest at its far end. What is fresh is wet and bright,
// what is old is dark and dull; light goes through either as through the film on the ground (cx_spill_lit).
float CxBladeHash(vec3 p)
{
    p = fract(p * 0.1031);
    p += dot(p, p.zyx + 31.32);
    return fract((p.x + p.y) * p.z);
}
float CxBladeNoise(vec3 p)
{
    vec3 i = floor(p), f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    vec4 a = vec4(CxBladeHash(i), CxBladeHash(i + vec3(1, 0, 0)), CxBladeHash(i + vec3(0, 1, 0)), CxBladeHash(i + vec3(1, 1, 0)));
    vec4 b = vec4(CxBladeHash(i + vec3(0, 0, 1)), CxBladeHash(i + vec3(1, 0, 1)), CxBladeHash(i + vec3(0, 1, 1)), CxBladeHash(i + vec3(1, 1, 1)));
    vec4 c = mix(a, b, f.z);
    return mix(mix(c.x, c.y, f.x), mix(c.z, c.w, f.x), f.y);
}
// word: the record's (Blades::word), over 0. What a thin edge covers little of it changes little of, the shine too: a rim is
// never brighter than the steel or the blood it lies between.
void CxBladeBlood(int word, mat4 model, vec3 world, bool physical, inout vec3 albedo, inout float spec, inout vec3 shines,
                  inout float metal, inout float rough, inout float film, inout float filmRough, inout float fresnel)
{
    float much = float((word >> 4) & 31) / 31.0, fresh = float((word >> 9) & 31) / 31.0;
    vec3 tint = CxLinear(vec3(float((word >> 14) & 15) / 15.0, float((word >> 18) & 7) / 7.0, float((word >> 21) & 7) / 7.0));
    mat3 turn = mat3(model);
    vec3 at = (world - model[3].xyz) * turn / max(vec3(dot(turn[0], turn[0]), dot(turn[1], turn[1]), dot(turn[2], turn[2])), vec3(1e-8));
    float cover = much * mix(0.25, 1.0, smoothstep(-0.12, 0.35, at.y));
    // smears drawn out along the blade, and spatter
    float smear = 0.62 * CxBladeNoise(at * vec3(34.0, 11.0, 34.0)) + 0.38 * CxBladeNoise(at * vec3(90.0, 37.0, 90.0) + 7.3);
    float spot = CxBladeNoise(at * 125.0 + 3.1);
    float from = mix(0.80, 0.38, cover), lies = smoothstep(from, from + 0.05, smear);
    lies = max(lies, 0.9 * smoothstep(0.0, 0.06, spot - mix(0.98, 0.70, cover)));
    if (lies <= 0.0) return;
    float mm = lies * (0.09 + 0.8 * smoothstep(from + 0.03, from + 0.34, smear));
    tint *= mix(vec3(0.42, 0.36, 0.34), vec3(1.0), fresh);
    float most = max(tint.r, max(tint.g, tint.b));
    vec3 takes = 1.0 - 0.85 * smoothstep(0.0, 0.05, most) * tint / max(most, 1e-4);
    vec3 thru = pow(vec3(0.03), takes * mm * mix(5.0, 3.0, fresh));
    float hides = 1.0 - thru.g;
    // steel scatters next to nothing of its bright base colour; the blood takes its shine, and may not bring that out
    float own = physical ? (1.0 - metal) * (1.0 - spec) : 1.0 - spec;
    vec3 f0 = mix(spec * shines, vec3(0.04), hides);
    spec = max(f0.r, max(f0.g, f0.b));
    shines = f0 / max(spec, 1e-4);
    metal *= thru.g;
    float now = physical ? (1.0 - metal) * (1.0 - spec) : 1.0 - spec;
    albedo = albedo * thru * min(own / max(now, 1e-3), 1.0) + tint * mix(0.3, 0.9, exp(-1.5 * mm)) * (1.0 - thru);
    rough = mix(rough, mix(0.8, 0.3, fresh), hides);
    float coat = hides * hides * fresh * 0.6;
    if (coat >= film) filmRough = max(0.05, CX_ALPHA_MIN);
    film = max(film * (1.0 - 0.6 * lies), coat);
    fresnel = mix(fresnel, 0.3 * fresh, hides);
}
