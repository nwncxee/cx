/// inc_standard.shd:182-183: the shading frame takes the vertex normal, negated on a back face, so the far
/// side of a two-sided card lights from its own side. `front` is <c>gl_FrontFacing</c>.
vec3 CxFaceNormal(vec3 n, bool front)
{
    float l2 = dot(n, n);
    if (!(l2 > 1e-12)) return vec3(0.0, 0.0, front ? 1.0 : -1.0);
    vec3 u = n * inversesqrt(l2);
    return front ? u : -u;
}
void CxSurfaceFrame(vec3 N, vec4 tangent, vec3 dp1, vec3 dp2, vec2 du1, vec2 du2,
                    out vec3 T, out vec3 B, out float inv)
{
    float tanL2 = dot(tangent.xyz, tangent.xyz);
    if (tangent.w != 0.0 && tanL2 > 1e-12)
    {
        // SetupTSB, inc_transform.shd:206-217: the tangent normalised and no more, the handedness on the
        // BITANGENT alone, which works out to +dP/dv, the axis the derivative frame below builds.
        T = tangent.xyz * inversesqrt(tanL2);
        B = cross(N, T) * tangent.w;
        inv = 1.0;
    }
    else
    {
        vec3 p2 = cross(dp2, N), p1 = cross(N, dp1);
        T = p2 * du1.x + p1 * du2.x;
        B = p2 * du1.y + p1 * du2.y;
        // The Mikkelsen frame comes out as det * (dP/du, dP/dv), where det is the screen-space UV
        // determinant -- so on a mirrored UV island BOTH axes come back negated, and normalizing by
        // a magnitude alone keeps that 180-degree rotation. The engine never has it: its tangent is
        // dP/du unconditionally (MdlNodeTriMesh::CalculateTangentSpaceBasis, nm 0x457710, divides the
        // edge combination BY the determinant) and its handedness is sign(det), which SetupTSB spends
        // on the bitangent alone. Carry the sign here and the two frames agree on every face.
        float uvDet = du1.x * du2.y - du1.y * du2.x;
        inv = inversesqrt(max(max(dot(T, T), dot(B, B)), 1e-12)) * (uvDet < 0.0 ? -1.0 : 1.0);
    }
}
vec3 CxNormalSample(vec2 rg)
{
    vec2 xy = rg * 2.0 - 1.0;
    return vec3(xy, sqrt(max(1.0 - dot(xy, xy), 0.0)));
}
vec3 CxMappedNormal(vec3 N, vec3 T, vec3 B, float inv, vec3 nm)
{
    vec3 nPert = mat3(T * inv, B * inv, N) * nm;
    float nL2 = dot(nPert, nPert);
    return nL2 > 1e-12 ? nPert * inversesqrt(nL2) : N;
}
