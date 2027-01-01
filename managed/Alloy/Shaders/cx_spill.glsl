// What the free fluids' capture, their screen pass and the lit stage agree on.
/// How deep a material's height map is taken to be, m: the crevices a spill fills first.
const float CX_SPILL_RELIEF = 0.015;
/// How far down a captured sheet of floor sees, m (cx_core::alloy::sims::spill::field::SHEET_DEPTH).
const float CX_SPILL_DEPTH = 12.0;
/// A direction in two numbers, an octahedron laid out flat: a film on a wall faces any way.
vec2 CxSpillFold(vec3 n)
{
    n /= abs(n.x) + abs(n.y) + abs(n.z);
    return n.z >= 0.0 ? n.xy : (1.0 - abs(n.yx)) * vec2(n.x >= 0.0 ? 1.0 : -1.0, n.y >= 0.0 ? 1.0 : -1.0);
}
vec3 CxSpillUnfold(vec2 p)
{
    vec3 n = vec3(p, 1.0 - abs(p.x) - abs(p.y));
    float t = max(-n.z, 0.0);
    return normalize(vec3(n.x + (n.x >= 0.0 ? -t : t), n.y + (n.y >= 0.0 ? -t : t), n.z));
}
/// A spill's normal image alpha starts here: a decal's never passes 1.
const float CX_SPILL_MARK = 2.0;
/// So much is added to it where the pixel stands over the film, as high as the near snow may: that snow alone takes the film
/// then (cx_spill_lit), not a boot or a barrel in it.
const float CX_SPILL_RAISED = 2.0;
