// inc_envmap.shd CalculateEnvironmentTexCoords: where the engine's sphere map is read, by the normal and the position in
// view space. The half-offset and the 0.25 are the engine's own framing of its env textures, and a tidier projection
// would be another reflection.
vec2 CxEnvCoords(vec3 n, vec3 pos)
{
    vec2 e = n.xy / (1.0 + abs(n.z));
    e += 0.5 * (pos.xy / (-pos.z + 0.2));
    return 0.5 * e + vec2(0.5, 0.25);
}
